//! LibreOffice와 워드에서 온 odt에 흔한 꼴: 쪽 자리 표시가 든 문단, 겉보기가 같고 이름이 다른 스타일(통째로 굵은 문단, 테두리를 두른 문단), 목록이나
//! 제목이 든 칸이 있는 표, 목록 항목의 가운데에 놓는 표와 그림. 고친 뒤 화면과 저장본이 같고, 되돌리면 받은 바이트인지 본다.
//! `cargo test -p bitgeul-core --all-features --test odt_office`

mod odt_kit;

use bitgeul_core::protocol::{BlockKind, CellStep, CharProps, EditCmd, ErrorCode, Placement, SaveState, TableRef, TextPos};
use bitgeul_core::testkit::png_bytes;
use odt_kit::{at, cell, h, lo_odt, p, style, table, Bench, Rng, THINGS};
use rhwp::model::control::Control;

fn ins(para: usize, offset: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn enter(para: usize, offset: usize) -> EditCmd {
    EditCmd::SplitParagraph { at: at(para, offset) }
}

fn kind(from: usize, to: usize, block: BlockKind) -> EditCmd {
    EditCmd::SetBlockKind { start: at(from, 0), end: at(to, 0), block }
}

fn grid(para: usize, offset: usize) -> EditCmd {
    EditCmd::TableCreate { at: at(para, offset), rows: 2, cols: 2 }
}

/// 그림 넣기.
fn pic(b: &Bench, para: usize, offset: usize) -> EditCmd {
    let name = b.m.put_picture_bytes(&b.id, png_bytes(40, 30)).unwrap().name;
    EditCmd::InsertPicture { at: at(para, offset), name, width: None, height: None, placement: Placement::Inline }
}

/// 스타일이 `style`인 문단의 수.
fn uses(body: &str, style: &str) -> usize {
    let text = &body[body.find("<office:text").unwrap()..];
    text.matches(&format!("<text:p text:style-name=\"{style}\"")).count()
}

/// 본문의 글만(글자를 감싼 태그를 뺀 것).
fn bare(body: &str) -> String {
    let text = &body[body.find("<office:text").unwrap()..];
    let mut out = String::new();
    for (i, part) in text.split('<').enumerate() {
        let (tag, rest) = if i == 0 { ("", part) } else { part.split_once('>').unwrap() };
        if !tag.contains("text:span") && i > 0 {
            out.push_str(&format!("<{tag}>"));
        }
        out.push_str(rest);
    }
    out
}

const SOFT: &str = "<text:soft-page-break/>";

/// LibreOffice는 쪽이 바뀌는 자리의 문단에 표시(`text:soft-page-break`)를 적어 둔다. 보이지 않는 표시일 뿐이라 이웃 문단처럼 고쳐지고, 고친 뒤에도
/// 그 자리에 남는다.
#[test]
fn a_page_mark_does_not_lock_its_paragraph() {
    let span = |s: &str| format!("<text:span text:style-name=\"T1\">{s}</text:span>");
    let autos = format!("{THINGS}{}", style("text", "T1", "", "", "fo:font-weight=\"bold\" style:font-weight-asian=\"bold\""));
    let forms = [
        format!("{SOFT}가나 다라"),
        format!("가나{SOFT} 다라"),
        format!("가나 {SOFT}다라"),
        format!("가나 다라{SOFT}"),
        format!("{SOFT}{}", span("가나 다라")),
        format!("{}{SOFT}{}", span("가나"), " 다라"),
        span(&format!("가{SOFT}나 다라")),
        span(&format!("{SOFT}가나 다라")),
        format!("가나 {SOFT} 다라"),
    ];
    let steps: [(&str, Vec<EditCmd>); 12] = [
        ("치기", vec![ins(1, 1, "ABC")]),
        ("맨 앞에 치기", vec![ins(1, 0, "앞 ")]),
        ("표시 자리에 치기", vec![ins(1, 2, "새")]),
        ("맨 끝에 치기", vec![ins(1, 5, " 끝")]),
        ("걸쳐 지우기", vec![EditCmd::DeleteRange { from: at(1, 1), to: at(1, 4) }]),
        ("모두 지우고 치기", vec![EditCmd::DeleteRange { from: at(1, 0), to: at(1, 5) }, ins(1, 0, "새 글")]),
        ("나누기", vec![enter(1, 2)]),
        ("맨 앞에서 나누기", vec![enter(1, 0)]),
        ("맨 끝에서 나누고 치기", vec![enter(1, 5), ins(2, 0, "새 글")]),
        ("앞과 합치기", vec![EditCmd::JoinWithPrevious { at: at(1, 0) }]),
        ("뒤와 합치고 나누기", vec![EditCmd::JoinWithPrevious { at: at(2, 0) }, enter(1, 5)]),
        ("굵게", vec![EditCmd::FormatChars { start: at(1, 1), end: at(1, 4), props: CharProps { bold: Some(true), ..CharProps::default() } }]),
    ];
    for form in &forms {
        for (name, cmds) in &steps {
            let what = format!("{form}: {name}");
            let b = Bench::new("글.odt", &lo_odt(&autos, &(p("Standard", "앞 글") + &p("Standard", form) + &p("Standard", "뒤 글"))));
            for c in cmds {
                b.run(c.clone());
                b.same(&what);
            }
            if !name.contains("모두") {
                assert_eq!(b.body().matches(SOFT).count(), 1, "{what}: {}", b.body());
            }
            b.back();
        }
    }
    // 글이 없는 문단도, 칸 안과 항목도 그렇다.
    let list = format!("<text:list text:style-name=\"L1\"><text:list-item>{}</text:list-item><text:list-item>{}</text:list-item></text:list>", p("Standard", "하나"), p("Standard", &format!("{SOFT}둘째")));
    let inside = table("T8", &["A3", "A5"], &[&[&p("Standard", "가"), &(p("Standard", "위") + SOFT + &p("Standard", &format!("{SOFT}아래")))]]);
    let b = Bench::new("글.odt", &lo_odt(&(autos.clone() + LIST), &(p("Standard", SOFT) + &list + &inside + &p("Standard", "끝"))));
    b.run(ins(0, 0, "빈 줄"));
    b.same("빈 문단에 치기");
    b.run(ins(2, 1, "새"));
    b.run(enter(2, 2));
    b.same("항목");
    b.run(EditCmd::InsertText { at: cell(4, 1, 1, 1), text: "새".into() });
    b.run(EditCmd::SplitParagraph { at: cell(4, 1, 1, 1) });
    b.same("칸 안");
    assert_eq!(b.body().matches(SOFT).count(), 4, "{}", b.body());
    b.back();
    // 여러 문단에 거는 목록 명령도 막히지 않는다.
    let b = Bench::new("글.odt", &lo_odt(THINGS, &(p("Standard", "하나") + &p("Standard", &format!("둘{SOFT}째")) + &p("Standard", "셋"))));
    for block in [BlockKind::Number, BlockKind::Bullet, BlockKind::Body] {
        b.run(kind(0, 2, block));
        b.same("모두 골라 목록");
    }
    b.back();
    // 안에 무엇이 든 이상한 표시는 그대로 잠근다.
    let b = Bench::new("글.odt", &lo_odt(THINGS, &(p("Standard", "앞") + &p("Standard", "가<text:soft-page-break>나</text:soft-page-break>다"))));
    assert_eq!(b.m.edit(&b.id, vec![ins(1, 0, "x")]).unwrap_err(), ErrorCode::PartLocked);
}

/// 번호 목록 스타일 하나(두 수준).
const LIST: &str = concat!(
    "<text:list-style style:name=\"L1\"><text:list-level-style-number text:level=\"1\" style:num-suffix=\".\" style:num-format=\"1\"><style:list-level-properties text:space-before=\"1cm\" text:min-label-width=\"0.6cm\"/></text:list-level-style-number>",
    "<text:list-level-style-number text:level=\"2\" style:num-suffix=\")\" style:num-format=\"a\"><style:list-level-properties text:space-before=\"2cm\" text:min-label-width=\"0.6cm\"/></text:list-level-style-number></text:list-style>",
);

/// 문단 모양은 같고 글자 모양만 다른 스타일들. 앞의 것이 문서의 첫 문단에 걸린다.
fn plain_twins() -> [(&'static str, String); 5] {
    let one = |text: &str| style("paragraph", "P1", "Standard", "", text);
    [
        ("굵게", one("fo:font-weight=\"bold\" style:font-weight-asian=\"bold\"")),
        ("기울임", one("fo:font-style=\"italic\" style:font-style-asian=\"italic\"")),
        ("16pt", one("fo:font-size=\"16pt\" style:font-size-asian=\"16pt\"")),
        ("색", one("fo:color=\"#cc0000\"")),
        ("글꼴", one("style:font-name-asian=\"Noto Sans CJK KR\" fo:background-color=\"#ffff00\"")),
    ]
}

/// 통째로 굵은(크거나 붉은) 문단의 끝이나 가운데, 그 뒤 보통 문단의 맨 앞에 그림과 표를 넣어도 저장되고, 이어서 친 글도 저장된다.
#[test]
fn a_picture_goes_after_a_paragraph_dressed_as_a_whole() {
    for (what, auto) in plain_twins() {
        let bytes = lo_odt(&(THINGS.to_owned() + &auto), &(p("P1", "소제목 글") + &p("Standard", "보통 글") + &p("Standard", "끝")));
        for (para, offset) in [(0, 5), (0, 3), (0, 0), (1, 0), (1, 2), (1, 4), (2, 0)] {
            for object in ["그림", "표"] {
                let name = format!("{what} {para},{offset} {object}");
                let b = Bench::new("글.odt", &bytes);
                b.run(if object == "그림" { pic(&b, para, offset) } else { grid(para, offset) });
                b.same(&name);
                let last = b.now(|e| odt_kit::lens(e).len()) - 1;
                b.run(ins(last, 1, " NEW"));
                b.same(&format!("{name} 뒤에 친 글"));
                assert!(bare(&b.body()).contains("끝 NEW"), "{name}: {}", b.body());
                b.back();
            }
        }
        // 굵은 문단 끝에서 Enter로 만든 빈 문단에 넣고, 앞 문단을 지워 합치기도 한다.
        let b = Bench::new("글.odt", &bytes);
        b.run(enter(0, 5));
        b.run(pic(&b, 1, 0));
        b.same(&format!("{what} Enter 뒤"));
        b.run(EditCmd::DeleteRange { from: at(0, 2), to: at(0, 5) });
        b.run(ins(2, 0, "더 "));
        b.same(&format!("{what} 앞을 지움"));
        b.back();
    }
}

fn row_at(para: u32, row: u16, below: bool) -> EditCmd {
    EditCmd::TableInsertRow { table: TableRef { section: 0, para, cell: vec![], control: 0 }, row, below }
}

fn col_at(para: u32, col: u16, right: bool) -> EditCmd {
    EditCmd::TableInsertCol { table: TableRef { section: 0, para, cell: vec![], control: 0 }, col, right }
}

/// 본문의 `para`번 문단에 있는 표의 빈 칸들.
fn blanks(b: &Bench, para: usize) -> Vec<TextPos> {
    let all = b.now(move |e| {
        let p = &e.core_for_test().document().sections[0].paragraphs[para];
        let t = p.controls.iter().find_map(|c| if let Control::Table(t) = c { Some(t) } else { None }).unwrap();
        t.cells.iter().map(|c| c.paragraphs.iter().all(|p| p.text.is_empty())).collect::<Vec<_>>()
    });
    (0..).zip(all).filter(|x| x.1).map(|(i, _)| TextPos { cell: vec![CellStep { control: 0, cell: i, para: 0 }], ..at(para, 0) }).collect()
}

/// 목록이나 제목이 든 칸의 곁에 줄과 칸을 넣어도 저장되고, 새 칸에 친 글은 문서의 글꼴이다(새 글꼴을 적지 않는다).
#[test]
fn rows_go_in_next_to_cells_with_lists_and_headings() {
    // 워드에서 온 문서처럼 바탕 스타일에 간격이 있고 칸의 문단은 간격이 없다.
    let autos = format!(
        "{THINGS}{LIST}{}{}{}",
        style("paragraph", "PT", "Text_20_body", "fo:margin-top=\"0in\" fo:margin-bottom=\"0in\" fo:line-height=\"100%\" fo:text-align=\"start\"", "fo:font-size=\"11pt\" style:font-size-asian=\"11pt\""),
        style("paragraph", "PL", "PT", "fo:margin-left=\"0.3in\"", ""),
        style("paragraph", "PC2", "Text_20_body", "fo:text-align=\"end\"", "fo:color=\"#0000cc\""),
    );
    let list = |n: usize| format!("<text:list text:style-name=\"L1\">{}</text:list>", format!("<text:list-item>{}</text:list-item>", p("PL", "항목")).repeat(n));
    let forms = [
        ("목록만", list(2)),
        ("목록 뒤 글", list(1) + &p("PC2", "뒤 글")),
        ("글 뒤 목록", p("PC2", "앞 글") + &list(1)),
        ("제목", h(2, "작은 제목")),
        ("제목과 글", h(2, "작은 제목") + &p("PC2", "글")),
    ];
    for (what, form) in &forms {
        for every in [false, true] {
            // `every`면 글이 든 칸이 하나도 없다.
            let text = |s: &str| if every { list(1) } else { p("PT", s) };
            let grid = table("T8", &["A3", "A5"], &[&[&text("구분"), &text("내용")], &[&text("준비"), form], &[&text("마무리"), &text("정리")]]);
            let bytes = lo_odt(&autos, &(p("Text_20_body", "앞") + &grid + &p("Text_20_body", "뒤")));
            for (k, cmd) in [row_at(1, 1, true), row_at(1, 1, false), row_at(1, 2, true), col_at(1, 1, true), col_at(1, 1, false), col_at(1, 0, true)].into_iter().enumerate() {
                let name = format!("{what} {every} {k}째");
                let b = Bench::new("글.odt", &bytes);
                b.run(cmd);
                b.same(&name);
                let new = blanks(&b, 1);
                assert_eq!(new.len(), if k < 3 { 2 } else { 3 }, "{name}");
                for at in new {
                    b.run(EditCmd::InsertText { at, text: "새 New 글".into() });
                }
                b.same(&format!("{name} 새 칸에 친 글"));
                let made = bare(&b.body());
                assert!(made.contains(">새 New 글</text:p>") && !b.body().contains("fo:font-family"), "{name}: {}", b.body());
                b.back();
            }
        }
    }
}

/// 첫 문단에만 테두리를 두른 문서. 테두리는 화면에 그리지 않으므로, 새로 생긴 문단이 말없이 두르면 안 된다.
fn boxed(body: &str) -> Vec<u8> {
    let autos = format!("{THINGS}{LIST}{}", style("paragraph", "PX", "Text_20_body", "fo:padding=\"0in\" fo:border=\"0.99pt solid #cc0000\"", ""));
    lo_odt(&autos, &(p("PX", "상자 글") + body))
}

#[test]
fn new_paragraphs_do_not_put_on_an_unseen_border() {
    let list = format!("<text:list text:style-name=\"L1\"><text:list-item>{}</text:list-item><text:list-item>{}</text:list-item></text:list>", p("Text_20_body", "하나"), p("Text_20_body", "둘"));
    let body = |s: &str| p("Text_20_body", s);
    let long = body("본문 하나") + &body("본문 둘") + &list + &body("끝");
    let near = list.clone() + &body("끝");
    let steps: [(&str, &str, Vec<EditCmd>); 9] = [
        ("본문 뒤 새 표", &long, vec![grid(2, 4)]),
        ("목록 뒤 새 표", &long, vec![grid(4, 1)]),
        ("항목을 본문으로", &long, vec![kind(3, 3, BlockKind::Body)]),
        ("항목 끝 Enter 두 번", &long, vec![enter(4, 1), enter(5, 0), ins(5, 0, "나온 글")]),
        ("새 항목", &long, vec![enter(3, 2), ins(4, 0, "새 항목")]),
        ("본문을 목록으로", &long, vec![kind(1, 2, BlockKind::Number)]),
        ("상자 바로 뒤 목록에서 나옴", &near, vec![kind(1, 1, BlockKind::Body)]),
        ("상자 바로 뒤 목록 뒤 새 표", &near, vec![grid(2, 1), ins(4, 0, "글")]),
        ("상자 바로 뒤 목록 모두 본문으로", &near, vec![kind(1, 2, BlockKind::Body)]),
    ];
    for (name, doc, cmds) in steps {
        let b = Bench::new("글.odt", &boxed(doc));
        for c in cmds {
            b.run(c);
            b.same(name);
            assert_eq!(uses(&b.body(), "PX"), 1, "{name}: {}", b.body());
        }
        b.back();
    }
    // 테두리를 두른 문단에서 나뉜 것은 LibreOffice에서처럼 그 테두리를 잇는다.
    let b = Bench::new("글.odt", &boxed(&long));
    b.run(enter(0, 2));
    b.same("상자를 나눔");
    assert_eq!(uses(&b.body(), "PX"), 2, "{}", b.body());
    b.back();
    // 맨 앞의 상자를 줄째 지우면 남은 글은 제 스타일이다.
    for doc in [long.clone(), body("본문")] {
        let b = Bench::new("글.odt", &boxed(&doc));
        b.run(EditCmd::DeleteRange { from: at(0, 0), to: at(1, 0) });
        b.same("상자를 줄째 지움");
        assert_eq!(uses(&b.body(), "PX"), 0, "{}", b.body());
        b.run(ins(0, 0, "새 "));
        b.same("남은 글에 친 글");
        assert_eq!(uses(&b.body(), "PX"), 0, "{}", b.body());
        b.back();
    }
}

/// 문단 모양이 서로 다른 스타일들: 가운데 맞춤, 테두리, 왼쪽 선, 바탕, 굵게.
fn unlike() -> String {
    let own = |name: &str, para: &str, text: &str| style("paragraph", name, "Standard", para, text);
    let line = "0.99pt solid #cc0000";
    [
        THINGS.to_owned(),
        LIST.to_owned(),
        own("PX", &format!("fo:padding=\"0in\" fo:border=\"{line}\""), ""),
        own("PL", &format!("fo:padding=\"0.05in\" fo:border-left=\"{line}\" fo:border-right=\"none\" fo:border-top=\"none\" fo:border-bottom=\"none\""), ""),
        own("PQ", &format!("fo:break-before=\"page\" fo:padding=\"0in\" fo:border=\"{line}\""), ""),
        own("PS", "fo:background-color=\"#dddddd\"", ""),
        style("paragraph", "HC", "Heading_20_1", "fo:text-align=\"center\"", ""),
        own("PF", "", "fo:font-weight=\"bold\" style:font-weight-asian=\"bold\""),
    ]
    .concat()
}

fn cut(from: (usize, usize), to: (usize, usize)) -> EditCmd {
    EditCmd::DeleteRange { from: at(from.0, from.1), to: at(to.0, to.1) }
}

/// 첫 줄(제목)을 지우고 그 자리의 글을 새로 써도 저장되고, 새 글은 남은 줄의 모양이다. 그 뒤에 다른 곳에 친 글도 저장된다.
#[test]
fn the_first_line_is_rewritten_after_the_title_is_gone() {
    let second = "다음과 같이 알립니다.";
    let n = second.chars().count();
    let fresh = "아주 다르게 새로 적은 긴 첫 줄입니다";
    for title in ["PC", "PX", "PL", "PS", "PF", "Title", "Text_20_body"] {
        let doc = lo_odt(&unlike(), &(p(title, "업무 협조 요청") + &p("Standard", second) + &p("Standard", "셋째 줄") + &p("Standard", "끝 줄")));
        let ways: [(&str, Vec<Vec<EditCmd>>); 4] = [
            ("줄째 지우고 새로 씀", vec![vec![cut((0, 0), (1, 0))], vec![cut((0, 0), (0, n)), ins(0, 0, fresh)]]),
            ("비우고 끌어올린 뒤 새로 씀", vec![vec![cut((0, 0), (0, 8))], vec![EditCmd::JoinWithPrevious { at: at(1, 0) }], vec![cut((0, 0), (0, n))], vec![ins(0, 0, fresh)]]),
            ("다음 줄의 앞쪽까지 지우고 새로 씀", vec![vec![cut((0, 0), (1, n - 3)), ins(0, 0, fresh)]]),
            ("두 줄을 골라 새로 씀", vec![vec![cut((0, 0), (2, 0)), ins(0, 0, fresh)]]),
        ];
        for (name, steps) in ways {
            let what = format!("{title} {name}");
            let b = Bench::new("글.odt", &doc);
            for cmds in steps {
                b.m.edit(&b.id, cmds).unwrap();
                b.same(&what);
            }
            let last = b.now(|e| e.core_for_test().document().sections[0].paragraphs.len()) - 1;
            b.run(ins(last, 0, "그 뒤에 친 글 "));
            b.same(&what);
            let body = b.body();
            assert!(body.contains(fresh) && body.contains("그 뒤에 친 글") && uses(&body, title) == 0, "{what}: {body}");
            b.back();
        }
    }
}

/// 문서의 맨 앞부터 다음 제목까지 지우면 그 제목이 제 모양으로 맨 앞에 온다. 같은 수준의 다른 제목이 사이에 있어도 그렇고, 그 뒤에 새로 쓴 제목도 저장된다.
#[test]
fn a_heading_comes_up_in_its_own_look() {
    let other = |s: &str| h(1, s).replace("Heading_20_1", "HC");
    for (name, doc, q) in [
        ("바로 다음", p("PC", "업무 협조 요청") + &other("둘째 제목"), 1),
        ("다른 제목을 건너", p("PC", "업무 협조 요청") + &h(1, "첫 제목") + &other("둘째 제목"), 2),
        ("제목에서 제목으로", h(1, "첫 제목") + &p("Standard", "글") + &other("둘째 제목"), 2),
        ("빈 줄에서", p("PC", "") + &h(1, "첫 제목") + &other("둘째 제목"), 2),
    ] {
        let b = Bench::new("글.odt", &lo_odt(&unlike(), &(doc + &p("Standard", "본문") + &h(1, "끝 제목"))));
        b.run(cut((0, 0), (q, 0)));
        b.same(name);
        assert!(b.body().contains(&other("둘째 제목")), "{name}: {}", b.body());
        b.run(cut((0, 0), (0, 5)));
        b.same(name);
        b.run(ins(0, 0, "아주 다르게 새로 적은 제목"));
        b.same(name);
        b.run(ins(1, 0, "뒤 "));
        b.same(name);
        b.back();
    }
}

/// 제목 바로 아래 줄을 문서의 맨 앞으로 옮겨도, 제목을 나눈 사이에 그 줄의 글자를 쳐도 제목은 제목으로 남는다. 뒤에 제목을 고쳐도 그렇다.
#[test]
fn the_title_stays_when_the_next_line_moves_above_it() {
    let title = "운영 계획";
    for (style, level) in [("Heading_20_1", 1), ("HC", 1), ("Heading_20_2", 2)] {
        let own = |t: &str| format!("<text:h text:style-name=\"{style}\" text:outline-level=\"{level}\">{t}</text:h>");
        for line in ["아래와 같이 여름 배움터를 운영합니다.", "글"] {
            let doc = lo_odt(&unlike(), &(own(title) + &p("PC", line) + &p("Standard", "셋째 줄") + &h(1, "뒤 제목") + &p("Standard", "끝 줄")));
            let paste = |k: usize| vec![enter(k, 0), ins(k, 0, line)];
            let typed = || std::iter::once(vec![enter(0, 0)]).chain(line.chars().enumerate().map(|(i, c)| vec![ins(0, i, &c.to_string())])).collect::<Vec<_>>();
            let away = || vec![cut((1, 0), (2, 0))];
            let ways: [(&str, Vec<Vec<EditCmd>>, usize); 5] = [
                ("잘라 붙임", vec![away(), paste(0)], 1),
                ("복사해 붙이고 원래 줄을 지움", vec![paste(0), vec![cut((2, 0), (3, 0))]], 1),
                ("줄을 지우고 맨 앞에서 침", std::iter::once(away()).chain(typed()).collect(), 1),
                ("두 줄을 옮김", vec![vec![cut((1, 0), (3, 0))], vec![enter(0, 0), ins(0, 0, line), enter(0, line.chars().count()), ins(1, 0, "셋째 줄")]], 2),
                ("빈 줄을 두고 옮김", vec![away(), vec![enter(0, 0)], vec![enter(0, 0), ins(1, 0, line)]], 2),
            ];
            for (name, steps, at) in ways {
                let what = format!("{style} {line} {name}");
                let b = Bench::new("글.odt", &doc);
                for cmds in steps {
                    b.m.edit(&b.id, cmds).unwrap();
                }
                b.same(&what);
                assert!(b.body().contains(&own(title)), "{what}: {}", b.body());
                for (offset, put, want) in [(5, " 안", "운영 계획 안"), (0, "2026 ", "2026 운영 계획 안")] {
                    b.run(ins(at, offset, put));
                    b.same(&what);
                    assert!(b.body().contains(&own(want)), "{what}: {}", b.body());
                }
                // 모두 새로 써도 제목이다.
                b.m.edit(&b.id, vec![cut((at, 0), (at, 12)), ins(at, 0, "아래의 새 이름")]).unwrap();
                b.same(&what);
                assert!(b.body().contains(&own("아래의 새 이름")), "{what}: {}", b.body());
                b.back();
            }
            // 나눈 제목의 사이.
            let b = Bench::new("글.odt", &doc);
            for cmds in [away(), vec![enter(0, 3)], vec![enter(0, 3)], vec![ins(1, 0, line)]] {
                b.m.edit(&b.id, cmds).unwrap();
                b.same(style);
            }
            assert!(b.body().contains(&own("계획")), "{style} {line}: {}", b.body());
            b.back();
            // 그림이나 표가 가운데에 든 제목의 앞쪽에 지운 줄이 든 두 줄을 붙인다.
            for what in ["그림", "표"] {
                let b = Bench::new("글.odt", &doc);
                b.m.edit(&b.id, away()).unwrap();
                b.run(if what == "표" { grid(0, 1) } else { pic(&b, 0, 1) });
                b.m.edit(&b.id, vec![ins(0, 1, "하나"), enter(0, 3), ins(1, 0, line)]).unwrap();
                b.same(what);
                assert!(b.body().contains(&own("영 계획")), "{style} {line} {what}: {}", b.body());
                b.back();
            }
        }
    }
}

/// 글이 서로 다른 문단들을 옮기고(잘라 붙이기), 지우고, 합치고, 나누고, 새로 쓰는 일을 마구 섞어도 손대지 않은 문단은 저장본에서 받은 꼴(태그와
/// 스타일) 그대로다. `MOVE_ROUNDS`(판 수)와 `MOVE_SEED`(첫 씨앗)를 줄 수 있다.
#[test]
fn untouched_paragraphs_keep_their_own_styles() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, rounds) = (env("MOVE_SEED", 1), env("MOVE_ROUNDS", 25));
    let words = ["운영 계획", "아래와 같이 여름 배움터를 운영합니다.", "가", "글", "Notice", "계획", "가운데 놓인 글"];
    let styles = ["Standard", "Standard", "Text_20_body", "PC", "PX", "PS", "PF", "PB"];
    let mut done = 0;
    for seed in from..from + rounds {
        let mut rng = Rng(0x51_7cc1 ^ (seed * 6_151));
        // 손대지 않은 문단의 (글, 받은 꼴).
        let mut own: Vec<(String, String)> = Vec::new();
        for i in 0..3 + rng.below(5) {
            let text = match rng.below(3) {
                0 => format!("{}{i}", words[rng.below(words.len())]),
                1 => format!("{i}{}", words[rng.below(words.len())]),
                _ => format!("{} {i} {}", words[rng.below(words.len())], words[rng.below(words.len())]),
            };
            let one = match rng.below(if i == 0 { 5 } else { 12 }) {
                0 | 1 => h(1, &text),
                2 => h(1, &text).replace("Heading_20_1", "HC"),
                3 => h(2, &text),
                // 새 쪽에서 시작하는 첫 문단은 문서의 쪽 모양을 정하므로 자리를 떠나지 않는다(기술문서의 한계).
                _ => p(styles[rng.below(styles.len() - usize::from(i == 0))], &text),
            };
            own.push((text, one));
        }
        let body: String = own.iter().map(|o| o.1.as_str()).collect();
        let b = Bench::new("글.odt", &lo_odt(&unlike(), &body));
        let mut log = vec![body];
        let mut past = Vec::new();
        for _ in 0..9 {
            let texts = b.now(|e| e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.clone()).collect::<Vec<_>>());
            let len = |k: usize| texts[k].chars().count();
            let n = texts.len();
            let k = if rng.below(2) == 0 { 0 } else { rng.below(n) };
            let (o, new) = (rng.below(len(k) + 1), ["새", "아주 다르게 새로 적은 긴 줄입니다", "계획"][rng.below(3)]);
            // (묶음들, 손댄 문단들)
            let (steps, hit): (Vec<Vec<EditCmd>>, Vec<usize>) = match rng.below(12) {
                0..=4 if n > 2 => {
                    // 줄 하나를 잘라 다른 줄의 앞에 붙이거나, 거기서 Enter를 치고 한 글자씩 친다.
                    let s = if rng.below(2) == 0 { (k + 1).min(n - 2) } else { rng.below(n - 1) };
                    let to = if rng.below(2) == 0 { 0 } else { rng.below(n - 1) };
                    let line = texts[s].clone();
                    let gone = vec![cut((s, 0), (s + 1, 0))];
                    if rng.below(3) == 0 {
                        let keys = line.chars().enumerate().map(|(i, c)| vec![ins(to, i, &c.to_string())]);
                        ([gone, vec![enter(to, 0)]].into_iter().chain(keys).collect(), vec![s])
                    } else {
                        (vec![gone, vec![enter(to, 0), ins(to, 0, &line)]], vec![s])
                    }
                }
                5 if k + 1 < n => (vec![vec![cut((k, 0), (k + 1, 0))]], vec![k]),
                6 => (vec![vec![cut((k, 0), (k, len(k))), ins(k, 0, new)]], vec![k]),
                7 if k + 1 < n => (vec![vec![EditCmd::JoinWithPrevious { at: at(k + 1, 0) }]], vec![k, k + 1]),
                8 | 9 => (vec![vec![enter(k, o)]], if o == 0 || o == len(k) { vec![] } else { vec![k] }),
                10 if !past.is_empty() => {
                    b.m.undo(&b.id).unwrap();
                    own = past.pop().unwrap();
                    log.push("되돌림".into());
                    (Vec::new(), Vec::new())
                }
                _ => (vec![vec![ins(k, o, new)]], vec![k]),
            };
            for cmds in steps {
                b.m.edit(&b.id, cmds.clone()).unwrap_or_else(|e| panic!("씨앗 {seed} {e:?}: {cmds:?}\n{}", log.join("\n")));
                past.push(own.clone());
                own.retain(|(t, _)| !hit.iter().any(|k| texts[*k] == *t));
                // 새 쪽에서 시작하던 문단이 문서의 맨 앞에 오면 쪽을 나눌 데가 없어 앞 문단의 모양이 된다(기술문서의 한계).
                let front = b.now(|e| e.core_for_test().document().sections[0].paragraphs[0].text.clone());
                own.retain(|(t, one)| *t != front || !one.contains("\"PB\""));
                log.push(format!("{cmds:?}"));
                done += 1;
            }
            let what = format!("씨앗 {seed}\n{}", log.join("\n"));
            b.same(&what);
            for (_, one) in &own {
                assert!(b.body().contains(one), "{what}\n손대지 않은 문단이 바뀜: {one}\n{}", b.body().split_once("<office:text").unwrap().1);
            }
        }
        b.back();
    }
    assert!(done > rounds * 5, "고친 것이 적다: {done}");
}

