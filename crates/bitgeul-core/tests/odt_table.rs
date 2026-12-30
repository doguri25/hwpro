//! ODT 표 칸: 원문 지도(되풀이·합친 칸, 잠긴 칸)와 저장한 바이트.
//! `cargo test -p bitgeul-core --all-features --test odt_table`

use bitgeul_core::engine::BuildBlock;
use bitgeul_core::odt::{self, OdtEdits, OdtMap, OdtTable, Regroup, SaveError, ShapeCell, Span, TableShape};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::testkit::{make_odt_with_content, odt_content_xml};

fn odt_body(body: &str) -> Vec<u8> {
    make_odt_with_content(&odt_content_xml(body))
}

fn odt_styled(styles: &str, body: &str) -> Vec<u8> {
    let styles = format!("<office:automatic-styles>{styles}</office:automatic-styles>");
    make_odt_with_content(&odt_content_xml(body).replace("<office:automatic-styles/>", &styles))
}

fn body_of(odt: &[u8]) -> String {
    let xml = String::from_utf8(OdtMap::parse(odt).unwrap().content_xml().to_vec()).unwrap();
    xml.split("<office:text>").nth(1).unwrap().split("</office:text>").next().unwrap().to_owned()
}

/// 줄마다의 칸 요소들로 짓는 표.
fn table(rows: &[&str]) -> String {
    let rows: String = rows.iter().map(|r| format!("<table:table-row>{r}</table:table-row>")).collect();
    format!("<table:table table:name=\"표1\"><table:table-column/>{rows}</table:table>")
}

fn cell(attrs: &str, inner: &str) -> String {
    format!("<table:table-cell{attrs}>{inner}</table:table-cell>")
}

fn p(text: &str) -> String {
    format!("<text:p text:style-name=\"P1\">{text}</text:p>")
}

/// 첫 표의 조각 자리.
fn table_at(map: &OdtMap) -> usize {
    (0..map.spans.len()).find(|i| map.table(*i).is_some()).expect("표로 읽혀야 한다")
}

fn first(map: &OdtMap) -> &OdtTable {
    map.table(table_at(map)).unwrap()
}

/// 칸 하나의 고침. `make`에는 그 칸의 문단 조각 자리들이 온다.
fn in_cell(map: &OdtMap, cell: usize, make: impl Fn(&[usize]) -> OdtEdits) -> OdtEdits {
    let at = table_at(map);
    let ix: Vec<usize> = first(map).cells[cell].map.blocks().iter().map(|(i, _)| *i).collect();
    OdtEdits { cells: [((at, cell), make(&ix))].into(), ..Default::default() }
}

fn typed(i: usize, text: &str) -> OdtEdits {
    OdtEdits { edited: vec![(i, text.into())], ..Default::default() }
}

fn saved(orig: &[u8], map: &OdtMap, edits: &OdtEdits) -> String {
    assert_eq!(odt::can_write(map, edits), Ok(()), "{edits:?}");
    body_of(&odt::save(orig, map, edits).unwrap_or_else(|e| panic!("{e:?} {edits:?}")))
}

fn refused(orig: &[u8], map: &OdtMap, edits: &OdtEdits, code: ErrorCode) {
    assert_eq!(odt::can_write(map, edits), Err(code), "{edits:?}");
    assert_eq!(odt::save(orig, map, edits), Err(SaveError::Refused(code)), "{edits:?}");
}

/// 화면 칸마다 (줄, 열, 줄 수, 열 수, 글, 잠김).
fn grid(t: &OdtTable) -> Vec<(u16, u16, u16, u16, String, bool)> {
    t.grid
        .iter()
        .map(|g| {
            let c = g.cell.map(|c| &t.cells[c]);
            let texts: Vec<String> = c.into_iter().flat_map(|c| &c.map.spans).filter_map(|s| match s {
                Span::Frag(f) if f.shown => Some(f.plain_text.clone()),
                _ => None,
            }).collect();
            (g.row, g.col, g.row_span, g.col_span, texts.join("/"), c.is_none_or(|c| c.locked))
        })
        .collect()
}

