//! odt: 앱이 화면의 모양을 잘못 알고 고침을 세웠어도, 화면과 다르게 보일 파일을 말없이 저장하지 않는다. 그런 흠을 흉내 내려고 화면의 문서를
//! 고침 길 밖에서 바꾼다.
//! `cargo test -p bitgeul-core --all-features --test odt_seen`

mod odt_kit;

use bitgeul_core::protocol::{EditCmd, SaveState};
use odt_kit::{at, lo_odt, p, table, Bench, THINGS};
use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, ColumnBreakType};
use rhwp::model::style::Alignment;
use rhwp::model::table::{Table, VerticalAlign};
use rhwp::DocumentCore;

fn doc() -> Bench {
    let grid = table("T8", &["A3", "A5"], &[&[&p("Standard", "칸 하나"), &p("Standard", "칸 둘")]]);
    Bench::new("글.odt", &lo_odt(THINGS, &(p("Standard", "앞 글") + &p("Standard", "고칠 글 ABC") + &grid + &p("Standard", "뒤 글") + &p("PC", "끝"))))
}

fn ins(para: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, 0), text: text.into() }
}

fn change(b: &Bench, f: impl FnOnce(&mut DocumentCore) + Send + 'static) {
    b.now(move |e| f(e.core_mut_for_test()));
}

fn grid(core: &mut DocumentCore, para: usize) -> &mut Table {
    let found = core.document_mut().sections[0].paragraphs[para].controls.iter_mut().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None });
    found.unwrap()
}

/// 저장이 거절되고 파일은 그대로다. 되돌리면 다시 저장된다.
#[track_caller]
fn refuses(what: &str, b: &Bench) {
    let was = std::fs::read(&b.path).unwrap();
    let state = b.m.save_now(&b.id).unwrap();
    assert!(matches!(state, SaveState::Problem { .. }), "{what}: {state:?}\n{}", b.body());
    assert!(std::fs::read(&b.path).unwrap() == was, "{what}: 파일이 바뀌었다");
}

/// 받은 모양이라는 꼬리표가 없는 글자는 화면의 크기와 색 그대로 저장된다. 다른 문단은 그대로다.
#[test]
fn text_without_a_mark_is_saved_as_it_shows() {
    let b = doc();
    b.run(ins(1, "새 "));
    change(&b, |core| {
        let shapes = &mut core.document_mut().doc_info.char_shapes;
        let bare = rhwp::model::style::CharShape { shadow_offset_x: 0, shadow_color: 0, base_size: 3000, text_color: 0x0000FF, bold: true, raw_data: None, ..shapes[0].clone() };
        shapes.push(bare);
        let id = shapes.len() as u32 - 1;
        let p = &mut core.document_mut().sections[0].paragraphs[1];
        p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: id }];
        p.line_segs.clear();
        core.refresh_section_native(0).unwrap();
    });
    b.same("꼬리표 없는 글자");
    let body = b.body();
    // 스타일이 말하지 않아도 그렇게 보이는 것은 적지 않는다.
    assert!(!body.contains("letter-spacing") && !body.contains("text-scale") && body.contains("fo:font-size=\"30pt\"") && body.contains("fo:color=\"#ff0000\""), "{body}");
    assert!(body.contains(&p("Standard", "앞 글")) && body.contains(&p("Standard", "뒤 글")), "{body}");
}

/// 문단의 쪽 나눔이나 정렬이 화면과 다르게 저장될 것이면 저장하지 않는다. 고친 문단이 아니어도 그렇다.
#[test]
fn a_paragraph_that_would_look_otherwise_is_not_saved() {
    for para in [1, 3] {
        let b = doc();
        b.run(ins(1, "새 "));
        change(&b, move |core| core.document_mut().sections[0].paragraphs[para].column_type = ColumnBreakType::Page);
        refuses("쪽 나눔", &b);
        change(&b, move |core| core.document_mut().sections[0].paragraphs[para].column_type = ColumnBreakType::None);
        b.run(ins(1, "또 "));
        b.same("쪽 나눔을 뗀 뒤");
        b.run(ins(1, "다시 "));
        change(&b, move |core| {
            let id = core.document().sections[0].paragraphs[para].para_shape_id;
            let shapes = &mut core.document_mut().doc_info.para_shapes;
            let right = rhwp::model::style::ParaShape { alignment: Alignment::Right, raw_data: None, ..shapes[usize::from(id)].clone() };
            shapes.push(right);
            let id = shapes.len() as u16 - 1;
            core.document_mut().sections[0].paragraphs[para].para_shape_id = id;
        });
        refuses("정렬", &b);
    }
}

/// 새 표와 줄을 더한 표의 너비·선·바탕·세로 자리가 화면과 다르게 저장될 것이면 저장하지 않는다.
#[test]
fn a_table_that_would_look_otherwise_is_not_saved() {
    let new = || EditCmd::TableCreate { at: at(3, 0), rows: 2, cols: 2 };
    let more = || EditCmd::TableInsertRow { table: bitgeul_core::protocol::TableRef { section: 0, para: 2, cell: vec![], control: 0 }, row: 0, below: true };
    type Change = fn(&mut DocumentCore, usize);
    let changes: [(&str, Change); 5] = [
        ("쪽 나눔", |core, para| core.document_mut().sections[0].paragraphs[para].column_type = ColumnBreakType::Page),
        ("너비", |core, para| grid(core, para).cells[1].width += 500),
        ("세로 자리", |core, para| grid(core, para).cells[0].vertical_align = VerticalAlign::Bottom),
        ("선", |core, para| {
            let id = usize::from(grid(core, para).cells[2].border_fill_id);
            let fills = &mut core.document_mut().doc_info.border_fills;
            let mut thick = fills[id - 1].clone();
            thick.borders[0].width += 5;
            fills.push(thick);
            let id = fills.len() as u16;
            grid(core, para).cells[2].border_fill_id = id;
        }),
        ("칸 글자", |core, para| {
            let id = grid(core, para).cells[3].paragraphs[0].char_shapes[0].char_shape_id;
            let shapes = &mut core.document_mut().doc_info.char_shapes;
            let mut big = shapes[id as usize].clone();
            big.base_size *= 3;
            // 꼬리표는 바뀐 모양 자신을 가리킨다: 저장은 덧입힌 것이 없다고 안다.
            big.shadow_color = shapes[id as usize].shadow_color;
            shapes[id as usize] = big;
        }),
    ];
    for (name, change_it) in changes {
        for (what, cmd, near) in [("새 표", new(), 3..5), ("줄 더하기", more(), 2..3)] {
            let b = doc();
            b.run(cmd);
            let para = b.now(move |e| near.clone().find(|p| e.core_for_test().document().sections[0].paragraphs[*p].controls.iter().any(|c| matches!(c, Control::Table(_))))).unwrap();
            b.same(what);
            // 이미 저장한 것과 달라지게 글도 친다.
            b.run(ins(1, "가"));
            change(&b, move |core| change_it(core, para));
            refuses(&format!("{what} {name}"), &b);
        }
    }
}
