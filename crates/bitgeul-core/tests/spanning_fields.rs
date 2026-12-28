//! 여러 문단에 걸친 필드가 끝나는 문단에 누름틀이나 계산식도 있을 때. rhwp 0.9.2는 그런 문단에 글을 넣으며 걸친 필드의 끝을 두 번 민다.
//! 끝이 뒤의 글을 품은 채 조용히 저장되거나 문단 끝을 넘어 저장이 막힌다.
//! `cargo test -p bitgeul-core --all-features --test spanning_fields`
//!
//! 화면의 모형과 저장본이 똑같이 틀리면 저장 검증은 알아채지 못한다. 그래서 바랄 모습을 글로 적어 견준다(`testkit::marked`).
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{CharProps, EditCmd};
use bitgeul_core::testkit::marked::{build, shown, written, Place};
use bitgeul_core::testkit::paragraph_of;
use rhwp::DocumentCore;

const NOW: u64 = 1_800_000_000_123;
const PLACES: [Place; 4] = [Place::Body, Place::Cell, Place::Note, Place::Header];

/// 제품의 저장 길: 병합, 단위 검사, 다시 열어 견주기.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| format!("{x:?}"))?;
    snap.check(&out).map_err(|x| format!("{x:?}"))?;
    Ok(out)
}

/// 문서 하나와 그 문단들이 있는 곳.
#[derive(Clone, Copy)]
struct Doc<'a> {
    bytes: &'a [u8],
    place: Place,
    hwpx: bool,
    /// 문단의 수.
    n: usize,
}

type Step<'a> = Box<dyn Fn(&mut DocEngine) + 'a>;

/// 글자마다의 모양.
fn looks(core: &DocumentCore, place: Place, para: usize) -> Vec<Option<u32>> {
    let p = paragraph_of(core, &place.at(para, 0));
    (0..p.text.chars().count()).map(|i| p.char_shape_id_at(i)).collect()
}

/// `way`를 한 뒤 화면과 저장본이 `want`이고, 모두 되돌린 저장본이 받은 바이트이고, 되돌린 뒤 다른 문단만 고친 저장본의 표지가 받은 것과 같은가.
fn check(name: &str, d: Doc, want: &[&str], way: Step) -> Vec<String> {
    let mut bad = Vec::new();
    let mut e = DocEngine::open(d.bytes).expect("열기");
    let was = shown(e.core_for_test(), d.place, d.n);
    let tag = format!("{name} {:?} hwpx={}", d.place, d.hwpx);
    way(&mut e);
    let see = |bad: &mut Vec<String>, what: &str, e: &mut DocEngine, want: &[String]| {
        let now = shown(e.core_for_test(), d.place, want.len());
        if now != want {
            bad.push(format!("{tag} {what} 화면: {now:?}"));
        }
        match save(e) {
            Err(x) => bad.push(format!("{tag} {what} 저장: {x}")),
            Ok(x) => {
                let again = shown(&open_core(&x).expect("다시 열기"), d.place, want.len());
                if again != want {
                    bad.push(format!("{tag} {what} 저장본: {again:?}"));
                }
                if d.hwpx && written(&x, d.place)[..want.len()] != *want {
                    bad.push(format!("{tag} {what} 파일: {:?}", written(&x, d.place)));
                }
            }
        }
    };
    see(&mut bad, "고친 뒤", &mut e, &want.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    while e.undo(NOW).expect("되돌리기").is_some() {}
    if !save(&mut e).is_ok_and(|x| x == d.bytes) {
        bad.push(format!("{tag} 되돌린 저장본이 받은 것과 다름: {:?}", shown(e.core_for_test(), d.place, d.n)));
    }
    e.apply(&[EditCmd::InsertText { at: Place::Body.at(0, 0), text: "딴 ".into() }], NOW).expect("다른 문단");
    if d.place != Place::Body {
        see(&mut bad, "다른 문단만 고친 뒤", &mut e, &was);
    }
    bad
}

fn insert(place: Place, para: usize, at: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: place.at(para, at), text: text.into() }
}

