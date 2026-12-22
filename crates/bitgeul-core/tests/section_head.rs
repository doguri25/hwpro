//! 두 번째 바퀴 N3: 구역 첫 문단이 통째로 열리지 않아도 원본과 같은 컨트롤(머리말, 쪽 번호 자리, 구역 정의 따위)은 받는다.
//! `cargo test -p bitgeul-core --all-features --test section_head`
//!
//! 머리말을 고치는 명령은 아직 없으므로 기준을 만든 뒤 모형을 직접 고쳐 저장한다. 저장은 제품과 같은 길이다(내보내기 → 병합 →
//! 단위 검사 → 검증). 문서는 `head_fixture`(심은 차이마다 하나)다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, units};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, Node};
use bitgeul_core::preserve::{
    merge, note_walk, page_walk, verify, verify_units, PreserveError, PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::testkit::{head_fixture, HeadDiff};
use rhwp::model::control::Control;
use rhwp::DocumentCore;

/// (hwpx인가, 심은 차이). 첫 문단이 `안쪽만 열림`인 것들.
const INNER: [(bool, HeadDiff); 5] = [
    (true, HeadDiff::GridAttr),
    (true, HeadDiff::TabStop),
    (true, HeadDiff::TableHead),
    (false, HeadDiff::SecdHead),
    (false, HeadDiff::TableHead),
];

// ---- 도우미 ----

/// 열고 기준을 만든다(이 뒤에 모형을 직접 고친다).
fn open(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.ensure_base_for_test().expect("기준");
    e
}

fn lock(e: &mut DocEngine) -> UnitLock {
    e.ensure_base_for_test().expect("기준").unit_lock(0, 0).clone()
}

fn snap_merge(e: &mut DocEngine) -> (SaveSnapshot, Result<Vec<u8>, PreserveError>) {
    let snap = e.export_for_save().expect("내보내기");
    let out = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).map(|(b, _)| b);
    (snap, out)
}

fn check(snap: &SaveSnapshot, out: &[u8]) -> Result<(), VerifyFailure> {
    verify_units(&snap.base, out, &snap.r1, &snap.journal)
}

/// 검증까지 통과한 저장본.
fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    let (snap, out) = snap_merge(e);
    let out = out.expect("병합");
    check(&snap, &out).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    (snap, out)
}

fn reopen(b: &[u8]) -> DocEngine {
    DocEngine::open(b).expect("저장본 열기")
}

/// 구역 0의 첫 단위(hwp는 풀린 레코드, hwpx는 XML 바이트).
fn head_unit(file: &[u8]) -> Vec<u8> {
    let (sec, u) = section(file);
    sec[u].to_vec()
}

/// 구역 0의 바이트와 첫 단위의 범위.
fn section(file: &[u8]) -> (Vec<u8>, std::ops::Range<usize>) {
    if file.starts_with(b"PK") {
        let p = section_paths(file).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let mut x = String::new();
        z.by_name(p.trim_start_matches('/')).expect("구역").read_to_string(&mut x).expect("구역 읽기");
        let u = top_units(&x, &section_prefix(&x).expect("접두어")).expect("단위").remove(0);
        (x.into_bytes(), u)
    } else {
        let s = cfb_streams(file).expect("CFB");
        let sec = plain(&s, "/BodyText/Section0", compressed(&s).expect("압축")).expect("구역 0");
        let u = units(&parse_recs(&sec).expect("레코드"))[0];
        (sec, u.start..u.end)
    }
}

/// 첫 단위를 `unit`으로 바꾼 파일.
fn with_head_unit(file: &[u8], unit: &[u8]) -> Vec<u8> {
    let (mut sec, u) = section(file);
    sec.splice(u, unit.iter().copied());
    if file.starts_with(b"PK") {
        let p = section_paths(file).expect("구역 경로").remove(0);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..z.len() {
            let name = z.by_index_raw(i).expect("항목").name().expect("이름").into_owned();
            if name == p.trim_start_matches('/') {
                let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
                w.start_file(name, opts).expect("구역 쓰기");
                w.write_all(&sec).expect("구역 쓰기");
            } else {
                w.raw_copy_file(z.by_index_raw(i).expect("항목")).expect("항목 옮기기");
            }
        }
        w.finish().expect("zip 쓰기").into_inner()
    } else {
        let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축");
        let data = if comp { deflate(&sec) } else { sec };
        let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
        c.create_stream("/BodyText/Section0").expect("구역 0").write_all(&data).expect("쓰기");
        c.flush().expect("CFB 쓰기");
        c.into_inner().into_inner()
    }
}

