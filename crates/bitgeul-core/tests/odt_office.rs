//! LibreOffice와 워드에서 온 odt에 흔한 꼴: 쪽 자리 표시가 든 문단, 겉보기가 같고 이름이 다른 스타일(통째로 굵은 문단, 테두리를 두른 문단), 목록이나
//! 제목이 든 칸이 있는 표, 목록 항목의 가운데에 놓는 표와 그림. 고친 뒤 화면과 저장본이 같고, 되돌리면 받은 바이트인지 본다.
//! `cargo test -p bitgeul-core --all-features --test odt_office`

mod odt_kit;

use bitgeul_core::protocol::{BlockKind, CharProps, EditCmd, ErrorCode, Placement, SaveState};
use bitgeul_core::testkit::png_bytes;
use odt_kit::{at, cell, lo_odt, p, style, table, Bench, THINGS};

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
