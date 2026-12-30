//! 쪽 그림 목록(M3c T4, 계획서 Task 4 "쪽 그림 목록"). 화면은 보이는 쪽이 바뀔 때마다·편집할 때마다 묻는다.
//!
//! - 목록은 rhwp 쪽 개체 목록(`get_page_control_layout_native`)의 `image`와 글상자(`shape`)에서 만든다. 머리말·꼬리말·바탕쪽 표시가
//!   있거나, 자리 번호가 없거나, 칸 길이 표 칸으로 풀리지 않거나(글상자·도형), 가리키는 컨트롤이 `Control::Picture`가
//!   아니거나, 글 뒤(`BehindText`)면 뺀다.
//! - `locked`: 보기 전용 문서는 모두 참. 아니면 실을 그림이 하나라도 있을 때 병합 기준을 만들고(못 만들면 보기 전용으로
//!   바뀌고 모두 참) 잠금 질문(`picture_locked`)을 한다. 그림 없는 쪽만 묻는 동안에는 기준을 만들지 않는다.
//! - `over`: 그 그림 위에 그려진 글상자의 네모(`DocEngine::covered`). 그린 차례는 핵심부만 알므로, 화면은 그 안을 누르면 그림을 고르지 않는다.
//! - 쪽 하나에 `PICTURES_PER_PAGE_MAX`개까지만 싣는다(넘으면 앞에서부터).
//! - 비용: 쪽 개체 목록은 rhwp가 쪽 트리를 캐시하므로 쪽 그림 SVG와 같은 트리를 다시 쓴다. 그림마다 하는 일은
//!   문단 찾기·잠금 질문·원래 크기 읽기(묶음 번호별로 한 번)다.

use std::collections::HashMap;

use rhwp::DocumentCore;
use serde_json::Value;

use super::boxes::look_of;
use super::caret::picture_of;
use super::crop::shape_of;
use super::picture::{anchor_of, natural_px, object, placement_of, Object};
use super::{zone, DocEngine, EngineError};
use crate::preserve::PreserveBase;
use crate::protocol::{CellStep, PagePics, PagePictures, PicItem, PicRef, HU_PER_PX};

/// 쪽 하나에 싣는 그림 수의 상한(계획 Task 4 Step 3).
pub const PICTURES_PER_PAGE_MAX: usize = 200;

