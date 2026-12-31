//! 글상자 안에 그림과 표를 넣고, 바꾸고, 지운다. 저장한 것을 다시 연 모습이 화면과 같고, 되돌리면 받은 바이트다.
//! `cargo test -p bitgeul-core --all-features --test box_inside`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{CellRange, EditCmd, PicRef, Placement, TableRef, TextPos};
use bitgeul_core::testkit::{box_fixture, edit_fixture, edit_fixture_hwpx, marked::save, png_bytes, svgs, BoxSpot, EditFixture, ZoneSpot};

const NOW: u64 = 1_760_000_000_000;

fn insert(at: &TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at.clone(), text: text.into() }
}

fn shift(at: &TextPos, by: u32) -> TextPos {
    TextPos { offset: at.offset + by, ..at.clone() }
}

/// 받은 파일: 본문이나 표 칸에 글이 든 글상자. 글상자의 첫 글 자리를 함께 준다.
fn docs() -> Vec<(String, Vec<u8>, TextPos)> {
    let mut out = Vec::new();
    for hwpx in [true, false] {
        for spot in [ZoneSpot::Body, ZoneSpot::Cell] {
            let bytes = if hwpx { edit_fixture_hwpx(EditFixture::Table) } else { edit_fixture(EditFixture::Table) };
            let mut e = DocEngine::open(&bytes).expect("열기");
            let at = spot.find(e.core_for_test());
            let made = e.apply(&[EditCmd::InsertBox { at, width: 28_000, height: 18_000, placement: Placement::Inline }], NOW).expect("글상자");
            let at = made.caret.pos;
            e.apply(&[insert(&at, "상자 글입니다")], NOW).expect("상자 글");
            out.push((format!("{spot:?} hwpx={hwpx}"), save(&mut e).expect("저장"), at));
        }
    }
    out
}

/// 두 그림이 같은가. 안쪽 표의 줄은 다시 열 때 한 px 안에서 움직인다(표 칸 안의 표도 그렇다: rhwp가 hwpx의 줄을 새로 잰다).
fn alike(a: &str, b: &str) -> bool {
    let number = |c: char| c.is_ascii_digit() || c == '.';
    let words = |s: &str| s.split(|c: char| !number(c)).filter_map(|w| w.parse::<f64>().ok()).collect::<Vec<_>>();
    let rest = |s: &str| s.chars().filter(|c| !number(*c)).collect::<String>();
    let (x, y) = (words(a), words(b));
    rest(a) == rest(b) && x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| (x - y).abs() < 1.0)
}

/// 저장하고 다시 연 것이 화면과 다르면 그 까닭.
fn differs(e: &mut DocEngine) -> Option<String> {
    let (text, look) = (text_walk(e.core_for_test()), svgs(e));
    let saved = match save(e) {
        Ok(b) => b,
        Err(x) => return Some(format!("저장: {x}")),
    };
    let mut again = DocEngine::open(&saved).expect("다시 열기");
    if text_walk(again.core_for_test()) != text {
        return Some("글이 다름".into());
    }
    let now = svgs(&mut again);
    if now.len() != look.len() {
        return Some(format!("쪽 수 {} {}", look.len(), now.len()));
    }
    (0..look.len()).find(|&i| !alike(&look[i], &now[i])).map(|i| format!("{i}쪽 모습이 다름"))
}

