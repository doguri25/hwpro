//! odt의 표와 그림을 고친 뒤 화면과 저장본이 같은가: 줄과 칸 지우기, 그림 지우기, 표의 너비, 새 표, 그림의 자르기와 돌리기.
//! `cargo test -p bitgeul-core --all-features --test odt_things`

mod odt_kit;

use bitgeul_core::protocol::{EditCmd, ErrorCode, PicRef, TableRef, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;
use odt_kit::{at, cell, frame, lo_odt, p, part, table, with_media, Bench, THINGS};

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

/// 너비를 여러 가지로 적은 표 스타일과 열 스타일(쪽의 글 너비는 16cm다).
const WIDE: &str = concat!(
    "<style:style style:name=\"T0\" style:family=\"table\"><style:table-properties table:align=\"left\"/></style:style>",
    "<style:style style:name=\"TN\" style:family=\"table\"><style:table-properties style:width=\"8cm\"/></style:style>",
    "<style:style style:name=\"TC\" style:family=\"table\"><style:table-properties style:width=\"8cm\" table:align=\"center\"/></style:style>",
    "<style:style style:name=\"TM\" style:family=\"table\"><style:table-properties style:width=\"16cm\" table:align=\"margins\"/></style:style>",
    "<style:style style:name=\"TI\" style:family=\"table\"><style:table-properties style:width=\"11cm\" table:align=\"margins\" fo:margin-left=\"2cm\" fo:margin-right=\"3cm\"/></style:style>",
    "<style:style style:name=\"TP\" style:family=\"table\"><style:table-properties style:width=\"8cm\" style:rel-width=\"60%\" table:align=\"left\"/></style:style>",
    "<style:style style:name=\"T25\" style:family=\"table\"><style:table-properties style:width=\"25cm\" table:align=\"left\"/></style:style>",
    "<style:style style:name=\"R1\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"3cm\" style:rel-column-width=\"1000*\"/></style:style>",
    "<style:style style:name=\"R3\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"5cm\" style:rel-column-width=\"3000*\"/></style:style>",
    "<style:style style:name=\"B04\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"0.4cm\"/></style:style>",
);

fn wide(body: &str) -> Vec<u8> {
    lo_odt(&(THINGS.to_owned() + WIDE), &(s("앞") + body + &s("뒤")))
}

/// 첫 줄 칸들의 너비(0.1mm).
fn widths(b: &Bench) -> Vec<i64> {
    b.now(|e| {
        let of = |c: &Control| if let Control::Table(t) = c { Some(t.cells.iter().filter(|c| c.row == 0).map(|c| (f64::from(c.width) * 254.0 / 7200.0).round() as i64).collect()) } else { None };
        e.core_for_test().document().sections[0].paragraphs[1].controls.iter().find_map(of).unwrap()
    })
}

/// 표의 너비는 표 스타일이 정하고 열은 그 안에서 비율대로 나눈다(LibreOffice로 잰 값과 견준다, 쪽을 채우는 표는 양옆 0.2cm만큼 좁다).
#[test]
fn tables_are_as_wide_as_the_file_says() {
    let near = |a: &[i64], b: &[i64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1);
    let of = |style: &str, cols: &[&str]| {
        let x = s("가");
        let row: Vec<&str> = cols.iter().map(|_| x.as_str()).collect();
        widths(&Bench::new("글.odt", &wide(&table(style, cols, &[&row]))))
    };
    for (style, cols, want) in [
        ("T8", &["A3", "A5"][..], &[300, 500][..]),
        ("T8", &["A3", "A3", "A5"], &[218, 218, 364]),
        ("T8", &["A3"], &[800]),
        ("T8", &["A3", ""], &[300, 500]),
        ("T8", &["A3", "", ""], &[300, 250, 250]),
        ("T8", &["", ""], &[400, 400]),
        ("T8", &["R1", "R3"], &[200, 600]),
        ("TC", &["A3", "A5"], &[300, 500]),
        ("TP", &["A3", "A5"], &[360, 600]),
        ("TI", &["A3", "A5"], &[413, 688]),
        ("T0", &["A3", "A5"], &[593, 988]),
        ("TN", &["A3", "A5"], &[593, 988]),
        ("TM", &["A3", "A5"], &[593, 988]),
        ("없음", &["A3", "A5"], &[593, 988]),
        ("T25", &["A5", "A5"], &[790, 790]),
        ("T6", &["B07", "B53"], &[71, 529]),
        ("T6", &["B04", "B04", "B04", "A5"], &[71, 71, 71, 386]),
    ] {
        let got = of(style, cols);
        assert!(near(&got, want), "{style} {cols:?}: {got:?}, 바라는 것 {want:?}");
    }
}

/// 칸을 넣고 뺀 표도 파일이 정한 너비 그대로다.
#[test]
fn the_table_width_stays_when_columns_change() {
    let (a, b, c) = (s("가"), s("긴 글이 든 칸"), s("다"));
    let two: &[&[&str]] = &[&[&a, &b], &[&b, &c]];
    let mut bad = String::new();
    let mut see = |what: &str, doc: &[u8], cmds: &[EditCmd]| {
        if let Some(why) = wrong(doc, cmds) {
            bad += &format!("[{what}] {why}");
        }
    };
    for (style, cols) in [("T8", ["A3", "A5"]), ("T0", ["A3", "A5"]), ("TN", ["A3", "A5"]), ("TM", ["A5", "A3"]), ("TI", ["A3", "A5"]), ("TP", ["R1", "R3"]), ("없음", ["", ""]), ("T8", ["A3", ""]), ("T25", ["A5", "A3"]), ("T6", ["B07", "B53"])] {
        let doc = wide(&table(style, &cols, two));
        for cmds in [
            vec![col_at(1, 0, false)],
            vec![col_at(1, 0, true)],
            vec![col_at(1, 1, true)],
            vec![drop_cols(1, 0, 0)],
            vec![drop_cols(1, 1, 1)],
            vec![col_at(1, 0, false), col_at(1, 2, true), drop_cols(1, 1, 1)],
            vec![col_at(1, 1, true), row_at(1, 0, true), EditCmd::InsertText { at: cell(1, 1, 0, 0), text: "길게 이어지는 글을 넣는다".into() }],
        ] {
            see(&format!("{style} {cols:?}"), &doc, &cmds);
        }
    }
    // 되풀이되는 열 정의, 정의가 모자란 표, 합친 칸.
    let three: &[&[&str]] = &[&[&a, &b, &c], &[&b, &c, &a]];
    let twice = table("T8", &["A3", "A5"], three).replacen("table:style-name=\"A3\"/>", "table:style-name=\"A3\" table:number-columns-repeated=\"2\"/>", 1);
    let short = table("T8", &["A3", "A5"], three);
    let merged = table("T8", &["A3", "A5", "A3"], &[&[&a, &b], &[&b, &c, &a]]).replacen("<table:table-cell ", "<table:table-cell table:number-columns-spanned=\"2\" ", 1).replacen("</table:table-cell>", "</table:table-cell><table:covered-table-cell/>", 1);
    for (what, t) in [("되풀이", twice), ("모자람", short), ("합침", merged)] {
        let doc = wide(&t);
        for k in 0..3 {
            see(what, &doc, &[col_at(1, k, false)]);
            see(what, &doc, &[col_at(1, k, true)]);
            see(what, &doc, &[drop_cols(1, k, k)]);
            see(what, &doc, &[col_at(1, k, true), drop_cols(1, k, k)]);
        }
        see(what, &doc, &[drop_rows(1, 1, 1)]);
        see(what, &doc, &[drop_rows(1, 1, 1), col_at(1, 1, true)]);
    }
    assert!(bad.is_empty(), "화면과 저장본이 다르다\n{bad}");
}

/// 글이 들어갈 자리가 없을 만큼 열이 많아지면 넣지 않는다.
#[test]
fn columns_stop_when_there_is_no_room() {
    let x = s("가");
    let row = [x.as_str(); 23];
    let b = Bench::new("글.odt", &wide(&table("T8", &["A3"; 23], &[&row])));
    refused(&b, col_at(1, 0, true), ErrorCode::TableTooNarrow);
    b.run(drop_cols(1, 0, 0));
    b.same("칸 빼기");
    b.back();
}

/// 새 표는 고른 열로 적는다. 칸을 더하고 빼도 그렇고, 칸 글의 세로 자리와 선도 화면과 같다.
#[test]
fn a_new_table_is_saved_as_shown() {
    let mut bad = String::new();
    let mut see = |doc: &[u8], cmds: &[EditCmd]| bad += &wrong(doc, cmds).unwrap_or_default();
    let plain = wide("");
    for cols in [1, 2, 3, 7] {
        let new = EditCmd::TableCreate { at: at(0, 1), rows: 2, cols };
        see(&plain, std::slice::from_ref(&new));
        see(&plain, &[new.clone(), col_at(1, 0, true)]);
        see(&plain, &[new.clone(), col_at(1, cols - 1, true), row_at(1, 1, true)]);
        if cols > 1 {
            see(&plain, &[new, drop_cols(1, 0, 0)]);
        }
    }
    assert!(bad.is_empty(), "화면과 저장본이 다르다\n{bad}");
}

/// 문단 1의 그림: (위·오른쪽·아래·왼쪽에서 잘라 낸 만분율, 시계 방향 각도, 좌우로 뒤집음, 바깥 네모의 0.1mm 너비와 높이). 안 보이면 None.
fn shown(b: &Bench) -> Option<([u32; 4], u32, bool, [i64; 2])> {
    let all = b.m.pictures(&b.id, vec![0]).unwrap();
    let x = all.pages[0].pictures.first()?;
    let s = x.shape.unwrap();
    let c = s.crop.unwrap();
    let mm = |v: f32| (f64::from(v) * 254.0 / 96.0).round() as i64;
    Some(([c.top, c.right, c.bottom, c.left], s.angle, s.flip.horz, [mm(x.width), mm(x.height)]))
}

const PNG: &str = "image/png";

fn with(style: &str, more: &str, images: &[&str], files: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let g = format!("<style:style style:name=\"GX\" style:family=\"graphic\"><style:graphic-properties style:wrap=\"none\" {style}/></style:style>");
    with_media(&lo_odt(&(THINGS.to_owned() + &g), &(s("앞") + &p("PC", &frame("GX", more, images)) + &s("뒤"))), files)
}

/// 그림의 파일이 묶음 안에 있으면 폴더 이름과 상관없이 보이고, 대체 그림이 여럿이면 그릴 수 있는 것을 보인다. 바깥 주소와 없는 파일은 보이지 않는다.
#[test]
fn pictures_are_shown_wherever_they_are() {
    let png = png_bytes(60, 40);
    let svg: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><rect width=\"60\" height=\"40\"/></svg>";
    let files: &[(&str, &str, &[u8])] = &[("media/image1.png", PNG, &png), ("Pictures/a.png", PNG, &png), ("Pictures/b.svg", "image/svg+xml", svg), ("그림 1.png", PNG, &png), ("mimetype.png/x", PNG, &png)];
    for images in [&["media/image1.png"][..], &["./media/image1.png"], &["Pictures/b.svg", "Pictures/a.png"], &["Pictures/a.png", "Pictures/b.svg"], &["그림 1.png"]] {
        let b = Bench::new("글.odt", &with("", " style:rel-width=\"scale\" style:rel-height=\"scale\"", images, files));
        assert_eq!(shown(&b), Some(([0; 4], 0, false, [300, 200])), "{images:?}");
        b.run(type_at(0, 1, "글"));
        b.same(&format!("{images:?}"));
        b.run(drop_picture(1));
        b.same("지움");
        b.back();
        // 크기를 바꾸면 틀의 크기만 바뀐다.
        let b = Bench::new("글.odt", &with("", "", images, files));
        let inner = |x: &str| x[x.find("<draw:image").unwrap()..x.find("</draw:frame>").unwrap()].to_owned();
        let was = inner(&part(&b.orig, "content.xml"));
        b.run(resize(1, 6_000, 4_000));
        b.same("크기");
        assert_eq!(inner(&b.body()), was);
        b.back();
    }
    for image in ["http://example.com/a.png", "file:///media/image1.png", "/media/image1.png", "../media/image1.png", "Pictures/../media/image1.png", "media/none.png", "Pictures/b.svg", "content.xml", "", "#a"] {
        let b = Bench::new("글.odt", &with("", "", &[image], files));
        assert_eq!(shown(&b), None, "{image}");
        b.run(type_at(0, 1, "글"));
        b.same(image);
        b.back();
    }
}

fn resize(para: u32, width: u32, height: u32) -> EditCmd {
    EditCmd::SetPicture { target: PicRef { section: 0, para, cell: vec![], control: 0 }, width: Some(width), height: Some(height), natural: false, dx: 0, dy: 0, placement: None }
}

/// 가로 600점, 세로 400점의 그림들: 해상도를 적지 않은 png(96dpi로 본다), 300dpi인 png와 bmp, 150dpi인 jpg.
fn dense() -> [(&'static str, Vec<u8>, f64); 4] {
    let png = png_bytes(600, 400);
    let mut chunk = b"pHYs".to_vec();
    let per_meter = 11_811u32.to_be_bytes();
    chunk.extend([per_meter, per_meter].concat());
    chunk.push(1);
    let crc = chunk.iter().fold(u32::MAX, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 })) ^ u32::MAX;
    // 머리 조각(IHDR) 바로 뒤.
    let png300 = [&png[..33], &9u32.to_be_bytes(), &chunk, &crc.to_be_bytes(), &png[33..]].concat();
    let img = image::load_from_memory(&png).unwrap().to_rgb8();
    let mut jpg = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut jpg);
    enc.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(150));
    enc.encode_image(&img).unwrap();
    let mut bmp = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
    let mut bmp = bmp.into_inner();
    bmp[38..46].copy_from_slice(&[11_811u32.to_le_bytes(), 11_811u32.to_le_bytes()].concat());
    [("Pictures/a.png", png, 96.0), ("Pictures/b.png", png300, 300.0), ("Pictures/c.jpg", jpg, 150.0), ("Pictures/d.bmp", bmp, 300.0)]
}

