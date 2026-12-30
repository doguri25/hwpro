//! 그림과 표의 캡션(`PictureCaption`·`TableCaption`): 저장한 파일을 다시 연 모습이 화면과 같은지, 되돌리면 받은 파일과 바이트까지 같은지,
//! 표나 그림을 넣고 옮기고 지우면 뒤 캡션의 번호가 그 자리에서 고쳐지는지.
//! `cargo test -p bitgeul-core --all-features --test caption`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CaptionInfo, CaptionSet, CaptionSide, CellStep, EditCmd, ErrorCode, PicRef, Placement, TablePlacement, TextPos};
use bitgeul_core::testkit::{caption_table_fixture, e2e_pictures_fixture, marked, numbered_fixture};

fn at(para: u32) -> PicRef {
    PicRef { section: 0, para, cell: vec![], control: 0 }
}

fn in_cell() -> PicRef {
    PicRef { section: 0, para: 3, cell: vec![CellStep { control: 0, cell: 1, para: 0 }], control: 0 }
}

fn text(t: &str) -> Option<CaptionSet> {
    Some(CaptionSet { text: Some(t.into()), side: None })
}

fn side(s: CaptionSide) -> Option<CaptionSet> {
    Some(CaptionSet { text: None, side: Some(s) })
}

fn pic(target: &PicRef, caption: Option<CaptionSet>) -> EditCmd {
    EditCmd::PictureCaption { target: target.clone(), caption }
}

fn table(para: u32, caption: Option<CaptionSet>) -> EditCmd {
    EditCmd::TableCaption { table: at(para), caption }
}

fn run(e: &mut DocEngine, cmd: EditCmd) {
    e.apply(std::slice::from_ref(&cmd), marked::NOW).unwrap_or_else(|x| panic!("{cmd:?}: {x:?}"));
}

/// 모든 쪽의 그림. 좌표는 소수 셋째 자리까지만 본다(더하는 차례에 따라 끝자리가 다르다).
fn svgs(e: &mut DocEngine) -> Vec<String> {
    let round = |svg: &str| {
        let mut out = String::with_capacity(svg.len());
        for (i, part) in svg.split('.').enumerate() {
            if i > 0 {
                out.push('.');
            }
            let digits = part.bytes().take_while(u8::is_ascii_digit).count();
            let after = i > 0 && out.trim_end_matches('.').ends_with(|c: char| c.is_ascii_digit());
            if after && digits > 3 {
                let kept = (part[..4].parse::<u32>().unwrap_or(0) + 5) / 10;
                out.push_str(&format!("{kept:03}"));
                out.push_str(&part[digits..]);
            } else if after {
                out.push_str(&format!("{:0<3}", &part[..digits]));
                out.push_str(&part[digits..]);
            } else {
                out.push_str(part);
            }
        }
        out
    };
    (0..e.page_count()).map(|p| round(&e.render_svg(p).unwrap())).collect()
}

/// 화면에 보이는 글을 문서 차례로 이은 것에서 `name` 뒤의 번호들.
fn shown(e: &mut DocEngine, name: &str) -> Vec<String> {
    let mut all = String::new();
    for svg in svgs(e) {
        let mut rest = svg.as_str();
        while let Some(i) = rest.find("<text") {
            rest = &rest[i..];
            let (Some(a), Some(b)) = (rest.find('>'), rest.find("</text>")) else { break };
            all.push_str(&rest[a + 1..b]);
            rest = &rest[b..];
        }
    }
    let all: String = all.chars().filter(|c| !c.is_whitespace()).collect();
    all.match_indices(name).map(|(i, _)| all[i + name.len()..].chars().take_while(char::is_ascii_digit).collect()).filter(|n: &String| !n.is_empty()).collect()
}

fn picture_caption(e: &mut DocEngine, target: &PicRef) -> Option<CaptionInfo> {
    let pages: Vec<u32> = (0..e.page_count()).collect();
    e.pictures(&pages).unwrap().pages.into_iter().flat_map(|p| p.pictures).find(|p| p.at == *target).unwrap().caption
}

fn table_caption(e: &mut DocEngine, para: u32) -> Option<CaptionInfo> {
    let pages: Vec<u32> = (0..e.page_count()).collect();
    e.tables(&pages).unwrap().pages.into_iter().flat_map(|p| p.tables).find(|t| t.at == at(para)).unwrap().caption
}

/// 저장해 다시 연 것의 모든 쪽이 화면과 같다.
fn same_after_saving(e: &mut DocEngine, what: &str) -> DocEngine {
    let before = svgs(e);
    let saved = marked::save(e).unwrap_or_else(|x| panic!("{what}: {x}"));
    let mut again = DocEngine::open(&saved).unwrap();
    let after = svgs(&mut again);
    if let Some(p) = (0..before.len().max(after.len())).find(|p| before.get(*p) != after.get(*p)) {
        let _ = std::fs::write("/tmp/cap_before.svg", before.get(p).cloned().unwrap_or_default());
        let _ = std::fs::write("/tmp/cap_after.svg", after.get(p).cloned().unwrap_or_default());
        panic!("{what}: {p}쪽 그림이 다름({}쪽 → {}쪽)", before.len(), after.len());
    }
    again
}