/// 한 번에, 글자마다, 조합으로 "새글"을 친다.
fn ways<'a>(place: Place, para: usize, at: usize) -> Vec<(&'static str, Step<'a>)> {
    let compose = move |e: &mut DocEngine, at: usize, steps: &[&str]| {
        for t in steps {
            e.compose(&place.at(para, at), t).expect("조합");
        }
    };
    vec![
        ("한 번에", Box::new(move |e| drop(e.apply(&[insert(place, para, at, "새글")], NOW).expect("넣기")))),
        ("글자마다", Box::new(move |e| {
            for (i, t) in ["새", "글"].iter().enumerate() {
                e.apply(&[insert(place, para, at + i, t)], NOW).expect("넣기");
            }
        })),
        ("조합", Box::new(move |e| {
            for (i, steps) in [["ㅅ", "사", "새"], ["ㄱ", "그", "글"]].iter().enumerate() {
                compose(e, at + i, steps);
                e.apply(&[insert(place, para, at + i, steps[2])], NOW).expect("굳히기");
            }
        })),
        ("조합하다 그만두고 치기", Box::new(move |e| {
            compose(e, at, &["ㅅ", "사", "새", ""]);
            e.apply(&[insert(place, para, at, "새글")], NOW).expect("넣기");
        })),
    ]
}