/// 모양이 다른 이웃 문단을 지우고, 합치고, 나누고, 새로 쓰는 일을 마구 섞어도 늘 저장되고, 다시 연 글과 모양이 화면과 같고, 모두 되돌리면 받은
/// 바이트다. `MIX_ROUNDS`(판 수)와 `MIX_SEED`(첫 씨앗)를 줄 수 있다.
#[test]
fn unlike_neighbors_are_cut_joined_and_rewritten() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, rounds) = (env("MIX_SEED", 1), env("MIX_ROUNDS", 25));
    let words = ["업무 협조 요청", "다음과 같이 알립니다.", "가", "셋째 줄의 글", "Notice 2026", "붙임 자료를 봅니다", ""];
    let styles = ["Standard", "Standard", "Text_20_body", "PC", "PX", "PL", "PS", "PF", "Title", "PB"];
    let mut done = 0;
    for seed in from..from + rounds {
        let mut rng = Rng(0x9e37_79b9 ^ (seed * 7_919));
        let mut body = String::new();
        for i in 0..3 + rng.below(5) {
            let word = format!("{}{}", words[rng.below(words.len())], ["", " 이어지는 글"][rng.below(2)]);
            let one = p(styles[rng.below(styles.len())], &word);
            body += &match rng.below(12) {
                0 => h(1, &word),
                3 => h(1, &word).replace("Heading_20_1", "HC"),
                1 => format!("<text:list text:style-name=\"L1\"><text:list-item>{one}</text:list-item></text:list>"),
                2 if i > 0 => table("T8", &["A3"], &[&[&one]]),
                _ => one,
            };
        }
        let b = Bench::new("글.odt", &lo_odt(&unlike(), &body));
        let mut log = vec![body];
        for _ in 0..10 {
            let len = b.now(|e| e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect::<Vec<_>>());
            // 문서의 맨 앞을 자주 고른다.
            let k = if rng.below(2) == 0 { 0 } else { rng.below(len.len()) };
            let q = (k + 1).min(len.len() - 1);
            let (o, r) = (rng.below(len[k] + 1), rng.below(len[q] + 1));
            let new = ["새", "아주 다르게 새로 적은 긴 줄입니다", "New line 7"][rng.below(3)];
            let cmds = match rng.below(12) {
                0 | 1 if q > k => vec![cut((k, 0), (q, 0))],
                2 | 3 => vec![cut((k, 0), (k, len[k])), ins(k, 0, new)],
                4 if q > k => vec![cut((k, 0), (q, r)), ins(k, 0, new)],
                5 if q > k => vec![cut((k, o), (q, r))],
                6 if q > k => vec![EditCmd::JoinWithPrevious { at: at(q, 0) }],
                7 => vec![enter(k, o)],
                8 => vec![cut((k, 0), (k, len[k]))],
                9 => vec![grid(k, o)],
                10 => {
                    log.push("되돌림".into());
                    b.m.undo(&b.id).unwrap();
                    Vec::new()
                }
                _ => vec![ins(k, o, new)],
            };
            if !cmds.is_empty() {
                match b.m.edit(&b.id, cmds.clone()) {
                    Ok(_) => done += 1,
                    // 표에 닿은 고침만 거절한다.
                    Err(ErrorCode::PartLocked) => continue,
                    Err(e) => panic!("씨앗 {seed} {e:?}: {cmds:?}\n{}", log.join("\n")),
                }
                log.push(format!("{cmds:?}"));
            }
            let saved = b.m.save_now(&b.id).unwrap();
            assert_eq!(saved, SaveState::Saved, "씨앗 {seed}\n{}", log.join("\n"));
            b.same(&format!("씨앗 {seed}\n{}", log.join("\n")));
        }
        b.back();
    }
    assert!(done as u64 > rounds * 4, "고친 것이 적다: {done}");
}

