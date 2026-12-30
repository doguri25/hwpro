//! 다른 형식으로 저장하며 말없이 잃지 않는 것: 첨자, 링크와 책갈피, 쪽 번호의 시작과 첫 쪽 감추기, 문서 정보.
//! `cargo test -p bitgeul-core --all-features --test convert_keeps`

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::CoreConfig;
use bitgeul_core::convert::{convert_to, Converted};
use bitgeul_core::markdown::SourceMap;
use bitgeul_core::protocol::{ConvertNote, DocFormat, DocStatus, EditCmd, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit as t;
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::{Control, FieldType};
use rhwp::model::hyperlink::{command_bookmark, command_uri};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;
use tempfile::TempDir;

/// 문단마다 글을 넣고 `f`로 더 고친 문서.
fn doc(hwpx: bool, paras: &[&str], f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut d = DocumentCore::new_empty();
    d.create_blank_document_native().unwrap();
    for (i, text) in paras.iter().enumerate() {
        if i > 0 {
            d.split_paragraph_native(0, i - 1, paras[i - 1].chars().count(), None).unwrap();
        }
        d.insert_text_native(0, i, 0, text).unwrap();
    }
    f(&mut d);
    if hwpx { d.export_hwpx_native() } else { d.export_hwp_native() }.unwrap()
}

fn made(bytes: &[u8], to: DocFormat) -> Converted {
    convert_to(bytes, to).unwrap_or_else(|e| panic!("{to:?}: {e:?}"))
}

fn core(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("열기")
}

fn md(bytes: &[u8]) -> (String, Vec<String>) {
    let c = made(bytes, DocFormat::Markdown);
    (String::from_utf8(c.bytes).unwrap(), said(&c.notes))
}

/// 알림을 화면에 가는 글 그대로. 마크다운에서 늘 빠지는 둘은 뺀다.
fn said(notes: &[ConvertNote]) -> Vec<String> {
    let always = [r#"{"kind":"dropped","what":"font"}"#, r#"{"kind":"dropped","what":"page"}"#];
    notes.iter().map(|n| serde_json::to_string(n).unwrap()).filter(|s| !always.contains(&s.as_str())).collect()
}

fn note(kind: &str, what: &str, count: u32) -> String {
    format!(r#"{{"kind":"{kind}","what":"{what}","count":{count}}}"#)
}

fn entry(file: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

struct Env {
    m: DocManager,
    dir: TempDir,
    _data: TempDir,
}

fn env() -> Env {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, _data: data }
}

impl Env {
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    }

    /// hwpx로 바꾼 것과 알림.
    fn hwpx(&self, id: &str) -> (Vec<u8>, Vec<String>) {
        let r = self.m.convert(id, None).unwrap();
        let path = self.dir.path().join(format!("나간 것 {}.hwpx", r.ticket));
        self.m.save_converted(id, r.ticket, &path).unwrap();
        (std::fs::read(path).unwrap(), said(&r.notes))
    }
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

// ───────── 첨자 ─────────

const UP: &str = r#"{"superscript":true}"#;
const DOWN: &str = r#"{"subscript":true}"#;

/// 작은 글자를 보통 글자로 되돌린다. 바꾼 것이 첨자뿐인지 볼 때만 쓴다.
fn unraised(s: &str) -> String {
    let all = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁱⁿ₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₒₓₕₖₗₘₙₚₛₜ".chars().zip("0123456789+-=()in0123456789+-=()aeoxhklmnpst".chars());
    let all: std::collections::HashMap<char, char> = all.collect();
    s.chars().map(|c| all.get(&c).copied().unwrap_or(c)).collect()
}

fn texts(md: &str) -> Vec<String> {
    SourceMap::parse(md.as_bytes()).unwrap().blocks().into_iter().map(|b| b.text).collect()
}

/// 10⁵m²이 105m2가 되지 않는다. 첨자 말고는 한 글자도 달라지지 않고, 그 문단은 앱에서 고칠 수 있다.
#[test]
fn small_letters_stay_small_in_markdown() {
    let line = "면적은 105m2 이고 CO2 10-3 입니다";
    for hwpx in [false, true] {
        let b = doc(hwpx, &[line, "굵은 x2 끝"], |d| {
            for (p, a, b, look) in [(0, 6, 7, UP), (0, 8, 9, UP), (0, 15, 16, DOWN), (0, 19, 21, UP), (1, 4, 5, UP), (1, 3, 5, r#"{"bold":true}"#)] {
                d.apply_char_format_native(0, p, a, b, look).unwrap();
            }
        });
        let (out, notes) = md(&b);
        assert_eq!(texts(&out), ["면적은 10⁵m² 이고 CO₂ 10⁻³ 입니다", "굵은 x² 끝"], "{out}");
        assert_eq!(unraised(&texts(&out)[0]), line);
        assert_eq!(notes, [""; 0], "{out}");
        let e = env();
        let id = e.open(&e.put("글.md", out.as_bytes()));
        e.m.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "새 ".into() }]).unwrap();
        // odt에는 첨자가 있다.
        let odt = made(&b, DocFormat::Odt);
        assert!(entry(&odt.bytes, "content.xml").contains("super 58%") && odt.notes.is_empty(), "{:?}", odt.notes);
    }
}

/// 작은 글자가 없는 것이 섞이면 그 자리를 통째로 두고 센다. 여러 모양으로 나뉘어도 이어졌으면 한 곳이다.
#[test]
fn letters_without_a_small_form_are_told() {
    let b = doc(true, &["배출1) 원단위주2) 끝", "표"], |d| {
        d.apply_char_format_native(0, 0, 2, 4, UP).unwrap();
        d.apply_char_format_native(0, 0, 8, 11, UP).unwrap();
        d.apply_char_format_native(0, 0, 9, 10, r#"{"bold":true}"#).unwrap();
        d.create_table_native(0, 1, 0, 2, 2).unwrap();
        for (i, s) in ["m3", "나", "가a", "10"].iter().enumerate() {
            d.insert_text_in_cell_by_path(0, 1, &[(0, i, 0)], 0, s).unwrap();
        }
        d.apply_char_format_in_cell_by_path(0, 1, &[(0, 0, 0)], 1, 2, UP).unwrap();
        d.apply_char_format_in_cell_by_path(0, 1, &[(0, 2, 0)], 0, 1, DOWN).unwrap();
    });
    let (out, notes) = md(&b);
    assert_eq!(unraised(&texts(&out)[0]), "배출1) 원단위주2) 끝");
    assert!(texts(&out)[0].starts_with("배출¹⁾ 원단위주2) 끝"), "{out}");
    assert!(out.contains("m³"), "{out}");
    assert!(notes.contains(&note("flat", "raised", 2)), "{notes:?}");
}

/// 코드 글꼴의 문단과 각주의 첨자도 같다.
#[test]
fn small_letters_in_code_and_notes() {
    let b = doc(true, &["x2 = 4", "각주가 있는 문단"], |d| {
        d.insert_footnote_native(0, 1, 3).unwrap();
        d.insert_text_in_footnote_native(0, 1, 0, 0, 2, "단위 m2").unwrap();
        let info = &mut d.document_mut().doc_info;
        let mut mono = info.char_shapes[0].clone();
        mono.raw_data = None;
        for (lang, faces) in info.font_faces.iter_mut().enumerate() {
            faces.push(rhwp::model::style::Font { name: "Consolas".into(), ..Default::default() });
            mono.font_ids[lang] = (faces.len() - 1) as u16;
        }
        let up = rhwp::model::style::CharShape { superscript: true, ..mono.clone() };
        let plain_up = rhwp::model::style::CharShape { superscript: true, raw_data: None, ..info.char_shapes[0].clone() };
        info.char_shapes.extend([mono, up, plain_up]);
        let n = info.char_shapes.len() as u32;
        let paras = &mut d.document_mut().sections[0].paragraphs;
        let run = |start_pos, char_shape_id| rhwp::model::paragraph::CharShapeRef { start_pos, char_shape_id };
        // 문단 0의 글은 구역과 단 정의(여덟 칸씩) 뒤에 있다.
        paras[0].char_shapes = vec![run(0, n - 3), run(17, n - 2), run(18, n - 3)];
        for c in &mut paras[1].controls {
            if let rhwp::model::control::Control::Footnote(f) = c {
                let p = &mut f.paragraphs[0];
                let at = p.char_offsets[p.text.chars().count() - 1];
                p.char_shapes.push(run(at, n - 1));
            }
        }
    });
    let (out, notes) = md(&b);
    assert!(out.contains("```\nx² = 4\n```"), "{out}");
    assert!(out.contains("단위 m²"), "{out}");
    assert_eq!(notes, [""; 0]);
}
