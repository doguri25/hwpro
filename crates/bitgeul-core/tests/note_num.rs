//! 두 번째 바퀴 N6 ②: 각주 번호 심기(`preserve/note_num.rs`)와 그 독립 검사(`verify_units`).
//! `cargo test -p bitgeul-core --all-features --test note_num`
//!
//! 각주를 넣거나 지운 구역에서만, 손대지 않은 단위의 각주 번호 칸만 달라진다. 그 밖의 바이트가 달라지거나 번호가 틀리거나 각주를
//! 넣지 않았는데 번호가 달라진 저장본은 거절해야 한다. 망가뜨린 저장본은 병합본의 구역 0을 손으로 고쳐 만든다.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};
use std::ops::Range;

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, unit_slices, TAG_CTRL_HEADER, TAG_PARA_TEXT};
use bitgeul_core::preserve::{merge, verify_units, MergeReport, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{edit_fixture, lock_paras, EditFixture};
use rhwp::model::control::{AutoNumberType, Control, NewNumber};
use rhwp::model::footnote::{FootnoteNumbering, FootnoteShape};
use rhwp::DocumentCore;

const FORMATS: [bool; 2] = [false, true];

// ---- 시험 문서 ----

fn note(core: &mut DocumentCore, s: usize, p: usize, at: usize, text: &str) {
    core.insert_footnote_native(s, p, at).expect("각주 넣기");
    let is_note = |c: &Control| matches!(c, Control::Footnote(_));
    let c = core.document().sections[s].paragraphs[p].controls.iter().position(is_note).expect("각주");
    core.insert_text_in_footnote_native(s, p, c, 0, 2, text).expect("글");
}

fn export(mut core: DocumentCore, hwpx: bool) -> Vec<u8> {
    core.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn core(kind: EditFixture) -> DocumentCore {
    DocumentCore::from_bytes(&edit_fixture(kind)).expect("열기")
}

/// 문단 2·4·6에 각주, 문단 7에 미주가 있다.
fn made(hwpx: bool) -> Vec<u8> {
    let mut d = core(EditFixture::Plain { pages: 2 });
    for p in [2, 4, 6] {
        note(&mut d, 0, p, 2, "각주 글");
    }
    d.insert_endnote_native(0, 7, 2).expect("미주 넣기");
    export(d, hwpx)
}

/// 구역 `s`의 각주 모양과 각주 번호를 바꾼다.
fn numbered(d: &mut DocumentCore, s: usize, how: FootnoteNumbering, numbers: impl IntoIterator<Item = u16>) {
    let set = |x: &mut FootnoteShape| {
        x.numbering = how;
        x.attr = x.encode_attr();
    };
    let mut numbers = numbers.into_iter();
    let sec = &mut d.document_mut().sections[s];
    set(&mut sec.section_def.footnote_shape);
    for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
        match c {
            Control::SectionDef(d) => set(&mut d.footnote_shape),
            Control::Footnote(f) => {
                f.number = numbers.next().expect("번호");
                for c in f.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                    if let Control::AutoNumber(a) = c {
                        (a.number, a.assigned_number) = (f.number, f.number);
                    }
                }
            }
            _ => {}
        }
    }
}

// ---- 저장본 다루기 ----

/// 구역 `k`의 본문: hwp는 풀린 레코드, hwpx는 XML.
fn section(file: &[u8], k: usize) -> Vec<u8> {
    if file.starts_with(b"PK") {
        let p = section_paths(file).expect("구역 경로").remove(k);
        let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
        let mut x = Vec::new();
        z.by_name(p.trim_start_matches('/')).expect("구역").read_to_end(&mut x).expect("읽기");
        return x;
    }
    let s = cfb_streams(file).expect("CFB");
    let comp = compressed(&s).expect("압축");
    plain(&s, &format!("/BodyText/Section{k}"), comp).expect("구역")
}

