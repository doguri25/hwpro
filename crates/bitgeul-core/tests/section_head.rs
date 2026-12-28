//! 두 번째 바퀴 N3: 구역 첫 문단이 통째로 열리지 않아도 원본과 같은 컨트롤(머리말, 쪽 번호 자리, 구역 정의 따위)은 받는다.
//! `cargo test -p bitgeul-core --all-features --test section_head`
//!
//! 용지 값(폭, 높이, 방향, 여백, 제본)은 첫 문단이 통째로 잠겼어도 값만 원본에 심고, 본문 폭이 바뀐 구역은 최상위 문단과 그
//! 각주의 줄 배치를 R1에 맞춘다(hwpx는 뺀다).
//!
//! 병합 규칙을 보는 시험은 기준을 만든 뒤 모형을 직접 고쳐 저장한다(용지도 여기서는 rhwp를 직접 부른다. 명령은
//! `tests/page_setup.rs`). 머리말을 고치는 명령의 잠금은 끝의 시험들이 본다. 저장은 제품과 같은 길이다(내보내기 → 병합 → 단위 검사 → 검증). 문서는 `head_fixture`(심은
//! 차이마다 하나)다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, parse_recs, plain, units, TAG_CTRL_HEADER, TAG_PARA_LINE_SEG,
};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, Node};
use bitgeul_core::preserve::{
    merge, note_format_walk, note_walk, page_walk, verify, verify_units, PreserveError, PreserveOptions, UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{Align, CharProps, EditCmd, ErrorCode, ParaProps, TextPos, ZoneField};
use bitgeul_core::testkit::{
    edit_fixture, edit_fixture_hwpx, head_fixture, inner_first_para, margin_picture_fixture, margin_table_fixture, EditFixture, HeadDiff, ZoneSpot, HEAD_NOTE_PARA, HEAD_PARAS, HEAD_TABLE_PARA,
};
use rhwp::model::control::Control;
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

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
    let mut snap = e.export_for_save().expect("내보내기");
    // 용지를 바꾸는 명령처럼 고친 구역을 편집 지도에 적는다(적지 않은 구역은 원본 줄 배치를 둔다).
    for (k, s) in e.core_for_test().document().sections.iter().enumerate() {
        if s.raw_stream.is_none() {
            snap.journal.touch(k as u32, s.paragraphs.len() as u32);
        }
    }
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
    section_at(file, 0)
}

/// 구역 `k`의 바이트와 첫 단위의 범위.
fn section_at(file: &[u8], k: usize) -> (Vec<u8>, std::ops::Range<usize>) {
    if file.starts_with(b"PK") {
        let p = section_paths(file).expect("구역 경로").remove(k);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let mut x = String::new();
        z.by_name(p.trim_start_matches('/')).expect("구역").read_to_string(&mut x).expect("구역 읽기");
        let u = top_units(&x, &section_prefix(&x).expect("접두어")).expect("단위").remove(0);
        (x.into_bytes(), u)
    } else {
        let s = cfb_streams(file).expect("CFB");
        let sec = plain(&s, &format!("/BodyText/Section{k}"), compressed(&s).expect("압축")).expect("구역");
        let u = units(&parse_recs(&sec).expect("레코드"))[0];
        (sec, u.start..u.end)
    }
}

/// 첫 단위를 `unit`으로 바꾼 파일.
fn with_head_unit(file: &[u8], unit: &[u8]) -> Vec<u8> {
    let (mut sec, u) = section(file);
    sec.splice(u, unit.iter().copied());
    with_section(file, sec)
}

/// 구역 0을 `sec`으로 바꾼 파일. hwp 구역이 rhwp 줄 배치 표지로 인증됐으면 새 구역도 인증한다(병합과 같다).
fn with_section(file: &[u8], sec: Vec<u8>) -> Vec<u8> {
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
        let tags = tagged(file, 0).then(|| {
            let mut t = cfb_streams(file).expect("CFB").remove("/RhwpLineSegTags").expect("표지");
            t.extend_from_slice(&Sha256::digest(&sec));
            t
        });
        let data = if comp { deflate(&sec) } else { sec };
        let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
        if let Some(t) = tags {
            c.create_stream("/RhwpLineSegTags").expect("표지").write_all(&t).expect("쓰기");
        }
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

/// 미주의 번호 모양은 원본과 같아도 받지 않는다: 안쪽만 열린 문단에서 hwp는 미주를 아예 받지 않고, hwpx는 미주의 글만 받는다(까닭도 다르다).
/// 통째로 잠긴 첫 문단은 머리말도 받지 않는다.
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
        let why = if x { "미주" } else { "목록 지도" };
        assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why }), "{d:?} hwpx {x}: 미주");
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

/// 고친 머리말 안에서도 고치지 않은 문단(여기서는 표를 품은 둘째 문단)은 원본 바이트 그대로다. rhwp가 다시 쓴 것을 넣으면
/// 글이 같아도 독립 검사가 잡는다(줄 배치와 문단 `id`는 가린 견줌이 보지 않는다).
#[test]
fn untouched_paragraphs_of_an_edited_header_stay_the_original() {
    // 첫 단위에서 머리말의 둘째 문단(표를 품은 것).
    let table = |unit: &[u8]| {
        let t = tree(unit);
        let head = t.children().nth(header_kid(unit)).expect("머리말").clone();
        let list = head.children().next().expect("목록").clone();
        let para = list.children().nth(1).expect("둘째 문단").clone();
        assert!(para.children().next().is_some_and(Node::is_table), "표");
        para.span()
    };
    for x in [false, true] {
        let mut o = inner_first_para(margin_table_fixture(x), x);
        // 원본 칸의 줄 배치와 문단 `id`를 rhwp가 다시 쓰지 않을 값으로 바꿔 둔다.
        let mut u = head_unit(&o);
        let at = table(&u);
        let mark = if x { spoil_id(&u[at.clone()]) } else { spoil_line(&u[at.clone()]) };
        u.splice(at, mark);
        o = with_head_unit(&o, &u);

        let mut e = open(&o);
        edit_header(&mut e);
        let (snap, out) = save(&mut e);
        let (was, now) = (head_unit(&o), head_unit(&out));
        assert_ne!(was, now, "hwpx {x}: 머리말 글");
        assert_eq!(was[table(&was)], now[table(&now)], "hwpx {x}: 표 문단");
        let bad = if x { spoil_id(&now[table(&now)]) } else { spoil_line(&now[table(&now)]) };
        let mut bad_unit = now.clone();
        bad_unit.splice(table(&now), bad);
        let bad = with_head_unit(&out, &bad_unit);
        assert_eq!(check(&snap, &bad), Err(VerifyFailure::Outside { section: 0, unit: 0 }), "hwpx {x}");
        // rhwp가 다시 쓴 머리말을 통째로 넣은 것(hwp에서는 고치지 않은 줄 배치를 그대로 적으므로 다르지 않다).
        let r = head_unit(&snap.r1);
        let mut whole = now.clone();
        whole.splice(tree(&now).children().nth(header_kid(&now)).expect("머리말").span(), parts(&r).0[header_kid(&r)].clone());
        if x {
            assert_eq!(check(&snap, &with_head_unit(&out, &whole)), Err(VerifyFailure::Outside { section: 0, unit: 0 }), "통째로");
        }
    }
}

