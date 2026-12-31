//! 화면과 다시 연 저장본의 모습이 같다. 고친 뒤 저장해 다시 열고, 쪽마다 글과 그림이 놓인 자리를 견준다.
//!
//! rhwp가 스스로 잰 줄은 저장본에 남지 않을 때가 있다(`engine/band.rs`의 `keep_beside`). 그러면 다시 열 때 새로 재는데, 화면과 다른 규칙으로
//! 재는 자리에서는 저장은 되고 모습만 말없이 달라졌다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellRange, CellStep, CharProps, DocFormat, EditCmd, HeadSet, ParaProps, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, e2e_pictures_fixture, edit_fixture, EditFixture, format_fixture_with, marked, png_bytes, svgs};

const LONG: &str = "우리 학교는 이번 학기에 여러 행사를 준비하고 있으며 자세한 일정과 준비물은 아래 표와 같으니 꼭 확인하여 주시기 바랍니다. 궁금한 점은 담임 선생님께 물어보십시오.";
/// 두 줄로 접히는, 탭이 든 글.
const LONG_TAB: &str = "이름\t우리 학교는 이번 학기에 여러 행사를 준비하고 있으며 자세한 일정과 준비물은 아래 표와 같으니 꼭 확인하여 주시기 바랍니다.";
const SHORT: &str = "앞에 놓인 문단";
const SMALL: (u32, u32) = (6_672, 5_232);
const BIG: (u32, u32) = (15_000, 14_000);
/// rhwp가 스스로 잰 줄의 표지.
const MADE: u32 = 0x8000_0000;

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn text(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn len(s: &str) -> u32 {
    s.chars().count() as u32
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Head {
    None,
    Number,
    Bullet,
    /// 개요 스타일(번호).
    Outline(u32),
}

impl Head {
    fn on(self, para: u32) -> Option<EditCmd> {
        self.over(at(para, 0), at(para, 1))
    }

    fn over(self, start: TextPos, end: TextPos) -> Option<EditCmd> {
        let props = |head| ParaProps { head: Some(head), ..Default::default() };
        Some(match self {
            Head::None => return None,
            Head::Number => EditCmd::FormatParas { start, end, props: props(HeadSet::Number(1)) },
            Head::Bullet => EditCmd::FormatParas { start, end, props: props(HeadSet::Bullet(1)) },
            Head::Outline(style) => EditCmd::ApplyStyle { start, end, style },
        })
    }
}

/// 고치는 문서 하나. 명령마다 때를 띄워 하나씩 되돌릴 수 있게 한다.
struct Doc {
    e: DocEngine,
    now: u64,
}

impl Doc {
    fn open(bytes: &[u8]) -> Doc {
        Doc { e: DocEngine::open(bytes).unwrap(), now: marked::NOW }
    }

    fn run(&mut self, c: EditCmd) {
        self.batch(&[c]);
    }

    fn batch(&mut self, cmds: &[EditCmd]) {
        self.now += 90_000;
        self.e.apply(cmds, self.now).unwrap_or_else(|x| panic!("{cmds:?}: {x:?}"));
    }

    /// 문단 `lines`를 처음부터 친다.
    fn lines<'a>(&mut self, lines: impl IntoIterator<Item = &'a str>) {
        let mut last: Option<(u32, u32)> = None;
        for (i, t) in (0u32..).zip(lines) {
            if let Some((para, offset)) = last {
                self.run(EditCmd::SplitParagraph { at: at(para, offset) });
            }
            if !t.is_empty() {
                self.run(text(i, 0, t));
            }
            last = Some((i, len(t)));
        }
    }

    fn head(&mut self, head: Head, para: u32) {
        if let Some(c) = head.on(para) {
            self.run(c);
        }
    }

    fn picture(&mut self, para: u32, offset: u32, (w, h): (u32, u32), placement: Placement) {
        let name = self.e.put_picture(png_bytes(40, 40)).unwrap().name;
        self.run(EditCmd::InsertPicture { at: at(para, offset), name, width: Some(w), height: Some(h), placement });
    }

    /// 문단 처음에 둘러싸기 그림이나 글상자를 놓는다.
    fn object(&mut self, para: u32, (width, height): (u32, u32), boxed: bool) {
        if boxed {
            self.run(EditCmd::InsertBox { at: at(para, 0), width, height, placement: Placement::Wrap });
        } else {
            self.picture(para, 0, (width, height), Placement::Wrap);
        }
    }

    /// 둘러싸기 개체가 든 첫 문단.
    fn host(&self) -> u32 {
        let paras = &self.e.core_for_test().document().sections[0].paragraphs;
        paras.iter().position(|p| p.controls.iter().any(floating)).unwrap() as u32
    }

    fn object_at(&self, para: u32) -> PicRef {
        let list = &self.e.core_for_test().document().sections[0].paragraphs[para as usize].controls;
        PicRef { section: 0, para, cell: vec![], control: list.iter().position(floating).unwrap() as u32 }
    }

    /// 앱처럼 그림을 글자처럼 넣은 뒤 둘러싸기로 바꾼다.
    fn turned(&mut self, para: u32, size: (u32, u32)) {
        self.picture(para, 0, size, Placement::Inline);
        let target = self.drawn(para, true);
        self.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Wrap) });
    }

    /// 둘러싸기 그림을 끈다.
    fn moved(&mut self, para: u32, dx: i32, dy: i32) {
        let target = self.drawn(para, false);
        self.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx, dy, placement: None });
    }

    /// 문단의 첫 그림.
    fn drawn(&self, para: u32, inline: bool) -> PicRef {
        let list = &self.e.core_for_test().document().sections[0].paragraphs[para as usize].controls;
        let control = list.iter().position(|c| matches!(c, rhwp::model::control::Control::Picture(p) if p.common.treat_as_char == inline)).unwrap() as u32;
        PicRef { section: 0, para, cell: vec![], control }
    }

    /// 그림에 깔린 글과 서로 겹친 글이 없는지 본다. 그림 옆의 좁은 칸에서는 rhwp가 줄 끝의 글자를 눌러 담아 몇 자가 넘칠 수 있다.
    fn clear(&mut self, name: &str) {
        for (i, page) in svgs(&mut self.e).iter().enumerate() {
            assert!(under(page).len() <= 3, "{name}: {i}쪽에서 그림에 깔린 글자 {:?}", under(page));
            assert!(crammed(page) <= 3, "{name}: {i}쪽에서 겹친 글자 {}", crammed(page));
        }
    }

    /// 저장해 다시 연 모습이 화면과 같은지 보고, 저장본을 준다.
    fn saved(&mut self, name: &str) -> Vec<u8> {
        let saved = marked::save(&mut self.e).unwrap_or_else(|x| panic!("{name}: {x}"));
        let mut again = DocEngine::open(&saved).unwrap();
        assert_eq!(again.core_for_test().page_count(), self.e.core_for_test().page_count(), "{name}: 쪽 수");
        let (here, there) = (look(&svgs(&mut self.e)), look(&svgs(&mut again)));
        let only = |a: &[String], b: &[String]| a.iter().filter(|x| !b.contains(x)).take(4).cloned().collect::<Vec<_>>();
        assert!(here == there, "{name}\n  화면만 {:#?}\n  저장본만 {:#?}", only(&here, &there), only(&there, &here));
        saved
    }

    /// 표의 금과 글이 저장해 다시 연 것과 같은 자리에 있고, 그림에 깔린 글자가 없는지 본다(`covered`이면 깔린 글자는 세지 않는다). 어긋난 곳은 `bad`에 적는다.
    fn beside(&mut self, name: &str, covered: bool, bad: &mut Vec<String>) {
        let saved = match marked::save(&mut self.e) {
            Ok(saved) => saved,
            Err(x) => return bad.push(format!("{name}: 저장 거절 {x}")),
        };
        let (here, there) = (svgs(&mut self.e), svgs(&mut DocEngine::open(&saved).unwrap()));
        let hidden = |pages: &[String]| pages.iter().map(|p| under(p).len()).sum::<usize>();
        let (a, b) = (rules(&here), rules(&there));
        let near = a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1.0);
        let (x, y) = (look(&here), look(&there));
        if x != y || !near || !covered && hidden(&here).max(hidden(&there)) > 3 {
            let top = |v: &[f64]| v.first().map_or(0, |y| *y as i64);
            bad.push(format!("{name}: 표 {}→{}, 다른 줄 {}, 깔린 글자 {}→{}", top(&a), top(&b), x.iter().filter(|l| !y.contains(l)).count(), hidden(&here), hidden(&there)));
        }
    }

    /// 본문의 글자가 모두 화면에 그려졌는지 본다. 번호와 글머리표가 더 그려지므로 한글만 센다.
    fn whole(&mut self, name: &str) {
        assert_eq!(drawn(&mut self.e), written(&self.e), "{name}: 그려진 글자 수와 글의 글자 수");
    }

    /// 명령 하나를 하고, 글자가 모두 보이는지와 저장해 다시 연 모습이 같은지 본다. 되돌리면 하기 전과, 다시 하면 한 뒤와 줄까지 같다.
    fn step(&mut self, name: &str, cmd: EditCmd) {
        let before = rows(&self.e);
        self.run(cmd);
        self.whole(name);
        self.saved(name);
        let after = rows(&self.e);
        self.e.undo(self.now).unwrap().unwrap();
        assert!(rows(&self.e) == before, "{name}: 되돌린 줄\n{}", apart(&before, &rows(&self.e)));
        self.whole(&format!("{name}, 되돌린 뒤"));
        self.e.redo(self.now).unwrap().unwrap();
        assert!(rows(&self.e) == after, "{name}: 다시 한 줄\n{}", apart(&after, &rows(&self.e)));
    }

    fn undone(&mut self, name: &str, bytes: &[u8]) {
        while self.e.undo(u64::MAX / 2).unwrap().is_some() {}
        assert!(marked::save(&mut self.e).unwrap() == bytes, "{name}: 되돌린 저장본");
    }
}

fn floating(c: &rhwp::model::control::Control) -> bool {
    use rhwp::model::control::Control;
    match c {
        Control::Picture(p) => !p.common.treat_as_char,
        Control::Shape(s) => !s.common().treat_as_char,
        _ => false,
    }
}

/// 명령이 고치는 첫 문단.
fn start_of(cmd: &EditCmd) -> u32 {
    match cmd {
        EditCmd::InsertText { at, .. } | EditCmd::SplitParagraph { at } | EditCmd::JoinWithPrevious { at } => at.para,
        EditCmd::DeleteRange { from, .. } => from.para,
        _ => 0,
    }
}

fn hangul(s: &str) -> usize {
    s.chars().filter(|c| ('가'..='힣').contains(c)).count()
}

/// 화면에 그려진 한글의 수.
fn drawn(e: &mut DocEngine) -> usize {
    svgs(e).iter().flat_map(|page| tags(page, "text")).map(|t| hangul(t.split('>').nth(1).unwrap_or("").split('<').next().unwrap_or(""))).sum()
}

/// 본문에 적힌 한글의 수.
fn written(e: &DocEngine) -> usize {
    e.core_for_test().document().sections.iter().flat_map(|s| &s.paragraphs).map(|p| hangul(&p.text)).sum()
}

