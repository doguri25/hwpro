//! 글, 표, 그림, 글상자, 캡션, 차례, 링크, 각주, 스타일의 명령을 무작위로 섞어, 저장과 되돌리기의 약속이 깨지는 곳을 찾는다.
//!
//! - 받아들인 명령마다 저장되고, 다시 연 저장본의 글이 화면과 같다.
//! - 거절한 명령은 문서를 바꾸지 않는다(저장본이 앞의 것과 같다).
//! - 모두 되돌린 저장본은 받은 바이트이고, 모두 다시 한 저장본은 되돌리기 전에 저장한 것과 같다.
//!
//! 오래 걸리는 것은 손으로 돌린다: `MIX=<첫 씨앗>:<수> cargo test -p bitgeul-core --all-features --test mix_fuzz -- --ignored --nocapture`.
//! `MIX_LOOK=1`이면 다시 연 모습이 화면과 얼마나 다른지도 적는다(떨어뜨리지는 않는다).
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{
    Align, BoxEdge, BoxFill, CaptionSet, CaptionSide, CellRange, CellStep, CharProps, DocFormat, EditCmd, ParaProps, PicCrop, PicFlip, PicRef, Placement, TableRef,
    TextPos,
};
use bitgeul_core::testkit::{box_fixture, e2e_pictures_fixture, edit_fixture, edit_fixture_hwpx, marked, png_bytes, svgs, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

/// splitmix64.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, list: &'a [T]) -> Option<&'a T> {
        list.get(self.roll(list.len()))
    }
}

/// 문서에 있는 자리들.
#[derive(Default)]
struct Spots {
    /// 문단의 처음과 글자 수.
    paras: Vec<(TextPos, u32)>,
    tables: Vec<(TableRef, u16, u16)>,
    pictures: Vec<PicRef>,
    boxes: Vec<PicRef>,
}

fn spots(e: &DocEngine) -> Spots {
    fn walk(paras: &[Paragraph], place: &dyn Fn(u32) -> TextPos, depth: usize, out: &mut Spots) {
        for (i, p) in paras.iter().enumerate() {
            let at = place(i as u32);
            out.paras.push((at.clone(), p.text.chars().count() as u32));
            for (c, control) in p.controls.iter().enumerate() {
                let here = PicRef { section: at.section, para: at.para, cell: at.cell.clone(), control: c as u32 };
                let inner = |cell: u32| {
                    let at = at.clone();
                    move |para: u32| {
                        let mut to = at.clone();
                        to.cell.push(CellStep { control: c as u32, cell, para });
                        to
                    }
                };
                match control {
                    Control::Table(t) => {
                        out.tables.push((here, t.row_count, t.col_count));
                        if depth < 3 {
                            t.cells.iter().enumerate().for_each(|(k, cell)| walk(&cell.paragraphs, &inner(k as u32), depth + 1, out));
                        }
                    }
                    Control::Picture(_) => out.pictures.push(here),
                    Control::Shape(s) => {
                        out.boxes.push(here);
                        if let Some(t) = s.textbox_shape_at(0).and_then(|s| s.drawing()).and_then(|d| d.text_box.as_ref()) {
                            walk(&t.paragraphs, &inner(0), depth + 1, out);
                        }
                    }
                    Control::Footnote(n) => walk(&n.paragraphs, &inner(0), depth + 1, out),
                    Control::Header(n) => walk(&n.paragraphs, &inner(0), depth + 1, out),
                    Control::Footer(n) => walk(&n.paragraphs, &inner(0), depth + 1, out),
                    _ => {}
                }
            }
        }
    }
    let mut out = Spots::default();
    for (s, section) in e.core_for_test().document().sections.iter().enumerate() {
        walk(&section.paragraphs, &|para| TextPos { section: s as u32, para, offset: 0, cell: vec![] }, 0, &mut out);
    }
    out
}

/// 넣는 그림의 가짓수.
const IMAGES: usize = 3;