/// 잘라 놓은 그림은 잘린 대로, 돌려 놓은 그림은 돌아간 대로 보인다. 자른 길이는 원래 그림의 실제 크기(해상도)에 견준 것이다. 그림을 고치거나
/// 지웠다 되돌려도 원문의 자르기와 돌리기는 그대로다.
#[test]
fn pictures_are_shown_cropped_and_turned() {
    let clip = |t: f64, r: f64, b: f64, l: f64| format!("fo:clip=\"rect({t:.3}cm, {r:.3}cm, {b:.3}cm, {l:.3}cm)\"");
    for (name, bytes, dpi) in &dense() {
        let (w, h) = (600.0 / dpi * 2.54, 400.0 / dpi * 2.54);
        let b = Bench::new("글.odt", &with(&clip(h * 0.1, w * 0.5, 0.0, w * 0.25), "", &[name], &[(name, PNG, bytes)]));
        let (crop, angle, flip, size) = shown(&b).unwrap();
        let near = crop.iter().zip([1000, 5000, 0, 2500]).all(|(a, b)| a.abs_diff(b) <= 10);
        assert!(near && angle == 0 && !flip && size == [300, 200], "{name}: {crop:?} {angle} {size:?}");
        b.same(name);
        b.run(resize(1, 6_000, 4_000));
        b.same("크기");
        assert!(b.body().contains("fo:clip=\"rect("));
        b.back();
    }
    let (name, bytes, _) = &dense()[0];
    let turn = |v: &str| format!(" draw:transform=\"{v}\"");
    let half = clip(0.0, 600.0 / 96.0 * 2.54 / 2.0, 0.0, 0.0);
    for (style, more, want) in [
        ("", turn("rotate (1.5707963267949) translate (0cm 3cm)"), ([0; 4], 270, false, [200, 300])),
        ("", turn("rotate (-1.5707963267949)"), ([0; 4], 90, false, [200, 300])),
        ("", turn("translate (-1.5cm -1cm) rotate (0.523598775598299) translate (1.5cm 1cm)"), ([0; 4], 330, false, [360, 323])),
        ("", turn("translate (1cm 0cm)"), ([0; 4], 0, false, [300, 200])),
        ("", turn("rotate (3.14159265358979)"), ([0; 4], 180, false, [300, 200])),
        ("style:mirror=\"none\" fo:clip=\"rect(0cm, 0cm, 0cm, 0cm)\"", String::new(), ([0; 4], 0, false, [300, 200])),
        ("fo:clip=\"rect(0in 0in 0in 0in)\"", turn("rotate (0) translate (0cm 0cm)"), ([0; 4], 0, false, [300, 200])),
        ("fo:clip=\"auto\"", String::new(), ([0; 4], 0, false, [300, 200])),
        ("style:mirror=\"horizontal\"", String::new(), ([0; 4], 0, true, [300, 200])),
        (&half, turn("rotate (1.5707963267949) translate (0cm 3cm)"), ([0, 5000, 0, 0], 270, false, [200, 300])),
        // 자르기의 변은 화면에서 뒤집힌 그림을 본 대로 적는다.
        (&format!("style:mirror=\"horizontal\" {half}"), String::new(), ([0, 0, 0, 5000], 0, true, [300, 200])),
    ] {
        let b = Bench::new("글.odt", &with(style, &more, &[name], &[(name, PNG, bytes)]));
        let what = format!("{style} {more}");
        let got = shown(&b).unwrap_or_else(|| panic!("{what}: 안 보임"));
        let near = got.0.iter().zip(want.0).all(|(a, b)| a.abs_diff(b) <= 10) && got.3.iter().zip(want.3).all(|(a, b)| (a - b).abs() <= 1);
        assert!(near && (got.1, got.2) == (want.1, want.2), "{what}: {got:?}, 바라는 것 {want:?}");
        b.run(type_at(0, 1, "글"));
        b.same(&what);
        let was = b.body();
        // 두 배로: 바로 세운 크기로 적힌다.
        let (w, h) = b.now(|e| { let p = e.core_for_test().document().sections[0].paragraphs[1].controls.iter().find_map(|c| if let Control::Picture(p) = c { Some((p.common.width, p.common.height)) } else { None }); p.unwrap() });
        b.run(resize(1, w * 2, h * 2));
        b.same(&format!("{what} 두 배"));
        let bare = |x: &str| x.split("svg:width=\"").map(|s| s.split_once("svg:height=\"").map_or(s, |s| s.1.split_once('"').unwrap().1).to_owned()).collect::<String>();
        assert_eq!(bare(&b.body()), bare(&was), "{what}");
        let wide: f64 = b.body().split("svg:width=\"").nth(1).unwrap().split("pt\"").next().unwrap().parse().unwrap();
        assert!((wide - 170.08).abs() < 0.3, "{what}: {wide}");
        b.run(drop_picture(1));
        b.same(&format!("{what} 지움"));
        b.m.undo(&b.id).unwrap();
        b.same(&format!("{what} 되돌림"));
        b.back();
    }
}

