//! M3a 병합본 단위 검사 `verify_units`(T8). `cargo test -p bitgeul-core --all-features --test inner_verify`
//!
//! 시험 문서는 `inner_hwp_fixture`·`inner_hwpx_fixture`(문단·칸 번호는 `EditFixture::Table`과 같다. 표 단위 = 구역 0
//! 문단 1은 `Inner`, 칸 3 문단 0 "칸4"만 참으로 잠김, 칸 0 문단 1이 안쪽 표를 품음)와 M2 문서(`hwp_fixture` 등).
//! 단위 안 병합은 `set_capture_options_for_test`로 켠다. 망가뜨린 병합본은 병합본 구역 0을 손으로 고쳐 만든다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, parse_recs, plain, units, Rec, TAG_CTRL_HEADER, TAG_LIST_HEADER,
    TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT,
};
use bitgeul_core::preserve::tree::{hwp_tree, Node};
use bitgeul_core::preserve::{
    merge, text_walk, verify, verify_units, CaptureOptions, LayoutPolicy, PreserveBase, PreserveError,
    PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, EditCmd, NotEditableReason, TextPos};
use bitgeul_core::testkit::{
    caption_table_fixture, hwp_fixture, hwpx_fixture, inner_hwp_fixture, inner_hwpx_fixture, locked_hwp_fixture,
    locked_hwpx_fixture,
};
use rhwp::DocumentCore;

// ---- 도우미 ----

const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: false, ext_payload: false };

/// 연다(hwpx가 아직 고칠 수 없게 묶여 있으면 푼다). `inner`면 단위 안 병합(①만)을 켠다.
fn open(o: &[u8], inner: bool) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    if inner {
        e.set_capture_options_for_test(INNER);
    }
    e
}

fn on(o: &[u8]) -> DocEngine {
    open(o, true)
}

fn step(cell: u32, para: u32) -> CellStep {
    CellStep { control: 0, cell, para }
}

/// 바깥 표 칸 `cell`의 문단 `para`, 글자 `offset`.
fn cp(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(cell, para)] }
}

/// 바깥 칸 0의 문단 `holder`가 품은 안쪽 표, 안쪽 칸 0의 문단 0, 글자 `offset`.
fn nested_at(holder: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(0, holder), step(0, 0)] }
}

fn nested(offset: u32) -> TextPos {
    nested_at(1, offset)
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

fn delete(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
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

/// 요청 묶음들을 차례로 적용한다(묶음마다 시각을 띄워 되돌리기 묶음을 가른다).
fn run(e: &mut DocEngine, batches: &[Vec<EditCmd>]) {
    for (i, b) in batches.iter().enumerate() {
        e.apply(b, i as u64 * 10_000).unwrap_or_else(|err| panic!("묶음 {i}: {err:?}"));
    }
}

/// 내보내고 병합한다(병합은 성공해야 한다).
fn merged(e: &mut DocEngine, opt: &PreserveOptions) -> (SaveSnapshot, Vec<u8>) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, opt).expect("병합");
    (snap, out)
}

fn check(snap: &SaveSnapshot, out: &[u8]) -> Result<(), VerifyFailure> {
    verify_units(&snap.base, out, &snap.r1, &snap.journal)
}

fn is_hwpx(b: &[u8]) -> bool {
    b.starts_with(b"PK")
}

// ---- hwp 손질 ----

/// 파일의 풀린 구역 0 스트림.
fn section0(file: &[u8]) -> Vec<u8> {
    let s = cfb_streams(file).expect("CFB");
    let comp = compressed(&s).expect("압축 플래그");
    plain(&s, "/BodyText/Section0", comp).expect("구역 0")
}