fn image(e: &mut DocEngine, k: usize) -> String {
    e.put_picture(png_bytes(30 + 10 * k as u32, 40)).expect("그림").name
}

const WORDS: [&str; 6] = ["가", "나라", "글 조각", "길게 이어지는 글을 한 번에 넣어 줄이 바뀌게 한다 ", "1.", "끝\u{3000}"];

fn next(d: &mut Dice, e: &mut DocEngine) -> Option<EditCmd> {
    let all = spots(e);
    let (start, len) = d.pick(&all.paras)?.clone();
    let at = |o: u32| TextPos { offset: o, ..start.clone() };
    let mid = d.roll(len as usize + 1) as u32;
    let (a, b) = (mid, (mid + 1 + d.roll(6) as u32).min(len));
    let placement = |d: &mut Dice| [Placement::Inline, Placement::Inline, Placement::Wrap, Placement::Front][d.roll(4)];
    let caption = |d: &mut Dice| match d.roll(4) {
        0 => None,
        1 => Some(CaptionSet { text: None, side: Some([CaptionSide::Top, CaptionSide::Bottom][d.roll(2)]) }),
        _ => Some(CaptionSet { text: Some(WORDS[d.roll(4)].trim().into()), side: None }),
    };
    let table = d.pick(&all.tables).cloned();
    let picture = d.pick(&all.pictures).cloned();
    let boxed = d.pick(&all.boxes).cloned();
    Some(match d.roll(40) {
        0..=5 => EditCmd::InsertText { at: at(mid), text: WORDS[d.roll(WORDS.len())].into() },
        6..=8 if a < b => EditCmd::DeleteRange { from: at(a), to: at(b) },
        9 | 10 => EditCmd::SplitParagraph { at: at(mid) },
        11 => EditCmd::JoinWithPrevious { at: at(0) },
        12 | 13 => {
            let names = ["개요 1", "개요 2", "바탕글"];
            let name = names[d.roll(3)];
            let style = e.catalog().ok()?.styles.iter().find(|s| s.name == name)?.id;
            EditCmd::ApplyStyle { start: at(0), end: at(len.min(1)), style }
        }
        14 => EditCmd::FormatParas { start: at(0), end: at(len.min(1)), props: ParaProps { align: Some([Align::Center, Align::Left][d.roll(2)]), ..ParaProps::default() } },
        15 if a < b => EditCmd::FormatChars { start: at(a), end: at(b), props: CharProps { bold: Some(d.roll(2) == 0), size: Some([900, 1000, 1600][d.roll(3)]), ..CharProps::default() } },
        16 | 17 if a < b => EditCmd::SetLink { start: at(a), end: at(b), address: (d.roll(3) > 0).then(|| "https://example.com".into()) },
        18 => EditCmd::AddBookmark { at: at(mid), name: format!("자리{}", d.roll(1000)) },
        19 => EditCmd::MakeNote { at: at(mid), after: None },
        20 | 21 => EditCmd::MakeToc { at: at(mid), depth: [None, Some(1), Some(2)][d.roll(3)], refresh: d.roll(3) == 0 },
        22 => EditCmd::PageBreak { at: at(mid), on: d.roll(2) == 0 },
        23 | 24 => {
            let name = image(e, d.roll(IMAGES));
            EditCmd::InsertPicture { at: at(mid), name, width: Some(2_000 + d.roll(9_000) as u32), height: Some(2_000 + d.roll(9_000) as u32), placement: placement(d) }
        }
        25 => EditCmd::SetPicture { target: picture?, width: Some(2_000 + d.roll(9_000) as u32), height: Some(2_000 + d.roll(9_000) as u32), natural: false, dx: 0, dy: 0, placement: None },
        26 => EditCmd::ShapePicture {
            target: picture?,
            crop: (d.roll(2) == 0).then(|| PicCrop { left: d.roll(4_000) as u32, top: d.roll(4_000) as u32, right: 0, bottom: 0 }),
            angle: (d.roll(2) == 0).then(|| [0, 15, 90, 180][d.roll(4)]),
            flip: Some(PicFlip { horz: d.roll(2) == 0, vert: d.roll(2) == 0 }),
        },
        27 => EditCmd::PictureCaption { target: picture?, caption: caption(d) },
        28 => EditCmd::DeletePicture { target: picture? },
        29 | 30 => EditCmd::TableCreate { at: at(mid), rows: 1 + d.roll(3) as u16, cols: 1 + d.roll(3) as u16 },
        31..=35 => {
            let (table, rows, cols) = table?;
            let (row, col) = (d.roll(rows.into()) as u16, d.roll(cols.into()) as u16);
            match d.roll(9) {
                0 => EditCmd::TableInsertRow { table, row, below: d.roll(2) == 0 },
                1 => EditCmd::TableInsertCol { table, col, right: d.roll(2) == 0 },
                2 => EditCmd::TableDeleteRows { table, top: row, bottom: row },
                3 => EditCmd::TableDeleteCols { table, left: col, right: col },
                4 => EditCmd::TableMerge { table, range: CellRange { top: 0, left: 0, bottom: row, right: col } },
                5 => EditCmd::TableFill { table, range: CellRange { top: 0, left: 0, bottom: row, right: col }, color: Some("#ffeeaa".into()) },
                6 | 7 => EditCmd::TableCaption { table, caption: caption(d) },
                _ => EditCmd::TableDelete { table },
            }
        }
        36 | 37 => EditCmd::InsertBox { at: at(mid), width: 8_000 + d.roll(9_000) as u32, height: 4_000 + d.roll(9_000) as u32, placement: placement(d) },
        38 => EditCmd::SetBox { target: boxed?, edge: Some(BoxEdge { line: None }), fill: Some(BoxFill { color: Some("#fff2cc".into()) }) },
        39 => EditCmd::DeletePicture { target: boxed? },
        _ => return None,
    })
}

