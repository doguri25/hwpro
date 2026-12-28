//! 저장 검증이 받은 메모를 본다(`memo_walk`, `VerifyFailure::Memos`). 메모는 글이 아니라 필드라서, 메모가 통째로 빠진 저장본도 문단 글과
//! 모양은 화면과 같다.
//! `cargo test -p bitgeul-core --all-features --test memo_verify`
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{memo_walk, open_core, verify, Need};
use bitgeul_core::protocol::{CellRange, CellStep, CharProps, DocFormat, EditCmd, TableRef, TextPos};
use bitgeul_core::testkit::memo_link_fixture;
use rhwp::model::control::{Control, Field};
use rhwp::model::paragraph::Paragraph;
use rhwp::parser::tags::FIELD_UNKNOWN;
use rhwp::DocumentCore;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn is_memo(c: &Control) -> bool {
    matches!(c, Control::Field(f) if f.command.starts_with("MEMO/"))
}

fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    core.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 메모가 걸린 문단: 본문 문단 0(쓴 이 "홍길동", 0..2, 글 두 문단)과 표의 칸 1(쓴 이 없음, 0..2, 글 한 문단).
fn host(core: &mut DocumentCore, cell: bool) -> &mut Paragraph {
    let list = &mut core.document_mut().sections[0].paragraphs;
    if !cell {
        return &mut list[0];
    }
    let table = list[1].controls.iter_mut().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None });
    &mut table.expect("표").cells[1].paragraphs[0]
}

fn memo(core: &mut DocumentCore, cell: bool) -> &mut Field {
    let c = host(core, cell).controls.iter_mut().find(|c| is_memo(c));
    let Some(Control::Field(f)) = c else { panic!("메모") };
    f
}

/// 받은 문서 넷: hwp·hwpx, 메모 필드의 표지가 한/글의 것(`%unk`)과 옛것(`%%me`).
fn received() -> Vec<(String, bool, Vec<u8>)> {
    let mut out = Vec::new();
    for hwpx in [false, true] {
        let o = memo_link_fixture(hwpx);
        let mut core = open_core(&o).expect("열기");
        for cell in [false, true] {
            memo(&mut core, cell).ctrl_id = FIELD_UNKNOWN;
        }
        out.push((format!("hwpx={hwpx} %unk"), hwpx, export(core, hwpx)));
        out.push((format!("hwpx={hwpx} %%me"), hwpx, o));
    }
    out
}

/// 본문의 메모가 각주도 함께 감싼 문서들: 각주가 걸린 글의 가운데에 있는 것과, 글 없이 각주만 걸린 것.
fn around_a_note() -> Vec<(String, bool, Vec<u8>)> {
    let mut out = Vec::new();
    for (name, hwpx, o) in received() {
        for (what, at) in [("가운데의 각주", 1), ("각주만", 0)] {
            let mut core = open_core(&o).expect("열기");
            core.insert_footnote_native(0, 0, at).expect("각주 넣기");
            let p = host(&mut core, false);
            let memo = p.controls.iter().position(is_memo).expect("메모");
            let note = p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주");
            assert!(note > memo, "{name} {what}: 각주가 메모 앞에 있음");
            let r = p.field_ranges.iter_mut().find(|r| r.control_idx == memo).expect("범위");
            r.inner_slot_count = note - memo;
            if what == "각주만" {
                r.end_char_idx = 0;
                p.char_offsets[..2].iter_mut().for_each(|o| *o += 8);
            }
            let file = export(core, hwpx);
            let mut again = open_core(&file).expect("다시 열기");
            let r = &host(&mut again, false).field_ranges[0];
            assert_eq!((r.start_char_idx, r.end_char_idx, r.inner_slot_count), (0, if at == 0 { 0 } else { 2 }, 1), "{name} {what}");
            out.push((format!("{name} {what}"), hwpx, file));
        }
    }
    out
}