fn num(v: &Value, k: &str) -> Option<u32> {
    v.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

/// 항목이 든 칸의 길. 본문이면 빈 길이고, 길이 비었거나 모르는 꼴이면 None.
fn cell_path(c: &Value) -> Option<Vec<CellStep>> {
    let Some(path) = c.get("cellPath").and_then(Value::as_array) else { return Some(Vec::new()) };
    let step = |e| Some(CellStep { control: num(e, "controlIndex")?, cell: num(e, "cellIndex")?, para: num(e, "cellParaIndex")? });
    path.iter().map(step).collect::<Option<Vec<_>>>().filter(|p| !p.is_empty())
}

/// 쪽 개체 목록 JSON 항목의 `PicRef`. 그림 항목이 아니거나 목록에 넣지 않는 자리면 None(칸 길이 표 칸으로 풀리는지는
/// 모형으로 따로 본다). 칸 안 도형은 [`refs`]가 바깥 표까지의 길을 앞에 잇는다.
fn pic_ref_of(c: &Value) -> Option<PicRef> {
    if !matches!(c.get("type")?.as_str()?, "image" | "shape") || c.get("headerFooter").is_some() {
        return None;
    }
    let cell = cell_path(c)?;
    let para = num(c, if cell.is_empty() || in_flat_cell(c) { "paraIdx" } else { "parentParaIdx" })?;
    Some(PicRef { section: num(c, "secIdx")?, para, cell, control: num(c, "controlIdx")? })
}

/// 칸 안 도형인가. rhwp는 그림과 표에는 본문 문단부터의 길(`parentParaIdx`와 `cellPath`)을 주지만, 도형에는 바로 바깥 표의 걸음 하나와
/// 그 표가 든 문단(`paraIdx`)만 준다. 표 안의 표이면 그 문단은 본문이 아니라 바깥 칸의 문단이다.
fn in_flat_cell(c: &Value) -> bool {
    c.get("cellPath").is_some() && c.get("parentParaIdx").is_none()
}

/// 쪽 개체 목록 `controls`의 항목마다 가리키는 그림이나 글상자의 자리. 없으면 None.
///
/// 칸 안 도형의 온전한 길은 같은 목록의 표에서 찾는다: 문단과 컨트롤 번호가 같은 표의 길에 그 걸음을 잇고, 거기에 정말 글상자가 있는지 본다.
/// 바깥 칸이 다르면 번호가 같은 표가 여럿일 수 있다. 그러면 크기가 맞는 것, 그 표 안에 그려진 것, 더 안쪽 표의 것을 차례로 고르고, 앞의 도형이
/// 이미 가진 자리는 뺀다. 목록의 차례는 믿지 않는다: 글자처럼 놓이지 않은 도형은 안쪽 표보다 뒤에, 때로는 쪽의 맨 끝에 온다.
pub(super) fn refs(core: &DocumentCore, controls: &[Value]) -> Vec<Option<PicRef>> {
    let mut taken: Vec<PicRef> = Vec::new();
    let full = |c: &Value| {
        let flat = pic_ref_of(c)?;
        if !in_flat_cell(c) {
            return Some(flat);
        }
        let step = *flat.cell.first()?;
        let f = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let middle = (f(c, "x") + f(c, "w") / 2.0, f(c, "y") + f(c, "h") / 2.0);
        let mut found: Vec<((bool, bool, usize), PicRef)> = Vec::new();
        for t in controls {
            let here = t.get("type").and_then(Value::as_str) == Some("table")
                && t.get("headerFooter").is_none()
                && (num(t, "secIdx"), num(t, "paraIdx"), num(t, "controlIdx")) == (Some(flat.section), Some(flat.para), Some(step.control));
            let Some(mut cell) = cell_path(t).filter(|_| here) else { continue };
            let Some(para) = (if cell.is_empty() { Some(flat.para) } else { num(t, "parentParaIdx") }) else { continue };
            cell.push(step);
            let r = PicRef { para, cell, ..flat };
            let Ok(it) = object(core, &r) else { continue };
            let near = |k: &str, hu: u32| (f(c, k) - f64::from(hu) / f64::from(HU_PER_PX)).abs() < 1.0;
            let fits = near("w", it.common().width) && near("h", it.common().height);
            let within = |at: f64, from: &str, size: &str| at >= f(t, from) && at <= f(t, from) + f(t, size);
            let inside = within(middle.0, "x", "w") && within(middle.1, "y", "h");
            if !taken.contains(&r) {
                found.push(((fits, inside, r.cell.len()), r));
            }
        }
        let best = found.into_iter().max_by_key(|x| x.0)?.1;
        taken.push(best.clone());
        Some(best)
    };
    controls.iter().map(full).collect()
}

/// 쪽 `page`의 그림 목록. `layout`은 그 쪽의 개체 목록이다. `locked`는 모두 참으로 채운다(부른 쪽이 기준을 만든 뒤 고친다).
fn page_items(core: &DocumentCore, page: u32, layout: &str, natural: &mut HashMap<u16, Option<[u32; 2]>>) -> Vec<PicItem> {
    let mut out = Vec::new();
    let Ok(v) = serde_json::from_str::<Value>(layout) else { return out };
    let Some(controls) = v.get("controls").and_then(Value::as_array) else { return out };
    for (c, at) in controls.iter().zip(refs(core, controls)) {
        if out.len() >= PICTURES_PER_PAGE_MAX {
            break;
        }
        let Some(at) = at else { continue };
        let Ok(it) = object(core, &at) else { continue };
        let Some(placement) = placement_of(it.common()) else { continue };
        let f = |k: &str| c.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
        let (Some(x), Some(y), Some(w), Some(h)) = (f("x"), f("y"), f("w"), f("h")) else { continue };
        let z = c.get("zOrder").and_then(Value::as_i64).map_or(0, |z| z.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
        let caption = match &it {
            Object::Picture(pic) => super::caption::info_of(pic.caption.as_ref()),
            Object::Box(_) => None,
        };
        let (natural, look, shape) = match it {
            Object::Picture(pic) => {
                (*natural.entry(pic.image_attr.bin_data_id).or_insert_with(|| natural_px(core, pic).map(|(w, h)| [w, h])), None, Some(shape_of(core, pic)))
            }
            Object::Box(shape) => (None, look_of(shape), None),
        };
        let anchor = anchor_of(core, &at);
        let in_box = zone::box_steps(core, &anchor).is_some();
        out.push(PicItem { at, anchor, in_box, page, x: x as f32, y: y as f32, width: w as f32, height: h as f32, placement, z, natural, locked: true, boxed: look.is_some(), look, shape, caption, over: Vec::new() });
    }
    out
}

impl DocEngine {
    /// `pages`(0~8개)의 쪽 그림 목록. 쪽 밖은 빈 목록, 같은 쪽을 거듭 주면 한 번만 싣는다. 결과의 `doc_id`는 비워 둔다.
    pub fn pictures(&mut self, pages: &[u32]) -> Result<PagePictures, EngineError> {
        let mut seen = Vec::new();
        let mut natural = HashMap::new();
        let mut result = Vec::new();
        self.read_kept_layout(pages);
        for &page in pages {
            if seen.contains(&page) {
                continue;
            }
            seen.push(page);
            let layout = self.page_layout(page);
            let mut pictures = layout.map_or_else(Vec::new, |l| page_items(&self.core, page, &l, &mut natural));
            // 글상자만 있으면 묻지 않는다: 쪽을 한 번 더 짓는다.
            for under in if pictures.iter().all(|i| i.boxed) { Vec::new() } else { self.covered(page, picture_of) } {
                if let Some(item) = pictures.iter_mut().find(|i| under.is(&i.at, i.x, i.y)) {
                    item.over = under.over;
                }
            }
            result.push(PagePics { page, pictures });
        }
        // 잠금: 보기 전용이면 모두 참 그대로. 고칠 수 있고 그림이 하나라도 있을 때만 기준을 만든다(그림 없는 쪽만 보는
        // 동안에는 기준을 만들지 않는다: 화면은 문서를 열자마자 이 목록을 묻고, 기준 만들기는 큰 문서에서 오래 걸린다).
        // 기준을 못 만들면 이 문서는 보기 전용으로 바뀌고 모두 잠김이다.
        if self.editability.editable && result.iter().any(|p| !p.pictures.is_empty()) {
            if let Ok(base) = self.ensure_base() {
                let base: &PreserveBase = &base;
                for item in result.iter_mut().flat_map(|p| p.pictures.iter_mut()) {
                    item.locked = self.picture_locked(base, &item.at);
                }
            }
        }
        Ok(PagePictures { doc_id: String::new(), revision: self.revision, pages: result })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pic_ref_of_filters_items() {
        let body = json!({"type":"image","secIdx":0,"paraIdx":3,"controlIdx":1});
        assert_eq!(pic_ref_of(&body), Some(PicRef { section: 0, para: 3, cell: vec![], control: 1 }));
        // 머리말·꼬리말 표시, 다른 종류, 자리 번호 없음, 빈 칸 길은 뺀다.
        let hf = json!({"type":"image","secIdx":0,"paraIdx":0,"controlIdx":0,"headerFooter":{"kind":"header"}});
        assert_eq!(pic_ref_of(&hf), None);
        assert_eq!(pic_ref_of(&json!({"type":"table","secIdx":0,"paraIdx":0,"controlIdx":0})), None);
        assert_eq!(pic_ref_of(&json!({"type":"image","secIdx":0})), None);
        assert_eq!(pic_ref_of(&json!({"type":"image","secIdx":0,"controlIdx":0,"parentParaIdx":1,"cellPath":[]})), None);
        let cell = json!({"type":"image","secIdx":0,"controlIdx":2,"parentParaIdx":6,
            "cellPath":[{"controlIndex":0,"cellIndex":1,"cellParaIndex":0}]});
        let r = pic_ref_of(&cell).unwrap();
        assert_eq!((r.para, r.control, r.cell.len()), (6, 2, 1));
    }
}
