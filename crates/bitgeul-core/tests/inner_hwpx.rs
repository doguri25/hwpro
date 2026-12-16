//! M3a hwpx 단위 안 세 갈래 병합(T7). `cargo test -p bitgeul-core --all-features --test inner_hwpx`
//!
//! 시험 문서는 `inner_hwpx_fixture`(문단·칸 번호는 `EditFixture::Table`과 같다. 표 단위 = 구역 0 문단 1, 칸 3 문단 0
//! "칸4"만 참으로 잠김, 칸 0 문단 1이 안쪽 표를 품음). rhwp가 만든 hwpx에는 줄 배치(`linesegarray`)가 없어 줄 수를 알 수
//! 없으므로, 높이 규칙을 보는 시험은 모든 문단에 줄 배치 한 줄을 넣은 문서(`segs`)를 쓴다(한컴 문서는 줄 배치를 쓴다).
//! rhwp는 칸 글이 한 줄 그대로여도 표 높이(`tbl/sz@height`)를 다시 잰다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::tree::{hwpx_tree, Node};
use bitgeul_core::preserve::{
    merge, text_walk, verify, verify_units, CaptureOptions, LayoutPolicy, MergeReport, PreserveError,
    PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, EditCmd, NotEditableReason, TextPos};
use bitgeul_core::testkit::{caption_table_fixture, inner_hwpx_fixture, long_table_fixture, LONG_TABLE_ROWS};
use rhwp::DocumentCore;

// ---- 도우미 ----

const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: false, ext_payload: false };

/// 단위 안 병합(①만)을 켜고 연다.
fn on(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    e.set_capture_options_for_test(INNER);
    e
}

/// 바깥 표 칸 `cell`의 문단 `para`, 글자 `offset`.
fn cp(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

/// 칸 0 문단 1의 안쪽 표, 안쪽 칸 0의 문단 0.
fn nested(offset: u32) -> TextPos {
    TextPos {
        section: 0,
        para: 1,
        offset,
        cell: vec![CellStep { control: 0, cell: 0, para: 1 }, CellStep { control: 0, cell: 0, para: 0 }],
    }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

fn split(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

fn join(at: TextPos) -> EditCmd {
    EditCmd::JoinWithPrevious { at }
}

fn replace(start: TextPos, end: TextPos, text: &str, expect: &str) -> EditCmd {
    EditCmd::ReplaceRange { start, end, text: text.to_string(), expect: expect.to_string() }
}

fn long() -> String {
    "가나".repeat(40)
}

/// 저장 길: 내보내기 → 병합 → 단위 검사 → 검증(모두 통과해야 한다).
fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    save_with(e, &PreserveOptions::default())
}

fn save_with(e: &mut DocEngine, opt: &PreserveOptions) -> (SaveSnapshot, Vec<u8>) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, opt).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    (snap, out)
}

fn report(snap: &SaveSnapshot) -> MergeReport {
    merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합").1
}

fn section(b: &[u8]) -> String {
    let p = section_paths(b).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut x = String::new();
    z.by_name(p.trim_start_matches('/')).expect("구역").read_to_string(&mut x).expect("구역 읽기");
    x
}

fn units(b: &[u8]) -> Vec<String> {
    let x = section(b);
    let pfx = section_prefix(&x).expect("접두어");
    top_units(&x, &pfx).expect("단위").into_iter().map(|r| x[r].to_string()).collect()
}

/// 구역 0 단위 `k`.
fn unit(b: &[u8], k: usize) -> String {
    units(b).swap_remove(k)
}

/// 기준의 R0' 단위 1(O 꼴).
fn r0_unit(snap: &SaveSnapshot) -> String {
    let UnitLock::Inner(u) = snap.base.unit_lock(0, 1) else { panic!("단위 1이 Inner가 아님: {:?}", snap.base) };
    String::from_utf8(u.r0.to_vec()).expect("UTF-8")
}

fn tree_of(u: &str) -> Node {
    hwpx_tree(u).expect("나무")
}

/// 뿌리에서 자식 순번을 따라 내려간 마디.
fn node_at(u: &str, path: &[usize]) -> Node {
    let mut n = tree_of(u);
    for &i in path {
        let c = n.children().nth(i).unwrap_or_else(|| panic!("자식 {i} 없음")).clone();
        n = c;
    }
    n
}