#[test]
fn the_end_of_a_spanning_field_moves_once() {
    let mut bad = Vec::new();
    let cases: &[(&[&str], usize, usize, &str)] = &[
        (&["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"], 1, 0, "새글마라}뒤에 남은 글{S바}"),
        (&["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"], 1, 1, "마새글라}뒤에 남은 글{S바}"),
        (&["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"], 1, 5, "마라}뒤에 새글남은 글{S바}"),
        (&["{S가나", "마{S바}라}", "사아"], 1, 0, "새글마{S바}라}"),
        (&["{S가나", "마{S바}라}", "사아"], 1, 2, "마{S바새글}라}"),
        (&["{S가나", "{S사}마라}바", "사아"], 1, 1, "{S사새글}마라}바"),
        (&["앞{L가나", "마라}뒤에 남은 글{F12}바", "사아"], 1, 1, "마새글라}뒤에 남은 글{F12}바"),
        (&["{K가{L나", "마라}바}뒤{S값}끝", "사아"], 1, 1, "마새글라}바}뒤{S값}끝"),
    ];
    for (paras, para, at, want) in cases {
        for place in PLACES {
            for hwpx in [true, false] {
                let bytes = build(place, hwpx, paras);
                let d = Doc { bytes: &bytes, place, hwpx, n: paras.len() };
                let e = DocEngine::open(&bytes).expect("열기");
                let read = shown(e.core_for_test(), place, paras.len());
                assert_eq!(read, bitgeul_core::testkit::marked::plain(paras), "{place:?} hwpx={hwpx}");
                let mut all = read.clone();
                // 각주와 머리말은 누름틀 끝에서 친 글을 틀 밖에 둔다(누름틀 채우기를 하지 않는 곳).
                let filled = matches!(place, Place::Body | Place::Cell);
                all[*para] = if filled { want.to_string() } else { want.replace("새글}", "}새글") };
                let all: Vec<&str> = all.iter().map(String::as_str).collect();
                for (name, way) in ways(place, *para, *at) {
                    bad.extend(check(&format!("{} {name}", paras[*para]), d, &all, way));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 걸친 필드의 끝 바로 뒤에서 굵은 글이 시작한다. 글자마다의 모양도 밀리지 않는다.
#[test]
fn letters_keep_their_looks_past_the_end() {
    let mut bad = Vec::new();
    let paras = ["앞{L가나", "마라}뒤에 남은 글{S바}", "사아"];
    for place in PLACES {
        for hwpx in [true, false] {
            for (a, b) in [(2, 4), (3, 5), (1, 2)] {
                let bytes = build(place, hwpx, &paras);
                let mut e = DocEngine::open(&bytes).expect("열기");
                let bold = CharProps { bold: Some(true), ..Default::default() };
                e.apply(&[EditCmd::FormatChars { start: place.at(1, a), end: place.at(1, b), props: bold }], NOW).expect("굵게");
                let bytes = save(&mut e).expect("굵은 글");
                let d = Doc { bytes: &bytes, place, hwpx, n: 3 };
                let was = looks(&open_core(&bytes).expect("열기"), place, 1);
                bad.extend(check(&format!("굵게 {a}..{b}"), d, &["앞{L가나", "새글마라}뒤에 남은 글{S바}", "사아"], ways(place, 1, 0).remove(0).1));
                let mut e = DocEngine::open(&bytes).expect("열기");
                e.apply(&[insert(place, 1, 0, "새글")], NOW).expect("넣기");
                let now = looks(e.core_for_test(), place, 1);
                let saved = save(&mut e).map(|x| looks(&open_core(&x).expect("열기"), place, 1));
                if now[2..] != was[..] || !saved.as_ref().is_ok_and(|x| x[2..] == was[..]) {
                    bad.push(format!("{place:?} hwpx={hwpx} 굵게 {a}..{b}: {was:?} -> {now:?} {saved:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 끝에서 떨어진 글을 바꾸거나 지우고 되돌려도 끝은 제자리다. 칸의 바꾸기와 되돌리기의 넣기는 친 글이 지나는 길을 지나지 않는다.
#[test]
fn replacing_and_restoring_text_moves_the_end_once() {
    let mut bad = Vec::new();
    let paras = ["앞{L가나", "마라바}뒤에 남은 글{S사}", "사아"];
    for place in PLACES {
        for hwpx in [true, false] {
            let bytes = build(place, hwpx, &paras);
            let d = Doc { bytes: &bytes, place, hwpx, n: 3 };
            let (a, b) = (place.at(1, 0), place.at(1, 1));
            let swap = EditCmd::ReplaceRange { start: a.clone(), end: b.clone(), text: "바꾼말".into(), expect: "마".into() };
            bad.extend(check("바꾸기", d, &[paras[0], "바꾼말라바}뒤에 남은 글{S사}", paras[2]], Box::new(move |e| drop(e.apply(std::slice::from_ref(&swap), NOW).expect("바꾸기")))));
            let cut = EditCmd::DeleteRange { from: a, to: b };
            bad.extend(check("지우고 되돌린 뒤 치기", d, &[paras[0], "새글마라바}뒤에 남은 글{S사}", paras[2]], Box::new(move |e| {
                e.apply(std::slice::from_ref(&cut), NOW).expect("지우기");
                e.undo(NOW).expect("되돌리기");
                e.apply(&[insert(place, 1, 0, "새글")], NOW).expect("넣기");
            })));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 누름틀이 든 다음 문단을 걸친 필드가 끝나는 문단에 이은 뒤 친다.
#[test]
fn typing_after_joining_a_slot_moves_the_end_once() {
    let mut bad = Vec::new();
    for place in PLACES {
        for hwpx in [true, false] {
            let bytes = build(place, hwpx, &["{L가나", "마}가", "{S바}", "사아"]);
            let d = Doc { bytes: &bytes, place, hwpx, n: 4 };
            let way: Step = Box::new(move |e| {
                e.apply(&[EditCmd::JoinWithPrevious { at: place.at(2, 0) }], NOW).expect("잇기");
                e.apply(&[insert(place, 1, 0, "새글")], NOW).expect("넣기");
            });
            bad.extend(check("이은 뒤 치기", d, &["{L가나", "새글마}가{S바}", "사아"], way));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
