//! 여러 쪽을 쓰고 저장한 뒤 다시 열어도 글이 화면과 같은 쪽, 같은 높이에 있는가. 적힌 줄의 세로 자리가 쪽마다 다시 시작하는가(`engine/page_lines.rs`).
//! `cargo test -p bitgeul-core --all-features --test new_pages`
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::convert::exchange;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{DocFormat, EditCmd, ParaProps, Placement, TextPos};
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, marked, png_bytes};

const WORDS: &str = "가나다라마바사아자차 ";

fn at(para: usize, offset: usize) -> TextPos {
    TextPos { section: 0, para: para as u32, offset: offset as u32, cell: vec![] }
}

fn put(para: usize, offset: usize, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

/// 문단들을 한 사람이 치듯 차례로 쓴다.
fn write(e: &mut DocEngine, paras: &[String]) {
    for (i, text) in paras.iter().enumerate() {
        let mut cmds = vec![put(i, 0, text)];
        if i + 1 < paras.len() {
            cmds.push(EditCmd::SplitParagraph { at: at(i, text.chars().count()) });
        }
        e.apply(&cmds, marked::NOW).unwrap();
    }
}

fn written(format: DocFormat, paras: &[String]) -> DocEngine {
    let mut e = DocEngine::open(&blank_bytes(format).unwrap()).unwrap();
    write(&mut e, paras);
    e
}

/// 문단마다 처음과 끝의 쪽과 높이.
fn places(e: &mut DocEngine) -> Vec<(u32, i32)> {
    let lens: Vec<usize> = e.core_for_test().document().sections[0].paragraphs.iter().map(|p| p.text.chars().count()).collect();
    let spots: Vec<TextPos> = lens.iter().enumerate().flat_map(|(i, n)| [at(i, 0), at(i, *n)]).collect();
    spots.iter().map(|p| e.caret_rect(p).unwrap().unwrap()).map(|r| (r.page, r.y.round() as i32)).collect()
}

/// 본문 줄의 세로 자리.
fn tops(e: &DocEngine) -> Vec<i32> {
    e.core_for_test().document().sections[0].paragraphs.iter().flat_map(|p| &p.line_segs).map(|l| l.vertical_pos).collect()
}

/// 저장해 다시 연 것이 화면과 같은지, 줄의 자리가 쪽마다 0(문단 가운데)이나 `top`(문단 처음)에서 다시 시작하는지 본다. 저장은 화면의 줄을 바꾸지 않는다.
fn same_when_opened_again(e: &mut DocEngine, what: &str, top: i32) {
    let before = tops(e);
    let mut saved = DocEngine::open(&marked::save(e).unwrap()).unwrap();
    assert_eq!(tops(e), before, "{what}: 저장한 뒤 화면의 줄");
    assert_eq!(e.pages().len(), saved.pages().len(), "{what}: 쪽 수");
    let (was, now) = (places(e), places(&mut saved));
    let off: Vec<_> = was.iter().zip(&now).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, b))| (i / 2, *a, *b)).collect();
    assert!(off.is_empty(), "{what}: 문단 {}곳의 자리가 다름, 처음 {:?}", off.len(), &off[..off.len().min(3)]);
    let v = tops(&saved);
    let back: Vec<i32> = v.windows(2).filter(|w| w[1] < w[0]).map(|w| w[1]).collect();
    assert!(back.len() == e.pages().len() - 1 && back.iter().all(|v| [0, top].contains(v)), "{what}: 되감김 {back:?}");
}

fn docs() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("두 줄씩 61", vec![WORDS.repeat(6); 61]),
        ("두 줄씩 43", vec![WORDS.repeat(6); 43]),
        ("한 줄씩 90", vec!["한 줄".into(); 90]),
        ("여섯 줄씩 45", vec![WORDS.repeat(20); 45]),
        ("길고 짧고 빈 것", (0..80).map(|i| WORDS.repeat(i * 7 % 9)).collect()),
    ]
}