/// 테두리를 두른 문단의 곁이나 가운데에 표나 그림을 놓아도 새 칸, 표 아래의 빈 문단, 그림의 문단은 테두리를 두르지 않는다: 화면에 그리지 않는 상자가
/// 다른 편집기에서만 보인다. 원래 두르던 글은 그대로다. 빈 줄만 두른 테두리(구분선)는 표 위에 남는다.
#[test]
fn tables_and_pictures_beside_a_box_do_not_put_it_on() {
    let body = |s: &str| p("Text_20_body", s);
    let item = |style: &str, s: &str| format!("<text:list text:style-name=\"L1\"><text:list-item>{}</text:list-item></text:list>", p(style, s));
    let after = body("본문 하나") + &body("본문 둘");
    // 이름, 본문, 자리, 그 뒤의 상자 수.
    let docs: [(&str, String, (usize, usize), usize); 14] = [
        ("상자의 끝", p("PX", "상자 글") + &after, (0, 4), 1),
        ("상자의 앞", p("PX", "상자 글") + &after, (0, 0), 1),
        ("상자의 가운데", p("PX", "상자 글") + &after, (0, 2), 2),
        ("상자 다음 글의 앞", p("PX", "상자 글") + &after, (1, 0), 1),
        ("상자 다음 글의 가운데", p("PX", "상자 글") + &after, (1, 2), 1),
        ("상자 다음 빈 줄", p("PX", "상자 글") + &body("") + &after, (1, 0), 1),
        ("상자 다음 항목의 앞", p("PX", "상자 글") + &item("Text_20_body", "항목") + &after, (1, 0), 1),
        ("뒤의 상자", body("글") + &p("PX", "상자 글"), (1, 4), 1),
        ("상자뿐인 앞과 먼 본문", p("PX", "하나") + &p("PX", "둘") + &p("PX", "셋") + &body("본문"), (1, 1), 3),
        ("빈 상자", body("글") + &p("PX", "") + &after, (1, 0), 1),
        ("상자 항목의 앞", body("글") + &item("PX", "항목") + &after, (1, 0), 1),
        ("상자 항목의 끝", body("글") + &item("PX", "항목") + &after, (1, 2), 1),
        ("새 쪽의 상자", body("글") + &p("PQ", "상자") + &p("PX", "글") + &after, (1, 2), 1),
        ("맨 앞의 빈 상자", p("PX", "") + &after, (0, 0), 1),
    ];
    for (name, doc, (para, offset), want) in docs {
        for what in ["표", "그림"] {
            let b = Bench::new("글.odt", &lo_odt(&unlike(), &doc));
            b.run(if what == "표" { grid(para, offset) } else { pic(&b, para, offset) });
            let what = format!("{name} {what}");
            b.same(&what);
            assert_eq!(uses(&b.body(), "PX"), want, "{what}: {}", b.body());
            assert_eq!(uses(&b.body(), "PQ"), usize::from(name == "새 쪽의 상자"), "{what}: {}", b.body());
            assert!(!b.body().split("<table:table ").skip(1).any(|t| t.split("</table:table>").next().unwrap().contains("\"PX\"")), "{what}: {}", b.body());
            b.back();
        }
    }
}