fn tree(unit: &[u8]) -> Node {
    if unit.starts_with(b"<") {
        hwpx_tree(std::str::from_utf8(unit).expect("UTF-8")).expect("나무")
    } else {
        hwp_tree(unit).expect("나무")
    }
}

/// 최상위 문단의 바로 아래 컨트롤 바이트들과, 컨트롤 아닌 자기 조각을 이은 것.
fn parts(unit: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    let t = tree(unit);
    let kids = t.children().map(|c| unit[c.span()].to_vec()).collect();
    (kids, t.own().flat_map(|r| unit[r.clone()].to_vec()).collect())
}

/// 첫 단위의 바로 아래 컨트롤 가운데 `mark`(hwp 컨트롤 id 바이트, hwpx 요소 이름)를 가진 것의 순번.
fn kid(unit: &[u8], hwp: &[u8; 4], hwpx: &str) -> usize {
    let (kids, _) = parts(unit);
    let at = |k: &Vec<u8>| {
        if unit.starts_with(b"<") {
            std::str::from_utf8(k).expect("UTF-8").contains(&format!(":{hwpx} "))
        } else {
            k[4..].starts_with(hwp)
        }
    };
    kids.iter().position(at).expect("컨트롤")
}

fn header_kid(unit: &[u8]) -> usize {
    kid(unit, b"daeh", "header")
}

/// 글 하나를 같은 길이의 다른 글로 바꾼다(hwp는 UTF-16LE, hwpx는 UTF-8). 꼭 한 군데여야 한다.
fn swap_text(unit: &[u8], from: &str, to: &str) -> Vec<u8> {
    let enc = |s: &str| -> Vec<u8> {
        if unit.starts_with(b"<") {
            s.as_bytes().to_vec()
        } else {
            s.encode_utf16().flat_map(u16::to_le_bytes).collect()
        }
    };
    let (a, b) = (enc(from), enc(to));
    assert_eq!(a.len(), b.len(), "같은 길이");
    let hits: Vec<usize> = (0..=unit.len() - a.len()).filter(|i| unit[*i..].starts_with(&a)).collect();
    assert_eq!(hits.len(), 1, "{from}");
    let mut out = unit.to_vec();
    out[hits[0]..hits[0] + b.len()].copy_from_slice(&b);
    out
}

/// 머리말 글 끝에 덧붙인다(모형을 직접).
fn edit_header(e: &mut DocEngine) {
    e.core_mut_for_test().insert_text_in_header_footer_native(0, true, 0, 0, 5, " 고침").expect("머리말 글");
}

fn head_controls(core: &mut DocumentCore) -> &mut Vec<Control> {
    core.document_mut().sections[0].raw_stream = None;
    &mut core.document_mut().sections[0].paragraphs[0].controls
}

// ---- 받는 것 ----

#[test]
fn fixtures_open_as_planned() {
    for x in [false, true] {
        let mut e = open(&head_fixture(x, HeadDiff::None));
        assert!(matches!(lock(&mut e), UnitLock::Open), "차이 없음 hwpx {x}");
        assert!(e.page_count() >= 2, "두 쪽 넘게: {}", e.page_count());
        let mut e = open(&head_fixture(x, HeadDiff::Locked));
        assert!(matches!(lock(&mut e), UnitLock::Locked), "통째로 잠김 hwpx {x}");
    }
    for (x, d) in INNER {
        let mut e = open(&head_fixture(x, d));
        assert!(matches!(lock(&mut e), UnitLock::Inner(_)), "안쪽만 열림 {d:?} hwpx {x}");
    }
}

