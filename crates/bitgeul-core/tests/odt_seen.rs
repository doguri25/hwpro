//! odt: 앱이 화면의 모양을 잘못 알고 고침을 세웠어도, 화면과 다르게 보일 파일을 말없이 저장하지 않는다. 그런 흠을 흉내 내려고 화면의 문서를
//! 고침 길 밖에서 바꾼다.
//! `cargo test -p bitgeul-core --all-features --test odt_seen`

mod odt_kit;

use bitgeul_core::protocol::{BlockKind, EditCmd, ErrorCode, SaveState};
use odt_kit::{at, h, lo_odt, p, style, table, Bench, THINGS};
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

/// 겹 목록과 글머리표 목록이 든 문서. 첫 문단만 목록 밖이다.
fn lists() -> Bench {
    let place = |n: u32| format!("<style:list-level-properties text:space-before=\"{n}cm\" text:min-label-width=\"0.6cm\"/>");
    let num = |n: u32, f: &str| format!("<text:list-level-style-number text:level=\"{n}\" style:num-suffix=\".\" text:display-levels=\"{n}\" style:num-format=\"{f}\">{}</text:list-level-style-number>", place(n));
    let dot = format!("<text:list-level-style-bullet text:level=\"1\" text:bullet-char=\"•\">{}</text:list-level-style-bullet>", place(1));
    let autos = format!("{THINGS}<text:list-style style:name=\"L1\">{}{}</text:list-style><text:list-style style:name=\"L2\">{dot}</text:list-style>", num(1, "1"), num(2, "가"));
    let item = |inner: &str| format!("<text:list-item>{inner}</text:list-item>");
    let inner = format!("<text:list>{}{}</text:list>", item(&p("Standard", "안 하나")), item(&p("Standard", "안 둘")));
    let body = p("Standard", "앞 글")
        + &format!("<text:list text:style-name=\"L1\">{}{}</text:list>", item(&(p("Standard", "하나") + &inner)), item(&p("Standard", "둘")))
        + &format!("<text:list text:style-name=\"L2\">{}</text:list>", item(&p("Standard", "점")))
        + &p("Standard", "끝");
    Bench::new("글.odt", &lo_odt(&autos, &body))
}

/// 문단 `para`의 문단 모양을 그 자리에서 바꾼다: 저장은 어느 목록의 어느 깊이인지 모양의 번호로 안다.
fn reshape(core: &mut DocumentCore, para: usize, f: impl FnOnce(&mut rhwp::model::style::ParaShape)) {
    let id = usize::from(core.document().sections[0].paragraphs[para].para_shape_id);
    f(&mut core.document_mut().doc_info.para_shapes[id]);
    core.refresh_section_native(0).unwrap();
}

/// 화면에 그려진 번호와 기호, 깊이와 자리가 저장본의 것과 다르면 저장하지 않는다. 고친 문단이 아니어도 그렇다.
#[test]
fn a_list_that_would_look_otherwise_is_not_saved() {
    use rhwp::model::paragraph::NumberingRestart;
    use rhwp::model::style::HeadType;
    type Change = fn(&mut DocumentCore);
    let changes: [(&str, Change); 7] = [
        ("번호", |core| {
            core.document_mut().sections[0].paragraphs[4].numbering_restart = Some(NumberingRestart::NewStart(7));
            core.refresh_section_native(0).unwrap();
        }),
        ("안쪽 번호", |core| {
            core.document_mut().sections[0].paragraphs[3].numbering_restart = Some(NumberingRestart::NewStart(5));
            core.refresh_section_native(0).unwrap();
        }),
        ("기호", |core| {
            let id = core.document().sections[0].paragraphs[5].para_shape_id;
            let bullet = usize::from(core.document().doc_info.para_shapes[usize::from(id)].numbering_id) - 1;
            core.document_mut().doc_info.bullets[bullet].bullet_char = '▪';
        }),
        ("깊이", |core| reshape(core, 3, |s| s.para_level += 1)),
        ("자리", |core| reshape(core, 4, |s| s.margin_left += 1_000)),
        ("머리", |core| reshape(core, 5, |s| s.head_type = HeadType::None)),
        ("없는 목록", |core| {
            let item = core.document().sections[0].paragraphs[5].para_shape_id;
            let head = core.document().doc_info.para_shapes[usize::from(item)].clone();
            reshape(core, 6, |s| (s.head_type, s.numbering_id, s.margin_left, s.attr1) = (head.head_type, head.numbering_id, head.margin_left, head.attr1));
        }),
    ];
    for (what, change_it) in changes {
        for edited in [0, 2] {
            let b = lists();
            b.run(ins(edited, "새 "));
            b.same("고친 뒤");
            b.run(ins(edited, "또 "));
            change(&b, change_it);
            refuses(what, &b);
        }
    }
}

