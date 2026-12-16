//! HWPX 원본 보존 저장 시험(T10). `cargo test -p bitgeul-core --all-features --test hwpx_save`
//!
//! testkit hwpx 문서는 rhwp가 만든 것이라 O에 `META-INF/rhwp-*` 항목이 있고 문단 `id`가 일련번호다.
//! 한컴 문서처럼 그것이 없는 원본이 필요한 시험은 `hancom_like`로 고친 것을 쓴다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use bitgeul_core::engine::journal::EditJournal;
use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{top_units, unit_hash};
use bitgeul_core::preserve::{
    merge, precheck, verify, BaseFormat, MergeReport, PreserveBase, PreserveError, PreserveOptions,
};
use bitgeul_core::protocol::{CellStep, EditCmd, ErrorCode, NotEditableReason, TextPos};
use bitgeul_core::testkit::{
    edit_fixture_hwpx, hwpx_fixture, locked_hwpx_fixture, object_fixture, EditFixture, ObjectKind,
};
use rhwp::model::control::Control;
use rhwp::DocumentCore;

// ---- 도구 ----

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

/// 연다. `HWPX_EDITABLE`이 꺼져 있으면 시험 고리로 켠다(열 때 검사에 걸린 문서는 켜지 않는다).
fn open(bytes: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(bytes).expect("열기");
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    assert!(e.editability().editable, "고칠 수 있어야 한다: {:?}", e.editability());
    e
}

fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    (snap, out, report)
}

fn verify_ok(snap: &SaveSnapshot, out: &[u8]) {
    let r = verify(out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    assert_eq!(r.page_count, r.r1_page_count);
}

/// zip 항목: (이름, 압축 방식, 압축된 그대로의 바이트, 푼 바이트).
type Entry = (String, zip::CompressionMethod, Vec<u8>, Vec<u8>);

fn entries(b: &[u8]) -> Vec<Entry> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    (0..z.len())
        .map(|i| {
            let mut raw = Vec::new();
            let (name, method) = {
                let mut f = z.by_index_raw(i).unwrap();
                f.read_to_end(&mut raw).unwrap();
                (f.name().unwrap().into_owned(), f.compression())
            };
            let mut data = Vec::new();
            z.by_index(i).unwrap().read_to_end(&mut data).unwrap();
            (name, method, raw, data)
        })
        .collect()
}

fn entry(b: &[u8], name: &str) -> Vec<u8> {
    entries(b).into_iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("{name} 없음")).3
}

fn section_xml(b: &[u8], k: u32) -> String {
    String::from_utf8(entry(b, &format!("Contents/section{k}.xml"))).unwrap()
}

fn units(b: &[u8], k: u32) -> Vec<String> {
    let x = section_xml(b, k);
    top_units(&x, "hp").unwrap().into_iter().map(|r| x[r].to_string()).collect()
}

