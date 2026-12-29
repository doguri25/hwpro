//! 형광펜 표지(`<hp:markpenBegin/>`, hwpx)가 필드에 맞붙은 문단을 고치고 저장한다. 표지는 글자도 컨트롤도 아니어서 rhwp의 넣기·지우기와
//! 안내문 걷기가 그 자리를 놓치기 쉽다. 바랄 모습을 글로 적어 화면, 저장본, 파일을 모두 견준다(`testkit::marked`).
//! `cargo test -p bitgeul-core --all-features --test pen_edits`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{CellStep, EditCmd};
use bitgeul_core::testkit::paragraph_of;
use bitgeul_core::testkit::marked::{build, drawn, save, section_xml, shown, steps, typings, with_section, written, Place, Trial, Way, NOW};

const PLACES: [Place; 2] = [Place::Body, Place::Cell];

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
    /// 자리, 바꿀 말, 옛 글.
    Swap(usize, usize, &'static str, &'static str),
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
            Swap(a, b, text, was) => EditCmd::ReplaceRange { start: place.at(0, a), end: place.at(0, b), text: text.into(), expect: was.into() },
            Join => EditCmd::JoinWithPrevious { at: place.at(1, 0) },
        }
    }
}

/// 본문과 칸에서 모두 본다.
fn check(cases: &[Case]) {
    let mut bad = Vec::new();
    for c in cases {
        for place in PLACES {
            let paras: Vec<&str> = c.paras.split('|').chain(["딴 문단"]).collect();
            let want: Vec<&str> = c.want.split('|').chain(["딴 문단"]).collect();
            let name = format!("{} {:?}", c.paras, c.cmds);
            let (bytes, cmds) = (build(place, true, &paras), c.cmds.iter().map(|s| s.cmd(place)).collect::<Vec<_>>());
            let one = Trial { name: &name, bytes: &bytes, place, hwpx: true, want: &want };
            // 덮어쓰기는 한 요청으로 온다.
            if matches!(c.cmds[..], [Cut(..) | CutAcross(..), Type(..)]) {
                bad.extend(one.run(|e| e.apply(&cmds, NOW).map(drop).map_err(|x| format!("{x:?}"))));
            } else {
                bad.extend(one.run(steps(cmds)));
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

/// 다시 읽어도 받은 것과 같게 적을 수 없는 문단은 전처럼 잠근다. rhwp는 읽은 글의 뒤 빈칸을 떼고 안내문과 견주므로, 칠한 안내문(형광펜의 속 조각
/// 열한 글자만큼 범위가 밀려 읽힌다) 뒤에 빈칸이 이어지면 안내문과 빈칸을 함께 걷는다. 다시 읽으면 칠한 안내문이라 글로 둔다. 짝 없는 필드 끝은 rhwp가
/// 안내문을 걷으며 두고 간다.
#[test]
fn a_paragraph_that_does_not_add_up_stays_locked() {
    for place in PLACES {
        for head in ["가", "앞에 글이 넉넉히 있는 줄에서 이어지는 "] {
            let spaces = format!("{head}{{B①안내말②}}{}(서명){{L라}}마", " ".repeat(11));
            assert!(locked(&spaces, place), "{head} {place:?}");
        }
    }
    for place in PLACES {
        let o = build(place, true, &["앞{K가나", "{B안내말}마}바①다②{L라}사", "딴 문단"]);
        assert!(DocEngine::open(&o).expect("열기").pos_locked_for_test(&place.at(1, 0)).expect("잠금"), "{place:?}");
    }
}

/// 안내문의 한 글자에 메모가 걸린 틀은 rhwp가 걷은 폭이 글자의 폭과 다르다. 다시 읽어 안내문을 글로 두면 열린다.
#[test]
fn a_guide_with_a_memo_in_it_is_read_again() {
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
        let want = ["앞가{S안{M내}말}나①다②{L라마}바", "딴 문단"];
        let bad = Trial { name: "앞에 치기", bytes: &o, place, hwpx: true, want: &want }.run(steps(vec![Type(0, "앞").cmd(place)]));
        assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
    }
}

/// `para`에서 글자 `[a, b)`를 뺀 모습. 표지는 모두 제자리에 남고, 글이 모두 없어진 메모만 함께 없어진다.
fn without(para: &str, a: usize, b: usize) -> String {
    let mut out: Vec<char> = Vec::new();
    // 열린 필드마다 (시작한 곳, 메모인가, 글이 있었나, 글이 남았나)
    let mut open: Vec<(usize, bool, bool)> = Vec::new();
    let (mut at, mut chars) = (0, para.chars());
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let kind = chars.next().expect("종류");
                open.push((out.len(), kind == 'M', false));
                out.extend(['{', kind]);
            }
            '}' => {
                let (from, memo, left) = open.pop().expect("짝");
                if memo && !left {
                    out.drain(from..from + 2);
                } else {
                    out.push('}');
                }
                if let Some(outer) = open.last_mut() {
                    outer.2 |= left;
                }
            }
            '①' | '②' | '③' | '¹' | '▦' => out.push(c),
            _ => {
                if !(a..b).contains(&at) {
                    out.push(c);
                    if let Some(inner) = open.last_mut() {
                        inner.2 = true;
                    }
                }
                at += 1;
            }
        }
    }
    out.into_iter().collect()
}