/// 구역 0을 `body`로 바꾼 파일.
fn with_section(file: &[u8], body: &[u8]) -> Vec<u8> {
    if !file.starts_with(b"PK") {
        let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축");
        let data = if comp { deflate(body) } else { body.to_vec() };
        let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB");
        c.create_stream("/BodyText/Section0").expect("구역").write_all(&data).expect("쓰기");
        c.flush().expect("쓰기");
        return c.into_inner().into_inner();
    }
    let p = section_paths(file).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(file)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).unwrap().name().unwrap().into_owned();
        if name == p.trim_start_matches('/') {
            w.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        } else {
            w.raw_copy_file(z.by_index_raw(i).unwrap()).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

/// 번호 칸의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// 각주의 번호.
    Note,
    /// 각주 글 안 번호 필드.
    Field,
    /// 미주의 번호와 그 안 번호 필드.
    End,
}

/// 구역(이나 단위) 바이트의 번호 칸들: (종류, 값의 자리, 값).
fn slots(b: &[u8]) -> Vec<(Slot, Range<usize>, u32)> {
    let mut out = Vec::new();
    if b.first() != Some(&b'<') {
        for r in parse_recs(b).expect("레코드").iter().filter(|r| r.tag == TAG_CTRL_HEADER) {
            let x = &b[r.body..r.end];
            let kind = match (&x[..4], x.get(4).map(|k| k & 15)) {
                (b"  nf", _) => Slot::Note,
                (b"  ne", _) | (b"onta", Some(2)) => Slot::End,
                (b"onta", Some(1)) => Slot::Field,
                _ => continue,
            };
            let at = r.body + if x.starts_with(b"onta") { 8 } else { 4 };
            out.push((kind, at..at + 2, u32::from(b[at]) | u32::from(b[at + 1]) << 8));
        }
        return out;
    }
    let x = std::str::from_utf8(b).expect("UTF-8");
    for (i, _) in x.match_indices("<hp:") {
        let tag = &x[i..i + x[i..].find('>').expect("태그 끝")];
        let (kind, key) = match tag {
            t if t.starts_with("<hp:footNote ") => (Slot::Note, " number=\""),
            t if t.starts_with("<hp:endNote ") => (Slot::End, " number=\""),
            t if t.starts_with("<hp:autoNum ") && t.contains("\"FOOTNOTE\"") => (Slot::Field, " num=\""),
            t if t.starts_with("<hp:autoNum ") && t.contains("\"ENDNOTE\"") => (Slot::End, " num=\""),
            _ => continue,
        };
        let at = i + tag.find(key).expect("번호") + key.len();
        let end = at + x[at..].find('"').expect("값 끝");
        out.push((kind, at..end, x[at..end].parse().expect("수")));
    }
    out
}

/// `kind`의 `k`째 칸에 `v`를 적은 것.
fn write_slot(b: &[u8], kind: Slot, k: usize, v: u16) -> Vec<u8> {
    let at = slots(b).into_iter().filter(|s| s.0 == kind).nth(k).expect("칸").1;
    let value = if b.first() == Some(&b'<') { v.to_string().into_bytes() } else { v.to_le_bytes().to_vec() };
    [&b[..at.start], &value, &b[at.end..]].concat()
}

/// 각주의 번호들(안의 번호가 같은지도 본다).
fn file_numbers(file: &[u8], k: usize) -> Vec<u32> {
    let s = slots(&section(file, k));
    let of = |kind| s.iter().filter(|x| x.0 == kind).map(|x| x.2).collect::<Vec<_>>();
    assert_eq!(of(Slot::Note), of(Slot::Field), "안의 번호");
    of(Slot::Note)
}

/// 최상위 문단마다의 바이트.
fn paragraphs(sec: &[u8]) -> Vec<Vec<u8>> {
    if sec.first() != Some(&b'<') {
        return unit_slices(sec).expect("단위").into_iter().map(<[u8]>::to_vec).collect();
    }
    let x = std::str::from_utf8(sec).expect("UTF-8");
    let pfx = section_prefix(x).expect("접두어");
    top_units(x, &pfx).expect("단위").into_iter().map(|r| x[r].as_bytes().to_vec()).collect()
}