// ───────────────────────── 지도 ─────────────────────────

#[test]
fn cells_tile_their_inner_bytes() {
    let odt = odt_body(&table(&[
        &(cell("", &format!("\n  {}<!-- 사이 -->{}\n", p("하나"), p("둘"))) + &cell(" table:style-name=\"A1\"", &p("셋"))),
        &(cell("", "") + "<table:table-cell/>"),
    ]));
    let map = OdtMap::parse(&odt).unwrap();
    assert_eq!(map.concat(), map.content_xml());
    let t = first(&map);
    assert_eq!((t.rows, t.cols, t.cells.len()), (2, 2, 4));
    for c in &t.cells {
        let mut at = c.inner_range.start;
        for s in &c.map.spans {
            assert_eq!(s.range().start, at);
            at = s.range().end;
        }
        assert_eq!(at, c.inner_range.end);
        assert!(!c.locked);
    }
    let texts: Vec<String> = grid(t).into_iter().map(|g| g.4).collect();
    assert_eq!(texts, ["하나/둘", "셋", "", ""]);
    assert!(matches!(&map.blocks()[0].1, BuildBlock::Table(b) if (b.rows, b.cols, b.cells.len()) == (2, 2, 4)));
}

#[test]
fn merged_and_repeated_cells_unfold() {
    let map = OdtMap::parse(&odt_body(&table(&[
        &(cell(" table:number-columns-spanned=\"2\" table:number-rows-spanned=\"2\"", &p("합침")) + "<table:covered-table-cell/>" + &cell("", &p("가"))),
        &("<table:covered-table-cell table:number-columns-repeated=\"2\"/>".to_owned() + &cell("", &p("나"))),
        &(cell(" table:number-columns-repeated=\"2\"", &p("같은 글")) + &cell("", &p("다"))),
    ])))
    .unwrap();
    assert_eq!(
        grid(first(&map)),
        [
            (0, 0, 2, 2, "합침".to_owned(), false),
            (0, 2, 1, 1, "가".to_owned(), false),
            (1, 2, 1, 1, "나".to_owned(), false),
            (2, 0, 1, 1, "같은 글".to_owned(), true),
            (2, 1, 1, 1, "같은 글".to_owned(), true),
            (2, 2, 1, 1, "다".to_owned(), false),
        ]
    );
    // 되풀이되는 줄, 줄 묶음과 제목 줄, 모자란 칸.
    let row = |a: &str, c: &str| format!("<table:table-row{a}>{c}</table:table-row>");
    let body = format!(
        "<table:table><table:table-columns><table:table-column table:number-columns-repeated=\"2\"/></table:table-columns><table:table-header-rows>{}</table:table-header-rows><table:table-rows><text:soft-page-break/>{}{}</table:table-rows></table:table>",
        row("", &(cell("", &p("머리")) + &cell("", &p("둘")))),
        row(" table:number-rows-repeated=\"3\"", &(cell("", &p("되")) + &cell("", &p("풀이")))),
        row("", &cell("", &p("끝"))),
    );
    let map = OdtMap::parse(&odt_body(&body)).unwrap();
    let t = first(&map);
    assert_eq!((t.rows, t.cols, t.cells.len(), t.grid.len()), (5, 2, 5, 10));
    let g = grid(t);
    assert!(g[..2].iter().all(|c| !c.5) && g[2..8].iter().all(|c| c.5), "{g:?}");
    assert_eq!((g[8].4.as_str(), g[8].5, g[9].5, t.grid[9].cell), ("끝", false, true, None));
}