/// zip을 다시 짠다: `f(이름, 푼 바이트)`가 `None`이면 항목을 빼고, `Some`이면 그 바이트로. 그 뒤 `extra`를 더한다.
fn rebuild_zip(b: &[u8], f: impl Fn(&str, &[u8]) -> Option<Vec<u8>>, extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let put = |w: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: &str, data: &[u8]| {
        let method = if name == "mimetype" { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        let opt = zip::write::SimpleFileOptions::default().compression_method(method);
        w.start_file(name, opt).unwrap();
        w.write_all(data).unwrap();
    };
    for (name, _, _, data) in entries(b) {
        if let Some(d) = f(&name, &data) {
            put(&mut w, &name, &d);
        }
    }
    for (name, data) in extra {
        put(&mut w, name, data);
    }
    w.finish().unwrap().into_inner()
}

/// 한컴이 만든 문서처럼: rhwp 표지 항목을 빼고, 문단 `id`를 한컴처럼 큰 수로 바꾸고, 문단 사이에 줄바꿈을 넣고,
/// `strip_lineseg`면 최상위 문단의 줄 배치를 뺀다(한컴은 다시 열 때 계산하는 문단에 줄 배치를 안 쓰기도 한다).
fn hancom_like(b: &[u8], strip_lineseg: bool) -> Vec<u8> {
    let out = rebuild_zip(
        b,
        |name, data| {
            if name.starts_with("META-INF/rhwp-") {
                return None;
            }
            if !name.starts_with("Contents/section") {
                return Some(data.to_vec());
            }
            let x = String::from_utf8(data.to_vec()).unwrap();
            let mut x = renumber_para_ids(&x);
            if strip_lineseg {
                x = strip_top_linesegs(&x);
            }
            let us = top_units(&x, "hp").unwrap();
            let mut y = x[..us[0].start].to_string();
            for (i, u) in us.iter().enumerate() {
                if i > 0 {
                    y.push_str("\r\n  ");
                }
                y.push_str(&x[u.clone()]);
            }
            y.push_str(&x[us.last().unwrap().end..]);
            Some(y.into_bytes())
        },
        &[],
    );
    assert!(DocEngine::open(&out).is_ok(), "고친 시험 문서가 열려야 한다");
    out
}

fn renumber_para_ids(x: &str) -> String {
    let mut out = String::new();
    let mut rest = x;
    while let Some(a) = rest.find("<hp:p id=\"") {
        out.push_str(&rest[..a + 10]);
        rest = &rest[a + 10..];
        let e = rest.find('"').unwrap();
        out.push_str("2147483648");
        rest = &rest[e..];
    }
    out.push_str(rest);
    out
}

/// 최상위 문단마다 마지막 `<hp:linesegarray>…</hp:linesegarray>`(그 문단 것)를 뺀다.
fn strip_top_linesegs(x: &str) -> String {
    let us = top_units(x, "hp").unwrap();
    let mut out = x[..us[0].start].to_string();
    for (i, u) in us.iter().enumerate() {
        if i > 0 {
            out.push_str(&x[us[i - 1].end..u.start]);
        }
        let s = &x[u.clone()];
        match (s.rfind("<hp:linesegarray>"), s.rfind("</hp:linesegarray>")) {
            (Some(a), Some(b)) if a < b => {
                out.push_str(&s[..a]);
                out.push_str(&s[b + "</hp:linesegarray>".len()..]);
            }
            _ => out.push_str(s),
        }
    }
    out.push_str(&x[us.last().unwrap().end..]);
    out
}

/// 출력 단위 `out[i]`가 원본 `o[map[i]]`와 같거나 줄 배치만 다른지. `changed` 원본 번호와 새 문단은 뺀다.
/// 바이트까지 같은 단위 수를 돌려준다.
fn assert_untouched_preserved(o: &[String], out: &[String], map: &[Option<u32>], changed: &[u32]) -> usize {
    assert_eq!(out.len(), map.len(), "출력 단위 수 = 지도 길이");
    let mut same = 0;
    for (i, m) in map.iter().enumerate() {
        let Some(oi) = m else { continue };
        if changed.contains(oi) {
            continue;
        }
        let (a, b) = (&o[*oi as usize], &out[i]);
        if a == b {
            same += 1;
        } else {
            assert_eq!(
                unit_hash(a, "hp").unwrap().masked,
                unit_hash(b, "hp").unwrap().masked,
                "고치지 않은 원본 단위 {oi}는 줄 배치 밖이 같아야 한다"
            );
        }
    }
    same
}

fn identity(n: usize) -> Vec<Option<u32>> {
    (0..n as u32).map(Some).collect()
}

/// 항목 이름·순서·압축 방식이 O와 같고, `changed` 말고는 압축된 바이트까지 같다.
fn assert_entries_preserved(o: &[u8], out: &[u8], changed: &[&str]) {
    let (eo, ex) = (entries(o), entries(out));
    let names = |e: &[Entry]| e.iter().map(|x| (x.0.clone(), x.1)).collect::<Vec<_>>();
    assert_eq!(names(&ex), names(&eo), "항목 이름·순서·압축 방식 = O");
    for (a, b) in eo.iter().zip(&ex) {
        if !changed.contains(&a.0.as_str()) {
            assert_eq!(a.2, b.2, "{}: 압축된 바이트까지 같아야 한다", a.0);
        }
    }
}

// ---- 시험 ----

#[test]
fn hwpx_insert_preserves_other_entries() {
    let o = hwpx_fixture(4);
    let mut e = open(&o);
    e.apply(&[insert(pos(12, 3), "넣은 글")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    assert_entries_preserved(&o, &out, &["Contents/section0.xml"]);
    let (ou, xu) = (units(&o, 0), units(&out, 0));
    let same = assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[12]);
    assert_eq!(same, ou.len() - 1, "넣기는 다른 단위를 바이트까지 둔다");
    assert_ne!(xu[12], ou[12]);
    assert_eq!(report.rewritten, 1);
    assert!(report.docinfo_original);
    // 구역 XML의 첫 단위 앞·끝 단위 뒤는 O 그대로.
    let (xo, xx) = (section_xml(&o, 0), section_xml(&out, 0));
    let (uo, ux) = (top_units(&xo, "hp").unwrap(), top_units(&xx, "hp").unwrap());
    assert_eq!(xo[..uo[0].start], xx[..ux[0].start]);
    assert_eq!(xo[uo.last().unwrap().end..], xx[ux.last().unwrap().end..]);
    verify_ok(&snap, &out);
    let reopened = DocumentCore::from_bytes(&out).unwrap();
    assert!(reopened.document().sections[0].paragraphs[12].text.contains("넣은 글"));
}

#[test]
fn hwpx_split_and_undo() {
    let o = hwpx_fixture(2);
    let mut e = open(&o);
    e.apply(&[EditCmd::SplitParagraph { at: pos(5, 3) }], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    verify_ok(&snap, &out);
    let map = snap.journal.section(0).unwrap().to_vec();
    assert_eq!(map[6], None);
    // 뒤 문단은 rhwp가 문단 id를 다시 매겨도 O 단위 그대로(줄 배치 이식 포함).
    let same = assert_untouched_preserved(&units(&o, 0), &units(&out, 0), &map, &[5]);
    assert!(same > 0);
    assert_eq!(report.rewritten, 2, "나눈 두 반쪽만 R1");
    assert_entries_preserved(&o, &out, &["Contents/section0.xml"]);

    e.undo(10_000).unwrap().expect("되돌림");
    let (_, out, _) = save(&mut e);
    assert_eq!(out, o, "되돌린 뒤 저장 = O 바이트");
}

#[test]
fn hwpx_cell_edit() {
    let o = edit_fixture_hwpx(EditFixture::Table);
    let mut e = open(&o);
    let at = TextPos { section: 0, para: 1, offset: 1, cell: vec![CellStep { control: 0, cell: 2, para: 0 }] };
    e.apply(&[insert(at, "칸 글")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    verify_ok(&snap, &out);
    let (ou, xu) = (units(&o, 0), units(&out, 0));
    assert_eq!(assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[1]), 2);
    assert_eq!(report.rewritten, 1, "표 문단 단위만 R1");
    assert!(snap.text.iter().any(|t| t == "칸 글칸3" || t == "칸칸 글3"), "{:?}", snap.text);
}

#[test]
fn hwpx_header_change_refused() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let mut header = entry(&snap.r1, "Contents/header.xml");
    header.extend_from_slice(b"<!-- x -->");
    let bad = rebuild_zip(
        &snap.r1,
        |n, d| Some(if n == "Contents/header.xml" { header.clone() } else { d.to_vec() }),
        &[],
    );
    let got = merge(&snap.base, &bad, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::HeaderChanged);
}

#[test]
fn hwpx_new_section_refused() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let hpf = String::from_utf8(entry(&snap.r1, "Contents/content.hpf")).unwrap();
    let hpf = hpf
        .replace(
            r#"<opf:item id="section0""#,
            r#"<opf:item id="section1" href="Contents/section1.xml" media-type="application/xml"/><opf:item id="section0""#,
        )
        .replace(r#"<opf:itemref idref="section0""#, r#"<opf:itemref idref="section0" linear="yes"/><opf:itemref idref="section1""#);
    assert!(hpf.contains("section1"), "시험 준비: content.hpf 모양이 바뀌었다");
    let sec = entry(&snap.r1, "Contents/section0.xml");
    let bad = rebuild_zip(
        &snap.r1,
        |n, d| Some(if n == "Contents/content.hpf" { hpf.clone().into_bytes() } else { d.to_vec() }),
        &[("Contents/section1.xml", sec)],
    );
    let got = merge(&snap.base, &bad, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::NewSection);
}

#[test]
fn hwpx_journal_mismatch_refused() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let n = units(&o, 0).len() as u32;
    let mut short = EditJournal::new(1);
    short.touch(0, n - 1);
    let got = merge(&snap.base, &snap.r1, &short, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::UnitCount { section: 0 });
    let mut wrong = EditJournal::new(1);
    wrong.touch(0, n + 1);
    wrong.join(0, 0);
    let got = merge(&snap.base, &snap.r1, &wrong, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::UnitCount { section: 0 });
}

#[test]
fn hwpx_broken_inputs_are_errors_not_panics() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let opt = PreserveOptions::default();
    let m = |r1: &[u8]| merge(&snap.base, r1, &snap.journal, &opt);
    assert!(matches!(m(&[]), Err(PreserveError::Parse(_))));
    assert!(matches!(m(b"PK\x03\x04hello"), Err(PreserveError::Parse(_))));
    for cut in [8, 100, snap.r1.len() / 3, snap.r1.len() / 2, snap.r1.len() - 1] {
        assert!(m(&snap.r1[..cut]).is_err(), "잘린 R1({cut}B)");
    }
    // 닫히지 않은 문단.
    let sec = section_xml(&snap.r1, 0);
    let cut = sec.rfind("</hp:p>").unwrap();
    let broken = format!("{}{}", &sec[..cut], &sec[cut + 7..]);
    let bad = rebuild_zip(
        &snap.r1,
        |n, d| Some(if n == "Contents/section0.xml" { broken.clone().into_bytes() } else { d.to_vec() }),
        &[],
    );
    assert!(matches!(m(&bad), Err(PreserveError::Parse(_))));
    // UTF-8이 아닌 구역.
    let bad = rebuild_zip(
        &snap.r1,
        |n, d| Some(if n == "Contents/section0.xml" { vec![0xff, 0xfe, 0x3c] } else { d.to_vec() }),
        &[],
    );
    assert!(matches!(m(&bad), Err(PreserveError::Parse(_))));
    // 원본이 깨진 기준.
    let mut broken_base = (*snap.base).clone();
    broken_base.orig = Arc::from(&o[..o.len() / 2]);
    assert!(merge(&broken_base, &snap.r1, &snap.journal, &opt).is_err());
    // R0'가 깨졌으면 기준을 만들지 않는다.
    assert!(PreserveBase::capture(BaseFormat::Hwpx, Arc::from(&o[..]), &o[..100]).is_err());
    assert!(PreserveBase::capture(BaseFormat::Hwpx, Arc::from(&o[..]), b"x").is_err());
}

/// 한컴 문서처럼 rhwp 표지가 없고 문단 id가 다르고 문단 사이에 줄바꿈이 있는 원본.
#[test]
fn hwpx_hancom_like_original_keeps_untouched_units_and_entries() {
    for strip in [false, true] {
        let o = hancom_like(&hwpx_fixture(2), strip);
        let mut e = open(&o);
        e.apply(&[EditCmd::SplitParagraph { at: pos(4, 2) }], 0).unwrap();
        e.apply(&[insert(pos(9, 0), "앞")], 1000).unwrap();
        let (snap, out, report) = save(&mut e);
        verify_ok(&snap, &out);
        assert!(report.dropped_streams.iter().any(|n| n.starts_with("META-INF/rhwp-")), "{report:?}");
        assert_entries_preserved(&o, &out, &["Contents/section0.xml"]);
        let map = snap.journal.section(0).unwrap().to_vec();
        let (ou, xu) = (units(&o, 0), units(&out, 0));
        // 원본 문단 8(지금 9)에 넣었다.
        let same = assert_untouched_preserved(&ou, &xu, &map, &[4, 8]);
        if strip {
            // 줄 배치가 없는 O 단위는 이식할 곳이 없어 바이트까지 그대로다.
            assert_eq!(same, ou.len() - 2, "strip={strip}");
            assert_eq!(report.grafted, 0);
        }
        // 이웃한 O 단위 사이의 원문 빈칸이 남는다.
        assert!(section_xml(&out, 0).contains("</hp:p>\r\n  <hp:p"));
    }
}

/// 구역 XML을 `f`로 고친 hwpx.
fn with_sections(b: &[u8], f: impl Fn(&str) -> String) -> Vec<u8> {
    rebuild_zip(
        b,
        |name, data| {
            if !name.starts_with("Contents/section") {
                return Some(data.to_vec());
            }
            Some(f(std::str::from_utf8(data).unwrap()).into_bytes())
        },
        &[],
    )
}

/// 문단 이름공간 접두어가 `hp`가 아닌 원본: R1 조각(`hp:`)의 접두어를 O 뿌리에서 같은 URI의 접두어로 바꿔 넣는다.
#[test]
fn hwpx_other_prefix_original_gets_its_own_prefix() {
    let o = with_sections(&hwpx_fixture(1), |x| {
        x.replace("xmlns:hp=", "xmlns:ns1=").replace("<hp:", "<ns1:").replace("</hp:", "</ns1:")
    });
    assert_eq!(precheck(BaseFormat::Hwpx, &o), Ok(()));
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 0), "가")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    verify_ok(&snap, &out);
    assert_eq!(report.rewritten, 1);
    let x = section_xml(&out, 0);
    assert!(!x.contains("<hp:") && !x.contains("</hp:"), "R1 접두어가 남으면 안 된다");
    let (xo, uo, ux) = (section_xml(&o, 0), top_units(&section_xml(&o, 0), "ns1").unwrap(), top_units(&x, "ns1").unwrap());
    assert_eq!(uo.len(), ux.len());
    for (i, (a, b)) in uo.iter().zip(&ux).enumerate() {
        if i != 3 {
            assert_eq!(xo[a.clone()], x[b.clone()], "단위 {i}");
        }
    }
    assert!(DocumentCore::from_bytes(&out).unwrap().document().sections[0].paragraphs[3].text.starts_with('가'));
    // 고치지 않고 저장하면 O 그대로.
    let mut e = open(&o);
    let (_, out, _) = save(&mut e);
    assert_eq!(out, o);
}

