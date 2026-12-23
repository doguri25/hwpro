//! 쪽 그림 목록(M3c T4, 계획서 Task 4 "쪽 그림 목록"). 화면은 보이는 쪽이 바뀔 때마다·편집할 때마다 묻는다.
//!
//! - 목록은 rhwp 쪽 개체 목록(`get_page_control_layout_native`)의 `image` 항목에서 만든다. 머리말·꼬리말·바탕쪽 표시가
//!   있거나, 자리 번호가 없거나, 칸 길이 표 칸으로 풀리지 않거나(글상자·도형), 가리키는 컨트롤이 `Control::Picture`가
//!   아니거나, 글 뒤(`BehindText`)면 뺀다.
//! - `locked`: 보기 전용 문서는 모두 참. 아니면 실을 그림이 하나라도 있을 때 병합 기준을 만들고(못 만들면 보기 전용으로
//!   바뀌고 모두 참) 잠금 질문(`picture_locked`)을 한다. 그림 없는 쪽만 묻는 동안에는 기준을 만들지 않는다.
//! - `over`: 그 그림 위에 그려진 글상자의 네모(`caret::covered`). 그린 차례는 핵심부만 알므로, 화면은 그 안을 누르면 그림을 고르지 않는다.
//! - 쪽 하나에 `PICTURES_PER_PAGE_MAX`개까지만 싣는다(넘으면 앞에서부터).
//! - 비용: 쪽 개체 목록은 rhwp가 쪽 트리를 캐시하므로 쪽 그림 SVG와 같은 트리를 다시 쓴다. 그림마다 하는 일은
//!   문단 찾기·잠금 질문·원래 크기 읽기(묶음 번호별로 한 번)다.

use std::collections::HashMap;

use rhwp::DocumentCore;
use serde_json::Value;

use super::caret::covered;
use super::picture::{anchor_of, natural_px, placement_of, resolve};
use super::{DocEngine, EngineError};
use crate::preserve::PreserveBase;
use crate::protocol::{CellStep, PagePics, PagePictures, PicItem, PicRef};

/// 쪽 하나에 싣는 그림 수의 상한(계획 Task 4 Step 3).
pub const PICTURES_PER_PAGE_MAX: usize = 200;

/// 쪽 개체 목록 JSON 항목의 `PicRef`. 그림 항목이 아니거나 목록에 넣지 않는 자리면 None(칸 길이 표 칸으로 풀리는지는
/// 모형으로 따로 본다).
fn pic_ref_of(c: &Value) -> Option<PicRef> {
    if c.get("type")?.as_str()? != "image" || c.get("headerFooter").is_some() {
        return None;
    }
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    let section = num(c, "secIdx")?;
    let control = num(c, "controlIdx")?;
    match c.get("cellPath").and_then(Value::as_array) {
        None => Some(PicRef { section, para: num(c, "paraIdx")?, cell: Vec::new(), control }),
        Some(path) => {
            let cell = path
                .iter()
                .map(|e| Some(CellStep { control: num(e, "controlIndex")?, cell: num(e, "cellIndex")?, para: num(e, "cellParaIndex")? }))
                .collect::<Option<Vec<_>>>()?;
            if cell.is_empty() {
                return None;
            }
            Some(PicRef { section, para: num(c, "parentParaIdx")?, cell, control })
        }
    }
}

/// 쪽 `page`의 그림 목록. `locked`는 모두 참으로 채운다(부른 쪽이 기준을 만든 뒤 고친다). 쪽 밖이면 빈 목록.
fn page_items(core: &DocumentCore, page: u32, natural: &mut HashMap<u16, Option<[u32; 2]>>) -> Vec<PicItem> {
    let mut out = Vec::new();
    if page >= core.page_count() {
        return out;
    }
    let Some(json) = core.get_page_control_layout_native(page).ok() else { return out };
    let Ok(v) = serde_json::from_str::<Value>(&json) else { return out };
    let Some(controls) = v.get("controls").and_then(Value::as_array) else { return out };
    for c in controls {
        if out.len() >= PICTURES_PER_PAGE_MAX {
            break;
        }
        let Some(at) = pic_ref_of(c) else { continue };
        let Ok(pic) = resolve(core, &at) else { continue };
        let Some(placement) = placement_of(pic) else { continue };
        let f = |k: &str| c.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
        let (Some(x), Some(y), Some(w), Some(h)) = (f("x"), f("y"), f("w"), f("h")) else { continue };
        let z = c.get("zOrder").and_then(Value::as_i64).map_or(0, |z| z.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
        let natural = *natural
            .entry(pic.image_attr.bin_data_id)
            .or_insert_with(|| natural_px(core, pic).map(|(w, h)| [w, h]));
        let anchor = anchor_of(core, &at);
        out.push(PicItem { at, anchor, page, x: x as f32, y: y as f32, width: w as f32, height: h as f32, placement, z, natural, locked: true, over: Vec::new() });
    }
    out
}

impl DocEngine {
    /// `pages`(0~8개)의 쪽 그림 목록. 쪽 밖은 빈 목록, 같은 쪽을 거듭 주면 한 번만 싣는다. 결과의 `doc_id`는 비워 둔다.
    pub fn pictures(&mut self, pages: &[u32]) -> Result<PagePictures, EngineError> {
        let mut seen = Vec::new();
        let mut natural = HashMap::new();
        let mut result = Vec::new();
        for &page in pages {
            if seen.contains(&page) {
                continue;
            }
            seen.push(page);
            let mut pictures = page_items(&self.core, page, &mut natural);
            for under in if pictures.is_empty() { Vec::new() } else { covered(&self.core, page) } {
                // 목록의 자리는 0.1px까지만 적혀 있다.
                let same = |i: &PicItem| {
                    let far = (f64::from(i.x) - under.corner.0).abs().max((f64::from(i.y) - under.corner.1).abs());
                    i.at == under.at && far < 0.2
                };
                if let Some(item) = pictures.iter_mut().find(|i| same(i)) {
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