#[test]
fn irregular_or_huge_tables_stay_text() {
    for rows in [
        // 합친 칸 밑에 덮이지 않은 칸.
        vec![cell(" table:number-columns-spanned=\"2\"", &p("가")) + &cell("", &p("나"))],
        // 온통 덮인 줄.
        vec![cell(" table:number-rows-spanned=\"2\"", &p("가")), "<table:covered-table-cell/>".to_owned()],
        // 되풀이로 부푼 표.
        vec![cell(" table:number-columns-repeated=\"4000000000\"", &p("가"))],
    ] {
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let map = OdtMap::parse(&odt_body(&table(&rows))).unwrap();
        assert!((0..map.spans.len()).all(|i| map.table(i).is_none()), "{rows:?}");
        assert!(matches!(&map.blocks()[0].1, BuildBlock::Locked { text } if text.contains('가')), "{rows:?}");
    }
    let many = "<table:table><table:table-row table:number-rows-repeated=\"18446744073709551615\"><table:table-cell/></table:table-row></table:table>";
    for body in ["<table:table/>", many, "<text:section text:name=\"s\"><table:table><table:table-row><table:table-cell/></table:table-row></table:table></text:section>"] {
        let map = OdtMap::parse(&odt_body(body)).unwrap();
        assert!((0..map.spans.len()).all(|i| map.table(i).is_none()), "{body}");
    }
}

/// 칸이 아주 많으면 앞의 표부터 한도까지만 진짜 표다.
#[test]
fn tables_beyond_the_limit_stay_text() {
    let row = cell("", &p("가")) + &cell("", &(p("나") + &p("다")));
    let t = table(&vec![row.as_str(); 1_000]);
    let map = OdtMap::parse(&odt_body(&(t.clone() + &t + &table(&[&row])))).unwrap();
    let real: Vec<bool> = map.blocks().iter().map(|(i, _)| map.table(*i).is_some()).collect();
    assert_eq!(real, [true, false, true]);
}

/// 한도에 꼭 찬 표에 문단을 더해도 저장된다(한도는 여는 때만 본다).
#[test]
fn a_full_table_still_takes_new_paragraphs() {
    let row = cell("", &p("가")) + &cell("", &p("나"));
    let orig = odt_body(&table(&vec![row.as_str(); 2_500]));
    let map = OdtMap::parse(&orig).unwrap();
    let edits = in_cell(&map, 4_999, |ix| OdtEdits { added: vec![(Some(ix[0]), "다".into())], ..Default::default() });
    assert_eq!(odt::can_write(&map, &edits), Ok(()));
    assert!(saved(&orig, &map, &edits).contains(&(p("나") + &p("다"))));
}

