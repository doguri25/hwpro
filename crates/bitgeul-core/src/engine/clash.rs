//! 둘러싸기로 놓인 그림이나 도형에 다른 것이 얼마나 겹쳐 그려졌는지 잰다. 개체나 표를 놓은 뒤 옆의 줄을 맞춘 것이 rhwp가 놓은 것보다 나은지
//! 고르는 데 쓴다(`band.rs`의 `Watched::settle`). 표본 관문(`tests/beside_gate.rs`의 `overlaps`)과 같은 셈이다.

use std::collections::BTreeMap;

use rhwp::model::control::Control;
use rhwp::model::shape::TextWrap;
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};
use rhwp::DocumentCore;
use serde_json::Value;

use super::band::{common, floats};

/// 상자(왼쪽, 위, 오른쪽, 아래), px.
pub(super) type Area = [f64; 4];

/// 글자들이 그려진 상자와, 그 위에서 글자의 밑금까지의 거리, 글자 크기.
struct Run(Area, f64, f64);

/// 본문에 그려진 글줄마다 그 문단의 번호와 보이는 글을 `each`에 준다. 표, 글상자, 머리말과 각주의 글은 뺀다.
fn lines(n: &RenderNode, s: usize, each: &mut dyn FnMut(Option<usize>, &[Run])) {
    match &n.node_type {
        RenderNodeType::TextLine(l) if l.section_index == Some(s) => {
            let seen = n.children.iter().filter_map(|c| match &c.node_type {
                RenderNodeType::TextRun(r) if !r.text.trim().is_empty() => Some(Run([c.bbox.x, c.bbox.y, c.bbox.x + c.bbox.width, c.bbox.y + c.bbox.height], r.baseline, r.style.font_size)),
                _ => None,
            });
            each(l.para_index, &seen.collect::<Vec<_>>());
        }
        RenderNodeType::Page(_) | RenderNodeType::Body { .. } | RenderNodeType::Column(_) => n.children.iter().for_each(|c| lines(c, s, each)),
        _ => {}
    }
}

/// 글줄의 상자: 보이는 글이 있는 데까지만.
fn whole(line: &[Run]) -> Option<Area> {
    line.iter().map(|r| r.0).reduce(join)
}