fn info(text: &str, side: CaptionSide) -> Option<CaptionInfo> {
    Some(CaptionInfo { text: text.into(), side, fixed: false })
}

/// 본문의 떠 있는 그림, 글자처럼 놓인 그림, 칸의 그림에 캡션을 달고 고치고 옮기고 없앤다.
#[test]
fn picture_captions_are_made_edited_and_saved() {
    let long = "꽤 긴 캡션이라 그림의 너비를 넘어 여러 줄로 나뉘어야 하는 글입니다";
    for hwpx in [false, true] {
        let bytes = e2e_pictures_fixture(hwpx);
        for (name, target, inline) in [("떠 있음", at(1), false), ("글자처럼", at(1), true), ("칸", in_cell(), false), ("칸 글자처럼", in_cell(), true)] {
            let what = format!("hwpx {hwpx} {name}");
            let mut e = DocEngine::open(&bytes).unwrap();
            let start = svgs(&mut e);
            let mut steps = 0;
            if inline {
                run(&mut e, EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Inline) });
                steps += 1;
            }
            assert_eq!(picture_caption(&mut e, &target), None);
            for (change, want) in [
                (text("학교 전경"), info("학교 전경", CaptionSide::Bottom)),
                (text(long), info(long, CaptionSide::Bottom)),
                (side(CaptionSide::Top), info(long, CaptionSide::Top)),
                (text(""), info("", CaptionSide::Top)),
                (side(CaptionSide::Right), info("", CaptionSide::Right)),
                (Some(CaptionSet { text: Some(" 끝 ".into()), side: Some(CaptionSide::Bottom) }), info("끝", CaptionSide::Bottom)),
                (None, None),
            ] {
                run(&mut e, pic(&target, change.clone()));
                steps += 1;
                assert_eq!(picture_caption(&mut e, &target), want, "{what}");
                let mut again = same_after_saving(&mut e, &format!("{what} {change:?}"));
                assert_eq!(picture_caption(&mut again, &target), want, "{what}");
            }
            for _ in 0..steps {
                e.undo(marked::NOW).unwrap().unwrap();
            }
            assert_eq!(svgs(&mut e), start, "{what}: 되돌린 화면");
            assert!(marked::save(&mut e).unwrap() == bytes, "{what}: 되돌린 바이트");
            while e.redo(marked::NOW).unwrap().is_some() {}
            assert_eq!(picture_caption(&mut e, &target), None);
        }
    }
}

#[test]
fn table_captions_are_made_edited_and_saved() {
    for hwpx in [false, true] {
        let bytes = e2e_pictures_fixture(hwpx);
        for to in [None, Some(TablePlacement::Block), Some(TablePlacement::Inline), Some(TablePlacement::Wrap)] {
            let what = format!("hwpx {hwpx} {to:?}");
            let mut e = DocEngine::open(&bytes).unwrap();
            let start = svgs(&mut e);
            if let Some(to) = to {
                run(&mut e, EditCmd::TableSet { table: at(3), width: None, height: None, dx: 0, dy: 0, placement: Some(to) });
            }
            for (change, want) in [
                (text("분기별 예산"), info("분기별 예산", CaptionSide::Top)),
                (text("분기별 예산과 집행"), info("분기별 예산과 집행", CaptionSide::Top)),
                (side(CaptionSide::Bottom), info("분기별 예산과 집행", CaptionSide::Bottom)),
                (None, None),
            ] {
                run(&mut e, table(3, change.clone()));
                assert_eq!(table_caption(&mut e, 3), want, "{what}");
                let mut again = same_after_saving(&mut e, &format!("{what} {change:?}"));
                assert_eq!(table_caption(&mut again, 3), want, "{what}");
            }
            while e.undo(marked::NOW).unwrap().is_some() {}
            assert_eq!(svgs(&mut e), start, "{what}: 되돌린 화면");
            assert!(marked::save(&mut e).unwrap() == bytes, "{what}: 되돌린 바이트");
        }
    }
}