#[test]
fn cells_that_cannot_change_in_one_place_are_locked() {
    let nested = "<table:table><table:table-row><table:table-cell><text:p>안</text:p></table:table-cell></table:table-row></table:table>";
    for (c, why) in [
        (cell(" table:number-columns-repeated=\"2\"", &p("값")), "되풀이"),
        (cell("", &(nested.to_owned() + &p("값"))), "칸 안의 표"),
        (cell("", &format!("<text:list><text:list-item>{}</text:list-item></text:list>", p("값"))), "목록"),
        (cell("", &format!("{}<text:p>그림<draw:frame/></text:p>", p("값"))), "그림"),
        (cell(" office:value-type=\"float\" office:value=\"1000\"", &p("값")), "수"),
        (cell(" office:value-type=\"date\" office:date-value=\"2026-01-02\"", &p("값")), "날짜"),
        (cell(" office:value-type=\"percentage\" office:value=\"0.5\"", &p("값")), "백분율"),
        (cell(" office:value-type=\"boolean\" office:boolean-value=\"true\"", &p("값")), "참·거짓"),
        (cell(" office:value-type=\"string\" office:string-value=\"딴 값\"", &p("값")), "글 값"),
        (cell(" office:value-type=\"string\" table:formula=\"ooow:sum &lt;A1&gt;\"", &p("값")), "셈식"),
        (cell(" table:protected=\"true\"", &p("값")), "보호"),
    ] {
        let orig = odt_body(&(table(&[&c]) + &p("뒤")));
        let map = OdtMap::parse(&orig).unwrap();
        assert!(first(&map).cells[0].locked, "{why}");
        // 문단은 읽히지만 고침은 거절한다.
        let f = first(&map).cells[0].map.spans.iter().position(|s| matches!(s, Span::Frag(f) if f.plain_text == "값"));
        let edits = in_cell(&map, 0, |ix| typed(f.unwrap_or(ix[0]), "새 값"));
        refused(&orig, &map, &edits, ErrorCode::PartLocked);
    }
    let whole = table(&[&cell("", &p("값"))]).replace("table:name=\"표1\"", "table:protected=\"true\"");
    assert!(first(&OdtMap::parse(&odt_body(&whole)).unwrap()).cells[0].locked);
    // LibreOffice가 글 칸마다 적는 값 갈래는 글과 어긋날 것이 없다.
    assert!(!first(&OdtMap::parse(&odt_body(&table(&[&cell(" office:value-type=\"string\"", &p("글"))]))).unwrap()).cells[0].locked);
    // 문단 하나만 잠기는 것은 본문과 같다.
    let orig = odt_body(&table(&[&cell("", &(p("줄<text:bookmark text:name=\"b\"/>바꿈") + &p("글")))]));
    let map = OdtMap::parse(&orig).unwrap();
    refused(&orig, &map, &in_cell(&map, 0, |ix| typed(ix[0], "새")), ErrorCode::PartLocked);
    assert!(saved(&orig, &map, &in_cell(&map, 0, |ix| typed(ix[1], "새 글"))).contains(">새 글<"));
}

// ───────────────────────── 저장 ─────────────────────────

/// 차례가 뒤섞인 속성, 작은따옴표, 들여쓰기, 덮인 칸, 주석까지 든 표.
fn messy() -> String {
    format!(
        "\n {}\n <table:table  table:style-name='T1' table:name=\"표\"><table:table-column table:number-columns-repeated=\"3\"/>\n  <table:table-row ><!-- 줄 -->\n   <table:table-cell office:value-type='string'  table:number-columns-spanned=\"2\">\n    <text:p  text:style-name='P1'>이름</text:p>\n   </table:table-cell ><table:covered-table-cell><text:p>숨은 글</text:p></table:covered-table-cell><table:table-cell office:value-type=\"float\" office:value=\"1000\"><text:p>1,000</text:p></table:table-cell></table:table-row>\n  <table:table-row><table:table-cell><text:p text:style-name=\"P2\"><text:span text:style-name=\"T1\">굵은 값</text:span></text:p></table:table-cell><table:table-cell><text:p text:style-name=\"P3\"/></table:table-cell><table:table-cell  table:style-name=\"C\" /></table:table-row></table:table>\n {}\n",
        p("앞 글"),
        p("뒤 글"),
    )
}

