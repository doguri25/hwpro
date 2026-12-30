//! 다른 형식으로 저장하며 말없이 잃지 않는 것: 첨자, 링크와 책갈피, 쪽 번호의 시작과 첫 쪽 감추기, 문서 정보, 자른 그림.
//! `cargo test -p bitgeul-core --all-features --test convert_keeps`

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::CoreConfig;
use bitgeul_core::convert::{convert_to, Converted};
use bitgeul_core::markdown::SourceMap;
use bitgeul_core::protocol::{CellStep, ConvertNote, DocFormat, DocStatus, EditCmd, PicCrop, PicFlip, Placement, TableRef, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit as t;
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::document_core::queries::document_info::DocumentSummary;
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

// ───────── odt의 링크와 책갈피 ─────────

/// 본문과 칸의 문단마다 링크의 (글, 주소). 책갈피로 가는 링크의 주소는 `#이름`이다.
fn links(d: &DocumentCore) -> Vec<(String, String)> {
    fn each(paras: &[Paragraph], out: &mut Vec<(String, String)>) {
        for p in paras {
            let text: Vec<char> = p.text.chars().collect();
            for r in &p.field_ranges {
                if let Some(Control::Field(f)) = p.controls.get(r.control_idx).filter(|c| matches!(c, Control::Field(f) if f.field_type == FieldType::Hyperlink)) {
                    let to = command_bookmark(&f.command).map_or_else(|| command_uri(&f.command), |n| format!("#{n}"));
                    out.push((text[r.start_char_idx..r.end_char_idx].iter().collect(), to));
                }
            }
            for c in &p.controls {
                if let Control::Table(t) = c {
                    t.cells.iter().for_each(|c| each(&c.paragraphs, out));
                }
            }
        }
    }
    let mut out = Vec::new();
    d.document().sections.iter().for_each(|s| each(&s.paragraphs, &mut out));
    out
}

/// 책갈피마다 (이름, 그 문단의 글).
fn marks(d: &DocumentCore) -> Vec<(String, String)> {
    let all = d.document().sections.iter().flat_map(|s| &s.paragraphs);
    all.flat_map(|p| p.controls.iter().filter_map(|c| if let Control::Bookmark(b) = c { Some((b.name.clone(), p.text.clone())) } else { None })).collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn link(to: &str, text: &str) -> String {
    format!(r#"<text:a xlink:type="simple" xlink:href="{to}">{text}</text:a>"#)
}

fn odt(body: &str) -> Vec<u8> {
    t::make_odt_with_content(&t::odt_content_xml(body))
}

/// odt의 웹 링크와 메일 링크는 hwpx의 진짜 링크가 된다. 목록과 표 칸의 것도, 앞뒤 빈칸과 다른 태그가 섞인 것도 글자까지 그 자리다.
#[test]
fn odt_links_become_real_links() {
    let e = env();
    let web = link("https://example.com/a?b=1&amp;c=2", "누리<text:span>집</text:span>");
    let body = format!(
        "<text:p>먼저 {web}과 {} 봅니다.</text:p><text:p>아무것도 없는 문단</text:p>\
         <text:list><text:list-item><text:p>하나</text:p></text:list-item><text:list-item><text:p>둘 {}</text:p></text:list-item></text:list>\
         <table:table><table:table-column/><table:table-row><table:table-cell><text:p>칸</text:p><text:p>칸의 {} 끝</text:p></table:table-cell></table:table-row></table:table>",
        link("mailto:a@example.com", " 메일<text:s/>주소 "),
        link("http://example.com/둘", "목록 링크"),
        link("https://example.com/cell", "링크"),
    );
    let id = e.open(&e.put("링크.odt", &odt(&body)));
    let want = pairs(&[("누리집", "https://example.com/a?b=1&c=2"), ("메일 주소", "mailto:a@example.com"), ("목록 링크", "http://example.com/둘"), ("링크", "https://example.com/cell")]);
    let (b, notes) = e.hwpx(&id);
    assert_eq!(links(&core(&b)), want);
    assert_eq!(notes, [""; 0]);
    // 앞에 문단을 더하고 다른 문단을 고쳐도 제자리에 있다.
    let last = TextPos { section: 0, para: 1, offset: 3, cell: vec![] };
    e.m.edit(&id, vec![EditCmd::SplitParagraph { at: last }]).unwrap();
    e.m.edit(&id, vec![EditCmd::InsertText { at: pos(1, 0), text: "고친 ".into() }]).unwrap();
    let (b, notes) = e.hwpx(&id);
    assert_eq!(links(&core(&b)), want);
    assert_eq!(notes, [""; 0]);
}

/// 여는 규칙을 지나지 못한 주소(프로그램, 파일)는 링크로 잇지 않고 센다. 글이 없는 링크도 센다. 화면에 없는 각주 안의 것은 각주로 센다.
#[test]
fn odt_links_we_do_not_open_are_told() {
    let e = env();
    let body = format!(
        "<text:p>가 {} 나 {} 다 {} 라 {}{}</text:p><text:p>글<text:note text:id=\"a\" text:note-class=\"footnote\"><text:note-citation>1</text:note-citation><text:note-body><text:p>{}</text:p></text:note-body></text:note></text:p>",
        link("javascript:alert(1)", "하나"),
        link("../붙임.odt", "둘"),
        link("file:///etc/passwd", "셋"),
        link("https://example.com/", "넷"),
        link("https://example.com/", ""),
        link("https://example.com/", "각주 링크")
    );
    let (b, notes) = e.hwpx(&e.open(&e.put("링크.odt", &odt(&body))));
    assert_eq!(links(&core(&b)), pairs(&[("넷", "https://example.com/")]));
    assert_eq!(notes, [note("lost", "note", 1), note("flat", "link", 4)]);
}

/// 책갈피와 책갈피로 가는 링크. 없는 책갈피로 가는 것은 센다.
#[test]
fn odt_bookmarks_come_along() {
    let e = env();
    let body = format!(
        "<text:p>차례 {} {} {} {}</text:p><text:h text:outline-level=\"1\"><text:bookmark-start text:name=\"예산 안\"/>예산<text:bookmark-end text:name=\"예산 안\"/></text:h><text:p>가운데<text:bookmark text:name=\"곳\"/> 표시</text:p><text:p>겹침<text:bookmark text:name=\"곳\"/></text:p>",
        link("#예산 안", "예산으로"),
        link("#%EA%B3%B3", "곳으로"),
        link("#없는 것", "없는 곳"),
        link("#예산|outline", "개요로")
    );
    let (b, notes) = e.hwpx(&e.open(&e.put("책갈피.odt", &odt(&body))));
    let d = core(&b);
    assert_eq!(marks(&d), pairs(&[("예산 안", "예산"), ("곳", "가운데 표시")]));
    assert_eq!(links(&d), pairs(&[("예산으로", "#예산 안"), ("곳으로", "#곳")]));
    assert_eq!(notes, [note("lost", "bookmark", 1), note("flat", "link", 2)]);
    // 앱에서 열어도 그 자리로 간다.
    let id = e.open(&e.put("다시.hwpx", &b));
    assert_eq!(e.m.bookmarks(&id).unwrap().bookmarks.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["예산 안", "곳"]);
}

// ───────── 쪽 번호의 시작과 첫 쪽 ─────────

/// 구역마다 문단 셋. 둘째와 셋째 문단은 새 쪽에서 시작한다. 첫 구역에 머리말과 꼬리말과 쪽 번호(가운데 아래)가 있다.
fn pages(hwpx: bool, sections: usize, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    doc(hwpx, &["첫 쪽", "둘째 쪽", "셋째 쪽"].repeat(sections), |d| {
        for s in (1..sections).rev() {
            d.split_section_native(0, s * 3, 0).unwrap();
        }
        for s in 0..sections {
            for p in [1, 2] {
                d.document_mut().sections[s].paragraphs[p].column_type = rhwp::model::paragraph::ColumnBreakType::Page;
            }
            d.document_mut().sections[s].raw_stream = None;
            d.refresh_section_native(s).unwrap();
        }
        d.create_header_footer_native(0, true, 0).unwrap();
        d.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말 글").unwrap();
        d.create_header_footer_native(0, false, 0).unwrap();
        d.insert_text_in_header_footer_native(0, false, 0, 0, 0, "꼬리말 글").unwrap();
        d.set_page_number_position_native(0, 5, 0, true).unwrap();
        f(d);
    })
}

struct Sheets {
    content: String,
    styles: String,
    notes: Vec<String>,
}

fn sheets(bytes: &[u8]) -> Sheets {
    let c = made(bytes, DocFormat::Odt);
    if let Ok(dir) = std::env::var("BITGEUL_ODT_OUT") {
        let n = std::fs::read_dir(&dir).unwrap().count();
        std::fs::write(Path::new(&dir).join(format!("{n:02}.odt")), &c.bytes).unwrap();
    }
    Sheets { content: entry(&c.bytes, "content.xml"), styles: entry(&c.bytes, "styles.xml"), notes: said(&c.notes) }
}

impl Sheets {
    /// 마스터 쪽 하나의 글.
    fn master(&self, name: &str) -> &str {
        let from = self.styles.find(&format!("<style:master-page style:name=\"{name}\"")).unwrap_or_else(|| panic!("{name}: {}", self.styles));
        &self.styles[from..from + self.styles[from..].find("</style:master-page>").unwrap()]
    }

    /// 쪽 모양을 정하는 문단마다 (마스터, 시작 번호).
    fn starts(&self) -> Vec<(String, Option<String>)> {
        let of = |s: &str, name: &str| s.split_once(&format!("{name}=\"")).map(|x| x.1.split('"').next().unwrap().to_owned());
        self.content.split("<style:style ").filter_map(|s| Some((of(s, "style:master-page-name")?, of(s, "style:page-number")))).collect()
    }
}

/// 새 번호로 시작, 구역의 시작 번호, 이어지는 구역. 번호가 이어지면 적지 않는다.
#[test]
fn page_numbers_start_where_they_did() {
    for hwpx in [false, true] {
        let s = sheets(&pages(hwpx, 1, |_| {}));
        assert_eq!((s.starts(), s.notes), (vec![("Standard".into(), None)], vec![]));
        let s = sheets(&pages(hwpx, 1, |d| drop(d.insert_new_number_native(0, 0, 0, 7).unwrap())));
        assert_eq!((s.starts(), s.notes), (vec![("Standard".into(), Some("7".into()))], vec![]));
        let s = sheets(&pages(hwpx, 2, |d| {
            let def = |d: &mut DocumentCore, s: usize, n: u16| {
                let sec = &mut d.document_mut().sections[s];
                sec.raw_stream = None;
                sec.section_def.page_num = n;
                for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                    if let Control::SectionDef(x) = c {
                        x.page_num = n;
                    }
                }
            };
            def(d, 1, 21);
        }));
        assert_eq!((s.starts(), s.notes), (vec![("Standard".into(), None), ("Section2".into(), Some("21".into()))], vec![]));
        let s = sheets(&pages(hwpx, 2, |_| {}));
        assert_eq!((s.starts(), s.notes), (vec![("Standard".into(), None), ("Section2".into(), None)], vec![]));
    }
}

/// 구역 첫 쪽의 머리말, 꼬리말, 쪽 번호 감추기는 첫 쪽만의 마스터가 된다. 감추지 않은 것은 남는다.
#[test]
fn the_first_page_hides_what_it_hid() {
    for hwpx in [false, true] {
        for (hide, want) in [((true, false, false), [false, true, true]), ((false, true, false), [true, false, true]), ((true, true, true), [false; 3]), ((false, false, true), [true, true, false])] {
            let s = sheets(&pages(hwpx, 1, |d| drop(d.set_page_hide_native(0, 0, hide.0, hide.1, false, false, false, hide.2).unwrap())));
            assert_eq!((s.starts(), &s.notes), (vec![("First1".into(), None)], &vec![]));
            let first = s.master("First1");
            assert_eq!([first.contains("머리말 글"), first.contains("꼬리말 글"), first.contains("text:page-number")], want, "{first}");
            assert!(first.contains("style:next-style-name=\"Standard\"") && first.contains("style:page-layout-name=\"Page1\""), "{first}");
            let rest = s.master("Standard");
            assert!(rest.contains("머리말 글") && rest.contains("꼬리말 글") && rest.contains("text:page-number"), "{rest}");
        }
        // 감추기와 시작 번호가 함께.
        let s = sheets(&pages(hwpx, 1, |d| {
            d.set_page_hide_native(0, 0, true, true, false, false, false, true).unwrap();
            d.insert_new_number_native(0, 0, 0, 5).unwrap();
        }));
        assert_eq!((s.starts(), s.notes), (vec![("First1".into(), Some("5".into()))], vec![]));
        // 구역 정의의 감추기.
        let s = sheets(&pages(hwpx, 1, |d| {
            let sec = &mut d.document_mut().sections[0];
            sec.raw_stream = None;
            sec.section_def.hide_header = true;
            sec.section_def.flags |= 1;
            for c in sec.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                if let Control::SectionDef(x) = c {
                    x.hide_header = true;
                    x.flags |= 1;
                }
            }
        }));
        assert_eq!(s.starts(), [("First1".into(), None)]);
        assert!(!s.master("First1").contains("머리말 글") && s.master("First1").contains("꼬리말 글"));
    }
}

/// 구역 가운데의 감추기와 새 번호는 적을 자리가 없어 센다. 마크다운에는 쪽이 없으므로 따로 말하지 않는다.
#[test]
fn page_marks_inside_a_section_are_told() {
    for hwpx in [false, true] {
        let b = pages(hwpx, 1, |d| {
            d.set_page_hide_native(0, 1, true, true, false, false, false, true).unwrap();
            d.insert_new_number_native(0, 2, 0, 31).unwrap();
        });
        let s = sheets(&b);
        assert_eq!((s.starts(), s.notes), (vec![("Standard".into(), None)], vec![note("lost", "pageMark", 2)]));
        assert!(!md(&b).1.iter().any(|n| n.contains("pageMark")));
    }
}

/// 머리말과 꼬리말과 쪽 번호는 다시 정하지 않은 다음 구역에도 이어진다.
#[test]
fn later_sections_keep_the_running_head() {
    for hwpx in [false, true] {
        let s = sheets(&pages(hwpx, 2, |_| {}));
        let m = s.master("Section2");
        assert!(m.contains("머리말 글") && m.contains("꼬리말 글") && m.contains("text:page-number"), "{m}");
    }
}

// ───────── 문서 안 링크 ─────────

/// 마크다운의 `#제목` 링크는 그 제목에 책갈피를 달아 잇는다. 없는 제목으로 가는 것만 센다.
#[test]
fn heading_links_find_their_bookmark() {
    let e = env();
    let text = "# 계획\n\n- [추진 배경](#추진-배경)\n- [둘째 개요](#개요-1) 와 [누리집](https://example.com/)\n- [없는 것](#없는-것)\n\n| 가 |\n| --- |\n| [칸에서](#추진-배경) |\n\n## 추진 배경\n\n글\n\n## 개요\n\n## 개요\n\n끝\n";
    let (b, notes) = e.hwpx(&e.open(&e.put("차례.md", text.as_bytes())));
    let d = core(&b);
    assert_eq!(marks(&d), pairs(&[("추진-배경", "추진 배경"), ("개요-1", "개요")]));
    assert_eq!(links(&d), pairs(&[("추진 배경", "#추진-배경"), ("둘째 개요", "#개요-1"), ("누리집", "https://example.com/"), ("칸에서", "#추진-배경")]));
    assert_eq!(notes, [note("flat", "link", 1)]);
    // 둘째 `개요`에 달렸다.
    let at = |name: &str| d.document().sections[0].paragraphs.iter().position(|p| p.controls.iter().any(|c| matches!(c, Control::Bookmark(b) if b.name == name))).unwrap();
    assert_eq!((at("추진-배경"), at("개요-1")), (5, 8));

    // hwp로 바꿔도, 다시 마크다운으로 바꿔도 이어진다.
    let hwp = made(&b, DocFormat::Hwp);
    assert_eq!((links(&core(&hwp.bytes)).len(), said(&hwp.notes)), (4, vec![]));
    let (back, notes) = md(&b);
    assert_eq!(back, text.replace("[없는 것](#없는-것)", "없는 것"));
    assert_eq!(notes, [""; 0]);
}

/// 화면에 링크로 보이지 않는 자리의 링크도 진짜 링크가 된다: 인용, 인용 안의 목록과 표와 제목, 참조식, 각주 정의, 그림이나 HTML이 섞인 문단과 칸.
#[test]
fn links_the_screen_does_not_show_go_along() {
    let e = env();
    let text = "> 자세한 것은 [가온 누리집](https://a.example/)을 보세요.\n>\n> - [목록](https://b.example/ \"제목\")\n>\n> | [표](https://c.example/) | 나 |\n> | --- | --- |\n> | 1 | [둘](https://d.example/) |\n>\n> # [인용 제목](https://e.example/)\n\n\
                1. 항목 [하나](https://f.example/)\n\n   > 안 인용 **[셋](https://g.example/)** 과 <mail@example.com>\n\n   | 가 | [나](https://h.example/) |\n   | --- | --- |\n   | 1 | 2 |\n\n\
                [참조][r]와 [r]\n\n[r]: https://ref.example/\n\n각주[^1] 글\n\n[^1]: 풀이 [각주 링크](https://i.example/)\n\n\
                <b>굵은</b> [뒤](https://j.example/) ![그림](없는.png) [끝](#본문)\n\n\
                | 가 | 나 |\n| --- | --- |\n| [보통](https://k.example/) | <b>굵</b> [칸](https://l.example/) |\n\n# 본문\n";
    let id = e.open(&e.put("인용.md", text.as_bytes()));
    let (b, notes) = e.hwpx(&id);
    let want = [
        ("가온 누리집", "https://a.example/"),
        ("목록", "https://b.example/"),
        ("표", "https://c.example/"),
        ("둘", "https://d.example/"),
        ("인용 제목", "https://e.example/"),
        ("하나", "https://f.example/"),
        ("셋", "https://g.example/"),
        ("mail@example.com", "mailto:mail@example.com"),
        ("나", "https://h.example/"),
        ("참조", "https://ref.example/"),
        ("r", "https://ref.example/"),
        ("각주 링크", "https://i.example/"),
        ("뒤", "https://j.example/"),
        ("끝", "#본문"),
        ("보통", "https://k.example/"),
        ("칸", "https://l.example/"),
    ];
    assert_eq!(links(&core(&b)), pairs(&want));
    assert_eq!(marks(&core(&b)), pairs(&[("본문", "본문")]));
    assert!(!notes.iter().any(|n| n.contains("link")), "{notes:?}");

    // 줄을 넣어 칸과 문단의 차례가 밀려도 제자리다.
    let at = (0..40).find(|p| e.m.edit(&id, vec![EditCmd::InsertText { at: TextPos { cell: vec![CellStep { control: 0, cell: 0, para: 0 }], ..pos(*p, 0) }, text: "새".into() }]).is_ok()).unwrap();
    e.m.edit(&id, vec![EditCmd::TableInsertRow { table: TableRef { section: 0, para: at, control: 0, cell: vec![] }, row: 0, below: true }]).unwrap();
    assert_eq!(links(&core(&e.hwpx(&id).0)), pairs(&want));
}

/// 걸 글이 없거나 여는 주소가 아닌 링크는 센다. 화면에 그림으로 보이는 문단의 링크가 그렇다.
#[test]
fn links_that_cannot_go_are_told() {
    let e = env();
    e.put("그림.png", &t::png_bytes(8, 8));
    let text = "[![그림](그림.png)](https://a.example/)\n\n> [파일](다른.md)과 [프로그램](javascript:a)과 [누리집](https://b.example/)\n\n> [없는 곳](#없는-곳)\n";
    let (b, notes) = e.hwpx(&e.open(&e.put("링크.md", text.as_bytes())));
    // 다른 파일로 가는 링크는 여느 문단의 것처럼 적힌 그대로 간다.
    assert_eq!(links(&core(&b)), pairs(&[("파일", "다른.md"), ("누리집", "https://b.example/")]));
    assert!(notes.contains(&note("flat", "link", 3)), "{notes:?}");
}

/// 세로줄이 많아 글로만 보이는 표의 링크도 제 글에 걸린다.
#[test]
fn links_of_a_table_shown_as_text() {
    let e = env();
    let row = |one: &str| format!("| {} |\n", vec![one; 70].join(" | "));
    let last = format!("| 가나 | [다라](https://a.example/) | <b>굵</b> [마](https://b.example/) |{}\n", " 바 |".repeat(67));
    let text = format!("> [여는 앱 없음](다른:주소)\n\n{}{}{last}\n끝\n", row("머리"), row("---"));
    let id = e.open(&e.put("넓은 표.md", text.as_bytes()));
    let (b, notes) = e.hwpx(&id);
    assert_eq!(links(&core(&b)), pairs(&[("다라", "https://a.example/"), ("마", "https://b.example/")]));
    assert!(notes.contains(&note("flat", "link", 1)), "{notes:?}");
}

/// 책갈피가 있는 문단의 링크도 간다: 본문, 제목, 표 칸. 그 문단의 링크가 그 책갈피로 가도 그렇다.
#[test]
fn a_bookmark_and_links_share_a_paragraph() {
    let e = env();
    let mark = |n: &str| format!("<text:bookmark text:name=\"{n}\"/>");
    let body = format!(
        "<text:p>{}첫 {} 글 {}</text:p><text:h text:outline-level=\"1\">제목 {}{}</text:h>\
         <table:table><table:table-column/><table:table-row><table:table-cell><text:p>칸 {}{}</text:p></table:table-cell></table:table-row></table:table>\
         <text:p>{}</text:p>",
        mark("가"),
        link("https://a.example/", "하나"),
        link("https://b.example/", "둘"),
        mark("나"),
        link("https://c.example/", "셋"),
        link("https://d.example/", &format!("넷{}다섯", mark("다"))),
        link("#다", "여기로"),
        link("#가", "처음으로"),
    );
    let (b, notes) = e.hwpx(&e.open(&e.put("책갈피.odt", &odt(&body))));
    let d = core(&b);
    let web = |c: &str| format!("https://{c}.example/");
    let want = [("하나", web("a")), ("둘", web("b")), ("셋", web("c")), ("넷다섯", web("d")), ("여기로", "#다".into()), ("처음으로", "#가".into())];
    assert_eq!(links(&d), want.map(|(a, b)| (a.to_owned(), b)));
    assert_eq!(notes, [""; 0]);
    assert_eq!(marks(&d), pairs(&[("가", "첫 하나 글 둘"), ("나", "제목 셋")]));
    let text = entry(&b, "Contents/section0.xml");
    assert_eq!((text.matches("<hp:bookmark").count(), text.matches("넷다섯").count() + text.matches("넷<").count()), (3, 1), "{text}");

    let text = "[제목으로](#제목-링크)\n\n# 제목 [링크](https://k.example/)\n";
    let (b, notes) = e.hwpx(&e.open(&e.put("제목.md", text.as_bytes())));
    assert_eq!(links(&core(&b)), pairs(&[("제목으로", "#제목-링크"), ("링크", "https://k.example/")]));
    assert_eq!((marks(&core(&b)), notes), (pairs(&[("제목-링크", "제목 링크")]), vec![]));
    // 다시 바꾸고 다시 열어도 그대로다.
    let hwp = made(&b, DocFormat::Hwp);
    assert_eq!((links(&core(&hwp.bytes)), said(&hwp.notes)), (links(&core(&b)), vec![]));
}

/// 링크가 많아도 링크 없는 문서보다 몇 배만 걸린다. 문단마다 하나씩 있든, 한 문단이나 한 표에 몰렸든 그렇다.
#[test]
fn many_links_take_no_long_time() {
    let e = env();
    let time = |name: &str, bytes: &[u8]| {
        let id = e.open(&e.put(name, bytes));
        let from = Instant::now();
        let (b, notes) = e.hwpx(&id);
        (from.elapsed(), links(&core(&b)), notes)
    };
    let tied = |i: usize| format!("[누리집](https://example.com/{i})");
    let anchor = |i: usize| link(&format!("https://example.com/{i}"), "누리집");
    let rows = |v: Vec<String>| format!("| 자료 |\n| --- |\n| {} |", v.join(" |\n| ")).into_bytes();
    type Kind<'a> = (&'a str, usize, &'a dyn Fn(usize) -> String, &'a dyn Fn(Vec<String>) -> Vec<u8>);
    let kinds: [Kind; 4] = [
        ("글.md", 600, &tied, &|v| v.join("\n\n").into_bytes()),
        ("한 문단.md", 400, &tied, &|v| v.join(", ").into_bytes()),
        ("표.md", 800, &tied, &rows),
        ("한 문단.odt", 400, &anchor, &|v| odt(&format!("<text:p>{}</text:p>", v.join(", ")))),
    ];
    for (name, n, one, whole) in kinds {
        let each = |one: &dyn Fn(usize) -> String| whole((0..n).map(|i| format!("자료 {i} {}", one(i))).collect());
        let (plain, none, _) = time(name, &each(&|_| "누리집".into()));
        let (tied, all, notes) = time(name, &each(one));
        let want: Vec<_> = (0..n).map(|i| ("누리집".to_owned(), format!("https://example.com/{i}"))).collect();
        assert_eq!((none, all, notes), (vec![], want, vec![]), "{name}");
        assert!(tied < plain * 6 + Duration::from_secs(1), "{name}: {tied:?} {plain:?}");
    }
}