/// 끝 표지나 시작 표지가 있던 글자부터 뒤를 8칸씩 `by`만큼 민다.
fn shift(p: &mut Paragraph, from: usize, by: i32) {
    p.char_offsets.iter_mut().skip(from).for_each(|o| *o = o.checked_add_signed(8 * by).expect("칸"));
}

/// 메모 필드를 표지째 없앤다. 걸린 글은 남는다.
fn drop_memo(p: &mut Paragraph) {
    let i = p.controls.iter().position(is_memo).expect("메모");
    let k = p.field_ranges.iter().position(|r| r.control_idx == i).expect("범위");
    let r = p.field_ranges.remove(k);
    p.controls.remove(i);
    if i < p.ctrl_data_records.len() {
        p.ctrl_data_records.remove(i);
    }
    p.field_ranges.iter_mut().filter(|r| r.control_idx > i).for_each(|r| r.control_idx -= 1);
    shift(p, r.start_char_idx, -1);
    shift(p, r.end_char_idx, -1);
    p.char_count -= 16;
}

/// 메모가 걸린 글의 끝을 한 글자 앞으로 당긴다.
fn pull_end(p: &mut Paragraph) {
    let i = p.controls.iter().position(is_memo).expect("메모");
    let r = p.field_ranges.iter_mut().find(|r| r.control_idx == i).expect("범위");
    r.end_char_idx -= 1;
    let end = r.end_char_idx;
    p.char_offsets[end] += 8;
}

/// 메모가 걸린 글의 시작을 한 글자 뒤로 민다.
fn push_start(p: &mut Paragraph) {
    let i = p.controls.iter().position(is_memo).expect("메모");
    let r = p.field_ranges.iter_mut().find(|r| r.control_idx == i).expect("범위");
    let start = r.start_char_idx;
    r.start_char_idx += 1;
    p.char_offsets[start] -= 8;
}

fn rename(f: &mut Field, from: &str, to: &str) {
    assert!(f.command.contains(from));
    f.command = f.command.replace(from, to);
    // hwpx는 받은 인자 목록을 그대로 다시 쓴다.
    f.raw_parameters_xml = f.raw_parameters_xml.take().map(|x| x.replace(from, to));
}

type Harm = (&'static str, fn(&mut DocumentCore), &'static str);

/// 저장본을 망가뜨리는 길과 나와야 할 까닭. 순번은 문서 차례(본문 0, 칸 1)다.
const HARMS: [Harm; 14] = [
    ("그대로", |_| {}, "Ok"),
    ("본문의 메모를 뺌", |c| drop_memo(host(c, false)), "Memos { index: 0 }"),
    ("칸의 메모를 뺌", |c| drop_memo(host(c, true)), "Memos { index: 1 }"),
    ("글 한 자", |c| memo(c, false).memo_paragraphs[0].text = "첫 매모".into(), "Memos { index: 0 }"),
    ("둘째 문단의 글 한 자", |c| memo(c, false).memo_paragraphs[1].text = "둘째 즐".into(), "Memos { index: 0 }"),
    ("칸 메모의 글 한 자", |c| memo(c, true).memo_paragraphs[0].text = "칸 매모".into(), "Memos { index: 1 }"),
    ("글이 모두 빠짐", |c| memo(c, false).memo_paragraphs.iter_mut().for_each(|p| *p = Paragraph::new_empty()), "Memos { index: 0 }"),
    ("문단 하나가 빠짐", |c| drop(memo(c, false).memo_paragraphs.pop()), "Memos { index: 0 }"),
    ("두 메모의 글이 바뀜", |c| {
        let a = std::mem::take(&mut memo(c, false).memo_paragraphs);
        let b = std::mem::replace(&mut memo(c, true).memo_paragraphs, a);
        memo(c, false).memo_paragraphs = b;
    }, "Memos { index: 0 }"),
    ("쓴 이 한 자", |c| rename(memo(c, false), "홍길동", "홍길둥"), "Memos { index: 0 }"),
    ("쓴 이가 빠짐", |c| rename(memo(c, false), "홍길동", ""), "Memos { index: 0 }"),
    ("걸린 글의 끝", |c| pull_end(host(c, false)), "Memos { index: 0 }"),
    ("걸린 글의 시작", |c| push_start(host(c, false)), "Memos { index: 0 }"),
    ("칸에 걸린 글의 끝", |c| pull_end(host(c, true)), "Memos { index: 1 }"),
];