#[test]
fn only_the_edited_paragraph_changes() {
    let orig = odt_body(&messy());
    let map = OdtMap::parse(&orig).unwrap();
    let t = first(&map);
    assert_eq!((t.rows, t.cols, t.cells.len()), (2, 3, 5));
    let cases = [
        (0, "성명", ">이름<", ">성명<"),
        (2, "굵은 새 값", ">굵은 값<", ">굵은 새 값<"),
        (3, "3 < 4", "<text:p text:style-name=\"P3\"/>", "<text:p text:style-name=\"P3\">3 &lt; 4</text:p>"),
    ];
    for (c, text, was, now) in cases {
        assert_eq!(saved(&orig, &map, &in_cell(&map, c, |ix| typed(ix[0], text))), messy().replace(was, now));
    }
    // 문단이 없는 칸(`<table:table-cell/>`)에는 문단을 지어 넣는다.
    let new = in_cell(&map, 4, |_| OdtEdits { added: vec![(None, "새 값".into())], ..Default::default() });
    let want = messy().replace(
        "<table:table-cell  table:style-name=\"C\" />",
        "<table:table-cell  table:style-name=\"C\"><text:p text:style-name=\"Standard\">새 값</text:p></table:table-cell>",
    );
    assert_eq!(saved(&orig, &map, &new), want);
    // 여러 칸과 본문을 한꺼번에.
    let at = table_at(&map);
    let mut all = OdtEdits { edited: vec![(map.blocks()[0].0, "앞 새 글".into())], ..Default::default() };
    for (c, text, ..) in cases {
        let i = first(&map).cells[c].map.blocks()[0].0;
        all.cells.insert((at, c), typed(i, text));
    }
    let want = cases.iter().fold(messy().replace(">앞 글<", ">앞 새 글<"), |s, (_, _, was, now)| s.replace(was, now));
    assert_eq!(saved(&orig, &map, &all), want);
    // 그대로인 고침은 받은 바이트다.
    let same = in_cell(&map, 0, |ix| typed(ix[0], "이름"));
    assert_eq!(odt::save(&orig, &map, &same).unwrap(), orig);
}

#[test]
fn paragraphs_split_join_and_vanish_inside_a_cell() {
    let bold = "<text:p text:style-name=\"P2\">앞 <text:span text:style-name=\"T1\">굵은 글</text:span></text:p>";
    let body = |inner: &str| p("위") + &table(&[&(cell("", inner) + &cell("", &p("옆")))]) + &p("아래");
    let orig = odt_body(&body(&(p("첫째") + bold + &p("셋째"))));
    let map = OdtMap::parse(&orig).unwrap();
    let regroup = |frags: &[usize], texts: &[&str]| OdtEdits {
        regrouped: vec![Regroup { frags: frags.to_vec(), texts: texts.iter().map(|t| t.to_string()).collect(), heads: Vec::new() }],
        ..Default::default()
    };
    // 나누기: 뒤 문단도 제 서식을 지닌다.
    let split = saved(&orig, &map, &in_cell(&map, 0, |ix| regroup(&[ix[1]], &["앞 굵", "은 글"])));
    let halves = "<text:p text:style-name=\"P2\">앞 <text:span text:style-name=\"T1\">굵</text:span></text:p><text:p text:style-name=\"P2\"><text:span text:style-name=\"T1\">은 글</text:span></text:p>";
    assert_eq!(split, body(&(p("첫째") + halves + &p("셋째"))));
    // 합치기.
    let joined = saved(&orig, &map, &in_cell(&map, 0, |ix| regroup(&ix[..2], &["첫째앞 굵은 글"])));
    assert_eq!(joined, body(&(p("첫째앞 <text:span text:style-name=\"T1\">굵은 글</text:span>") + &p("셋째"))));
    // 빼기. 모두 뺄 수는 없다.
    let gone = saved(&orig, &map, &in_cell(&map, 0, |ix| OdtEdits { removed: ix[1..].to_vec(), ..Default::default() }));
    assert_eq!(gone, body(&p("첫째")));
    let none = in_cell(&map, 0, |ix| OdtEdits { removed: ix.to_vec(), ..Default::default() });
    refused(&orig, &map, &none, ErrorCode::OdtEditUnsupported);
    // 더하기: 이웃 문단의 스타일.
    let more = saved(&orig, &map, &in_cell(&map, 0, |ix| OdtEdits { added: vec![(Some(ix[2]), "넷째".into())], ..Default::default() }));
    assert_eq!(more, body(&(p("첫째") + bold + &p("셋째") + &p("넷째"))));
}