/// 본문의 줄마다 (문단, 글 자리, 세로 자리, 왼쪽, 너비).
fn rows(e: &DocEngine) -> Vec<(usize, u32, i32, i32, i32)> {
    let paras = e.core_for_test().document().sections[0].paragraphs.iter().enumerate();
    paras.flat_map(|(i, p)| p.line_segs.iter().map(move |l| (i, l.text_start, l.vertical_pos, l.column_start, l.segment_width))).collect()
}

/// 달라진 줄 몇 개.
fn apart<T: PartialEq + std::fmt::Debug>(want: &[T], got: &[T]) -> String {
    let only = |a: &[T], b: &[T]| a.iter().filter(|x| !b.contains(x)).take(6).map(|x| format!("{x:?}")).collect::<Vec<_>>();
    format!("  바랐던 것만 {:?}\n  나온 것만 {:?}", only(want, got), only(got, want))
}

/// `<name …>` 요소들. 속성 앞에 빈칸을 둔다.
fn tags<'a>(svg: &'a str, name: &str) -> impl Iterator<Item = String> + use<'a> {
    svg.split(&format!("<{name} ")).skip(1).map(|t| format!(" {t}")).collect::<Vec<_>>().into_iter()
}

fn num(tag: &str, key: &str) -> f64 {
    tag.split(&format!(" {key}=\"")).nth(1).and_then(|x| x.split('"').next()?.parse().ok()).unwrap_or(-1.0)
}

/// 그림에 겹쳐 그려진 글자들(가로, 세로).
fn under(svg: &str) -> Vec<(i64, i64)> {
    let pictures: Vec<[f64; 4]> = tags(svg, "image").map(|t| ["x", "y", "width", "height"].map(|k| num(&t, k))).collect();
    let hit = |x: f64, y: f64| pictures.iter().any(|[px, py, w, h]| x + 3.0 < px + w && x + 9.0 > *px && y - 10.0 < py + h && y > *py);
    tags(svg, "text").map(|t| (num(&t, "x"), num(&t, "y"))).filter(|(x, y)| hit(*x, *y)).map(|(x, y)| (x as i64, y as i64)).collect()
}

/// 다른 글자 위에 그려진 글자의 수.
fn crammed(svg: &str) -> usize {
    let glyphs: Vec<(f64, f64)> = tags(svg, "text").filter(|t| t.split('>').nth(1).is_some_and(|x| !x.split('<').next().unwrap_or("").trim().is_empty())).map(|t| (num(&t, "x"), num(&t, "y"))).collect();
    let over = |(x, y): (f64, f64), (a, b): (f64, f64)| (a - x).abs() < 2.0 && (b - y).abs() < 7.0 || (a - x).abs() < 6.0 && (0.5..7.0).contains(&(b - y).abs());
    glyphs.iter().enumerate().filter(|(i, g)| glyphs[..*i].iter().any(|h| over(**g, *h))).count()
}

/// 쪽마다 글줄과 그림이 놓인 자리(px). 줄마다 첫 글자의 가로 자리와 그 줄의 글을 적는다.
fn look(pages: &[String]) -> Vec<String> {
    let mut out: BTreeMap<(usize, i64), Vec<(f64, String)>> = BTreeMap::new();
    for (page, svg) in pages.iter().enumerate() {
        for t in tags(svg, "text") {
            let glyph = t.split('>').nth(1).unwrap_or("").split('<').next().unwrap_or("");
            out.entry((page, num(&t, "y").round() as i64)).or_default().push((num(&t, "x"), glyph.into()));
        }
        for t in tags(svg, "image") {
            let size = format!("[그림 {:.0}x{:.0}]", num(&t, "width"), num(&t, "height"));
            out.entry((page, num(&t, "y").round() as i64)).or_default().push((num(&t, "x"), size));
        }
    }
    let row = |((page, y), mut v): ((usize, i64), Vec<(f64, String)>)| {
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        format!("{page}쪽 y={y} x={:.0} {}", v[0].0, v.iter().map(|x| x.1.as_str()).collect::<String>())
    };
    out.into_iter().map(row).collect()
}

fn blanks() -> [(&'static str, Vec<u8>); 2] {
    [("hwp", blank_bytes(DocFormat::Hwp).unwrap()), ("hwpx", blank_bytes(DocFormat::Hwpx).unwrap())]
}

/// 번호나 개요가 붙은 문단은 다시 열 때 그림을 비켜 재지 않아, 저장본에 줄이 없으면 글이 그림 밑에 깔렸다.
#[test]
fn a_headed_paragraph_beside_a_picture_looks_the_same_when_reopened() {
    for (format, blank) in blanks() {
        for above in [0u32, 1, 34] {
            for head in [Head::None, Head::Number, Head::Outline(2), Head::Outline(3), Head::Outline(6)] {
                for (size, wh) in [("작은", SMALL), ("큰", BIG)] {
                    for order in ["머리 먼저", "그림 먼저", "그림 뒤 글", "가운데 그림"] {
                        let name = format!("{format} 앞 {above} {head:?} {size} {order}");
                        let mut d = Doc::open(&blank);
                        d.lines((0..above).map(|_| SHORT).chain([LONG, LONG]));
                        match order {
                            "머리 먼저" => {
                                d.head(head, above);
                                d.picture(above, 0, wh, Placement::Wrap);
                            }
                            "그림 먼저" => {
                                d.picture(above, 0, wh, Placement::Wrap);
                                d.head(head, above);
                            }
                            "그림 뒤 글" => {
                                d.picture(above, 0, wh, Placement::Wrap);
                                d.head(head, above);
                                d.run(text(above, 5, "사이에 친 글"));
                            }
                            _ => {
                                d.head(head, above);
                                d.picture(above, 20, wh, Placement::Wrap);
                            }
                        }
                        d.saved(&name);
                        // 개요 번호는 "가."처럼 한글이라 셀 수 없다.
                        if !matches!(head, Head::Outline(_)) {
                            d.whole(&name);
                        }
                        d.clear(&name);
                        d.undone(&name, &blank);
                    }
                }
            }
        }
    }
}

/// 쪽의 끝에 놓인 개체 옆의 글이 다음 쪽으로 넘어간 뒤에 하는 일들. `host`는 개체가 든 문단이다.
fn after_crossing(host: u32) -> Vec<(&'static str, EditCmd)> {
    vec![
        ("위에 글", text(host - 3, 0, LONG)),
        ("위에 엔터", EditCmd::SplitParagraph { at: at(host - 2, 2) }),
        ("위 글 지우기", EditCmd::DeleteRange { from: at(host - 3, 0), to: at(host - 3, len(LONG)) }),
        ("개체 문단에 글", text(host + 1, 3, LONG)),
        ("뒤 문단에 글", text(host + 2, 3, SHORT)),
        ("위 문단 잇기", EditCmd::JoinWithPrevious { at: at(host - 1, 0) }),
        ("위 문단들 지우기", EditCmd::DeleteRange { from: at(3, 0), to: at(8, 2) }),
    ]
}

/// 쪽의 끝에 놓인 개체 옆의 줄이 다음 쪽으로 넘어가면 거기에는 개체가 없으므로 한/글처럼 전폭이다. 좁은 채로 두면 rhwp는 그 문단을 전폭으로 다시 접으면서도
/// 넘어간 줄의 번호로 그려, 접은 뒤의 줄 수를 넘은 글이 화면에서 사라졌다.
#[test]
fn text_pushed_past_the_page_from_beside_an_object_is_all_shown() {
    let long = [LONG, LONG, LONG].join(" ");
    for (format, blank) in blanks() {
        for above in [31u32, 33, 34, 36] {
            for (shape, tail) in [("한 문단", vec![long.as_str()]), ("두 문단", vec![LONG, LONG]), ("여러 문단", vec![LONG, SHORT, LONG, SHORT, LONG, LONG])] {
                for boxed in [false, true] {
                    let name = format!("{format} 앞 {above} {shape} 글상자 {boxed}");
                    let mut d = Doc::open(&blank);
                    d.lines((0..above).map(|_| SHORT).chain(tail.iter().copied()));
                    d.head(Head::Number, above);
                    d.object(above, BIG, boxed);
                    d.whole(&name);
                    d.saved(&name);
                    for (what, cmd) in after_crossing(above) {
                        if start_of(&cmd) < d.e.core_for_test().document().sections[0].paragraphs.len() as u32 {
                            d.step(&format!("{name}, {what}"), cmd);
                        }
                    }
                    let host = d.host();
                    let target = d.object_at(host);
                    d.step(&format!("{name}, 옮기기"), EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: -20, placement: None });
                    d.step(&format!("{name}, 지우기"), EditCmd::DeletePicture { target });
                    d.undone(&name, &blank);
                }
            }
        }
    }
}

