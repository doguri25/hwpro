//! 저장 검증이 누름틀과 메모가 아닌 필드(링크, 날짜 따위)의 자리도 본다(`field_walk`, `VerifyFailure::Fields`). 링크의 끝이 옮겨 가
//! 다른 글을 품어도 문단 글과 모양은 화면과 같다.
//! `cargo test -p bitgeul-core --all-features --test field_verify`
#![cfg(feature = "testkit")]

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{field_walk, open_core, verify};
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{memo_link_fixture, paragraph_at, zone_link_fixture};
use rhwp::model::control::{Control, FieldType};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    core.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// 문단의 `k`번째 필드(컨트롤 순번)와 범위의 순번.
fn field(p: &Paragraph, k: usize) -> (usize, usize) {
    let i = p.controls.iter().enumerate().filter(|(_, c)| matches!(c, Control::Field(_))).nth(k).expect("필드").0;
    (i, p.field_ranges.iter().position(|r| r.control_idx == i).expect("범위"))
}

/// 필드의 끝을 한 글자 앞으로 당긴다.
fn pull_end(p: &mut Paragraph, k: usize) {
    let r = field(p, k).1;
    p.field_ranges[r].end_char_idx -= 1;
    let end = p.field_ranges[r].end_char_idx;
    p.char_offsets[end] += 8;
}

/// 필드의 시작을 한 글자 뒤로 민다.
fn push_start(p: &mut Paragraph, k: usize) {
    let r = field(p, k).1;
    let start = p.field_ranges[r].start_char_idx;
    p.field_ranges[r].start_char_idx += 1;
    p.char_offsets[start] -= 8;
}

/// 필드를 표지째 없앤다. 걸린 글은 남는다.
fn drop_field(p: &mut Paragraph, k: usize) {
    let (i, r) = field(p, k);
    let r = p.field_ranges.remove(r);
    p.controls.remove(i);
    if i < p.ctrl_data_records.len() {
        p.ctrl_data_records.remove(i);
    }
    p.field_ranges.iter_mut().filter(|r| r.control_idx > i).for_each(|r| r.control_idx -= 1);
    for from in [r.start_char_idx, r.end_char_idx] {
        p.char_offsets.iter_mut().skip(from).for_each(|o| *o -= 8);
    }
    p.char_count -= 16;
}

/// 링크를 경로 필드로 바꾼다.
fn to_path(p: &mut Paragraph, k: usize) {
    let i = field(p, k).0;
    let Control::Field(f) = &mut p.controls[i] else { panic!("필드") };
    (f.field_type, f.ctrl_id) = (FieldType::Path, rhwp::parser::tags::FIELD_PATH);
}

type Harm = (&'static str, fn(&mut Paragraph, usize));

const HARMS: [Harm; 4] = [("끝", pull_end), ("시작", push_start), ("없앰", drop_field), ("종류", to_path)];

/// 떨어진 문단에 글을 넣어 저장한 것에서 링크 하나만 망가뜨린다. 화면 값은 고친 문서의 것이고 R1도 저장본과 똑같이 틀렸다.
#[test]
fn a_saved_file_whose_links_differ_is_refused() {
    let mut bad = Vec::new();
    for hwpx in [false, true] {
        let links = {
            let mut cell = body(1, 0);
            cell.cell = vec![bitgeul_core::protocol::CellStep { control: 0, cell: 3, para: 0 }];
            vec![(cell, 0), (body(3, 0), 0), (body(3, 0), 1)]
        };
        let (zones, spots) = zone_link_fixture(hwpx);
        let zone = open_core(&zones).expect("열기");
        let spots = spots.iter().map(|s| (s.find(&zone), 0)).collect::<Vec<_>>();
        for (name, o, links) in [("본문과 칸", memo_link_fixture(hwpx), links), ("머리말·꼬리말·각주", zones, spots)] {
            let mut e = DocEngine::open(&o).expect("열기");
            let last = e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1;
            e.apply(&[EditCmd::InsertText { at: body(last, 0), text: "새 ".into() }], 0).expect("넣기");
            let snap = e.export_for_save().expect("내보내기");
            let saved = snap.merged().expect("병합");
            snap.check(&saved).expect("검증");
            let shown = field_walk(e.core_for_test());
            assert_eq!(shown.len(), links.len(), "{shown:?}");
            for (at, k) in &links {
                for (what, harm) in HARMS {
                    let mut core = open_core(&saved).expect("다시 열기");
                    let p = paragraph_at(&mut core, at);
                    // 한 글자 링크의 끝을 당기거나 시작을 밀면 빈 링크다. 그것도 다른 것이다.
                    harm(p, *k);
                    let file = export(core, hwpx);
                    let got = verify(&file, &file, &snap.text, &snap.pictures, &snap.shapes).err();
                    if !format!("{got:?}").starts_with("Some(Fields") {
                        bad.push(format!("hwpx={hwpx} {name} {at:?} {k} {what}: {got:?}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