/// 마디 자기 조각들(사이는 `|`).
fn own(u: &str, path: &[usize]) -> String {
    let n = node_at(u, path);
    n.own().map(|r| &u[r.clone()]).collect::<Vec<_>>().join("|")
}

fn span(u: &str, path: &[usize]) -> String {
    u[node_at(u, path).span()].to_string()
}

/// 바깥 표, 안쪽 표.
const OUTER: &[usize] = &[0];
const INNER_TBL: &[usize] = &[0, 0, 1, 0];

/// 바깥 표 칸 `cell`(캡션 없는 표에서 목록 순번 = 칸 순번)의 문단 `para`.
fn cell_para(u: &str, cell: usize, para: usize) -> String {
    span(u, &[0, cell, para])
}

/// 바깥 표 칸 목록 `cell`의 머리(여는 태그와 닫는 태그, 문단 사이 조각은 뺌).
fn list_head(u: &str, cell: usize) -> (String, String) {
    let n = node_at(u, &[0, cell]);
    let p: Vec<&str> = n.own().map(|r| &u[r.clone()]).collect();
    (p[0].to_string(), p[p.len() - 1].to_string())
}

/// 표 마디 자기 부분 첫 `sz`의 `height`.
fn height(u: &str, path: &[usize]) -> i64 {
    let s = own(u, path);
    let at = s.find(":sz ").expect("sz");
    let v = &s[at..];
    let h = v.find(" height=\"").expect("height") + 9;
    v[h..h + v[h..].find('"').unwrap()].parse().expect("수")
}

/// 표 자기 부분에서 첫 `sz@height` 값을 지운 것.
fn without_height(u: &str, path: &[usize]) -> String {
    let s = own(u, path);
    let at = s.find(":sz ").expect("sz");
    let h = at + s[at..].find(" height=\"").expect("height") + 9;
    let e = h + s[h..].find('"').unwrap();
    format!("{}{}", &s[..h], &s[e..])
}

/// 줄 배치 요소를 뺀 글.
fn strip_segs(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("<hp:linesegarray>") {
        out.push_str(&rest[..i]);
        let e = rest[i..].find("</hp:linesegarray>").expect("줄 배치 닫힘") + i + "</hp:linesegarray>".len();
        rest = &rest[e..];
    }
    out.push_str(rest);
    out
}

/// 구역 0 XML을 `f`로 고친 hwpx(다른 항목은 그대로).
fn with_section0(o: &[u8], f: impl Fn(&str) -> String) -> Vec<u8> {
    let p = section_paths(o).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).unwrap().name().unwrap().into_owned();
        if name != p.trim_start_matches('/') {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
            continue;
        }
        let mut x = String::new();
        z.by_index(i).unwrap().read_to_string(&mut x).unwrap();
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file(name, opts).unwrap();
        w.write_all(f(&x).as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// 모든 문단에 줄 배치 한 줄을 넣은 `inner_hwpx_fixture`(한컴 문서처럼 줄 수를 알 수 있다).
fn segs() -> Vec<u8> {
    let seg = r#"<hp:linesegarray><hp:lineseg textpos="0" vertpos="0" vertsize="1000" textheight="1000" baseline="850" spacing="600" horzpos="0" horzsize="18000" flags="393216"/></hp:linesegarray></hp:p>"#;
    with_section0(&inner_hwpx_fixture(), |x| x.replace("</hp:p>", seg))
}

fn reopen_text(b: &[u8]) -> Vec<String> {
    text_walk(&DocumentCore::from_bytes(b).expect("다시 열기"))
}

fn inner_conflict(e: PreserveError) -> &'static str {
    match e {
        PreserveError::InnerConflict { section: 0, why } => why,
        other => panic!("InnerConflict가 아님: {other:?}"),
    }
}

// ---- 시험 ----

