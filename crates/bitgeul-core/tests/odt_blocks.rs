//! O1: ODT에 문단을 더하고 빼고 나누고 합치기, 빈 새 문서. 시험 문서는 모두 시험 코드가 짓는다(남의 문서 없음).
//! `cargo test -p bitgeul-core --all-features --test odt_blocks`

use std::io::{Cursor, Read, Write};

use bitgeul_core::odt::{self, new_doc, FragKind, OdtEdits, OdtMap, Regroup, SaveError, Span, VerifyMismatch, ODT_MIME};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::testkit::{make_odt, make_odt_with_content, odt_content_xml};
use zip::write::SimpleFileOptions;

const UNSUPPORTED: Result<(), ErrorCode> = Err(ErrorCode::OdtEditUnsupported);

fn content_of(odt: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut v = String::new();
    z.by_name("content.xml").unwrap().read_to_string(&mut v).unwrap();
    v
}

fn odt_body(body: &str) -> Vec<u8> {
    make_odt_with_content(&odt_content_xml(body))
}

/// 자동 스타일이 있는 문서.
fn odt_styled(styles: &str, body: &str) -> Vec<u8> {
    let xml = odt_content_xml(body)
        .replace("<office:automatic-styles/>", &format!("<office:automatic-styles>{styles}</office:automatic-styles>"))
        .replace(" xmlns:text=", " xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:text=");
    make_odt_with_content(&xml)
}

/// 보이는 조각의 `spans` 자리.
fn shown(map: &OdtMap) -> Vec<usize> {
    map.blocks().into_iter().map(|(i, _)| i).collect()
}

fn texts(map: &OdtMap) -> Vec<String> {
    shown(map).into_iter().map(|i| map.frag(i).unwrap().plain_text.clone()).collect()
}

fn added(at: Option<usize>, texts: &[&str]) -> OdtEdits {
    OdtEdits { added: texts.iter().map(|t| (at, t.to_string())).collect(), ..Default::default() }
}

fn regroup(frags: &[usize], texts: &[&str]) -> OdtEdits {
    let g = Regroup { frags: frags.to_vec(), texts: texts.iter().map(|t| t.to_string()).collect(), heads: vec![] };
    OdtEdits { regrouped: vec![g], ..Default::default() }
}

/// 본문(`office:text` 안) 바이트.
fn body_of(odt: &[u8]) -> String {
    let c = content_of(odt);
    let (a, b) = (c.find("<office:text>").unwrap() + 13, c.find("</office:text>").unwrap());
    c[a..b].to_owned()
}

/// 물어보고(`can_write`) 저장한 뒤 본문 바이트를 준다. 머리와 꼬리는 원본 그대로인지 본다.
fn saved_body(orig: &[u8], map: &OdtMap, edits: &OdtEdits) -> String {
    assert_eq!(odt::can_write(map, edits), Ok(()), "{edits:?}");
    let out = odt::save(orig, map, edits).unwrap_or_else(|e| panic!("{e:?} {edits:?}"));
    let (a, b) = (content_of(orig), content_of(&out));
    assert_eq!(a.split("<office:text>").next(), b.split("<office:text>").next(), "문서 머리");
    assert_eq!(a.split("</office:text>").nth(1), b.split("</office:text>").nth(1), "문서 꼬리");
    body_of(&out)
}

fn refused(orig: &[u8], map: &OdtMap, edits: &OdtEdits, code: ErrorCode) {
    assert_eq!(odt::can_write(map, edits), Err(code), "{edits:?}");
    assert_eq!(odt::save(orig, map, edits), Err(SaveError::Refused(code)), "{edits:?}");
}

// ───────────────────────── 더하기 ─────────────────────────

