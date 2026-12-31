//! 그림 옆 관문: hwp·hwpx 표본에서 둘러싸기 그림이나 도형 옆의 본문 문단을 고쳐 본다(글자 하나 지우기, 나누기, 합치기, 글자 크기, 글자 두
//! 번 치기, 둘러싸기 그림 넣기). 그 그림은 옮기고 지워 본다. 저장이 되는지, 고치지 않은 이웃 문단의 줄이 받은 대로인지, 고친 줄이 그림과 겹치지 않는지, 되돌리면 줄과 저장본이 받은
//! 것인지 센다. 표와 글줄과 다른 개체가 둘러싸기 그림에 겹쳐 그려진 넓이도 고치기 전, 고친 화면, 다시 연 저장본에서 잰다.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test beside_gate -- --ignored --nocapture`
//!
//! 환경 변수는 `replace_gate`와 같다. `BITGEUL_GATE_MAX_PAGES`(기본 60)보다 긴 문서는 건너뛴다. 남의 문서이므로 형식과 순번, 숫자만 찍는다.
//! 자리마다 `R <형식>#<순번> <문단> <일> <결과>` 한 줄을 찍는다(두 판의 결과를 줄마다 견주려고). `V`로 시작하는 줄에는 본문의 한글 가운데 화면에 그려지지
//! 않은 것의 수를 고치기 전, 고친 화면, 다시 연 저장본의 차례로 적는다.
//!
//! 기준(어기면 실패): 되돌리지 못하는 일과 패닉이 없다. 나머지(저장 거절과 까닭, 되돌린 줄과 저장본이 받은 것과 다름)는 다른 까닭으로
//! 전부터 있던 문서가 있어 세기만 한다. 옛 판과 줄마다 견주어 새로 생긴 것이 없는지 본다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, CharProps, DocFormat, EditCmd, PicRef, Placement, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use rhwp::model::paragraph::{LineSeg, Paragraph};
use rhwp::model::shape::{CommonObjAttr, HorzAlign, HorzRelTo, TextWrap, VertAlign, VertRelTo};
use rhwp::renderer::render_tree::{RenderNode, RenderNodeType};

/// 한 문서에서 보는 그림 수와, 그림마다 고쳐 보는 문단 수.
const HOSTS: usize = 3;
const EACH: usize = 3;

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|e| e.path()) {
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

/// 오류의 이름과 숫자만(값에는 글이 들 수 있다).
fn short(x: &impl std::fmt::Debug) -> String {
    let s = format!("{x:?}");
    s.chars().filter(|c| c.is_ascii()).take(70).collect::<String>().replace(' ', "")
}

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기{:?}", x.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| format!("병합{}", short(&x)))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| format!("단위{}", short(&x)))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| format!("검증{}", short(&x)))?;
    Ok(out)
}

fn paras(e: &DocEngine, s: usize) -> &[Paragraph] {
    &e.core_for_test().document().sections[s].paragraphs
}

/// 둘러싸기로 놓인 그림이나 도형.
fn float(c: &Control) -> Option<&CommonObjAttr> {
    match c {
        Control::Picture(p) => Some(&p.common),
        Control::Shape(s) => Some(s.common()),
        _ => None,
    }
    .filter(|c| !c.treat_as_char && matches!(c.text_wrap, TextWrap::Square | TextWrap::Tight | TextWrap::Through))
}