#[test]
fn short_insert_keeps_table_header() {
    let o = segs();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ou, xu, ru) = (unit(&o, 1), unit(&out, 1), unit(&snap.r1, 1));
    assert_ne!(height(&ru, OUTER), height(&r0_unit(&snap), OUTER), "시험 준비: rhwp가 표 높이를 다시 잰다");
    assert_eq!(own(&xu, OUTER), own(&ou, OUTER), "표 자기 부분은 O 그대로(줄 수가 그대로라 높이도)");
    for c in 0..4 {
        assert_eq!(own(&xu, &[0, c]), own(&ou, &[0, c]), "칸 {c} 목록 머리(textWidth 포함) O 그대로");
    }
    for (c, p) in [(0, 0), (0, 1), (0, 2), (2, 0), (3, 0)] {
        assert_eq!(strip_segs(&cell_para(&xu, c, p)), strip_segs(&cell_para(&ou, c, p)), "칸 {c} 문단 {p}");
    }
    assert!(reopen_text(&out).contains(&"칸2가나".to_string()));
    assert_eq!(report(&snap).inner, 1);
    // 이웃 단위는 O 그대로.
    assert_eq!(unit(&out, 0), unit(&o, 0));
    assert_eq!(unit(&out, 2), unit(&o, 2));
}

#[test]
fn long_insert_adds_height_delta() {
    let o = segs();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), &long())], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ou, xu, ru, bu) = (unit(&o, 1), unit(&out, 1), unit(&snap.r1, 1), r0_unit(&snap));
    let delta = height(&ru, OUTER) - height(&bu, OUTER);
    assert!(delta > 0, "시험 준비: 칸이 여러 줄이 되어 표가 커진다");
    assert_eq!(height(&xu, OUTER), height(&ou, OUTER) + delta, "높이 = O + (R1 − R0')");
    assert_eq!(without_height(&xu, OUTER), without_height(&ou, OUTER), "높이 밖은 O");
    for c in 0..4 {
        assert_eq!(own(&xu, &[0, c]), own(&ou, &[0, c]), "칸 {c} 목록 머리");
    }
    for (c, p) in [(0, 0), (2, 0), (3, 0)] {
        assert_eq!(strip_segs(&cell_para(&xu, c, p)), strip_segs(&cell_para(&ou, c, p)), "칸 {c} 문단 {p}");
    }
    assert_eq!(span(&xu, INNER_TBL), span(&ou, INNER_TBL), "안쪽 표는 O");
    assert!(cell_para(&xu, 1, 0).matches("<hp:lineseg ").count() > 1, "고친 문단은 R1 줄 배치");
}

#[test]
fn short_insert_with_rhwp_height_change_keeps_o_height() {
    // rhwp가 고친 칸이 한 줄 그대로인데도 높이를 다시 잰다(위 시험의 준비 단언). 줄 수가 그대로면 O 높이.
    let o = segs();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
    let (snap, out) = save(&mut e);
    assert_ne!(height(&unit(&snap.r1, 1), OUTER), height(&r0_unit(&snap), OUTER));
    assert_eq!(height(&unit(&out, 1), OUTER), height(&unit(&o, 1), OUTER));

    // 손으로: 글은 그대로이고 R1 높이만 바꾼다 → 표 단위가 O 그대로.
    for o in [inner_hwpx_fixture(), segs()] {
        let mut e = on(&o);
        e.ensure_base_for_test().unwrap();
        let snap = e.export_for_save().unwrap();
        let r1 = with_section0(&snap.r1, |x| x.replacen("height=\"6012\"", "height=\"7000\"", 1));
        assert_ne!(unit(&r1, 1), unit(&snap.r1, 1), "시험 준비: 표 높이를 바꿈");
        let (out, rep) = merge(&snap.base, &r1, &snap.journal, &PreserveOptions::default()).expect("병합");
        assert_eq!(rep.inner, 1);
        assert_eq!(unit(&out, 1), unit(&o, 1));
    }
}

#[test]
fn split_and_join_patch_list_count() {
    let o = segs();
    let mut e = on(&o);
    e.apply(&[split(cp(1, 0, 1))], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ou, xu) = (unit(&o, 1), unit(&out, 1));
    let delta = height(&unit(&snap.r1, 1), OUTER) - height(&r0_unit(&snap), OUTER);
    assert_eq!(height(&xu, OUTER), height(&ou, OUTER) + delta, "문단 수가 바뀌어 높이 변화량");
    assert_eq!(without_height(&xu, OUTER), without_height(&ou, OUTER));
    assert_eq!(node_at(&xu, &[0, 1]).children().count(), 2, "칸 1 문단 둘");
    assert_eq!(list_head(&xu, 1), list_head(&ou, 1), "칸 1 목록 머리는 O");
    for (c, p) in [(0, 0), (2, 0), (3, 0)] {
        assert_eq!(strip_segs(&cell_para(&xu, c, p)), strip_segs(&cell_para(&ou, c, p)), "칸 {c} 문단 {p}");
    }
    // 다시 합치면 단위 = O(줄 배치 이식만).
    e.apply(&[join(cp(1, 1, 0))], 10_000).unwrap();
    let (_, out) = save(&mut e);
    assert_eq!(strip_segs(&unit(&out, 1)), strip_segs(&ou));
}