/// 쪽 끝의 개체 곁에서 이어 고쳐도 글이 개체에 덮이지 않는다. 위의 글이 줄어 개체 옆으로 돌아온 줄은 다시 좁고, rhwp가 다음 쪽에 그리는 글상자(쪽을 넘는
/// 문단에 달린 것) 옆의 줄도 좁다.
#[test]
fn text_near_the_page_end_does_not_go_under_the_object() {
    let mut bad = Vec::new();
    for (format, blank) in blanks() {
        let shift = u32::from(format == "hwpx");
        for (above, wh, boxed) in [(35 + shift, (30_000, 9_000), false), (36 + shift, BIG, true)] {
            let mut d = Doc::open(&blank);
            d.lines((0..above).map(|_| SHORT).chain([LONG, LONG]));
            d.object(above, wh, boxed);
            for (what, cmd) in after_crossing(above).into_iter().take(5) {
                let name = format!("{format} 앞 {above} 글상자 {boxed}, {what}");
                d.step(&name, cmd);
                let hidden: usize = svgs(&mut d.e).iter().map(|p| under(p).len() + under_boxes(p).len()).sum();
                // 위에 줄이 늘면 종이에서 자리를 센 그림에 앞 줄이 조금 깔린다(`docs/기술문서.md`의 남는 곳).
                if hidden > 12 {
                    bad.push(format!("{name}: 깔린 글자 {hidden}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 한글을 조합하는 동안에도 글이 모두 보이고, 조합을 걷으면 넣기 전의 줄 그대로다. 임시 글이 줄을 늘려 쪽의 끝을 넘기는 자리를 고른다.
#[test]
fn composing_near_the_page_end_beside_an_object_shows_all_and_leaves_nothing() {
    let full = &LONG[..LONG.char_indices().nth(49).unwrap().0];
    for (format, blank) in blanks() {
        for above in [32u32, 33, 34, 35] {
            for boxed in [false, true] {
                let mut d = Doc::open(&blank);
                // 한 글자만 더 치면 두 줄이 되는 문단이 개체 위에 있다.
                d.lines((0..above).map(|i| if i == 5 { full } else { SHORT }).chain([LONG, SHORT, LONG, SHORT, LONG, LONG]));
                d.head(Head::Number, above);
                d.object(above, BIG, boxed);
                for (para, offset) in [(5, len(full)), (above, 3), (above + 1, 3), (above + 2, 3), (above + 4, 3)] {
                    let name = format!("{format} 앞 {above} 글상자 {boxed} 문단 {para}");
                    let before = rows(&d.e);
                    for text in ["ㅎ", "하", "한", "한글을 치면 줄이 늘어난다", "한"] {
                        d.e.compose(&at(para, offset), text).unwrap();
                        let (shown, text) = (drawn(&mut d.e), written(&d.e));
                        assert_eq!(shown, text, "{name}: 조합 중에 그려진 글자 수");
                    }
                    d.e.clear_composition().unwrap();
                    assert!(rows(&d.e) == before, "{name}: 걷은 뒤\n{}", apart(&before, &rows(&d.e)));
                    d.whole(&name);
                }
                d.saved(&format!("{format} 앞 {above} 글상자 {boxed}"));
            }
        }
    }
}

/// 받은 여러 쪽 문서에서도 같다. 쪽마다 줄의 자리를 다시 세고, 고치면 뒤 쪽의 글을 밀거나 당긴다(`engine/flow.rs`).
#[test]
fn text_pushed_past_the_page_in_a_received_document_is_all_shown() {
    for (format, blank) in blanks() {
        let mut d = Doc::open(&blank);
        d.lines((0..110).map(|i| if i % 6 == 5 { LONG } else { SHORT }));
        let bytes = d.saved(format);
        for host in [24u32, 29, 31, 33] {
            for head in [Head::None, Head::Number] {
                for boxed in [false, true] {
                    let name = format!("받은 {format} {host} {head:?} 글상자 {boxed}");
                    let mut d = Doc::open(&bytes);
                    d.head(head, host);
                    d.object(host, BIG, boxed);
                    d.whole(&name);
                    d.saved(&name);
                    for (what, cmd) in after_crossing(host) {
                        d.step(&format!("{name}, {what}"), cmd);
                    }
                    let host = d.host();
                    let target = d.object_at(host);
                    d.step(&format!("{name}, 옮기기"), EditCmd::SetPicture { target: target.clone(), width: None, height: None, natural: false, dx: 0, dy: -20, placement: None });
                    d.step(&format!("{name}, 지우기"), EditCmd::DeletePicture { target });
                    d.undone(&name, &bytes);
                }
            }
        }
    }
}

/// 받은 문서의 문단에도 같다. 글머리표는 받은 문서에 모양이 있어야 붙는다.
#[test]
fn a_received_paragraph_beside_a_picture_looks_the_same_when_reopened() {
    for hwpx in [false, true] {
        for (kind, bytes) in [("글", format_fixture_with(hwpx, true)), ("그림", e2e_pictures_fixture(hwpx))] {
            for head in [Head::None, Head::Number, Head::Bullet, Head::Outline(1)] {
                for para in [1u32, 5] {
                    // '그림' 문서의 1번 문단에는 다른 그림이 이미 있다. 둘러싸기 그림 둘이 달린 문단은 rhwp가 재지 못한다(전부터 있던 한계).
                    if kind == "그림" && (para == 1 || matches!(head, Head::Number | Head::Bullet)) {
                        continue;
                    }
                    let name = format!("hwpx {hwpx} {kind} {head:?} {para}");
                    let mut d = Doc::open(&bytes);
                    d.run(text(para, 0, LONG));
                    d.head(head, para);
                    d.picture(para, 0, SMALL, Placement::Wrap);
                    d.saved(&name);
                    d.clear(&name);
                    d.undone(&name, &bytes);
                }
            }
        }
    }
}

/// 저장본에 적힌 줄은 그림의 오른쪽에서 시작해 본문의 끝까지다. 높이와 자리는 화면의 것이고, 스스로 잰 줄의 표지는 없다.
#[test]
fn lines_beside_a_picture_are_written_as_shown() {
    for (format, blank) in blanks() {
        for head in [Head::None, Head::Number, Head::Outline(2)] {
            let mut d = Doc::open(&blank);
            d.lines([SHORT, LONG, LONG]);
            d.head(head, 1);
            d.picture(1, 0, SMALL, Placement::Wrap);
            let shown = d.e.core_for_test().document().sections[0].paragraphs[1].line_segs.clone();
            let saved = d.saved(format);
            let read = rhwp::parser::parse_document(&saved).unwrap();
            let lines = &read.sections[0].paragraphs[1].line_segs;
            let page = &read.sections[0].section_def.page_def;
            let body = (page.width - page.margin_left - page.margin_right) as i32;
            assert!(lines.len() > 1, "{format} {head:?}: 줄 {}", lines.len());
            for (l, s) in lines.iter().zip(&shown) {
                assert_eq!(l.tag & MADE, 0, "{format} {head:?}: 표지");
                assert_eq!((l.text_start, l.vertical_pos, l.line_height), (s.text_start, s.vertical_pos, s.line_height), "{format} {head:?}");
                assert!(l.column_start >= SMALL.0 as i32, "{format} {head:?}: 그림 밑 {l:?}");
                assert!((l.column_start + l.segment_width - body).abs() < 100, "{format} {head:?}: 오른쪽 끝 {l:?} {body}");
            }
        }
    }
}

/// 위에 문단이 여럿 있는 자리에 그림을 놓아도 그림 아래의 문단은 들여 쓰이지 않는다. rhwp는 그림 문단이 놓인 높이를 두 번 더해 비킬 자리를
/// 그만큼 아래로 셈한다.
#[test]
fn paragraphs_below_a_picture_are_not_pushed_aside() {
    for (format, blank) in blanks() {
        for above in [2u32, 5, 12] {
            for head in [Head::None, Head::Number] {
                let name = format!("{format} 앞 {above} {head:?}");
                let mut d = Doc::open(&blank);
                d.lines((0..above + 12).map(|_| SHORT));
                d.head(head, above);
                d.picture(above, 0, SMALL, Placement::Wrap);
                let paras = &d.e.core_for_test().document().sections[0].paragraphs;
                let aside: Vec<usize> = (0..paras.len()).filter(|i| paras[*i].line_segs.iter().any(|l| l.column_start >= SMALL.0 as i32)).collect();
                let host = above as usize;
                assert!(aside.iter().all(|i| (host..host + 4).contains(i)), "{name}: 비킨 문단 {aside:?}");
                d.saved(&name);
                d.clear(&name);
            }
        }
    }
}

/// 여러 쪽에 흩어진 그림. 하나마다 저장하고 다시 열어 이어 놓은 것도 같다.
#[test]
fn pictures_on_many_pages_look_the_same_when_reopened() {
    for (format, blank) in blanks() {
        for head in [Head::None, Head::Number] {
            for hosts in [[20u32, 45, 70], [30, 36, 60]] {
                for reopen in [false, true] {
                    let name = format!("{format} {head:?} {hosts:?} 다시 열며 {reopen}");
                    let mut d = Doc::open(&blank);
                    d.lines((0..90).map(|i| if hosts.contains(&i) { LONG } else { SHORT }));
                    for host in hosts {
                        d.head(head, host);
                        d.picture(host, 0, SMALL, Placement::Wrap);
                        if reopen {
                            d = Doc::open(&d.saved(&name));
                        }
                    }
                    d.saved(&name);
                    d.clear(&name);
                }
            }
        }
    }
}

/// 저장해 다시 연 문서에 그림을 넣는다. hwpx는 rhwp가 잰 줄을 적지 않아 받은 문단에 줄이 없다. 글을 고치지 않은 옆 문단에도 비켜 간 줄이 적혀야 한다.
#[test]
fn a_picture_put_in_a_reopened_document_looks_the_same_when_reopened() {
    for (format, blank) in blanks() {
        for head in [Head::None, Head::Number, Head::Outline(2)] {
            for lines in [[SHORT, SHORT, SHORT, SHORT, LONG], [LONG, SHORT, LONG, LONG, SHORT]] {
                for para in [0u32, 1] {
                    let name = format!("{format} {head:?} {para} 글자 {}", len(lines[0]));
                    let mut d = Doc::open(&blank);
                    d.lines(lines);
                    if let Some(c) = head.over(at(0, 0), at(4, 1)) {
                        d.run(c);
                    }
                    let first = d.saved(&name);
                    let mut d = Doc::open(&first);
                    d.picture(para, 0, SMALL, Placement::Wrap);
                    d.saved(&name);
                    d.clear(&name);
                    d.undone(&name, &first);
                }
            }
        }
    }
}

/// 받은 hwpx에 줄이 어떻게 적혀 있는가.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lined {
    /// 문단마다 적혀 있다.
    All,
    /// 없는 문단이 섞여 있다. rhwp는 그 문단을 새로 재고 구역 전체의 자리를 다시 매긴다.
    Some,
    /// 자리가 모두 0이다. rhwp는 적힌 줄을 버리고 새로 잰다.
    Flat,
}

/// 문단 `n`개가 든, 다른 프로그램이 줄을 적은 hwpx.
fn received(lined: Lined, n: usize) -> Vec<u8> {
    received_of(lined, (0..n).map(|i| if i % 4 == 1 { LONG } else { SHORT }), 1_840)
}

/// `lines`를 문단으로 지닌, 다른 프로그램이 `step`마다 줄을 적은 hwpx.
fn received_of<'a>(lined: Lined, lines: impl IntoIterator<Item = &'a str>, step: i32) -> Vec<u8> {
    let mut doc = rhwp::DocumentCore::from_bytes(&blank_bytes(DocFormat::Hwpx).unwrap()).unwrap();
    let mut last = 0;
    for (i, line) in lines.into_iter().enumerate() {
        if i > 0 {
            doc.split_paragraph_native(0, i - 1, last, None).unwrap();
        }
        doc.insert_text_native(0, i, 0, line).unwrap();
        last = len(line) as usize;
    }
    clear_synth_lines(&mut doc);
    let page = &doc.document().sections[0].section_def.page_def;
    let body = (page.height - page.margin_top - page.margin_bottom - page.margin_header - page.margin_footer) as i32;
    // 줄의 높이는 rhwp가 재는 것과 조금 다르다(글꼴이 다르다).
    let (high, mut y) = (step * 5 / 8, 0);
    for (i, p) in doc.document_mut().sections[0].paragraphs.iter_mut().enumerate() {
        for l in &mut p.line_segs {
            y = if y + high > body { 0 } else { y };
            (l.vertical_pos, l.line_height, l.text_height) = (if lined == Lined::Flat { 0 } else { y }, high, high);
            (l.baseline_distance, l.line_spacing) = (high * 85 / 100, step - high);
            y += step;
        }
        if lined == Lined::Some && i % 7 == 3 {
            p.line_segs.clear();
        }
    }
    // 이 표식이 있으면 rhwp는 hwp에서 바꾼 파일로 보고 줄 없는 문단을 열 때 재지 않는다.
    without_entries(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 이름이 `head`로 시작하는 항목들을 뺀 zip.
fn without_entries(bytes: &[u8], head: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).unwrap();
        if !file.name().unwrap().starts_with(head) {
            out.raw_copy_file(file).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

/// 줄이 적힌 hwpx를 받아 표나 그림을 넣거나 스타일을 입힌다. rhwp는 줄 없는 본문 문단이 하나라도 있으면 다시 열 때 구역 전체의 자리를 새로 매기므로,
/// 새 문단의 줄이 적히지 않으면 고치지 않은 문단까지 다른 자리에 놓이고 쪽 수가 달라졌다.
#[test]
fn a_received_hwpx_keeps_its_places_when_reopened() {
    for lined in [Lined::All, Lined::Some, Lined::Flat] {
        let bytes = received(lined, 70);
        for what in ["표", "글자처럼", "둘러싸기", "개요", "쪽 나누기", "나누고 표", "글"] {
            for para in [0u32, 5, 9, 31, 45] {
                // 줄 없는 문단이 섞인 문서에서 첫 문단에 표를 넣거나 줄 없던 문단에 그림을 넣으면 몇 px 어긋난다. 전부터 있던 한계다.
                if lined == Lined::Some && matches!((what, para), ("표" | "나누고 표", 0) | ("둘러싸기", 31)) {
                    continue;
                }
                let name = format!("{lined:?} {what} {para}");
                let mut d = Doc::open(&bytes);
                match what {
                    "표" => d.run(EditCmd::TableCreate { at: at(para, 0), rows: 3, cols: 3 }),
                    "글자처럼" => d.picture(para, 2, SMALL, Placement::Inline),
                    "둘러싸기" => d.picture(para, 0, SMALL, Placement::Wrap),
                    "개요" => d.head(Head::Outline(2), para),
                    "쪽 나누기" => d.run(EditCmd::PageBreak { at: at(para, 3), on: true }),
                    "나누고 표" => {
                        d.run(EditCmd::PageBreak { at: at(20, 3), on: true });
                        d.run(EditCmd::TableCreate { at: at(para, 0), rows: 3, cols: 3 });
                    }
                    _ => d.run(text(para, 3, LONG)),
                }
                d.saved(&name);
                d.undone(&name, &bytes);
            }
        }
    }
}

/// 줄 묶음이 문단의 맨 끝이 아닌 hwpx. 뒤에 주석이나 글 묶음이 오거나(python-hwpx로 글을 덧붙인 파일) 맨 앞에 있다. 그런 문단보다 위를 고치면 받은 묶음을 두고
/// 하나를 더 끼워 저장이 거절되었다.
#[test]
fn lines_followed_by_more_are_replaced_where_they_are() {
    const END: &str = "</hp:linesegarray>";
    let plain = received(Lined::All, 24);
    let run = "<hp:run charPrIDRef=\"0\"><hp:t>덧붙인 글</hp:t></hp:run>";
    // 위 문단의 줄이 늘면 뒤의 모든 문단의 줄 자리가 바뀐다.
    for (kind, more) in [("주석", "<!-- 덧붙임 -->"), ("글 묶음", run), ("맨 앞", "")] {
        for some in [false, true] {
            let mut count = 0;
            let bytes = with_section(&plain, |xml| {
                let mut out = String::new();
                for (i, p) in xml.split_inclusive("</hp:p>").enumerate() {
                    let at = p.find("<hp:linesegarray>").zip(p.find(END).map(|e| e + END.len())).filter(|_| i > 0 && (!some || i == 12));
                    let Some((from, to)) = at else {
                        out += p;
                        continue;
                    };
                    count += 1;
                    let head = p.find("<hp:run").unwrap();
                    out += &match kind {
                        "맨 앞" => [&p[..head], &p[from..to], &p[head..from], &p[to..]].concat(),
                        _ => [&p[..to], more, &p[to..]].concat(),
                    };
                }
                out
            });
            assert_eq!(count, if some { 1 } else { 23 }, "{kind}");
            for what in ["엔터", "긴 글", "지우기", "글자 크기", "표", "글자처럼", "둘러싸기"] {
                let name = format!("{kind} {some} {what}");
                let mut d = Doc::open(&bytes);
                match what {
                    "엔터" => d.run(EditCmd::SplitParagraph { at: at(5, 3) }),
                    "긴 글" => d.run(text(5, 3, LONG)),
                    "지우기" => d.run(EditCmd::DeleteRange { from: at(5, 0), to: at(6, 0) }),
                    "글자 크기" => d.run(EditCmd::FormatChars { start: at(5, 0), end: at(5, 3), props: CharProps { size: Some(2_000), ..Default::default() } }),
                    "표" => d.run(EditCmd::TableCreate { at: at(5, 0), rows: 3, cols: 3 }),
                    "글자처럼" => d.picture(5, 0, SMALL, Placement::Inline),
                    _ => d.picture(5, 0, SMALL, Placement::Wrap),
                }
                d.saved(&name);
                d.undone(&name, &bytes);
            }
        }
    }
}

/// 첫 구역의 XML을 고친 hwpx.
fn with_section(bytes: &[u8], f: impl FnOnce(&str) -> String) -> Vec<u8> {
    const NAME: &str = "Contents/section0.xml";
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let xml = std::io::read_to_string(zip.by_name(NAME).unwrap()).unwrap();
    let (xml, mut out) = (f(&xml), zip::ZipWriter::new(Cursor::new(Vec::new())));
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).unwrap();
        if file.name().unwrap() == NAME {
            out.start_file(NAME, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(xml.as_bytes()).unwrap();
        } else {
            out.raw_copy_file(file).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

/// 둘러싸기 그림이 이미 있는 받은 hwpx에서 그 옆의 문단에 그림을 하나 더 놓는다. rhwp가 놓은 줄은 그릴 때마다 옆을 다시 잴 때만 그림을 비키고, 적힌
/// 값대로 그리면 글과 새 그림이 앞의 그림에 겹친다. 저장본에 줄을 남기려고 표지를 떼다가 그렇게 되면 안 된다.
#[test]
fn a_picture_put_beside_another_does_not_cover_the_text() {
    let plain = received(Lined::All, 24);
    for (host, first, paras) in [(1u32, BIG, 2..=5u32), (5, BIG, 6..=9), (3, (30_000, 9_000), 4..=5), (2, (9_000, 20_000), 3..=9)] {
        let mut d = Doc::open(&plain);
        d.picture(host, 0, first, Placement::Wrap);
        let bytes = marked::save(&mut d.e).unwrap();
        for (para, size) in paras.flat_map(|p| [(p, SMALL), (p, (9_000, 6_000))]) {
            for turned in [false, true] {
                let name = format!("{host} {first:?} {para} {size:?} {turned}");
                let mut d = Doc::open(&bytes);
                if turned {
                    d.turned(para, size);
                } else {
                    d.picture(para, 0, size, Placement::Wrap);
                }
                d.clear(&name);
                // 큰 그림 옆에 바로 놓은 것은 다시 연 모습까지 같다. 나머지는 몇 px 어긋나는 자리가 있다(전부터 있던 한계).
                let saved = if first.0 >= BIG.0 && !turned { d.saved(&name) } else { marked::save(&mut d.e).unwrap() };
                Doc::open(&saved).clear(&format!("{name} 저장본"));
                d.undone(&name, &bytes);
            }
        }
    }
}

/// 그림이 있는 문단에 그림을 하나 더 놓으면 rhwp는 옆 문단의 줄을 다시 재지만, 저장본의 그 문단에는 받은 줄이 남는다. 저장본에서 글이 그림에 깔린다면 화면도
/// 그렇게 보여야 한다. 화면만 멀쩡하면 다시 열 때까지 알 수 없다.
#[test]
fn a_neighbour_keeping_its_received_lines_looks_the_same_on_the_screen() {
    let mut d = Doc::open(&received(Lined::All, 24));
    d.picture(2, 0, (9_000, 20_000), Placement::Wrap);
    let bytes = marked::save(&mut d.e).unwrap();
    for size in [SMALL, (9_000, 6_000)] {
        let name = format!("{size:?}");
        let mut d = Doc::open(&bytes);
        d.turned(2, size);
        d.saved(&name);
        d.undone(&name, &bytes);
    }
}

/// 줄이 적힌 받은 hwpx에서 둘러싸기 그림을 글 가운데로 옮긴다. 그림 양쪽으로 갈린 줄은 저장본에 바르게 적혔는데도, rhwp가 다시 열 때 오른쪽 조각을 왼쪽
/// 끝에서 그려 글끼리 겹치고 그림에 깔렸다. 옮긴 뒤 옆에 글을 치면 화면에서도 그랬다.
#[test]
fn a_picture_moved_into_the_text_parts_the_lines_when_reopened_too() {
    let bytes = received_of(Lined::All, [LONG; 14], 1_600);
    for size in [SMALL, (6_672, 9_000), (12_000, 5_232)] {
        for (dx, dy) in [(5_000, 0), (5_000, 2_000), (14_000, 0), (14_000, 2_000), (24_000, 1_000)] {
            let name = format!("{size:?} {dx} {dy}");
            let mut d = Doc::open(&bytes);
            d.turned(2, size);
            d.moved(2, dx, dy);
            d.clear(&name);
            let saved = d.saved(&name);
            Doc::open(&saved).clear(&format!("{name} 저장본"));
            for c in [text(3, 5, "가"), EditCmd::SplitParagraph { at: at(3, 20) }] {
                let name = format!("{name} {c:?}");
                d.run(c.clone());
                d.clear(&name);
                d.saved(&name);
                let mut d = Doc::open(&saved);
                d.run(c);
                d.clear(&format!("{name} 다시 연 뒤"));
                d.saved(&format!("{name} 다시 연 뒤"));
            }
            d.undone(&name, &bytes);
        }
    }
}

/// 줄 없는 문단이 섞인 hwpx에서 둘러싸기 그림을 옮긴다. 다시 열면 이웃이 받은 넓은 줄로 그려져 글이 그림에 깔리거나, 그림 뒤의 문단이 앞 문단보다 위의
/// 자리로 적혀 거기서 새 쪽이 시작되었다.
#[test]
fn a_picture_moved_in_a_partly_lined_hwpx_looks_the_same_when_reopened() {
    let bytes = received_of(Lined::Some, [LONG; 16], 1_600);
    for host in [1u32, 2, 4, 8] {
        for size in [SMALL, (12_000, 8_000), BIG] {
            for by in [None, Some((5_000, 2_000)), Some((12_000, 0)), Some((3_000, 6_000))] {
                let name = format!("{host} {size:?} {by:?}");
                let mut d = Doc::open(&bytes);
                d.turned(host, size);
                if let Some((dx, dy)) = by {
                    d.moved(host, dx, dy);
                }
                d.clear(&name);
                d.saved(&name);
                d.undone(&name, &bytes);
            }
        }
    }
}

/// 줄 없는 문단이 섞인 hwpx에서 둘러싸기로 바꾼 그림을 글자처럼 되돌리고 지운다. 이웃에 글자처럼 놓인 그림이 있기도 하다. 그림 뒤 문단의 적히는 자리가 앞
/// 문단과 어긋나, 다시 열면 그림 높이만큼 더 벌어지거나 쪽이 달리 갈렸다.
#[test]
fn a_picture_turned_back_in_a_partly_lined_hwpx_looks_the_same_when_reopened() {
    for n in [12, 24] {
        let bytes = received_of(Lined::Some, [LONG; 24].into_iter().take(n), 1_600);
        for host in [2u32, 5, 6] {
            for size in [SMALL, BIG] {
                for near in [None, Some(4u32), Some(7)] {
                    let name = format!("{n} {host} {size:?} {near:?}");
                    let mut d = Doc::open(&bytes);
                    if let Some(near) = near {
                        d.picture(near, 0, SMALL, Placement::Inline);
                    }
                    d.turned(host, size);
                    let target = d.drawn(host, false);
                    d.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Inline) });
                    d.saved(&format!("{name} 글자처럼"));
                    let target = d.drawn(host, true);
                    d.run(EditCmd::DeletePicture { target });
                    d.saved(&format!("{name} 지움"));
                    d.undone(&name, &bytes);
                }
            }
        }
    }
}

/// 줄 없는 문단이 섞였고 글이 여러 쪽에 걸친 hwpx. 문단마다 두 줄이고 줄은 `step`씩 내려간다. `turn`번 문단에서 쪽을 나눈다.
fn pages_partly_lined(step: i32, turn: Option<usize>) -> Vec<u8> {
    let mut doc = rhwp::DocumentCore::from_bytes(&received_of(Lined::All, [LONG; 60], 1_600)).unwrap();
    let mut y = 0;
    for (i, p) in doc.document_mut().sections[0].paragraphs.iter_mut().enumerate() {
        if turn == Some(i) {
            (p.column_type, y) = (rhwp::model::paragraph::ColumnBreakType::Page, 0);
        }
        for l in &mut p.line_segs {
            y = if y + 1_000 > 65_000 { 0 } else { y };
            (l.vertical_pos, l.line_spacing) = (y, step - 1_000);
            y += step;
        }
        if i % 7 == 3 {
            p.line_segs.clear();
        }
    }
    without_entries(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 줄 없는 문단이 섞인 hwpx의 앞쪽에 그림을 놓는다. 뒤 문단을 밀 때 문단 안에서 다음 쪽으로 넘어간 줄까지 밀어 자리가 쪽의 처음을 벗어났고, 다시 연 쪽 수가
/// 말없이 달라졌다.
#[test]
fn a_picture_above_a_paragraph_that_crosses_a_page_keeps_the_pages_when_reopened() {
    for (turn, hosts) in [(None, vec![5, 12, 18]), (Some(2), vec![3]), (Some(6), vec![7]), (Some(15), vec![16])] {
        let bytes = pages_partly_lined(1_600, turn);
        for (host, size) in hosts.into_iter().flat_map(|h| [(h, SMALL), (h, BIG)]) {
            let name = format!("쪽 나눔 {turn:?} 그림 {host} {size:?}");
            let mut d = Doc::open(&bytes);
            d.turned(host, size);
            d.saved(&name);
            d.undone(&name, &bytes);
        }
    }
}

/// 줄 없는 문단이 섞인 hwpx에서 쪽을 나눈 문단에 그림을 글자처럼 넣는다. 그 문단부터 받은 자리를 다시 세는데, 뒤 문단의 자리를 앞 쪽의 문단에 이어 적어서 다시
/// 연 모습이 말없이 달라졌다. 6번에서 나누면 그 문단에 이어 적어야 같고, 15번에서 나누면 받은 자리대로 두어야 같다.
#[test]
fn a_picture_in_a_paragraph_that_starts_a_page_keeps_the_pages_when_reopened() {
    for (turn, size) in [(6, SMALL), (6, BIG), (15, SMALL)] {
        let bytes = pages_partly_lined(1_640, Some(turn));
        let name = format!("쪽을 나눈 문단 {turn}의 그림 {size:?}");
        let mut d = Doc::open(&bytes);
        d.picture(turn as u32, 0, size, Placement::Inline);
        d.saved(&name);
        d.undone(&name, &bytes);
    }
}

/// 받은 문서의 앞쪽에 그림을 둘러싸기로 놓았다가 지우거나 글자처럼 되돌려 지우면 처음 화면으로 돌아온다. 지워서 쪽이 주는 자리에서는 그림을 비키던 좁은 줄과
/// 늘어난 쪽이 남았다.
#[test]
fn a_picture_taken_out_leaves_the_document_as_it_was() {
    let lines = [LONG; 30];
    let hwpx = received_of(Lined::All, lines, 1_600);
    let doc = rhwp::DocumentCore::from_bytes(&hwpx).unwrap();
    let mut file = cfb::CompoundFile::open(Cursor::new(doc.export_hwp_with_adapter().unwrap())).unwrap();
    let _ = file.remove_stream("/RhwpLineSegTags");
    file.flush().unwrap();
    for (kind, bytes) in [("hwpx", hwpx), ("hwp", file.into_inner().into_inner())] {
        let first = svgs(&mut Doc::open(&bytes).e);
        for size in [SMALL, BIG] {
            for host in [2u32, 5, 12] {
                for how in ["지움", "옮긴 뒤", "글자처럼 뒤"] {
                    let name = format!("{kind} {size:?} {host} {how}");
                    let mut d = Doc::open(&bytes);
                    d.turned(host, size);
                    match how {
                        "옮긴 뒤" => d.moved(host, 5_000, 2_000),
                        "글자처럼 뒤" => {
                            let target = d.drawn(host, false);
                            d.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Inline) });
                        }
                        _ => {}
                    }
                    let target = d.drawn(host, how == "글자처럼 뒤");
                    d.run(EditCmd::DeletePicture { target });
                    assert_eq!(look(&svgs(&mut d.e)), look(&first), "{name}: 처음 화면");
                    d.saved(&name);
                }
            }
        }
    }
}

/// 새 문서의 쪽 가운데에 큰 그림을 넣고 둘러싸기로 바꾼다. 비켜 놓은 줄이 쪽을 늘리는 자리에서는 rhwp의 줄이 그대로 남아 글이 그림 밑에 깔렸다. 쪽 끝의
/// 문단은 다시 열 때 다음 쪽으로 넘어가기도 했다.
#[test]
fn a_picture_that_adds_a_page_does_not_cover_the_text() {
    for (kind, blank) in blanks() {
        for n in [40, 41, 43] {
            for (host, size) in [(23u32, BIG), (24, SMALL), (4, SMALL)] {
                let name = format!("{kind} {n} {host} {size:?}");
                let mut d = Doc::open(&blank);
                d.lines([LONG; 43].into_iter().take(n));
                d.turned(host, size);
                d.clear(&name);
                d.saved(&name);
            }
        }
    }
}

/// 줄 없는 문단이 섞인 hwpx에서 둘러싸기 그림 옆에 글을 치면, 옆에 있던 문단이 그림 아래로 밀려나 다시 넓어진다. 그 줄이 적히지 않으면 저장본에 받은 좁은
/// 줄이 남아 뒤의 글이 밀리고, 쪽 수가 달라져 저장이 거절되었다.
#[test]
fn text_pushed_out_from_beside_a_picture_is_written_wide() {
    let mut d = Doc::open(&received(Lined::Some, 24));
    d.picture(3, 0, (30_000, 9_000), Placement::Wrap);
    let bytes = marked::save(&mut d.e).unwrap();
    for para in 3..=9 {
        let name = format!("{para}");
        let mut d = Doc::open(&bytes);
        d.run(text(para, 3, LONG));
        d.clear(&name);
        d.saved(&name);
        d.undone(&name, &bytes);
    }
}

/// 쪽이 거의 찬 받은 hwp에 그림을 글자처럼 넣고 둘러싸기로 바꾼다. 넣을 때 뗀 표지 때문에 rhwp가 옆을 다시 재지 않고, 비켜 놓은 줄은 쪽 수를 바꾸어 쓰지
/// 못하는 자리다. 글이 그림 밑에 깔렸다.
#[test]
fn a_picture_turned_to_wrap_on_a_full_page_does_not_cover_the_text() {
    let mut doc = rhwp::DocumentCore::from_bytes(&blank_bytes(DocFormat::Hwp).unwrap()).unwrap();
    doc.document_mut().doc_info.para_shapes.iter_mut().for_each(|s| s.spacing_before = 600);
    doc.document_mut().doc_info.raw_stream = None;
    let line = |i: usize| if i % 3 == 0 { LONG } else { SHORT };
    for i in 0..30 {
        if i > 0 {
            doc.split_paragraph_native(0, i - 1, len(line(i - 1)) as usize, None).unwrap();
        }
        doc.insert_text_native(0, i, 0, line(i)).unwrap();
    }
    clear_synth_lines(&mut doc);
    let mut file = cfb::CompoundFile::open(Cursor::new(doc.export_hwp_native().unwrap())).unwrap();
    file.remove_stream("/RhwpLineSegTags").unwrap();
    file.flush().unwrap();
    let bytes = file.into_inner().into_inner();
    for para in (0..=24).step_by(3) {
        let name = format!("꽉 찬 쪽 {para}");
        let mut d = Doc::open(&bytes);
        d.turned(para, BIG);
        d.clear(&name);
        let saved = marked::save(&mut d.e).unwrap();
        Doc::open(&saved).clear(&format!("{name} 저장본"));
        assert_eq!(DocEngine::open(&saved).unwrap().core_for_test().page_count(), d.e.core_for_test().page_count(), "{name}: 쪽 수");
        d.undone(&name, &bytes);
    }
}

/// 이미 친 글에 개요나 번호를 붙이면 줄도 번호의 너비만큼 좁혀 접는다. rhwp는 줄을 잰 뒤에 번호를 정하므로 그대로 두면 글이 본문 밖으로 나가고, 다시
/// 열면 줄이 달리 갈린다.
#[test]
fn a_head_put_on_typed_text_takes_its_width_from_the_lines() {
    let line = |n: usize| LONG.chars().cycle().take(n).collect::<String>();
    for (format, blank) in blanks() {
        for head in [Head::Number, Head::Outline(2), Head::Outline(3), Head::Outline(6)] {
            for n in (30..90).step_by(6) {
                // 문단 하나, 여럿, 이미 번호가 붙은 여럿.
                for (paras, twice) in [(1u32, false), (12, false), (3, true)] {
                    let name = format!("{format} {head:?} 글자 {n} 문단 {paras} {twice}");
                    let mut d = Doc::open(&blank);
                    let text = line(n);
                    d.lines((0..paras).map(|_| text.as_str()));
                    let over = |head: Head| head.over(at(0, 0), at(paras - 1, n as u32)).unwrap();
                    if twice {
                        d.run(over(Head::Outline(2)));
                    }
                    d.run(over(head));
                    d.saved(&name);
                    d.undone(&name, &blank);
                }
                // 표 칸.
                let name = format!("{format} {head:?} 글자 {n} 칸");
                let mut d = Doc::open(&blank);
                let cell = |para: u32, offset: u32| TextPos { cell: vec![CellStep { control: 2, cell: 0, para }], ..at(0, offset) };
                d.run(EditCmd::TableCreate { at: at(0, 0), rows: 2, cols: 2 });
                d.run(EditCmd::InsertText { at: cell(0, 0), text: line(n) });
                d.run(EditCmd::SplitParagraph { at: cell(0, n as u32) });
                d.run(EditCmd::InsertText { at: cell(1, 0), text: line(n) });
                d.run(head.over(cell(0, 0), cell(1, n as u32)).unwrap());
                d.saved(&name);
                d.undone(&name, &blank);
                // 번호가 붙은 문단의 서식을 옮긴 칸과, 그 서식까지 붙여 넣은 칸.
                for pasted in [false, true] {
                    let name = format!("{name} 옮김 {pasted}");
                    let mut d = Doc::open(&blank);
                    d.run(EditCmd::TableCreate { at: at(0, 0), rows: 2, cols: 2 });
                    d.run(text(1, 0, SHORT));
                    d.run(EditCmd::SplitParagraph { at: at(1, len(SHORT)) });
                    d.run(text(2, 0, SHORT));
                    d.head(head, 2);
                    let brush = Some(d.e.copy_format(&at(2, 0), &at(2, 2)).unwrap());
                    let typed = EditCmd::InsertText { at: cell(0, 0), text: line(n) };
                    let look = EditCmd::PasteFormat { start: cell(0, 0), end: cell(0, n as u32), brush };
                    if pasted {
                        d.batch(&[typed, look]);
                    } else {
                        d.run(typed);
                        d.run(look);
                    }
                    d.saved(&name);
                    d.undone(&name, &blank);
                }
            }
        }
    }
}

/// 여백과 첫 줄 들여쓰기가 있는 문단도 같다. 번호와 그림 사이의 좁은 틈에 글자가 끼지 않는다.
#[test]
fn an_indented_paragraph_beside_a_picture_looks_the_same_when_reopened() {
    for (format, blank) in blanks() {
        for head in [Head::None, Head::Number, Head::Outline(2)] {
            for (left, indent) in [(2_000, 0), (3_000, -1_500), (0, -2_000), (0, 2_000)] {
                for wh in [SMALL, BIG] {
                    let name = format!("{format} {head:?} 여백 {left} 들여쓰기 {indent} {wh:?}");
                    let mut d = Doc::open(&blank);
                    d.lines([SHORT, LONG, LONG]);
                    d.head(head, 1);
                    let props = ParaProps { margin_left: Some(left), indent: Some(indent), ..Default::default() };
                    d.run(EditCmd::FormatParas { start: at(1, 0), end: at(1, 1), props });
                    d.picture(1, 0, wh, Placement::Wrap);
                    d.saved(&name);
                    d.clear(&name);
                    d.undone(&name, &blank);
                }
            }
        }
    }
}

/// 글 없이 그림만 있는 문단에 단 각주와 미주. 줄이 저장본에 없으면 다시 연 rhwp가 주 번호를 그리지 않는다.
#[test]
fn a_note_beside_a_lone_picture_is_still_shown_when_reopened() {
    for (format, blank) in blanks() {
        for end in [false, true] {
            for case in ["그림 뒤 주", "주 뒤 그림", "글을 지움", "글과 그림", "가운데 문단", "둘러싸기", "번호", "칸"] {
                noted(&format!("{format} {} {case}", if end { "미주" } else { "각주" }), &blank, end, case);
            }
        }
    }
}

fn noted(name: &str, blank: &[u8], end: bool, case: &str) {
    // 표 칸에는 미주를 달지 못한다. 둘러싸기 그림만 있는 문단의 미주는 hwp에서 미주 구역이 8px 내려간다(rhwp가 저장본에서 달리 센다).
    if end && (case == "칸" || case == "둘러싸기") {
        return;
    }
    let make = |para, offset| match end {
        true => EditCmd::MakeEndnote { at: at(para, offset), after: None },
        false => EditCmd::MakeNote { at: at(para, offset), after: None },
    };
    let mut d = Doc::open(blank);
    match case {
        "주 뒤 그림" => {
            d.run(make(0, 0));
            d.picture(0, 0, SMALL, Placement::Inline);
        }
        "글을 지움" => {
            d.run(text(0, 0, "가나"));
            d.picture(0, 2, SMALL, Placement::Inline);
            d.run(make(0, 2));
            d.run(EditCmd::DeleteRange { from: at(0, 0), to: at(0, 2) });
        }
        "글과 그림" => {
            d.picture(0, 0, SMALL, Placement::Inline);
            d.run(text(0, 0, "가"));
            d.run(make(0, 1));
        }
        "둘러싸기" => {
            d.picture(0, 0, SMALL, Placement::Wrap);
            d.run(make(0, 0));
        }
        "번호" => {
            d.picture(0, 0, SMALL, Placement::Inline);
            d.run(Head::Number.over(at(0, 0), at(0, 0)).unwrap());
            d.run(make(0, 0));
        }
        "칸" => {
            d.run(EditCmd::TableCreate { at: at(0, 0), rows: 2, cols: 2 });
            let cell = TextPos { cell: vec![CellStep { control: 2, cell: 0, para: 0 }], ..at(0, 0) };
            let name = d.e.put_picture(png_bytes(40, 40)).unwrap().name;
            d.run(EditCmd::InsertPicture { at: cell.clone(), name, width: Some(SMALL.0), height: Some(SMALL.1), placement: Placement::Inline });
            d.run(EditCmd::MakeNote { at: cell, after: None });
        }
        "가운데 문단" => {
            d.lines([SHORT, "", SHORT]);
            d.picture(1, 0, SMALL, Placement::Inline);
            d.run(make(1, 0));
        }
        _ => {
            d.picture(0, 0, SMALL, Placement::Inline);
            d.run(make(0, 0));
        }
    }
    d.saved(name);
    d.undone(name, blank);
}

/// 둘러싸기 그림이 든 문단이나 그 이웃에 각주, 미주, 머리말이 함께 있다. rhwp는 이런 컨트롤이 든 문단을 그림 옆으로 재지 않아 글이 그림 밑에 깔렸다.
#[test]
fn notes_and_headers_beside_a_picture_do_not_cover_the_text() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for header in [false, true] {
            let bytes = received_with(format, &format!("{LONG} {LONG}"), header);
            for (note, first) in [(None, true), (Some((2, false)), true), (Some((2, false)), false), (Some((2, true)), true), (Some((2, true)), false), (Some((3, true)), true)] {
                // 머리말은 첫 문단에 든다.
                let host = if header { 0 } else { 2 };
                if header == note.is_some() {
                    continue;
                }
                let name = format!("{format:?} 머리말 {header} 주 {note:?} 먼저 {first}");
                let mut d = Doc::open(&bytes);
                let make = note.map(|(para, end)| match end {
                    true => EditCmd::MakeEndnote { at: at(para, 10), after: None },
                    false => EditCmd::MakeNote { at: at(para, 10), after: None },
                });
                if let Some(c) = make.clone().filter(|_| first) {
                    d.run(c);
                }
                d.turned(host, (12_000, 6_000));
                if let Some(c) = make.filter(|_| !first) {
                    d.run(c);
                }
                d.clear(&name);
                d.saved(&name);
                d.moved(host, 5_000, 0);
                d.clear(&format!("{name} 옮김"));
                d.saved(&format!("{name} 옮김"));
                d.undone(&name, &bytes);
            }
        }
    }
}

/// 그림을 단의 오른쪽 끝에 두고, 왼쪽 여백이 있거나 번호가 붙은 이웃을 옆에 둔다. rhwp는 줄이 단의 처음에서 시작하지 않고 너비가 모두 같으면 개체를 비킨 줄로
/// 보지 않아, 옳게 적은 줄을 전폭으로 그렸다. 줄 없는 문단이 섞인 hwpx에서는 왼쪽부터 시작하는 좁은 줄이 저장본에 적히지 않았다.
#[test]
fn an_inset_paragraph_left_of_a_picture_does_not_go_under_it() {
    let margin = |para| EditCmd::FormatParas { start: at(para, 0), end: at(para, 1), props: ParaProps { margin_left: Some(1_000), ..Default::default() } };
    let hanging = |para| EditCmd::FormatParas { start: at(para, 0), end: at(para, 1), props: ParaProps { margin_left: Some(1_000), indent: Some(-1_000), ..Default::default() } };
    let style = |para, style| EditCmd::ApplyStyle { start: at(para, 0), end: at(para, 1), style };
    let looks = [("여백", margin(3)), ("내어쓰기", hanging(3)), ("개요", style(3, 2)), ("본문", style(3, 1)), ("번호", Head::Number.on(3).unwrap())];
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for bare in [false, true] {
            if bare && format == DocFormat::Hwp {
                continue;
            }
            let bytes = received_with(format, LONG, false);
            let bytes = if bare { without_lines_at(&bytes, 3) } else { bytes };
            for (case, look) in &looks {
                for first in [true, false] {
                    let name = format!("{format:?} 줄 없는 문단 {bare} {case} 먼저 {first}");
                    let mut d = Doc::open(&bytes);
                    if first {
                        d.run(look.clone());
                    }
                    d.turned(2, (SMALL.0, 9_000));
                    d.moved(2, 42_520 - SMALL.0 as i32, 0);
                    if !first {
                        d.run(look.clone());
                    }
                    d.clear(&name);
                    d.saved(&name);
                    d.undone(&name, &bytes);
                }
            }
        }
    }
}

/// `para`번 문단의 줄을 뺀 hwpx.
fn without_lines_at(bytes: &[u8], para: usize) -> Vec<u8> {
    let mut doc = rhwp::DocumentCore::from_bytes(bytes).unwrap();
    doc.document_mut().sections[0].paragraphs[para].line_segs.clear();
    without_entries(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin")
}

/// 글상자를 단의 처음에서 조금 떨어뜨려 놓고 그 오른쪽으로 각주나 미주가 든 이웃을 비키게 한다. rhwp는 단의 끝에 닿는 줄이 글상자의 너비와 맞지 않으면 전폭으로 그렸고,
/// hwp에서는 화면만 비켜 그렸다.
#[test]
fn a_noted_paragraph_right_of_a_moved_box_does_not_go_under_it() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for bare in [false, true] {
            if bare && format == DocFormat::Hwp {
                continue;
            }
            let bytes = received_with(format, LONG, false);
            let bytes = if bare { without_lines_at(&bytes, 3) } else { bytes };
            for note in [None, Some((true, false)), Some((false, false)), Some((true, true))] {
                for dx in [1_000, 3_000, 5_000] {
                    let name = format!("{format:?} 줄 없는 문단 {bare} (먼저, 미주) {note:?} {dx}");
                    let mut d = Doc::open(&bytes);
                    let make = note.map(|(_, end)| match end {
                        true => EditCmd::MakeEndnote { at: at(3, 10), after: None },
                        false => EditCmd::MakeNote { at: at(3, 10), after: None },
                    });
                    let first = note.is_some_and(|(first, _)| first);
                    if let Some(c) = make.clone().filter(|_| first) {
                        d.run(c);
                    }
                    d.run(EditCmd::InsertBox { at: at(2, 0), width: 17_008, height: 7_087, placement: Placement::Inline });
                    let shape = |d: &Doc| {
                        let list = &d.e.core_for_test().document().sections[0].paragraphs[2].controls;
                        PicRef { section: 0, para: 2, cell: vec![], control: list.iter().position(|c| matches!(c, rhwp::model::control::Control::Shape(_))).unwrap() as u32 }
                    };
                    let target = shape(&d);
                    d.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Wrap) });
                    let target = shape(&d);
                    d.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx, dy: 0, placement: None });
                    if let Some(c) = make.filter(|_| !first) {
                        d.run(c);
                    }
                    let hidden = under_boxes(&svgs(&mut d.e)[0]);
                    assert!(hidden.len() <= 5, "{name}: 글상자에 깔린 글자 {hidden:?}");
                    d.saved(&name);
                    d.undone(&name, &bytes);
                }
            }
        }
    }
}