/// 본문 좌표의 상자(왼쪽, 위, 오른쪽, 아래). 셈하기 쉬운 자리만.
fn boxes(e: &DocEngine, s: usize) -> Vec<(usize, [i64; 4])> {
    let sec = &e.core_for_test().document().sections[s];
    let page = &sec.section_def.page_def;
    let (left, top) = (i64::from(page.margin_left) + i64::from(page.margin_gutter), i64::from(page.margin_top) + i64::from(page.margin_header));
    let mut out = Vec::new();
    for (i, p) in sec.paragraphs.iter().enumerate() {
        let Some(first) = p.line_segs.first() else { continue };
        for c in p.controls.iter().filter_map(float) {
            if c.horz_align != HorzAlign::Left || c.vert_align != VertAlign::Top {
                continue;
            }
            let (dx, dy) = (i64::from(c.horizontal_offset as i32), i64::from(c.vertical_offset as i32));
            let x = match c.horz_rel_to {
                HorzRelTo::Paper => dx - left,
                HorzRelTo::Page | HorzRelTo::Column => dx,
                HorzRelTo::Para => continue,
            };
            let y = match c.vert_rel_to {
                VertRelTo::Paper => dy - top,
                VertRelTo::Page => dy,
                VertRelTo::Para => i64::from(first.vertical_pos) + dy,
            };
            out.push((i, [x, y, x + i64::from(c.width), y + i64::from(c.height)]));
        }
    }
    out
}

/// `host`와 같은 쪽에 놓인 뒤 문단들 가운데 상자와 겹치는 줄의 수.
fn covered(list: &[Paragraph], host: usize, b: &[i64; 4]) -> usize {
    let mut n = 0;
    let mut end = i32::MIN;
    for p in &list[host..] {
        for l in &p.line_segs {
            if l.vertical_pos < end {
                return n;
            }
            end = l.vertical_pos;
            let (x0, y0) = (i64::from(l.column_start), i64::from(l.vertical_pos));
            let (x1, y1) = (x0 + i64::from(l.segment_width), y0 + i64::from(l.text_height.min(l.line_height)));
            n += usize::from(!p.text.trim().is_empty() && x0 + 300 < b[2] && x1 > b[0] + 300 && y0 + 100 < b[3] && y1 > b[1] + 100);
        }
        if i64::from(end) > b[3] {
            break;
        }
    }
    n
}

/// 상자(왼쪽, 위, 오른쪽, 아래), px.
type Area = [f64; 4];

/// 본문에 그려진 글줄의 상자: 보이는 글이 있는 데까지만. 표, 글상자, 머리말과 각주의 글은 뺀다.
fn drawn_lines(n: &RenderNode, s: usize, out: &mut Vec<Area>) {
    match &n.node_type {
        RenderNodeType::TextLine(l) => {
            let seen = n.children.iter().filter(|c| matches!(&c.node_type, RenderNodeType::TextRun(r) if !r.text.trim().is_empty()));
            let area = |c: &RenderNode| [c.bbox.x, c.bbox.y, c.bbox.x + c.bbox.width, c.bbox.y + c.bbox.height];
            let whole = seen.map(area).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
            out.extend(whole.filter(|_| l.section_index == Some(s)));
        }
        RenderNodeType::Page(_) | RenderNodeType::Body { .. } | RenderNodeType::Column(_) => n.children.iter().for_each(|c| drawn_lines(c, s, out)),
        _ => {}
    }
}

fn hangul(text: &str) -> i64 {
    text.chars().filter(|c| ('가'..='힣').contains(c)).count() as i64
}

/// 구역 `s`의 본문에 적힌 한글 가운데 어느 쪽에도 그려지지 않은 것의 수. 표와 글상자, 머리말과 각주의 글은 세지 않는다.
fn unseen(e: &DocEngine, s: usize) -> i64 {
    fn drawn(n: &RenderNode, s: usize) -> i64 {
        match &n.node_type {
            RenderNodeType::TextLine(l) if l.section_index != Some(s) => 0,
            RenderNodeType::TextRun(r) => hangul(&r.text),
            RenderNodeType::Page(_) | RenderNodeType::Body { .. } | RenderNodeType::Column(_) | RenderNodeType::TextLine(_) => n.children.iter().map(|c| drawn(c, s)).sum(),
            _ => 0,
        }
    }
    let shown: i64 = (0..e.page_count()).filter_map(|page| e.core_for_test().build_page_render_tree(page).ok()).map(|t| drawn(&t.root, s)).sum();
    paras(e, s).iter().map(|p| hangul(&p.text)).sum::<i64>() - shown
}