#[test]
fn split_undo_redo_then_save() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    e.apply(&[split(cp(1, 0, 1))], 0).unwrap();
    e.undo(10_000).unwrap();
    e.redo(20_000).unwrap();
    e.apply(&[insert(cp(1, 1, 1), "가")], 30_000).unwrap();
    let (_, out) = save(&mut e);
    let xu = unit(&out, 1);
    assert_eq!(node_at(&xu, &[0, 1]).children().count(), 2, "칸 1 문단 수 = 모형");
    let t = reopen_text(&out);
    assert!(t.contains(&"칸".to_string()) && t.contains(&"2가".to_string()), "{t:?}");
    let ou = unit(&o, 1);
    for (c, p) in [(0, 0), (2, 0), (3, 0)] {
        assert_eq!(cell_para(&xu, c, p), cell_para(&ou, c, p), "칸 {c} 문단 {p}");
    }
}

#[test]
fn delete_and_replace_in_cell() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    e.apply(&[EditCmd::DeleteRange { from: cp(1, 0, 0), to: cp(1, 0, 1) }], 0).unwrap();
    e.apply(&[replace(cp(2, 0, 0), cp(2, 0, 1), "셀", "칸")], 10_000).unwrap();
    let (_, out) = save(&mut e);
    let (ou, xu) = (unit(&o, 1), unit(&out, 1));
    let t = reopen_text(&out);
    assert!(t.contains(&"2".to_string()) && t.contains(&"셀3".to_string()), "{t:?}");
    for (c, p) in [(0, 0), (0, 1), (0, 2), (3, 0)] {
        assert_eq!(cell_para(&xu, c, p), cell_para(&ou, c, p), "칸 {c} 문단 {p}");
    }
}

#[test]
fn replace_all_across_cells_saves() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    let cmds: Vec<EditCmd> = [2u32, 1, 0].iter().map(|&c| replace(cp(c, 0, 0), cp(c, 0, 1), "셀", "칸")).collect();
    e.apply(&cmds, 0).unwrap();
    let (snap, out) = save(&mut e);
    assert_eq!(report(&snap).inner, 1);
    let (ou, xu, ru) = (unit(&o, 1), unit(&out, 1), unit(&snap.r1, 1));
    for c in 0..3 {
        assert_eq!(cell_para(&xu, c, 0), cell_para(&ru, c, 0), "칸 {c}: R1 것");
        assert!(cell_para(&xu, c, 0).contains(&format!("셀{}", c + 1)));
    }
    assert_eq!(cell_para(&xu, 3, 0), cell_para(&ou, 3, 0), "칸4는 O");
    assert_eq!(span(&xu, INNER_TBL), span(&ou, INNER_TBL));
    for c in 0..4 {
        assert_eq!(own(&xu, &[0, c]), own(&ou, &[0, c]), "칸 {c} 목록 머리");
    }
}

#[test]
fn nested_cell_edit_saves() {
    let o = segs();
    let mut e = on(&o);
    e.apply(&[insert(nested(2), "나")], 0).unwrap();
    let (_, out) = save(&mut e);
    let (ou, xu) = (unit(&o, 1), unit(&out, 1));
    assert_eq!(own(&xu, INNER_TBL), own(&ou, INNER_TBL), "안쪽 표 머리 O(줄 수 그대로)");
    assert_eq!(own(&xu, OUTER), own(&ou, OUTER), "바깥 표 머리 O");
    assert_eq!(own(&xu, &[0, 0, 1]), own(&ou, &[0, 0, 1]), "품은 문단 자기 부분 O");
    assert!(reopen_text(&out).contains(&"안칸나".to_string()));
    for c in 1..4 {
        assert_eq!(strip_segs(&cell_para(&xu, c, 0)), strip_segs(&cell_para(&ou, c, 0)), "칸 {c}");
    }
}

