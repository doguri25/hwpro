//! rhwp가 쓴 hwp(`/RhwpLineSegTags`가 있는 문서)의 보존 저장.
//! `cargo test -p bitgeul-core --all-features --test rhwp_owned_save`
//!
//! rhwp는 표지가 원본 구역 바이트를 인증하는 구역을 "자기가 줄 캐시를 가진 구역"으로 보고, 내보낼 때 그 구역 표 칸의
//! 오래된 줄 배치를 지금 글자 크기로 다시 잰다(rhwp `export_hwp_native`의 `managed_line_cache_updates`). 원본 구역
//! 바이트가 있을 때만 그러므로, 예전에는 R0'(원본 바이트를 뗀 채 내보냄)와 R1(단 채로 내보냄)이 손대지 않은 구역에서
//! 달라져 고치지 않고 저장해도 받은 바이트와 달라졌다(`engine/save.rs` `TagsHidden`).
//!
//! 시험 문서: testkit 표 문서의 칸 줄 배치를 "오래된 rhwp 캐시"로 바꿔(줄 높이·글 높이를 키우고 bit 31을 끔) rhwp로
//! 다시 쓴 것. rhwp가 그 구역을 다시 써서 표지가 그 구역을 인증한다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, units};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{DocFormat, EditCmd, PicRef, TextPos};
use bitgeul_core::testkit::{table_fixture2, TABLE2_FIRST_CONTROL};
use rhwp::model::control::Control;
use rhwp::DocumentCore;

const TAGS: &str = "/RhwpLineSegTags";
const SECTION0: &str = "/BodyText/Section0";
/// 표 문서에서 글만 있는 문단("표 앞 문단").
const TEXT_PARA: u32 = 1;

/// 칸 줄 배치가 오래된 rhwp 캐시인 rhwp 문서.
fn stale_cell_cache_doc() -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&table_fixture2(false)).expect("표 문서 열기");
    for s in core.document_mut().sections.iter_mut() {
        s.raw_stream = None;
        for p in s.paragraphs.iter_mut() {
            for c in p.controls.iter_mut() {
                let Control::Table(t) = c else { continue };
                for cp in t.cells.iter_mut().flat_map(|cell| cell.paragraphs.iter_mut()) {
                    for ls in cp.line_segs.iter_mut() {
                        ls.line_height += 500;
                        ls.text_height += 500;
                        ls.tag &= !(1u32 << 31);
                    }
                }
            }
        }
    }
    core.export_hwp_native().expect("내보내기")
}

fn streams(b: &[u8]) -> BTreeMap<String, Vec<u8>> {
    cfb_streams(b).expect("CFB")
}

/// 이름이 같고 바이트가 다른(또는 한쪽에만 있는) 스트림.
fn changed(a: &[u8], b: &[u8]) -> Vec<String> {
    let (sa, sb) = (streams(a), streams(b));
    let mut names: Vec<_> = sa.keys().chain(sb.keys()).cloned().collect();
    names.sort();
    names.dedup();
    names.into_iter().filter(|n| sa.get(n) != sb.get(n)).collect()
}

fn section_units(b: &[u8]) -> Vec<Vec<u8>> {
    let s = streams(b);
    let p = plain(&s, SECTION0, compressed(&s).unwrap()).unwrap();
    units(&parse_recs(&p).unwrap()).iter().map(|u| p[u.start..u.end].to_vec()).collect()
}

/// 제품 저장 길: 내보내기 → 병합 → 단위 검사 → 검증.
fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

fn insert(e: &mut DocEngine, para: u32, text: &str, now: u64) {
    let at = TextPos { section: 0, para, offset: 0, cell: vec![] };
    e.apply(&[EditCmd::InsertText { at, text: text.into() }], now).expect("글 넣기");
}

/// 시험 문서가 정말 그 경우인지: 표지가 있고, rhwp가 원본 구역 바이트를 단 채로 내보내면 구역이 달라진다.
#[test]
fn fixture_triggers_rhwp_managed_cell_refresh() {
    let o = stale_cell_cache_doc();
    assert!(streams(&o).contains_key(TAGS), "표지 스트림");
    let core = DocumentCore::from_bytes(&o).unwrap();
    let again = core.export_hwp_native().unwrap();
    assert!(changed(&o, &again).contains(&SECTION0.to_string()), "rhwp 내보내기가 칸 줄 배치를 다시 재야 시험이 뜻이 있다");
}

#[test]
fn unedited_save_is_received_bytes() {
    let o = stale_cell_cache_doc();
    let mut e = DocEngine::open(&o).unwrap();
    assert_eq!(save(&mut e), o, "고치지 않고 저장");
    // 두 번 저장해도 같다.
    assert_eq!(save(&mut e), o, "다시 저장");
}