fn documents() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("새 hwp", blank_bytes(DocFormat::Hwp).unwrap()),
        ("새 hwpx", blank_bytes(DocFormat::Hwpx).unwrap()),
        ("표 hwp", edit_fixture(EditFixture::Table)),
        ("표 hwpx", edit_fixture_hwpx(EditFixture::Table)),
        ("그림 hwp", e2e_pictures_fixture(false)),
        ("그림 hwpx", e2e_pictures_fixture(true)),
        ("상자 hwp", box_fixture(false, false)),
        ("상자 hwpx", box_fixture(true, false)),
    ]
}

/// 두 그림에서 숫자가 가장 크게 다른 만큼. 숫자의 수가 다르면 무한대다.
fn apart(a: &str, b: &str) -> f64 {
    let numbers = |x: &str| -> Vec<f64> {
        let x: String = x.split("clip-").map(|s| s.trim_start_matches(|c: char| c.is_ascii_digit())).collect();
        x.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|n| n.parse().ok()).collect()
    };
    let (a, b) = (numbers(a), numbers(b));
    if a.len() != b.len() { f64::INFINITY } else { a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) }
}

/// 두 저장본이 같은가. 그림을 담으려고 새로 만든 hwp의 저장소에는 만든 때가 적혀, 바이트가 다르면 흐름끼리 본다.
fn same_file(a: &[u8], b: &[u8]) -> bool {
    fn streams(bytes: &[u8]) -> Option<Vec<(std::path::PathBuf, Vec<u8>)>> {
        let mut c = cfb::CompoundFile::open(std::io::Cursor::new(bytes)).ok()?;
        let paths: Vec<_> = c.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
        paths.into_iter().map(|p| {
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut c.open_stream(&p).ok()?, &mut out).ok()?;
            Some((p, out))
        }).collect()
    }
    a == b || streams(a).is_some_and(|a| Some(a) == streams(b))
}

/// 두 저장본을 연 글과 모습이 같은가. 다시 하기는 그림에 새 번호를 준다.
fn same_look(a: &[u8], b: &[u8]) -> bool {
    let (mut a, mut b) = (DocEngine::open(a).expect("열기"), DocEngine::open(b).expect("열기"));
    text_walk(a.core_for_test()) == text_walk(b.core_for_test()) && svgs(&mut a) == svgs(&mut b)
}