/// 구역 `s`의 둘러싸기 그림과 도형에 겹쳐 그려진 [표, 글줄, 다른 개체]의 넓이(px²). 글 앞이나 뒤에 두는 개체와 칸 안의 것은 뺀다.
fn overlaps(e: &DocEngine, s: usize) -> [i64; 3] {
    let core = e.core_for_test();
    let mut sum = [0.0; 3];
    for page in 0..e.page_count() {
        let list: serde_json::Value = core.get_page_control_layout_native(page).ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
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
            let a = seen.entry((p, k)).or_insert([x, y, x + w, y + h]);
            *a = [a[0].min(x), a[1].min(y), a[2].max(x + w), a[3].max(y + h)];
        }
        let control = |(p, k): &(usize, usize)| paras(e, s).get(*p)?.controls.get(*k);
        let common = |c: &Control| match c {
            Control::Picture(p) => Some(p.common.clone()),
            Control::Shape(s) => Some(s.common().clone()),
            Control::Table(t) => Some(t.common.clone()),
            Control::Equation(q) => Some(q.common.clone()),
            _ => None,
        };
        let floats: Vec<((usize, usize), Area)> = seen.iter().filter(|(at, _)| control(at).and_then(float).is_some()).map(|(at, a)| (*at, *a)).collect();
        if floats.is_empty() {
            continue;
        }
        let mut lines = Vec::new();
        if let Ok(tree) = core.build_page_render_tree(page) {
            drawn_lines(&tree.root, s, &mut lines);
        }
        let mut add = |kind: usize, own: Option<(usize, usize)>, a: &Area| {
            for (at, b) in &floats {
                // 둘러싸기 개체끼리는 앞의 것과만 견준다. 테두리와 반올림은 1px까지 본다.
                if own.is_none_or(|own| own != *at && !floats.iter().any(|(f, _)| *f == own && f < at)) {
                    let (w, h) = (a[2].min(b[2]) - a[0].max(b[0]) - 1.0, a[3].min(b[3]) - a[1].max(b[1]) - 1.0);
                    sum[kind] += if w > 0.0 && h > 0.0 { w * h } else { 0.0 };
                }
            }
        };
        lines.iter().for_each(|a| add(1, None, a));
        for (at, a) in &seen {
            let Some(c) = control(at) else { continue };
            let apart = common(c).is_some_and(|c| !c.treat_as_char && matches!(c.text_wrap, TextWrap::BehindText | TextWrap::InFrontOfText));
            if !apart {
                add(if matches!(c, Control::Table(_)) { 0 } else { 2 }, Some(*at), a);
            }
        }
    }
    sum.map(|v| v.round() as i64)
}

/// 세로 자리를 뺀 줄들.
fn rows(p: &Paragraph) -> Vec<LineSeg> {
    let top = p.line_segs.first().map_or(0, |l| l.vertical_pos);
    p.line_segs.iter().map(|l| LineSeg { vertical_pos: l.vertical_pos - top, ..l.clone() }).collect()
}

type Shape = Vec<Vec<LineSeg>>;

fn all_rows(list: &[Paragraph]) -> Shape {
    list.iter().map(rows).collect()
}

/// 줄 끊기와 상자만: (글 자리, 왼쪽, 너비).
fn cuts(l: &[LineSeg]) -> Vec<(u32, i32, i32)> {
    l.iter().map(|l| (l.text_start, l.column_start, l.segment_width)).collect()
}

fn at(section: usize, para: usize, offset: usize) -> TextPos {
    TextPos { section: section as u32, para: para as u32, offset: offset as u32, cell: vec![] }
}