/// 본문이 모두 테두리를 둘렀으면 새 본문도 그렇다: 다른 본보기가 없다.
#[test]
fn a_document_of_boxes_makes_boxes() {
    let b = Bench::new("글.odt", &boxed(&p("PX", "둘")));
    b.run(grid(1, 1));
    b.same("새 표");
    b.back();
}

/// 목록 항목의 처음과 가운데에도 표와 그림이 들어간다: 항목이 나뉘고 그 사이에 놓인다. 번호는 화면과 저장본이 같다.
#[test]
fn tables_and_pictures_go_into_the_middle_of_an_item() {
    let item = |s: &str| format!("<text:list-item>{}</text:list-item>", p("Standard", s));
    let deep = format!("<text:list-item>{}<text:list>{}{}</text:list></text:list-item>", p("Standard", "둘째 항목"), item("안쪽 하나"), item("안쪽 둘"));
    let lists = [
        format!("<text:list text:style-name=\"L1\">{}{}{}</text:list>", item("첫째 항목"), item("둘째 항목"), item("셋째 항목")),
        format!("<text:list text:style-name=\"L1\">{}{deep}{}</text:list>", item("첫째 항목"), item("셋째 항목")),
    ];
    for (n, list) in lists.iter().enumerate() {
        for front in [true, false] {
            let from = usize::from(front);
            let body = if front { p("Standard", "앞") } else { String::new() } + list + &p("Standard", "뒤");
            let bytes = lo_odt(&(THINGS.to_owned() + LIST), &body);
            let items = if n == 0 { 3 } else { 5 };
            for para in from..from + items {
                for offset in [0, 2, 4] {
                    for object in ["그림", "표"] {
                        let name = format!("{n} {front} {para},{offset} {object}");
                        let b = Bench::new("글.odt", &bytes);
                        let was = b.now(|e| odt_kit::lens(e)[..].iter().sum::<usize>());
                        b.run(if object == "그림" { pic(&b, para, offset) } else { grid(para, offset) });
                        b.same(&name);
                        assert_eq!(b.now(|e| odt_kit::lens(e)[..].iter().sum::<usize>()), was, "{name}");
                        let last = b.now(|e| odt_kit::lens(e).len()) - 1;
                        b.run(ins(last, 0, "더 "));
                        b.same(&format!("{name} 뒤에 친 글"));
                        b.back();
                    }
                }
            }
        }
    }
    // Enter로 새로 만든 항목도 그렇다.
    let b = Bench::new("글.odt", &lo_odt(&(THINGS.to_owned() + LIST), &(lists[0].clone() + &p("Standard", "뒤"))));
    b.run(enter(1, 5));
    b.run(ins(2, 0, "새 항목"));
    b.run(grid(2, 0));
    b.same("새 항목의 맨 앞");
    b.run(pic(&b, 4, 1));
    b.same("새 항목의 가운데");
    b.back();
    assert_eq!(b.m.save_now(&b.id).unwrap(), SaveState::Saved);
}