/// 지운 글 사이에 필드의 표지가 있어도 형광펜은 그 표지들의 제 쪽에 남는다. 문단의 모든 범위를 지워 본다.
#[test]
fn deleting_across_marks_keeps_the_pens_in_place() {
    for para in ["가{M값임}나①다②라¹마", "①가{M값임}②나¹다", "가{S값임}나①다②{L라}바", "나①다{M라}마②바{L사}아"] {
        // 필드가 든 문단에서 각주에 닿는 지우기는 rhwp가 받지 않는다. 각주 앞까지만 지운다.
        let front = para.split('¹').next().unwrap_or(para);
        let n = front.chars().filter(|c| ('가'..='힣').contains(c)).count();
        let cuts: Vec<(usize, usize, String)> = (0..n).flat_map(|a| (a + 1..=n).map(move |b| (a, b, without(para, a, b)))).collect();
        check(&cuts.iter().map(|(a, b, want)| Case { paras: para, cmds: vec![Cut(*a, *b)], want }).collect::<Vec<_>>());
    }
}

/// 여덟 글자가 넘는 글, 여러 문단에 걸친 지우기, 덮어쓰기.
#[test]
fn long_and_spanning_deletions_do_too() {
    check(&[
        Case { paras: "가{S값임}나①다②라마바사아자차카타{L파}하", cmds: vec![Cut(2, 13)], want: "가{S값}①②타{L파}하" },
        Case { paras: "가{S값임}나①다라마바사아자차카타②파{L하}거", cmds: vec![Cut(2, 13)], want: "가{S값}①타②파{L하}거" },
        Case { paras: "가나|{M값임}①다②라¹마", cmds: vec![CutAcross(1, 3)], want: "가①②라¹마" },
        Case { paras: "가나|{L값임}①다라②마¹바", cmds: vec![CutAcross(1, 3)], want: "가{L}①라②마¹바" },
        Case { paras: "가{S나다}라①마②바|사{L아}자", cmds: vec![CutAcross(2, 1)], want: "가{S나}①②{L아}자" },
        Case { paras: "가{M값임}나①다②라¹마", cmds: vec![Cut(1, 5), Type(1, "새글")], want: "가새글①②라¹마" },
        Case { paras: "가{S값임}나①다②{L라}바", cmds: vec![Cut(1, 5), Type(1, "새글")], want: "가{S새글}①②{L라}바" },
        Case { paras: "가{S값임}나①다②{L라}바", cmds: vec![Cut(2, 5), Type(2, "새글")], want: "가{S값새글}①②{L라}바" },
        Case { paras: "가{M값임}나①다②라¹마", cmds: vec![Swap(1, 5, "새글", "값임나다")], want: "가{M새글}①②라¹마" },
        Case { paras: "가{S값임}나①다②{L라}바", cmds: vec![Swap(2, 5, "새글", "임나다")], want: "가{S값새글}①②{L라}바" },
        Case { paras: "가{S값임}나①다라②마{L라}바", cmds: vec![Swap(2, 5, "새글", "임나다")], want: "가{S값새글}①라②마{L라}바" },
    ]);
}

/// 형광펜이 맞붙은 틀에 이어 친다.
#[test]
fn typing_at_the_end_of_a_slot_beside_a_pen() {
    check(&[
        Case { paras: "가{S값}①나②{L라}바", cmds: vec![Type(2, "새"), Type(3, "글")], want: "가{S값새글}①나②{L라}바" },
        Case { paras: "가①{S값}②나{L라}바", cmds: vec![Type(2, "새글")], want: "가①{S값새글}②나{L라}바" },
        Case { paras: "가{S값}①②나{L라}바", cmds: vec![Type(2, "새"), Type(3, "글")], want: "가{S값새글}①②나{L라}바" },
        Case { paras: "가{B안내}①나②{L라}바", cmds: vec![Type(1, "새"), Type(2, "글")], want: "가{S새글}①나②{L라}바" },
    ]);
}