#[test]
fn a_long_new_document_opens_as_it_looked() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for (name, paras) in docs() {
            let what = format!("{format:?} {name}");
            let mut e = written(format, &paras);
            assert!(e.pages().len() > 1, "시험 준비: {what}");
            same_when_opened_again(&mut e, &what, 0);
        }
    }
}

/// 문단 위아래를 띄운 글도 그렇다.
#[test]
fn spaced_paragraphs_open_as_they_looked() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for (above, below) in [(600, 0), (0, 600), (1000, 500)] {
            let what = format!("{format:?} 위 {above} 아래 {below}");
            let mut e = written(format, &vec![WORDS.repeat(6); 50]);
            let props = ParaProps { space_before: Some(above), space_after: Some(below), ..Default::default() };
            e.apply(&[EditCmd::FormatParas { start: at(0, 0), end: at(49, 1), props }], marked::NOW).unwrap();
            same_when_opened_again(&mut e, &what, above / 2);
        }
    }
}

/// 한 쪽이던 받은 문서가 길어져도 그렇다.
#[test]
fn a_received_page_that_grows_opens_as_it_looked() {
    for (format, bytes) in [("hwp", hwp_fixture(1)), ("hwpx", hwpx_fixture(1))] {
        let mut e = DocEngine::open(&bytes).unwrap();
        assert_eq!(e.pages().len(), 1, "시험 준비: {format}");
        write(&mut e, &vec![WORDS.repeat(6); 45]);
        assert!(e.pages().len() > 1, "시험 준비: {format}");
        same_when_opened_again(&mut e, format, 0);
        while e.undo(u64::MAX / 2).unwrap().is_some() {}
        assert!(marked::save(&mut e).unwrap() == bytes, "{format}: 되돌린 저장본");
    }
}

/// 그림을 둘러싼 글이 있어도 그렇다.
#[test]
fn text_beside_a_picture_opens_as_it_looked() {
    for format in [DocFormat::Hwp, DocFormat::Hwpx] {
        for para in [3usize, 25] {
            let what = format!("{format:?} 문단 {para}의 그림");
            let mut e = written(format, &vec![WORDS.repeat(6); 45]);
            let name = e.put_picture(png_bytes(40, 40)).unwrap().name;
            e.apply(&[EditCmd::InsertPicture { at: at(para, 0), name, width: Some(9_000), height: Some(7_000), placement: Placement::Wrap }], marked::NOW).unwrap();
            same_when_opened_again(&mut e, &what, 0);
        }
    }
}

/// hwpx의 본문에서 적힌 줄을 뺀다(다른 도구가 만든 hwpx가 그렇다).
fn lineless(file: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        if name.ends_with("section0.xml") {
            let x = String::from_utf8(v).unwrap();
            let mut parts = x.split("<hp:linesegarray>");
            let first = parts.next().unwrap().to_owned();
            v = parts.fold(first, |all, p| all + p.split_once("</hp:linesegarray>").unwrap().1).into_bytes();
        }
        w.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(&v).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// hwp와 hwpx를 서로 바꾼 것도 같은 쪽, 같은 높이다.
#[test]
fn a_converted_document_opens_as_it_looked() {
    for (from, to) in [(DocFormat::Hwp, DocFormat::Hwpx), (DocFormat::Hwpx, DocFormat::Hwp)] {
        for (name, paras) in docs() {
            let lined = marked::save(&mut written(from, &paras)).unwrap();
            let bare = (from == DocFormat::Hwpx).then(|| ("줄 없음", lineless(&lined)));
            for (kind, bytes) in std::iter::once(("줄 있음", lined)).chain(bare) {
                let (mut was, mut now) = (DocEngine::open(&bytes).unwrap(), DocEngine::open(&exchange(&bytes, to).unwrap().bytes).unwrap());
                assert_eq!((was.pages().len(), places(&mut was)), (now.pages().len(), places(&mut now)), "{from:?} {name} {kind}");
            }
        }
    }
}
