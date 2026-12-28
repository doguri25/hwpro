//! 형광펜 표지(`<hp:markpenBegin/>`, hwpx)가 필드에 맞붙은 문단을 고치고 저장한다. 표지는 글자도 컨트롤도 아니어서 rhwp의 넣기·지우기와
//! 안내문 걷기가 그 자리를 놓치기 쉽다. 바랄 모습을 글로 적어 화면, 저장본, 파일을 모두 견준다(`testkit::marked`).
//! `cargo test -p bitgeul-core --all-features --test pen_edits`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, shown, written, Place, GUIDE};

const NOW: u64 = 1_800_000_000_123;
const PLACES: [Place; 2] = [Place::Body, Place::Cell];

/// 제품의 저장 길: 병합, 단위 검사, 다시 열어 견주기.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| format!("{x:?}"))?;
    snap.check(&out).map_err(|x| format!("{x:?}"))?;
    Ok(out)
}

/// 문단들(`|`로 가른다)에 명령을 한 뒤의 문단들.
struct Case<'a> {
    paras: &'a str,
    cmds: Vec<Step>,
    want: &'a str,
}

/// 문단 0의 글 자리로 적은 고침.
#[derive(Debug, Clone, Copy)]
enum Step {
    Memo(usize, usize),
    Note(usize),
    Cut(usize, usize),
    /// 문단 0의 자리부터 문단 1의 자리까지 지운다.
    CutAcross(usize, usize),
    Type(usize, &'static str),
    Join,
}

use Step::*;

impl Step {
    fn cmd(self, place: Place) -> EditCmd {
        match self {
            Memo(a, b) => EditCmd::AddMemo { start: place.at(0, a), end: place.at(0, b), text: "확인".into(), author: String::new(), time: None },
            Note(a) => EditCmd::MakeNote { at: place.at(0, a), after: None },
            Cut(a, b) => EditCmd::DeleteRange { from: place.at(0, a), to: place.at(0, b) },
            CutAcross(a, b) => EditCmd::DeleteRange { from: place.at(0, a), to: place.at(1, b) },
            Type(a, text) => EditCmd::InsertText { at: place.at(0, a), text: text.into() },
            Join => EditCmd::JoinWithPrevious { at: place.at(1, 0) },
        }
    }
}

/// 고친 뒤의 화면·저장본·파일이 `want`이고, 이어서 다른 문단을 고쳐도 저장되고, 되돌리면 받은 바이트인가. 비운 틀의 안내문은 저장본에만 적히므로
/// 빼고 견준다.
fn check(cases: &[Case]) {
    let mut bad = Vec::new();
    for c in cases {
        for place in PLACES {
            let mut paras: Vec<&str> = c.paras.split('|').collect();
            paras.push("딴 문단");
            let want: Vec<&str> = c.want.split('|').chain(["딴 문단"]).collect();
            let o = build(place, true, &paras);
            let tag = format!("{} {:?} {place:?}", c.paras, c.cmds);
            let mut e = DocEngine::open(&o).expect("열기");
            let bare = |v: Vec<String>| v.into_iter().map(|p| p.replace(GUIDE, "")).collect::<Vec<_>>();
            let failed = c.cmds.iter().find_map(|s| e.apply(&[s.cmd(place)], NOW).err());
            if let Some(x) = failed {
                bad.push(format!("{tag} 고치기: {x:?}"));
                continue;
            }
            let now = bare(shown(e.core_for_test(), place, want.len()));
            // 비운 틀에 접힌 형광펜은 저장본에서 틀 바로 뒤에 선다.
            let folded = |p: &String| p.replace("{S①②}", "{S}①②");
            if now.iter().map(folded).ne(want.iter().map(|p| p.to_string())) {
                bad.push(format!("{tag} 화면: {now:?}"));
            }
            match save(&mut e) {
                Err(x) => bad.push(format!("{tag} 저장: {x}")),
                Ok(x) => {
                    let again = bare(shown(&open_core(&x).expect("다시 열기"), place, want.len()));
                    let file = bare(written(&x, place));
                    if again != want || file[..want.len()] != want {
                        bad.push(format!("{tag} 저장본: {again:?} 파일: {file:?}"));
                    }
                }
            }
            e.apply(&[EditCmd::InsertText { at: place.at(want.len() - 1, 0), text: "더 ".into() }], NOW).expect("다른 문단");
            if let Err(x) = save(&mut e) {
                bad.push(format!("{tag} 다른 문단을 고친 저장: {x}"));
            }
            while e.undo(NOW).expect("되돌리기").is_some() {}
            if !save(&mut e).is_ok_and(|x| x == o) {
                bad.push(format!("{tag} 되돌린 저장본이 받은 것과 다름"));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 받은 문서의 첫 문단이 잠겨 있는가. 열려 있으면 한 글자 고쳐 저장하고 다시 연 모습도 본다.
fn locked(para: &str, place: Place) -> bool {
    let o = build(place, true, &[para, "딴 문단"]);
    let mut e = DocEngine::open(&o).expect("열기");
    if e.pos_locked_for_test(&place.at(0, 0)).expect("잠금") {
        return true;
    }
    let text = |core: &rhwp::DocumentCore| shown(core, place, 2);
    let was = text(e.core_for_test());
    assert_eq!(was[0], para.replace("{B", "{S"), "{place:?}");
    let last = e.core_for_test();
    let end = bitgeul_core::testkit::paragraph_of(last, &place.at(0, 0)).text.chars().count();
    e.apply(&[EditCmd::InsertText { at: place.at(0, end), text: "끝".into() }], NOW).expect("치기");
    let x = save(&mut e).unwrap_or_else(|x| panic!("{para} {place:?}: {x}"));
    assert_eq!(text(&open_core(&x).expect("열기"))[0], format!("{}끝", was[0]), "{place:?}");
    false
}

/// 형광펜의 끝이나 시작이 채우지 않은 누름틀에 맞붙은 문단. 저장할 때는 안내문을 글로 넣어 두고 내보내는데, 그 자리에 형광펜이 있다고 그만두면
/// 뒤의 메모와 각주가 안내문만큼 어긋난 채 나가 저장이 거절된다.
#[test]
fn text_after_a_blank_slot_beside_a_pen_is_edited() {
    let case = |paras, cmds, want| Case { paras, cmds, want };
    check(&[
        case("①신청인②{B성명을 적으세요} (서명 또는 인)", vec![Memo(5, 7)], "①신청인②{S성명을 적으세요} ({M서명} 또는 인)"),
        case("신청인 ①{B성명을 적으세요}② (서명 또는 인)", vec![Memo(6, 8)], "신청인 ①{S성명을 적으세요}② ({M서명} 또는 인)"),
        case("①신청인②{B성명을 적으세요} (서명 또는 인)", vec![Note(7)], "①신청인②{S성명을 적으세요} (서명¹ 또는 인)"),
        case("①가②{S값임}나{L다라}마", vec![Cut(1, 3)], "①가②{S}나{L다라}마"),
        case("①가②나{B안내말}다{L라마}바", vec![Cut(1, 2)], "①가②{S안내말}다{L라마}바"),
        case("①가②{B안내말}나|바{L사아}자", vec![Join], "①가②{S안내말}나바{L사아}자"),
    ]);
}

/// 받은 문단도 같은 까닭으로 잠겼다. 칠한 안내문은 글로 두고, 그 뒤에 필드가 있으면 그대로 잠근다.
#[test]
fn a_paragraph_with_a_blank_slot_beside_a_pen_opens() {
    for place in PLACES {
        for para in ["①가②{B안내말}나{L다라}마", "①가②{B안내말}나¹다", "①가②{B안내말}{L나다}라", "가①{B안내말}②나{L다라}마", "①가②{B안내말}나{B둘째안내}다{L라}마", "①가②{B안내말}{B둘째안내}다{L라}마"] {
            assert!(!locked(para, place), "{para} {place:?}");
        }
        assert!(locked("가{B①안내말②}나{L다라}마", place), "{place:?}");
    }
}