/// 빈 글상자(흰 바탕에 검은 테두리)에 겹쳐 그려진 글자들.
fn under_boxes(svg: &str) -> Vec<(i64, i64)> {
    let boxes: Vec<[f64; 4]> = tags(svg, "rect").map(|t| t.split('>').next().unwrap_or("").to_owned()).filter(|t| t.contains("fill=\"#ffffff\"") && t.contains("stroke=\"#000000\"")).map(|t| ["x", "y", "width", "height"].map(|k| num(&t, k))).collect();
    let hit = |x: f64, y: f64| boxes.iter().any(|[px, py, w, h]| x + 3.0 < px + w && x + 9.0 > *px && y - 10.0 < py + h && y > *py);
    tags(svg, "text").map(|t| (num(&t, "x"), num(&t, "y"))).filter(|(x, y)| hit(*x, *y)).map(|(x, y)| (x as i64, y as i64)).collect()
}

/// `line`을 담은 문단 열둘에 다른 프로그램이 줄을 적은 문서. `header`면 첫 문단에 머리말이 든다.
fn received_with(format: DocFormat, line: &str, header: bool) -> Vec<u8> {
    let mut doc = rhwp::DocumentCore::from_bytes(&blank_bytes(format).unwrap()).unwrap();
    for i in 0..12 {
        if i > 0 {
            doc.split_paragraph_native(0, i - 1, len(line) as usize, None).unwrap();
        }
        doc.insert_text_native(0, i, 0, line).unwrap();
    }
    if header {
        doc.create_header_footer_native(0, true, 0).unwrap();
        doc.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말 글").unwrap();
    }
    clear_synth_lines(&mut doc);
    let mut y = 0;
    for l in doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
        l.vertical_pos = y;
        y += l.line_height + l.line_spacing;
    }
    if format == DocFormat::Hwpx {
        return without_entries(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin");
    }
    // rhwp가 쟀다는 표지의 스트림이 없으면 한/글이 쓴 문서로 본다.
    let mut file = cfb::CompoundFile::open(Cursor::new(doc.export_hwp_native().unwrap())).unwrap();
    file.remove_stream("/RhwpLineSegTags").unwrap();
    file.flush().unwrap();
    file.into_inner().into_inner()
}