/// R1이 쓰는 접두어의 URI가 O 뿌리에 없으면 그 단위는 잠기고(고칠 때 `PART_LOCKED`), 저장 병합도 거절한다
/// (그림 단위는 `hc:`를 쓴다).
#[test]
fn hwpx_missing_namespace_in_original_is_refused() {
    let core = "http://www.hancom.co.kr/hwpml/2011/core";
    let o = with_sections(&object_hwpx(ObjectKind::Picture), |x| {
        assert!(x.contains(&format!("xmlns:hc=\"{core}\"")), "시험 준비: hc 선언");
        x.replace(&format!("xmlns:hc=\"{core}\""), "xmlns:hc=\"urn:x-other\"")
    });
    let mut e = open(&o);
    assert_eq!(e.apply(&[insert(pos(1, 0), "앞")], 0).unwrap_err().code, ErrorCode::PartLocked);
    assert_eq!(e.revision(), 0);
    let base = e.base_for_test().expect("기준은 첫 고침 때 만든다");
    assert!(!base.unit_open(0, 1), "그림 단위가 잠김");
    assert!(base.unit_open(0, 0), "글만 든 단위는 잠기지 않음");
    // 다른 문단은 고칠 수 있다.
    e.apply(&[insert(pos(0, 0), "가")], 0).unwrap();
    // 저장 병합(이중 안전): 엔진을 거치지 않고 그림 단위를 고친 R1을 넣어도 거절한다.
    let mut e2 = open(&o);
    e2.force_skip_locks_for_test();
    e2.apply(&[insert(pos(1, 0), "앞")], 0).unwrap();
    let snap = e2.export_for_save().unwrap();
    assert!(units(&snap.r1, 0)[1].contains("<hc:"), "시험 준비: 그림 단위가 hc를 쓴다");
    let got = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::Locked { section: 0 });
}

