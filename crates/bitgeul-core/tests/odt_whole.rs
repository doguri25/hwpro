//! odt: 화면의 문서와 저장본을 새로 연 문서를 통째로 견준다(글자와 문단의 모양, 쪽, 표, 그림). 바탕은 LibreOffice의 기본값처럼 영문과 한글의
//! 크기가 다르고 바탕 스타일이 굵기를 말하지 않는 문서다.
//! `cargo test -p bitgeul-core --all-features --test odt_whole`

mod odt_kit;

use bitgeul_core::protocol::{CharProps, DocFormat, EditCmd, Placement, TableRef};
use bitgeul_core::testkit::png_bytes;
use odt_kit::{at, cell, h, lo_odt, p, style, table, unlined, Bench, THINGS};

fn ins(para: usize, offset: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn split(para: usize, offset: usize) -> EditCmd {
    EditCmd::SplitParagraph { at: at(para, offset) }
}

fn join(para: usize) -> EditCmd {
    EditCmd::JoinWithPrevious { at: at(para, 0) }
}

fn cut(from: (usize, usize), to: (usize, usize)) -> EditCmd {
    EditCmd::DeleteRange { from: at(from.0, from.1), to: at(to.0, to.1) }
}

fn ink(para: usize, from: usize, to: usize, props: CharProps) -> EditCmd {
    ink_to((para, from), (para, to), props)
}

fn ink_to(from: (usize, usize), to: (usize, usize), props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start: at(from.0, from.1), end: at(to.0, to.1), props }
}

fn red() -> CharProps {
    CharProps { color: Some("#ff0000".into()), ..CharProps::default() }
}

/// 고침마다 저장본과 견주고, 끝에 모두 되돌려 받은 바이트와 견준다. 저장된 본문을 준다.
#[track_caller]
fn play(what: &str, bytes: &[u8], cmds: Vec<EditCmd>) -> String {
    let b = Bench::new("글.odt", bytes);
    b.same(&format!("{what}: 받은 그대로"));
    for (i, cmd) in cmds.into_iter().enumerate() {
        b.run(cmd);
        b.same(&format!("{what} {i}"));
    }
    let body = b.body();
    b.back();
    body
}

/// 줄의 높이와 자리까지 저장본을 새로 연 것과 같다: 문단의 모양이 바뀐 뒤에 옛 모양으로 잰 줄이나, 지운 글자의 모양이 남지 않는다.
#[test]
fn heights_follow_the_saved_file() {
    let autos = THINGS.to_owned() + &style("paragraph", "P1", "Standard", "fo:text-align=\"center\" fo:margin-top=\"0.5cm\" fo:margin-bottom=\"0.4cm\" fo:line-height=\"180%\"", "") + &style("text", "T1", "", "", "fo:font-size=\"30pt\" style:font-size-asian=\"30pt\"");
    let big = |t: &str| format!("<text:span text:style-name=\"T1\">{t}</text:span>");
    let doc = |body: &str| lo_odt(&autos, &(p("Standard", "앞 글") + body + &p("Standard", "뒤 글") + &p("Standard", "끝")));
    let grid = |rows: u16| EditCmd::TableCreate { at: at(1, 2), rows, cols: 2 };
    play("가운데 문단에 새 표", &doc(&p("P1", "가운데 문단")), vec![grid(2), split(3, 0), ins(3, 0, "표 뒤 after")]);
    let empty = doc(&p("P1", ""));
    play("빈 문단에 새 표를 놓았다 지우기", &empty, vec![EditCmd::TableCreate { at: at(1, 0), rows: 1, cols: 1 }, EditCmd::TableDelete { table: TableRef { section: 0, para: 1, cell: vec![], control: 0 } }, ins(1, 0, "글")]);
    play("큰 글 끝 지우기", &doc(&p("Standard", &format!("작은 글 {}", big("큰 Big")))), vec![cut((1, 5), (1, 10)), ins(1, 5, "x")]);
    play("영문 끝 지우기", &doc(&p("Standard", "한글 English")), vec![cut((1, 2), (1, 10))]);
    play("제목 뒤 엔터", &doc(&(h(1, "제목 One") + &p("Standard", ""))), vec![split(1, 6), split(2, 0), ins(2, 0, "글"), split(1, 0)]);
    play("줄바꿈", &doc(&p("Standard", "한글 문단")), vec![ins(1, 0, "\n"), ins(1, 1, "\n"), ins(1, 2, "A"), split(1, 3), ins(2, 0, "\n")]);
}