fn anchored(hwpx: bool) -> Vec<u8> {
    doc(hwpx, &["예산으로 갑니다. 없는 곳", "본문 가운데", "예산", "끝"], |d| {
        d.apply_char_format_native(0, 2, 0, 2, r#"{"bold":true}"#).unwrap();
        let style = d.document().doc_info.styles.iter().position(|s| s.local_name == "개요 2").unwrap();
        d.document_mut().sections[0].paragraphs[2].style_id = style as u8;
        for (para, at, name) in [(2, 0, "예산 자리"), (1, 3, "가운데"), (3, 0, "아무도 안 씀")] {
            d.add_bookmark_native(0, para, at, name).unwrap();
        }
        let here = HyperlinkTarget::body(0, 0);
        for (a, b, to) in [(0, 4, "예산 자리"), (5, 8, "가운데")] {
            d.insert_bookmark_hyperlink_native(&here, a, b, to).unwrap();
        }
    })
}

/// 한글 문서의 책갈피와 그리로 가는 링크는 odt의 `text:bookmark`와 `#이름`이 된다.
#[test]
fn bookmarks_and_their_links_go_to_odt() {
    for hwpx in [false, true] {
        let c = made(&anchored(hwpx), DocFormat::Odt);
        let xml = entry(&c.bytes, "content.xml");
        for name in ["예산 자리", "가운데", "아무도 안 씀"] {
            assert_eq!(xml.matches(&format!("<text:bookmark text:name=\"{name}\"/>")).count(), 1, "{xml}");
        }
        assert!(xml.contains("xlink:href=\"#예산 자리\">예산으로</text:a>") && xml.contains("xlink:href=\"#가운데\">갑니다</text:a>"), "{xml}");
        assert_eq!(said(&c.notes), [""; 0]);
        // 다시 한글 문서로.
        let e = env();
        let (b, notes) = e.hwpx(&e.open(&e.put("가.odt", &c.bytes)));
        assert_eq!(links(&core(&b)), pairs(&[("예산으로", "#예산 자리"), ("갑니다", "#가운데")]));
        assert_eq!((marks(&core(&b)).len(), notes), (3, vec![]));
    }
}

/// 마크다운에는 제목으로 가는 링크만 있다. 제목이 아닌 곳으로 가는 링크와 쓰이지 않은 책갈피는 센다.
#[test]
fn only_links_to_headings_go_to_markdown() {
    for hwpx in [false, true] {
        let (out, notes) = md(&anchored(hwpx));
        assert!(out.starts_with("[예산으로](#예산) 갑니다. 없는 곳\n") && out.contains("## 예산\n"), "{out}");
        assert_eq!(notes, [note("lost", "bookmark", 2), note("flat", "link", 1)], "{out}");
        let e = env();
        let id = e.open(&e.put("가.md", out.as_bytes()));
        assert!(e.m.bookmarks(&id).unwrap().bookmarks.iter().any(|b| b.name == "예산"));
    }
}

/// 지워진 책갈피로 가는 링크는 어디로도 가지 않으므로 링크로 적지 않는다.
#[test]
fn a_link_to_a_lost_bookmark_is_told() {
    let b = doc(true, &["예산으로", "예산"], |d| {
        d.add_bookmark_native(0, 1, 0, "예산").unwrap();
        d.insert_bookmark_hyperlink_native(&HyperlinkTarget::body(0, 0), 0, 4, "예산").unwrap();
        let at = d.document().sections[0].paragraphs[1].controls.iter().position(|c| matches!(c, Control::Bookmark(_))).unwrap();
        d.delete_bookmark_native(0, 1, at).unwrap();
    });
    for to in [DocFormat::Odt, DocFormat::Markdown] {
        assert_eq!(said(&made(&b, to).notes), [note("flat", "link", 1)], "{to:?}");
    }
}


// ───────── 문서 정보 ─────────

fn titled(hwpx: bool) -> Vec<u8> {
    doc(hwpx, &["글"], |d| {
        let some = |s: &str| Some(s.to_owned());
        d.update_document_summary(DocumentSummary { title: some("독서 행사 <계획> & 예산"), author: some("김빛글"), ..DocumentSummary::default() });
    })
}

/// 제목과 지은이는 odt로 가고, odt에서 돌아온다.
#[test]
fn title_and_author_go_along() {
    for hwpx in [false, true] {
        let odt = made(&titled(hwpx), DocFormat::Odt);
        let meta = entry(&odt.bytes, "meta.xml");
        for want in ["<dc:title>독서 행사 &lt;계획&gt; &amp; 예산</dc:title>", "<meta:initial-creator>김빛글</meta:initial-creator>", "<dc:creator>김빛글</dc:creator>", "xmlns:dc="] {
            assert!(meta.contains(want), "{want}: {meta}");
        }
        let e = env();
        let (b, notes) = e.hwpx(&e.open(&e.put("가.odt", &odt.bytes)));
        let s = core(&b).document_summary();
        assert_eq!((s.title.as_deref(), s.author.as_deref()), (Some("독서 행사 <계획> & 예산"), Some("김빛글")));
        assert_eq!(notes, [""; 0]);
    }
    // 없는 것은 지어내지 않는다.
    let meta = entry(&made(&doc(true, &["글"], |d| d.update_document_summary(DocumentSummary { title: Some(String::new()), author: Some(String::new()), ..DocumentSummary::default() })), DocFormat::Odt).bytes, "meta.xml");
    assert!(!meta.contains("<dc:title") && !meta.contains("creator"), "{meta}");
}

/// 마크다운에는 문서 정보가 없다. 빈 문서의 바탕에 적힌 남의 이름과 날짜도 들어가지 않는다.
#[test]
fn a_markdown_brings_no_name_along() {
    let e = env();
    let (b, _) = e.hwpx(&e.open(&e.put("가.md", "# 가\n\n나\n".as_bytes())));
    let s = core(&b).document_summary();
    for v in [s.title, s.author, s.last_saved_by, s.date, s.created_at, s.last_saved_at] {
        assert_eq!(v.unwrap_or_default(), "");
    }
}

// ───────── 자른 그림과 폴더 밖 그림 ─────────

/// 그림 `bytes`를 뒤집고 나서 자른 문서. `twice`면 자르지 않은 같은 그림이 하나 더 있다.
fn shaped(hwpx: bool, bytes: Vec<u8>, crop: PicCrop, flip: Option<PicFlip>, twice: bool) -> Vec<u8> {
    let e = env();
    let path = e.put(if hwpx { "그림.hwpx" } else { "그림.hwp" }, &doc(hwpx, &["앞", "뒤"], |_| {}));
    let id = e.open(&path);
    let pic = e.m.put_picture_bytes(&id, bytes).unwrap();
    let put = |para| EditCmd::InsertPicture { at: pos(para, 1), name: pic.name.clone(), width: None, height: None, placement: Placement::Inline };
    e.m.edit(&id, vec![put(0)]).unwrap();
    let target = e.m.pictures(&id, vec![0]).unwrap().pages[0].pictures[0].at.clone();
    if flip.is_some() {
        e.m.edit(&id, vec![EditCmd::ShapePicture { target: target.clone(), crop: None, angle: None, flip }]).unwrap();
    }
    e.m.edit(&id, vec![EditCmd::ShapePicture { target, crop: Some(crop), angle: None, flip: None }]).unwrap();
    if twice {
        e.m.edit(&id, vec![put(1)]).unwrap();
    }
    e.m.save_now(&id).unwrap();
    std::fs::read(path).unwrap()
}

/// 나간 그림 파일들.
fn pictures(c: &Converted) -> Vec<Vec<u8>> {
    if c.to == DocFormat::Markdown {
        return c.pictures.iter().map(|p| p.bytes.to_vec()).collect();
    }
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&c.bytes)).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).filter(|n| n.starts_with("Pictures/")).collect();
    let mut read = |n: &String| {
        let mut v = Vec::new();
        z.by_name(n).unwrap().read_to_end(&mut v).unwrap();
        v
    };
    names.iter().map(&mut read).collect()
}