/// 명령을 하나씩 하며 저장본을 견주고, 모두 되돌려 받은 바이트인지 본다. 다시 하면 처음 한 모습이다.
fn run(name: &str, bytes: &[u8], mut e: DocEngine, first: EditCmd, rest: impl Fn(&bitgeul_core::protocol::EditResult) -> Vec<(&'static str, EditCmd)>) -> Vec<String> {
    let mut bad = Vec::new();
    let made = match e.apply(&[first], NOW) {
        Ok(r) => r,
        Err(x) => return vec![format!("{name} 넣기: {x:?}")],
    };
    bad.extend(differs(&mut e).map(|why| format!("{name} 넣기: {why}")));
    let mut looks = vec![svgs(&mut e)];
    for (step, cmd) in rest(&made) {
        if let Err(x) = e.apply(&[cmd], NOW) {
            bad.push(format!("{name} {step}: {x:?}"));
            continue;
        }
        bad.extend(differs(&mut e).map(|why| format!("{name} {step}: {why}")));
        looks.push(svgs(&mut e));
    }
    for _ in 0..looks.len() {
        e.undo(NOW).expect("되돌리기");
    }
    if save(&mut e).expect("저장") != bytes {
        bad.push(format!("{name}: 되돌린 저장본이 받은 것과 다름"));
    }
    for (i, look) in looks.iter().enumerate() {
        e.redo(NOW).expect("다시 하기");
        if svgs(&mut e) != *look {
            bad.push(format!("{name}: {i}째를 다시 한 모습이 다름"));
        }
    }
    bad
}

#[test]
fn a_picture_goes_into_a_box() {
    let mut bad = Vec::new();
    for (name, bytes, at) in docs() {
        for offset in [0, 3] {
            let mut e = DocEngine::open(&bytes).expect("열기");
            let pic = e.put_picture(png_bytes(80, 40)).expect("그림");
            let first = EditCmd::InsertPicture { at: shift(&at, offset), name: pic.name, width: None, height: None, placement: Placement::Inline };
            bad.extend(run(&format!("그림 {offset} {name}"), &bytes, e, first, |r| {
                let target = r.picture.clone().expect("그림 자리");
                assert_eq!(target.cell, at.cell, "그림이 상자 안에 있다");
                let size = |w| EditCmd::SetPicture { target: target.clone(), width: Some(w), height: Some(w), natural: false, dx: 0, dy: 0, placement: None };
                vec![("크기", size(9_000)), ("작게", size(3_000)), ("곁의 글", insert(&shift(&at, 1), "새 글")), ("지우기", EditCmd::DeletePicture { target: PicRef { ..target.clone() } })]
            }));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

#[test]
fn a_table_goes_into_a_box() {
    let mut bad = Vec::new();
    for (name, bytes, at) in docs() {
        for offset in [0, 3, 7] {
            let e = DocEngine::open(&bytes).expect("열기");
            let first = EditCmd::TableCreate { at: shift(&at, offset), rows: 2, cols: 2 };
            bad.extend(run(&format!("표 {offset} {name}"), &bytes, e, first, |r| {
                let inside = r.caret.pos.clone();
                let (step, host) = inside.cell.split_last().expect("표 칸");
                assert_eq!(host.len(), at.cell.len(), "표가 상자 안에 있다");
                let table = TableRef { section: at.section, para: at.para, cell: host.to_vec(), control: step.control };
                let all = CellRange { top: 0, left: 0, bottom: 0, right: 1 };
                vec![
                    ("칸 글", insert(&inside, "칸 글")),
                    ("줄 넣기", EditCmd::TableInsertRow { table: table.clone(), row: 1, below: true }),
                    ("칸 넣기", EditCmd::TableInsertCol { table: table.clone(), col: 0, right: true }),
                    ("칸 지우기", EditCmd::TableDeleteCols { table: table.clone(), left: 2, right: 2 }),
                    ("배경", EditCmd::TableFill { table: table.clone(), range: all, color: Some("#ffeeaa".into()) }),
                    ("합치기", EditCmd::TableMerge { table: table.clone(), range: all }),
                    ("줄 지우기", EditCmd::TableDeleteRows { table: table.clone(), top: 2, bottom: 2 }),
                    ("상자의 앞 글", insert(&at, "앞에 ")),
                    ("표 지우기", EditCmd::TableDelete { table }),
                ]
            }));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 글상자 안 표의 칸에 친 긴 글은 hwpx에서도 hwp와 같은 데서 접힌다. rhwp는 이런 칸만은 줄이 적혀 있지 않으면 접지 않는다.
#[test]
fn long_text_wraps_in_a_table_in_a_box() {
    let long = "가나다라마바사아자차 ".repeat(8);
    let mut bad = Vec::new();
    let mut seen: Vec<Vec<(i32, i32)>> = Vec::new();
    for (name, bytes, at) in docs() {
        let mut spots = Vec::new();
        for (three, again) in [(false, false), (false, true), (true, true)] {
            let name = format!("{name} 문단 셋 {three} 다시 연 뒤 {again}");
            let mut e = DocEngine::open(&bytes).expect("열기");
            let cell = e.apply(&[EditCmd::TableCreate { at: at.clone(), rows: 2, cols: 2 }], NOW).expect("표").caret.pos;
            if three {
                e.apply(&[insert(&cell, "첫째")], NOW).expect("첫 문단");
                let next = e.apply(&[EditCmd::SplitParagraph { at: shift(&cell, 2) }], NOW).expect("나누기").caret.pos;
                e.apply(&[insert(&next, "둘째")], NOW).expect("둘째 문단");
            }
            if again {
                e = DocEngine::open(&save(&mut e).expect("저장")).expect("다시 열기");
            }
            let (first, look) = (save(&mut e).expect("저장"), svgs(&mut e));
            let cmds = [insert(&cell, &long), EditCmd::SplitParagraph { at: shift(&cell, 30) }, EditCmd::DeleteRange { from: shift(&cell, 3), to: shift(&cell, 20) }];
            for cmd in &cmds {
                let r = e.apply(std::slice::from_ref(cmd), NOW).expect("고치기").caret.rect.expect("커서");
                spots.push((r.x.round() as i32, r.y.round() as i32));
                bad.extend(differs(&mut e).map(|why| format!("{name}: {why}")));
            }
            cmds.iter().for_each(|_| drop(e.undo(NOW).expect("되돌리기")));
            if svgs(&mut e) != look || save(&mut e).expect("저장") != first {
                bad.push(format!("{name}: 되돌린 것이 처음과 다름"));
            }
        }
        seen.push(spots);
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
    let (hwpx, hwp) = seen.split_at(2);
    assert_eq!(hwpx, hwp, "hwpx와 hwp의 커서 자리");
}

/// 받은 문서의 글상자에 든 표도 고친다.
#[test]
fn a_received_table_in_a_box_is_changed() {
    let mut bad = Vec::new();
    for hwpx in [true, false] {
        let bytes = box_fixture(hwpx, false);
        let mut e = DocEngine::open(&bytes).expect("열기");
        let inside = BoxSpot::TableCell(0).find(e.core_for_test());
        let (step, host) = inside.cell.split_last().expect("표 칸");
        let table = TableRef { section: inside.section, para: inside.para, cell: host.to_vec(), control: step.control };
        assert_eq!(table_size(&mut e, &table), Some((1, 2)), "화면이 아는 표");
        let first = EditCmd::TableInsertRow { table: table.clone(), row: 0, below: true };
        bad.extend(run(&format!("받은 표 hwpx={hwpx}"), &bytes, e, first, |r| {
            vec![("새 칸의 글", insert(&r.caret.pos, "글")), ("줄 지우기", EditCmd::TableDeleteRows { table: table.clone(), top: 1, bottom: 1 }), ("표 지우기", EditCmd::TableDelete { table: table.clone() })]
        }));
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}

/// 화면이 묻는 표 목록에 나오는 줄과 칸의 수.
fn table_size(e: &mut DocEngine, table: &TableRef) -> Option<(u16, u16)> {
    let pages: Vec<u32> = (0..e.page_count().min(8)).collect();
    let all = e.tables(&pages).expect("표 목록");
    all.pages.iter().flat_map(|p| &p.tables).find(|t| t.at == *table).map(|t| (t.rows, t.cols))
}

/// 글상자 안의 그림과 표도 화면의 목록에 제 자리와 함께 실리고, 글상자 안이라고 적힌다. 상자가 그것을 덮는다고 하지 않는다.
#[test]
fn what_is_in_a_box_is_listed() {
    for (name, bytes, at) in docs() {
        let mut e = DocEngine::open(&bytes).expect("열기");
        let pic = e.put_picture(png_bytes(80, 40)).expect("그림");
        let picture = EditCmd::InsertPicture { at: shift(&at, 2), name: pic.name, width: None, height: None, placement: Placement::Inline };
        let picture = e.apply(&[picture], NOW).expect("그림 넣기").picture.expect("그림 자리");
        let mut below = at.clone();
        below.cell.last_mut().expect("상자 걸음").para += 1;
        e.apply(&[EditCmd::SplitParagraph { at: shift(&at, 5) }], NOW).expect("문단 나누기");
        let cell = e.apply(&[EditCmd::TableCreate { at: below, rows: 2, cols: 2 }], NOW).expect("표").caret.pos;
        let host = TableRef { section: cell.section, para: cell.para, cell: cell.cell[..at.cell.len()].to_vec(), control: cell.cell[at.cell.len()].control };

        let page = e.pictures(&[0]).expect("그림 목록").pages.remove(0).pictures;
        let seen: Vec<_> = page.iter().map(|i| (i.boxed, i.in_box, i.locked, i.over.len())).collect();
        assert_eq!(seen, [(true, false, false, 0), (false, true, false, 0)], "{name}");
        assert_eq!(page[1].at, picture, "{name}");
        let page = e.tables(&[0]).expect("표 목록").pages.remove(0).tables;
        let inside: Vec<_> = page.iter().filter(|t| t.in_box).map(|t| (&t.at, t.locked, t.cells.len(), t.over.len())).collect();
        assert_eq!(inside, [(&host, false, 4, 0)], "{name}");
    }
}

/// 받은 문서의 여러 글상자(떠 있는 것, 묶음 안의 것, 표 칸 안의 것)에 표와 그림을 넣는다.
#[test]
fn every_received_box_takes_them() {
    let mut bad = Vec::new();
    for hwpx in [true, false] {
        let bytes = box_fixture(hwpx, false);
        for spot in [BoxSpot::Plain, BoxSpot::GroupFirst, BoxSpot::GroupSecond, BoxSpot::WithTable, BoxSpot::Inline, BoxSpot::InCell] {
            let mut e = DocEngine::open(&bytes).expect("열기");
            let at = shift(&spot.find(e.core_for_test()), 1);
            let pic = e.put_picture(png_bytes(20, 10)).expect("그림");
            let first = EditCmd::InsertPicture { at: at.clone(), name: pic.name, width: None, height: None, placement: Placement::Inline };
            bad.extend(run(&format!("그림 {spot:?} hwpx={hwpx}"), &bytes, e, first, |r| {
                vec![("작게", EditCmd::SetPicture { target: r.picture.clone().expect("그림"), width: Some(900), height: Some(900), natural: false, dx: 0, dy: 0, placement: None })]
            }));
            let e = DocEngine::open(&bytes).expect("열기");
            bad.extend(run(&format!("표 {spot:?} hwpx={hwpx}"), &bytes, e, EditCmd::TableCreate { at: at.clone(), rows: 1, cols: 2 }, |r| vec![("칸 글", insert(&r.caret.pos, "글"))]));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