/// 파일의 구역 0 스트림을 `sec`(풀린 레코드)로 바꾼 파일.
fn with_hwp_section0(file: &[u8], sec: &[u8]) -> Vec<u8> {
    let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축 플래그");
    let data = if comp { deflate(sec) } else { sec.to_vec() };
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
    c.create_stream("/BodyText/Section0").expect("구역 0").write_all(&data).expect("쓰기");
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

/// 구역 0 스트림 안 단위 `k`의 시작과 그 나무.
fn hwp_unit(sec: &[u8], k: usize) -> (usize, Node) {
    let u = units(&parse_recs(sec).expect("레코드"))[k];
    (u.start, hwp_tree(&sec[u.start..u.end]).expect("나무"))
}

/// 단위 1 바깥 표 칸 `cell`의 문단 `para` 마디.
fn hwp_cell_para(root: &Node, cell: usize, para: usize) -> Node {
    let t = root.children().find(|c| c.is_table()).expect("바깥 표");
    t.children().nth(cell).and_then(|l| l.children().nth(para)).expect("칸 문단").clone()
}

/// 마디 자기 레코드 가운데 첫 `tag` 레코드(구역 안 자리).
fn own_rec(sec: &[u8], start: usize, n: &Node, tag: u16) -> Rec {
    n.own()
        .flat_map(|r| {
            let at = start + r.start;
            parse_recs(&sec[at..start + r.end]).expect("레코드").into_iter().map(move |x| Rec {
                start: x.start + at,
                body: x.body + at,
                end: x.end + at,
                ..x
            })
        })
        .find(|x| x.tag == tag)
        .unwrap_or_else(|| panic!("태그 {tag} 레코드 없음"))
}

/// 병합본 구역 0의 단위 1을 `f(구역, 단위 시작, 나무)`로 고친 파일.
fn hwp_corrupt(out: &[u8], f: impl FnOnce(&mut Vec<u8>, usize, &Node)) -> Vec<u8> {
    let mut sec = section0(out);
    let (start, root) = hwp_unit(&sec, 1);
    f(&mut sec, start, &root);
    with_hwp_section0(out, &sec)
}

// ---- hwpx 손질 ----

fn hwpx_section(b: &[u8]) -> String {
    let p = section_paths(b).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut x = String::new();
    z.by_name(p.trim_start_matches('/')).expect("구역").read_to_string(&mut x).expect("구역 읽기");
    x
}

/// 구역 0 XML을 `f`로 고친 hwpx(다른 항목은 그대로).
fn with_hwpx_section0(o: &[u8], f: impl Fn(&str) -> String) -> Vec<u8> {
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

/// 구역 0 단위들(범위).
fn hwpx_units(x: &str) -> Vec<std::ops::Range<usize>> {
    top_units(x, &section_prefix(x).expect("접두어")).expect("단위")
}

/// 병합본 구역 0 단위 `k`를 `f`로 고친 파일.
fn hwpx_corrupt_unit(out: &[u8], k: usize, f: impl Fn(&str) -> String) -> Vec<u8> {
    with_hwpx_section0(out, |x| {
        let r = hwpx_units(x).swap_remove(k);
        let mut s = x.to_string();
        s.replace_range(r.clone(), &f(&x[r]));
        s
    })
}

/// 모든 문단에 줄 배치 한 줄을 넣은 `inner_hwpx_fixture`(한컴 문서처럼 줄 수를 알 수 있다).
fn hwpx_segs() -> Vec<u8> {
    let seg = r#"<hp:linesegarray><hp:lineseg textpos="0" vertpos="0" vertsize="1000" textheight="1000" baseline="850" spacing="600" horzpos="0" horzsize="18000" flags="393216"/></hp:linesegarray></hp:p>"#;
    with_hwpx_section0(&inner_hwpx_fixture(), |x| x.replace("</hp:p>", seg))
}

/// `caption_table_fixture`에 표 머리 손잡이를 단 것(hwp: 모든 목록 머리 속성 비트 25, hwpx: `textWidth`).
fn caption_inner(hwpx: bool) -> Vec<u8> {
    let o = caption_table_fixture(hwpx);
    if hwpx {
        return with_hwpx_section0(&o, |x| x.replace("textWidth=\"0\"", "textWidth=\"777\""));
    }
    let mut sec = section0(&o);
    let recs = parse_recs(&sec).unwrap();
    let u = units(&recs)[1];
    for r in recs.iter().filter(|r| r.start >= u.start && r.end <= u.end && r.tag == TAG_LIST_HEADER) {
        let a = r.body + 2..r.body + 6;
        let v = u32::from_le_bytes(sec[a.clone()].try_into().unwrap()) | (1 << 25);
        sec[a].copy_from_slice(&v.to_le_bytes());
    }
    with_hwp_section0(&o, &sec)
}

/// T6·T7 시나리오(묶음들). 칸 번호는 hwp·hwpx 같다.
fn inner_scenarios() -> Vec<(&'static str, Vec<Vec<EditCmd>>)> {
    vec![
        ("짧게", vec![vec![insert(cp(1, 0, 2), "가나")]]),
        ("길게", vec![vec![insert(cp(1, 0, 2), &long())]]),
        ("나누기", vec![vec![split(cp(0, 0, 1))]]),
        ("나눠 합치기", vec![vec![split(cp(1, 0, 1))], vec![join(cp(1, 1, 0))]]),
        ("지우기·바꾸기", vec![vec![delete(cp(0, 0, 0), cp(0, 0, 1))], vec![replace(cp(1, 0, 0), cp(1, 0, 1), "셀", "칸")]]),
        ("모두 바꾸기", vec![(0..3).map(|k| replace(cp(k, 0, 0), cp(k, 0, 1), "셀", "칸")).collect()]),
        ("겹친 표", vec![vec![insert(nested(2), "가")]]),
        ("겹친 표 길게", vec![vec![insert(nested(2), &long())]]),
        ("빈 문단 나누기", vec![vec![split(cp(0, 2, 0))], vec![split(cp(0, 3, 0))], vec![insert(cp(0, 4, 0), "끝")]]),
        ("바깥 칸 나눈 뒤 겹친 표", vec![vec![split(cp(0, 0, 1))], vec![insert(nested_at(2, 2), "가")]]),
    ]
}

/// 틀린 지도: `f`로 기준의 단위 1 지도를 고쳐 넣는다.
fn with_wrong_map(e: &mut DocEngine, f: impl FnOnce(&mut bitgeul_core::preserve::ParaLock)) {
    let base = e.ensure_base_for_test().expect("기준");
    let mut b: PreserveBase = (*base).clone();
    let UnitLock::Inner(u) = &mut b.locks[0][1] else { panic!("단위 1이 Inner가 아님") };
    f(&mut u.root);
    e.replace_base_for_test(b);
}

// ---- 시험 ----

#[test]
fn verify_units_accepts_real_merges() {
    let docs: [(&str, Vec<u8>); 4] = [
        ("hwp", inner_hwp_fixture()),
        ("hwpx", inner_hwpx_fixture()),
        ("hwpx 줄 배치", hwpx_segs()),
        ("hwp KeepOriginal", inner_hwp_fixture()),
    ];
    for (name, o) in &docs {
        let opt = if name.ends_with("KeepOriginal") {
            PreserveOptions { layout: LayoutPolicy::KeepOriginal, ..PreserveOptions::default() }
        } else {
            PreserveOptions::default()
        };
        for (what, batches) in inner_scenarios() {
            let mut e = on(o);
            run(&mut e, &batches);
            let (snap, out) = merged(&mut e, &opt);
            assert_eq!(check(&snap, &out), Ok(()), "{name} {what}");
        }
    }
    for hwpx in [false, true] {
        let mut e = on(&caption_inner(hwpx));
        run(&mut e, &[vec![insert(cp(1, 0, 2), "가나")]]);
        let (snap, out) = merged(&mut e, &PreserveOptions::default());
        assert!(matches!(snap.base.unit_lock(0, 1), UnitLock::Inner(_)), "캡션 표 Inner");
        assert_eq!(check(&snap, &out), Ok(()), "캡션 표 hwpx={hwpx}");
    }
}

#[test]
fn outer_split_then_nested_edit_saves() {
    // 바깥 칸 0 문단 0을 나누면 안쪽 표를 품은 원본 문단 1이 지금 문단 2가 된다. 그 안칸을 고쳐 저장한다.
    for o in [inner_hwp_fixture(), inner_hwpx_fixture(), hwpx_segs()] {
        let mut e = on(&o);
        run(&mut e, &[vec![split(cp(0, 0, 1))], vec![insert(nested_at(2, 2), "가")]]);
        let (snap, out) = merged(&mut e, &PreserveOptions::default());
        check(&snap, &out).expect("단위 검사");
        verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
        let text = text_walk(&DocumentCore::from_bytes(&out).expect("다시 열기"));
        for t in ["칸", "1", "안칸가"] {
            assert!(text.contains(&t.to_string()), "hwpx={} {t}: {text:?}", is_hwpx(&o));
        }
    }
}

#[test]
fn verify_units_accepts_m2_merges() {
    let scenarios = || -> Vec<(&'static str, Vec<Vec<EditCmd>>)> {
        vec![
            ("넣기", vec![vec![insert(body(0, 0), "고침 ")]]),
            ("나누기", vec![vec![split(body(0, 2))]]),
            ("합치기", vec![vec![join(body(3, 0))]]),
            ("나눠 넣기", vec![vec![split(body(2, 1))], vec![insert(body(3, 0), "새")]]),
        ]
    };
    for o in [hwp_fixture(1), hwpx_fixture(1), locked_hwp_fixture(), locked_hwpx_fixture()] {
        for (what, batches) in scenarios() {
            for inner in [false, true] {
                let mut e = open(&o, inner);
                run(&mut e, &batches);
                let (snap, out) = merged(&mut e, &PreserveOptions::default());
                assert_eq!(check(&snap, &out), Ok(()), "hwpx={} {what} inner={inner}", is_hwpx(&o));
            }
        }
    }
    // 고친 것이 없는 저장(병합본 = O).
    let mut e = open(&hwp_fixture(1), false);
    e.ensure_base_for_test().unwrap();
    let (snap, out) = merged(&mut e, &PreserveOptions::default());
    assert_eq!(check(&snap, &out), Ok(()));
}

#[test]
fn corrupted_merge_is_caught_outside() {
    let outside = Err(VerifyFailure::Outside { section: 0, unit: 1 });
    // hwp: 칸2에 넣은 병합본.
    let mut e = on(&inner_hwp_fixture());
    run(&mut e, &[vec![insert(cp(1, 0, 2), "가나")]]);
    let (snap, out) = merged(&mut e, &PreserveOptions::default());
    assert_eq!(check(&snap, &out), Ok(()), "시험 준비");
    // 고치지 않은 칸 3("칸3") 문단의 PARA_TEXT 한 바이트.
    let bad = hwp_corrupt(&out, |sec, start, root| {
        let r = own_rec(sec, start, &hwp_cell_para(root, 2, 0), TAG_PARA_TEXT);
        sec[r.body] ^= 1;
    });
    assert_eq!(check(&snap, &bad), outside, "칸 글");
    // 바깥 표 CTRL_HEADER 몸 16..20(너비).
    let bad = hwp_corrupt(&out, |sec, start, root| {
        let t = root.children().find(|c| c.is_table()).unwrap().clone();
        let r = own_rec(sec, start, &t, TAG_CTRL_HEADER);
        sec[r.body + 16] ^= 1;
    });
    assert_eq!(check(&snap, &bad), outside, "표 너비");
    // 고친 칸2 문단 PARA_TEXT를 바꿔도 R1과 다르므로 밖이다(병합본 = R1이어야 하는 자리).
    let bad = hwp_corrupt(&out, |sec, start, root| {
        let r = own_rec(sec, start, &hwp_cell_para(root, 1, 0), TAG_PARA_TEXT);
        sec[r.body] ^= 1;
    });
    assert_eq!(check(&snap, &bad), outside, "고친 칸");

    // hwpx: 칸2에 넣은 병합본에서 고치지 않은 칸 3 글.
    let mut e = on(&inner_hwpx_fixture());
    run(&mut e, &[vec![insert(cp(1, 0, 2), "가나")]]);
    let (snap, out) = merged(&mut e, &PreserveOptions::default());
    assert_eq!(check(&snap, &out), Ok(()), "시험 준비");
    let bad = hwpx_corrupt_unit(&out, 1, |u| {
        assert_eq!(u.matches(">칸3<").count(), 1, "시험 준비");
        u.replace(">칸3<", ">칸9<")
    });
    assert_eq!(check(&snap, &bad), outside, "hwpx 칸 글");
    // hwpx: 표 너비(`sz@width`)는 허용 필드가 아니다.
    let bad = hwpx_corrupt_unit(&out, 1, |u| {
        let at = u.find(":sz ").expect("sz");
        let w = at + u[at..].find("width=\"").expect("width") + 7;
        let mut s = u.to_string();
        s.insert(w, '1');
        s
    });
    assert_eq!(check(&snap, &bad), outside, "hwpx 표 너비");
}

#[test]
fn list_count_or_level_error_is_structure() {
    let structure = Err(VerifyFailure::Structure { section: 0, unit: 1 });
    let mut e = on(&inner_hwp_fixture());
    run(&mut e, &[vec![insert(cp(1, 0, 2), "가나")]]);
    let (snap, out) = merged(&mut e, &PreserveOptions::default());
    assert_eq!(check(&snap, &out), Ok(()), "시험 준비");
    // 칸 0 목록 머리 문단 수 + 1.
    let bad = hwp_corrupt(&out, |sec, start, root| {
        let t = root.children().find(|c| c.is_table()).unwrap();
        let l = t.children().next().unwrap().clone();
        let r = own_rec(sec, start, &l, TAG_LIST_HEADER);
        let n = u16::from_le_bytes([sec[r.body], sec[r.body + 1]]) + 1;
        sec[r.body..r.body + 2].copy_from_slice(&n.to_le_bytes());
    });
    assert_eq!(check(&snap, &bad), structure, "목록 문단 수");
    // 칸 3 문단 PARA_TEXT level + 2.
    let bad = hwp_corrupt(&out, |sec, start, root| {
        let r = own_rec(sec, start, &hwp_cell_para(root, 2, 0), TAG_PARA_TEXT);
        let h = u32::from_le_bytes(sec[r.start..r.start + 4].try_into().unwrap());
        let level = ((h >> 10) & 0x3ff) + 2;
        let h = (h & !(0x3ff << 10)) | (level << 10);
        sec[r.start..r.start + 4].copy_from_slice(&h.to_le_bytes());
    });
    assert_eq!(check(&snap, &bad), structure, "레코드 level");
}

#[test]
fn locked_unit_must_stay_original() {
    // M2 문서: 잠긴 문단 1은 두고 문단 2를 고친 병합본에서 단위 1을 R1 것으로 바꾼다.
    let outside = Err(VerifyFailure::Outside { section: 0, unit: 1 });
    let mut e = open(&locked_hwpx_fixture(), false);
    run(&mut e, &[vec![insert(body(2, 0), "고침 ")]]);
    let (snap, out) = merged(&mut e, &PreserveOptions::default());
    assert_eq!(check(&snap, &out), Ok(()), "시험 준비");
    let r1_unit = {
        let x = hwpx_section(&snap.r1);
        let r = hwpx_units(&x).swap_remove(1);
        x[r].to_string()
    };
    let bad = hwpx_corrupt_unit(&out, 1, |_| r1_unit.clone());
    assert_ne!(bad, out, "시험 준비");
    assert_eq!(check(&snap, &bad), outside, "hwpx 잠긴 단위");

    let mut e = open(&locked_hwp_fixture(), false);
    run(&mut e, &[vec![insert(body(2, 0), "고침 ")]]);
    let (snap, out) = merged(&mut e, &PreserveOptions::default());
    assert_eq!(check(&snap, &out), Ok(()), "시험 준비");
    let r1 = section0(&snap.r1);
    let ru = units(&parse_recs(&r1).unwrap())[1];
    let mut sec = section0(&out);
    let xu = units(&parse_recs(&sec).unwrap())[1];
    sec.splice(xu.start..xu.end, r1[ru.start..ru.end].iter().copied());
    assert_eq!(check(&snap, &with_hwp_section0(&out, &sec)), outside, "hwp 잠긴 단위");
}

#[test]
fn layout_only_differences_pass() {
    // hwp: 고치지 않은 칸 3 문단의 줄 배치(PARA_LINE_SEG 몸, PARA_HEADER 줄 수)만 바꾼 병합본.
    let mut e = on(&inner_hwp_fixture());
    run(&mut e, &[vec![insert(cp(1, 0, 2), "가나")]]);
    let opt = PreserveOptions { layout: LayoutPolicy::KeepOriginal, ..PreserveOptions::default() };
    let (snap, out) = merged(&mut e, &opt);
    let moved = hwp_corrupt(&out, |sec, start, root| {
        let p = hwp_cell_para(root, 2, 0);
        let seg = own_rec(sec, start, &p, TAG_PARA_LINE_SEG);
        sec[seg.body + 4] ^= 0x10;
        let head = own_rec(sec, start, &p, TAG_PARA_HEADER);
        sec[head.body + 16] ^= 1;
    });
    assert_ne!(moved, out, "시험 준비");
    assert_eq!(check(&snap, &moved), Ok(()), "hwp 줄 배치만");

    // hwpx: 고치지 않은 칸 3 문단의 줄 배치 값.
    let mut e = on(&hwpx_segs());
    run(&mut e, &[vec![insert(cp(1, 0, 2), "가나")]]);
    let (snap, out) = merged(&mut e, &opt);
    let moved = hwpx_corrupt_unit(&out, 1, |u| {
        let at = u.find(">칸3<").expect("칸3");
        let seg = at + u[at..].find("vertpos=\"0\"").expect("줄 배치");
        let mut s = u.to_string();
        s.replace_range(seg..seg + 11, "vertpos=\"7\"");
        s
    });
    assert_ne!(moved, out, "시험 준비");
    assert_eq!(check(&snap, &moved), Ok(()), "hwpx 줄 배치만");
}

#[test]
fn wrong_map_is_refused_by_merge() {
    for o in [inner_hwp_fixture(), inner_hwpx_fixture()] {
        let mut e = on(&o);
        assert!(e.apply(&[insert(cp(3, 0, 0), "가")], 0).is_err(), "시험 준비: 칸4는 잠겼다");
        with_wrong_map(&mut e, |root| {
            root.controls[0].as_mut().expect("표 지도").cells[3].paras[0].text = true;
        });
        e.apply(&[insert(cp(3, 0, 0), "가")], 10_000).expect("틀린 지도로는 고칠 때 통과");
        let snap = e.export_for_save().unwrap();
        let err = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap_err();
        assert_eq!(err, PreserveError::InnerConflict { section: 0, why: "자기 부분" }, "hwpx={}", is_hwpx(&o));
    }
}

#[test]
fn wrong_tree_index_is_refused() {
    for o in [inner_hwp_fixture(), inner_hwpx_fixture()] {
        let mut e = on(&o);
        with_wrong_map(&mut e, |root| {
            let t = root.controls[0].as_mut().expect("표 지도");
            t.tree += 1;
        });
        e.apply(&[insert(cp(1, 0, 2), "가")], 0).expect("칸2 넣기");
        let snap = e.export_for_save().unwrap();
        match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
            Err(PreserveError::InnerConflict { section: 0, why: "목록 지도" | "자식 모양" }) => {}
            other => panic!("hwpx={}: {:?}", is_hwpx(&o), other.map(|(_, r)| r)),
        }
    }
}