#[test]
fn wrong_cells_are_refused() {
    let orig = odt_body(&messy());
    let map = OdtMap::parse(&orig).unwrap();
    let at = table_at(&map);
    let one = |key: (usize, usize), e: OdtEdits| OdtEdits { cells: [(key, e)].into(), ..Default::default() };
    for (key, code) in [
        ((at, 99), ErrorCode::OdtEditUnsupported),
        ((at + 1, 0), ErrorCode::OdtEditUnsupported),
        ((at, 1), ErrorCode::PartLocked),
    ] {
        refused(&orig, &map, &one(key, typed(0, "새")), code);
    }
    refused(&orig, &map, &one((at, 0), one((at, 0), OdtEdits::default())), ErrorCode::OdtEditUnsupported);
    // 문단 여러 개를 새로 적을 때 id를 베끼지 않는다.
    let body = table(&[&cell("", "<text:p xml:id=\"a\" text:id=\"a\">가나</text:p>")]);
    let orig = odt_body(&body);
    let map = OdtMap::parse(&orig).unwrap();
    let split = in_cell(&map, 0, |ix| OdtEdits {
        regrouped: vec![Regroup { frags: ix.to_vec(), texts: vec!["가".into(), "나".into()], heads: Vec::new() }],
        ..Default::default()
    });
    assert_eq!(saved(&orig, &map, &split), body.replace("가나</text:p>", "가</text:p><text:p>나</text:p>"));
}

/// 표의 짜임을 바꾼 저장본은 뜻한 곳만 달라야 한다: 남은 줄·칸·열 정의, 제목 줄, 새 칸을 저마다 견준다.
#[test]
fn verify_catches_changes_in_a_reshaped_table() {
    let c = |style: &str, t: &str| cell(&format!(" table:style-name=\"{style}\""), &p(t));
    let row = |style: &str, cells: String| format!("<table:table-row table:style-name=\"{style}\">{cells}</table:table-row>");
    let defs = "<table:table-column table:style-name=\"가로\"/><table:table-column table:style-name=\"세로\"/>";
    let head = |rows: String| format!("<table:table-header-rows>{rows}</table:table-header-rows>");
    let body = |mid: &str| {
        format!("<table:table table:name=\"t\">{defs}{}{mid}{}</table:table>", head(row("r1", c("a", "제목") + &c("b", "값"))), row("r2", c("c", "하나") + &c("d", "둘")))
    };
    let orig = odt_body(&body(""));
    let map = OdtMap::parse(&orig).unwrap();
    // 제목 줄 아래에 줄 하나.
    let mut shape = TableShape::of(first(&map));
    shape.rows = 3;
    shape.cells[2].row = 2;
    shape.cells[3].row = 2;
    let new = |col: u16, t: &str| ShapeCell { row: 1, col, row_span: 1, col_span: 1, from: None, paras: vec![t.into()], inks: vec![], models: vec![] };
    shape.cells.splice(2..2, [new(0, "새"), new(1, "")]);
    let edits = OdtEdits { shapes: [(table_at(&map), shape)].into(), ..Default::default() };
    let want = saved(&orig, &map, &edits);
    let tampered = |body: &str| odt::verify(&map, &orig, &odt_body(body), &edits);
    assert!(tampered(&want).is_ok(), "{want}");
    for (was, now) in [
        ("\"가로\"/><table:table-column table:style-name=\"세로\"", "\"세로\"/><table:table-column table:style-name=\"가로\""),
        ("<table:table-header-rows>", "<table:table-rows>"),
        ("table:style-name=\"r2\"", "table:style-name=\"r1\""),
        ("table:style-name=\"d\"", "table:style-name=\"c\""),
        (">하나<", ">하나 <"),
        (">새<", "><"),
        ("table:name=\"t\"", "table:name=\"u\""),
    ] {
        // 새 줄도 이웃의 스타일을 따르므로 뒤의 것(남은 줄)을 바꾼다.
        let at = want.rfind(was).unwrap();
        let bad = format!("{}{now}{}", &want[..at], &want[at + was.len()..]).replacen("</table:table-header-rows>", if now.contains("rows>") { "</table:table-rows>" } else { "</table:table-header-rows>" }, 1);
        assert_ne!(bad, want, "{was}");
        assert!(tampered(&bad).is_err(), "{was} → {now}");
    }
    assert!(tampered(&body("")).is_err(), "새 줄이 없다");
    // 없는 칸을 가리키거나 칸이 겹치는 짜임, 셈식이 든 표는 거절한다.
    let mut wrong = edits.clone();
    wrong.shapes.values_mut().for_each(|s| s.cells[0].from = Some(9));
    refused(&orig, &map, &wrong, ErrorCode::OdtEditUnsupported);
    let mut wrong = edits.clone();
    wrong.shapes.values_mut().for_each(|s| s.cells[0].col_span = 2);
    refused(&orig, &map, &wrong, ErrorCode::OdtEditUnsupported);
    let mut wrong = edits.clone();
    wrong.shapes.values_mut().for_each(|s| s.cells[2].paras = vec!["\u{1}".into()]);
    refused(&orig, &map, &wrong, ErrorCode::OdtEditUnsupported);
}