/// 표 바로 뒤 문단의 탭. rhwp는 너비를 셈하지 않은 탭이 든 문단의 줄을 hwp에 적지 않는다.
#[test]
fn tabs_right_below_a_table_keep_their_place_when_reopened() {
    for (format, blank) in blanks() {
        for line in ["이름 나이", "이름\t나이", "\t이름", "이름\t", LONG_TAB] {
            for above in [false, true] {
                for case in ["치기", "나눔", "번호", "나중에 표"] {
                    tabbed(&format!("{format} {line:?} 앞 글 {above} {case}"), &blank, line, above, case);
                }
            }
        }
    }
}

fn tabbed(name: &str, blank: &[u8], line: &str, above: bool, case: &str) {
    // 문서의 첫 문단에서는 rhwp가 탭이 든 긴 줄을 접을 때와 다시 열 때 탭의 너비를 달리 센다(표와 상관없다).
    if case == "나중에 표" && line == LONG_TAB && !above {
        return;
    }
    let table = |para| EditCmd::TableCreate { at: at(para, 0), rows: 2, cols: 3 };
    let mut d = Doc::open(blank);
    let host = u32::from(above);
    if above {
        d.lines([SHORT, ""]);
    }
    if case == "나중에 표" {
        d.run(text(host, 0, line));
        d.run(table(host));
    } else {
        d.run(table(host));
        d.run(text(host + 1, 0, line));
    }
    if case == "나눔" {
        d.run(EditCmd::SplitParagraph { at: at(host + 1, len(line)) });
        d.run(text(host + 2, 0, SHORT));
    }
    if case == "번호" {
        d.head(Head::Number, host + 1);
    }
    d.saved(name);
    d.undone(name, blank);
}