/// 쪽의 맨 위에 놓인 표의 칸에 글을 치거나 문단을 나눠도, 표 뒤의 글은 다시 연 화면과 같은 자리에 있다. 빈 줄에 새로 넣은 표와 받은 표 모두 그렇다.
#[test]
fn text_under_a_table_at_the_top_of_a_page_stays() {
    let fill = |n: usize| (0..n).map(|i| p("Standard", &format!("{i}째 줄"))).collect::<String>();
    let inside = |para: usize, c: usize, q: usize, o: usize, text: &str| EditCmd::InsertText { at: cell(para, c, q, o), text: text.into() };
    let host = |b: &Bench| b.now(|e| e.core_for_test().document().sections[0].paragraphs.iter().position(|p| p.controls.iter().any(|c| matches!(c, Control::Table(_)))).unwrap());
    let mut tops = [0; 3];
    for n in 31..36 {
        let row: &[&str] = &[&p("Standard", "가"), &p("Standard", "나")];
        let received = table("T8", &["A3", "A5"], &[row]);
        for (i, body) in [p("Standard", ""), p("Standard", ""), received].iter().enumerate() {
            let b = Bench::new("글.odt", &lo_odt(THINGS, &(fill(n) + body + &p("Standard", "끝글"))));
            if i < 2 {
                b.run(EditCmd::TableCreate { at: at(n, 0), rows: 1 + i as u16, cols: 2 });
            }
            b.same(&format!("{n}줄 뒤의 표 {i}"));
            let k = host(&b);
            for cmd in [inside(k, 0, 0, 0, "새"), EditCmd::SplitParagraph { at: cell(k, 0, 0, 1) }, inside(k, 0, 1, 0, "둘째"), inside(k, 1, 0, 0, &"긴 글을 친다 ".repeat(12))] {
                b.run(cmd.clone());
                b.same(&format!("{n}줄 뒤의 표 {i}: {cmd:?}"));
                tops[i] += usize::from(b.now(|e| e.core_for_test().dump_page_items(Some(1)).lines().nth(4).is_some_and(|l| l.contains(" Table "))));
            }
            b.back();
        }
    }
    assert!(tops.iter().all(|n| *n > 0), "쪽의 맨 위에 놓인 표가 없다 {tops:?}");
}