/// 문단 사이 주석은 원본에서 이웃한 단위 사이라면(고친 단위 둘레 포함) 남는다.
#[test]
fn hwpx_comments_between_paragraphs_are_kept() {
    let o = with_sections(&hwpx_fixture(2), |x| {
        let us = top_units(x, "hp").unwrap();
        let mut y = x[..us[0].start].to_string();
        for (i, u) in us.iter().enumerate() {
            if i > 0 {
                y.push_str(&format!("\n<!-- c{i} -->\n"));
            }
            y.push_str(&x[u.clone()]);
        }
        y.push_str(&x[us.last().unwrap().end..]);
        y
    });
    let mut e = open(&o);
    e.apply(&[insert(pos(4, 1), "넣음")], 0).unwrap();
    e.apply(&[EditCmd::SplitParagraph { at: pos(10, 2) }], 1000).unwrap();
    let (snap, out, report) = save(&mut e);
    verify_ok(&snap, &out);
    assert_eq!(report.rewritten, 3);
    let x = section_xml(&out, 0);
    let n = units(&o, 0).len();
    for i in 1..n {
        // 나눈 문단(원본 10) 뒤에는 새 문단이 끼어 원본 10·11 사이 주석은 R1 빈칸으로 바뀐다.
        let want = i != 11;
        assert_eq!(x.contains(&format!("<!-- c{i} -->")), want, "주석 c{i}");
    }
}