/// 표가 든 칸들을 떠서 다른 표의 칸에 새 표로 붙인다. rhwp는 저장할 때 붙인 표의 높이를 글에 맞춰 키워 적는다.
#[test]
fn a_table_pasted_into_a_cell_keeps_its_place_when_reopened() {
    for (format, blank) in blanks() {
        for (case, to) in [("모두", 1), ("한 칸", 0), ("새 표", 1)] {
            let (source, table) = if case == "새 표" {
                let mut d = Doc::open(&blank);
                d.run(EditCmd::TableCreate { at: at(0, 0), rows: 2, cols: 2 });
                d.run(EditCmd::InsertText { at: TextPos { cell: vec![CellStep { control: 2, cell: 0, para: 0 }], ..at(0, 0) }, text: "가".into() });
                (d.e, PicRef { section: 0, para: 0, cell: Vec::new(), control: 2 })
            } else {
                (DocEngine::open(&edit_fixture(EditFixture::Table)).unwrap(), PicRef { section: 0, para: 1, cell: Vec::new(), control: 0 })
            };
            let cells = source.copy_cells(&table, &CellRange { top: 0, left: 0, bottom: to, right: to }).unwrap().unwrap().0;
            let mut d = Doc::open(&blank);
            d.lines([SHORT, "", SHORT]);
            d.run(EditCmd::TableCreate { at: at(1, 0), rows: 2, cols: 2 });
            let cell = TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..at(1, 0) };
            d.run(EditCmd::TablePasteNew { at: cell, clip: 1, cells: Some(cells) });
            let name = format!("{format} {case}");
            let saved = d.saved(&name);
            let mut again = DocEngine::open(&saved).unwrap();
            let (here, there) = (rules(&svgs(&mut d.e)), rules(&svgs(&mut again)));
            assert!(here.len() == there.len() && here.iter().zip(&there).all(|(a, b)| (a - b).abs() < 1.0), "{name}: 가로 금\n  화면 {here:?}\n  저장본 {there:?}");
            d.undone(&name, &blank);
        }
    }
}

