//! odt의 표와 그림을 고친 뒤 화면과 저장본이 같은가: 줄과 칸 지우기, 그림 지우기, 표의 너비, 새 표, 그림의 자르기와 돌리기.
//! `cargo test -p bitgeul-core --all-features --test odt_things`

mod odt_kit;

use bitgeul_core::protocol::{EditCmd, ErrorCode, PicRef, TableRef, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use odt_kit::{at, cell, frame, lo_odt, p, table, with_media, Bench, THINGS};

fn t(para: u32) -> TableRef {
    TableRef { section: 0, para, cell: vec![], control: 0 }
}

fn row_at(para: u32, row: u16, below: bool) -> EditCmd {
    EditCmd::TableInsertRow { table: t(para), row, below }
}

fn col_at(para: u32, col: u16, right: bool) -> EditCmd {
    EditCmd::TableInsertCol { table: t(para), col, right }
}

fn drop_rows(para: u32, top: u16, bottom: u16) -> EditCmd {
    EditCmd::TableDeleteRows { table: t(para), top, bottom }
}

fn drop_cols(para: u32, left: u16, right: u16) -> EditCmd {
    EditCmd::TableDeleteCols { table: t(para), left, right }
}

fn s(text: &str) -> String {
    p("Standard", text)
}

fn doc(body: &str) -> Vec<u8> {
    with_media(&lo_odt(THINGS, &(s("앞") + body + &s("뒤"))), &[("Pictures/a.png", "image/png", &png_bytes(60, 40))])
}

/// 거절하고 아무것도 바뀌지 않는다.
#[track_caller]
fn refused(b: &Bench, cmd: EditCmd, code: ErrorCode) {
    let was = b.now(|e| odt_kit::whole(e.core_for_test()));
    assert_eq!(b.m.edit(&b.id, vec![cmd.clone()]).map(|r| r.revision), Err(code), "{cmd:?}");
    assert_eq!(b.now(|e| odt_kit::whole(e.core_for_test())), was);
}

/// 받은 칸이 하나도 남지 않으면 표의 배경과 테두리, 너비를 적을 데가 없다. 그렇게 되는 줄·칸 지우기는 받지 않는다.
#[test]
fn a_received_table_keeps_one_of_its_cells() {
    let (a, b2) = (p("PC", "가"), p("PC", "나"));
    let one = doc(&table("T8", &["A3", "A5"], &[&[&a, &b2]]));
    let two = doc(&table("T8", &["A3", "A5"], &[&[&a, &b2], &[&b2, &a]]));
    for (name, doc, more, gone) in [
        ("한 줄", &one, row_at(1, 0, true), drop_rows(1, 0, 0)),
        ("두 줄", &two, row_at(1, 1, true), drop_rows(1, 0, 1)),
        ("칸", &two, col_at(1, 1, true), drop_cols(1, 0, 1)),
        ("왼쪽 칸", &two, col_at(1, 0, false), drop_cols(1, 1, 2)),
    ] {
        let b = Bench::new("글.odt", doc);
        b.run(more.clone());
        b.same(name);
        refused(&b, gone, ErrorCode::OdtEditUnsupported);
        b.same(name);
        b.back();
    }
    // 하나라도 남으면 된다. 새 줄은 지울 수 있고, 모두 지우는 것은 전과 같은 까닭으로 거절한다.
    let b = Bench::new("글.odt", &two);
    b.run(row_at(1, 1, true));
    b.run(drop_rows(1, 0, 0));
    b.same("한 줄 남김");
    refused(&b, drop_rows(1, 0, 0), ErrorCode::OdtEditUnsupported);
    b.run(drop_rows(1, 1, 1));
    b.same("새 줄 지움");
    refused(&b, drop_rows(1, 0, 0), ErrorCode::LastRow);
    refused(&b, drop_cols(1, 0, 1), ErrorCode::LastCol);
    b.back();
    // 표를 지운 자리에 새로 만든 표는 내 것이다.
    let b = Bench::new("글.odt", &one);
    b.run(EditCmd::TableDelete { table: t(1) });
    b.run(EditCmd::TableCreate { at: at(1, 0), rows: 2, cols: 2 });
    b.run(drop_rows(1, 0, 0));
    b.back();
}

/// 화면에 보이지 않는 것(그림, 각주, 메모)이 든 줄과 칸은 말없이 지우지 않는다. 글만 든 잠긴 칸은 보이는 그대로라 지울 수 있다.
#[test]
fn rows_with_something_unseen_do_not_go_quietly() {
    let picture = s(&frame("G", "", &["Pictures/a.png"]));
    let note = s("글<text:note text:id=\"n1\" text:note-class=\"footnote\"><text:note-citation>1</text:note-citation><text:note-body><text:p>숨은 각주</text:p></text:note-body></text:note>");
    let memo = s("글<office:annotation><text:p>숨은 메모</text:p></office:annotation>");
    for (name, unseen) in [("그림", &picture), ("글과 그림", &(s("보이는 글") + &picture)), ("각주", &note), ("메모", &memo)] {
        let b = Bench::new("글.odt", &doc(&table("T8", &["A3", "A5"], &[&[&s("가"), &s("나")], &[&s("다"), unseen]])));
        for cmd in [drop_rows(1, 1, 1), drop_cols(1, 1, 1)] {
            refused(&b, cmd, ErrorCode::SideEffectLocked);
        }
        b.run(drop_rows(1, 0, 0));
        b.same(name);
        b.run(drop_cols(1, 0, 0));
        assert_eq!(b.body().matches("<draw:image").count(), usize::from(name.contains("그림")), "{name}");
        b.back();
    }
    // 지울 줄에 걸친 합친 칸은 줄어들 뿐 남는다. 그 안의 그림도 남는다.
    let tall = table("T8", &["A3", "A5"], &[&[&picture, &s("나")], &[&s("라")]]).replacen("<table:table-cell ", "<table:table-cell table:number-rows-spanned=\"2\" ", 1).replacen("<table:table-row><table:table-cell table:style-name=\"C\" office:value-type=\"string\"><text:p text:style-name=\"Standard\">라", "<table:table-row><table:covered-table-cell/><table:table-cell table:style-name=\"C\" office:value-type=\"string\"><text:p text:style-name=\"Standard\">라", 1);
    for row in [0, 1] {
        let b = Bench::new("글.odt", &doc(&tall));
        b.run(drop_rows(1, row, row));
        b.same("걸친 칸");
        assert!(b.body().contains("<draw:image"), "{}", b.body());
        b.back();
    }
    let broken = s("줄<text:line-break/>바꿈");
    let b = Bench::new("글.odt", &doc(&table("T8", &["A3", "A5"], &[&[&s("가"), &s("나")], &[&s("다"), &broken]])));
    b.run(drop_rows(1, 1, 1));
    b.same("줄바꿈이 든 칸");
    b.back();
}

/// 새 쪽에서 시작하는 가운데 문단(PD, 부모는 가운데가 아니다)과 제목(HD), 쪽 모양을 정하는 문단(PM).
const PD: &str = concat!("<style:style style:name=\"HD\" style:family=\"paragraph\" style:parent-style-name=\"Heading_20_1\" style:master-page-name=\"\"><style:paragraph-properties fo:text-align=\"center\" fo:break-before=\"page\"/></style:style>",
    "<style:style style:name=\"PM\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:master-page-name=\"Standard\"><style:paragraph-properties style:page-number=\"auto\" fo:text-align=\"end\"/><style:text-properties officeooo:rsid=\"001\"/></style:style>",
    "<style:style style:name=\"PD\" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties fo:text-align=\"center\" fo:break-before=\"page\"/><style:text-properties fo:font-size=\"20pt\" style:font-size-asian=\"20pt\"/></style:style>");

fn paged(body: &str) -> Vec<u8> {
    with_media(&lo_odt(&(THINGS.to_owned() + PD), &(s("앞") + body + &s("뒤"))), &[("Pictures/a.png", "image/png", &png_bytes(60, 40))])
}

/// `cmds`를 하나씩 한 뒤 화면과 저장본이 다르면 그 까닭. 모두 되돌리면 받은 바이트다.
fn wrong(doc: &[u8], cmds: &[EditCmd]) -> Option<String> {
    let b = Bench::new("글.odt", doc);
    cmds.iter().for_each(|c| b.run(c.clone()));
    let why = b.off().map(|w| format!("{cmds:?}\n{w}\n{}\n", b.body()));
    b.back();
    why
}

fn drop_picture(para: u32) -> EditCmd {
    EditCmd::DeletePicture { target: PicRef { section: 0, para, cell: vec![], control: 0 } }
}

fn type_at(para: usize, offset: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn enter(para: usize, offset: usize) -> EditCmd {
    EditCmd::SplitParagraph { at: at(para, offset) }
}

/// 그림을 지운 문단은 제 스타일 그대로 남는다: 새 쪽에서 시작하던 것이면 여전히 새 쪽이다.
#[test]
fn a_paragraph_without_its_picture_keeps_its_style() {
    let pic = frame("G", "", &["Pictures/a.png"]);
    for style in ["PB", "PD", "PC", "Standard"] {
        for more in [vec![], vec![type_at(1, 0, "글")], vec![enter(1, 0)], vec![type_at(1, 0, "글"), enter(1, 1)], vec![enter(1, 0), type_at(1, 0, "앞줄"), type_at(2, 0, "뒷줄")]] {
            let what = format!("{style} {more:?}");
            let b = Bench::new("글.odt", &paged(&p(style, &pic)));
            b.run(drop_picture(1));
            for cmd in more {
                b.run(cmd);
            }
            b.same(&what);
            assert!(b.body().contains(&format!("text:style-name=\"{style}\"")), "{what}: {}", b.body());
            b.back();
        }
    }
    // 쪽 모양을 정하는 첫 문단이어도 그 자리에 남으므로 지울 수 있다.
    let b = Bench::new("글.odt", &with_media(&lo_odt(&(THINGS.to_owned() + PD), &(p("PM", &pic) + &s("뒤"))), &[("Pictures/a.png", "image/png", &png_bytes(60, 40))]));
    let control = b.now(|e| e.core_for_test().document().sections[0].paragraphs[0].controls.iter().position(|c| matches!(c, Control::Picture(_))).unwrap());
    b.run(EditCmd::DeletePicture { target: PicRef { section: 0, para: 0, cell: vec![], control: control as u32 } });
    b.same("첫 문단");
    b.run(type_at(0, 0, "글"));
    b.same("첫 문단에 친 글");
    b.run(EditCmd::JoinWithPrevious { at: at(1, 0) });
    b.same("첫 문단에 합침");
    assert!(b.body().contains("text:style-name=\"PM\">"), "{}", b.body());
    b.back();
    // 이웃 문단과 함께 바뀌어도 그렇다.
    let b = Bench::new("글.odt", &paged(&(s("가나") + &p("PB", &pic) + &s("다라"))));
    b.run(drop_picture(2));
    b.run(enter(1, 1));
    b.run(EditCmd::DeleteRange { from: at(3, 0), to: at(4, 1) });
    b.same("이웃");
    b.back();
}

/// 쪽 나눔은 화면에 보이는 그 문단에만 남는다. 새 쪽에서 시작하는 문단을 나누면 뒷부분은 모양이 같고 쪽만 나누지 않는다.
#[test]
fn page_breaks_stay_where_they_are_shown() {
    let del = |a: (usize, usize), b: (usize, usize)| EditCmd::DeleteRange { from: at(a.0, a.1), to: at(b.0, b.1) };
    let one = |cmds: &[EditCmd]| ["PB", "PD"].into_iter().filter_map(|s| wrong(&paged(&p(s, "가나")), cmds)).collect::<String>();
    let bad: String = [
        vec![enter(1, 1)],
        vec![enter(1, 0)],
        vec![enter(1, 2)],
        vec![enter(1, 2), type_at(2, 0, "새 글")],
        vec![del((0, 1), (1, 0)), enter(0, 1)],
        vec![del((0, 0), (1, 0))],
        vec![del((0, 0), (1, 1)), enter(0, 0)],
        vec![del((1, 1), (2, 0)), enter(1, 1)],
        vec![del((1, 0), (2, 0))],
        vec![EditCmd::JoinWithPrevious { at: at(1, 0) }, enter(0, 1), enter(1, 1)],
    ]
    .iter()
    .map(|cmds| one(cmds))
    .collect();
    let title = paged("<text:h text:style-name=\"HD\" text:outline-level=\"1\">제목 하나</text:h>");
    let first = with_media(&lo_odt(&(THINGS.to_owned() + PD), &(p("PM", "첫 문단") + &s("뒤"))), &[]);
    let inside = doc(&table("T8", &["A3", "A5"], &[&[&p("PB", "가나"), &s("다")]]));
    let split = |at: TextPos| EditCmd::SplitParagraph { at };
    let more = [wrong(&title, &[enter(1, 2)]), wrong(&title, &[enter(1, 5)]), wrong(&first, &[enter(0, 2)]), wrong(&first, &[enter(0, 4), type_at(1, 0, "글")]), wrong(&inside, &[split(cell(1, 0, 0, 1))])];
    let bad = bad + &more.into_iter().flatten().collect::<String>();
    assert!(bad.is_empty(), "화면과 저장본이 다르다\n{bad}");
}