/// 새 쪽에서 시작하는 문단에 놓은 새 표의 칸도 그 문단의 글자 모양이고, 저장된다.
#[test]
fn a_table_in_a_paragraph_on_a_new_page_is_saved() {
    let autos = style("paragraph", "PN", "Standard", "fo:break-before=\"page\" fo:text-align=\"center\"", "fo:font-size=\"14pt\" style:font-size-asian=\"14pt\"");
    for (text, offset) in [("", 0), ("새 쪽 page", 0), ("새 쪽 page", 3)] {
        let doc = lo_odt(&autos, &(p("Standard", "앞 글") + &p("PN", text) + &p("Standard", "뒤 글")));
        let grid = EditCmd::TableCreate { at: at(1, offset), rows: 2, cols: 2 };
        let body = play(&format!("{text} {offset}"), &doc, vec![grid, ins(0, 0, "가")]);
        assert!(body.contains("style-name=\"PN\""), "쪽 나눔이 사라졌다: {body}");
    }
    // 받은 표의 칸에 그런 문단이 있을 때 더한 줄과 칸.
    let doc = lo_odt(&(autos + THINGS), &(p("Standard", "앞 글") + &table("T8", &["A3", "A5"], &[&[&p("PN", "가 a"), &p("PN", "")]]) + &p("Standard", "뒤 글")));
    let grid = || TableRef { section: 0, para: 1, cell: vec![], control: 0 };
    play("줄과 칸", &doc, vec![EditCmd::TableInsertRow { table: grid(), row: 0, below: true }, EditCmd::InsertText { at: cell(1, 2, 0, 0), text: "새 new".into() }, EditCmd::TableInsertCol { table: grid(), col: 0, right: true }]);
}

/// 간격이 있는 문단이 든 칸에서 엔터를 치거나 줄을 바꾸어도 표의 높이가 저장본과 같다.
#[test]
fn a_cell_grows_as_the_saved_file_does() {
    let autos = THINGS.to_owned() + &style("paragraph", "PY", "Standard", "fo:margin-top=\"10pt\"", "") + &style("paragraph", "PX", "Standard", "fo:margin-bottom=\"10pt\"", "");
    let long = "긴 글 long text 가 나 다 라 마 바 사 아 자 차 카 타 파 하 거 너 더 러 머";
    for name in ["PY", "PX"] {
        let grid = table("T8", &["A3", "A5"], &[&[&p(name, "칸 a1"), &(p(name, "나") + &p("Standard", "둘째 2nd"))], &[&p(name, ""), &p("Standard", "끝")]]);
        let doc = lo_odt(&autos, &(p("Standard", "앞") + &grid + &p("Standard", "표 뒤") + &p("Standard", "끝")));
        let put = |c: usize, inner: usize, o: usize, text: &str| EditCmd::InsertText { at: cell(1, c, inner, o), text: text.into() };
        let cut = |c: usize, inner: usize, o: usize| EditCmd::SplitParagraph { at: cell(1, c, inner, o) };
        play(&format!("{name} 나누기"), &doc, vec![cut(0, 0, 2), put(0, 1, 0, long), cut(1, 1, 0), cut(2, 0, 0)]);
        play(&format!("{name} 치기"), &doc, vec![put(0, 0, 2, long), put(1, 0, 1, long), put(2, 0, 0, "나"), put(2, 0, 0, "\n"), put(0, 0, 0, "\n")]);
    }
}

/// 글 가운데나 제목 앞에 놓은 그림의 문단은 앞뒤 글자의 크기를 지니지 않는다.
#[test]
fn a_picture_among_text_leaves_no_stray_size() {
    let doc = lo_odt("", &(h(1, "큰 제목 One") + &p("Standard", "영문 뒤 English 2026 한글") + &p("Standard", "끝")));
    for (para, offset) in [(0, 0), (0, 4), (1, 0), (1, 12), (1, 20), (2, 1)] {
        let b = Bench::new("글.odt", &doc);
        let name = b.m.put_picture_bytes(&b.id, png_bytes(40, 30)).unwrap().name;
        b.run(EditCmd::InsertPicture { at: at(para, offset), name, width: None, height: None, placement: Placement::Wrap });
        b.same(&format!("{para}:{offset}"));
        b.back();
    }
}