/// 번호 칸을 모두 0으로 적은 것.
fn blank(b: &[u8]) -> Vec<u8> {
    slots(b).into_iter().rev().filter(|s| s.0 != Slot::End).fold(b.to_vec(), |b, (_, at, _)| {
        let zero: &[u8] = if b.first() == Some(&b'<') { b"0" } else { &[0, 0] };
        [&b[..at.start], zero, &b[at.end..]].concat()
    })
}

// ---- 도우미 ----

fn body(section: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section, para, offset, cell: vec![] }
}

fn make(section: u32, para: u32) -> EditCmd {
    EditCmd::MakeNote { at: body(section, para, 1), after: None }
}

fn merged(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>, MergeReport) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    (snap, out, report)
}

fn check(snap: &SaveSnapshot, out: &[u8]) -> Result<(), VerifyFailure> {
    verify_units(&snap.base, out, &snap.r1, &snap.journal)
}

/// 고치고 저장한다. 두 검사(단위 검사와 검증)를 다 지난 저장본.
fn saved(o: &[u8], cmd: EditCmd) -> (Vec<u8>, MergeReport) {
    let mut e = DocEngine::open(o).expect("열기");
    e.apply(&[cmd], 0).expect("편집");
    let (snap, out, report) = merged(&mut e);
    snap.check(&out).expect("검증");
    // 다시 열어도 화면이 같다.
    let screen = |c: &DocumentCore| (0..c.page_count()).map(|p| c.render_page_svg_native(p).expect("그리기")).collect::<Vec<_>>();
    let back = DocEngine::open(&out).expect("다시 열기");
    assert_eq!(screen(back.core_for_test()), screen(e.core_for_test()), "저장본의 그림");
    e.undo(0).expect("되돌리기");
    assert_eq!(merged(&mut e).1, o, "되돌리면 처음 바이트");
    (out, report)
}

// ---- 심기 ----

#[test]
fn only_the_numbers_of_later_paragraphs_change() {
    for hwpx in FORMATS {
        // 뒤 문단들은 통째로 잠겨 있어도 된다.
        for o in [made(hwpx), lock_paras(made(hwpx), hwpx, |i| i == 4 || i == 6)] {
            let (out, report) = saved(&o, make(0, 1));
            assert_eq!(file_numbers(&out, 0), [1, 2, 3, 4], "hwpx={hwpx}");
            let (was, now) = (paragraphs(&section(&o, 0)), paragraphs(&section(&out, 0)));
            assert_eq!(was.len(), now.len());
            for (i, (a, b)) in was.iter().zip(&now).enumerate() {
                if i != 1 {
                    assert_eq!(blank(a), blank(b), "hwpx={hwpx} 문단 {i}: 번호 말고는 그대로");
                    assert_eq!(a == b, ![2, 4, 6].contains(&i), "hwpx={hwpx} 문단 {i}");
                }
            }
            assert_eq!((report.renumbered, report.rewritten), (3, 1), "hwpx={hwpx}");
        }
    }
}

#[test]
fn a_dropped_note_pulls_the_numbers_back() {
    for hwpx in FORMATS {
        let o = made(hwpx);
        let e = DocEngine::open(&o).expect("열기");
        let is_note = |c: &Control| matches!(c, Control::Footnote(_));
        let control = e.core_for_test().document().sections[0].paragraphs[2].controls.iter().position(is_note).unwrap() as u32;
        let (out, report) = saved(&o, EditCmd::DropNote { at: body(0, 2, 2), control: Some(control) });
        assert_eq!(file_numbers(&out, 0), [1, 2], "hwpx={hwpx}");
        assert_eq!((report.renumbered, report.rewritten), (2, 1), "hwpx={hwpx}");
    }
}