/// 원본 글자 모양 `id`에 빈 번호가 있으면 rhwp는 그 자리를 기본값으로 메워 R1 표 길이가 다르다.
/// O 요소가 같은 번호 자리에 놓였음이 확실하고 고친 단위가 O에 있는 번호만 쓰면 저장한다.
#[test]
fn hwpx_sparse_header_ids_are_accepted_when_placed_by_id() {
    fn double_after(x: &str, pat: &str) -> String {
        let mut out = String::new();
        let mut rest = x;
        while let Some(a) = rest.find(pat) {
            out.push_str(&rest[..a + pat.len()]);
            rest = &rest[a + pat.len()..];
            let e = rest.find('"').unwrap();
            let v: u64 = rest[..e].parse().unwrap();
            out.push_str(&(v * 2).to_string());
            rest = &rest[e..];
        }
        out.push_str(rest);
        out
    }
    let base = hwpx_fixture(1);
    let o = rebuild_zip(
        &base,
        |name, data| {
            if name != "Contents/header.xml" && !name.starts_with("Contents/section") {
                return Some(data.to_vec());
            }
            let x = String::from_utf8(data.to_vec()).unwrap();
            Some(double_after(&double_after(&x, "charPrIDRef=\""), "<hh:charPr id=\"").into_bytes())
        },
        &[],
    );
    let h = String::from_utf8(entry(&o, "Contents/header.xml")).unwrap();
    assert!(h.matches("<hh:charPr id=").count() >= 2, "시험 준비: 글자 모양이 둘 이상");
    let mut e = open(&o);
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let r1h = String::from_utf8(entry(&snap.r1, "Contents/header.xml")).unwrap();
    assert!(r1h.matches("<hh:charPr id=").count() > h.matches("<hh:charPr id=").count(), "rhwp가 빈 번호를 메운다");
    verify_ok(&snap, &out);
    assert_eq!(report.rewritten, 1);
    assert_eq!(entry(&out, "Contents/header.xml"), entry(&o, "Contents/header.xml"));
}