#[test]
fn verify_catches_changes_outside_edited_cells() {
    let orig = odt_body(&messy());
    let map = OdtMap::parse(&orig).unwrap();
    let edits = in_cell(&map, 0, |ix| typed(ix[0], "성명"));
    let want = messy().replace(">이름<", ">성명<");
    let tampered = |body: &str| odt::verify(&map, &orig, &odt_body(body), &edits);
    assert!(tampered(&want).is_ok());
    for (was, now) in [
        (">숨은 글<", ">숨은 새 글<"),
        ("office:value=\"1000\"", "office:value=\"1001\""),
        (">1,000<", ">1,001<"),
        ("office:value-type='string'  ", "office:value-type='string' "),
        ("</table:table-cell >", "</table:table-cell>"),
        ("<text:p  text:style-name='P1'>", "<text:p  text:style-name='P9'>"),
        (">성명<", ">이름<"),
        (">굵은 값<", ">굵은 <"),
        ("<table:table-cell  table:style-name=\"C\" />", ""),
    ] {
        let bad = want.replace(was, now);
        assert_ne!(bad, want, "{was}");
        assert!(tampered(&bad).is_err(), "{was} → {now}");
    }
}

#[test]
fn namespaces_declared_on_the_way_reach_the_cell() {
    let t = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
    let body = format!(
        "<table:table><table:table-row xmlns:t=\"{t}\"><table:table-cell><t:p t:style-name=\"P\">가나</t:p></table:table-cell><table:table-cell xmlns:u=\"{t}\"/></table:table-row></table:table>"
    );
    let orig = odt_body(&body);
    let map = OdtMap::parse(&orig).unwrap();
    let split = in_cell(&map, 0, |ix| OdtEdits { added: vec![(Some(ix[0]), "다".into())], ..Default::default() });
    let want = body.replace("가나</t:p>", "가나</t:p><t:p t:style-name=\"P\">다</t:p>");
    assert_eq!(saved(&orig, &map, &split), want);
}

#[test]
fn column_widths_come_from_styles() {
    let col = |n: &str, w: &str| format!("<style:style style:name=\"{n}\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{w}\"/></style:style>");
    let body = "<table:table><table:table-column table:style-name=\"A\"/><table:table-column table:style-name=\"B\" table:number-columns-repeated=\"2\"/><table:table-row><table:table-cell/><table:table-cell/><table:table-cell/></table:table-row></table:table>";
    let widths = |styles: &str| match OdtMap::parse(&odt_styled(styles, body)).unwrap().blocks().remove(0).1 {
        BuildBlock::Table(t) => t.widths,
        b => panic!("{b:?}"),
    };
    assert_eq!(widths(&(col("A", "2.54cm") + &col("B", "2in"))), [7200, 14400, 14400]);
    assert!(widths(&(col("A", "2.54cm") + &col("B", "넓게"))).is_empty());
    assert!(widths("").is_empty());
}