#[test]
fn nine_becomes_ten_without_moving_lines() {
    for hwpx in FORMATS {
        let mut d = core(EditFixture::Plain { pages: 2 });
        for p in 2..12 {
            note(&mut d, 0, p, 2, "각주 글");
        }
        let o = export(d, hwpx);
        let (out, report) = saved(&o, make(0, 1));
        assert_eq!(file_numbers(&out, 0), (1..=11).collect::<Vec<_>>(), "hwpx={hwpx}");
        assert_eq!(report.renumbered, 10);
        for (i, (a, b)) in paragraphs(&section(&o, 0)).iter().zip(&paragraphs(&section(&out, 0))).enumerate() {
            assert!(i == 1 || blank(a) == blank(b), "hwpx={hwpx} 문단 {i}: 줄 배치도 그대로");
        }
    }
}

#[test]
fn numbers_go_on_into_the_next_section() {
    for hwpx in FORMATS {
        let two = |how, second: [u16; 2]| {
            let mut d = core(EditFixture::TwoSections);
            for (s, p) in [(0, 1), (1, 0), (1, 1)] {
                note(&mut d, s, p, 2, "각주 글");
            }
            numbered(&mut d, 1, how, second);
            export(d, hwpx)
        };
        // 이어 세는 구역은 함께 밀린다.
        let (out, report) = saved(&two(FootnoteNumbering::Continue, [2, 3]), make(0, 0));
        assert_eq!((file_numbers(&out, 0), file_numbers(&out, 1)), (vec![1, 2], vec![3, 4]), "hwpx={hwpx}");
        assert_eq!(report.renumbered, 3, "hwpx={hwpx}");
        // 구역마다 새로 세면 뒤 구역은 바이트까지 그대로다.
        let o = two(FootnoteNumbering::RestartSection, [1, 2]);
        let (out, _) = saved(&o, make(0, 0));
        assert_eq!((file_numbers(&out, 0), file_numbers(&out, 1)), (vec![1, 2], vec![1, 2]), "hwpx={hwpx}");
        assert_eq!(section(&out, 1), section(&o, 1), "hwpx={hwpx}");
        // 뒤 구역에 넣으면 앞 구역은 그대로다.
        let o = two(FootnoteNumbering::Continue, [2, 3]);
        let (out, _) = saved(&o, make(1, 1));
        assert_eq!(file_numbers(&out, 1), [2, 3, 4], "hwpx={hwpx}");
        assert_eq!(section(&out, 0), section(&o, 0), "hwpx={hwpx}");
    }
}

#[test]
fn numbers_start_again_on_every_page() {
    for hwpx in FORMATS {
        let mut d = core(EditFixture::Plain { pages: 2 });
        for p in [2, 4, 12, 14] {
            note(&mut d, 0, p, 2, "각주 글");
        }
        numbered(&mut d, 0, FootnoteNumbering::RestartPage, [1, 2, 1, 2]);
        let o = export(d, hwpx);
        let (out, _) = saved(&o, make(0, 1));
        assert_eq!(file_numbers(&out, 0), [1, 2, 3, 1, 2], "hwpx={hwpx}: 첫 쪽");
        let (out, _) = saved(&o, make(0, 13));
        assert_eq!(file_numbers(&out, 0), [1, 2, 1, 2, 3], "hwpx={hwpx}: 둘째 쪽");
    }
}

#[test]
fn a_new_number_control_starts_the_count_again() {
    for hwpx in FORMATS {
        let mut d = core(EditFixture::Plain { pages: 1 });
        // 각주 앞에 새 번호 7을 둔다: 각주를 단 자리의 컨트롤을 바꿔치기한다.
        d.insert_footnote_native(0, 3, 2).expect("자리");
        let p = &mut d.document_mut().sections[0].paragraphs[3];
        let c = p.controls.iter().position(|c| matches!(c, Control::Footnote(_))).unwrap();
        p.controls[c] = Control::NewNumber(NewNumber { number_type: AutoNumberType::Footnote, number: 7 });
        p.control_mask = (p.control_mask & !(1 << 0x11)) | 1 << 0x15;
        for p in [2, 4, 5] {
            note(&mut d, 0, p, 2, "각주 글");
        }
        numbered(&mut d, 0, FootnoteNumbering::Continue, [1, 7, 8]);
        let o = export(d, hwpx);
        let (out, _) = saved(&o, make(0, 1));
        assert_eq!(file_numbers(&out, 0), [1, 2, 7, 8], "hwpx={hwpx}: 새 번호 앞");
        let (out, _) = saved(&o, make(0, 4));
        assert_eq!(file_numbers(&out, 0), [1, 7, 8, 9], "hwpx={hwpx}: 새 번호 뒤");
    }
}