/// 고쳐 볼 자리: (구역, 그림 문단, 문단). 줄이 깎인 문단을 먼저, 그다음 그림 가까이의 문단.
fn spots(e: &DocEngine) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for s in 0..e.core_for_test().document().sections.len() {
        let list = paras(e, s);
        let hosts = (0..list.len()).filter(|i| list[*i].controls.iter().any(|c| float(c).is_some()));
        for h in hosts {
            if out.iter().map(|(_, h, _)| h).collect::<std::collections::BTreeSet<_>>().len() == HOSTS {
                return out;
            }
            let full = list.iter().flat_map(|p| &p.line_segs).map(|l| l.segment_width).max().unwrap_or(0);
            let far = list[h].controls.iter().filter_map(float).map(|c| i64::from((c.vertical_offset as i32).max(0)) + i64::from(c.height)).max().unwrap_or(0);
            let start = list[h].line_segs.first().map_or(0, |l| l.vertical_pos);
            let near = |i: &usize| {
                let p = &list[*i];
                let chars = p.text.chars().count();
                let there = p.line_segs.first().is_some_and(|l| l.vertical_pos >= start && i64::from(l.vertical_pos - start) < far);
                chars >= 2 && there
            };
            let mut found: Vec<usize> = (h..(h + 30).min(list.len())).filter(near).collect();
            let carved = |i: &usize| list[*i].line_segs.iter().any(|l| l.segment_width + 1000 < full);
            found.sort_by_key(|i| (!carved(i), *i));
            out.extend(found.into_iter().take(EACH).map(|i| (s, h, i)));
        }
    }
    out
}

#[derive(Default)]
struct Out {
    counts: BTreeMap<String, usize>,
    bad: BTreeMap<String, usize>,
}

impl Out {
    fn add(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }

    fn bad(&mut self, k: impl Into<String>) {
        *self.bad.entry(k.into()).or_default() += 1;
    }
}

/// 일: (이름, 명령 묶음들, 고치는 문단의 처음과 끝).
type Work = (&'static str, Vec<EditCmd>, usize, usize);

fn works(list: &[Paragraph], s: usize, h: usize, i: usize, png: &str) -> Vec<Work> {
    let len = list[i].text.chars().count();
    let mid = len / 2;
    let typed = |text: &str, offset| EditCmd::InsertText { at: at(s, i, offset), text: text.into() };
    let size = CharProps { size: Some(1800), ..CharProps::default() };
    let mut out: Vec<Work> = vec![
        ("지우기", vec![EditCmd::DeleteRange { from: at(s, i, mid), to: at(s, i, mid + 1) }], i, i),
        ("나누기", vec![EditCmd::SplitParagraph { at: at(s, i, mid) }], i, i),
        ("크기", vec![EditCmd::FormatChars { start: at(s, i, 0), end: at(s, i, len.min(4)), props: size }], i, i),
        ("치기 둘", vec![typed("가", mid), typed("나", mid + 1)], i, i),
        ("표 넣기", vec![EditCmd::TableCreate { at: at(s, i, mid), rows: 2, cols: 2 }], i, i),
    ];
    if i > 0 {
        out.push(("합치기", vec![EditCmd::JoinWithPrevious { at: at(s, i, 0) }], i - 1, i));
    }
    let (width, height) = (Some(9_000), Some(6_000));
    out.push(("그림 넣기", vec![EditCmd::InsertPicture { at: at(s, i, 0), name: png.into(), width, height, placement: Placement::Wrap }], i, i));
    if list[i].controls.is_empty() {
        // 앱은 그림을 늘 글자처럼 넣은 뒤 놓임을 바꾼다.
        let target = PicRef { section: s as u32, para: i as u32, cell: vec![], control: 0 };
        let put = EditCmd::InsertPicture { at: at(s, i, 0), name: png.into(), width, height, placement: Placement::Inline };
        let turn = EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Wrap) };
        out.push(("둘러싸기로 바꾸기", vec![put, turn], i, i));
        let inside = TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..at(s, i, 0) };
        out.push(("각주 지우기", vec![EditCmd::MakeNote { at: at(s, i, mid), after: None }, EditCmd::DropNote { at: inside, control: None }], i, i));
    }
    let table = (h..(h + 30).min(list.len())).find_map(|k| Some((k, list[k].controls.iter().position(|c| matches!(c, Control::Table(_)))?)));
    if let Some((k, control)) = table {
        let table = PicRef { section: s as u32, para: k as u32, cell: vec![], control: control as u32 };
        out.push(("표 지우기", vec![EditCmd::TableDelete { table }], k, k));
    }
    let held = list[h].controls.iter().position(|c| matches!(c, Control::Picture(_)) && float(c).is_some());
    if let Some(control) = held {
        let target = PicRef { section: s as u32, para: h as u32, cell: vec![], control: control as u32 };
        let set = EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: 3_000, placement: None };
        out.push(("그림 옮기기", vec![set], h, h));
        out.push(("그림 지우기", vec![EditCmd::DeletePicture { target }], h, h));
    }
    out
}