/// 목록이 든 문서의 저장은 헛되이 막히지 않는다: 나누고 합치고, 목록을 만들고 풀고, 모두 되돌려도 저장된다.
#[test]
fn edits_around_lists_are_saved_as_they_show() {
    let b = lists();
    let was = std::fs::read(&b.path).unwrap();
    let kind = |from: usize, to: usize, block| EditCmd::SetBlockKind { start: at(from, 0), end: at(to, 0), block };
    let steps = [
        EditCmd::SplitParagraph { at: at(2, 2) },
        ins(3, "New 3 "),
        EditCmd::JoinWithPrevious { at: at(4, 0) },
        kind(0, 0, BlockKind::Number),
        kind(0, 0, BlockKind::Body),
        kind(5, 6, BlockKind::Bullet),
        kind(4, 4, BlockKind::Body),
        EditCmd::DeleteRange { from: at(1, 1), to: at(3, 1) },
    ];
    for (i, cmd) in steps.into_iter().enumerate() {
        b.run(cmd);
        b.same(&format!("{i}째"));
    }
    while b.m.undo(&b.id).unwrap().is_some() {}
    assert_eq!(b.m.save_now(&b.id).unwrap(), SaveState::Saved);
    assert!(std::fs::read(&b.path).unwrap() == was, "모두 되돌림");
}

/// 새 쪽에서 시작하는 문단은 이웃한 목록에 들지 않고 새 목록이 된다: 쪽 나눔이 화면과 저장본에 함께 남는다. 그렇게 적을 수 없는 제목은 명령을 할 때
/// 거절한다. 받아 놓고 저장에서 막히지 않는다.
#[test]
fn a_paragraph_on_a_new_page_becomes_a_list_of_its_own() {
    let cut = "fo:break-before=\"page\"";
    let autos = format!("{THINGS}{}{}", style("paragraph", "P2", "Standard", &format!("{cut} fo:margin-left=\"0.5in\""), ""), style("paragraph", "H2", "Heading_20_2", cut, ""));
    let head = h(2, "새 쪽 제목").replace("Heading_20_2", "H2");
    assert!(head.contains("\"H2\""), "{head}");
    let b = Bench::new("글.odt", &lo_odt(&autos, &(p("Standard", "하나") + &p("Standard", "둘") + &p("P2", "새 쪽 page") + &p("Standard", "넷") + &head + &p("Standard", "끝"))));
    let kind = |from: usize, to: usize, block| EditCmd::SetBlockKind { start: at(from, 0), end: at(to, 0), block };
    let cuts = |b: &Bench| b.now(|e| e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.column_type == ColumnBreakType::Page).collect::<Vec<_>>());
    let was = cuts(&b);
    assert_eq!(was, [false, false, true, false, true, false]);
    for block in [BlockKind::Bullet, BlockKind::Number] {
        b.run(kind(0, 1, block));
        b.same("이웃 목록");
        for to in [2, 3] {
            b.run(kind(2, to, block));
            b.same("새 쪽의 문단");
            assert_eq!(cuts(&b), was);
            assert!(b.body().contains("text:style-name=\"P2\""), "{}", b.body());
        }
        b.run(ins(2, "더 "));
        b.same("새 쪽의 항목에 친 글");
        b.run(kind(2, 3, BlockKind::Body));
        b.same("목록에서 나옴");
        assert_eq!(cuts(&b), was);
        for (from, to) in [(4, 4), (3, 5)] {
            assert_eq!(b.m.edit(&b.id, vec![kind(from, to, block)]).unwrap_err(), ErrorCode::OdtEditUnsupported);
            b.same("거절한 뒤");
        }
        assert_eq!(b.m.edit(&b.id, vec![kind(4, 4, BlockKind::Body)]).unwrap_err(), ErrorCode::OdtEditUnsupported);
        b.same("제목을 거절한 뒤");
    }
    b.back();
    // 받은 번호 목록 뒤에서는 1부터 새로 센다. 보통 문단은 그 목록에 들어 이어 센다.
    let list = "<text:list-style style:name=\"L1\"><text:list-level-style-number text:level=\"1\" style:num-suffix=\".\" style:num-format=\"1\"><style:list-level-properties text:space-before=\"1cm\" text:min-label-width=\"0.6cm\"/></text:list-level-style-number></text:list-style>";
    let items = format!("<text:list text:style-name=\"L1\"><text:list-item>{}</text:list-item><text:list-item>{}</text:list-item></text:list>", p("Standard", "하나"), p("Standard", "둘"));
    for (next, mark) in [("P2", "1."), ("Standard", "3.")] {
        let b = Bench::new("글.odt", &lo_odt(&(autos.clone() + list), &(items.clone() + &p(next, "셋") + &p("Standard", "끝"))));
        b.run(kind(2, 2, BlockKind::Number));
        b.same(next);
        assert_eq!(b.now(|e| bitgeul_core::testkit::outline(e.core_for_test())[2].0.clone().unwrap().0), mark, "{next}");
        b.back();
    }
}