#[test]
fn nested_long_insert_grows_both_heights() {
    let o = segs();
    let mut e = on(&o);
    e.apply(&[insert(nested(2), &long())], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ou, xu, ru, bu) = (unit(&o, 1), unit(&out, 1), unit(&snap.r1, 1), r0_unit(&snap));
    for (what, path) in [("안쪽", INNER_TBL), ("바깥", OUTER)] {
        let delta = height(&ru, path) - height(&bu, path);
        if path == INNER_TBL {
            // rhwp 0.9.2는 안쪽 표 높이만 다시 재고 바깥 표 높이는 그대로 쓴다(바깥 변화량 0 → O 높이).
            assert!(delta > 0, "시험 준비: 안쪽 표가 커진다");
        }
        assert_eq!(height(&xu, path), height(&ou, path) + delta, "{what} 표 높이");
        assert_eq!(without_height(&xu, path), without_height(&ou, path), "{what} 표 높이 밖");
    }
    assert!(reopen_text(&out).iter().any(|t| t.starts_with("안칸가나")));
}

#[test]
fn empty_cell_paragraphs_split_and_save() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    // 칸 0 문단 2는 빈 문단. 두 번 나누어 빈 문단 셋.
    e.apply(&[split(cp(0, 2, 0))], 0).unwrap();
    e.apply(&[split(cp(0, 3, 0))], 10_000).unwrap();
    e.apply(&[insert(cp(0, 4, 0), "끝")], 20_000).unwrap();
    let (_, out) = save(&mut e);
    let (ou, xu) = (unit(&o, 1), unit(&out, 1));
    assert_eq!(node_at(&xu, &[0, 0]).children().count(), 5);
    assert_eq!(cell_para(&xu, 0, 0), cell_para(&ou, 0, 0), "칸1 O");
    assert_eq!(cell_para(&xu, 0, 1), cell_para(&ou, 0, 1), "품은 문단 O");
    assert_eq!(cell_para(&xu, 0, 2), cell_para(&ou, 0, 2), "원본 빈 문단(지도 짝)은 O");
    assert!(cell_para(&xu, 0, 4).contains("끝"));
    for c in 1..4 {
        assert_eq!(cell_para(&xu, c, 0), cell_para(&ou, c, 0), "칸 {c}");
    }
}

#[test]
fn page_spanning_table_long_insert() {
    let o = long_table_fixture(true);
    let mut e = on(&o);
    let cell = u32::from(LONG_TABLE_ROWS) * 2 - 2;
    e.apply(&[insert(cp(cell, 0, 0), &long())], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let (out, rep) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    assert_eq!(rep.inner, 1);
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(_) | Err(VerifyFailure::PageCount { .. }) => {}
        Err(other) => panic!("검증: {other:?}"),
    }
}

#[test]
fn keep_original_layout_policy() {
    let o = segs();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
    let opt = PreserveOptions { layout: LayoutPolicy::KeepOriginal, ..PreserveOptions::default() };
    let (_, out) = save_with(&mut e, &opt);
    let (ou, xu) = (unit(&o, 1), unit(&out, 1));
    for (c, p) in [(0, 0), (0, 1), (0, 2), (2, 0), (3, 0)] {
        assert_eq!(cell_para(&xu, c, p), cell_para(&ou, c, p), "칸 {c} 문단 {p}: 줄 배치까지 O");
    }
}

#[test]
fn edit_then_undo_saves_original() {
    let segs_o = segs();
    for o in [inner_hwpx_fixture(), segs_o.clone()] {
        let mut e = on(&o);
        e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
        e.undo(10_000).unwrap();
        let (_, out) = save(&mut e);
        if o == segs_o {
            // rhwp는 되돌린 뒤에도 다시 잰 줄 배치를 들고 있다: O 단위에 줄 배치만 이식된다.
            assert_eq!(units(&out).iter().map(|u| strip_segs(u)).collect::<Vec<_>>(), units(&o).iter().map(|u| strip_segs(u)).collect::<Vec<_>>());
            assert_eq!(own(&unit(&out, 1), OUTER), own(&unit(&o, 1), OUTER), "표 높이도 O");
        } else {
            assert_eq!(out, o, "줄 배치가 없는 문서는 받은 바이트 그대로");
        }
    }
}