/// 그림 때문에 하위 나무째로는 같지 않은 머리말(14절): 그림은 원본 바이트여야 한다. 그림을 rhwp가 쓴 것으로 두거나, 값이나 줄 배치를
/// 바꾸거나, 서로 바꾸거나, 빼거나, 더하면 독립 검사가 잡는다. 그림 밖의 규칙도 그대로다.
#[test]
fn pictures_of_an_edited_header_stay_the_original() {
    let o = inner_first_para(margin_picture_fixture(), true);
    let mut e = open(&o);
    edit_header(&mut e);
    let (snap, out) = save(&mut e);
    let now = String::from_utf8(head_unit(&out)).expect("XML");
    let pics = |s: &str| -> Vec<std::ops::Range<usize>> {
        let head = s.find("</hp:header>").expect("머리말");
        let starts = s[..head].match_indices("<hp:pic ").map(|(i, _)| i);
        starts.map(|i| i..i + s[i..].find("</hp:pic>").expect("그림 끝") + 9).collect()
    };
    let r1 = String::from_utf8(head_unit(&snap.r1)).expect("XML");
    let (at, rat) = (pics(&now), pics(&r1));
    assert_eq!((at.len(), rat.len()), (2, 2));
    let (p, q) = (now[at[0].clone()].to_string(), now[at[1].clone()].to_string());
    let with = |a: &str, b: &str| [&now[..at[0].start], a, &now[at[0].end..at[1].start], b, &now[at[1].end..]].concat();
    assert_eq!(with(&p, &q), now);
    let wide = p.replacen("width=\"", "width=\"1", 1);
    let spaced = p.replacen("<hp:pic ", "<hp:pic  ", 1);
    let text = now.replacen("고침", "고친", 1);
    let bad = [
        ("rhwp가 쓴 그림", with(&r1[rat[0].clone()], &q)),
        ("rhwp가 쓴 둘째 그림", with(&p, &r1[rat[1].clone()])),
        ("값이 다른 그림", with(&wide, &q)),
        ("띄어쓰기만 다른 그림", with(&spaced, &q)),
        ("서로 바꾼 그림", with(&q, &p)),
        ("뺀 그림", with(&p, "")),
        ("더한 그림", with(&p, &format!("{q}{q}"))),
        ("그림 밖의 글", text),
    ];
    for (what, unit) in bad {
        assert_ne!(unit, now, "{what}");
        let got = check(&snap, &with_head_unit(&out, unit.as_bytes()));
        // 컨트롤 수가 다르면 그보다 앞의 모양 견줌에서 걸린다.
        let (outside, shape) = (VerifyFailure::Outside { section: 0, unit: 0 }, VerifyFailure::Structure { section: 0, unit: 0 });
        assert_eq!(got, Err(if ["뺀 그림", "더한 그림"].contains(&what) { shape } else { outside }), "{what}");
    }
    // 그림을 건드린 문서는 병합이 받지 않는다(그런 명령은 없다).
    let mut e = open(&o);
    edit_header(&mut e);
    for c in head_controls(e.core_mut_for_test()) {
        let Control::Header(h) = c else { continue };
        let pic = h.paragraphs[0].controls.iter_mut().find_map(|c| if let Control::Picture(p) = c { Some(p) } else { None });
        pic.expect("그림").common.width += 100;
    }
    let (_, out) = snap_merge(&mut e);
    assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why: "목록 지도" }));
}

/// 첫 줄 배치 레코드의 첫 줄에서 줄 간격(몸 20..24)을 바꾼 것.
fn spoil_line(part: &[u8]) -> Vec<u8> {
    let r = parse_recs(part).expect("레코드").into_iter().find(|r| r.tag == TAG_PARA_LINE_SEG).expect("줄 배치");
    let mut v = part.to_vec();
    v[r.body + 20] ^= 1;
    v
}

/// 마지막 문단의 `id`를 바꾼 것.
fn spoil_id(part: &[u8]) -> Vec<u8> {
    let s = String::from_utf8(part.to_vec()).expect("XML");
    let at = s.rfind(":p id=\"").expect("문단") + 7;
    format!("{}77{}", &s[..at], &s[at..]).into_bytes()
}

// ---- 용지 값만 심기, 본문 폭이 바뀐 구역의 줄 배치 ----

/// 첫 문단이 어떻게 열렸든 용지를 바꿀 수 있어야 하는 문서들.
const PAGES: [(bool, HeadDiff); 9] = [
    (true, HeadDiff::None),
    (true, HeadDiff::GridAttr),
    (true, HeadDiff::TabStop),
    (true, HeadDiff::TableHead),
    (true, HeadDiff::Locked),
    (false, HeadDiff::None),
    (false, HeadDiff::SecdHead),
    (false, HeadDiff::TableHead),
    (false, HeadDiff::Locked),
];