/// 원본 글자 모양 `id`가 차례가 아니면(빈틈은 없음) rhwp가 어느 쪽으로 놓았는지 알 수 없어 거절한다.
#[test]
fn hwpx_reordered_header_ids_are_refused() {
    let base = hwpx_fixture(1);
    let o = rebuild_zip(
        &base,
        |name, data| {
            if name != "Contents/header.xml" && !name.starts_with("Contents/section") {
                return Some(data.to_vec());
            }
            let x = String::from_utf8(data.to_vec()).unwrap();
            Some(
                x.replace("charPrIDRef=\"0\"", "charPrIDRef=\"@\"")
                    .replace("charPrIDRef=\"1\"", "charPrIDRef=\"0\"")
                    .replace("charPrIDRef=\"@\"", "charPrIDRef=\"1\"")
                    .replace("<hh:charPr id=\"0\"", "<hh:charPr id=\"@\"")
                    .replace("<hh:charPr id=\"1\"", "<hh:charPr id=\"0\"")
                    .replace("<hh:charPr id=\"@\"", "<hh:charPr id=\"1\"")
                    .into_bytes(),
            )
        },
        &[],
    );
    let h = String::from_utf8(entry(&o, "Contents/header.xml")).unwrap();
    assert!(h.find("<hh:charPr id=\"1\"").unwrap() < h.find("<hh:charPr id=\"0\"").unwrap(), "시험 준비");
    let mut e = open(&o);
    // 모든 문단이 그 글자 모양을 써서 모두 잠긴다: 첫 고침에서 보기만으로 바뀐다.
    assert_eq!(e.apply(&[insert(pos(2, 0), "가")], 0).unwrap_err().code, ErrorCode::NotEditable);
    assert_eq!(e.editability().reason, Some(NotEditableReason::NotPreservable));
    assert_eq!(e.revision(), 0);
    // 저장 병합도(이중 안전) 거절한다.
    let mut e = open(&o);
    e.force_skip_locks_for_test();
    e.apply(&[insert(pos(2, 0), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let got = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default());
    assert_eq!(got.unwrap_err(), PreserveError::Locked { section: 0 });
}

fn object_hwpx(kind: ObjectKind) -> Vec<u8> {
    DocumentCore::from_bytes(&object_fixture(kind)).unwrap().export_hwpx_native().unwrap()
}

fn objs(e: &DocEngine, para: usize) -> Vec<char> {
    e.core_for_test().document().sections[0].paragraphs[para]
        .controls
        .iter()
        .map(|c| match c {
            Control::Table(_) => 'T',
            Control::Picture(_) => 'P',
            _ => '?',
        })
        .collect()
}

/// T2b(경계의 표·그림은 지워지지 않는다)가 hwpx 문서에서도 되고, 개체가 붙은 문단을 고쳐 저장할 수 있다.
#[test]
fn hwpx_object_paragraph_delete_keeps_boundary_object_and_saves() {
    for (kind, k) in [(ObjectKind::Table, 'T'), (ObjectKind::Picture, 'P')] {
        let o = object_hwpx(kind);
        let mut e = open(&o);
        assert_eq!(objs(&e, 1), vec![k], "{kind:?}: 문단 1 끝에 개체");
        e.apply(&[EditCmd::DeleteRange { from: pos(1, 0), to: pos(1, 4) }], 0).unwrap();
        assert_eq!(e.core_for_test().document().sections[0].paragraphs[1].text, "", "{kind:?}");
        assert_eq!(objs(&e, 1), vec![k], "{kind:?}: 경계 개체는 남는다");
        let (snap, out, report) = save(&mut e);
        verify_ok(&snap, &out);
        assert_eq!(report.rewritten, 1, "{kind:?}");
        let reopened = DocumentCore::from_bytes(&out).unwrap();
        let p = &reopened.document().sections[0].paragraphs[1];
        assert_eq!(p.controls.len(), 1, "{kind:?}: 다시 연 문서에도 개체가 있다");
        e.undo(10_000).unwrap().expect("되돌림");
        let (_, out, _) = save(&mut e);
        assert_eq!(out, o, "{kind:?}: 되돌린 뒤 저장 = O");
    }
}

/// rhwp는 그림 항목 id를 `image{n}`으로 다시 매긴다. 고친 단위의 id는 같은 바이트를 가진 O 항목의 id로 바꾼다.
#[test]
fn hwpx_picture_item_id_is_mapped_to_original() {
    fn pic_refs(u: &str) -> Vec<String> {
        u.match_indices("binaryItemIDRef=\"")
            .map(|(i, m)| {
                let v = &u[i + m.len()..];
                v[..v.find('"').unwrap()].to_string()
            })
            .collect()
    }
    let base = object_hwpx(ObjectKind::Picture);
    assert_eq!(pic_refs(&units(&base, 0)[1]).len(), 1, "시험 준비: 문단 1에 그림 하나");
    // 원본 항목 id를 모두 rhwp가 쓰지 않는 이름으로.
    let o = rebuild_zip(
        &base,
        |name, data| {
            let x = || String::from_utf8(data.to_vec()).unwrap();
            if name == "Contents/content.hpf" {
                Some(x().replace("id=\"image", "id=\"pic").into_bytes())
            } else if name.starts_with("Contents/section") {
                Some(x().replace("binaryItemIDRef=\"image", "binaryItemIDRef=\"pic").into_bytes())
            } else {
                Some(data.to_vec())
            }
        },
        &[],
    );
    let mut e = open(&o);
    e.apply(&[insert(pos(1, 0), "앞")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    let r_ref = pic_refs(&units(&snap.r1, 0)[1]);
    assert!(r_ref[0].starts_with("image"), "rhwp가 id를 다시 매긴다: {r_ref:?}");
    verify_ok(&snap, &out);
    assert_eq!(report.rewritten, 1);
    let xu = units(&out, 0);
    let x_ref = pic_refs(&xu[1]);
    assert!(x_ref[0].starts_with("pic"), "출력 그림 참조는 O id: {x_ref:?}");
    assert!(xu[1].contains("앞"));
    // 그 O id가 가리키는 바이트 = R1 id가 가리키는 바이트.
    let href = |b: &[u8], id: &str| {
        let h = String::from_utf8(entry(b, "Contents/content.hpf")).unwrap();
        let i = h.find(&format!("id=\"{id}\"")).unwrap();
        let t = &h[h[..i].rfind('<').unwrap()..];
        let t = &t[..t.find('>').unwrap()];
        let a = t.find("href=\"").unwrap() + 6;
        t[a..a + t[a..].find('"').unwrap()].to_string()
    };
    assert_eq!(entry(&out, &href(&o, &x_ref[0])), entry(&snap.r1, &href(&snap.r1, &r_ref[0])));
    assert_entries_preserved(&o, &out, &["Contents/section0.xml"]);
}

#[test]
fn hwpx_precheck() {
    assert_eq!(precheck(BaseFormat::Hwpx, &hwpx_fixture(4)), Ok(()));
    assert_eq!(precheck(BaseFormat::Hwpx, &edit_fixture_hwpx(EditFixture::Table)), Ok(()));
    assert!(precheck(BaseFormat::Hwpx, b"").is_err());
    assert!(precheck(BaseFormat::Hwpx, b"PK\x03\x04 not a zip").is_err());
    let o = hwpx_fixture(1);
    assert!(precheck(BaseFormat::Hwpx, &o[..o.len() / 2]).is_err());
    let no_header = rebuild_zip(&o, |n, d| (n != "Contents/header.xml").then(|| d.to_vec()), &[]);
    assert!(matches!(precheck(BaseFormat::Hwpx, &no_header), Err(PreserveError::Parse(_))));
    let no_section = rebuild_zip(&o, |n, d| (n != "Contents/section0.xml").then(|| d.to_vec()), &[]);
    assert!(matches!(precheck(BaseFormat::Hwpx, &no_section), Err(PreserveError::Parse(_))));
    let no_ns = rebuild_zip(
        &o,
        |n, d| {
            Some(if n == "Contents/section0.xml" {
                String::from_utf8(d.to_vec()).unwrap().replace("http://www.hancom.co.kr/hwpml/2011/paragraph", "urn:x").into_bytes()
            } else {
                d.to_vec()
            })
        },
        &[],
    );
    assert!(matches!(precheck(BaseFormat::Hwpx, &no_ns), Err(PreserveError::Parse(_))));
}

/// 저장할 것이 없는 편집(넣고 지움)은 O 그대로.
#[test]
fn hwpx_manual_inverse_edit_saves_original_bytes() {
    let o = hwpx_fixture(1);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 2), "가나")], 0).unwrap();
    e.apply(&[EditCmd::DeleteRange { from: pos(3, 2), to: pos(3, 4) }], 5000).unwrap();
    let (_, out, report) = save(&mut e);
    assert_eq!(out, o);
    assert_eq!(report.rewritten, 0);
}