#[test]
fn edit_then_undo_save_is_received_bytes() {
    let o = stale_cell_cache_doc();
    let mut e = DocEngine::open(&o).unwrap();
    insert(&mut e, TEXT_PARA, "가", 10_000);
    e.undo(20_000).unwrap().expect("되돌리기");
    assert_eq!(save(&mut e), o, "고쳤다 되돌린 뒤 저장");
}

/// 표 문서의 첫 표(문단 0).
fn first_table() -> PicRef {
    PicRef { section: 0, para: 0, cell: vec![], control: TABLE2_FIRST_CONTROL }
}

/// 표 연산을 되돌리면 rhwp가 원본 구역 바이트를 되살린다(rhwp `loaded_frame_restore`). 그 뒤 저장도 받은 바이트다
/// (표 관문 기준 ④가 걸렸던 길).
#[test]
fn table_op_then_undo_save_is_received_bytes() {
    let o = stale_cell_cache_doc();
    let mut e = DocEngine::open(&o).unwrap();
    for (k, cmd) in [
        EditCmd::TableInsertRow { table: first_table(), row: 1, below: true },
        EditCmd::TableDeleteRows { table: first_table(), top: 1, bottom: 1 },
    ]
    .into_iter()
    .enumerate()
    {
        let now = 10_000 * (2 * k as u64 + 1);
        e.apply(&[cmd], now).expect("표 연산");
        e.undo(now + 5_000).unwrap().expect("되돌리기");
        assert_eq!(save(&mut e), o, "{k}: 표 연산을 되돌린 뒤 저장");
    }
}

#[test]
fn edited_save_changes_only_edited_unit() {
    let o = stale_cell_cache_doc();
    let mut e = DocEngine::open(&o).unwrap();
    insert(&mut e, TEXT_PARA, "가", 10_000);
    let out = save(&mut e);
    assert_eq!(changed(&o, &out), vec![SECTION0.to_string(), TAGS.to_string()], "바뀐 스트림");
    let (uo, ux) = (section_units(&o), section_units(&out));
    assert_eq!(uo.len(), ux.len(), "단위 수");
    let diff: Vec<usize> = uo.iter().zip(&ux).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).collect();
    assert_eq!(diff, vec![TEXT_PARA as usize], "고친 단위만 다르다(표 칸 줄 배치는 O 그대로)");
    // 표지는 O 바이트 뒤에 고친 구역 하나만 덧붙는다.
    let (to, tx) = (&streams(&o)[TAGS], &streams(&out)[TAGS]);
    assert!(tx.starts_with(to) && tx.len() == to.len() + 32, "표지 덧붙음");
}

/// 한 번 연 동안 여러 번 저장해도(자동 저장) 표지가 자라지 않는다: 병합 기준(O)이 그대로라 늘 O + 지금 구역 하나다.
#[test]
fn repeated_saves_do_not_grow_tags() {
    let o = stale_cell_cache_doc();
    let base_len = streams(&o)[TAGS].len();
    let mut e = DocEngine::open(&o).unwrap();
    for k in 0..4u64 {
        insert(&mut e, TEXT_PARA, "가", 10_000 * (k + 1));
        let out = save(&mut e);
        assert_eq!(streams(&out)[TAGS].len(), base_len + 32, "{k}번째 저장");
    }
    let out = save(&mut e);
    assert_eq!(streams(&out)[TAGS].len(), base_len + 32, "고치지 않고 한 번 더");
}

/// 새 문서(M3f): `blank_bytes`는 표지 스트림이 없다(rhwp가 틀의 원본 구역 바이트를 그대로 써서 인증하지 않는다).
/// 그래서 rhwp가 쓴 문서지만 이 갱신을 타지 않는다. 고치지 않고·고쳤다 되돌린 뒤 저장은 받은 바이트, 고친 저장과
/// 다시 열어 고친 저장은 검증을 통과하고 표지를 만들지 않는다.
#[test]
fn blank_doc_round_trips() {
    let o = blank_bytes(DocFormat::Hwp).unwrap();
    assert!(!streams(&o).contains_key(TAGS), "빈 문서에는 표지가 없다");
    let mut e = DocEngine::open(&o).unwrap();
    assert_eq!(save(&mut e), o, "고치지 않고 저장");
    insert(&mut e, 0, "가", 10_000);
    e.undo(20_000).unwrap().expect("되돌리기");
    assert_eq!(save(&mut e), o, "고쳤다 되돌린 뒤 저장");
    let mut cur = o;
    for k in 0..3u64 {
        let mut e = DocEngine::open(&cur).unwrap();
        insert(&mut e, 0, "가", 10_000 * (k + 1));
        let out = save(&mut e);
        assert_eq!(changed(&cur, &out), vec![SECTION0.to_string()], "{k}: 바뀐 스트림");
        let mut again = DocEngine::open(&out).unwrap();
        assert_eq!(save(&mut again), out, "{k}: 다시 열어 고치지 않고 저장");
        cur = out;
    }
}