fn run_doc(o: &[u8], name: &str) -> Out {
    let mut out = Out::default();
    let Ok(mut e) = DocEngine::open(o) else { return out };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable {
        return out;
    }
    let spots = spots(&e);
    if spots.is_empty() {
        return out;
    }
    if e.page_count() as usize > env_usize("BITGEUL_GATE_MAX_PAGES").unwrap_or(60) {
        out.add("긴 문서");
        return out;
    }
    if e.ensure_base_for_test().is_err() {
        out.add("기준 없음");
        return out;
    }
    out.add("문서");
    let mut held = std::collections::BTreeSet::new();
    for (s, h, i) in spots {
        let once = held.insert((s, h));
        let Ok(png) = e.put_picture(png_bytes(20, 20)) else { continue };
        for (what, cmds, first, last) in works(paras(&e, s), s, h, i, &png.name) {
            // 그림을 옮기고 지우는 일과 받은 표를 지우는 일은 그림마다 한 번.
            if !once && matches!(what, "그림 옮기기" | "그림 지우기" | "표 지우기") {
                continue;
            }
            let was = all_rows(paras(&e, s));
            let boxed: Vec<_> = boxes(&e, s).into_iter().filter(|(k, _)| *k == h).collect();
            let under = |e: &DocEngine| boxed.iter().map(|(k, b)| covered(paras(e, s), *k, b)).sum::<usize>();
            let before = under(&e);
            let lay = overlaps(&e, s);
            let hidden = unseen(&e, s);
            let mut n = 0;
            let mut failed = None;
            for cmd in &cmds {
                match e.apply(std::slice::from_ref(cmd), n as u64 * 5000) {
                    Ok(_) => n += 1,
                    Err(x) => failed = Some(x.code),
                }
            }
            if let Some(code) = failed {
                out.add(format!("명령 거절 {what} {code:?}"));
                (0..n).for_each(|_| drop(e.undo(0)));
                continue;
            }
            // 고치지 않은 문단의 줄이 받은 것과 다른가.
            let now = all_rows(paras(&e, s));
            let grown = now.len() as isize - was.len() as isize;
            let mut moved = (0, 0);
            for (k, l) in was.iter().enumerate() {
                let to = match k {
                    k if k < first => k,
                    k if k > last => (k as isize + grown) as usize,
                    _ => continue,
                };
                let there = now.get(to).cloned().unwrap_or_default();
                moved.0 += usize::from(there != *l);
                moved.1 += usize::from(cuts(&there) != cuts(l));
            }
            let after = under(&e);
            let lies = overlaps(&e, s);
            let saved = save(&mut e).map(|b| DocEngine::open(&b));
            let result = match &saved {
                Ok(Ok(again)) if again.page_count() == e.page_count() => "저장".to_string(),
                Ok(Ok(_)) => "저장(쪽 수 다름)".to_string(),
                Ok(Err(_)) => "다시 열지 못함".to_string(),
                Err(why) => format!("거절:{why}"),
            };
            let gone = unseen(&e, s);
            let (kept, missing) = saved.ok().and_then(|r| r.ok()).map_or((lies, gone), |again| (overlaps(&again, s), unseen(&again, s)));
            eprintln!("V {name} {s}.{h}.{i} {what}\t{hidden}>{gone}>{missing}");
            if gone.max(missing) > hidden {
                out.add(format!("{what} 글자가 사라진 자리"));
            }
            eprintln!("R {name} {s}.{h}.{i} {what}\t{result}\t이웃 {}/{}\t겹친 줄 {before}>{after}\t넓이 {}", moved.0, moved.1, (0..3).map(|k| format!("{}>{}>{}", lay[k], lies[k], kept[k])).collect::<Vec<_>>().join(" "));
            out.add(format!("{what} {}", result.split(':').next().unwrap_or("")));
            if moved.0 > 0 {
                out.add(format!("{what} 이웃의 줄이 바뀐 자리"));
            }
            if moved.1 > 0 {
                out.add(format!("{what} 이웃의 줄 나눔이 바뀐 자리"));
            }
            if (0..3).any(|k| lies[k].max(kept[k]) > lay[k] + 4) {
                out.add(format!("{what} 그림에 겹친 넓이가 늘어난 자리"));
            }
            if after > before {
                out.add(format!("{what} 그림에 겹친 줄이 늘어난 자리"));
            }
            for _ in 0..n {
                if !matches!(e.undo(0), Ok(Some(_))) {
                    out.bad(format!("{what} 되돌리기 안 됨"));
                }
            }
            let back = all_rows(paras(&e, s));
            let same = back == was;
            out.add(format!("{what} 되돌린 줄 {}", if same { "같음" } else { "다름" }));
            let ok = matches!(save(&mut e), Ok(b) if b == o);
            if !ok {
                eprintln!("U {name} {s}.{h}.{i} {what} 되돌린 저장본이 다름");
                out.add(format!("{what} 되돌린 저장본이 다름"));
            }
            if !same || !ok {
                e = DocEngine::open(o).expect("다시 열기");
                if e.ensure_base_for_test().is_err() || e.put_picture(png_bytes(20, 20)).is_err() {
                    return out;
                }
            }
        }
    }
    out
}

