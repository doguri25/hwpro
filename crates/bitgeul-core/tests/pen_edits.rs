//! 형광펜 표지(`<hp:markpenBegin/>`, hwpx)가 필드에 맞붙은 문단을 고치고 저장한다. 표지는 글자도 컨트롤도 아니어서 rhwp의 넣기·지우기와
//! 안내문 걷기가 그 자리를 놓치기 쉽다. 바랄 모습을 글로 적어 화면, 저장본, 파일을 모두 견준다(`testkit::marked`).
//! `cargo test -p bitgeul-core --all-features --test pen_edits`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::EditCmd;
use bitgeul_core::testkit::marked::{build, section_xml, shown, with_section, written, Place, GUIDE};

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

/// 형광펜보다 앞에 채우지 않은 누름틀이 있는 문단. rhwp는 열 때 안내문을 글에서 걷으면서 뒤의 형광펜은 두고 가므로, 저장본을 다시 열면 형광펜이
/// 안내문만큼 뒤로 밀리고 그 뒤의 필드도 제자리를 잃는다. 이은 문단, 걸쳐 지운 문단, 값을 비운 틀이 모두 그런 문단이 된다.
#[test]
fn a_blank_slot_may_stand_before_a_pen() {
    let case = |paras, cmds, want| Case { paras, cmds, want };
    check(&[
        case("가{B안내말}나|①마②바{L사아}자", vec![Join], "가{S안내말}나①마②바{L사아}자"),
        case("가{B안내말}나|①마②바{L사아}", vec![Join], "가{S안내말}나①마②바{L사아}"),
        case("가{B안내말}나|①마②바", vec![Join], "가{S안내말}나①마②바"),
        case("가{B안내말}|①마②{L사아}자", vec![Join], "가{S안내말}①마②{L사아}자"),
        case("가{B안내말}나라|①마다②바{L사아}자", vec![CutAcross(2, 1)], "가{S안내말}나①다②바{L사아}자"),
        case("가{S값임}나①다②{L라마}바", vec![Cut(1, 3)], "가{S}나①다②{L라마}바"),
        case("가{S값임}①나②{L라마}바", vec![Cut(1, 3)], "가{S}①나②{L라마}바"),
        case("가{S①값②임}나{L라마}바", vec![Cut(1, 3)], "가{S}①②나{L라마}바"),
        case("①가②{S값임}나{L라마}바", vec![Cut(1, 3)], "①가②{S}나{L라마}바"),
        case("가①{S값임}②나{L라마}바", vec![Cut(1, 3)], "가①{S}②나{L라마}바"),
        case("가{S값임}나①다②{S라마}바{M사}아", vec![Cut(1, 3)], "가{S}나①다②{S라마}바{M사}아"),
        case("가{B안내말}나①다②라¹마", vec![Type(2, "더")], "가{S안내말}나더①다②라¹마"),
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

/// 안내문이 걷힌 뒤의 형광펜은 안내문만큼 당기면 제자리다.
#[test]
fn a_paragraph_with_a_blank_slot_before_a_pen_opens() {
    for place in PLACES {
        for para in [
            "가{B안내말}나①다②{L라마}바", "가{B안내말}①나②{L라마}바", "{B안내말}①나②{L라마}바", "가{B안내말}나①다②라", "가{B안내말}나{B둘째안내}다①라②{S값}마", "가{B안내하는글을적으세요}나①다②{L라마}바",
            "가{B안내말}①나{L다②라}마", "①가②{B안내말}나①다②{L라마}바", "①가②{B안내말}나①다②{B둘째안내}라{L마}바", "가{B안내말}나①다②라{M마바}사¹아", "가{B안내 말}나①다②③라②{L마}바",
        ] {
            assert!(!locked(para, place), "{para} {place:?}");
        }
    }
}

/// 당긴 자리를 믿을 수 없으면 전처럼 잠근다. rhwp는 읽은 글의 뒤 빈칸을 떼고 안내문과 견주므로, 칠한 안내문(형광펜의 속 조각 열한 글자만큼 범위가
/// 밀려 읽힌다) 뒤에 빈칸이 이어지면 안내문과 빈칸을 함께 걷는다. 그때 당긴 형광펜은 걷힌 틀보다 앞에 놓인다. 짝 없는 필드 끝은 rhwp가 두고 간다.
#[test]
fn a_paragraph_that_does_not_add_up_stays_locked() {
    for place in PLACES {
        for head in ["가", "앞에 글이 넉넉히 있는 줄에서 이어지는 "] {
            let spaces = format!("{head}{{B①안내말②}}{}(서명){{L라}}마", " ".repeat(11));
            assert!(locked(&spaces, place), "{head} {place:?}");
        }
        let o = build(place, true, &["앞{K가나", "{B안내말}마}바①다②{L라}사", "딴 문단"]);
        assert!(DocEngine::open(&o).expect("열기").pos_locked_for_test(&place.at(1, 0)).expect("잠금"), "{place:?}");
    }
    // 안내문의 한 글자에 메모가 걸린 틀: 걷힌 폭이 글자의 폭과 다르다.
    let part = |x: &str, open: &str, close: &str| {
        let i = x.find(open).expect("시작");
        let a = x[..i].rfind("<hp:ctrl>").expect("여는 표시");
        let z = i + x[i..].find(close).expect("끝");
        x[a..z + x[z..].find("</hp:ctrl>").expect("닫는 표시") + "</hp:ctrl>".len()].to_string()
    };
    let memo = section_xml(&build(Place::Body, true, &["가{M내}나"]));
    let id = "1000000007";
    let [begin, end] = [part(&memo, "<hp:fieldBegin", "</hp:fieldBegin>"), part(&memo, "<hp:fieldEnd", "/>")].map(|x| {
        assert!(x.contains(id), "{x}");
        x.replace(id, "1000099999")
    });
    for place in PLACES {
        let o = build(place, true, &["가{B안내말}나①다②{L라마}바", "딴 문단"]);
        let o = with_section(&o, |x| {
            assert!(x.contains("<hp:t>안내말<"), "{x}");
            x.replacen("<hp:t>안내말<", &format!("<hp:t>안</hp:t>{begin}<hp:t>내</hp:t>{end}<hp:t>말<"), 1)
        });
        assert_eq!(written(&o, place)[0], "가{S안{M내}말}나①다②{L라마}바");
        assert!(DocEngine::open(&o).expect("열기").pos_locked_for_test(&place.at(0, 0)).expect("잠금"), "{place:?}");
    }
}