/// 용지 값 이름(rhwp의 JSON 열쇠, hwpx의 요소와 속성, hwp PAGE_DEF 몸의 자리)과 바꿀 값.
type Change = (&'static str, u32);

const KEYS: [(&str, &str, &str, usize); 9] = [
    ("width", "pagePr", "width", 0),
    ("height", "pagePr", "height", 4),
    ("marginLeft", "margin", "left", 8),
    ("marginRight", "margin", "right", 12),
    ("marginTop", "margin", "top", 16),
    ("marginBottom", "margin", "bottom", 20),
    ("marginHeader", "margin", "header", 24),
    ("marginFooter", "margin", "footer", 28),
    ("marginGutter", "margin", "gutter", 32),
];

/// 왼쪽·오른쪽 여백을 5mm씩 좁게(본문이 넓어진다).
const WIDER: &[Change] = &[("marginLeft", 8504 - 1417), ("marginRight", 8504 - 1417)];
/// 가로 방향.
const TURNED: &[Change] = &[("landscape", 1)];
/// A5, 여백 일곱과 제본 여백·제본 방식까지 모두.
const ALL: &[Change] = &[
    ("width", 41952),
    ("height", 59528),
    ("marginLeft", 5000),
    ("marginRight", 5001),
    ("marginTop", 4002),
    ("marginBottom", 4003),
    ("marginHeader", 2004),
    ("marginFooter", 2005),
    ("marginGutter", 1006),
    ("landscape", 1),
    ("binding", 1),
];
/// 본문 폭은 그대로: 위·아래·머리말·꼬리말 여백과, 폭만큼 상쇄되는 왼쪽·오른쪽.
const SAME_WIDTH: &[Change] = &[
    ("marginLeft", 8504 - 1000),
    ("marginRight", 8504 + 1000),
    ("marginTop", 9000),
    ("marginBottom", 9001),
    ("marginHeader", 3000),
    ("marginFooter", 3001),
];

/// rhwp로 용지를 바꾼다(모형을 직접).
fn set_page(e: &mut DocEngine, section: usize, change: &[Change]) {
    let body: Vec<String> = change
        .iter()
        .map(|(k, v)| if *k == "landscape" { format!("\"{k}\":{}", *v == 1) } else { format!("\"{k}\":{v}") })
        .collect();
    let core = e.core_mut_for_test();
    core.set_page_def_native(section, &format!("{{{}}}", body.join(","))).expect("용지");
    // 쪽 정보와 그림을 다시 모은다(명령이라면 `apply`가 한다).
    e.after_change_for_test();
}

/// hwpx 구역에서 요소 `el`(하나뿐이어야 한다)의 속성 값을 바꾼다.
fn set_attr(x: &str, el: &str, attr: &str, v: &str) -> String {
    let at = x.find(&format!("<hp:{el} ")).expect("요소");
    assert_eq!(x.matches(&format!("<hp:{el} ")).count(), 1, "{el}");
    let from = at + x[at..].find(&format!(" {attr}=\"")).expect("속성") + attr.len() + 3;
    let to = from + x[from..].find('"').expect("속성 끝");
    assert!(to < at + x[at..].find('>').expect("요소 끝"), "{el}@{attr}");
    [&x[..from], v, &x[to..]].concat()
}

/// 원본 구역에 용지 값만 바꿔 넣은 것(병합 코드와 따로 짠 기대값).
fn expect_section(o: &[u8], change: &[Change]) -> Vec<u8> {
    if o.starts_with(b"<") {
        let mut x = String::from_utf8(o.to_vec()).expect("UTF-8");
        for (k, v) in change {
            x = match *k {
                "landscape" => set_attr(&x, "pagePr", "landscape", ["WIDELY", "NARROWLY"][*v as usize]),
                "binding" => set_attr(&x, "pagePr", "gutterType", ["LEFT_ONLY", "LEFT_RIGHT", "TOP_BOTTOM"][*v as usize]),
                k => {
                    let (_, el, attr, _) = KEYS.iter().find(|r| r.0 == k).expect("이름");
                    set_attr(&x, el, attr, &v.to_string())
                }
            };
        }
        return x.into_bytes();
    }
    let at = parse_recs(o).expect("레코드").iter().find(|r| r.tag == 73).expect("용지 정의").body;
    let mut x = o.to_vec();
    for (k, v) in change {
        match *k {
            "landscape" => x[at + 36] = (x[at + 36] & !1) | *v as u8,
            "binding" => x[at + 36] = (x[at + 36] & !6) | (*v as u8) << 1,
            k => {
                let at = at + KEYS.iter().find(|r| r.0 == k).expect("이름").3;
                x[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    x
}

/// 최상위 문단과 그 각주 문단의 줄 배치를 뺀 구역(hwp는 그 문단의 줄 수도 0으로). 뺀 줄 배치 수를 함께 준다.
fn without_body_lines(sec: &[u8]) -> (Vec<u8>, usize) {
    if sec.starts_with(b"<") {
        let x = std::str::from_utf8(sec).expect("UTF-8");
        let (mut out, mut at, mut n) = (String::new(), 0, 0);
        for (i, _) in x.match_indices("<hp:linesegarray>") {
            let open = |el: &str| {
                x[..i].matches(&format!("<hp:{el} ")).count() + x[..i].matches(&format!("<hp:{el}>")).count()
                    > x[..i].matches(&format!("</hp:{el}>")).count()
            };
            if ["tc", "header", "footer", "endNote"].iter().any(|el| open(el)) {
                continue;
            }
            out.push_str(&x[at..i]);
            at = i + x[i..].find("</hp:linesegarray>").expect("닫힘") + "</hp:linesegarray>".len();
            n += 1;
        }
        out.push_str(&x[at..]);
        return (out.into_bytes(), n);
    }
    let (mut out, mut n, mut note) = (Vec::new(), 0, false);
    for r in parse_recs(sec).expect("레코드") {
        match (r.tag, r.level) {
            (71, 1) => note = sec[r.body..].starts_with(b"  nf"),
            (69, 1) => n += 1,
            (69, 3) if note => n += 1,
            _ => {}
        }
        if r.tag == 69 && (r.level == 1 || (r.level == 3 && note)) {
            continue;
        }
        let at = out.len();
        out.extend_from_slice(&sec[r.start..r.end]);
        if r.tag == 66 && (r.level == 0 || (r.level == 2 && note)) {
            let c = at + (r.body - r.start) + 16;
            out[c..c + 2].fill(0);
        }
    }
    (out, n)
}

/// hwp 구역이 rhwp 줄 배치 표지로 인증됐는가. hwpx는 늘 아니다.
fn tagged(file: &[u8], k: usize) -> bool {
    let own: [u8; 32] = Sha256::digest(section_at(file, k).0).into();
    !file.starts_with(b"PK")
        && cfb_streams(file).expect("CFB").get("/RhwpLineSegTags").is_some_and(|b| b[8..].chunks(32).any(|d| d == own))
}

/// hwp 구역의 본문 줄 배치 가운데 rhwp가 스스로 잰 줄(비트 31)이 든 레코드 수.
fn self_laid(sec: &[u8]) -> usize {
    let body = |r: &bitgeul_core::preserve::records::Rec| sec[r.body..r.end].chunks(36).any(|l| l[35] & 0x80 != 0);
    parse_recs(sec).expect("레코드").iter().filter(|r| r.tag == 69 && r.level == 1 && body(r)).count()
}

/// 묶음 안의 다른 것들: (이름, 바이트). 구역 `skip`은 뺀다. hwp의 `/RhwpLineSegTags`는 원본 뒤에 고친 구역의 해시 하나가
/// 덧붙으므로(`tests/corpus_save.rs`가 따로 본다) 앞 40바이트(머리와 첫 해시)만 본다.
fn others(file: &[u8], skip: usize) -> Vec<(String, Vec<u8>)> {
    if file.starts_with(b"PK") {
        let p = section_paths(file).expect("구역 경로").remove(skip);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        (0..z.len())
            .filter_map(|i| {
                let mut f = z.by_index(i).expect("항목");
                let name = f.name().expect("이름").into_owned();
                let mut b = Vec::new();
                f.read_to_end(&mut b).expect("항목 읽기");
                (name != p.trim_start_matches('/')).then_some((name, b))
            })
            .collect()
    } else {
        let own = format!("/BodyText/Section{skip}");
        let cut = |(n, mut b): (String, Vec<u8>)| {
            if n == "/RhwpLineSegTags" {
                b.truncate(40);
            }
            (n, b)
        };
        cfb_streams(file).expect("CFB").into_iter().filter(|(n, _)| *n != own).map(cut).collect()
    }
}

/// 쪽 그림의 글자마다 (글자, x, y).
fn glyphs(svg: &str) -> Vec<(String, f64, f64)> {
    svg.split("<text ")
        .skip(1)
        .map(|t| {
            let num = |k: &str| {
                let v = t.split_once(&format!("{k}=\"")).expect("자리").1.split('"').next().expect("값");
                v.parse::<f64>().expect("수")
            };
            let text = t.split_once('>').expect("여는 태그 끝").1.split('<').next().expect("글자");
            (text.to_string(), num("x"), num("y"))
        })
        .collect()
}

/// 저장본을 다시 열면 용지·머리말·각주·쪽 수와 쪽마다의 그림이 화면과 같다.
///
/// rhwp는 고친 문서와 그 문서를 저장해 다시 연 것을 조금 다르게 놓을 때가 있다: hwpx는 스스로 잰 줄 배치를 파일에 적지 않아
/// 한 줄짜리 문단의 글자가 1px 안에서 움직이고, 구역 첫 문단에 표가 있으면 표의 바깥 여백(283×2)만큼 그 아래가 움직인다.
/// 인증되지 않은 hwp 구역은 스스로 잰 줄 배치를 빼므로 hwpx와 같다. 그래서 글자의 차례와 가로 자리는 화면과 같고 세로 자리는
/// 그 안인지 본다. 그 hwp만 빼고는 그림이 R1을 다시 연 것과 통째로 같다(병합이 더한 차이가 없다).
fn like_screen(e: &mut DocEngine, out: &[u8], what: &str) {
    let mut re = reopen(out);
    assert_eq!(page_walk(re.core_for_test()), page_walk(e.core_for_test()), "{what}: 용지");
    assert_eq!(note_walk(re.core_for_test()), note_walk(e.core_for_test()), "{what}: 머리말·각주");
    assert_eq!(re.page_count(), e.page_count(), "{what}: 쪽 수");
    let mut r1 = reopen(&e.export_for_save().expect("내보내기").r1);
    let table = head_controls(e.core_mut_for_test()).iter().any(|c| matches!(c, Control::Table(_)));
    let hwpx = out.starts_with(b"PK");
    let same_lines = hwpx || tagged(out, 0);
    let near = match (table, hwpx || !same_lines) {
        (true, _) => 8.0,
        (false, true) => 1.0,
        (false, false) => 0.01,
    };
    for p in 0..e.page_count() {
        let (a, b) = (e.render_svg(p).expect("화면 그림"), re.render_svg(p).expect("저장본 그림"));
        if same_lines {
            assert!(r1.render_svg(p).expect("R1 그림") == b, "{what}: {p}쪽 그림(R1)");
        }
        let (a, b) = (glyphs(&a), glyphs(&b));
        assert!(a.len() > 10, "{what}: {p}쪽 글자");
        assert_eq!(a.len(), b.len(), "{what}: {p}쪽 글자 수");
        for (m, n) in a.iter().zip(&b) {
            assert!(m.0 == n.0 && (m.1 - n.1).abs() < 0.01 && (m.2 - n.2).abs() < near, "{what}: {p}쪽 {m:?} {n:?}");
        }
    }
}

/// 용지를 바꿔 저장하고, 화면과 같은지와 바뀐 바이트가 용지 값(과 `wide`면 줄 배치)뿐인지 본다.
fn change_and_save(o: &[u8], k: usize, change: &[Change], wide: bool, what: &str) -> (SaveSnapshot, Vec<u8>) {
    let mut e = open(o);
    let before = page_walk(e.core_for_test());
    set_page(&mut e, k, change);
    assert_ne!(page_walk(e.core_for_test()), before, "{what}: 바뀐 용지");
    let (snap, out) = save(&mut e);
    like_screen(&mut e, &out, what);
    let want = expect_section(&section_at(o, k).0, change);
    let got = section_at(&out, k).0;
    if wide {
        let ((w, nw), (g, ng)) = (without_body_lines(&want), without_body_lines(&got));
        assert!(w == g, "{what}: 용지 값과 본문 줄 배치 말고는 원본 그대로");
        assert!(nw > 0, "{what}: 원본에 줄 배치가 있다");
        // 줄 배치는 R1을 따른다. hwpx의 R1은 최상위 문단에 줄 배치를 적지 않는다(각주 문단에는 새 폭의 것이 있다). 인증되지
        // 않은 hwp 구역은 R1에서 스스로 잰 줄을 옮기지 않는다.
        let r1 = section_at(&snap.r1, k).0;
        let hwpx = out.starts_with(b"PK");
        let dropped = if hwpx || tagged(o, k) { 0 } else { self_laid(&r1) };
        assert_eq!(ng, without_body_lines(&r1).1 - dropped, "{what}: 본문 줄 배치 수");
        assert!(hwpx || tagged(o, k) == (self_laid(&got) > 0), "{what}: 스스로 잰 줄");
        if hwpx {
            for u in unit_ranges(&got) {
                let last = got[u].ends_with(b"</hp:linesegarray></hp:p>");
                assert!(!last, "{what}: 최상위 문단의 줄 배치는 없다");
            }
        }
        assert!(want != got, "{what}: 줄 배치가 바뀐다");
    } else {
        assert!(want == got, "{what}: 용지 값 말고는 원본 그대로");
    }
    assert!(others(o, k) == others(&out, k), "{what}: 다른 스트림");
    (snap, out)
}

/// 첫 문단이 잠겼든 열렸든 용지 값만 심는다. 바뀐 바이트는 그 값의 자리와 다시 접힌 문단의 줄 배치뿐이다.
#[test]
fn page_values_are_planted_into_the_original() {
    for (x, d) in PAGES {
        let o = head_fixture(x, d);
        for (name, change, wide) in
            [("넓게", WIDER, true), ("가로", TURNED, true), ("모두", ALL, true), ("폭 그대로", SAME_WIDTH, false)]
        {
            change_and_save(&o, 0, change, wide, &format!("{d:?} hwpx {x} {name}"));
        }
    }
}

/// 값 하나만 바꾸면 그 자리의 바이트만 바뀐다(hwp는 4바이트 안, hwpx는 그 속성 글자).
#[test]
fn one_value_changes_only_its_own_bytes() {
    for (x, d) in PAGES {
        let o = head_fixture(x, d);
        let (_, out) = change_and_save(&o, 0, &[("marginTop", 5669 + 1)], false, &format!("{d:?} hwpx {x}"));
        let (a, b) = (section(&o).0, section(&out).0);
        assert_eq!(a.len(), b.len(), "{d:?} hwpx {x}");
        let at: Vec<usize> = (0..a.len()).filter(|i| a[*i] != b[*i]).collect();
        let span = at.last().expect("바뀐 바이트") - at[0];
        assert!(span < 5, "{d:?} hwpx {x}: 바뀐 바이트 {at:?}");
    }
}

/// 여러 구역 문서에서 한 구역만 바꾼다. 다른 구역의 바이트는 그대로다. 첫 문단에 표가 있는 문서도 같다.
#[test]
fn only_the_changed_section_is_touched() {
    for x in [false, true] {
        let o = if x { edit_fixture_hwpx(EditFixture::TwoSections) } else { edit_fixture(EditFixture::TwoSections) };
        for k in [0, 1] {
            let mut e = open(&o);
            set_page(&mut e, k, WIDER);
            let (_, out) = save(&mut e);
            like_screen(&mut e, &out, &format!("구역 {k} hwpx {x}"));
            assert!(others(&o, k) == others(&out, k), "구역 {k} hwpx {x}: 다른 구역과 스트림");
            let want = without_body_lines(&expect_section(&section_at(&o, k).0, WIDER)).0;
            assert!(want == without_body_lines(&section_at(&out, k).0).0, "구역 {k} hwpx {x}: 용지 값만");
        }
    }
}

/// 용지와 함께 글도 고친다: 고친 문단은 R1, 나머지는 원본에 심은 것.
#[test]
fn page_values_and_text_together() {
    for (x, d) in PAGES {
        let what = format!("{d:?} hwpx {x}");
        let mut e = open(&head_fixture(x, d));
        let at = TextPos { section: 0, para: HEAD_PARAS - 1, offset: 0, cell: Vec::new() };
        e.apply(&[EditCmd::InsertText { at: at.clone(), text: "새 글 ".into() }], 0).expect("글");
        e.apply(&[EditCmd::SplitParagraph { at: TextPos { offset: 12, ..at } }], 0).expect("나누기");
        set_page(&mut e, 0, WIDER);
        let (_, out) = save(&mut e);
        like_screen(&mut e, &out, &what);
    }
}

/// 첫 문단이 `안쪽만 열림`이면 머리말 글과 용지 값을 함께 바꿔도 받는다(구역 정의에는 값만 심는다).
#[test]
fn page_values_and_header_together() {
    for (x, d) in INNER {
        let what = format!("{d:?} hwpx {x}");
        let o = head_fixture(x, d);
        let mut e = open(&o);
        edit_header(&mut e);
        set_page(&mut e, 0, WIDER);
        let (_, out) = save(&mut e);
        like_screen(&mut e, &out, &what);
        // 구역 정의는 원본에 값만 심은 것이다.
        let sec = |u: &[u8]| parts(u).0.swap_remove(kid(u, b"dces", "secPr"));
        assert_eq!(sec(&head_unit(&out)), sec(&expect_section(&head_unit(&o), WIDER)), "{what}");
    }
}

/// 용지 값과 함께 구역 정의의 다른 것(첫 쪽 머리말 감추기)도 바뀌면 심지 않는다: 잠긴 문단과 구역 정의가 다른 문단은 거절한다.
#[test]
fn other_section_changes_are_refused_with_page_values() {
    for (x, d) in PAGES {
        let mut e = open(&head_fixture(x, d));
        set_page(&mut e, 0, WIDER);
        let core = e.core_mut_for_test();
        core.document_mut().sections[0].section_def.hide_header = true;
        for c in head_controls(core) {
            if let Control::SectionDef(s) = c {
                s.hide_header = true;
                s.flags |= 1;
            }
        }
        let (_, out) = snap_merge(&mut e);
        let what = format!("{d:?} hwpx {x}");
        match d {
            // 구역 정의가 원본과 같으면 (가)로 하위 나무째 받는다.
            HeadDiff::None | HeadDiff::TableHead => assert!(out.is_ok(), "{what}"),
            HeadDiff::Locked => assert_eq!(out.err(), Some(PreserveError::Locked { section: 0 }), "{what}"),
            _ => assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why: "목록 지도" }), "{what}"),
        }
    }
}

/// 원본의 용지 값을 rhwp가 다르게 읽거나 읽을 수 없는 꼴이면 심지 않는다.
#[test]
fn page_values_read_differently_are_refused() {
    for d in [HeadDiff::GridAttr, HeadDiff::Locked] {
        for (attr, v) in [("gutterType", "LEFT_AND_RIGHT"), ("width", "059528"), ("landscape", "widely")] {
            let o = head_fixture(true, d);
            let u = set_attr(std::str::from_utf8(&head_unit(&o)).expect("UTF-8"), "pagePr", attr, v);
            let mut e = open(&with_head_unit(&o, u.as_bytes()));
            assert!(!e.ensure_base_for_test().expect("기준").page_open(0, false), "{d:?} {attr}={v}");
            set_page(&mut e, 0, SAME_WIDTH);
            let (_, out) = snap_merge(&mut e);
            assert!(out.is_err(), "{d:?} {attr}={v}");
        }
    }
    // hwp: 용지 정의 레코드의 몸이 짧으면 읽지 않는다.
    for d in [HeadDiff::SecdHead, HeadDiff::Locked] {
        let o = head_fixture(false, d);
        let u = head_unit(&o);
        let r = parse_recs(&u).expect("레코드").into_iter().find(|r| r.tag == 73).expect("용지 정의");
        let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (36 << 20);
        let u = [&u[..r.start], &head.to_le_bytes()[..], &u[r.body..r.body + 36], &u[r.end..]].concat();
        let mut e = open(&with_head_unit(&o, &u));
        assert!(!e.ensure_base_for_test().expect("기준").page_open(0, false), "{d:?}");
        set_page(&mut e, 0, SAME_WIDTH);
        let (_, out) = snap_merge(&mut e);
        assert!(out.is_err(), "{d:?}: 짧은 용지 정의");
    }
}

/// 기준이 미리 알려 주는 것: 시험 문서는 모두 용지를 바꿀 수 있다.
#[test]
fn the_base_tells_that_the_page_can_change() {
    for (x, d) in PAGES {
        let mut e = open(&head_fixture(x, d));
        let b = e.ensure_base_for_test().expect("기준");
        assert!(b.page_open(0, false) && b.page_open(0, true), "{d:?} hwpx {x}");
        assert!(!b.page_open(1, false), "{d:?} hwpx {x}: 없는 구역");
    }
}

/// 독립 검사: 심은 값이나 심지 않은 자리를 한 바이트만 어긋나게 해도 잡는다.
#[test]
fn the_unit_check_catches_a_wrong_page_value() {
    let outside = Err(VerifyFailure::Outside { section: 0, unit: 0 });
    for (x, d) in PAGES {
        let what = format!("{d:?} hwpx {x}");
        let o = head_fixture(x, d);
        let (snap, out) = change_and_save(&o, 0, SAME_WIDTH, false, &what);
        let good = head_unit(&out);
        let put = |u: &[u8]| with_head_unit(&out, u);
        assert_eq!(check(&snap, &put(&good)), Ok(()), "{what}");
        // ① 여백 하나가 R1과 1만큼 다르다. ② 바꾸지 않은 값(폭)이 다르다.
        assert_eq!(check(&snap, &put(&expect_section(&good, &[("marginTop", 9001)]))), outside, "{what}: 위 여백");
        assert_eq!(check(&snap, &put(&expect_section(&good, &[("width", 59529)]))), outside, "{what}: 폭");
        // ③ 심지 않았다(원본 그대로). 단위 검사는 원본 단위를 늘 받으므로 용지 견주기(`verify`)가 잡는다.
        let left = put(&head_unit(&o));
        assert_eq!(
            verify(&left, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).err(),
            Some(VerifyFailure::Page { section: 0 }),
            "{what}: 안 심음"
        );
        // ④ 용지 정의의 다른 자리(hwp 속성의 윗비트, hwpx 구역 정의의 글 방향)가 원본과 다르다.
        let bad = if x {
            let s = std::str::from_utf8(&good).expect("UTF-8");
            set_attr(s, "secPr", "textDirection", "VERTICAL").into_bytes()
        } else {
            let mut u = good.clone();
            let at = parse_recs(&u).expect("레코드").iter().find(|r| r.tag == 73).expect("용지 정의").body;
            u[at + 37] ^= 1;
            u
        };
        assert_eq!(check(&snap, &put(&bad)), outside, "{what}: 용지 값 밖");
        // ⑤ 원본과 R0'가 다른 단위를 R1 것으로 통째로 바꿨다.
        let ok = d == HeadDiff::None;
        assert_eq!(check(&snap, &put(&head_unit(&snap.r1))).is_ok(), ok, "{what}: R1 단위");
    }
    // ⑥ R1에서 구역 정의의 다른 것도 바뀌었는데 용지 값만 심었다(병합이라면 거절했을 병합본).
    for (x, d) in PAGES {
        let o = head_fixture(x, d);
        let mut e = open(&o);
        set_page(&mut e, 0, SAME_WIDTH);
        let core = e.core_mut_for_test();
        core.document_mut().sections[0].section_def.hide_header = true;
        for c in head_controls(core) {
            if let Control::SectionDef(s) = c {
                s.hide_header = true;
                s.flags |= 1;
            }
        }
        let (snap, _) = snap_merge(&mut e);
        let bad = with_head_unit(&o, &expect_section(&head_unit(&o), SAME_WIDTH));
        assert_eq!(check(&snap, &bad), outside, "{d:?} hwpx {x}: 감추기를 빠뜨림");
    }
}

/// 구역의 단위(최상위 문단)마다의 범위.
fn unit_ranges(sec: &[u8]) -> Vec<std::ops::Range<usize>> {
    if sec.starts_with(b"<") {
        let x = std::str::from_utf8(sec).expect("UTF-8");
        top_units(x, &section_prefix(x).expect("접두어")).expect("단위")
    } else {
        units(&parse_recs(sec).expect("레코드")).iter().map(|u| u.start..u.end).collect()
    }
}

/// 독립 검사: 본문 폭이 바뀐 구역에 옛 줄 배치가 하나라도 남거나, 빼지 말아야 할 줄 배치가 빠지면 잡는다.
#[test]
fn the_unit_check_catches_wrong_line_layout() {
    let outside = |unit| Err(VerifyFailure::Outside { section: 0, unit });
    for (x, d) in PAGES {
        let what = format!("{d:?} hwpx {x}");
        let o = head_fixture(x, d);
        let (snap, out) = change_and_save(&o, 0, WIDER, true, &what);
        let (sec, osec) = (section(&out).0, section(&o).0);
        let (ux, uo) = (unit_ranges(&sec), unit_ranges(&osec));
        let put = |k: usize, u: &[u8]| {
            with_section(&out, [&sec[..ux[k].start], u, &sec[ux[k].end..]].concat())
        };
        // ① 고치지 않은 문단·각주 문단·표 문단에 원본 줄 배치를 남겼다.
        for k in [1, HEAD_NOTE_PARA as usize, HEAD_TABLE_PARA as usize, HEAD_PARAS as usize - 1] {
            assert_eq!(check(&snap, &put(k, &osec[uo[k].clone()])), outside(k as u32), "{what}: 문단 {k}의 옛 줄 배치");
        }
        // ② 첫 문단에 용지 값은 심었지만 옛 줄 배치를 남겼다.
        let head = expect_section(&osec[uo[0].clone()], WIDER);
        let same = head == sec[ux[0].clone()];
        let want = if same { Ok(()) } else { outside(0) };
        assert_eq!(check(&snap, &put(0, &head)), want, "{what}: 첫 문단의 옛 줄 배치");
        assert!(!(x && same), "{what}: hwpx 첫 문단은 줄 배치가 빠진다");
        // ③ hwp: 인증되지 않은 구역에 rhwp가 스스로 잰 줄을 남겼다. 인증된 구역이면 그 줄을 뺐다.
        if !x {
            let r1 = section(&snap.r1).0;
            let bad = if tagged(&o, 0) {
                without_body_lines(&sec[ux[1].clone()]).0
            } else {
                r1[unit_ranges(&r1)[1].clone()].to_vec()
            };
            assert_eq!(check(&snap, &put(1, &bad)), outside(1), "{what}: 스스로 잰 줄");
            // 각주의 줄은 스스로 잰 것이 아니므로 빼면 안 된다.
            let k = HEAD_NOTE_PARA as usize;
            let bad = without_body_lines(&sec[ux[k].clone()]).0;
            assert_eq!(check(&snap, &put(k, &bad)), outside(k as u32), "{what}: 각주 줄 배치");
        }
        // ④ hwpx: 표 칸 안의 줄 배치까지 뺐다.
        if x {
            let k = HEAD_TABLE_PARA as usize;
            let u = std::str::from_utf8(&sec[ux[k].clone()]).expect("UTF-8");
            let (a, b) = (u.find("<hp:linesegarray>").expect("칸 줄 배치"), u.find("</hp:linesegarray>").expect("닫힘"));
            let bad = [&u[..a], &u[b + "</hp:linesegarray>".len()..]].concat();
            assert_eq!(check(&snap, &put(k, bad.as_bytes())), outside(k as u32), "{what}: 칸 줄 배치");
        }
    }
    // ⑤ hwpx: 본문 폭이 그대로인데 줄 배치를 뺐다.
    for (x, d) in PAGES.into_iter().filter(|p| p.0) {
        let what = format!("{d:?} hwpx {x} 폭 그대로");
        let (snap, out) = change_and_save(&head_fixture(x, d), 0, SAME_WIDTH, false, &what);
        let bad = with_section(&out, without_body_lines(&section(&out).0).0);
        assert_eq!(check(&snap, &bad), outside(0), "{what}");
    }
}

// ---- 머리말의 자동 번호 값(두 번째 바퀴 N5-2, hwp) ----
//
// rhwp는 hwp를 열 때 쪽 번호 필드(`atno`)에 저장돼 있던 번호를 문서 앞에서부터 다시 매긴다. 그래서 고치지 않은 머리말도 그
// 두 바이트가 원본과 다르다. 견줄 때만 가리고, 원본에 있던 번호에는 원본의 값을 다시 넣는다.

/// 원본에 저장돼 있던 두 쪽 번호의 값(rhwp가 매기는 1, 2와 다르다).
const KEPT: [u16; 2] = [7, 9];
const NUMBER_DIFFS: [HeadDiff; 2] = [HeadDiff::SecdHead, HeadDiff::TableHead];

/// 자동 번호 레코드마다 몸의 시작.
fn atnos(b: &[u8]) -> Vec<usize> {
    let recs = parse_recs(b).expect("레코드");
    recs.iter().filter(|r| r.tag == TAG_CTRL_HEADER && b[r.body..r.end].starts_with(b"onta")).map(|r| r.body).collect()
}

/// 자동 번호 레코드마다 번호 값.
fn values(b: &[u8]) -> Vec<u16> {
    atnos(b).iter().map(|at| u16::from_le_bytes([b[at + 8], b[at + 9]])).collect()
}

/// `n`째 자동 번호의 값을 바꾼 것.
fn with_value(b: &[u8], n: usize, v: u16) -> Vec<u8> {
    let at = atnos(b)[n];
    let mut out = b.to_vec();
    out[at + 8..at + 10].copy_from_slice(&v.to_le_bytes());
    out
}

/// 첫 단위의 머리말 마디 바이트.
fn header_bytes(file: &[u8]) -> Vec<u8> {
    let u = head_unit(file);
    parts(&u).0.swap_remove(header_kid(&u))
}

/// 첫 단위의 머리말 마디를 `h`로 바꾼 파일.
fn with_header(file: &[u8], h: &[u8]) -> Vec<u8> {
    let u = head_unit(file);
    let at = tree(&u).children().nth(header_kid(&u)).expect("머리말").span();
    with_head_unit(file, &[&u[..at.start], h, &u[at.end..]].concat())
}

/// 머리말 "머리말 글" 뒤에 쪽 번호 필드 둘이 있고 저장된 값이 `KEPT`인 문서.
fn numbered(d: HeadDiff) -> Vec<u8> {
    let o = head_fixture(false, d);
    let mut core = DocumentCore::from_bytes(&o).expect("열기");
    for _ in 0..2 {
        core.insert_field_in_hf_native(0, true, 0, 0, 5, 1).expect("쪽 번호");
    }
    let mut h = header_bytes(&core.export_hwp_native().expect("내보내기"));
    assert_eq!(atnos(&h).len(), 2);
    for (n, v) in KEPT.into_iter().enumerate() {
        h = with_value(&h, n, v);
    }
    with_header(&o, &h)
}

#[test]
fn page_numbers_in_a_header_keep_their_saved_values() {
    for d in NUMBER_DIFFS {
        let o = numbered(d);
        let mut e = open(&o);
        assert!(matches!(lock(&mut e), UnitLock::Inner(_)), "{d:?}");
        // 고치지 않은 머리말은 바이트까지 원본이다.
        e.core_mut_for_test().insert_text_native(0, 1, 0, "가").expect("본문 글");
        let (snap, out) = save(&mut e);
        assert_eq!(values(&header_bytes(&snap.r1)), [1, 2], "{d:?}: rhwp가 다시 매긴 값");
        assert_eq!(header_bytes(&out), header_bytes(&o), "{d:?}: 고치지 않은 머리말");

        edit_header(&mut e);
        let (snap, out) = save(&mut e);
        let (x, r) = (header_bytes(&out), header_bytes(&snap.r1));
        assert_eq!(values(&x), KEPT, "{d:?}: 저장된 값");
        assert_eq!(values(&r), [1, 2], "{d:?}");
        assert_eq!(with_value(&with_value(&x, 0, 1), 1, 2), r, "{d:?}: 번호 값 말고는 R1");
        let re = reopen(&out);
        assert_eq!(note_walk(re.core_for_test()), note_walk(e.core_for_test()), "{d:?}");
        assert!(note_walk(re.core_for_test()).iter().any(|l| l.contains("머리말 글 고침")), "{d:?}");
    }
}

/// 번호를 지우면 남은 번호가 자기 값을 지킨다. 새 번호는 R1의 값이다.
#[test]
fn a_deleted_number_leaves_the_others_and_a_new_one_is_its_own() {
    for d in NUMBER_DIFFS {
        for (at, left) in [(5, [9]), (6, [7])] {
            let mut e = open(&numbered(d));
            e.core_mut_for_test().delete_text_in_header_footer_native(0, true, 0, 0, at, 1).expect("번호 지우기");
            let (_, out) = save(&mut e);
            assert_eq!(values(&header_bytes(&out)), left, "{d:?} {at}");
        }
        // 전체 쪽수를 앞에 넣는다(쪽 번호와 종류가 달라 새 번호인 줄 안다).
        let mut e = open(&numbered(d));
        e.core_mut_for_test().insert_field_in_hf_native(0, true, 0, 0, 0, 2).expect("전체 쪽수");
        let (snap, out) = save(&mut e);
        let r = values(&header_bytes(&snap.r1));
        assert_eq!(r[1..], [1, 2], "{d:?}");
        assert_eq!(values(&header_bytes(&out)), [r[0], 7, 9], "{d:?}");
        // 새 번호의 값을 손으로 바꾼 병합본도 잡는다.
        let bad = with_header(&out, &with_value(&header_bytes(&out), 0, r[0] + 5));
        assert_eq!(check(&snap, &bad), Err(VerifyFailure::Outside { section: 0, unit: 0 }), "{d:?}: 새 번호");
    }
}

/// 새 번호가 원본의 번호와 똑같이 생겼으면 어느 것이 원본의 것인지 알 수 없다. 짐작하지 않고 받지 않는다.
#[test]
fn a_number_that_cannot_be_told_apart_is_refused() {
    for d in NUMBER_DIFFS {
        let mut e = open(&numbered(d));
        let core = e.core_mut_for_test();
        core.insert_field_in_hf_native(0, true, 0, 0, 0, 1).expect("쪽 번호");
        let (_, out) = snap_merge(&mut e);
        assert_eq!(out.err(), Some(PreserveError::InnerConflict { section: 0, why: "목록 지도" }), "{d:?}");
    }
}

/// 명령으로 넣은 쪽 번호는 그 머리말에 없는 값을 받으므로 원본의 번호와 섞이지 않고 저장된다.
#[test]
fn a_number_put_in_by_a_command_is_its_own() {
    for d in NUMBER_DIFFS {
        let o = numbered(d);
        for (at, new) in [(0, 0), (6, 1), (7, 2)] {
            let mut e = open(&o);
            let cmd = EditCmd::InsertZoneField { at: header_at(&e, at), kind: ZoneField::Page };
            e.apply(&[cmd], 0).expect("쪽 번호");
            let (_, out) = save(&mut e);
            let mut v = values(&header_bytes(&out));
            assert_eq!((v.len(), v.remove(new)), (3, 3), "{d:?} {at}: 새 번호");
            assert_eq!(v, KEPT, "{d:?} {at}: 원본의 번호");
            e.undo(0).expect("되돌리기").expect("할 것");
            assert!(save(&mut e).1 == o, "{d:?} {at}: 되돌린 저장본");
        }
    }
}

#[test]
fn numbers_are_refused_when_anything_else_differs() {
    let outside = Err(VerifyFailure::Outside { section: 0, unit: 0 });
    let conflict = |why| Some(PreserveError::InnerConflict { section: 0, why });
    for d in NUMBER_DIFFS {
        // ① 번호 값 말고 한 바이트가 더 다르다(rhwp가 버리는 속성 비트).
        let o = numbered(d);
        let mut h = header_bytes(&o);
        let at = atnos(&h)[1] + 6;
        h[at] |= 1;
        let o1 = with_header(&o, &h);
        let mut e = open(&o1);
        assert!(matches!(lock(&mut e), UnitLock::Inner(_)), "{d:?}");
        edit_header(&mut e);
        let (snap, out) = snap_merge(&mut e);
        assert_eq!(out.err(), conflict("목록 지도"), "{d:?}: 속성");
        // 병합이 받았더라도 독립 검사가 잡는다(번호 값을 심은 R1 머리말).
        let r = header_bytes(&snap.r1);
        let bad = with_header(&o1, &with_value(&with_value(&r, 0, KEPT[0]), 1, KEPT[1]));
        assert_eq!(check(&snap, &bad), outside, "{d:?}: 속성, 독립 검사");

        // ② 원본과 기준의 번호 수가 다르다(기준에서 번호 레코드 하나를 뺀다).
        let mut e = open(&o);
        edit_header(&mut e);
        let (mut snap, good) = snap_merge(&mut e);
        let good = good.expect("병합");
        assert_eq!(check(&snap, &good), Ok(()), "{d:?}");
        let mut base = (*snap.base).clone();
        let UnitLock::Inner(inner) = &mut base.locks[0][0] else { panic!("안쪽만 열림") };
        let mut r0 = inner.r0.to_vec();
        let rec = *parse_recs(&r0).expect("레코드").iter().find(|r| r0[r.body..r.end].starts_with(b"onta")).expect("번호");
        r0.drain(rec.start..rec.end);
        inner.r0 = r0.into();
        snap.base = std::sync::Arc::new(base);
        let out = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default());
        assert!(matches!(out, Err(PreserveError::InnerConflict { section: 0, .. })), "{d:?}: 번호 수");
        assert_eq!(check(&snap, &good), outside, "{d:?}: 번호 수, 독립 검사");
    }
}

/// 독립 검사: 병합본의 번호 값을 손으로 바꾸면 잡는다.
#[test]
fn the_unit_check_catches_a_changed_number() {
    for d in NUMBER_DIFFS {
        let mut e = open(&numbered(d));
        edit_header(&mut e);
        let (snap, out) = save(&mut e);
        let h = header_bytes(&out);
        // R1의 값, 서로 바꾼 값, 엉뚱한 값.
        for (n, v) in [(0, 1), (1, 2), (0, 9), (1, 7), (0, 0), (1, 300)] {
            let bad = with_header(&out, &with_value(&h, n, v));
            assert_eq!(check(&snap, &bad), Err(VerifyFailure::Outside { section: 0, unit: 0 }), "{d:?}: {n}째 {v}");
        }
    }
}

// ---- 명령으로 고치기와 잠금(두 번째 바퀴 N5-2) ----

/// 첫 구역 첫 문단에 든 머리말 문단 0의 자리.
fn header_at(e: &DocEngine, offset: u32) -> TextPos {
    let mut at = ZoneSpot::Header.find(e.core_for_test());
    at.offset = offset;
    at
}

fn header_cmds(e: &DocEngine) -> Vec<EditCmd> {
    let p = |offset| header_at(e, offset);
    vec![
        EditCmd::InsertText { at: p(5), text: " 고침".into() },
        EditCmd::DeleteRange { from: p(0), to: p(2) },
        EditCmd::ReplaceRange { start: p(0), end: p(3), text: "새".into(), expect: "머리말".into() },
        EditCmd::SplitParagraph { at: p(3) },
        // 문서에 없던 글자 모양과 문단 모양: 새로 생긴 모양의 번호가 저장본의 모양 표와 맞아야 한다.
        EditCmd::FormatChars {
            start: p(1),
            end: p(4),
            props: CharProps { bold: Some(true), size: Some(1730), color: Some("#12ab34".into()), ..CharProps::default() },
        },
        EditCmd::FormatParas {
            start: p(0),
            end: p(0),
            props: ParaProps { align: Some(Align::Center), margin_left: Some(1230), ..ParaProps::default() },
        },
    ]
}

/// 첫 문단이 안쪽만 열렸어도 머리말이 원본과 같으면(번호 값은 가린다) 명령으로 고쳐 저장되고, 되돌리면 받은 바이트다.
#[test]
fn header_commands_work_when_the_paragraph_is_open_only_inside() {
    let numbered = NUMBER_DIFFS.map(|d| (false, d, numbered(d)));
    for (x, d, o) in INNER.map(|(x, d)| (x, d, head_fixture(x, d))).into_iter().chain(numbered) {
        let numbers = if x { 0 } else { atnos(&header_bytes(&o)).len() };
        let what = format!("{d:?} hwpx {x} 번호 {numbers}");
        let mut e = open(&o);
        assert!(matches!(lock(&mut e), UnitLock::Inner(_)), "{what}");
        for cmd in header_cmds(&e) {
            e.apply(std::slice::from_ref(&cmd), 0).expect(&what);
            let (_, out) = save(&mut e);
            assert_ne!(out, o, "{what} {cmd:?}");
            assert_eq!(note_walk(reopen(&out).core_for_test()), note_walk(e.core_for_test()), "{what} {cmd:?}");
            let shapes = note_format_walk(e.core_for_test());
            assert_eq!(note_format_walk(reopen(&out).core_for_test()), shapes, "{what} {cmd:?}: 모양");
            match &cmd {
                EditCmd::FormatChars { .. } => assert!(shapes[0].contains("|1730|true|"), "{what}: {shapes:?}"),
                EditCmd::FormatParas { .. } => assert!(shapes[0].contains("/center|"), "{what}: {shapes:?}"),
                _ => {}
            }
            if numbers > 0 {
                assert_eq!(values(&header_bytes(&out)), KEPT, "{what} {cmd:?}: 번호 값");
            }
            // 나눈 뒤에는 새 문단에서도 고칠 수 있다(잠금은 머리말 하나를 통째로 본다).
            if matches!(cmd, EditCmd::SplitParagraph { .. }) {
                let mut q = header_at(&e, 0);
                q.cell[0].para = 1;
                e.apply(&[EditCmd::InsertText { at: q.clone(), text: "새 문단".into() }], 10_000).expect(&what);
                e.apply(&[EditCmd::JoinWithPrevious { at: q }], 20_000).expect(&what);
                save(&mut e);
                e.undo(0).expect("되돌리기").expect("되돌릴 것");
                e.undo(0).expect("되돌리기").expect("되돌릴 것");
            }
            e.undo(0).expect("되돌리기").expect("되돌릴 것");
            assert_eq!(save(&mut e).1, o, "{what} {cmd:?}: 되돌린 저장본");
        }
        let at = header_at(&e, 5);
        e.compose(&at, "ㄱ").expect(&what);
        e.compose(&at, "").expect(&what);
        assert_eq!(save(&mut e).1, o, "{what}: 조합 취소");
    }
}

/// 머리말이 원본과 다르게 다시 쓰이거나 첫 문단이 통째로 잠겼으면 고치기 전에 `PART_LOCKED`다.
#[test]
fn header_commands_are_refused_before_the_edit_when_it_cannot_be_saved() {
    let differs = INNER.map(|(x, d)| (x, d, header_differs(x, d)));
    let locked = [false, true].map(|x| (x, HeadDiff::Locked, head_fixture(x, HeadDiff::Locked)));
    for (x, d, o) in differs.into_iter().chain(locked) {
        let what = format!("{d:?} hwpx {x}");
        let mut e = open(&o);
        let walk = note_walk(e.core_for_test());
        let (shapes, at) = (note_format_walk(e.core_for_test()), header_at(&e, 0));
        assert!(e.format_state(&at, &at).expect(&what).locked, "{what}: 모양 물음");
        for cmd in header_cmds(&e) {
            assert_eq!(e.apply(std::slice::from_ref(&cmd), 0).expect_err(&what).code, ErrorCode::PartLocked, "{what} {cmd:?}");
        }
        let at = header_at(&e, 5);
        assert_eq!(e.compose(&at, "ㄱ").expect_err(&what).code, ErrorCode::PartLocked, "{what}");
        assert_eq!((note_walk(e.core_for_test()), e.revision(), e.is_composing()), (walk, 0, false), "{what}");
        assert_eq!(note_format_walk(e.core_for_test()), shapes, "{what}");
        assert_eq!(save(&mut e).1, o, "{what}");
        // 잠기지 않은 본문은 그대로 고친다.
        e.apply(&[EditCmd::InsertText { at: TextPos { section: 0, para: 1, offset: 0, cell: vec![] }, text: "가".into() }], 0)
            .expect(&what);
    }
}