const HALF: PicCrop = PicCrop { left: 5000, top: 0, right: 0, bottom: 2500 };

/// 화질을 잃지 않고 자를 수 있는 그림은 잘라 낸 부분이 나가지 않는다.
#[test]
fn what_was_cut_off_does_not_leave() {
    for (hwpx, to) in [(false, DocFormat::Odt), (true, DocFormat::Odt), (false, DocFormat::Markdown), (true, DocFormat::Markdown)] {
        let whole = image::load_from_memory(&t::png_bytes(40, 20)).unwrap().to_rgba8();
        let c = made(&shaped(hwpx, t::png_bytes(40, 20), HALF, None, false), to);
        let all = pictures(&c);
        assert_eq!(all.len(), 1, "{to:?}");
        let part = image::load_from_memory(&all[0]).unwrap().to_rgba8();
        assert_eq!(part.dimensions(), (20, 15), "{to:?}");
        assert!(part.enumerate_pixels().all(|(x, y, p)| p == whole.get_pixel(x + 20, y)));
        let notes = said(&c.notes);
        assert!(!notes.iter().any(|n| n.contains("uncut") || n.contains("picture")), "{notes:?}");
        // 뒤집은 그림은 보이는 대로 자른다: 화면의 왼쪽은 원본의 오른쪽이다. 뒤집은 것은 하던 말 그대로 알린다.
        let c = made(&shaped(hwpx, t::png_bytes(40, 20), HALF, Some(PicFlip { horz: true, vert: false }), true), to);
        let all = pictures(&c);
        assert_eq!(all.len(), 2, "자르지 않은 같은 그림은 따로 있다");
        let part = image::load_from_memory(&all[0]).unwrap().to_rgba8();
        assert_eq!((part.dimensions(), part.get_pixel(0, 0)), ((20, 15), whole.get_pixel(0, 0)));
        assert_eq!(all[1], t::png_bytes(40, 20));
        assert!(said(&c.notes).contains(&r#"{"kind":"moved","what":"picture","count":1}"#.to_owned()), "{:?}", c.notes);
    }
}

/// 자를 수 없는 그림(JPEG)은 잘라 낸 부분까지 나간다고 분명히 말한다.
#[test]
fn what_was_cut_off_is_told() {
    for (hwpx, to) in [(false, DocFormat::Odt), (true, DocFormat::Markdown)] {
        let bytes = t::jpeg_bytes(40, 20, false, false);
        let c = made(&shaped(hwpx, bytes.clone(), HALF, None, false), to);
        assert_eq!(pictures(&c), [bytes]);
        let notes = said(&c.notes);
        assert!(notes.contains(&r#"{"kind":"uncut","count":1}"#.to_owned()) && !notes.iter().any(|n| n.contains("moved")), "{notes:?}");
    }
}

/// `../`나 심볼릭 링크로 폴더 밖을 가리키는 마크다운의 그림은 hwpx 안에 들어간다고 말한다.
#[test]
fn a_picture_from_outside_the_folder_is_told() {
    let e = env();
    e.put("밖.png", &t::png_bytes(4, 4));
    e.put("문서/안/가.png", &t::png_bytes(5, 5));
    let md = e.put("문서/가.md", "# 그림\n\n![](안/가.png)\n\n![](안/../안/가.png)\n\n![](../밖.png)\n\n![](링크.png)\n\n![](../없음.png)\n".as_bytes());
    #[cfg(unix)]
    std::os::unix::fs::symlink(e.dir.path().join("밖.png"), e.dir.path().join("문서/링크.png")).unwrap();
    let (_, notes) = e.hwpx(&e.open(&md));
    let outside = 1 + u32::from(cfg!(unix));
    assert!(notes.contains(&format!(r#"{{"kind":"outside","count":{outside}}}"#)), "{notes:?}");
}

/// 그림에 걸린 링크(hwpx의 `href`)는 옮기지 않으니 센다.
#[test]
fn a_link_on_a_picture_is_told() {
    for (href, want) in [("https://example.com/", vec![note("lost", "link", 1)]), ("", vec![])] {
        let mut d = core(&shaped(true, t::png_bytes(8, 8), PicCrop::default(), None, false));
        for c in d.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
            if let Control::Picture(p) = c {
                p.href = Some(href.to_owned());
            }
        }
        d.document_mut().sections[0].raw_stream = None;
        let b = d.export_hwpx_native().unwrap();
        for to in [DocFormat::Odt, DocFormat::Markdown] {
            let notes = said(&made(&b, to).notes);
            assert_eq!(notes.into_iter().filter(|n| n.contains("link")).collect::<Vec<_>>(), want, "{to:?}");
        }
    }
}
