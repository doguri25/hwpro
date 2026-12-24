//! 고칠 수는 있는데 저장이 거절되던 문서들. `cargo test -p bitgeul-core --all-features --test save_refused`
//!
//! 표본을 재어(`corpus_save.rs`의 `corpus_save_refused`) 찾은 까닭마다 그 꼴을 만든 문서로 옮겼다. 저마다 저장이 되는지와, 그 규칙이
//! 거절해야 할 것을 여전히 거절하는지를 함께 본다.
#![cfg(feature = "testkit")]

use std::io::Cursor;

use bitgeul_core::engine::save::Refusal;
use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::VerifyFailure;
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{clear_synth_lines, hwp_fixture, hwpx_fixture};
use rhwp::DocumentCore;

// ---- 도우미 ----

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.into() }
}

fn edited(o: &[u8], cmd: &EditCmd) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.apply(std::slice::from_ref(cmd), 0).expect("고치기");
    e
}

/// 제품의 저장과 같은 길: 병합, 단위 검사, 다시 열어 견주기.
fn save(e: &mut DocEngine) -> Result<(SaveSnapshot, Vec<u8>), Refusal> {
    let snap = e.export_for_save().expect("내보내기");
    let x = snap.merged()?;
    snap.check(&x)?;
    Ok((snap, x))
}

fn export(core: &DocumentCore, hwpx: bool) -> Vec<u8> {
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// rhwp의 줄 배치 표지가 없는 문서(한/글이나 다른 프로그램이 쓴 것처럼).
fn untagged(file: Vec<u8>) -> Vec<u8> {
    let mut c = cfb::CompoundFile::open(Cursor::new(file)).expect("CFB 열기");
    if c.is_stream("/RhwpLineSegTags") {
        c.remove_stream("/RhwpLineSegTags").expect("표지 빼기");
    }
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

// ---- 받은 그대로 ----

/// 첫 문단의 줄이 rhwp가 재는 것보다 높게 적힌 문서: 그 문단을 고쳤다 되돌리면 줄이 다시 재어져 쪽 수가 준다.
fn tall(hwpx: bool) -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) }).expect("열기");
    clear_synth_lines(&mut core);
    let ps = &mut core.document_mut().sections[0].paragraphs;
    let more = 60_000;
    for (i, l) in ps.iter_mut().enumerate().flat_map(|(i, p)| p.line_segs.iter_mut().map(move |l| (i, l))) {
        if i == 0 {
            (l.line_height, l.text_height, l.baseline_distance) = (l.line_height + more, l.text_height + more, l.baseline_distance + more);
        } else {
            l.vertical_pos += more;
        }
    }
    let o = export(&core, hwpx);
    if hwpx { o } else { untagged(o) }
}

/// 고쳤다 되돌린 문서의 저장본은 받은 파일 그대로다. 화면의 쪽 수가 달라져 있어도 저장한다.
#[test]
fn undone_edits_save_the_received_file() {
    for hwpx in [false, true] {
        let o = tall(hwpx);
        let mut e = edited(&o, &insert(at(0, 0), "가"));
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        let snap = e.export_for_save().expect("내보내기");
        let x = snap.merged().expect("병합");
        assert!(x == o, "hwpx={hwpx}: 저장본은 받은 그대로");
        let count = |b: &[u8]| DocEngine::open(b).expect("열기").page_count();
        assert_ne!(count(&snap.r1), count(&o), "hwpx={hwpx}: 시험 준비(되돌린 화면의 쪽 수가 다르다)");
        snap.check(&x).unwrap_or_else(|why| panic!("hwpx={hwpx}: {why}"));
    }
}

/// 원본 바이트라도, 화면에 고침이 남아 있으면 쪽 수를 그대로 견준다(병합이 고침을 놓친 것을 막는다).
#[test]
fn the_received_file_does_not_stand_for_an_edit() {
    for hwpx in [false, true] {
        let o = if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) };
        let mut e = edited(&o, &EditCmd::PageBreak { at: at(3, 0), on: true });
        let snap = e.export_for_save().expect("내보내기");
        let got = snap.check(&o);
        assert!(matches!(got, Err(Refusal::Saved(VerifyFailure::PageCount { preserved: 1, r1: 2 }))), "hwpx={hwpx}: {got:?}");
        assert!(save(&mut e).is_ok(), "hwpx={hwpx}");
    }
}