/// 틀의 바로 옆에 링크나 다른 필드, 칠한 표가 있어도 친 글의 칠이 그대로다. rhwp의 넣기는 그런 자리에서 형광펜을 여덟 칸쯤 모자라게 밀어, 이어 치거나
/// 되돌렸다 다시 하면 칠의 끝이 친 글 앞에 온다. 화면도 저장본도 그렇게 되어 저장 검사는 모른다.
#[test]
fn typing_into_a_slot_leaves_the_pens_around_it() {
    let mut bad = Vec::new();
    for (para, at, want) in [
        ("①가{B안내말}②{L링}나", 1, "①가{S새글}②{L링}나"),
        ("①가{B안내말}②{K링}나", 1, "①가{S새글}②{K링}나"),
        ("①가{B안내말}②{M링}나", 1, "①가{S새글}②{M링}나"),
        ("①가{B안내말}②{B둘째안내}나", 1, "①가{S새글}②{S둘째안내}나"),
        ("①가{S값}②{L링}나", 2, "①가{S값새글}②{L링}나"),
        ("{B안내말}①②{L링}가", 0, "{S새글}①②{L링}가"),
        ("가나①▦②{B안내말}다", 2, "가나①▦②{S새글}다"),
        ("가나①▦②{S값}다", 3, "가나①▦②{S값새글}다"),
        ("①가{B안내말}②{L링}①나②다", 1, "①가{S새글}②{L링}①나②다"),
        ("①가{B안내말}②나", 1, "①가{S새글}②나"),
        ("①가{S값}②나", 2, "①가{S값새글}②나"),
        ("①가②{B안내말}{L링}나", 1, "①가②{S새글}{L링}나"),
        ("①가나②{B안내말}", 2, "①가나②{S새글}"),
    ] {
        for place in PLACES {
            let bytes = build(place, true, &[para, "딴 문단"]);
            let mut ways = typings(place, 0, at);
            let again: Way = Box::new(move |e| {
                for (i, text) in ["새", "글"].into_iter().enumerate() {
                    steps(vec![EditCmd::InsertText { at: place.at(0, at + i), text: text.into() }])(e)?;
                }
                while e.undo(NOW).map_err(|x| format!("{x:?}"))?.is_some() {}
                while e.redo(NOW).map_err(|x| format!("{x:?}"))?.is_some() {}
                Ok(())
            });
            ways.push(("다시 하기", again));
            for (name, way) in ways {
                bad.extend(Trial { name: &format!("{para} {at} {name}"), bytes: &bytes, place, hwpx: true, want: &[want, "딴 문단"] }.run(way));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 각주와 머리말·꼬리말, 머리말 속 표의 칸. 여기서는 틀에 한 번에 넣은 글만 틀에 들고, 이어 친 글은 틀 밖에 선다(`slot::reaches`).
const IN_ZONES: [(&str, usize, &str); 9] = [
    ("①가나②{B안내말}", 2, "①가나②{S새글}"),
    ("①가나{B안내말}②", 2, "①가나{S새글}②"),
    ("①가{B안내말}②나", 1, "①가{S새글}②나"),
    ("①가{B안내말}②{L링}나", 1, "①가{S새글}②{L링}나"),
    ("①가{B안내말}②{K링}나", 1, "①가{S새글}②{K링}나"),
    ("①가{B안내말}②{B둘째안내}나", 1, "①가{S새글}②{S둘째안내}나"),
    ("{B안내말}①②{L링}가", 0, "{S새글}①②{L링}가"),
    ("①가②{B안내말}{L링}나", 1, "①가②{S새글}{L링}나"),
    ("①가{B안내말}②{L링}①나②다", 1, "①가{S새글}②{L링}①나②다"),
];

#[test]
fn typing_into_a_slot_of_a_note_leaves_the_pens_around_it() {
    let mut bad = Vec::new();
    for (para, at, want) in IN_ZONES {
        for place in [Place::Note, Place::Header] {
            let bytes = build(place, true, &[para, "딴 문단"]);
            for (name, way) in typings(place, 0, at).into_iter().filter(|w| ["한 번에", "조합하다 그만두고"].contains(&w.0)) {
                bad.extend(Trial { name: &format!("{para} {at} {name}"), bytes: &bytes, place, hwpx: true, want: &[want, "딴 문단"] }.run(way));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

#[test]
fn typing_into_a_slot_of_a_footer_or_a_cell_in_a_header() {
    let table = |x: &str| {
        let a = x.find("<hp:tbl ").expect("표");
        (a, x.find("</hp:tbl>").expect("표 끝") + "</hp:tbl>".len())
    };
    let mut bad = Vec::new();
    for (para, at, want) in IN_ZONES {
        let footer = with_section(&build(Place::Header, true, &[para, "딴 문단"]), |x| x.replace("hp:header", "hp:footer"));
        let cell = section_xml(&build(Place::Cell, true, &[para, "딴 문단"]));
        let (a, b) = table(&cell);
        let in_header = with_section(&build(Place::Header, true, &["▦", "딴 문단"]), |x| {
            let (from, to) = table(&x);
            x[..from].to_string() + &cell[a..b] + &x[to..]
        });
        for (name, bytes, deep) in [("꼬리말", footer, false), ("머리말 속 칸", in_header, true)] {
            let mut spot = Place::Header.at(0, at);
            if deep {
                spot.cell.push(CellStep { control: 0, cell: 0, para: 0 });
            }
            let now = |e: &DocEngine| drawn(paragraph_of(e.core_for_test(), &spot));
            for composing in [false, true] {
                let mut e = DocEngine::open(&bytes).expect("열기");
                for text in ["ㅅ", "새", "새글"].into_iter().filter(|_| composing) {
                    e.compose(&spot, text).expect("조합");
                }
                e.apply(&[EditCmd::InsertText { at: spot.clone(), text: "새글".into() }], NOW).unwrap_or_else(|x| panic!("{para} {name}: {x:?}"));
                let saved = save(&mut e).unwrap_or_else(|x| panic!("{para} {name}: {x}"));
                let lines = [now(&e), now(&DocEngine::open(&saved).expect("다시 열기"))];
                bad.extend(lines.into_iter().filter(|line| line != want).map(|line| format!("{para} {name} {composing}: {line}")));
                while e.undo(NOW).expect("되돌리기").is_some() {}
                assert!(save(&mut e).is_ok_and(|x| x == bytes), "{para} {name}: 되돌린 저장본이 다름");
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 형광펜 뒤의 빈 누름틀은 자리가 밀려 읽히므로, 밀린 자리에 안내문과 똑같은 말이 있으면 rhwp는 그 말을 안내문으로 알고 걷는다. 받은 문서에 처음부터
/// 있든 새로 치든 그 말은 글로 남고 틀은 비어 있어야 한다. 노란 형광펜은 열한 글자, 초록은 여덟 글자 밀린다.
#[test]
fn words_like_the_guide_after_a_pen_are_not_taken() {
    let mut bad = Vec::new();
    for place in PLACES {
        for (paras, typed, want) in [
            // 받은 문서에 이미 있다.
            ("①나②{B값}가나다라마바사아자차값끝", Type(0, "앞"), "앞①나②{B값}가나다라마바사아자차값끝"),
            ("③나②{B값}가나다라마바사값끝", Type(0, "앞"), "앞③나②{B값}가나다라마바사값끝"),
            ("①나②{B값}가나다라마바사아자차값끝", Type(1, "홍"), "①나②{S홍}가나다라마바사아자차값끝"),
            ("①나②{B값}가나다라마바사아자차값끝", Cut(11, 12), "①나②{B값}가나다라마바사아자차끝"),
            ("{B값}①나②{B값}가나다라마바사아자차값끝", Type(0, "홍"), "{S홍}①나②{B값}가나다라마바사아자차값끝"),
            ("①나②{B값}{L가나다라마바사아자차값}끝", Type(13, "앞"), "①나②{B값}{L가나다라마바사아자차값}끝앞"),
            // 새로 친다.
            ("①나②{B값}가나다라마바사아자차끝", Type(11, "값"), "①나②{B값}가나다라마바사아자차값끝"),
            ("①나②{B이름}끝", Type(1, "새"), "①나②{S새}끝"),
        ] {
            let (all, want) = ([paras, "딴 문단"], [want, "딴 문단"]);
            let plain: Vec<String> = bitgeul_core::testkit::marked::plain(&want);
            let want: Vec<&str> = plain.iter().map(String::as_str).collect();
            let bytes = build(place, true, &all);
            let read = shown(&open_core(&bytes).expect("열기"), place, 1);
            if read != bitgeul_core::testkit::marked::plain(&all[..1]) {
                bad.push(format!("{place:?} {paras} 연 모습: {read:?}"));
            }
            bad.extend(Trial { name: &format!("{paras} {typed:?}"), bytes: &bytes, place, hwpx: true, want: &want }.run(steps(vec![typed.cmd(place)])));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