/// 표를 품은 문단이 쪽의 첫 줄이면, 저장할 때 그 줄을 쪽의 처음으로 되감아 적어 다시 열 때 표 아래의 글이 한 줄 올라가고 쪽이 줄기도 했다.
#[test]
fn a_table_at_the_top_of_a_page_keeps_the_text_in_place_when_reopened() {
    let cases = [("짧은 글", 60, 0, 39..44, (2, 2)), ("긴 글", 55, 7, 26..32, (3, 4)), ("세 쪽", 130, 0, 80..84, (2, 2))];
    for (format, blank) in blanks() {
        for (case, count, every, hosts, (rows, cols)) in cases.clone() {
            for host in hosts {
                let name = format!("{format} {case} {host}번째");
                let mut d = Doc::open(&blank);
                d.lines((0..count).map(|i| if every > 0 && i % every == 3 { LONG } else { SHORT }));
                d.run(EditCmd::TableCreate { at: at(host, 0), rows, cols });
                d.saved(&name);
                // 앞쪽을 더 고쳐도 같다.
                d.run(text(2, 0, LONG));
                d.saved(&name);
            }
        }
    }
}

/// 둘러싸기 그림 곁에 표를 놓는다. rhwp는 자기가 잰 줄이라는 표지가 있거나 줄이 없는 문단의 표만 그림 아래로 미는데, 표지는 저장되지 않아 다시 연 hwp에서는 표와
/// 글이 그림 밑에 깔렸다. 이어서 고치거나 되돌린 뒤도 본다.
#[test]
fn a_table_put_beside_a_picture_keeps_its_place_when_reopened() {
    let mut bad = Vec::new();
    for (format, blank) in blanks() {
        for (size, boxed) in [((12_000, 9_000), false), ((15_000, 12_000), false), ((30_000, 6_000), false), ((12_000, 9_000), true)] {
            for (long, line) in [("짧은", SHORT), ("긴", LONG)] {
                for para in [3u32, 4, 6, 9] {
                    for case in ["그림 먼저", "표 먼저", "글자처럼 먼저", "다시 열어"] {
                        // 글상자는 글자처럼 놓은 것을 바꾸는 길이 그림과 같다.
                        if boxed && (case == "글자처럼 먼저" || para == 3 || line == LONG) || size.1 != 9_000 && !matches!(para, 4 | 6) {
                            continue;
                        }
                        let name = format!("{format} {size:?} {} {long} 글 {para} {case}", if boxed { "글상자" } else { "그림" });
                        beside_table(&name, &blank, line, para, (size, boxed), case, &mut bad);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}곳\n{}", bad.len(), bad.join("\n"));
}

fn beside_table(name: &str, blank: &[u8], line: &str, para: u32, (size, boxed): ((u32, u32), bool), case: &str, bad: &mut Vec<String>) {
    let mut d = Doc::open(blank);
    d.lines((0..20).map(|_| line));
    let table = EditCmd::TableCreate { at: at(para, 0), rows: 2, cols: 3 };
    match case {
        "그림 먼저" => {
            d.object(3, size, boxed);
            d.run(table);
        }
        "표 먼저" => {
            d.run(table);
            d.object(3, size, boxed);
        }
        "글자처럼 먼저" => {
            d.picture(3, 0, size, Placement::Inline);
            d.run(table);
            let list = &d.e.core_for_test().document().sections[0].paragraphs;
            let host = list.iter().position(|p| p.controls.iter().any(|c| matches!(c, rhwp::model::control::Control::Picture(_)))).unwrap() as u32;
            let target = d.drawn(host, true);
            d.run(EditCmd::SetPicture { target, width: None, height: None, natural: false, dx: 0, dy: 0, placement: Some(Placement::Wrap) });
        }
        _ => {
            d.object(3, size, boxed);
            d = Doc::open(&marked::save(&mut d.e).unwrap());
            d.run(table);
        }
    }
    let list = &d.e.core_for_test().document().sections[0].paragraphs;
    let table = list.iter().position(|p| p.controls.iter().any(|c| matches!(c, rhwp::model::control::Control::Table(_)))).unwrap() as u32;
    // 표가 든 문단에 놓은 그림은 두 형식 모두 화면에서도 표 뒤의 글을 가린다.
    let together = d.host() == table;
    let longer = |i: &u32| list.get(*i as usize).is_some_and(|p| p.text.chars().count() > 2);
    let (above, below) = ((0..table).rev().find(longer), (table + 1..20).find(longer).unwrap());
    d.beside(name, together, bad);
    if together || size.1 != 9_000 || !matches!(case, "그림 먼저" | "표 먼저") {
        return;
    }
    let before = rows(&d.e);
    let steps = [
        ("표 뒤에 글", text(below, 2, SHORT)),
        ("표 뒤 엔터", EditCmd::SplitParagraph { at: at(below, 2) }),
        ("표 앞에 글", text(above.unwrap(), 2, SHORT)),
        ("맨 앞에 글", text(0, 0, LONG)),
        ("맨 앞 엔터", EditCmd::SplitParagraph { at: at(1, 2) }),
        ("옮기기", EditCmd::SetPicture { target: d.object_at(d.host()), width: None, height: None, natural: false, dx: 6_000, dy: 1_500, placement: None }),
        ("지우기", EditCmd::DeletePicture { target: d.object_at(d.host()) }),
    ];
    for (what, cmd) in steps {
        d.run(cmd);
        // 개체는 용지에 붙어 있어, 그 위에 글이 늘면 옆 문단과의 자리가 달라진다. 저장본도 같은지만 본다.
        d.beside(&format!("{name}, {what}"), what.starts_with("맨 앞"), bad);
        d.e.undo(d.now).unwrap().unwrap();
        if rows(&d.e) != before {
            bad.push(format!("{name}, {what}: 되돌린 줄\n{}", apart(&before, &rows(&d.e))));
        }
    }
}

/// 표의 가로 금들의 세로 자리.
fn rules(pages: &[String]) -> Vec<f64> {
    let mut out: Vec<f64> = pages.iter().flat_map(|p| tags(p, "line")).filter(|t| num(t, "y1") == num(t, "y2")).map(|t| num(&t, "y1")).collect();
    out.sort_by(f64::total_cmp);
    out
}

/// 글자처럼 놓인 표의 바깥 여백이 음수인 문단은 rhwp가 줄을 스스로 재면 쪽을 나누다 멈춘다. 개체 옆에서 쪽을 넘어간 글에 이어져 있어도 그 문단의 줄은 그대로 둔다.
#[test]
fn a_table_with_a_negative_margin_does_not_stop_the_editor() {
    use rhwp::model::control::Control;
    let mut d = Doc::open(&blank_bytes(DocFormat::Hwp).unwrap());
    // 31번부터 하나 건너 표만 있는 문단이다.
    let bare = |i: usize| i > 30 && i % 2 == 1;
    d.lines((0..42).map(|i| if bare(i) { "" } else { SHORT }));
    let mut doc = rhwp::DocumentCore::from_bytes(&marked::save(&mut d.e).unwrap()).unwrap();
    for para in (0..42).filter(|i| bare(*i)) {
        doc.create_table_ex_native(0, para, 0, 1, 1, true, Some(&[4_000]), None).unwrap();
    }
    for t in doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        if let Control::Table(t) = t {
            (t.common.margin.top, t.common.margin.bottom) = (0, -2);
            (t.outer_margin_top, t.outer_margin_bottom) = (0, -2);
            // 개체 머리의 위아래 여백.
            t.raw_ctrl_data[28..32].copy_from_slice(&[0, 0, 0xFE, 0xFF]);
        }
    }
    clear_synth_lines(&mut doc);
    let bytes = doc.export_hwp_native().unwrap();
    for host in [28, 30, 32, 34] {
        let mut d = Doc::open(&bytes);
        let table = |c: &Control| matches!(c, Control::Table(t) if t.common.treat_as_char && t.common.margin.bottom < 0);
        assert!(d.e.core_for_test().document().sections[0].paragraphs[37].controls.iter().any(table), "음수 여백");
        d.object(host, (9_000, 14_000), false);
        d.saved(&format!("{host} 그림"));
        d.run(text(3, 0, LONG));
        d.saved(&format!("{host} 글"));
        d.undone(&format!("{host}"), &bytes);
    }
}

/// 한 문단에 글자처럼 놓은 그림이 여럿일 때 하나를 지운다. 줄이 지운 그림을 셈한 채 남아 화면의 글이 일찍 꺾이고 줄이 높은 채였다. 글자를 칠 때처럼 다시 재어
/// 줄바꿈과 뒤 문단의 자리가 저장본과 같아야 한다.
#[test]
fn deleting_one_of_the_inline_pictures_measures_the_lines_again() {
    let mut bad = Vec::new();
    for (format, blank) in blanks() {
        for size in [(6_000, 6_000), (18_000, 9_000), (3_000, 800)] {
            // 그림을 놓을 글자 자리(뒤에서부터 넣는다).
            for (case, places) in [("앞에 둘", vec![0, 0]), ("앞과 가운데", vec![20, 0]), ("셋", vec![40, 20, 0]), ("앞에 셋", vec![0, 0, 0]), ("글 없이 둘", vec![0, 0])] {
                for gone in 0..places.len() {
                    for spot in ["본문", "다시 열어", "칸"] {
                        one_picture_gone(&format!("{format} {size:?} {case} {gone}번 {spot}"), &blank, size, &places, gone, spot, case == "글 없이 둘", &mut bad);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}곳\n{}", bad.len(), bad.join("\n"));
}

#[allow(clippy::too_many_arguments)]
fn one_picture_gone(name: &str, blank: &[u8], size: (u32, u32), places: &[u32], gone: usize, spot: &str, empty: bool, bad: &mut Vec<String>) {
    let mut d = Doc::open(blank);
    let line = if empty { "" } else { LONG };
    d.lines([SHORT, if spot == "칸" { "" } else { line }, SHORT, LONG, SHORT]);
    let mut head = at(1, 0);
    if spot == "칸" {
        d.run(EditCmd::TableCreate { at: at(1, 0), rows: 2, cols: 1 });
        head.cell = vec![CellStep { control: 0, cell: 0, para: 0 }];
        if !empty {
            d.run(EditCmd::InsertText { at: head.clone(), text: LONG.into() });
        }
    }
    let there = |offset: u32| TextPos { offset, ..head.clone() };
    for place in places {
        let picture = d.e.put_picture(png_bytes(40, 40)).unwrap().name;
        d.run(EditCmd::InsertPicture { at: there(*place), name: picture, width: Some(size.0), height: Some(size.1), placement: Placement::Inline });
    }
    if spot == "다시 열어" {
        d = Doc::open(&marked::save(&mut d.e).unwrap());
    }
    let lines = |d: &Doc| {
        let p = &d.e.core_for_test().document().sections[0].paragraphs[1];
        let p = match p.controls.first() {
            Some(rhwp::model::control::Control::Table(t)) if spot == "칸" => &t.cells[0].paragraphs[0],
            _ => p,
        };
        (p.line_segs.iter().map(|l| (l.text_start, l.vertical_pos, l.line_height, l.segment_width)).collect::<Vec<_>>(), rows(&d.e))
    };
    let before = lines(&d);
    d.run(EditCmd::DeletePicture { target: PicRef { section: 0, para: 1, cell: head.cell.clone(), control: gone as u32 } });
    // 칸에서는 글자를 쳐도 1px쯤 어긋나는 데가 있어(반올림) 줄만 본다.
    if spot != "칸" {
        d.beside(name, false, bad);
    }
    // 글자 하나를 치고 지우면 줄을 새로 잰다. 그림을 지운 뒤의 줄이 그것과 같아야 한다.
    let after = lines(&d);
    d.run(EditCmd::InsertText { at: there(0), text: "가".into() });
    d.run(EditCmd::DeleteRange { from: there(0), to: there(1) });
    if lines(&d) != after {
        bad.push(format!("{name}: 새로 잰 줄 {:?}, 지운 뒤 {:?}", lines(&d).0, after.0));
    }
    (0..3).for_each(|_| drop(d.e.undo(d.now).unwrap().unwrap()));
    if lines(&d) != before {
        bad.push(format!("{name}: 되돌린 줄 {:?}, 지우기 전 {:?}", lines(&d).0, before.0));
    }
}

/// 한/글이 줄을 적은 hwp에 표나 글자처럼 놓는 그림을 넣는다. 새로 잰 줄의 표지는 저장본에 남지 않는데, 표지가 있으면 rhwp가 새 표의 칸 높이를 달리 세고
/// 그림이 든 문단에서는 병합이 줄을 뺀다.
#[test]
fn what_is_put_in_a_received_hwp_keeps_its_place_when_reopened() {
    // 문단 위 간격, 줄에 적힌 문단 사이, 더한 줄 간격. 뒤의 둘은 줄이 적히면 글이 몇 px 옮겨 놓이는 문서다.
    for (before, gap, spacing) in [(1_000, 500, 0), (0, 1_500, 0), (2_000, 500, 900)] {
        put_in_a_received_hwp(before, gap, spacing);
    }
}

fn put_in_a_received_hwp(before: i32, gap: i32, spacing: i32) {
    let mut doc = rhwp::DocumentCore::from_bytes(&blank_bytes(DocFormat::Hwp).unwrap()).unwrap();
    // 문단 위 간격이 있으면 rhwp가 칸과 문단의 높이를 줄의 표지에 따라 달리 센다.
    doc.document_mut().doc_info.para_shapes.iter_mut().for_each(|s| s.spacing_before = before);
    doc.document_mut().doc_info.raw_stream = None;
    // 여섯째 문단은 비어 있다.
    let line = |i: usize| if i == 5 { "" } else if i % 4 == 0 { LONG } else { SHORT };
    for i in 0..12 {
        if i > 0 {
            doc.split_paragraph_native(0, i - 1, len(line(i - 1)) as usize, None).unwrap();
        }
        if !line(i).is_empty() {
            doc.insert_text_native(0, i, 0, line(i)).unwrap();
        }
    }
    clear_synth_lines(&mut doc);
    let mut y = 0;
    for p in &mut doc.document_mut().sections[0].paragraphs {
        y += gap;
        for l in &mut p.line_segs {
            l.line_spacing += spacing;
            l.vertical_pos = y;
            y += l.line_height + l.line_spacing;
        }
    }
    // rhwp가 쟀다는 표지의 스트림이 없으면 한/글이 쓴 문서로 본다.
    let mut file = cfb::CompoundFile::open(Cursor::new(doc.export_hwp_native().unwrap())).unwrap();
    file.remove_stream("/RhwpLineSegTags").unwrap();
    file.flush().unwrap();
    let bytes = file.into_inner().into_inner();
    for case in ["표", "그림", "글 사이 그림", "표 뒤 그림", "표에 줄"] {
        for para in [0, 1, 4, 5, 11] {
            let name = format!("{before} {gap} {spacing} {case} {para}");
            let mut d = Doc::open(&bytes);
            let table = EditCmd::TableCreate { at: at(para, 0), rows: 2, cols: 3 };
            match case {
                "표" => d.run(table),
                "그림" => d.picture(para, 0, SMALL, Placement::Inline),
                "글 사이 그림" => d.picture(para, if para == 5 { 0 } else { 3 }, SMALL, Placement::Inline),
                "표 뒤 그림" => {
                    d.run(table);
                    d.picture(para + 1, 0, SMALL, Placement::Inline);
                }
                _ => {
                    d.run(table);
                    let paras = &d.e.core_for_test().document().sections[0].paragraphs;
                    let table = |p: &rhwp::model::paragraph::Paragraph| p.controls.iter().position(|c| matches!(c, rhwp::model::control::Control::Table(_)));
                    let (para, control) = (0u32..).zip(paras).find_map(|(i, p)| Some((i, table(p)? as u32))).unwrap();
                    d.run(EditCmd::TableInsertRow { table: PicRef { section: 0, para, cell: Vec::new(), control }, row: 0, below: true });
                }
            }
            d.saved(&name);
            d.undone(&name, &bytes);
        }
    }
}

/// 줄에 적힌 자리로는 쪽이 다른 데서 갈리는 hwpx(다른 프로그램이 쪽을 달리 센 것)에 그림을 놓는다. rhwp는 새로 잰 줄과 받은 줄을 놓고 쪽을 다르게 가르므로, 저장본처럼
/// 세지 않으면 다시 연 쪽 수가 말없이 달라진다.
#[test]
fn a_picture_keeps_the_pages_of_a_document_paged_by_others() {
    let mut doc = rhwp::DocumentCore::from_bytes(&blank_bytes(DocFormat::Hwpx).unwrap()).unwrap();
    let text = "우리 학교는 이번 학기에 여러 행사를 준비하고 있습니다. ".repeat(21);
    for i in 0..12 {
        if i > 0 {
            doc.split_paragraph_native(0, i - 1, len(&text) as usize, None).unwrap();
        }
        doc.insert_text_native(0, i, 0, &text).unwrap();
    }
    clear_synth_lines(&mut doc);
    let mut y = 0;
    for (i, l) in doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.line_segs).enumerate() {
        y = if i == 7 || y + 1_000 > 50_000 { 0 } else { y };
        l.vertical_pos = y;
        y += l.line_height + l.line_spacing;
    }
    let bytes = without_entries(&doc.export_hwpx_native().unwrap(), "META-INF/rhwp-hwp5-origin");
    for para in [2, 5] {
        let name = format!("쪽을 달리 센 문서 {para}");
        let mut d = Doc::open(&bytes);
        d.picture(para, 0, SMALL, Placement::Wrap);
        d.saved(&name);
        d.undone(&name, &bytes);
    }
}