#[test]
fn hwpx_second_save_reuses_base() {
    let o = hwpx_fixture(2);
    let mut e = open(&o);
    e.apply(&[insert(pos(3, 0), "첫")], 0).unwrap();
    let (s1, _, _) = save(&mut e);
    e.apply(&[insert(pos(15, 0), "둘")], 5000).unwrap();
    let (s2, out, report) = save(&mut e);
    assert!(Arc::ptr_eq(&s1.base, &s2.base));
    verify_ok(&s2, &out);
    assert_eq!(report.rewritten, 2);
    let (ou, xu) = (units(&o, 0), units(&out, 0));
    assert_eq!(assert_untouched_preserved(&ou, &xu, &identity(ou.len()), &[3, 15]), ou.len() - 2);
}

// ---- 잠긴 단위(T10b) ----

/// 문단 1이 잠긴 hwpx: 그 문단을 건드리는 명령은 `PART_LOCKED`, 다른 문단은 고쳐지고 저장에서 잠긴 단위는 O 그대로.
#[test]
fn locked_hwpx_paragraph_is_refused_and_kept() {
    let o = locked_hwpx_fixture();
    let mut e = open(&o);
    let join = |p| EditCmd::JoinWithPrevious { at: pos(p, 0) };
    for cmds in [
        vec![insert(pos(1, 0), "가")],
        vec![EditCmd::SplitParagraph { at: pos(1, 1) }],
        vec![join(1)],
        vec![join(2)],
        vec![EditCmd::DeleteRange { from: pos(0, 1), to: pos(2, 1) }],
        vec![insert(pos(0, 0), "앞"), insert(pos(1, 0), "가")],
    ] {
        let err = e.apply(&cmds, 0).expect_err("잠긴 문단");
        assert_eq!(err.code, ErrorCode::PartLocked, "{cmds:?}");
        assert_eq!(e.revision(), 0, "{cmds:?}: 문서는 그대로");
    }
    assert_eq!(e.compose(&pos(1, 0), "가").unwrap_err().code, ErrorCode::PartLocked);
    e.apply(&[insert(pos(0, 0), "앞"), insert(pos(2, 0), "뒤")], 0).unwrap();
    let (snap, out, report) = save(&mut e);
    verify_ok(&snap, &out);
    assert_eq!(report.rewritten, 2);
    let (ou, xu) = (units(&o, 0), units(&out, 0));
    assert_eq!(xu[1], ou[1], "잠긴 단위는 O 그대로");
    assert!(xu[1].contains("charStyleIDRef"));
    assert!(xu[0].contains("앞") && xu[2].contains("뒤"));
}