#[test]
fn add_after_body_follows_neighbour() {
    let a = "<text:p text:class-names=\"c\" xml:id=\"id1\" text:id=\"id1\" text:style-name=\"P&amp;1\">하나</text:p>";
    let b = "<text:p text:style-name=\"P2\"><text:span xml:id=\"s1\" text:style-name=\"T1\">둘</text:span></text:p>";
    let c = "<text:p/>";
    let orig = odt_body(&format!("\n {a}\n {b}\n {c}\n"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    // 여럿은 적은 차례대로. 하나뿐이어야 하는 속성은 베끼지 않는다.
    let new = |t: &str| format!("<text:p text:style-name=\"P&amp;1\">{t}</text:p>");
    let got = saved_body(&orig, &map, &added(Some(ix[0]), &["새 하나", "", "새 <둘>"]));
    assert_eq!(got, format!("\n {a}{}{}{}\n {b}\n {c}\n", new("새 하나"), new(""), new("새 &lt;둘&gt;")));
    // 안쪽 전체를 감싼 span은 새 문단도 감싼다(`xml:id`는 뺀다).
    let got = saved_body(&orig, &map, &added(Some(ix[1]), &["  끝"]));
    let new = "<text:p text:style-name=\"P2\"><text:span text:style-name=\"T1\"><text:s text:c=\"2\"/>끝</text:span></text:p>";
    assert_eq!(got, format!("\n {a}\n {b}{new}\n {c}\n"));
    // 스타일 이름이 없는 문단 뒤에는 스타일 이름 없이.
    assert_eq!(saved_body(&orig, &map, &added(Some(ix[2]), &["글"])), format!("\n {a}\n {b}\n {c}<text:p>글</text:p>\n"));
    // XML에 쓸 수 없는 글자는 받지 않는다.
    for bad in ["가\r나", "\u{1}"] {
        refused(&orig, &map, &added(Some(ix[0]), &[bad]), ErrorCode::OdtEditUnsupported);
    }
}

#[test]
fn add_after_heading_table_and_front() {
    let decl = "<text:sequence-decls><text:sequence-decl text:name=\"Table\"/></text:sequence-decls>";
    let h = "<text:h text:style-name=\"H1\" text:outline-level=\"1\"><text:span text:style-name=\"T9\">제목</text:span></text:h>";
    let table = "<table:table><table:table-row><table:table-cell><text:p>칸</text:p></table:table-cell></table:table-row></table:table>";
    let p = "<text:p text:style-name=\"Body\"><text:span text:style-name=\"T1\">본문</text:span></text:p>";
    let orig = odt_body(&format!("{decl}\n{h}{table}{p}"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let new = "<text:p text:style-name=\"Body\">새</text:p>";
    assert_eq!(saved_body(&orig, &map, &added(Some(ix[0]), &["새"])), format!("{decl}\n{h}{new}{table}{p}"));
    assert_eq!(saved_body(&orig, &map, &added(Some(ix[1]), &["새"])), format!("{decl}\n{h}{table}{new}{p}"));
    // 맨 앞은 선언 뒤, 첫 보이는 조각 앞이다.
    assert_eq!(saved_body(&orig, &map, &added(None, &["새"])), format!("{decl}\n{new}{h}{table}{p}"));
    // 선언 뒤를 콕 집어 더할 수는 없다.
    let decl_at = map.spans.iter().position(|s| matches!(s, Span::Frag(f) if !f.shown)).unwrap();
    refused(&orig, &map, &added(Some(decl_at), &["새"]), ErrorCode::OdtEditUnsupported);

    // 본문이 없으면 `Standard`, 보이는 조각이 없으면 본문 끝.
    for (body, at_heading) in [(h, true), (decl, false), ("", false)] {
        let orig = odt_body(body);
        let map = OdtMap::parse(&orig).unwrap();
        let at = at_heading.then(|| shown(&map)[0]);
        assert_eq!(
            saved_body(&orig, &map, &added(at, &["새"])),
            format!("{body}<text:p text:style-name=\"Standard\">새</text:p>")
        );
    }
    let orig = make_odt_with_content(&odt_content_xml("").replace("<office:text></office:text>", "<office:text/>"));
    refused(&orig, &OdtMap::parse(&orig).unwrap(), &added(None, &["새"]), ErrorCode::OdtEditUnsupported);
}

#[test]
fn page_break_style_falls_to_parent() {
    let style = |name: &str, head: &str, para: &str| {
        format!("<style:style style:name=\"{name}\" style:family=\"paragraph\"{head}><style:paragraph-properties {para}/></style:style>")
    };
    let parent = " style:parent-style-name=\"Text_20_body\"";
    let styles = [
        style("P1", parent, "fo:break-before=\"page\" fo:text-align=\"center\""),
        style("P2", &format!("{parent} style:master-page-name=\"First\""), "style:page-number=\"auto\""),
        style("P3", parent, "fo:break-after=\"column\""),
        style("P4", "", "fo:break-before=\"page\""),
        style("P5", &format!("{parent} style:master-page-name=\"\""), "fo:break-before=\"auto\" fo:margin-top=\"0cm\""),
        style("P6", " style:parent-style-name=\"P6\"", "fo:break-before=\"page\""),
    ]
    .concat();
    for (own, want) in [
        ("P1", "Text_20_body"),
        ("P2", "Text_20_body"),
        ("P3", "Text_20_body"),
        ("P4", "Standard"),
        ("P5", "P5"),
        ("P6", "Standard"),
    ] {
        let p = format!("<text:p text:style-name=\"{own}\">앞글뒷글</text:p>");
        let orig = odt_styled(&styles, &p);
        let map = OdtMap::parse(&orig).unwrap();
        let i = shown(&map)[0];
        let new = |t: &str| format!("<text:p text:style-name=\"{want}\">{t}</text:p>");
        assert_eq!(saved_body(&orig, &map, &added(Some(i), &["새"])), format!("{p}{}", new("새")), "{own}");
        // 나누기도 같다: 첫 문단만 원래 스타일(쪽 나누기 그대로).
        assert_eq!(
            saved_body(&orig, &map, &regroup(&[i], &["앞글", "뒷글"])),
            format!("{}{}", p.replace("뒷글", ""), new("뒷글")),
            "{own}"
        );
        // 첫 문단이 쪽 모양을 정하면 그 앞에 더하거나 그것을 뺄 수 없다.
        let two = odt_styled(&styles, &format!("{p}<text:p>둘</text:p>"));
        let map = OdtMap::parse(&two).unwrap();
        let first = OdtEdits { removed: vec![shown(&map)[0]], ..Default::default() };
        let want = if own == want { Ok(()) } else { UNSUPPORTED };
        assert_eq!(odt::can_write(&map, &added(None, &["새"])), want, "{own}");
        assert_eq!(odt::can_write(&map, &first), want, "{own}");
    }
}

// ───────────────────────── 빼기 ─────────────────────────

#[test]
fn remove_takes_only_that_fragment() {
    let (a, b, c) = ("<text:h text:outline-level=\"1\">제목</text:h>", "<text:p>하나</text:p>", "<text:p>둘</text:p>");
    let locked = "<text:p>책갈피<text:bookmark text:name=\"b\"/></text:p>";
    let orig = odt_body(&format!("\n{a}\n {b}<!-- 사이 -->\n  {c}{locked}"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let remove = |v: &[usize]| OdtEdits { removed: v.to_vec(), ..Default::default() };
    assert_eq!(saved_body(&orig, &map, &remove(&[ix[1]])), format!("\n{a}\n <!-- 사이 -->\n  {c}{locked}"));
    assert_eq!(saved_body(&orig, &map, &remove(&[ix[2], ix[0]])), format!("\n\n {b}<!-- 사이 -->\n  {locked}"));
    refused(&orig, &map, &remove(&[ix[3]]), ErrorCode::PartLocked);
    // 잠긴 문단이라도 남으면 된다.
    assert_eq!(saved_body(&orig, &map, &remove(&ix[..3])), format!("\n\n <!-- 사이 -->\n  {locked}"));
    // 한 조각을 두 번 건드리거나 조각이 아닌 자리.
    refused(&orig, &map, &remove(&[ix[1], ix[1]]), ErrorCode::OdtEditUnsupported);
    refused(&orig, &map, &remove(&[0]), ErrorCode::OdtEditUnsupported);
    let both = OdtEdits { edited: vec![(ix[1], "하나".into())], removed: vec![ix[1]], ..Default::default() };
    refused(&orig, &map, &both, ErrorCode::OdtEditUnsupported);

    // 본문 문단이 하나도 남지 않는 빼기는 거절한다. 다른 문단이 들어오면 된다.
    let orig = odt_body(&format!("{a}{b}<table:table/>"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    refused(&orig, &map, &remove(&ix[..2]), ErrorCode::OdtEditUnsupported);
    let swap = OdtEdits { removed: ix[..2].to_vec(), added: vec![(Some(ix[1]), "새".into())], ..Default::default() };
    assert_eq!(saved_body(&orig, &map, &swap), "<text:p>새</text:p><table:table/>");
}

// ───────────────────────── 나누기 ─────────────────────────

const MIXED: &str = concat!(
    "<text:p xml:id=\"p1\" text:style-name=\"P1\">앞 글 <text:span xml:id=\"s1\" text:style-name=\"T1\">굵은 글</text:span>",
    " 뒤 <text:span text:style-name=\"T2\">기울</text:span> 끝</text:p>",
);

#[test]
fn split_keeps_spans_on_both_sides() {
    let orig = odt_body(MIXED);
    let map = OdtMap::parse(&orig).unwrap();
    let i = shown(&map)[0];
    let first = |inner: &str| format!("<text:p xml:id=\"p1\" text:style-name=\"P1\">{inner}</text:p>");
    let next = |inner: &str| format!("<text:p text:style-name=\"P1\">{inner}</text:p>");
    let t1 = |t: &str| format!("<text:span xml:id=\"s1\" text:style-name=\"T1\">{t}</text:span>");
    let t1_again = |t: &str| format!("<text:span text:style-name=\"T1\">{t}</text:span>");
    let t2 = "<text:span text:style-name=\"T2\">기울</text:span>";
    let whole = format!("앞 글 {} 뒤 {t2} 끝", t1("굵은 글"));
    for (texts, want) in [
        // span 한가운데: 양쪽에 같은 span. 두 번째에는 `xml:id`가 없다. 나뉜 자리의 공백은 `text:s`.
        (vec!["앞 글 굵은", " 글 뒤 기울 끝"], first(&format!("앞 글 {}", t1("굵은"))) + &next(&format!("{} 뒤 {t2} 끝", t1_again("<text:s/>글")))),
        // span 경계.
        (vec!["앞 글 ", "굵은 글 뒤 기울 끝"], first("앞 글<text:s/>") + &next(&format!("{} 뒤 {t2} 끝", t1("굵은 글")))),
        // 맨 앞·맨 끝.
        (vec!["", "앞 글 굵은 글 뒤 기울 끝"], first("") + &next(&whole)),
        (vec!["앞 글 굵은 글 뒤 기울 끝", ""], first(&whole) + &next("")),
        // 셋으로 나누고 가운데에 새로 친 문단: 앞 글자의 서식을 잇는다(화면도 그렇다).
        (
            vec!["앞 글 굵은 글", "새로 침", " 뒤 기울", " 끝"],
            first(&format!("앞 글 {}", t1("굵은 글"))) + &next(&t1_again("새로 침")) + &next(&format!("<text:s/>뒤 {t2}")) + &next("<text:s/>끝"),
        ),
        // 나눈 뒤 양쪽을 저마다 고침.
        (
            vec!["앞 글 굵X은", " 글 뒤 기울Y 끝"],
            first(&format!("앞 글 {}", t1("굵X은"))) + &next(&format!("{} 뒤 <text:span text:style-name=\"T2\">기울Y</text:span> 끝", t1_again("<text:s/>글"))),
        ),
    ] {
        assert_eq!(saved_body(&orig, &map, &regroup(&[i], &texts)), want, "{texts:?}");
    }
}

#[test]
fn split_heading_and_wrapped_paragraph() {
    let h = "<text:h text:style-name=\"H2\" text:restart-numbering=\"true\" text:outline-level=\"2\">첫째 제목</text:h>";
    let p = "<text:p text:style-name=\"B\"><text:span text:style-name=\"T1\">감싼 글</text:span></text:p>";
    let orig = odt_body(&format!("{h}{p}"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    // 가운데: 뒷부분도 같은 수준의 제목(번호 다시 매기기는 옮기지 않는다).
    assert_eq!(
        saved_body(&orig, &map, &regroup(&[ix[0]], &["첫째", " 제목"])),
        format!("{}<text:h text:style-name=\"H2\" text:outline-level=\"2\"><text:s/>제목</text:h>{p}", h.replace(" 제목", ""))
    );
    // 제목 끝에서 Enter: 본문 문단.
    assert_eq!(
        saved_body(&orig, &map, &regroup(&[ix[0]], &["첫째 제목", "본문"])),
        format!("{h}<text:p text:style-name=\"B\">본문</text:p>{p}")
    );
    // 전체를 감싼 span은 빈 앞뒤 문단에도 남는다.
    let w = |t: &str| format!("<text:p text:style-name=\"B\"><text:span text:style-name=\"T1\">{t}</text:span></text:p>");
    assert_eq!(saved_body(&orig, &map, &regroup(&[ix[1]], &["", "감싼 글"])), format!("{h}{}{}", w(""), w("감싼 글")));
    assert_eq!(saved_body(&orig, &map, &regroup(&[ix[1]], &["감싼 글", "", "더"])), format!("{h}{}{}{}", w("감싼 글"), w(""), w("더")));
}

// ───────────────────────── 합치기 ─────────────────────────

#[test]
fn join_keeps_spans_of_both() {
    let a = "<text:p text:style-name=\"A\">가나 <text:span text:style-name=\"T1\">다라</text:span></text:p>";
    let b = "<text:p text:style-name=\"B\"><text:span text:style-name=\"T1\">마바</text:span> 사<text:span text:style-name=\"T2\">아자</text:span></text:p>";
    let c = "<text:p text:style-name=\"C\">차카</text:p>";
    let orig = odt_body(&format!("{a}\n{b}\n{c}"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let p = |inner: &str| format!("<text:p text:style-name=\"A\">{inner}</text:p>");
    let t = |s: &str, t: &str| format!("<text:span text:style-name=\"{s}\">{t}</text:span>");
    // 맞닿은 같은 span은 하나로 잇는다.
    assert_eq!(
        saved_body(&orig, &map, &regroup(&ix[..2], &["가나 다라마바 사아자"])),
        format!("{}\n\n{c}", p(&format!("가나 {} 사{}", t("T1", "다라마바"), t("T2", "아자"))))
    );
    // 여러 문단에 걸쳐 지우기: 남은 앞뒤가 저마다의 span을 지닌다.
    assert_eq!(
        saved_body(&orig, &map, &regroup(&ix, &["가나 다자차카"])),
        format!("{}\n\n", p(&format!("가나 {}{}차카", t("T1", "다"), t("T2", "자"))))
    );
    // 뒤 문단이 통째로 지워졌으면 앞 조각은 바이트 그대로다.
    assert_eq!(saved_body(&orig, &map, &regroup(&ix[..2], &["가나 다라"])), format!("{a}\n\n{c}"));
    // 합쳤다가 다른 자리에서 다시 나눔.
    assert_eq!(
        saved_body(&orig, &map, &regroup(&ix[..2], &["가나 다라마", "바 사아자"])),
        format!("{}{}\n\n{c}", p(&format!("가나 {}", t("T1", "다라마"))), p(&format!("{} 사{}", t("T1", "바"), t("T2", "아자"))))
    );
    // 이웃하지 않거나 차례가 뒤집힌 조각, 빈 묶음.
    for frags in [&[ix[0], ix[2]][..], &[ix[1], ix[0]], &[]] {
        refused(&orig, &map, &regroup(frags, &["글"]), ErrorCode::OdtEditUnsupported);
    }
    refused(&orig, &map, &regroup(&ix[..1], &[]), ErrorCode::OdtEditUnsupported);
}

#[test]
fn losing_spans_is_refused_not_silent() {
    let plain = "<text:p>평문</text:p>";
    let orig = odt_body(&format!("{plain}{MIXED}{plain}"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    // 나누기를 "앞부분 글 고치기 + 뒷부분 더하기"로 적으면 뒷부분의 span을 잃는다.
    let split = OdtEdits {
        edited: vec![(ix[1], "앞 글 ".into())],
        added: vec![(Some(ix[1]), "굵은 글 뒤 기울 끝".into())],
        ..Default::default()
    };
    assert_eq!(odt::can_write(&map, &split), UNSUPPORTED);
    // 합치기를 "앞 문단 글 고치기 + 뒤 문단 빼기"로 적은 것(앞·뒤 어느 쪽으로든).
    for (keep, text) in [(ix[0], "평문앞 글 굵은 글 뒤 기울 끝"), (ix[2], "앞 글 굵은 글 뒤 기울 끝평문")] {
        let join = OdtEdits { edited: vec![(keep, text.into())], removed: vec![ix[1]], ..Default::default() };
        refused(&orig, &map, &join, ErrorCode::OdtEditUnsupported);
    }
    // 두 서식에 걸쳐 고쳐 어느 글자가 남은 것인지 알 수 없을 때.
    refused(&orig, &map, &regroup(&[ix[1]], &["앞X 글 굵은 글 뒤 기울Y 끝", "둘째"]), ErrorCode::OdtEditUnsupported);
    // 서식이 섞이지 않은 문단은 어느 쪽으로 적어도 된다.
    let orig = odt_body(&format!("{plain}<text:p>둘째 문단</text:p>"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let join = OdtEdits { edited: vec![(ix[0], "평문둘째 문단".into())], removed: vec![ix[1]], ..Default::default() };
    assert_eq!(saved_body(&orig, &map, &join), "<text:p>평문둘째 문단</text:p>");
    // 지운 문단과 상관없는 글을 친 것은 막지 않는다.
    let orig = odt_body(&format!("{plain}{MIXED}"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    assert_eq!(saved_body(&orig, &map, &regroup(&ix, &["평문이다"])), "<text:p>평문이다</text:p>");
}

// ───────────────────────── 문단의 출처를 아는 쪽의 고침(O2) ─────────────────────────

/// 글마다 제목인지를 적어 보낸다. 첫 조각과 어긋나거나 본문 조각에서 제목을 만들려 하면 거절한다.
#[test]
fn regroup_heads_decide_kind_and_are_checked() {
    let h = |t: &str| format!("<text:h text:style-name=\"H1\" text:outline-level=\"1\">{t}</text:h>");
    let p = |t: &str| format!("<text:p text:style-name=\"Body\">{t}</text:p>");
    let orig = odt_body(&format!("{}{}", h("제목 글"), p("본문")));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let with = |frag: usize, texts: &[&str], heads: &[bool]| {
        let mut e = regroup(&[frag], texts);
        e.regrouped[0].heads = heads.to_vec();
        e
    };
    // 글을 이어받지 않은 문단도 제목일 수 있고, 이어받은 문단도 본문일 수 있다.
    assert_eq!(saved_body(&orig, &map, &with(ix[0], &["제목 글", "새 제목"], &[true, true])), h("제목 글") + &h("새 제목") + &p("본문"));
    assert_eq!(saved_body(&orig, &map, &with(ix[0], &["제목", " 글"], &[true, false])), h("제목") + &p("<text:s/>글") + &p("본문"));
    assert_eq!(saved_body(&orig, &map, &with(ix[1], &["본", "문"], &[false, false])), h("제목 글") + &p("본") + &p("문"));
    for bad in [
        with(ix[0], &["제목", " 글"], &[true]),
        with(ix[0], &["제목", " 글"], &[false, true]),
        with(ix[1], &["본", "문"], &[true, false]),
        with(ix[1], &["본", "문"], &[false, true]),
    ] {
        refused(&orig, &map, &bad, ErrorCode::OdtEditUnsupported);
    }
}

/// 무리의 시작(`runs`)을 적으면 옮긴 글인지는 무리 안에서만 본다. 무리 안에서 서식을 잃는 고침은 여전히 거절한다.
#[test]
fn runs_bound_the_moved_text_check() {
    let bold = |t: &str| format!("<text:p><text:span text:style-name=\"T1\">{t}</text:span></text:p>");
    let plain = |t: &str| format!("<text:p>{t}</text:p>");
    let orig = odt_body(&(bold("발표하였습니다") + &plain("그리고 정리를") + MIXED));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let runs = |mut e: OdtEdits, at: &[usize]| {
        e.runs = at.iter().copied().collect();
        e
    };
    // 굵은 어미를 지우고 이웃 문단에 같은 어미를 새로 친 것.
    let typed = OdtEdits { edited: vec![(ix[0], "발표".into()), (ix[1], "그리고 정리를 하였습니다".into())], ..Default::default() };
    refused(&orig, &map, &typed, ErrorCode::OdtEditUnsupported);
    assert_eq!(saved_body(&orig, &map, &runs(typed, &[ix[0], ix[1]])), bold("발표") + &plain("그리고 정리를 하였습니다") + MIXED);
    // 앞부분만 고치고 뒷부분을 새 문단으로 적은 것은 한 무리다.
    let split = OdtEdits { edited: vec![(ix[2], "앞 글 ".into())], added: vec![(Some(ix[2]), "굵은 글 뒤 기울 끝".into())], ..Default::default() };
    refused(&orig, &map, &runs(split, &[ix[2]]), ErrorCode::OdtEditUnsupported);
    // 문단의 출처를 알면 양 끝을 고친 문단의 가운데 글이 제 span을 지닌다.
    let ends = runs(regroup(&[ix[2]], &["앞X 글 굵은 글 뒤 기울Y 끝", "둘째"]), &[ix[2]]);
    let kept = MIXED.replace("앞 글 <", "앞X 글 <").replace("기울<", "기울Y<") + "<text:p text:style-name=\"P1\">둘째</text:p>";
    assert_eq!(saved_body(&orig, &map, &ends), bold("발표하였습니다") + &plain("그리고 정리를") + &kept);
    // 한 무리의 조각들 사이에서 다른 무리가 시작할 수는 없다.
    refused(&orig, &map, &runs(regroup(&ix[..2], &["발표하였습니다그리고 정리를"]), &[ix[0], ix[1]]), ErrorCode::OdtEditUnsupported);
}

// ───────────────────────── 글자·공백·이름공간 ─────────────────────────

#[test]
fn special_text_and_foreign_prefixes() {
    // CDATA와 이어진 공백.
    let orig = odt_body("<text:p>가<![CDATA[<b> & ]]><text:s text:c=\"3\"/><text:tab/>나  다</text:p>");
    let map = OdtMap::parse(&orig).unwrap();
    let i = shown(&map)[0];
    assert_eq!(texts(&map), ["가<b> &    \t나 다"]);
    assert_eq!(
        saved_body(&orig, &map, &regroup(&[i], &["가<b> &  ", "  \t나 다"])),
        "<text:p>가&lt;b&gt; &amp;<text:s text:c=\"2\"/></text:p><text:p><text:s text:c=\"2\"/><text:tab/>나 다</text:p>"
    );

    // 접두어가 다른 문서, 문단에서야 선언한 접두어, 기본 이름공간. 다시 읽은 글과 스타일이 맞아야 한다(`save`가 본다).
    let ns = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
    let other = odt_content_xml("<t:p t:style-name=\"P1\">가나 <t:span t:style-name=\"T1\">다라</t:span></t:p>").replace("xmlns:text=", "xmlns:t=");
    let local = odt_content_xml(&format!("<q:p xmlns:q='{ns}' q:style-name='P1'>가나 <q:span q:style-name='T1'>다라</q:span></q:p>"));
    let default = odt_content_xml(&format!("<p xmlns=\"{ns}\" text:style-name=\"P1\">가나 <span text:style-name=\"T1\">다라</span></p>"));
    for (xml, want) in [
        (other, "<t:p t:style-name=\"P1\">가나 <t:span t:style-name=\"T1\">다</t:span></t:p><t:p t:style-name=\"P1\"><t:span t:style-name=\"T1\">라</t:span></t:p><t:p t:style-name=\"P1\"><t:s t:c=\"2\"/>새</t:p>".to_owned()),
        (local, format!("<q:p xmlns:q='{ns}' q:style-name='P1'>가나 <q:span q:style-name='T1'>다</q:span></q:p><q:p xmlns:q='{ns}' q:style-name=\"P1\"><q:span q:style-name='T1'>라</q:span></q:p><q:p xmlns:q='{ns}' q:style-name=\"P1\"><q:s q:c=\"2\"/>새</q:p>")),
        (default, format!("<p xmlns=\"{ns}\" text:style-name=\"P1\">가나 <span text:style-name=\"T1\">다</span></p><p xmlns=\"{ns}\" text:style-name=\"P1\"><span text:style-name=\"T1\">라</span></p><p xmlns=\"{ns}\" text:style-name=\"P1\"><s/><s/>새</p>")),
    ] {
        let orig = make_odt_with_content(&xml);
        let map = OdtMap::parse(&orig).unwrap();
        let i = shown(&map)[0];
        let edits = OdtEdits { added: vec![(Some(i), "  새".into())], ..regroup(&[i], &["가나 다", "라"]) };
        assert_eq!(saved_body(&orig, &map, &edits), want);
    }
}

// ───────────────────────── 검증이 잡아야 하는 저장본 ─────────────────────────

/// 항목 하나만 `change`로 바꾼 묶음(나머지는 압축된 바이트 그대로).
fn repack(odt: &[u8], name: &str, change: impl Fn(SimpleFileOptions, Vec<u8>) -> (SimpleFileOptions, Vec<u8>)) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        if z.by_index_raw(i).unwrap().name_raw() != name.as_bytes() {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
            continue;
        }
        let mut f = z.by_index(i).unwrap();
        let mut body = Vec::new();
        f.read_to_end(&mut body).unwrap();
        let (opts, body) = change(f.options(), body);
        w.start_file(name, opts).unwrap();
        w.write_all(&body).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn with_content(odt: &[u8], xml: &str) -> Vec<u8> {
    repack(odt, "content.xml", |opts, _| (opts, xml.as_bytes().to_vec()))
}

fn with_method(odt: &[u8], name: &str, method: zip::CompressionMethod) -> Vec<u8> {
    repack(odt, name, |opts, body| (opts.compression_method(method), body))
}

#[test]
fn verify_rejects_every_broken_rule() {
    let style = "<style:style style:name=\"P1\" style:family=\"paragraph\"/>";
    let orig = odt_styled(style, &format!("{MIXED}\n<text:p>하나</text:p>\n<text:p>둘</text:p>\n<text:p>셋</text:p>"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let edits = OdtEdits {
        added: vec![(Some(ix[1]), "더함".into()), (Some(ix[1]), "또".into())],
        removed: vec![ix[2]],
        ..regroup(&[ix[0]], &["앞 글 굵은", " 글 뒤 기울 끝"])
    };
    let good = odt::save(&orig, &map, &edits).unwrap();
    assert_eq!(odt::verify(&map, &orig, &good, &edits), Ok(()));
    let xml = content_of(&good);
    let new = "<text:p>더함</text:p><text:p>또</text:p>";
    // (어긋난 것, 잡아야 할 규칙, 바꿀 글, 바꾼 글)
    for (rule, why, from, to) in [
        ("더한 조각의 글", "더한 조각 글", "더함", "더함!"),
        ("더한 조각의 차례", "더한 조각 글", new, "<text:p>또</text:p><text:p>더함</text:p>"),
        ("더한 조각의 자리", "안 고친 조각 바이트", &format!("<text:p>하나</text:p>{new}"), &format!("{new}<text:p>하나</text:p>")),
        ("더한 조각의 종류", "더한 조각 종류", "<text:p>또</text:p>", "<text:h>또</text:h>"),
        ("더한 조각의 스타일", "더한 조각 스타일", "<text:p>또</text:p>", "<text:p text:style-name=\"P1\">또</text:p>"),
        ("더한 조각이 잠김", "더한 조각 종류", "<text:p>또</text:p>", "<text:p>또<text:bookmark/></text:p>"),
        ("더한 조각이 없음", "조각 수", "<text:p>또</text:p>", ""),
        ("조각이 하나 더", "조각 수", "<text:p>셋</text:p>", "<text:p>셋</text:p><text:p/>"),
        ("뺀 조각이 남음", "조각 수", "<text:p>셋</text:p>", "<text:p>둘</text:p>\n<text:p>셋</text:p>"),
        ("빼지 않은 조각이 없음", "조각 수", "<text:p>셋</text:p>", ""),
        ("안 고친 조각", "안 고친 조각 바이트", "<text:p>셋</text:p>", "<text:p >셋</text:p>"),
        ("빈틈", "빈틈 바이트", "\n\n", "\n"),
        ("꼬리", "빈틈 바이트", "</office:text>", " </office:text>"),
        ("자동 스타일이 늘어남", "빈틈 바이트", style, &format!("{style}<style:style style:name=\"P9\"/>")),
        ("자동 스타일이 바뀜", "빈틈 바이트", style, "<style:style style:name=\"P1\" style:family=\"text\"/>"),
        ("고친 조각의 글", "고친 조각 글", ">굵은<", ">굵음<"),
        ("나눈 앞쪽의 span", "고친 조각 서식", "text:style-name=\"T1\">굵은<", "text:style-name=\"T3\">굵은<"),
        ("나눈 뒤쪽의 span", "더한 조각 서식", "<text:span text:style-name=\"T1\"><text:s/>글</text:span>", "<text:s/>글"),
        ("나눈 앞쪽의 여는 태그", "고친 조각 여는 태그", "<text:p xml:id=\"p1\" ", "<text:p "),
        ("베낀 id", "id 겹침", "<text:p text:style-name=\"P1\">", "<text:p xml:id=\"p1\" text:style-name=\"P1\">"),
    ] {
        assert_eq!(xml.matches(from).count(), 1, "{rule}: {from}\n{xml}");
        let bad = with_content(&good, &xml.replace(from, to));
        assert!(OdtMap::parse(&bad).is_ok(), "{rule}: 열리는 문서여야 한다");
        assert_eq!(odt::verify(&map, &orig, &bad, &edits), Err(VerifyMismatch(why)), "{rule}");
    }
    // 묶음의 꼴. 그 밖의 항목은 `odt_save.rs`의 `verify_failure_keeps_file`이 본다.
    for (name, method, why) in [
        ("mimetype", zip::CompressionMethod::Deflated, "mimetype 자리"),
        ("content.xml", zip::CompressionMethod::Stored, "content.xml 항목"),
    ] {
        let bad = with_method(&good, name, method);
        assert_eq!(odt::verify(&map, &orig, &bad, &edits), Err(VerifyMismatch(why)), "{name}");
    }
}

#[test]
fn nothing_to_do_is_byte_identical() {
    let orig = odt_body(&format!("{MIXED}<text:p>하나</text:p>"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    assert!(OdtEdits::default().is_empty());
    let t = texts(&map);
    for edits in [OdtEdits::default(), regroup(&[ix[0]], &[&t[0]]), OdtEdits { edited: vec![(ix[1], t[1].clone())], ..regroup(&[ix[0]], &[&t[0]]) }] {
        assert_eq!(odt::can_write(&map, &edits), Ok(()));
        assert_eq!(odt::save(&orig, &map, &edits).unwrap(), orig);
    }
}

/// 다시 지을 수 없는 묶음(다른 항목의 시각이 zip 날짜로 맞지 않음)은 처음부터 고칠 수 없다고 답한다.
#[test]
fn unsavable_package_is_never_accepted() {
    let mut orig = make_odt(&["하나"]);
    // 중앙 목록의 `styles.xml` 머리에서 날짜(달 15)를 망가뜨린다.
    let at = orig.windows(4).enumerate().filter(|(_, w)| w == b"PK\x01\x02").map(|(i, _)| i).next_back().unwrap();
    assert!(orig[at + 46..].starts_with(b"styles.xml"));
    orig[at + 14..at + 16].copy_from_slice(&[0xe0, 0x01]);
    let map = OdtMap::parse(&orig).unwrap();
    let i = shown(&map)[0];
    let edits = added(Some(i), &["둘"]);
    let saved = odt::save(&orig, &map, &edits).is_ok();
    assert_eq!(odt::can_write(&map, &edits).is_ok(), saved);
    assert_eq!(odt::can_edit(&map, i, "바꿈"), saved);
    assert!(!saved, "이 시험이 뜻을 가지려면 저장이 안 되는 묶음이어야 한다");
}

// ───────────────────────── 무작위 ─────────────────────────

struct Rng(u64);

impl Rng {
    /// 0..n.
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }

    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
}

/// 세션이 드는 모양: 지금 문단마다 (원본 조각, 글).
type Paras = Vec<(Option<usize>, Vec<char>)>;

/// 지금 문단들 → 고침. 사라진 조각은 앞에 남은 조각과 한 무리다(O2가 세션에서 할 일의 본보기). `plain`이면 첫 문단이 그대로인
/// 무리를 `regrouped` 대신 `added`·`removed`로 적는다.
fn edits_of(map: &OdtMap, ix: &[usize], paras: &Paras, plain: bool) -> OdtEdits {
    let mut out = OdtEdits::default();
    let mut runs: Vec<(Vec<usize>, Vec<String>)> = Vec::new();
    let mut next = 0;
    let mut skip_to = |b: usize, runs: &mut Vec<(Vec<usize>, Vec<String>)>| {
        while next < b {
            runs.last_mut().unwrap().0.push(ix[next]);
            next += 1;
        }
        next = b + 1;
    };
    for (origin, text) in paras {
        let text: String = text.iter().collect();
        match origin {
            Some(f) => {
                skip_to(ix.iter().position(|i| i == f).unwrap(), &mut runs);
                runs.push((vec![*f], vec![text]));
            }
            None => runs.last_mut().unwrap().1.push(text),
        }
    }
    skip_to(ix.len(), &mut runs);
    for (frags, mut texts) in runs {
        if !map.frag(frags[0]).unwrap().editable {
            assert_eq!(frags.len(), 1);
            out.added.extend(texts.drain(1..).map(|t| (Some(frags[0]), t)));
        } else if frags.len() == 1 && texts.len() == 1 {
            if texts[0] != map.frag(frags[0]).unwrap().plain_text {
                out.edited.push((frags[0], texts.remove(0)));
            }
        } else if plain && texts[0] == map.frag(frags[0]).unwrap().plain_text {
            out.added.extend(texts.drain(1..).map(|t| (frags.last().copied(), t)));
            out.removed.extend(&frags[1..]);
        } else {
            out.regrouped.push(Regroup { frags, texts, heads: vec![] });
        }
    }
    out
}

/// 원문 조각에서 한글 글자마다의 span 스타일 이름들.
fn hangul_marks(raw: &str) -> Vec<(char, String)> {
    let mut stack: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c != '<' {
            if ('가'..='힣').contains(&c) {
                out.push((c, stack.join("/")));
            }
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest.find('>').unwrap() + 1;
        let tag = &rest[..end];
        if tag.starts_with("<text:span") && !tag.ends_with("/>") {
            stack.push(tag.split("text:style-name=\"").nth(1).unwrap().split('"').next().unwrap().to_owned());
        } else if tag == "</text:span>" {
            stack.pop();
        }
        rest = &rest[end..];
    }
    out
}

/// 작은 문서를 짓고 세션처럼 글 넣기·지우기(여러 문단에 걸침)·나누기·합치기를 섞는다. `can_write`가 참이면 `save`가 성공하고 다시
/// 읽은 글이 기대와 같으며, 이어서 남은 원래 글자는 자기 span을 지닌다. 원래 글자는 문서 안에서 모두 다르다.
#[test]
fn random_edits_save_when_can_write() {
    let mut r = Rng(0x0dd0_5eed_1234_5678);
    let (mut accepted, mut denied, mut kept_marks) = (0, 0, 0);
    for _ in 0..150 {
        let mut next = '가' as u32;
        let mut word = |r: &mut Rng| -> String {
            (0..1 + r.below(6))
                .map(|_| {
                    next += 1;
                    char::from_u32(next).unwrap()
                })
                .collect()
        };
        let mut body = String::from("<text:sequence-decls/>");
        for n in 0..2 + r.below(5) {
            let style = r.pick(&["A", "B", "Brk"]);
            let span = |t: &str, s: &str| format!("<text:span text:style-name=\"{s}\">{t}</text:span>");
            let mut w = || word(&mut r);
            let inner = match n * 7 % 6 + w().chars().count() % 2 {
                0 => w(),
                1 => format!("{} {}", w(), w()),
                2 => span(&w(), "T1"),
                3 => format!("{} {}{}", w(), span(&w(), "T1"), span(&format!(" {} ", w()), "T2")),
                4 => format!("{}<text:span/>{}", span(&format!("{}{}", w(), span(&w(), "T2")), "T1"), w()),
                5 => format!(" <![CDATA[{} & ]]><text:s text:c=\"2\"/>{}\n {} ", w(), span(&w(), "T3"), w()),
                _ => String::new(),
            };
            body.push_str(&match r.below(8) {
                0 => format!("<text:h text:style-name=\"H\" text:outline-level=\"2\">{inner}</text:h>\n"),
                1 => format!("<text:p>{inner}<text:bookmark text:name=\"b\"/></text:p>"),
                3 => format!("<text:p>{inner}<text:line-break/>{inner}</text:p>"),
                2 => format!("<text:p text:style-name=\"{style}\"/>"),
                _ => format!("<text:p xml:id=\"x{n}\" text:style-name=\"{style}\">{inner}</text:p>\n"),
            });
        }
        let brk = "<style:style style:name=\"Brk\" style:family=\"paragraph\" style:parent-style-name=\"A\"><style:paragraph-properties fo:break-before=\"page\"/></style:style>";
        let orig = odt_styled(brk, &body);
        let map = OdtMap::parse(&orig).unwrap();
        let ix = shown(&map);
        let before: Vec<Vec<(char, String)>> =
            ix.iter().map(|i| hangul_marks(std::str::from_utf8(map.slice(&map.spans[*i])).unwrap())).collect();
        let mut paras: Paras = ix.iter().map(|i| (Some(*i), map.frag(*i).unwrap().plain_text.chars().collect())).collect();
        let open = |p: &(Option<usize>, Vec<char>)| p.0.is_none_or(|i| map.frag(i).unwrap().editable);
        for _ in 0..10 {
            let mut trial = paras.clone();
            let p = r.below(trial.len());
            if !open(&trial[p]) {
                continue;
            }
            let at = r.below(trial[p].1.len() + 1);
            match r.below(6) {
                0 | 1 => {
                    let x = r.pick(&["a", " ", "bc d", "  ", "\t", "\n", "<&>", "e]]>f"]);
                    trial[p].1.splice(at..at, x.chars());
                }
                2 => {
                    let back = trial[p].1.split_off(at);
                    trial.insert(p + 1, (None, back));
                }
                3 if p > 0 && open(&trial[p - 1]) => {
                    let (_, t) = trial.remove(p);
                    trial[p - 1].1.extend(t);
                }
                _ => {
                    // `p`의 `at`부터 `q`의 어딘가까지 지운다.
                    let q = (p + r.below(3)).min(trial.len() - 1);
                    if !trial[p..=q].iter().all(open) {
                        continue;
                    }
                    let end = r.below(trial[q].1.len() + 1);
                    let tail = if p == q { trial[p].1[at.max(end)..].to_vec() } else { trial[q].1[end..].to_vec() };
                    trial[p].1.truncate(at);
                    trial[p].1.extend(tail);
                    trial.drain(p + 1..=q);
                }
            }
            let mut edits = edits_of(&map, &ix, &trial, r.below(2) == 0);
            let front = r.below(4) == 0 && map.frag(ix[0]).unwrap().style.as_deref() != Some("Brk");
            if front {
                edits.added.push((None, "front".into()));
            }
            if odt::can_write(&map, &edits).is_err() {
                denied += 1;
                // 글 고치기 하나만이면 `can_edit`과 같은 답이다.
                if let ([(i, t)], true) = (edits.edited.as_slice(), edits.regrouped.is_empty() && edits.added.is_empty() && edits.removed.is_empty()) {
                    assert!(!odt::can_edit(&map, *i, t), "{edits:?}\n{body}");
                }
                continue;
            }
            accepted += 1;
            let out = odt::save(&orig, &map, &edits).unwrap_or_else(|e| panic!("{e:?} {edits:?}\n{body}"));
            let back = OdtMap::parse(&out).unwrap();
            let mut want: Vec<String> = trial.iter().map(|p| p.1.iter().collect()).collect();
            if front {
                want.insert(0, "front".into());
            }
            assert_eq!(texts(&back), want, "{edits:?}\n{body}\n{}", body_of(&out));
            // 원래 이어져 있던 네 글자(같은 span)가 지금도 이어져 있으면 그 span 그대로다.
            for i in shown(&back) {
                let now = hangul_marks(std::str::from_utf8(back.slice(&back.spans[i])).unwrap());
                for w in now.windows(4) {
                    let same = |o: &&[(char, String)]| o.iter().zip(w).all(|(a, b)| a.0 == b.0) && o.iter().all(|x| x.1 == o[0].1);
                    let text: String = w.iter().map(|x| x.0).collect();
                    let joined = back.frag(i).unwrap().plain_text.contains(&text);
                    if let Some(o) = before.iter().flat_map(|b| b.windows(4)).find(same).filter(|_| joined) {
                        assert_eq!(o, w, "{edits:?}\n{body}\n{}", body_of(&out));
                        kept_marks += 1;
                    }
                }
            }
            paras = trial;
        }
    }
    println!("받음 {accepted}, 거절 {denied}, 서식을 견준 네 글자 {kept_marks}");
    assert!(accepted > 500 && kept_marks > 500, "받음 {accepted}, 거절 {denied}, 서식 {kept_marks}");
}

/// 새 문서에서 글을 길게 쓰는 때: 조각 하나에서 갈라진 문단이 많아도 물어보기가 빠르다.
#[test]
fn many_new_paragraphs_from_one_fragment() {
    let orig = odt_body(&format!("{MIXED}<text:p>끝</text:p>"));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let mut t: Vec<String> = (0..3000).map(|n| format!("{n}번째로 새로 친 문단입니다.")).collect();
    t.insert(0, "앞 글 굵은".into());
    t.push(" 글 뒤 기울 끝".into());
    let refs: Vec<&str> = t.iter().map(String::as_str).collect();
    let edits = regroup(&ix[..1], &refs);
    let start = std::time::Instant::now();
    assert_eq!(odt::can_write(&map, &edits), Ok(()));
    println!("물어보기 {:?}", start.elapsed());
    let out = odt::save(&orig, &map, &edits).unwrap();
    t.push("끝".into());
    assert_eq!(texts(&OdtMap::parse(&out).unwrap()), t);
}

// ───────────────────────── 빈 새 문서 ─────────────────────────

#[test]
fn new_doc_is_deterministic_and_editable() {
    let orig = new_doc().unwrap();
    assert_eq!(orig, new_doc().unwrap());
    let mut z = zip::ZipArchive::new(Cursor::new(orig.as_slice())).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| String::from_utf8(z.by_index_raw(i).unwrap().name_raw().to_vec()).unwrap()).collect();
    assert_eq!(names, ["mimetype", "content.xml", "styles.xml", "meta.xml", "META-INF/manifest.xml"]);
    // 표준이 정한 자리: 파일 38바이트째부터 형식 글이 그대로 보인다.
    assert_eq!(&orig[30..38], b"mimetype");
    assert_eq!(&orig[38..38 + ODT_MIME.len()], ODT_MIME.as_bytes());
    let mut styles = String::new();
    z.by_name("styles.xml").unwrap().read_to_string(&mut styles).unwrap();
    for part in ["fo:page-width=\"210mm\"", "fo:page-height=\"297mm\"", "style:country-asian=\"KR\"", "함초롬바탕", "Heading_20_6", "List_20_1"] {
        assert!(styles.contains(part), "{part}");
    }

    let map = OdtMap::parse(&orig).unwrap();
    assert!(map.mimetype_first_stored);
    let ix = shown(&map);
    assert_eq!((ix.len(), texts(&map)), (1, vec![String::new()]));
    let f = map.frag(ix[0]).unwrap();
    assert!(f.editable && f.kind == FragKind::P);
    let p = |t: &str| format!("<text:p text:style-name=\"Standard\">{t}</text:p>");
    assert_eq!(saved_body(&orig, &map, &regroup(&ix, &["첫 문단", "", "셋째"])), p("첫 문단") + &p("") + &p("셋째"));
}