/// 바르게 옮길 수 없는 자르기와 돌리기는 틀린 그림을 보이지 않고 잠긴 문단으로 둔다. 원문은 그대로다.
#[test]
fn pictures_that_cannot_be_shown_right_stay_locked() {
    let (name, bytes, _) = &dense()[0];
    let turn = |v: &str| format!(" draw:transform=\"{v}\"");
    for (style, more) in [
        ("", turn("skewX (0.5)")),
        ("", turn("rotate (0.5) skewX (0.5) translate (0cm 0cm)")),
        ("", turn("scale (2 1)")),
        ("", turn("matrix (1 0 0 1 0cm 0cm)")),
        ("", turn("rotate (0.5) rotate (0.5)")),
        ("", turn("rotate (90deg)")),
        ("", turn("엉뚱한 것")),
        ("fo:clip=\"rect(0cm, -1cm, 0cm, 0cm)\"", String::new()),
        ("fo:clip=\"rect(auto, 1cm, auto, auto)\"", String::new()),
        ("fo:clip=\"rect(0cm, 10%, 0cm, 0cm)\"", String::new()),
        ("fo:clip=\"rect(0cm, 10cm, 0cm, 10cm)\"", String::new()),
        ("fo:clip=\"rect(0cm, 1cm)\"", String::new()),
        ("style:mirror=\"vertical\"", String::new()),
        ("style:mirror=\"horizontal-on-even\"", String::new()),
    ] {
        let b = Bench::new("글.odt", &with(style, &more, &[name], &[(name, PNG, bytes)]));
        let what = format!("{style} {more}");
        assert_eq!(shown(&b), None, "{what}");
        assert_eq!(b.m.edit(&b.id, vec![type_at(1, 0, "글")]).map(|r| r.revision), Err(ErrorCode::PartLocked), "{what}");
        b.run(type_at(0, 1, "글"));
        b.same(&what);
        assert!(b.body().contains(&more) && b.body().contains(style), "{what}");
        b.back();
    }
}