/// 새 쪽의 맨 위에서 그림을 놓은 뒤의 글은 다시 연 화면과 같은 자리에 있다. 문단 간격이 있는 목록에서 그렇다.
#[test]
fn text_under_a_picture_at_the_top_of_a_page_stays() {
    let gap = |more: &str| format!("<style:paragraph-properties fo:margin-top=\"0.1cm\" fo:margin-bottom=\"0.1cm\"{more}/>");
    let dress = |name: &str, more: &str| format!("<style:style style:name=\"{name}\" style:family=\"paragraph\" style:parent-style-name=\"Standard\">{}</style:style>", gap(more));
    let autos = [THINGS, LIST, &dress("G", ""), &dress("GP", " fo:break-before=\"page\"")].concat();
    let list = format!("<text:list text:style-name=\"L1\"><text:list-item>{}</text:list-item><text:list-item>{}</text:list-item></text:list>", p("GP", "항목 하나"), p("G", "항목 둘"));
    let b = Bench::new("글.odt", &lo_odt(&autos, &(table("T8", &["A3"], &[&[&p("Standard", "가")]]) + &list + &p("Standard", "끝"))));
    // 항목의 끝에서 Enter를 치고 그 빈 항목에 그림을 놓는다.
    for cmd in [enter(1, 5), pic(&b, 2, 0), ins(1, 1, "새"), ins(2, 0, "그림 위"), enter(2, 2), ins(3, 1, "가"), ins(5, 2, "글"), EditCmd::DeleteRange { from: at(2, 0), to: at(3, 3) }, ins(2, 0, "위"), ins(1, 1, "글")] {
        b.run(cmd.clone());
        b.same(&format!("{cmd:?}"));
    }
    b.back();
}