/// 그림을 지운 자리가 이웃한 목록에 들면 그림이 쓰던 스타일이 아니라 이웃 항목의 것을 쓴다. 목록 밖에서는 그림의 것이 남는다.
#[test]
fn a_place_a_picture_left_can_join_a_list() {
    let frame = odt_kit::frame("G", "", &["media/a.png"]);
    let bytes = lo_odt(THINGS, &(p("Standard", "하나") + &p("PC", &frame) + &p("Standard", "둘")));
    let b = Bench::new("글.odt", &odt_kit::with_media(&bytes, &[("media/a.png", "image/png", &bitgeul_core::testkit::png_bytes(120, 80))]));
    let kind = |para: usize, block| EditCmd::SetBlockKind { start: at(para, 0), end: at(para, 0), block };
    b.run(EditCmd::DeletePicture { target: bitgeul_core::protocol::PicRef { section: 0, para: 1, cell: vec![], control: 0 } });
    b.same("그림을 지움");
    assert!(b.body().contains("<text:p text:style-name=\"PC\">"), "{}", b.body());
    b.run(kind(0, BlockKind::Number));
    b.run(kind(1, BlockKind::Number));
    b.same("이웃 목록에 듦");
    b.run(ins(1, "새 글"));
    b.same("친 글");
    b.run(kind(1, BlockKind::Body));
    b.same("목록에서 나옴");
    b.back();
}

/// 문단의 테두리는 화면에 그리지 않는다. 그래도 화면의 문단이 온 스타일의 것과 저장본의 것이 다르면 저장하지 않는다: 말없이 두르거나 벗기지 않는다.
#[test]
fn a_border_the_page_does_not_show_is_still_compared() {
    let autos = format!("{THINGS}{}", style("paragraph", "PX", "Standard", "fo:border=\"0.99pt solid #cc0000\" fo:border-top=\"none\"", ""));
    let inside = table("T8", &["A3", "A5"], &[&[&p("Standard", "칸 하나"), &p("PX", "칸 상자")]]);
    let b = Bench::new("글.odt", &lo_odt(&autos, &(p("Standard", "앞 글") + &p("PX", "상자 글") + &inside + &p("Standard", "끝"))));
    // 문단이 어느 스타일에서 왔는지는 문단 모양의 표시가 안다. 칸 안의 `k`번 칸이면 `cell`이다.
    fn mark(core: &mut DocumentCore, para: usize, cell: Option<usize>, new: Option<u32>) -> u32 {
        let id = match cell {
            Some(k) => grid(core, para).cells[k].paragraphs[0].para_shape_id,
            None => core.document().sections[0].paragraphs[para].para_shape_id,
        };
        let was = &mut core.document_mut().doc_info.para_shapes[usize::from(id)].attr3;
        let old = *was;
        *was = new.unwrap_or(old);
        old
    }
    let ink = |k: usize| EditCmd::InsertText { at: odt_kit::cell(2, k, 0, 0), text: "새 ".into() };
    let cases = [(ins(0, "새 "), 0, None, 1, None), (ins(1, "새 "), 1, None, 0, None), (ink(0), 2, Some(0), 1, None), (ink(1), 2, Some(1), 0, None)];
    for (cmd, para, cell, other, there) in cases {
        b.run(cmd.clone());
        b.same("바르게 적은 것");
        b.run(cmd);
        // 다른 스타일에서 왔거나, 어느 스타일에서 왔는지 모른다.
        for lose in [false, true] {
            let swapped = b.now(move |e| {
                let core = e.core_mut_for_test();
                let new = if lose { mark(core, para, cell, None) & 0x1f } else { mark(core, other, there, None) };
                mark(core, para, cell, Some(new))
            });
            // 테두리가 없는 문단은 표시를 잃어도 두른 것으로 보이지 않는다.
            if lose && swapped & 0x20 == 0 {
                b.same("표시를 잃은 보통 문단");
                b.run(ins(3, "더 "));
            } else {
                refuses("테두리", &b);
            }
            change(&b, move |core| {
                mark(core, para, cell, Some(swapped));
            });
        }
        b.same("되돌려 놓은 뒤");
    }
}