fn plain(paras: &[&str]) -> Vec<u8> {
    lo_odt("", &paras.iter().map(|t| p("Standard", t)).collect::<String>())
}

/// 한글 옆의 숫자와 영문, 영문 옆의 한글도 화면에 보인 크기로 저장된다.
#[test]
fn text_of_the_other_side_keeps_the_size_it_showed() {
    play("빈 문단", &plain(&[""]), vec![ins(0, 0, "제3장 ABC 계획")]);
    let doc = plain(&["한글 문단이다", "English line 2026"]);
    play("한글 뒤 영문", &doc, vec![ins(0, 7, " 2026년 ABC 계획 12건")]);
    play("영문 뒤 한글", &doc, vec![ins(1, 17, " 한글을 잇는다")]);
    play("영문 뒤 엔터", &doc, vec![split(1, 17), ins(2, 0, "한글 문단을 쓴다")]);
    // 골라서 준 크기는 숫자에도 적힌다.
    let ten = CharProps { size: Some(1000), ..CharProps::default() };
    play("크기", &doc, vec![ins(0, 7, " 2026년"), ink(0, 0, 13, ten)]);
}

/// 굵은(기운) 문단에 합쳐진 보통 글은 보통으로 저장된다.
#[test]
fn plain_text_joined_to_a_bold_paragraph_stays_plain() {
    let autos = style("paragraph", "P1", "Standard", "", "fo:font-weight=\"bold\" style:font-weight-asian=\"bold\"") + &style("paragraph", "P2", "Standard", "", "fo:font-style=\"italic\" style:font-style-asian=\"italic\"");
    let doc = lo_odt(&autos, &(p("P1", "굵은 문단") + &p("Standard", "보통 문단 ABC") + &p("P2", "기운 문단") + &p("Standard", "보통 둘째")));
    let body = play("굵게", &doc, vec![join(1)]);
    assert!(body.contains("fo:font-weight=\"normal\""), "{body}");
    play("기울임", &doc, vec![join(3)]);
    play("걸쳐 지우기", &doc, vec![cut((0, 3), (1, 2)), cut((1, 2), (2, 2))]);
    play("합치고 굵게 끄기", &doc, vec![join(1), ink(0, 0, 9, CharProps { bold: Some(false), ..CharProps::default() })]);
}

/// 본문 문단이 하나도 없는 문서에 새로 쓴 글도 저장본의 본문 모양으로 보이고, 준 모양이 적힌다.
#[test]
fn a_new_body_in_a_document_without_one_keeps_its_looks() {
    let list = "<text:list><text:list-item><text:p text:style-name=\"Standard\">목록뿐</text:p></text:list-item></text:list>";
    let look = CharProps { size: Some(2000), ..red() };
    for (name, body, last, len) in [("제목", h(1, "제목 하나"), 0, 5), ("제목 둘", h(1, "첫 제목") + &h(2, "둘째 제목"), 1, 5), ("목록", list.into(), 0, 3), ("제목과 목록", h(1, "제목") + list, 1, 3)] {
        let saved = play(name, &lo_odt("", &body), vec![split(last, len), ins(last + 1, 0, "새 본문 글 A1"), ink(last + 1, 0, 3, look.clone())]);
        assert!(saved.contains("#ff0000"), "{name}: {saved}");
    }
    let saved = play("맨 위", &lo_odt("", &h(1, "제목 하나")), vec![split(0, 0), ins(0, 0, "위에 쓴 글"), ink(0, 0, 2, look)]);
    assert!(saved.contains("#ff0000"), "{saved}");
}

/// 제목 가운데부터 여러 문단 아래까지 지우면 남은 뒷글은 저장본처럼 제목의 모양이고, 거기에 준 색이 남는다.
#[test]
fn text_pulled_up_into_a_heading_looks_as_saved() {
    let body = p("Standard", "맨 앞 본문") + &h(1, "큰 제목이다") + &p("Standard", "본문 하나이다") + &p("Standard", "본문 둘이다 ABC") + &p("Standard", "본문 셋이다");
    for far in 1..=3 {
        let saved = play(&format!("{far}"), &lo_odt("", &body), vec![cut((1, 2), (1 + far, 3)), ink(1, 3, 5, red())]);
        assert!(saved.contains("#ff0000"), "{far}: {saved}");
    }
}