#[test]
fn locked_cell_change_is_refused() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    e.force_skip_locks_for_test();
    e.apply(&[insert(cp(3, 0, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let err = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap_err();
    assert_eq!(inner_conflict(err), "자기 부분");
}

#[test]
fn caption_cells_edit_saves() {
    // 캡션 표에 표 머리 손잡이(칸·캡션 목록 `textWidth`, rhwp는 0으로 다시 쓴다)를 단다.
    let plain = caption_table_fixture(true);
    assert!(section(&plain).contains("textWidth=\"0\""), "시험 준비");
    let o = with_section0(&plain, |x| x.replace("textWidth=\"0\"", "textWidth=\"777\""));
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가")], 0).unwrap();
    assert!(matches!(e.base_for_test().unwrap().unit_lock(0, 1), UnitLock::Inner(_)), "표 단위 Inner");
    let (snap, out) = save(&mut e);
    assert_eq!(report(&snap).inner, 1);
    let (ou, xu) = (unit(&o, 1), unit(&out, 1));
    let tbl = node_at(&ou, OUTER);
    let cap = tbl.children().position(|l| l.caption).expect("캡션 목록");
    assert_eq!(span(&xu, &[0, cap]), span(&ou, &[0, cap]), "캡션 목록 = O");
    assert!(span(&xu, &[0, cap]).contains("표 제목"));
    assert!(reopen_text(&out).contains(&"칸2가".to_string()));
    assert_eq!(own(&xu, OUTER), own(&ou, OUTER));
}

#[test]
fn merged_unit_uses_o_prefixes() {
    let o = with_section0(&inner_hwpx_fixture(), |x| {
        x.replace("xmlns:hp=", "xmlns:ns1=").replace("<hp:", "<ns1:").replace("</hp:", "</ns1:")
    });
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가")], 0).unwrap();
    assert!(matches!(e.base_for_test().unwrap().unit_lock(0, 1), UnitLock::Inner(_)), "표 단위 Inner");
    let (snap, out) = save(&mut e);
    assert_eq!(report(&snap).inner, 1);
    let xu = unit(&out, 1);
    assert!(!xu.contains("<hp:") && !xu.contains("</hp:"), "R1 접두어가 남으면 안 된다");
    assert!(xu.contains("칸2가"));
    assert_eq!(own(&xu, OUTER), own(&unit(&o, 1), OUTER));
}

#[test]
fn other_units_in_section_are_original() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(2, 0, 0), "가")], 0).unwrap();
    let (_, out) = save(&mut e);
    let (ox, xx) = (section(&o), section(&out));
    let (ro, rx) = (top_units(&ox, "hp").unwrap(), top_units(&xx, "hp").unwrap());
    assert_eq!(ro.len(), rx.len());
    assert_eq!(xx[..rx[1].start], ox[..ro[1].start], "단위 1 앞 원문(단위 0 포함) O");
    assert_eq!(xx[rx[1].end..], ox[ro[1].end..], "단위 1 뒤 원문(단위 2 포함) O");
    assert!(xx[rx[1].clone()].contains("가칸3"));
}

#[test]
fn new_split_paragraph_with_unknown_item_is_refused() {
    let o = inner_hwpx_fixture();
    let mut e = on(&o);
    e.apply(&[split(cp(1, 0, 1))], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    // 나눈 새 문단("2")의 묶음에 O·R1 어디에도 없는 묶음 항목 참조를 붙인다.
    let pat = "<hp:run charPrIDRef=\"0\"><hp:t>2</hp:t>";
    assert_eq!(section(&snap.r1).matches(pat).count(), 1, "시험 준비");
    let r1 = with_section0(&snap.r1, |x| {
        x.replace(pat, "<hp:run charPrIDRef=\"0\" binaryItemIDRef=\"nope\"><hp:t>2</hp:t>")
    });
    match merge(&snap.base, &r1, &snap.journal, &PreserveOptions::default()) {
        Err(PreserveError::Unsupported) | Err(PreserveError::InnerConflict { why: "조각 고치기", .. }) => {}
        other => panic!("거절되어야 한다: {:?}", other.map(|(_, r)| r)),
    }
}
