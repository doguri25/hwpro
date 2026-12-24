//! 문단 안 줄 나눔 관문: hwp·hwpx 표본의 본문과 칸에서 글 가운데에 줄 나눔을 넣어 제품 저장 길로 저장해 보고, 되돌려 받은 바이트와
//! 견준다. 메모와 링크를 읽는 것도 함께 돌려 본다(읽기만, 숫자만).
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test break_gate -- --ignored --nocapture`
//!
//! 환경 변수는 `brush_gate`와 같다: `BITGEUL_CORPUS_DIR`(없으면 통과), `BITGEUL_CORPUS_SHARD`(`k/n`), `BITGEUL_FORMAT_STRIDE`(기본 10),
//! `BITGEUL_CORPUS_DOC_SECS`(기본 120), `BITGEUL_GATE_FORMATS`(기본 `hwp,hwpx`). 남의 문서이므로 형식과 순번, 숫자만 찍는다.
//!
//! 기준(어기면 실패): ① 줄 나눔이 글에 하나 늘고 문단 수는 그대로다. ② 저장이 되고 다시 연 글이 같다. 저장이 거절되면 같은 자리에 글자
//! 하나를 넣은 것도 거절된다. ③ 되돌린 저장본은 받은 바이트와 같다. ④ 메모와 링크를 읽어도 저장본이 받은 바이트와 같다. ⑤ 패닉이 없다.
//!
//! `mark_gate`는 책갈피처럼 글자를 차지하지 않는 표시가 커서 뒤에 있는 문단에서 Enter를 쳐 본다: 저장이 되고(글자 하나를 넣은 것이 저장되는
//! 문서라면), 글자마다의 모양이 모형과 저장본에서 그대로이고, 되돌리면 표의 높이와 저장본이 처음과 같다. 다르면 처음 갈리는 곳을 센다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain};
use bitgeul_core::preserve::{merge, text_walk, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, TextPos};
use bitgeul_core::session::WORKER_STACK_BYTES;
use rhwp::model::control::{Control, FieldType};
use rhwp::model::document::Document;
use rhwp::model::hyperlink::{command_bookmark, command_uri};
use rhwp::model::paragraph::Paragraph;
use rhwp::paint::RenderProfile;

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

/// 오류의 이름만(값에는 글이 들 수 있다).
fn short(x: &impl std::fmt::Debug) -> String {
    let s = format!("{x:?}");
    s.split([' ', '(', '{']).next().unwrap_or("").to_string()
}

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code))?;
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map_err(|x| short(&x))?;
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).map_err(|x| short(&x))?;
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).map_err(|x| short(&x))?;
    Ok(out)
}

#[derive(Default)]
struct Out {
    counts: BTreeMap<String, usize>,
    bad: Vec<String>,
}

impl Out {
    fn add(&mut self, k: impl Into<String>, n: usize) {
        *self.counts.entry(k.into()).or_default() += n;
    }
}

/// 잠기지 않은 문단의 글 가운데: 본문 둘, 칸 둘까지.
fn spots(e: &mut DocEngine) -> Vec<TextPos> {
    let (mut body, mut cells) = (Vec::new(), Vec::new());
    for (s, sec) in e.core_for_test().document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let at = |n: usize, cell| TextPos { section: s as u32, para: p as u32, offset: n as u32 / 2, cell };
            let n = para.text.chars().count();
            if n > 1 {
                body.push(at(n, vec![]));
            }
            for (ci, c) in para.controls.iter().enumerate() {
                let Control::Table(t) = c else { continue };
                for (cj, cell) in t.cells.iter().enumerate() {
                    for (k, cp) in cell.paragraphs.iter().enumerate() {
                        let n = cp.text.chars().count();
                        if n > 1 {
                            cells.push(at(n, vec![CellStep { control: ci as u32, cell: cj as u32, para: k as u32 }]));
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for v in [body, cells] {
        let mut got = 0;
        for at in v.into_iter().take(200) {
            if got == 2 {
                break;
            }
            if !e.pos_locked_for_test(&at).unwrap_or(true) {
                out.push(at);
                got += 1;
            }
        }
    }
    out
}

fn insert(at: &TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: text.into() }
}

fn breaks(core: &rhwp::DocumentCore) -> usize {
    text_walk(core).iter().map(|t| t.matches('\n').count()).sum()
}

fn run_doc(o: &[u8]) -> Out {
    let mut out = Out::default();
    let Ok(mut e) = DocEngine::open(o) else {
        out.add("열지 못함", 1);
        return out;
    };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable || e.ensure_base_for_test().is_err() {
        out.add("보기만", 1);
        return out;
    }
    out.add("문서", 1);
    let (paras, had) = (text_walk(e.core_for_test()).len(), breaks(e.core_for_test()));
    let mut done = Vec::new();
    for at in spots(&mut e) {
        let kind = if at.cell.is_empty() { "본문" } else { "칸" };
        match e.apply(&[insert(&at, "\n")], 0) {
            Ok(r) => {
                out.add(format!("넣음 {kind}"), 1);
                if r.caret.pos != (TextPos { offset: at.offset + 1, ..at.clone() }) {
                    out.bad.push(format!("{kind}: 커서 자리"));
                }
                if r.caret.rect.is_none() {
                    out.add(format!("커서 네모 없음 {kind}"), 1);
                }
                done.push(at);
            }
            Err(x) => out.add(format!("{kind} 거절 {:?}", x.code), 1),
        }
    }
    if text_walk(e.core_for_test()).len() != paras || breaks(e.core_for_test()) != had + done.len() {
        out.bad.push("문단이나 줄 나눔 수".into());
    }
    if !done.is_empty() {
        match save(&mut e) {
            Ok(b) => match DocEngine::open(&b) {
                Ok(again) if text_walk(again.core_for_test()) == text_walk(e.core_for_test()) => out.add("저장", 1),
                _ => out.bad.push("다시 연 글이 다름".into()),
            },
            Err(why) => {
                let mut plain = DocEngine::open(o).expect("다시 열기");
                for at in &done {
                    let _ = plain.apply(&[insert(at, "가")], 0);
                }
                match save(&mut plain) {
                    Err(w) => out.add(format!("거절 {why}(글자도 {w})"), 1),
                    Ok(_) => out.bad.push(format!("거절 {why}: 글자는 저장된다")),
                }
            }
        }
    }
    for _ in 0..done.len() {
        if !matches!(e.undo(0), Ok(Some(_))) {
            out.bad.push("되돌리기 안 됨".into());
            return out;
        }
    }
    // 메모와 링크.
    match e.memos() {
        Ok(m) if m.total > 0 => {
            out.add("메모 든 문서", 1);
            out.add("메모", m.total as usize);
            out.add("자리를 아는 메모", m.memos.iter().filter(|m| m.start.is_some()).count());
            out.add("글이 있는 메모", m.memos.iter().filter(|m| !m.text.is_empty()).count());
            out.add("단 사람이 있는 메모", m.memos.iter().filter(|m| !m.author.is_empty()).count());
        }
        Ok(_) => {}
        Err(x) => out.bad.push(format!("메모 {:?}", x.code)),
    }
    for page in 0..e.page_count().min(5) {
        let links = e.core_for_test().build_page_layer_tree_with_profile(page, RenderProfile::Screen);
        let Ok(links) = links.and_then(|t| e.core_for_test().pdf_links_in_layer_tree(&t)) else {
            out.add("링크를 못 읽은 쪽", 1);
            continue;
        };
        for l in links {
            let (x, y) = (l.rect.x + l.rect.width / 2.0, l.rect.y + l.rect.height / 2.0);
            match e.link_at(page, x as f32, y as f32) {
                Ok(Some(a)) if bitgeul_core::link::openable(&a).is_some() => out.add("여는 링크 네모", 1),
                Ok(Some(_)) => out.add("보이기만 하는 링크 네모", 1),
                Ok(None) => out.add("찾지 못한 링크 네모", 1),
                Err(x) => out.bad.push(format!("링크 {:?}", x.code)),
            }
        }
    }
    for (at, address) in aside_links(&e).into_iter().take(ASIDE_MAX) {
        let sel = e.select(&at, &TextPos { offset: at.offset + 1, ..at.clone() });
        let Some(r) = sel.ok().and_then(|s| s.rects.first().copied()) else {
            out.add("각주·머리말 링크: 네모가 없음", 1);
            continue;
        };
        match e.link_at(r.page, r.x + r.width / 2.0, r.y + r.height / 2.0) {
            Ok(Some(a)) if a == address => out.add("각주·머리말 링크 찾음", 1),
            // 같은 자리에 다른 것이 겹쳐 그려졌다.
            Ok(Some(_)) => out.add("각주·머리말 링크: 다른 주소", 1),
            Ok(None) => out.add("각주·머리말 링크 못 찾음", 1),
            Err(x) => out.bad.push(format!("각주 링크 {:?}", x.code)),
        }
    }
    match save(&mut e) {
        Ok(b) if b == o => out.add("되돌림 같음", 1),
        Ok(_) => out.bad.push("되돌린 저장본이 다름".into()),
        Err(w) => out.add(format!("되돌린 저장 거절 {w}"), 1),
    }
    out
}

/// 한 문서에서 물어보는 각주·머리말·꼬리말 링크 수의 상한.
const ASIDE_MAX: usize = 150;

/// 각주·머리말·꼬리말(본문 문단과 본문 최상위 표의 칸에 달린 것)의 문단에 걸린 링크: 첫 글자의 자리와 주소.
fn aside_links(e: &DocEngine) -> Vec<(TextPos, String)> {
    fn links(paras: &[Paragraph], at: &TextPos, out: &mut Vec<(TextPos, String)>) {
        for (i, p) in paras.iter().enumerate() {
            for r in p.field_ranges.iter().filter(|r| r.start_char_idx < r.end_char_idx) {
                let Some(Control::Field(f)) = p.controls.get(r.control_idx) else { continue };
                let address = command_uri(&f.command);
                if f.field_type != FieldType::Hyperlink || address.is_empty() || command_bookmark(&f.command).is_some() {
                    continue;
                }
                let mut pos = TextPos { offset: r.start_char_idx as u32, ..at.clone() };
                pos.cell.last_mut().expect("안쪽 걸음").para = i as u32;
                out.push((pos, address));
            }
        }
    }
    fn host(p: &Paragraph, at: &TextPos, out: &mut Vec<(TextPos, String)>) {
        for (c, control) in p.controls.iter().enumerate() {
            let step = |cell: usize, para: usize| {
                let mut pos = at.clone();
                pos.cell.push(CellStep { control: c as u32, cell: cell as u32, para: para as u32 });
                pos
            };
            match control {
                Control::Header(h) => links(&h.paragraphs, &step(0, 0), out),
                Control::Footer(f) => links(&f.paragraphs, &step(0, 0), out),
                Control::Footnote(n) => links(&n.paragraphs, &step(0, 0), out),
                Control::Table(t) if at.cell.is_empty() => {
                    for (k, cell) in t.cells.iter().enumerate() {
                        cell.paragraphs.iter().enumerate().for_each(|(q, p)| host(p, &step(k, q), out));
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for (s, section) in e.core_for_test().document().sections.iter().enumerate() {
        for (i, p) in section.paragraphs.iter().enumerate() {
            host(p, &TextPos { section: s as u32, para: i as u32, offset: 0, cell: vec![] }, &mut out);
        }
    }
    out
}

/// 한 문서에서 Enter를 쳐 보는 문단 수의 상한.
const MARKS_MAX: usize = 6;

/// rhwp의 문단 나누기가 뒤 글과 함께 옮기지 않는 컨트롤의 이름.
fn left_behind(p: &Paragraph, i: usize) -> Option<&'static str> {
    Some(match &p.controls[i] {
        Control::Bookmark(_) => "책갈피",
        Control::IndexMark(_) => "찾아보기",
        Control::HiddenComment(_) => "숨은 설명",
        Control::NewNumber(_) => "새 번호",
        Control::PageNumberPos(_) => "쪽 번호",
        Control::PageHide(_) => "감추기",
        Control::PageNumCtrl(_) => "홀짝",
        Control::Header(_) | Control::Footer(_) => "머리말·꼬리말",
        Control::ColumnDef(_) => "단",
        Control::SectionDef(_) => "구역",
        Control::Unknown(_) => "모르는 것",
        Control::Field(_) if !p.field_ranges.iter().any(|r| r.control_idx == i) => "범위 없는 필드",
        _ => return None,
    })
}

/// 표시가 커서 뒤에 있게 되는 자리(첫 표시의 한 글자 앞)와 그 표시들의 이름: 본문과 본문 최상위 표의 칸.
fn mark_spots(doc: &Document) -> Vec<(TextPos, Vec<&'static str>)> {
    fn look(p: &Paragraph, at: TextPos, out: &mut Vec<(TextPos, Vec<&'static str>)>) {
        let marks: Vec<_> = p.control_text_positions().into_iter().enumerate().filter(|(_, x)| *x > 0).filter_map(|(i, x)| Some((x, left_behind(p, i)?))).collect();
        if let Some(first) = marks.iter().map(|m| m.0).min() {
            out.push((TextPos { offset: first as u32 - 1, ..at }, marks.into_iter().map(|m| m.1).collect()));
        }
    }
    let mut out = Vec::new();
    for (s, sec) in doc.sections.iter().enumerate() {
        for (i, p) in sec.paragraphs.iter().enumerate() {
            let at = |cell| TextPos { section: s as u32, para: i as u32, offset: 0, cell };
            look(p, at(vec![]), &mut out);
            for (c, control) in p.controls.iter().enumerate() {
                let Control::Table(t) = control else { continue };
                for (k, cell) in t.cells.iter().enumerate() {
                    for (q, p) in cell.paragraphs.iter().enumerate() {
                        look(p, at(vec![CellStep { control: c as u32, cell: k as u32, para: q as u32 }]), &mut out);
                    }
                }
            }
        }
    }
    out
}

/// `at`이 든 그릇의 글자마다 모양 번호(문단 경계는 빼고 잇는다).
fn letters(e: &DocEngine, at: &TextPos) -> Vec<(char, u32)> {
    let host = &e.core_for_test().document().sections[at.section as usize].paragraphs;
    let paras = match at.cell.first() {
        None => host,
        Some(step) => match &host[at.para as usize].controls[step.control as usize] {
            Control::Table(t) => &t.cells[step.cell as usize].paragraphs,
            _ => return Vec::new(),
        },
    };
    let shape = |p: &Paragraph, x: u32| p.char_shapes.iter().take_while(|r| r.start_pos <= x).last().map_or(0, |r| r.char_shape_id);
    paras.iter().flat_map(|p| p.text.chars().zip(p.char_offsets.iter().map(|x| shape(p, *x)))).collect()
}

/// `at`이 든 표(칸이면)의 높이와, 최상위 문단들과 그 칸의 문단들의 줄 자리.
type Laid = (Option<u32>, Vec<Vec<(i32, i32)>>);

fn laid(e: &DocEngine, at: &TextPos) -> Laid {
    let lines = |p: &Paragraph| p.line_segs.iter().map(|l| (l.vertical_pos, l.line_height)).collect::<Vec<_>>();
    let host = &e.core_for_test().document().sections[at.section as usize].paragraphs;
    let table = at.cell.first().and_then(|step| match &host[at.para as usize].controls[step.control as usize] {
        Control::Table(t) => Some((t, &t.cells[step.cell as usize].paragraphs)),
        _ => None,
    });
    let all = host.iter().chain(table.iter().flat_map(|t| t.1)).map(lines).collect();
    (table.map(|t| t.0.common.height), all)
}

/// 글자처럼 놓인 표의 칸인가.
fn in_inline_table(e: &DocEngine, at: &TextPos) -> bool {
    let host = &e.core_for_test().document().sections[at.section as usize].paragraphs[at.para as usize];
    at.cell.first().is_some_and(|step| matches!(&host.controls[step.control as usize], Control::Table(t) if t.common.treat_as_char))
}

/// 두 파일이 처음 갈리는 곳: 스트림이나 부분의 이름(번호는 빼고)과 그 안의 레코드 태그나 요소 이름.
fn why(o: &[u8], b: &[u8]) -> String {
    fn bare(name: &str) -> String {
        name.chars().filter(|c| !c.is_ascii_digit()).collect()
    }
    fn parts(z: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
        let mut z = zip::ZipArchive::new(Cursor::new(z)).ok()?;
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index(i).ok()?;
                let mut x = Vec::new();
                f.read_to_end(&mut x).ok()?;
                let name = f.name().ok()?.into_owned();
                Some((name, x))
            })
            .collect()
    }
    let hwpx = o.starts_with(b"PK");
    let (Some(x), Some(y)) = (if hwpx { (parts(o), parts(b)) } else { (cfb_streams(o).ok(), cfb_streams(b).ok()) }) else { return "읽지 못함".into() };
    if !x.keys().eq(y.keys()) {
        return "부분 목록".into();
    }
    let Some((name, _)) = x.iter().find(|(k, v)| y[*k] != **v) else { return "묶음 껍데기".into() };
    if hwpx {
        let (p, q) = (&x[name], &y[name]);
        let i = p.iter().zip(q).take_while(|(a, b)| a == b).count();
        let from = p[..i].iter().rposition(|c| *c == b'<').unwrap_or(0);
        let tag: String = p[from..].iter().skip(1).take_while(|c| c.is_ascii_alphabetic() || **c == b':' || **c == b'/').map(|c| *c as char).collect();
        return format!("{} <{tag}>", bare(name));
    }
    let recs = |s: &BTreeMap<String, Vec<u8>>| {
        let body = plain(s, name, compressed(s).ok()?).ok()?;
        let list: Vec<_> = parse_recs(&body).ok()?.into_iter().map(|r| (r.tag, body[r.start..r.end].to_vec())).collect();
        Some(list)
    };
    let (Some(p), Some(q)) = (recs(&x), recs(&y)) else { return bare(name) };
    let i = p.iter().zip(&q).take_while(|(a, b)| a == b).count();
    let tag = |l: &[(u16, Vec<u8>)]| l.get(i).map_or(0, |r| r.0);
    format!("{} 태그 {}/{}", bare(name), tag(&p), tag(&q))
}

fn mark_doc(o: &[u8]) -> Out {
    let mut out = Out::default();
    // 조판은 느리다. 표시가 없는 문서는 읽기만 하고 넘어간다.
    out.add("읽은 문서", 1);
    if rhwp::parser::parse_document(o).map_or(true, |d| mark_spots(&d).is_empty()) {
        return out;
    }
    let Ok(mut e) = DocEngine::open(o) else { return out };
    if !matches!(e.format(), DocFormat::Hwp | DocFormat::Hwpx) || !e.editability().editable || e.ensure_base_for_test().is_err() {
        return out;
    }
    let spots = mark_spots(e.core_for_test().document());
    out.add("표시가 글 뒤에 있는 문단", spots.len());
    out.add("그런 문서", usize::from(!spots.is_empty()));
    for kind in spots.iter().flat_map(|s| &s.1) {
        out.add(format!("종류 {kind}"), 1);
    }
    let mut tried = 0;
    for (at, _) in spots {
        if tried == MARKS_MAX {
            break;
        }
        if e.pos_locked_for_test(&at).unwrap_or(true) {
            out.add("잠긴 문단", 1);
            continue;
        }
        // 글자 하나를 넣은 것도 저장되지 않거나 되돌아오지 않는 문서는 이 일과 상관없다.
        let first = laid(&e, &at);
        let plain = |e: &mut DocEngine| -> Option<()> {
            e.apply(&[insert(&at, "가")], 0).ok()?;
            save(e).ok()?;
            e.undo(0).ok()??;
            (save(e).ok()? == o).then_some(())
        };
        if plain(&mut e).is_none() {
            out.add("글자를 넣어도 안 되는 문단", 1);
            let Ok(fresh) = DocEngine::open(o) else { return out };
            e = fresh;
            continue;
        }
        tried += 1;
        out.add("해 본 문단", 1);
        let before = letters(&e, &at);
        let was = laid(&e, &at);
        let inline = in_inline_table(&e, &at);
        out.add("글자처럼 놓인 표의 칸", usize::from(inline));
        out.add("글자 하나를 되돌림: 표 높이가 다름", usize::from(was.0 != first.0));
        out.add("글자 하나를 되돌림: 줄 자리가 다름", usize::from(was.1 != first.1));
        if let Err(x) = e.apply(&[EditCmd::SplitParagraph { at: at.clone() }], 0) {
            out.add(format!("Enter 거절 {:?}", x.code), 1);
            continue;
        }
        let mut good = letters(&e, &at) == before;
        if !good {
            out.add("Enter: 모형의 글자 모양이 다름", 1);
        }
        match save(&mut e) {
            Ok(b) if DocEngine::open(&b).is_ok_and(|x| letters(&x, &at) == before) => out.add("Enter: 저장 맞음", 1),
            Ok(_) => {
                good = false;
                out.add("Enter: 저장본의 글자 모양이 다름", 1);
            }
            Err(w) => {
                good = false;
                out.add(format!("Enter: 저장 거절 {w}"), 1);
            }
        }
        let undone = matches!(e.undo(0), Ok(Some(_)));
        let now = laid(&e, &at);
        if now.0 != was.0 {
            good = false;
            out.add("되돌림: 표 높이가 다름", 1);
        }
        out.add("되돌림: 줄 자리가 다름", usize::from(now.1 != was.1));
        match save(&mut e) {
            Ok(b) if undone && b == o => out.add("되돌림: 받은 바이트", 1),
            Ok(b) if undone => {
                good = false;
                out.add("되돌림: 바이트가 다름", 1);
                out.add(format!("다른 곳 {}", why(o, &b)), 1);
                let Ok(fresh) = DocEngine::open(o) else { return out };
                e = fresh;
            }
            other => {
                good = false;
                out.add(match other { Ok(_) => "되돌림: 되돌릴 것이 없음".into(), Err(w) => format!("되돌림: 저장 거절 {w}") }, 1);
                let Ok(fresh) = DocEngine::open(o) else { return out };
                e = fresh;
            }
        }
        if good {
            out.add("모두 맞음", 1);
        } else {
            out.bad.push("표시가 있는 문단의 Enter".into());
        }
    }
    out
}

fn run(dir: &Path, ext: &str, body: fn(&[u8]) -> Out, total: &mut Out) {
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
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&bytes))));
            })
            .expect("스레드");
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(Ok(r)) => {
                for (k, n) in r.counts {
                    total.add(format!("{ext} {k}"), n);
                }
                for b in r.bad {
                    eprintln!("BAD {ext}#{i} {b}");
                    total.bad.push(format!("{ext}#{i} {b}"));
                }
            }
            Ok(Err(_)) => {
                eprintln!("BAD {ext}#{i} 패닉");
                total.bad.push(format!("{ext}#{i} 패닉"));
            }
            Err(_) => total.add(format!("{ext} 시간 넘김"), 1),
        }
    }
}

#[test]
#[ignore = "줄 나눔 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn break_gate() {
    gate(run_doc);
}

#[test]
#[ignore = "표시가 있는 문단의 Enter 관문: BITGEUL_CORPUS_DIR가 있을 때 --ignored로 돌린다"]
fn mark_gate() {
    gate(mark_doc);
}

fn gate(body: fn(&[u8]) -> Out) {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let formats = std::env::var("BITGEUL_GATE_FORMATS").unwrap_or_else(|_| "hwp,hwpx".into());
    let mut total = Out::default();
    for ext in formats.split(',') {
        run(Path::new(&dir), ext.trim(), body, &mut total);
    }
    for (k, n) in &total.counts {
        eprintln!("SUM\t{k}\t{n}");
    }
    assert!(total.bad.is_empty(), "기준 어김 {}건", total.bad.len());
}

/// 표본 없이도 몸통이 돈다.
#[test]
fn break_gate_body_on_testkit() {
    for hwpx in [false, true] {
        let r = run_doc(&bitgeul_core::testkit::memo_link_fixture(hwpx));
        assert!(r.bad.is_empty(), "{:?}", r.bad);
        eprintln!("{:?}", r.counts);
        for k in ["넣음 본문", "넣음 칸", "저장", "메모 든 문서", "여는 링크 네모", "되돌림 같음"] {
            assert!(r.counts.contains_key(k), "hwpx={hwpx} {k}: {:?}", r.counts);
        }
    }
}

/// 글자처럼 놓인 표의 칸에 표시가 있는 문서로 `mark_gate`의 몸통이 돈다. 갈리는 곳을 말하는 것도 본다.
#[test]
fn mark_gate_body_on_testkit() {
    use bitgeul_core::testkit::{edit_fixture, inline_table, put_mark, EditFixture};
    use rhwp::model::control::Bookmark;

    let mut e = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기");
    let cell = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 2, para: 0 }] };
    put_mark(e.core_mut_for_test(), &cell(1), Control::Bookmark(Bookmark { name: "표시".into() }));
    for hwpx in [false, true] {
        let o = inline_table(&e.core_for_test().export_hwp_native().expect("내보내기"), hwpx);
        let r = mark_doc(&o);
        assert!(r.bad.is_empty(), "hwpx={hwpx} {:?}", r.counts);
        assert_eq!((r.counts["모두 맞음"], r.counts["글자처럼 놓인 표의 칸"], r.counts["되돌림: 줄 자리가 다름"]), (1, 1, 0), "hwpx={hwpx} {:?}", r.counts);
        let mut d = DocEngine::open(&o).expect("열기");
        d.apply(&[insert(&cell(0), "가")], 0).expect("넣기");
        let part = why(&o, &save(&mut d).expect("저장"));
        assert!(part.starts_with(if hwpx { "Contents/section.xml <" } else { "/BodyText/Section 태그 " }), "{part}");
    }
}