/// 구역 정의나 표 머리가 원본과 달라도 머리말 글만 바꾼 것을 받는다. 바뀐 것은 머리말 컨트롤 하나뿐이다.
#[test]
fn header_text_is_saved_when_another_control_keeps_the_paragraph_closed() {
    for (x, d) in INNER {
        let o = head_fixture(x, d);
        let mut e = open(&o);
        edit_header(&mut e);
        let (_, out) = save(&mut e);
        let what = format!("{d:?} hwpx {x}");
        let re = reopen(&out);
        assert!(note_walk(re.core_for_test()).iter().any(|l| l.contains("머리말 글 고침")), "{what}");
        assert_eq!(note_walk(re.core_for_test()), note_walk(e.core_for_test()), "{what}");
        assert_eq!(page_walk(re.core_for_test()), page_walk(e.core_for_test()), "{what}");
        assert_eq!(re.page_count(), e.page_count(), "{what}");

        let (ou, xu) = (head_unit(&o), head_unit(&out));
        let ((ok, oo), (xk, xo)) = (parts(&ou), parts(&xu));
        assert_eq!(oo, xo, "{what}: 문단 자기 부분");
        let h = header_kid(&ou);
        for (i, (a, b)) in ok.iter().zip(&xk).enumerate() {
            assert_eq!(a == b, i != h, "{what}: 컨트롤 {i}");
        }
        // 첫 단위 밖도 원본 그대로다.
        let ((os, or), (xs, xr)) = (section(&o), section(&out));
        assert_eq!((&os[..or.start], &os[or.end..]), (&xs[..xr.start], &xs[xr.end..]), "{what}: 첫 단위 밖");
    }
}

/// 쪽 번호 자리도 같은 규칙이다.
#[test]
fn page_number_place_is_saved_too() {
    for (x, d) in INNER {
        let o = head_fixture(x, d);
        let mut e = open(&o);
        let n = head_controls(e.core_mut_for_test())
            .iter_mut()
            .find_map(|c| if let Control::PageNumberPos(p) = c { Some(p) } else { None })
            .expect("쪽 번호 자리");
        n.position = 2;
        let (_, out) = save(&mut e);
        assert_eq!(note_walk(reopen(&out).core_for_test()), note_walk(e.core_for_test()), "{d:?} hwpx {x}");
        assert_ne!(note_walk(reopen(&out).core_for_test()), note_walk(reopen(&o).core_for_test()), "{d:?} hwpx {x}");
    }
}

// ---- 거절 ----

/// 머리말이 원본과 다르게 다시 쓰이는 문서(머리말 문단에 `locked_*`와 같은 손질을 했다).
fn header_differs(x: bool, d: HeadDiff) -> Vec<u8> {
    let o = head_fixture(x, d);
    let u = head_unit(&o);
    let t = tree(&u);
    let h = t.children().nth(header_kid(&u)).expect("머리말").clone();
    let changed = if x {
        let s = String::from_utf8(u).expect("UTF-8");
        let at = h.span().start + s[h.span()].find("<hp:t>").expect("머리말 글");
        [&s[..at], "<hp:t charStyleIDRef=\"0\">", &s[at + 6..]].concat().into_bytes()
    } else {
        // 머리말 문단의 PARA_HEADER를 22바이트로.
        let p = h.children().next().and_then(|l| l.children().next()).expect("머리말 문단").span();
        let r = parse_recs(&u[p.clone()]).expect("레코드")[0];
        let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (22 << 20);
        let at = p.start;
        [&u[..at], &head.to_le_bytes()[..], &u[at + r.body..at + r.body + 22], &u[at + r.end..]].concat()
    };
    with_head_unit(&o, &changed)
}

/// 고친 컨트롤이 원본과 R0'에서 다르면 받지 않는다.
#[test]
fn a_control_that_was_not_rewritten_faithfully_is_refused() {
    for (x, d) in INNER {
        let mut e = open(&header_differs(x, d));
        assert!(matches!(lock(&mut e), UnitLock::Inner(_)), "{d:?} hwpx {x}");
        edit_header(&mut e);
        let (_, out) = snap_merge(&mut e);
        assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why: "목록 지도" }), "{d:?} hwpx {x}");
        // 구역 정의가 다른 문서에서 구역 정의를 바꾼 것도 받지 않는다(첫 쪽 머리말 감추기).
        if d == HeadDiff::TableHead {
            continue;
        }
        let mut e = open(&head_fixture(x, d));
        let core = e.core_mut_for_test();
        core.document_mut().sections[0].section_def.hide_header = true;
        for c in head_controls(core) {
            if let Control::SectionDef(s) = c {
                s.hide_header = true;
                s.flags |= 1;
            }
        }
        let (_, out) = snap_merge(&mut e);
        assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why: "목록 지도" }), "{d:?} hwpx {x}: 구역 정의");
    }
}

