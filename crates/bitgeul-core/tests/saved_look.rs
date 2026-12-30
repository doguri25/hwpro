//! 화면과 다시 연 저장본의 모습이 같다. 고친 뒤 저장해 다시 열고, 쪽마다 글과 그림이 놓인 자리를 견준다.
//!
//! rhwp가 스스로 잰 줄은 저장본에 남지 않을 때가 있다(`engine/band.rs`의 `keep_beside`). 그러면 다시 열 때 새로 재는데, 화면과 다른 규칙으로
//! 재는 자리에서는 저장은 되고 모습만 말없이 달라졌다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, DocFormat, EditCmd, HeadSet, ParaProps, Placement, TextPos};
use bitgeul_core::testkit::{e2e_pictures_fixture, format_fixture_with, marked, png_bytes, svgs};

const LONG: &str = "우리 학교는 이번 학기에 여러 행사를 준비하고 있으며 자세한 일정과 준비물은 아래 표와 같으니 꼭 확인하여 주시기 바랍니다. 궁금한 점은 담임 선생님께 물어보십시오.";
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
            self.run(text(i, 0, t));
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

    /// 그림에 깔린 글이 없는지 본다. 그림 옆의 좁은 칸에서는 rhwp가 줄 끝의 글자를 눌러 담아 몇 자가 넘칠 수 있다.
    fn clear(&mut self, name: &str) {
        for (i, page) in svgs(&mut self.e).iter().enumerate() {
            assert!(under(page).len() <= 3, "{name}: {i}쪽에서 그림에 깔린 글자 {:?}", under(page));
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

    fn undone(&mut self, name: &str, bytes: &[u8]) {
        while self.e.undo(u64::MAX / 2).unwrap().is_some() {}
        assert!(marked::save(&mut self.e).unwrap() == bytes, "{name}: 되돌린 저장본");
    }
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