fn run(dir: &Path, ext: &str, total: &mut Out) {
    let stride = env_usize("BITGEUL_FORMAT_STRIDE").unwrap_or(10).max(1);
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(120) as u64;
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (k, n) = v.split_once('/')?;
        Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(k, n)| k < n)
    });
    let mut files = Vec::new();
    collect(dir, ext, &mut files);
    files.sort();
    for (n, (i, path)) in files.into_iter().enumerate().step_by(stride).enumerate() {
        if shard.is_some_and(|(k, m)| n % m != k) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let (tx, rx) = mpsc::channel();
        let name = format!("{ext}#{i}");
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_doc(&bytes, &name))));
            })
            .expect("스레드");
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(Ok(r)) => {
                for (k, n) in r.counts {
                    *total.counts.entry(format!("{ext} {k}")).or_default() += n;
                }
                for (k, n) in r.bad {
                    eprintln!("BAD {ext}#{i} {k} {n}");
                    *total.bad.entry(format!("{ext} {k}")).or_default() += n;
                }
            }
            Ok(Err(_)) => {
                eprintln!("BAD {ext}#{i} 패닉");
                total.bad(format!("{ext} 패닉"));
            }
            Err(_) => {
                eprintln!("시간 넘김 {ext}#{i}");
                total.add(format!("{ext} 시간 넘김"));
            }
        }
    }
}

#[test]
#[ignore = "그림 옆 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn beside_gate() {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let mut total = Out::default();
    for ext in formats.split(',') {
        run(Path::new(&dir), ext.trim(), &mut total);
    }
    for (k, n) in &total.counts {
        eprintln!("SUM\t{k}\t{n}");
    }
    for (k, n) in &total.bad {
        eprintln!("BADSUM\t{k}\t{n}");
    }
    assert!(total.bad.is_empty(), "기준 어김 {}건", total.bad.values().sum::<usize>());
}