/// 본문을 제목에 합치면 영문도 한글처럼 제목의 크기가 된다.
#[test]
fn latin_text_joined_to_a_heading_takes_its_size() {
    let doc = lo_odt("", &(h(1, "큰 제목") + &p("Standard", "본문 English 123 끝")));
    let saved = play("합치기", &doc, vec![join(1)]);
    assert!(!saved.contains("BG1") && saved.contains(">큰 제목본문 English 123 끝<"), "{saved}");
}

/// 문서가 정의 없이 쓰는 이름은 새 스타일의 이름으로 쓰지 않는다.
#[test]
fn a_new_style_never_takes_a_name_the_document_uses() {
    let odd = "<text:span text:style-name=\"BG1\">이름만 쓴 글</text:span>";
    let saved = play("이름", &lo_odt("", &(p("Standard", odd) + &p("Standard", "본문"))), vec![ink(1, 0, 2, red())]);
    assert!(saved.contains("style:name=\"BG2\"") && !saved.contains("style:name=\"BG1\""), "{saved}");
}

/// 글이 없는 문단의 빈 줄도 화면의 크기로 저장되고 그 크기로 다시 보인다. LibreOffice처럼 빈 span으로 적고 읽는다.
#[test]
fn an_empty_line_keeps_its_look() {
    let autos = style("text", "T1", "", "", "fo:font-size=\"40pt\" style:font-size-asian=\"40pt\"");
    let big = |t: &str| format!("<text:span text:style-name=\"T1\">{t}</text:span>");
    let doc = lo_odt(&autos, &(p("Standard", "앞 글") + &p("Standard", &big("")) + &p("Standard", &format!("작고 {}", big("크다")))));
    let b = Bench::new("글.odt", &doc);
    let sized = |para: usize, size: i32| {
        let ids = |e: &mut bitgeul_core::engine::DocEngine| -> Vec<Vec<i32>> {
            let d = e.core_for_test().document();
            d.sections[0].paragraphs.iter().map(|p| p.char_shapes.iter().map(|r| d.doc_info.char_shapes[r.char_shape_id as usize].base_size).collect()).collect()
        };
        assert_eq!(b.now(ids)[para], [size], "{para}");
    };
    sized(1, 4000);
    b.same("받은 빈 줄");
    b.run(ins(1, 0, "큰 글"));
    b.same("빈 줄에 쓰기");
    assert!(b.body().contains(&big("큰 글")), "{}", b.body());
    b.run(cut((1, 0), (1, 3)));
    b.same("다시 비우기");
    sized(1, 4000);
    b.run(split(2, 5));
    b.same("큰 글 뒤 엔터");
    sized(3, 4000);
    b.run(ink(0, 0, 3, CharProps { size: Some(2000), ..CharProps::default() }));
    b.run(split(0, 3));
    b.same("크기를 바꾼 글 뒤 엔터");
    sized(1, 2000);
    b.back();
}

/// 줄 배치가 없는 긴 문서에서 모두 골라 모양을 바꾸어도 문단 수의 제곱으로 느려지지 않는다.
#[test]
fn a_look_over_a_long_document_is_quick() {
    let hwpx = |n: usize| {
        let b = Bench::new("글.odt", &plain(&[""]));
        let id = b.m.new_doc(DocFormat::Hwpx).unwrap().doc_id;
        b.m.wait_settled(&id, std::time::Duration::from_secs(60)).unwrap();
        b.m.edit(&id, (1..n).flat_map(|_| [ins(0, 0, "짧은 문단이다"), split(0, 0)]).chain([ins(0, 0, "짧은 문단이다")]).collect()).unwrap();
        let path = b.path.with_file_name("긴글.hwpx");
        b.m.save_as(&id, &path).unwrap();
        unlined(&std::fs::read(&path).unwrap())
    };
    for (name, make) in [("글.odt", Box::new(|n| plain(&vec!["짧은 문단이다"; n])) as Box<dyn Fn(usize) -> Vec<u8>>), ("글.hwpx", Box::new(hwpx))] {
        let took = |n: usize| {
            let bytes = make(n);
            let once = || {
                let b = Bench::new(name, &bytes);
                let from = std::time::Instant::now();
                b.run(ink_to((0, 0), (n - 1, 7), red()));
                from.elapsed()
            };
            once().min(once())
        };
        let (few, many) = (took(200), took(800));
        assert!(many < few * 7, "{name}: 문단 200개 {few:?}, 800개 {many:?}");
    }
}
