//! 다른 형식으로 저장 가운데 형식이 다른 길: 한글 문서를 마크다운과 odt로, 마크다운과 odt를 hwpx로.
//! `cargo test -p bitgeul-core --all-features --test convert_out`

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::CoreConfig;
use bitgeul_core::convert::{convert_to, Converted};
use bitgeul_core::markdown::SourceMap;
use bitgeul_core::odt::OdtMap;
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{ConvertNote, ConvertThing, DocFormat, DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit as t;
use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::DocumentCore;
use tempfile::TempDir;

fn samples() -> Vec<(String, Vec<u8>)> {
    let of = |hwpx: bool| {
        vec![
            ("여러 쪽", if hwpx { t::hwpx_fixture(3) } else { t::hwp_fixture(3) }),
            ("표", t::table_fixture2(hwpx)),
            ("쪽을 넘는 표", t::paged_table_fixture(hwpx, 60)),
            ("캡션", t::caption_table_fixture(hwpx)),
            ("그림", t::picture_fixture(hwpx)),
            ("모양", t::format_fixture(hwpx)),
            ("머리말과 각주", t::zone_fixture(hwpx)),
            ("미주", t::endnote_fixture(hwpx, true)),
            ("칸 안 각주", t::cell_note_fixture(hwpx, true)),
            ("메모와 링크", t::memo_link_fixture(hwpx)),
            ("양식", t::form_fixture(hwpx)),
            ("글상자", t::box_fixture(hwpx, true)),
            ("칸 안 글상자", t::cell_box_fixture(hwpx)),
        ]
    };
    [false, true].into_iter().flat_map(|x| of(x).into_iter().map(move |(n, b)| (format!("{n} ({})", if x { "hwpx" } else { "hwp" }), b))).collect()
}

fn made(name: &str, bytes: &[u8], to: DocFormat) -> Converted {
    convert_to(bytes, to).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn core(bytes: &[u8]) -> DocumentCore {
    DocumentCore::from_bytes(bytes).expect("열기")
}

/// 글자와 숫자만. 기호의 막음과 빈칸은 견주지 않는다.
fn letters(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// 태그를 걷어 낸 글. 각주는 글 가운데에 끼어 있으므로 뒤로 옮긴다.
fn bare(xml: &str) -> String {
    let mut out = xml.to_owned();
    let mut notes = String::new();
    while let Some(a) = out.find("<text:note ") {
        let b = a + out[a..].find("</text:note>").unwrap() + "</text:note>".len();
        notes.push_str(&out[a..b]);
        out.replace_range(a..b, "");
    }
    (out + &notes).split('<').map(|s| s.split_once('>').map_or(s, |x| x.1)).collect()
}

fn entry(file: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// 문서의 모든 글이 나간 파일에 있고, 다시 읽은 글이 적은 글과 같다고 스스로 확인했다. 빠졌다고 말한 것(머리말, 메모)만 없다.
#[test]
fn every_word_goes_along() {
    for (name, bytes) in samples() {
        for to in [DocFormat::Markdown, DocFormat::Odt] {
            let c = made(&name, &bytes, to);
            assert!(!c.notes.iter().any(|n| matches!(n, ConvertNote::Text { .. })), "{name} {to:?}: {:?}", c.notes);
            let out = match to {
                DocFormat::Markdown => {
                    SourceMap::parse(&c.bytes).unwrap();
                    let text = String::from_utf8(c.bytes.clone()).unwrap();
                    letters(&(1..40).fold(text, |t, n| t.replace(&format!("[^{n}]"), "")))
                }
                _ => {
                    OdtMap::parse(&c.bytes).unwrap();
                    letters(&bare(&(entry(&c.bytes, "content.xml") + &entry(&c.bytes, "styles.xml"))))
                }
            };
            let lost = |what: ConvertThing| c.notes.iter().any(|n| matches!(n, ConvertNote::Lost { what: w, .. } if *w == what));
            for text in text_walk(&core(&bytes)) {
                let missing: Vec<&str> = text.split(['\n', '\t']).filter(|l| !out.contains(&letters(l))).collect();
                let told = lost(ConvertThing::HeadFoot) || lost(ConvertThing::Memo);
                assert!(missing.is_empty() || told, "{name} {to:?}: 빠진 글 {missing:?}, {:?}", c.notes);
            }
        }
    }
}

#[test]
fn markdown_says_what_it_cannot_hold() {
    let of = |bytes: &[u8]| made("", bytes, DocFormat::Markdown).notes;
    let count = |notes: &[ConvertNote], what: ConvertThing| {
        notes.iter().find_map(|n| match n {
            ConvertNote::Lost { what: w, count } | ConvertNote::Flat { what: w, count } if *w == what => Some(*count),
            _ => None,
        })
    };
    let zone = of(&t::zone_fixture(true));
    assert!(count(&zone, ConvertThing::HeadFoot).is_some_and(|n| n > 0), "{zone:?}");
    let memo = of(&t::memo_link_fixture(true));
    assert!(count(&memo, ConvertThing::Memo).is_some_and(|n| n > 0), "{memo:?}");
    let table = of(&t::table_fixture2(true));
    assert!(table.iter().any(|n| matches!(n, ConvertNote::Unmerged { count } if *count > 0)), "{table:?}");
    // 글꼴과 쪽은 언제나 빠진다.
    let plain = of(&t::hwpx_fixture(1));
    assert_eq!(plain, [ConvertNote::Dropped { what: ConvertThing::Font }, ConvertNote::Dropped { what: ConvertThing::Page }]);
}

// ───────── 앱에서 ─────────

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
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    }

    /// 바꿔서 `name`으로 저장한다.
    fn turn(&self, id: &str, to: DocFormat, name: &str) -> (Vec<ConvertNote>, PathBuf) {
        let r = self.m.convert(id, Some(to)).unwrap();
        let path = self.dir.path().join(name);
        self.m.save_converted(id, r.ticket, &path).unwrap();
        (r.notes, path)
    }
}

const SOURCE: &str = "# 큰 제목\n\n본문의 **굵은 글**과 [누리집](https://example.com/a?b=1&c=2), `코드`.\n\n## 작은 제목\n\n- 하나\n- 둘\n  - 둘의 하나\n\n1. 첫째\n2. 둘째\n\n| 가 | 나 |\n| --- | --- |\n| 1 | [링크](https://example.com/) |\n\n끝 글\n";

/// 마크다운을 hwpx로: 앱만 아는 꼬리표가 남지 않고, 링크는 진짜 링크, 제목은 개요 스타일이다. 고치고 저장할 수 있다.
#[test]
fn markdown_becomes_a_plain_hwpx() {
    let e = env();
    let id = e.open(&e.put("글.md", SOURCE.as_bytes()));
    let at = TextPos { section: 0, para: 9, offset: 0, cell: vec![] };
    e.m.edit(&id, vec![EditCmd::InsertText { at, text: "고친 ".into() }]).unwrap();
    let r = e.m.convert(&id, None).unwrap();
    assert_eq!((r.name.as_str(), r.to, r.notes.as_slice()), ("글.hwpx", DocFormat::Hwpx, &[][..]));
    let (_, path) = e.turn(&id, DocFormat::Hwpx, "글.hwpx");
    let bytes = std::fs::read(&path).unwrap();
    let c = core(&bytes);
    let doc = c.document();
    assert!(doc.doc_info.char_shapes.iter().all(|s| s.shadow_type != 0 || s.shadow_offset_x >= 0), "글자 꼬리표");
    assert!(doc.doc_info.para_shapes.iter().all(|s| s.para_level < 10), "문단 꼬리표");
    let paras = &doc.sections[0].paragraphs;
    let style = |p: usize| doc.doc_info.styles[usize::from(paras[p].style_id)].local_name.clone();
    assert_eq!((style(0).as_str(), style(2).as_str()), ("개요 1", "개요 2"));
    assert_eq!(paras[9].text, "고친 끝 글");
    let links = c.hyperlinks_native(&HyperlinkTarget::body(0, 1)).unwrap();
    assert_eq!(links.iter().map(|l| (l.text.as_str(), l.uri.as_str())).collect::<Vec<_>>(), [("누리집", "https://example.com/a?b=1&c=2")]);
    let cell = HyperlinkTarget { section: 0, para: 8, cell_path: vec![(0, 3, 0)] };
    assert_eq!(c.hyperlinks_native(&cell).unwrap().len(), 1);

    // 다시 마크다운으로 가도 같은 글이다.
    let back = made("글", &bytes, DocFormat::Markdown);
    let again = String::from_utf8(back.bytes).unwrap();
    assert_eq!(again, SOURCE.replace("끝 글", "고친 끝 글"));
}

/// 화면에 그림으로 보이지 않는 그림은 빠진다고 말한다. 앱에 보이는 그림은 함께 간다.
#[test]
fn markdown_pictures_go_along() {
    let e = env();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(30, 20, image::Rgb([200, 30, 30])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    e.put("가.png", &png);
    let id = e.open(&e.put("글.md", "앞\n\n![가](가.png)\n\n![먼 것](https://example.com/a.png)\n".as_bytes()));
    let (notes, path) = e.turn(&id, DocFormat::Hwpx, "글.hwpx");
    assert_eq!(notes, [ConvertNote::Lost { what: ConvertThing::Picture, count: 1 }]);
    let hwpx = std::fs::read(&path).unwrap();
    assert_eq!(core(&hwpx).document().bin_data_content.len(), 1);

    // 다시 마크다운으로: 그림은 새 문서 옆 폴더에 바이트 그대로 놓인다. 같은 이름의 다른 파일은 덮지 않는다.
    let from = e.open(&path);
    let folder = e.dir.path().join("새 글.assets");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("그림1.png"), "남의 것").unwrap();
    let (notes, path) = e.turn(&from, DocFormat::Markdown, "새 글.md");
    assert!(notes.contains(&ConvertNote::Beside { count: 1 }), "{notes:?}");
    assert!(std::fs::read_to_string(&path).unwrap().contains("](새%20글.assets/그림2.png)"));
    assert_eq!(std::fs::read(folder.join("그림2.png")).unwrap(), png);
    assert_eq!(std::fs::read(folder.join("그림1.png")).unwrap(), "남의 것".as_bytes());
}

/// odt로 나간 문서를 앱에서 다시 열어 hwpx로 바꿔도 본문과 표의 글이 같다.
#[test]
fn odt_there_and_back() {
    let e = env();
    for (name, bytes) in samples().into_iter().filter(|s| s.0.starts_with("표") || s.0.starts_with("모양") || s.0.starts_with("여러 쪽 (")) {
        let odt = made(&name, &bytes, DocFormat::Odt);
        let id = e.open(&e.put("가.odt", &odt.bytes));
        let (notes, path) = e.turn(&id, DocFormat::Hwpx, "나.hwpx");
        // 앱은 odt의 칸 안 표를 글로 보인다.
        let nested = (!name.starts_with("여러 쪽")).then_some(ConvertNote::Flat { what: ConvertThing::Table, count: 1 });
        assert_eq!(notes, nested.into_iter().collect::<Vec<_>>(), "{name}");
        let words = |b: &[u8]| text_walk(&core(b)).into_iter().map(|s| letters(&s)).collect::<String>();
        assert_eq!(words(&std::fs::read(&path).unwrap()), words(&bytes), "{name}");
        e.m.close(&id).unwrap();
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn only_the_ways_we_know() {
    let e = env();
    let id = e.open(&e.put("글.md", b"a\n"));
    for to in [DocFormat::Hwp, DocFormat::Markdown, DocFormat::Odt, DocFormat::Hml] {
        assert_eq!(e.m.convert(&id, Some(to)).map(|_| ()), Err(ErrorCode::NotEditable), "{to:?}");
    }
    assert_eq!(convert_to(&t::hwp_fixture(1), DocFormat::Hml).map(|_| ()).unwrap_err().code, ErrorCode::NotEditable);
}

/// 글이나 표 칸에 섞인 그림과 odt의 머리말은 화면에 없어 함께 가지 못한다. 빠진다고 말한다.
#[test]
fn what_the_screen_cannot_show_is_told() {
    let e = env();
    let id = e.open(&e.put("글.md", "로고 ![로고](a.png) 입니다 ![둘](b.png)\n\n| 가 |\n| --- |\n| ![셋](c.png) |\n\n`![아님](d.png)`\n".as_bytes()));
    let (notes, _) = e.turn(&id, DocFormat::Hwpx, "글.hwpx");
    assert_eq!(notes, [ConvertNote::Lost { what: ConvertThing::Picture, count: 3 }]);

    let odt = made("머리말", &t::zone_fixture(true), DocFormat::Odt);
    let id = e.open(&e.put("머리말.odt", &odt.bytes));
    let (notes, _) = e.turn(&id, DocFormat::Hwpx, "머리말.hwpx");
    assert!(notes.iter().any(|n| matches!(n, ConvertNote::Lost { what: ConvertThing::HeadFoot, count } if *count > 0)), "{notes:?}");
}