/// 번호는 개체를 센다. 넣고 지우고 옮기면 그 자리에서 뒤 번호가 고쳐지고, 되돌리면 돌아온다.
#[test]
fn numbers_follow_when_tables_and_pictures_come_and_go() {
    for hwpx in [false, true] {
        let bytes = numbered_fixture(hwpx);
        let mut e = DocEngine::open(&bytes).unwrap();
        let start = svgs(&mut e);
        // 떠 있는 그림은 글보다 뒤에 그려져 차례가 다르다. 번호만 모아 견준다.
        let nums = |e: &mut DocEngine, name: &str| {
            let mut v = shown(e, name);
            v.sort();
            v
        };
        assert_eq!((nums(&mut e, "표"), nums(&mut e, "그림")), (vec!["1".to_string(), "3".into()], vec!["1".to_string(), "2".into()]), "hwpx {hwpx}");
        let here = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
        let cases: Vec<(&str, EditCmd, &[&str], &[&str])> = vec![
            ("표 넣기", EditCmd::TableCreate { at: here(0), rows: 1, cols: 1 }, &["2", "4"], &["1", "2"]),
            ("캡션 없는 표 지우기", EditCmd::TableDelete { table: at(5) }, &["1", "2"], &["1", "2"]),
            ("첫 표 지우기", EditCmd::TableDelete { table: at(3) }, &["2"], &["1", "2"]),
            ("첫 표를 뒤로", EditCmd::TableMove { table: at(3), para: 6, after: true }, &["2", "3"], &["1", "2"]),
            ("그림 지우기", EditCmd::DeletePicture { target: at(1) }, &["1", "3"], &["1"]),
            ("캡션만 없애기", table(3, None), &["3"], &["1", "2"]),
            ("둘째 표에 달기", table(5, text("새 표")), &["1", "2", "3"], &["1", "2"]),
        ];
        for (name, cmd, tables, pics) in cases {
            run(&mut e, cmd);
            let what = format!("hwpx {hwpx} {name}");
            assert_eq!((nums(&mut e, "표"), nums(&mut e, "그림")), (tables.iter().map(|s| s.to_string()).collect(), pics.iter().map(|s| s.to_string()).collect()), "{what}");
            same_after_saving(&mut e, &what);
            e.undo(marked::NOW).unwrap().unwrap();
            assert_eq!(svgs(&mut e), start, "{what}: 되돌린 화면");
        }
        assert!(marked::save(&mut e).unwrap() == bytes);
    }
}

#[test]
fn captions_that_cannot_be_edited_say_so() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&e2e_pictures_fixture(hwpx)).unwrap();
        let code = |e: &mut DocEngine, cmd: EditCmd| e.apply(&[cmd], marked::NOW).unwrap_err().code;
        assert_eq!(code(&mut e, pic(&at(1), text("두\n줄"))), ErrorCode::BadArgs);
        assert_eq!(code(&mut e, pic(&at(1), text(&"가".repeat(501)))), ErrorCode::BadArgs);
        assert_eq!(code(&mut e, EditCmd::TableCaption { table: in_cell(), caption: text("칸 안") }), ErrorCode::BadArgs);
        assert_eq!(code(&mut e, table(1, text("그림"))), ErrorCode::BadPosition);
        // 없는 캡션을 없애거나 같은 것으로 고치면 아무 일도 없다.
        let rev = e.revision();
        run(&mut e, pic(&at(1), None));
        run(&mut e, table(3, None));
        assert_eq!(e.revision(), rev);
        run(&mut e, pic(&at(1), text("하나")));
        let rev = e.revision();
        run(&mut e, pic(&at(1), text("하나 ")));
        assert_eq!(e.revision(), rev);
    }
}

/// 번호 없이 글만 있는 받은 캡션도 고친다.
#[test]
fn received_captions_are_edited() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&caption_table_fixture(hwpx)).unwrap();
        let was = table_caption(&mut e, 1).unwrap();
        assert_eq!((was.text.as_str(), was.fixed), ("표 제목", false));
        run(&mut e, table(1, text("고친 제목")));
        let mut again = same_after_saving(&mut e, &format!("hwpx {hwpx}"));
        assert_eq!(table_caption(&mut again, 1).unwrap(), CaptionInfo { text: "고친 제목".into(), ..was });
    }
}

/// 빛글에서 만든 표 바로 뒤에 표를 또 만들어도 다시 연 자리가 화면과 같다(hwpx에는 rhwp가 잰 줄이 적히지 않는다).
#[test]
fn a_table_made_right_after_another_stays_in_place() {
    for hwpx in [false, true] {
        let mut e = DocEngine::open(&e2e_pictures_fixture(hwpx)).unwrap();
        let here = |para| TextPos { section: 0, para, offset: 0, cell: vec![] };
        for para in [0, 2, 4] {
            run(&mut e, EditCmd::TableCreate { at: here(para), rows: 2, cols: 2 });
            same_after_saving(&mut e, &format!("hwpx {hwpx} 표 {para}"));
        }
        run(&mut e, table(1, text("첫 표")));
        run(&mut e, table(2, text("둘째 표")));
        run(&mut e, EditCmd::InsertText { at: here(6), text: "뒤에 친 글".into() });
        same_after_saving(&mut e, &format!("hwpx {hwpx} 캡션과 글"));
    }
}