fn join(a: Area, b: Area) -> Area {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// 겹친 넓이. 테두리와 반올림은 1px까지 본다.
fn shared(a: &Area, b: &Area) -> f64 {
    let (w, h) = (a[2].min(b[2]) - a[0].max(b[0]) - 1.0, a[3].min(b[3]) - a[1].max(b[1]) - 1.0);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// 한 쪽의 본문에 그려진 것.
pub(super) struct Look {
    /// 글줄과 개체의 자리.
    pub(super) places: Vec<Area>,
    /// 글이 덮는 곳과 개체가 덮는 곳.
    words: Vec<Area>,
    objects: Vec<Area>,
}

/// `page`쪽에 그려진 구역 `s`의 본문 글줄([`lines`])과 개체. 문단 `own`에는 글자처럼 놓인 개체가 있을 수 있다. 그 글줄은 글자의 자리는 같아도 상자의 높이와 왼쪽
/// 끝이 표지에 따라 다르므로, 자리는 밑금의 높이와 오른쪽 끝만 보고 덮는 곳은 글자의 크기로 본다.
pub(super) fn look(core: &DocumentCore, s: usize, page: u32, own: Option<usize>) -> Look {
    let (mut places, mut words) = (Vec::new(), Vec::new());
    if let Ok(tree) = core.build_page_render_tree(page) {
        lines(&tree.root, s, &mut |para, line| {
            if own.is_none() || para != own {
                places.extend(whole(line));
                words.extend(whole(line));
                return;
            }
            let base = |Run([_, y, right, _], base, _): &Run| [*right, y + base, *right, y + base];
            places.extend(line.iter().map(base).reduce(join).map(|a| [a[2], a[1], a[2], a[3]]));
            words.extend(line.iter().map(|Run([x, y, right, _], base, size)| [*x, y + base - size, *right, y + base]));
        });
    }
    let objects: Vec<Area> = controls(core, s, page).into_values().collect();
    places.extend(&objects);
    Look { places, words, objects }
}

/// 한 쪽에서 글끼리, 글과 개체, 개체끼리 겹친 넓이. 다 더하면 글과 표의 겹침이 준 만큼 표가 그림 위로 올라가도 모른다.
pub(super) fn crowd(Look { words, objects, .. }: &Look) -> [f64; 3] {
    let own = |v: &[Area]| v.iter().enumerate().flat_map(|(i, a)| v[..i].iter().map(move |b| shared(a, b))).sum::<f64>();
    [own(words), words.iter().flat_map(|a| objects.iter().map(move |b| shared(a, b))).sum(), own(objects)]
}

/// `page`쪽에 그려진 구역 `s`의 본문 개체: (문단, 컨트롤) 번호와 상자. 칸, 머리말, 각주 안의 것은 뺀다.
pub(super) fn controls(core: &DocumentCore, s: usize, page: u32) -> BTreeMap<(usize, usize), Area> {
    let list: Value = core.get_page_control_layout_native(page).ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    // 같은 개체의 조각(묶음, 테두리)은 하나로 본다.
    let mut seen: BTreeMap<(usize, usize), Area> = BTreeMap::new();
    for c in list["controls"].as_array().into_iter().flatten() {
        let n = |k: &str| c[k].as_u64().map(|v| v as usize);
        let inner = ["cellPath", "cellIdx", "headerFooter", "outerTableControlIdx", "noteRef"].iter().any(|k| !c[*k].is_null());
        let (Some(sec), Some(p), Some(k)) = (n("secIdx"), n("paraIdx"), n("controlIdx")) else { continue };
        if sec != s || inner {
            continue;
        }
        let [x, y, w, h] = ["x", "y", "w", "h"].map(|k| c[k].as_f64().unwrap_or(0.0));
        let a = [x, y, x + w, y + h];
        seen.entry((p, k)).and_modify(|b| *b = join(*b, a)).or_insert(a);
    }
    seen
}

/// `page`쪽에서 구역 `s`의 둘러싸기 그림과 도형에 겹쳐 그려진 [표, 글줄, 다른 개체]의 넓이를 `sum`에 더한다. 글 앞이나 뒤에 두는 개체와 칸 안의
/// 것은 뺀다.
pub(super) fn on_page(core: &DocumentCore, s: usize, page: u32, sum: &mut [f64; 3]) {
    let Some(section) = core.document().sections.get(s) else { return };
    let seen = controls(core, s, page);
    let control = |(p, k): &(usize, usize)| section.paragraphs.get(*p)?.controls.get(*k);
    let around: Vec<((usize, usize), Area)> = seen.iter().filter(|(at, _)| control(at).is_some_and(floats)).map(|(at, a)| (*at, *a)).collect();
    if around.is_empty() {
        return;
    }
    let mut words = Vec::new();
    if let Ok(tree) = core.build_page_render_tree(page) {
        lines(&tree.root, s, &mut |_, line| words.extend(whole(line)));
    }
    for (at, b) in &around {
        sum[1] += words.iter().map(|a| shared(a, b)).sum::<f64>();
        for (own, a) in &seen {
            let Some(c) = control(own) else { continue };
            let apart = common(c).is_some_and(|c| !c.treat_as_char && matches!(c.text_wrap, TextWrap::BehindText | TextWrap::InFrontOfText));
            // 둘러싸기 개체끼리는 앞의 것과만 견준다.
            if own == at || apart || (own < at && floats(c)) {
                continue;
            }
            sum[if matches!(c, Control::Table(_)) { 0 } else { 2 }] += shared(a, b);
        }
    }
}
