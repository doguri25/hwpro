//! 안쪽만 열린 본문 문단의 미주(hwpx). 수식이 든 문단은 rhwp가 한/글과 다르게 다시 써서 통째로는 받지 못한다. 저장은 미주의 글 문단만
//! 받고 번호, 모양, 수식과 본문 문단의 나머지는 원본 바이트로 둔다(`preserve/inner_hwpx.rs` 규칙 10).
//! `cargo test -p bitgeul-core --all-features --test endnote_inner`
//!
//! 통째로 열린 문단의 미주는 `tests/zone_endnote.rs`, 표본은 `endnote_gate`가 본다. 설계는 docs/dev/M5-글자리-넓히기.md 18절.
#![cfg(feature = "testkit")]

use bitgeul_core::engine::{DocEngine, EngineError, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::{merge, note_walk, text_walk, verify_units, PreserveError, PreserveOptions, UnitLock, VerifyFailure};
use bitgeul_core::protocol::{CaretZone, CellStep, EditCmd, EndnoteShut, ErrorCode, TextPos};
use bitgeul_core::testkit::inner_endnote_fixture;
use rhwp::model::control::Control;

/// 미주가 달린 본문 문단과 그 문단의 몇째 미주인가. 차례는 미주의 번호다.
const NOTES: [(u32, usize); 5] = [(2, 0), (4, 0), (4, 1), (6, 0), (8, 0)];

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 미주 `n`(번호)의 문단 `para`의 글자 `offset`.
fn at(e: &DocEngine, n: usize, para: u32, offset: u32) -> TextPos {
    let (host, k) = NOTES[n - 1];
    let controls = &e.core_for_test().document().sections[0].paragraphs[host as usize].controls;
    let control = controls.iter().enumerate().filter(|(_, c)| matches!(c, Control::Endnote(_))).nth(k).expect("미주").0 as u32;
    TextPos { section: 0, para: host, offset, cell: vec![CellStep { control, cell: 0, para }] }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn delete(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

#[track_caller]
fn code<T>(r: Result<T, EngineError>) -> ErrorCode {
    r.map(drop).expect_err("막음").code
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let bytes = snap.merged().expect("병합");
    snap.check(&bytes).expect("검증");
    bytes
}

fn screen(e: &DocEngine) -> Vec<String> {
    let core = e.core_for_test();
    (0..core.page_count()).map(|p| core.render_page_svg_native(p).expect("그리기")).collect()
}

/// 미주 밖의 글과 미주의 글.
fn walks(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

fn note_texts(e: &DocEngine, n: usize) -> Vec<String> {
    let p = at(e, n, 0, 0);
    match &e.core_for_test().document().sections[0].paragraphs[p.para as usize].controls[p.cell[0].control as usize] {
        Control::Endnote(n) => n.paragraphs.iter().map(|p| p.text.clone()).collect(),
        _ => unreachable!(),
    }
}

// ---- 바이트 ----

/// 구역 0의 XML을 `f`로 고친 파일.
fn rewrite(o: &[u8], f: impl Fn(&str) -> String) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let path = section_paths(o).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).expect("항목").name().expect("이름").into_owned();
        if name != path.trim_start_matches('/') {
            w.raw_copy_file(z.by_index_raw(i).expect("항목")).expect("옮기기");
            continue;
        }
        let mut x = String::new();
        z.by_index(i).expect("구역").read_to_string(&mut x).expect("읽기");
        w.start_file(name, zip::write::SimpleFileOptions::default()).expect("쓰기");
        w.write_all(f(&x).as_bytes()).expect("쓰기");
    }
    w.finish().expect("zip 쓰기").into_inner()
}

/// 구역 0의 최상위 문단마다의 XML.
fn units(o: &[u8]) -> Vec<String> {
    let seen = std::cell::RefCell::new(Vec::new());
    rewrite(o, |x| {
        let us = top_units(x, &section_prefix(x).expect("접두어")).expect("단위");
        seen.borrow_mut().extend(us.into_iter().map(|r| x[r].to_string()));
        x.to_string()
    });
    seen.into_inner()
}

/// 단위에서 미주를 하나씩 떼어 (미주를 뺀 나머지, 미주마다의 `ctrl`).
fn parts(unit: &str) -> (String, Vec<String>) {
    let (mut rest, mut notes, mut s) = (String::new(), Vec::new(), unit);
    while let Some(i) = s.find("<hp:endNote ") {
        let from = s[..i].rfind("<hp:ctrl>").expect("ctrl");
        let to = i + s[i..].find("</hp:endNote></hp:ctrl>").expect("미주 끝") + "</hp:endNote></hp:ctrl>".len();
        rest.push_str(&s[..from]);
        rest.push_str("<미주>");
        notes.push(s[from..to].to_string());
        s = &s[to..];
    }
    (rest + s, notes)
}

/// 미주에서 글 문단을 뺀 것: 여는 태그들, 번호 필드, 수식, 닫는 태그들.
fn frame(note: &str) -> Vec<String> {
    let head = note[..note.find("<hp:p ").expect("문단")].to_string();
    let tail = note[note.rfind("</hp:p>").expect("문단 끝")..].to_string();
    let pick = |open: &str, close: &str| -> Vec<String> {
        note.match_indices(open).map(|(i, _)| note[i..i + note[i..].find(close).expect("닫기") + close.len()].to_string()).collect()
    };
    [vec![head, tail], pick("<hp:autoNum ", "</hp:autoNum>"), pick("<hp:equation ", "</hp:equation>")].concat()
}

/// 저장본 `out`은 미주 `edited`(번호)의 글 문단 말고는 받은 것과 바이트까지 같다.
fn outside(o: &[u8], out: &[u8], edited: &[usize], what: &str) {
    let (a, b) = (units(o), units(out));
    assert_eq!(a.len(), b.len(), "{what}");
    for (k, (a, b)) in a.iter().zip(&b).enumerate() {
        let ((ra, na), (rb, nb)) = (parts(a), parts(b));
        assert_eq!(ra, rb, "{what}: 문단 {k}의 본문");
        assert_eq!(na.len(), nb.len(), "{what}: 문단 {k}");
        for (i, (x, y)) in na.iter().zip(&nb).enumerate() {
            let n = NOTES.iter().position(|v| *v == (k as u32, i)).expect("번호") + 1;
            if edited.contains(&n) {
                assert!(x != y, "{what}: 미주 {n}의 글이 바뀐다");
                assert_eq!(frame(x), frame(y), "{what}: 미주 {n}의 번호와 모양, 수식");
            } else {
                assert_eq!(x, y, "{what}: 미주 {n}");
            }
        }
    }
}

// ---- 고치기 ----

/// 수식이 든 미주도 글 문단은 고치고, 저장본은 그 글 말고 받은 바이트 그대로다. 화면은 저장본을 막 연 화면이고 되돌리면 받은 파일이다.
#[test]
fn text_commands_are_saved_and_undone() {
    let long = "미주가 길어지면 줄이 늘어난다 ".repeat(6);
    for columns in [1, 2] {
        let o = inner_endnote_fixture(columns);
        let e = open(&o);
        let p = |para, offset| at(&e, 2, para, offset);
        let eq = note_texts(&e, 2)[2].clone();
        let eq = eq.as_str();
        let cases: [(&str, EditCmd, Vec<String>); 7] = [
            ("첫 문단에 넣기", insert(p(0, 2), &long), vec![format!("  {long}주 첫째"), "주 둘째".into(), eq.into(), "주 셋째".into()]),
            ("수식 위 문단에 넣기", insert(p(1, 4), &long), vec!["  주 첫째".into(), format!("주 둘째{long}"), eq.into(), "주 셋째".into()]),
            ("수식 아래 문단에 넣기", insert(p(3, 0), "맨 "), vec!["  주 첫째".into(), "주 둘째".into(), eq.into(), "맨 주 셋째".into()]),
            ("나누기", EditCmd::SplitParagraph { at: p(1, 1) }, ["  주 첫째", "주", " 둘째", eq, "주 셋째"].map(String::from).to_vec()),
            ("합치기", EditCmd::JoinWithPrevious { at: p(1, 0) }, ["  주 첫째주 둘째", eq, "주 셋째"].map(String::from).to_vec()),
            ("걸친 지우기", delete(p(0, 3), p(1, 2)), ["  주둘째", eq, "주 셋째"].map(String::from).to_vec()),
            ("지우기", delete(p(1, 0), p(1, 4)), ["  주 첫째", "", eq, "주 셋째"].map(String::from).to_vec()),
        ];
        for (what, cmd, want) in cases {
            let what = format!("{what} {columns}단");
            let mut e = open(&o);
            let walk = walks(&e);
            let r = e.apply(std::slice::from_ref(&cmd), 0).unwrap_or_else(|x| panic!("{what}: {x:?}"));
            assert_eq!((note_texts(&e, 2), r.caret.zone), (want, Some(CaretZone::Endnote)), "{what}");
            let (out, shown) = (save(&mut e), screen(&e));
            outside(&o, &out, &[2], &what);
            let re = open(&out);
            assert_eq!(walks(&re), walks(&e), "{what}: 저장본");
            assert!(screen(&re) == shown, "{what}: 저장본의 화면");
            e.undo(0).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(walks(&e), walk, "{what}");
            assert!(save(&mut e) == o, "{what}: 되돌린 저장본");
        }
    }
}

/// 같은 문단의 두 미주와 통째로 열린 문단의 미주, 본문 글을 이어 고쳐도 저마다 저장된다. 저장본을 다시 열어도 고칠 수 있다.
#[test]
fn notes_and_the_body_are_edited_together() {
    let o = inner_endnote_fixture(1);
    let mut e = open(&o);
    let cmds = [(1, 0, 2), (2, 3, 1), (3, 0, 2), (5, 0, 2)].map(|(n, para, offset)| insert(at(&e, n, para, offset), "새"));
    e.apply(&cmds, 0).expect("미주 넷");
    let out = save(&mut e);
    outside(&o, &out, &[1, 2, 3, 5], "미주 넷");
    let before = walks(&e);
    // 미주 뒤 본문 글(수식은 그대로 둔다).
    e.apply(&[insert(body(4, 0), "본문 ")], 10_000).expect("본문");
    let both = save(&mut e);
    let re = open(&both);
    assert_eq!(walks(&re), walks(&e));
    assert!(screen(&re) == screen(&e));
    let (a, b) = (units(&out), units(&both));
    assert!((0..a.len()).all(|k| (a[k] == b[k]) == (k != 4)), "본문을 고친 문단만 바뀐다");
    assert_eq!(parts(&a[4]).1, parts(&b[4]).1, "미주는 앞의 저장본과 같다");
    e.undo(0).expect("되돌리기").expect("되돌릴 것");
    assert!(walks(&e) == before && save(&mut e) == out);

    let mut e = open(&out);
    let p = at(&e, 2, 3, 0);
    e.apply(&[insert(p, "또 ")], 0).expect("다시 연 저장본");
    outside(&out, &save(&mut e), &[2], "다시 연 저장본");
}

/// 수식이 든 문단은 여전히 손대지 않고, 글도 다르게 쓰이는 미주는 잠긴 까닭을 말한다. 문단이 안쪽만 열려도 미주를 넣거나 지우지 못한다.
#[test]
fn what_stays_closed() {
    let o = inner_endnote_fixture(1);
    let mut e = open(&o);
    let base = e.ensure_base_for_test().expect("기준");
    let locks = [2, 4, 6, 8].map(|k| match base.unit_lock(0, k) {
        UnitLock::Open => "열림",
        UnitLock::Inner(_) => "안쪽",
        UnitLock::Locked => "잠김",
    });
    assert_eq!(locks, ["안쪽", "안쪽", "안쪽", "열림"]);
    let (object, shut) = (at(&e, 2, 2, 0), at(&e, 4, 0, 2));
    assert_eq!(code(e.apply(&[insert(object.clone(), "가")], 0)), ErrorCode::ZoneUnsupported);
    let over = delete(at(&e, 2, 1, 0), at(&e, 2, 3, 1));
    assert_eq!(code(e.apply(&[over], 0)), ErrorCode::ZoneUnsupported);
    assert_eq!(code(e.apply(&[insert(shut.clone(), "가")], 0)), ErrorCode::PartLocked);
    assert_eq!(code(e.compose(&shut, "ㄱ")), ErrorCode::PartLocked);
    let lines: Vec<(TextPos, Option<EndnoteShut>)> = [at(&e, 2, 0, 2), at(&e, 3, 0, 2), shut]
        .into_iter()
        .map(|p| {
            let r = e.caret_rect(&p).expect("커서").expect("네모");
            let c = e.hit(r.page, r.x + 1.0, r.y + r.height / 2.0).expect("누르기").expect("자리");
            assert_eq!((c.pos, c.zone), (p.clone(), Some(CaretZone::Endnote)));
            (p, c.shut)
        })
        .collect();
    assert_eq!(lines.iter().map(|l| l.1).collect::<Vec<_>>(), [None, None, Some(EndnoteShut::Locked)]);
    assert!(e.revision() == 0 && save(&mut e) == o);
}

// ---- 저장이 받지 않는 것 ----

/// 미주 2의 글을 고친 내보내기.
fn edited(o: &[u8]) -> SaveSnapshot {
    let mut e = open(o);
    let p = at(&e, 2, 1, 1);
    e.apply(&[insert(p, "새")], 0).expect("넣기");
    e.export_for_save().expect("내보내기")
}

/// XML을 어긋나게 고치는 일.
type Spoil = fn(&str) -> String;

/// 하나만 바꾼 것들: 이름, 문단 4의 XML을 고치는 일.
fn faults() -> Vec<(&'static str, Spoil)> {
    fn one(x: &str, from: &str, to: &str) -> String {
        assert!(x.contains(from), "{from}");
        x.replacen(from, to, 1)
    }
    /// 미주 2 안에서만 처음 것을 바꾼다.
    fn note(x: &str, from: &str, to: &str) -> String {
        let n = parts(x).1[0].clone();
        one(x, &n, &one(&n, from, to))
    }
    vec![
        ("미주가 줄어듦", |x| one(x, &parts(x).1[1], "")),
        ("미주가 늘어남", |x| {
            let n = parts(x).1[1].clone();
            one(x, &n, &(n.clone() + &n))
        }),
        ("미주의 차례가 바뀜", |x| {
            let (rest, n) = parts(x);
            rest.replacen("<미주>", &n[1], 1).replacen("<미주>", &n[0], 1)
        }),
        ("머리의 번호가 바뀜", |x| note(x, "number=\"2\"", "number=\"7\"")),
        ("번호를 꾸미는 글자가 바뀜", |x| note(x, "suffixChar=\"41\"", "suffixChar=\"46\"")),
        ("번호 필드의 값이 바뀜", |x| note(x, " num=\"2\"", " num=\"7\"")),
        ("번호 필드가 없어짐", |x| {
            let n = parts(x).1[0].clone();
            let from = n.find("<hp:ctrl><hp:autoNum").expect("번호");
            let to = from + n[from..].find("</hp:ctrl>").expect("끝") + "</hp:ctrl>".len();
            note(x, &n[from..to], "")
        }),
        ("글 상자의 맞춤이 바뀜", |x| note(x, "vertAlign=\"TOP\"", "vertAlign=\"BOTTOM\"")),
        ("수식이 바뀜", |x| note(x, "a over b", "a over c")),
        ("수식이 없어짐", |x| {
            let n = parts(x).1[0].clone();
            let q = frame(&n).pop().expect("수식");
            note(x, &q, "")
        }),
        ("본문의 수식이 바뀜", |x| {
            let (rest, n) = parts(x);
            let rest = one(&rest, "a over b", "a over c");
            n.iter().fold(rest, |r, n| r.replacen("<미주>", n, 1))
        }),
    ]
}

/// 파일의 문단 4만 바꾼 것.
fn with_unit(file: &[u8], f: fn(&str) -> String) -> Vec<u8> {
    rewrite(file, |x| {
        let r = top_units(x, &section_prefix(x).expect("접두어")).expect("단위").swap_remove(4);
        [&x[..r.start], &f(&x[r.clone()]), &x[r.end..]].concat()
    })
}

/// 미주의 글 말고 다른 것이 함께 바뀐 내보내기는 병합이 받지 않는다. 병합본이 어긋나면 독립 검사가 잡는다: 병합본만 어긋나도, 내보내기와
/// 함께 같은 꼴로 어긋나도 그렇다.
#[test]
fn anything_but_the_text_is_refused() {
    let o = inner_endnote_fixture(1);
    let snap = edited(&o);
    let run = |r1: &[u8]| merge(&snap.base, r1, &snap.journal, &PreserveOptions::default()).map(|m| m.0);
    let check = |out: &[u8], r1: &[u8]| verify_units(&snap.base, out, r1, &snap.journal);
    let good = run(&snap.r1).expect("병합");
    assert_eq!(check(&good, &snap.r1), Ok(()));
    outside(&o, &good, &[2], "시험 준비");
    for (what, f) in faults() {
        let bad = with_unit(&snap.r1, f);
        let got = run(&bad);
        assert!(matches!(got, Err(PreserveError::InnerConflict { section: 0, .. })), "{what}: 병합 {:?}", got.map(drop));
        let out = with_unit(&good, f);
        for r1 in [&snap.r1, &bad] {
            assert!(
                matches!(check(&out, r1), Err(VerifyFailure::Outside { section: 0, unit: 4 } | VerifyFailure::Structure { section: 0, unit: 4 })),
                "{what}: 검사 {:?}",
                check(&out, r1)
            );
        }
        // 병합본이 맞아도 내보내기가 어긋났으면 받지 않는다. 본문의 수식은 병합본이 원본 그대로라 받는다(전부터의 규칙).
        assert_eq!(check(&good, &bad).is_ok(), what == "본문의 수식이 바뀜", "{what}: 내보내기만 바뀜");
    }
}

/// 병합본의 글만 어긋나도 잡는다: 고친 문단, 고치지 않은 문단, 문단 수, 줄 배치, 본문의 글.
#[test]
fn a_wrong_merge_is_caught() {
    let o = inner_endnote_fixture(1);
    let snap = edited(&o);
    let good = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합").0;
    let wrong: [(&str, Spoil); 6] = [
        ("고친 문단의 글", |x| x.replacen("주새 둘째", "주세 둘째", 1)),
        ("고치지 않은 문단의 글", |x| x.replacen("주 셋째", "주 섯째", 1)),
        ("다른 미주의 글", |x| x.replacen("곁 미주", "겯 미주", 1)),
        ("본문의 글", |x| x.replacen("시험", "시헴", 1)),
        ("고치지 않은 문단의 번호", |x| {
            let (at, id) = (x.find("주 셋째").expect("글"), "<hp:p id=\"");
            let from = x[..at].rfind(id).expect("문단") + id.len();
            let to = from + x[from..].find('"').expect("따옴표");
            [&x[..from], "77", &x[to..]].concat()
        }),
        ("고치지 않은 문단의 줄 배치", |x| {
            let at = x.find("주 셋째").expect("글");
            [&x[..at], &x[at..].replacen("vertpos=\"", "vertpos=\"1", 1)].concat()
        }),
    ];
    for (what, f) in wrong {
        let bad = with_unit(&good, f);
        assert!(units(&bad)[4] != units(&good)[4], "{what}: 시험 준비");
        let got = verify_units(&snap.base, &bad, &snap.r1, &snap.journal);
        assert_eq!(got, Err(VerifyFailure::Outside { section: 0, unit: 4 }), "{what}");
    }
}