// ---- 거절 ----

/// 망가뜨린 저장본은 모두 단위 검사가 거절한다.
#[test]
fn a_spoiled_file_is_refused() {
    let outside = |r| matches!(r, Err(VerifyFailure::Outside { section: 0, .. }));
    for hwpx in FORMATS {
        let what = format!("hwpx={hwpx}");
        let o = made(hwpx);
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[make(0, 1)], 0).expect("넣기");
        let (snap, out, _) = merged(&mut e);
        assert_eq!(check(&snap, &out), Ok(()), "{what}: 망가뜨리지 않은 것");
        let sec = section(&out, 0);
        assert_eq!(check(&snap, &with_section(&out, &sec)), Ok(()), "{what}: 다시 싼 것");
        let spoiled = |b: Vec<u8>| check(&snap, &with_section(&out, &b));

        // 다른 바이트: 손대지 않은 문단의 글자 하나.
        let mut other = sec.clone();
        if hwpx {
            let at = String::from_utf8(sec.clone()).unwrap().rfind("시험").expect("글");
            other.splice(at..at + "시".len(), "사".bytes());
        } else {
            let text = parse_recs(&sec).unwrap().into_iter().filter(|r| r.tag == TAG_PARA_TEXT).nth(18).expect("글");
            other[text.body] ^= 1;
        }
        assert!(outside(spoiled(other)), "{what}: 다른 바이트");
        // 번호 하나만 틀리게.
        for k in 0..4 {
            assert!(outside(spoiled(write_slot(&sec, Slot::Note, k, 9))), "{what}: {k}째 각주의 번호");
            assert!(outside(spoiled(write_slot(&sec, Slot::Field, k, 9))), "{what}: {k}째 안의 번호");
        }
        // 번호를 원본대로 둔 것(심지 않은 것).
        let stale = (1..4).fold(sec.clone(), |b, k| write_slot(&write_slot(&b, Slot::Note, k, k as u16), Slot::Field, k, k as u16));
        assert!(outside(spoiled(stale)), "{what}: 심지 않음");
        // 미주의 번호.
        for k in 0..2 {
            assert!(outside(spoiled(write_slot(&sec, Slot::End, k, 2))), "{what}: 미주 {k}");
        }

        // 각주를 넣지 않았는데 번호가 달라진 것.
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[EditCmd::InsertText { at: body(0, 1, 1), text: "가".into() }], 0).expect("글");
        let (snap, out, report) = merged(&mut e);
        assert_eq!((check(&snap, &out), report.renumbered), (Ok(()), 0), "{what}");
        let moved = (0..3).fold(section(&out, 0), |b, k| write_slot(&write_slot(&b, Slot::Note, k, k as u16 + 2), Slot::Field, k, k as u16 + 2));
        assert!(outside(check(&snap, &with_section(&out, &moved))), "{what}: 넣지 않음");
        // 넣었다가 되돌린 것도 넣지 않은 것이다.
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[make(0, 1)], 0).expect("넣기");
        let (_, numbered, _) = merged(&mut e);
        e.undo(0).expect("되돌리기");
        let (snap, out, _) = merged(&mut e);
        assert_eq!(out, o, "{what}: 되돌림");
        assert!(check(&snap, &numbered).is_err(), "{what}: 되돌린 뒤 넣은 저장본");
    }
}