/// 하나씩 하며 보는 것.
struct Run<'a> {
    bytes: &'a [u8],
    e: DocEngine,
    /// 받아들인 명령까지의 저장본.
    last: Vec<u8>,
    step: u64,
}

/// 어긋난 까닭의 종류와 자세한 말.
type Broken = (&'static str, String);

impl<'a> Run<'a> {
    fn new(bytes: &'a [u8]) -> Run<'a> {
        let mut e = DocEngine::open(bytes).expect("열기");
        let last = marked::save(&mut e).expect("처음 저장");
        Run { bytes, e, last, step: 0 }
    }

    /// 명령 하나를 하고 저장까지 본다. 받아들였으면 참.
    fn take(&mut self, cmd: &EditCmd, seen: &mut dyn FnMut(String)) -> Result<bool, Broken> {
        self.step += 1;
        let name: String = format!("{cmd:?}").chars().take_while(|c| c.is_alphanumeric()).collect();
        let e = &mut self.e;
        let applied = catch_unwind(AssertUnwindSafe(|| e.apply(std::slice::from_ref(cmd), marked::NOW + self.step * 10_000))).map_err(|_| ("명령이 죽었다", String::new()))?;
        let changed = applied.is_ok();
        seen(match applied {
            Ok(_) => format!("{name} 됨"),
            Err(x) => format!("{name} 거절 {:?}", x.code),
        });
        let saved = catch_unwind(AssertUnwindSafe(|| marked::save(e))).map_err(|_| ("저장이 죽었다", String::new()))?.map_err(|x| ("저장 거절", x.to_string()))?;
        if !changed {
            // 해 보고 물린 명령(글자를 움직이는 책갈피 따위) 뒤에는 rhwp가 이번에 다시 짠 표인지를 잊어, hwpx의 표에 적는 높이가 넘친 글을 뺀 것이
            // 된다. 다시 열면 줄 높이를 새로 재므로 모습은 같다.
            return if same_file(&saved, &self.last) || same_look(&saved, &self.last) { Ok(false) } else { Err(("거절했는데 저장본이 달라졌다", String::new())) };
        }
        let mut again = DocEngine::open(&saved).map_err(|x| ("다시 열기", format!("{x:?}")))?;
        if text_walk(again.core_for_test()) != text_walk(e.core_for_test()) {
            return Err(("다시 연 글이 다르다", String::new()));
        }
        if std::env::var_os("MIX_LOOK").is_some() {
            let (a, b) = (svgs(e), svgs(&mut again));
            let by = if a.len() == b.len() { a.iter().zip(&b).map(|(a, b)| apart(a, b)).fold(0.0, f64::max) } else { -1.0 };
            let kind = if by < 0.0 { "쪽 수가 다름" } else if by.is_infinite() { "그린 것이 다름" } else if by > 4.0 { "4px 넘게 움직임" } else { "같음" };
            seen(format!("다시 연 모습: {kind}"));
            if kind != "같음" && std::env::var_os("MIX_SHOW").is_some() {
                return Err((kind, format!("{by:.1}")));
            }
        }
        self.last = saved;
        Ok(true)
    }

    /// 모두 되돌리고 모두 다시 한다.
    fn there_and_back(mut self) -> Result<(), Broken> {
        let e = &mut self.e;
        while e.undo(u64::MAX / 2).map_err(|x| ("되돌리기 거절", format!("{x:?}")))?.is_some() {}
        if marked::save(e).map_err(|x| ("되돌린 뒤 저장 거절", x.to_string()))? != self.bytes {
            return Err(("되돌린 저장본이 받은 것과 다르다", String::new()));
        }
        while e.redo(u64::MAX / 2).map_err(|x| ("다시 하기 거절", format!("{x:?}")))?.is_some() {}
        let saved = marked::save(e).map_err(|x| ("다시 한 뒤 저장 거절", x.to_string()))?;
        if !same_file(&saved, &self.last) && !same_look(&saved, &self.last) {
            return Err(("다시 한 저장본이 다르다", String::new()));
        }
        Ok(())
    }
}

/// 정해진 명령들을 돌린다. 줄인 명령에는 맞지 않는 자리가 있을 수 있다(거절로 친다).
fn replay(bytes: &[u8], cmds: &[EditCmd]) -> Result<(), Broken> {
    let mut run = Run::new(bytes);
    (0..IMAGES).for_each(|k| drop(image(&mut run.e, k)));
    for cmd in cmds {
        run.take(cmd, &mut |_| ())?;
    }
    run.there_and_back()
}

/// 같은 종류로 어긋나는 채로 명령을 줄인다.
fn shrink(bytes: &[u8], mut cmds: Vec<EditCmd>, kind: &str) -> (Vec<EditCmd>, String) {
    let same = |cmds: &[EditCmd]| replay(bytes, cmds).err().filter(|b| b.0 == kind).map(|b| b.1);
    let mut why = same(&cmds).unwrap_or_default();
    let mut size = cmds.len().div_ceil(2);
    loop {
        let mut at = 0;
        while at < cmds.len() {
            let less: Vec<EditCmd> = cmds.iter().enumerate().filter(|(i, _)| !(at..at + size).contains(i)).map(|(_, c)| c.clone()).collect();
            match same(&less) {
                Some(w) => (cmds, why) = (less, w),
                None => at += size,
            }
        }
        if size == 1 {
            return (cmds, why);
        }
        size = size.div_ceil(2);
    }
}

fn run(first: u64, count: u64, steps: usize) {
    let docs = documents();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad = Vec::new();
    for seed in first..first + count {
        let (name, bytes) = &docs[seed as usize % docs.len()];
        let mut d = Dice(seed);
        let mut run = Run::new(bytes);
        let mut cmds = Vec::new();
        let mut broken = None;
        for _ in 0..steps {
            let Some(cmd) = next(&mut d, &mut run.e) else { continue };
            cmds.push(cmd.clone());
            if let Err(b) = run.take(&cmd, &mut |k| *seen.entry(k).or_default() += 1) {
                broken = Some(b);
                break;
            }
        }
        if let Some((kind, _)) = broken.or_else(|| run.there_and_back().err()) {
            let (cmds, why) = shrink(bytes, cmds, kind);
            println!("씨앗 {seed} {name}: {kind} {why}");
            cmds.iter().for_each(|c| println!("    {}", brief(c)));
            bad.push(seed);
        }
    }
    seen.iter().for_each(|(k, n)| println!("{n:6} {k}"));
    assert!(bad.is_empty(), "{count}개 가운데 {}개: {bad:?}", bad.len());
}

/// 읽기 좋게 줄인 명령: 없는 값과 뻔한 이름을 뺀다.
fn brief(c: &EditCmd) -> String {
    let mut s = format!("{c:?}");
    for (from, to) in [("TextPos ", ""), ("PicRef ", ""), ("CellStep ", ""), ("section: 0, ", ""), ("offset", "o"), ("control", "c"), ("cell: []", "본문")] {
        s = s.replace(from, to);
    }
    while let Some(i) = s.find(": None") {
        let start = s[..i].rfind([' ', '{']).map_or(0, |k| k + 1);
        let end = i + 6 + if s[i + 6..].starts_with(", ") { 2 } else { 0 };
        s.replace_range(start..end, "");
    }
    s
}

#[test]
fn a_few_mixed_edits_keep_the_promises() {
    run(1, 16, 14);
}

#[test]
#[ignore = "손으로 돌린다"]
fn many_mixed_edits_keep_the_promises() {
    let given = std::env::var("MIX").unwrap_or_else(|_| "1:200".into());
    let (first, count) = given.split_once(':').expect("MIX=<첫 씨앗>:<수>");
    run(first.parse().expect("첫 씨앗"), count.parse().expect("수"), 25);
}