/// 메모와 떨어진 문단에 글을 넣어 저장한 것에서 메모만 망가뜨린다. 화면 값은 고친 문서의 것이고, R1도 저장본과 똑같이 틀렸다(rhwp가
/// 흘린 것은 두 쪽에 똑같이 나타난다).
#[test]
fn a_saved_file_whose_memos_differ_is_refused() {
    let mut bad = Vec::new();
    for (name, hwpx, o) in received() {
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[EditCmd::InsertText { at: body(4, 0), text: "새 ".into() }], 0).expect("넣기");
        let snap = e.export_for_save().expect("내보내기");
        let saved = snap.merged().expect("병합");
        snap.check(&saved).expect("검증");
        // hwpx는 쓴 이를 명령과 인자에 따로 적는다. 인자만 틀려도 거른다(hwp에는 인자가 없어 그대로다).
        let named: Harm = ("인자의 쓴 이", |c| {
            let f = memo(c, false);
            f.raw_parameters_xml = f.raw_parameters_xml.take().map(|x| x.replace("\"Author\">홍길동<", "\"Author\">홍길둥<"));
        }, if hwpx { "Memos { index: 0 }" } else { "Ok" });
        for (what, harm, want) in HARMS.into_iter().chain([named]) {
            let mut core = open_core(&saved).expect("다시 열기");
            harm(&mut core);
            let file = export(core, hwpx);
            let got = match verify(&file, &file, &snap.text, &snap.pictures, &snap.shapes) {
                Ok(_) => "Ok".to_string(),
                Err(e) => format!("{e:?}"),
            };
            if got != want {
                bad.push(format!("{name} {what}: {got}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 메모가 걸린 글 안과 앞뒤, 메모가 있는 칸과 표를 여러 길로 고쳐도 저장된다. 저장본의 메모는 화면의 것과 같다.
#[test]
fn editing_around_a_memo_still_saves() {
    let cell = |k: u32, offset| TextPos { cell: vec![CellStep { control: 0, cell: k, para: 0 }], ..body(1, offset) };
    let table = TableRef { section: 0, para: 1, control: 0, cell: vec![] };
    let put = |at: TextPos, text: &str| EditCmd::InsertText { at, text: text.into() };
    let bold = CharProps { bold: Some(true), ..CharProps::default() };
    let row = CellRange { top: 0, left: 0, bottom: 0, right: 1 };
    // 메모가 있는 문단(본문)과 칸의 글자 사이마다.
    let mut near = Vec::new();
    for k in 0..=3 {
        near.extend([put(body(0, k), "글"), put(body(0, k), "\n"), EditCmd::SplitParagraph { at: body(0, k) }]);
        near.extend([EditCmd::PageBreak { at: body(0, k), on: true }, EditCmd::MakeNote { at: body(0, k), after: None }]);
        if k <= 2 {
            near.extend([put(cell(1, k), "글"), EditCmd::SplitParagraph { at: cell(1, k) }]);
        }
    }
    let far = [
        put(body(0, 5), "먼 뒤"),
        EditCmd::DeleteRange { from: body(0, 0), to: body(0, 1) },
        EditCmd::DeleteRange { from: body(0, 1), to: body(0, 4) },
        EditCmd::DeleteRange { from: body(0, 0), to: body(0, 2) },
        EditCmd::DeleteRange { from: body(0, 4), to: body(3, 2) },
        EditCmd::ReplaceRange { start: body(0, 0), end: body(0, 2), text: "새말".into(), expect: "메모".into() },
        EditCmd::JoinWithPrevious { at: body(4, 0) },
        EditCmd::FormatChars { start: body(0, 1), end: body(0, 3), props: bold.clone() },
        EditCmd::FormatChars { start: cell(1, 0), end: cell(1, 1), props: bold },
        EditCmd::SetPageNumber { section: 0, pos: 5, style: 0, dash: false, para: None },
        EditCmd::TableInsertRow { table: table.clone(), row: 0, below: false },
        EditCmd::TableInsertCol { table: table.clone(), col: 0, right: false },
        EditCmd::TableDeleteCols { table: table.clone(), left: 0, right: 0 },
        EditCmd::TableDeleteRows { table: table.clone(), top: 0, bottom: 0 },
        EditCmd::TableMerge { table: table.clone(), range: row },
        EditCmd::TableDelete { table },
        EditCmd::MakeNote { at: cell(1, 1), after: None },
    ];
    let (mut bad, mut blocked) = (Vec::new(), Vec::new());
    // 표지는 지금 한/글의 것만 본다(옛 표지와 길이 같다).
    let docs = received().into_iter().chain(around_a_note()).filter(|d| d.0.contains("%unk"));
    for (name, _, o) in docs {
        let far = if name.contains("각주") { &[][..] } else { &far[..] };
        for cmd in near.iter().chain(far) {
            let mut e = DocEngine::open(&o).expect("열기");
            let what = format!("{name} {cmd:?}");
            if let Err(x) = e.apply(std::slice::from_ref(cmd), 0) {
                blocked.push(format!("{what}: {:?}", x.code));
                continue;
            }
            let snap = e.export_for_save().expect("내보내기");
            let bytes = snap.merged().unwrap_or_else(|x| panic!("{what}: {x}"));
            match snap.check(&bytes) {
                Err(x) => {
                    let place = |w: Vec<String>| w.into_iter().map(|l| l.lines().next().unwrap_or("").to_string()).collect::<Vec<_>>();
                    let (screen, file) = (place(snap.shapes.layout.memos.clone()), place(memo_walk(&open_core(&bytes).expect("저장본 열기"))));
                    bad.push(format!("{what}: {x} 화면 {screen:?} 저장본 {file:?}"));
                }
                Ok(()) => {
                    let brief = |e: &mut DocEngine| {
                        let memos = e.memos().expect("메모").memos;
                        memos.into_iter().map(|m| (m.author, m.text, m.quote, m.start, m.end)).collect::<Vec<_>>()
                    };
                    if brief(&mut e) != brief(&mut DocEngine::open(&bytes).expect("저장본 열기")) {
                        bad.push(format!("{what}: 저장본의 메모가 다름"));
                    }
                }
            }
        }
    }
    assert!(blocked.is_empty(), "{blocked:#?}");
    assert!(bad.is_empty(), "{bad:#?}");
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|e| ["hwp", "hwpx"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
            out.push(p);
        }
    }
}

/// 열린 본문 문단과 표 칸 문단(글이 있는 것)의 첫 자리.
fn spots(e: &mut DocEngine) -> Vec<TextPos> {
    let base = e.ensure_base_for_test().expect("기준");
    let mut out = Vec::new();
    for (s, section) in e.core_for_test().document().sections.iter().enumerate() {
        for (i, p) in section.paragraphs.iter().enumerate() {
            let at = TextPos { section: s as u32, para: i as u32, offset: 0, cell: vec![] };
            if !p.text.is_empty() && !base.lock_at(at.section, at.para, &[], Need::Text) {
                out.push(at.clone());
            }
            for (c, control) in p.controls.iter().enumerate() {
                let Control::Table(t) = control else { continue };
                for (k, cell) in t.cells.iter().enumerate() {
                    let step = |q| vec![CellStep { control: c as u32, cell: k as u32, para: q as u32 }];
                    let open = |q: &usize| !cell.paragraphs[*q].text.is_empty() && !base.lock_at(at.section, at.para, &step(*q), Need::Text);
                    out.extend((0..cell.paragraphs.len()).filter(open).map(|q| TextPos { cell: step(q), ..at.clone() }));
                }
            }
        }
    }
    out
}

/// 메모가 든 문서마다 열린 자리(고르게 `BITGEUL_GATE_SPOTS`곳, 기본 40)에서 글을 넣고, 넣었다가 되돌리고, 나누어 제품과 같은 길로 저장해 본다.
/// 결과를 한 줄씩 찍어 옛 코드와 새 코드의 답을 견준다. 문서의 이름과 내용은 찍지 않는다.
#[test]
#[ignore = "메모가 든 표본: BITGEUL_CORPUS_DIR(쉼표로 여럿)가 있을 때 --ignored로 돌린다"]
fn corpus_memo_gate() {
    let Ok(dirs) = std::env::var("BITGEUL_CORPUS_DIR") else { return eprintln!("BITGEUL_CORPUS_DIR 없음: 건너뜀") };
    let most: usize = std::env::var("BITGEUL_GATE_SPOTS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let mut files = Vec::new();
    dirs.split(',').for_each(|d| collect(Path::new(d), &mut files));
    files.sort();
    let (mut docs, mut refused) = (0, 0);
    for (n, path) in files.iter().enumerate() {
        let bytes = std::fs::read(path).expect("읽기");
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Ok(Ok(mut e)) = std::panic::catch_unwind(|| DocEngine::open(&bytes)) else { continue };
        let memos = e.memos().map_or(0, |m| m.total);
        if memos == 0 {
            continue;
        }
        let what = format!("{ext} {n} 메모 {memos}");
        if !e.editability().editable || e.ensure_base_for_test().is_err() {
            println!("{what}: 보기만");
            continue;
        }
        assert_eq!(e.format() == DocFormat::Hwpx, ext == "hwpx");
        docs += 1;
        let all = spots(&mut e);
        let take = most.min(all.len());
        let mut line = String::new();
        let mut run = |scene: &str, at: Option<&TextPos>, i: usize| {
            let mut e = DocEngine::open(&bytes).expect("열기");
            let done = match (scene, at) {
                ("넣기" | "넣고 되돌리기", Some(at)) => e.apply(&[EditCmd::InsertText { at: at.clone(), text: "가".into() }], 0).map(drop),
                ("나누기", Some(at)) => e.apply(&[EditCmd::SplitParagraph { at: TextPos { offset: 1, ..at.clone() } }], 0).map(drop),
                _ => Ok(()),
            };
            if let Err(x) = done {
                line.push_str(&format!(" [{scene} {i}: 막힘 {:?}]", x.code));
                return;
            }
            if scene == "넣고 되돌리기" {
                e.undo(0).expect("되돌리기");
            }
            let snap = e.export_for_save().expect("내보내기");
            match snap.merged().and_then(|b| snap.check(&b).map(|()| b)) {
                Ok(b) if matches!(scene, "고치지 않음" | "넣고 되돌리기") && b != bytes => line.push_str(&format!(" [{scene} {i}: 받은 바이트와 다름]")),
                Ok(_) => line.push_str(&format!(" [{scene} {i}: 저장]")),
                Err(x) => {
                    refused += 1;
                    line.push_str(&format!(" [{scene} {i}: 거절 {x}]"));
                }
            }
        };
        run("고치지 않음", None, 0);
        for i in 0..take {
            let at = &all[i * all.len() / take];
            ["넣기", "넣고 되돌리기", "나누기"].iter().for_each(|s| run(s, Some(at), i));
        }
        println!("{what} 자리 {take}/{}:{line}", all.len());
    }
    println!("==== 메모가 든 고칠 수 있는 문서 {docs}, 거절 {refused} ====");
}