/// 정해 두지 않은 종류(미주)는 원본과 같아도 받지 않는다. 통째로 잠긴 첫 문단은 머리말도 받지 않는다.
#[test]
fn other_kinds_and_locked_paragraphs_are_refused() {
    for (x, d) in INNER {
        // 첫 문단 글 끝에 미주를 단 문서를 만들고, 다시 연 뒤 미주 글을 고친다.
        let mut core = DocumentCore::from_bytes(&head_fixture(x, HeadDiff::None)).expect("열기");
        core.insert_endnote_native(0, 0, 0).expect("미주");
        let with_note = if x { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기");
        if d == HeadDiff::TableHead {
            continue;
        }
        // 구역 정의의 차이를 옮겨 심는다.
        let donor = head_unit(&head_fixture(x, d));
        let (dk, _) = parts(&donor);
        let sec = kid(&donor, b"dces", "secPr");
        let u = head_unit(&with_note);
        let at = tree(&u).children().nth(kid(&u, b"dces", "secPr")).expect("구역 정의").span();
        let o = with_head_unit(&with_note, &[&u[..at.start], &dk[sec], &u[at.end..]].concat());
        let mut e = open(&o);
        assert!(matches!(lock(&mut e), UnitLock::Inner(_)), "{d:?} hwpx {x}");
        let note = head_controls(e.core_mut_for_test())
            .iter_mut()
            .find_map(|c| if let Control::Endnote(n) = c { Some(n) } else { None })
            .expect("미주");
        note.number_shape = 3;
        note.paragraphs[0].para_shape_id = 1;
        let (_, out) = snap_merge(&mut e);
        assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why: "목록 지도" }), "{d:?} hwpx {x}: 미주");
    }
    for x in [false, true] {
        let mut e = open(&head_fixture(x, HeadDiff::Locked));
        edit_header(&mut e);
        let (_, out) = snap_merge(&mut e);
        assert_eq!(out.err(), Some(PreserveError::Locked { section: 0 }), "잠긴 첫 문단 hwpx {x}");
    }
}

/// 독립 검사: 병합본을 손으로 어긋나게 고치면 잡는다.
#[test]
fn the_unit_check_catches_a_wrong_control() {
    let outside = Err(VerifyFailure::Outside { section: 0, unit: 0 });
    for (x, d) in INNER {
        let o = head_fixture(x, d);
        let mut e = open(&o);
        edit_header(&mut e);
        let (snap, out) = save(&mut e);
        let what = format!("{d:?} hwpx {x}");
        let good = head_unit(&out);
        // ① 머리말 글이 R1과도 원본과도 다르다.
        let bad = with_head_unit(&out, &swap_text(&good, "머리말 글 고침", "머리말 글 고칭"));
        assert_eq!(check(&snap, &bad), outside, "{what}: 머리말 글");
        // ② 원본과 R0'가 다른 컨트롤(구역 정의)을 R1 것으로 바꿨다.
        let (sec_o, sec_r) = (kid(&good, b"dces", "secPr"), head_unit(&snap.r1));
        let at = tree(&good).children().nth(sec_o).expect("구역 정의").span();
        let r = parts(&sec_r).0.swap_remove(kid(&sec_r, b"dces", "secPr"));
        let bad = with_head_unit(&out, &[&good[..at.start], &r, &good[at.end..]].concat());
        let want = if d == HeadDiff::TableHead { Ok(()) } else { outside };
        assert_eq!(check(&snap, &bad), want, "{what}: 구역 정의");
    }
    // ③ 머리말이 원본과 다르게 다시 쓰이는 문서에서 머리말을 R1 것으로 바꿨다(병합이라면 거절했을 병합본).
    for (x, d) in INNER {
        let o = header_differs(x, d);
        let mut e = open(&o);
        edit_header(&mut e);
        let (snap, _) = snap_merge(&mut e);
        let (u, r) = (head_unit(&o), head_unit(&snap.r1));
        let at = tree(&u).children().nth(header_kid(&u)).expect("머리말").span();
        let bad = with_head_unit(&o, &[&u[..at.start], &parts(&r).0[header_kid(&r)], &u[at.end..]].concat());
        assert_eq!(check(&snap, &bad), outside, "{d:?} hwpx {x}: 원본과 다른 머리말");
    }
}