/// 여러 쪽에 걸친 표에 줄과 칸을 넣고 빼도, 쪽을 넘긴 줄의 글이 다시 연 화면과 같은 자리에 있다. 줄 사이의 쪽 자리 표시는 그대로 남는다.
#[test]
fn rows_go_into_a_table_across_pages() {
    let long: String = (0..45).map(|i| format!("낱말{i} ")).collect();
    let rows: Vec<[String; 2]> = (0..20).map(|i| [p("Standard", &format!("칸 {i}")), p("Standard", &format!("{long}{i}"))]).collect();
    let rows: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    // HTML에서 온 표처럼 좁은 칸이 있고, 칸의 글이 세로로 가운데에 있다.
    let column = |name: &str, width: &str| format!("<style:style style:name=\"{name}\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{width}\"/></style:style>");
    let middle = "<style:style style:name=\"CM\" style:family=\"table-cell\"><style:table-cell-properties style:vertical-align=\"middle\" fo:padding=\"0.05cm\"/></style:style>";
    let autos = [THINGS, middle, &column("N1", "0.75cm"), &column("W1", "15cm")].concat();
    let table = table("T8", &["N1", "W1"], &rows).replace("table:style-name=\"C\"", "table:style-name=\"CM\"");
    let table = table.replacen("</table:table-row><table:table-row>", &format!("</table:table-row>{SOFT}<table:table-row>"), 9);
    let b = Bench::new("글.odt", &lo_odt(&autos, &(p("Standard", "앞") + &table + &p("Standard", "뒤"))));
    let table = TableRef { section: 0, para: 1, cell: vec![], control: 0 };
    let cmds = [row_at(1, 3, true), EditCmd::TableDeleteRows { table: table.clone(), top: 12, bottom: 12 }, col_at(1, 1, true), EditCmd::TableDeleteCols { table, left: 0, right: 0 }];
    for cmd in cmds {
        b.run(cmd.clone());
        b.same(&format!("{cmd:?}"));
    }
    assert_eq!(b.body().matches(SOFT).count(), 9);
    b.back();
}
