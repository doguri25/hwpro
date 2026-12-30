//! rhwp만으로 시험 문서를 만든다. 남의 표본 파일을 저장소에 넣지 않기 위해서다.
//! 통합 시험·개발 서버는 feature `testkit`으로 켠다.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use rhwp::model::paragraph::LineSeg;
use rhwp::DocumentCore;

use crate::engine::SaveSnapshot;

pub mod marked;

/// 한 쪽에 넣는 문단 수.
pub const LINES_PER_PAGE: u32 = 10;
/// `encrypted_hwpx_fixture`의 암호.
pub const ENCRYPTED_FIXTURE_PASSWORD: &[u8] = b"1234";

/// 저장 검증(`SaveSnapshot::check`). 앞서 통과한 것과 모두 같으면 저장본을 다시 열지 않는다: 되돌린 저장본은 같은 문서를 쓰는 시험마다 몇 번씩 같다.
/// 검증은 받은 파일과 그 기준, 내보낸 것, 화면의 글·그림·모양, 저장본만 보므로 이것들이 같으면 답도 같다.
pub fn check_once(snap: &SaveSnapshot, out: &[u8]) -> Result<(), String> {
    /// `Debug` 글을 모으지 않고 섞는다.
    struct Mix(DefaultHasher);
    impl std::fmt::Write for Mix {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    static PASSED: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(Mutex::default);
    let passed = || PASSED.lock().unwrap_or_else(|e| e.into_inner());
    let mut mix = Mix(DefaultHasher::new());
    (snap.base.orig_sha256, &snap.base.docinfo_r0, &snap.r1, &snap.text, out).hash(&mut mix.0);
    write!(mix, "{:?} {:?} {:?} {:?}", snap.base.options, snap.base.sections, snap.pictures, snap.shapes).expect("섞기");
    let key = mix.0.finish();
    if !passed().contains(&key) {
        snap.check(out).map_err(|r| r.to_string())?;
        passed().insert(key);
    }
    Ok(())
}

/// 모든 쪽의 그림. 좌표는 소수 셋째 자리까지만 본다(더하는 차례에 따라 끝자리가 다르다).
pub fn svgs(e: &mut crate::engine::DocEngine) -> Vec<String> {
    let round = |svg: &str| {
        let mut out = String::with_capacity(svg.len());
        for (i, part) in svg.split('.').enumerate() {
            if i > 0 {
                out.push('.');
            }
            let digits = part.bytes().take_while(u8::is_ascii_digit).count();
            let after = i > 0 && out.trim_end_matches('.').ends_with(|c: char| c.is_ascii_digit());
            if after && digits > 3 {
                let kept = (part[..4].parse::<u32>().unwrap_or(0) + 5) / 10;
                out.push_str(&format!("{kept:03}"));
                out.push_str(&part[digits..]);
            } else if after {
                out.push_str(&format!("{:0<3}", &part[..digits]));
                out.push_str(&part[digits..]);
            } else {
                out.push_str(part);
            }
        }
        out
    };
    (0..e.page_count()).map(|p| round(&e.render_svg(p).expect("그리기"))).collect()
}

/// `pages`쪽 문서. 쪽마다 10문단, 문단마다 "빛글 시험 {쪽}-{줄}"(1부터), 쪽 사이는 강제 쪽 나눔.
fn build(pages: u32) -> DocumentCore {
    let pages = pages.max(1);
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서 만들기");
    // 넣을 때마다 다시 조판하지 않도록 묶는다(끝에 한 번 조판).
    doc.begin_batch_native().expect("묶음 시작");
    let mut para = 0usize;
    let mut prev_len = 0usize;
    for page in 1..=pages {
        for line in 1..=LINES_PER_PAGE {
            if page > 1 || line > 1 {
                if line == 1 {
                    doc.insert_page_break_native(0, para, prev_len).expect("쪽 나눔");
                } else {
                    doc.split_paragraph_native(0, para, prev_len, None).expect("문단 나누기");
                }
                para += 1;
            }
            let text = format!("빛글 시험 {page}-{line}");
            doc.insert_text_native(0, para, 0, &text).expect("글 넣기");
            prev_len = text.chars().count();
        }
    }
    doc.end_batch_native().expect("묶음 끝");
    doc
}

pub fn hwp_fixture(pages: u32) -> Vec<u8> {
    build(pages).export_hwp_native().expect("hwp 내보내기")
}

pub fn hwpx_fixture(pages: u32) -> Vec<u8> {
    build(pages).export_hwpx_native().expect("hwpx 내보내기")
}

/// 암호 "1234"가 걸린 1쪽 hwpx.
pub fn encrypted_hwpx_fixture() -> Vec<u8> {
    build(1)
        .export_hwpx_native_with_password(ENCRYPTED_FIXTURE_PASSWORD)
        .expect("암호 hwpx 내보내기")
}

/// 편집 시험 문서 종류. 문단·칸 번호는 만든 문서를 다시 열어 시험(`tests/engine_open.rs`
/// `edit_fixture_positions`)으로 확인한 값이다. hwp와 hwpx(`edit_fixture_hwpx`)가 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditFixture {
    /// `hwp_fixture(pages)`와 같은 문서. 구역 0, 쪽마다 10문단 "빛글 시험 {쪽}-{줄}".
    Plain { pages: u32 },
    /// 1쪽, 구역 0에 문단 2개.
    /// - 문단 0: "가나다라마바사아자차"×30(300자, 여러 줄). 구역·단 정의 컨트롤 2개(컨트롤 0·1).
    /// - 문단 1: "둘째 문단".
    LongParagraph,
    /// 1쪽, 구역 0에 최상위 문단 3개.
    /// - 문단 0: "표 앞 문단"(구역·단 정의 컨트롤 0·1).
    /// - 문단 1: 글 없음, 컨트롤 0 = 2×2 표. 칸 순번 0~3(왼쪽 위부터 행 순서).
    ///   - 칸 0: 칸 문단 0 "칸1", 칸 문단 1 = 안쪽 1×1 표 문단(글 없음, 그 문단의 컨트롤 0),
    ///     칸 문단 2 빈 문단(rhwp가 칸 안 표 뒤에 늘 새 문단을 만든다).
    ///     안쪽 표 칸 0의 문단 0 "안칸" → `cell: [{control:0, cell:0, para:1}, {control:0, cell:0, para:0}]`.
    ///   - 칸 1·2·3: 칸 문단 0 하나씩 "칸2"·"칸3"·"칸4" → `cell: [{control:0, cell:n, para:0}]`.
    /// - 문단 2: "표 뒤 문단".
    Table,
    /// 1쪽, 구역 0에 문단 3개.
    /// - 문단 0: "각주 앞"(구역·단 정의 컨트롤 0·1).
    /// - 문단 1: "각주가 있는 문단", 글자 3 자리("각주가" 바로 뒤)에 각주. 컨트롤 0 = 각주(글자 순번에는 들지 않는다).
    ///   각주 문단 0의 글은 "  각주 글"(rhwp가 각주 번호 뒤에 넣는 빈칸 2개 + "각주 글", 번호는 컨트롤).
    /// - 문단 2: "각주 뒤".
    Footnote,
    /// 1쪽, 구역 0에 문단 1개.
    /// - 문단 0: "본문 첫 문단". 컨트롤 0·1 = 구역·단 정의, 컨트롤 2 = 머리말(양 쪽), 머리말 문단 0 "머리말 글".
    HeaderFooter,
    /// 2쪽, 구역 2개(`split_section_native`로 나눔, 구역 1은 새 쪽에서 시작).
    /// - 구역 0: 문단 0 "첫 구역 문단", 문단 1 "첫 구역 끝 문단".
    /// - 구역 1: 문단 0 "둘째 구역 문단", 문단 1 "둘째 구역 끝 문단".
    ///
    /// 두 구역 모두 문단 0에 구역·단 정의 컨트롤 0·1이 있다.
    TwoSections,
}

/// 빈 문서에 문단 글을 차례로 넣는다(문단 0부터, 사이는 문단 나누기).
fn push_paragraphs(doc: &mut DocumentCore, texts: &[&str]) {
    for (i, text) in texts.iter().enumerate() {
        if i > 0 {
            let prev = texts[i - 1].chars().count();
            doc.split_paragraph_native(0, i - 1, prev, None).expect("문단 나누기");
        }
        doc.insert_text_native(0, i, 0, text).expect("글 넣기");
    }
}

fn blank() -> DocumentCore {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서 만들기");
    doc
}

fn build_edit(kind: EditFixture) -> DocumentCore {
    match kind {
        EditFixture::Plain { pages } => build(pages),
        EditFixture::LongParagraph => {
            let mut doc = blank();
            doc.begin_batch_native().expect("묶음 시작");
            let long = "가나다라마바사아자차".repeat(30);
            push_paragraphs(&mut doc, &[&long, "둘째 문단"]);
            doc.end_batch_native().expect("묶음 끝");
            doc
        }
        EditFixture::Table => {
            let mut doc = blank();
            push_paragraphs(&mut doc, &["표 앞 문단", ""]);
            // 빈 문단 1을 표 문단으로 바꾸고 그 아래 빈 문단을 하나 더 만든다.
            doc.create_table_native(0, 1, 0, 2, 2).expect("표 만들기");
            for (cell, text) in ["칸1", "칸2", "칸3", "칸4"].iter().enumerate() {
                doc.insert_text_in_cell_by_path(0, 1, &[(0, cell, 0)], 0, text).expect("칸 글");
            }
            // 칸 0 안, "칸1" 뒤에 1×1 표를 만든다.
            doc.create_table_in_cell_by_path_native(0, 1, &[(0, 0, 0)], 2, 1, 1, None, None, false)
                .expect("칸 안 표 만들기");
            doc.insert_text_in_cell_by_path(0, 1, &[(0, 0, 1), (0, 0, 0)], 0, "안칸")
                .expect("안쪽 칸 글");
            let after = doc.get_paragraph_count_native(0).expect("문단 수");
            doc.insert_text_native(0, after - 1, 0, "표 뒤 문단").expect("표 뒤 글");
            doc
        }
        EditFixture::Footnote => {
            let mut doc = blank();
            push_paragraphs(&mut doc, &["각주 앞", "각주가 있는 문단", "각주 뒤"]);
            doc.insert_footnote_native(0, 1, 3).expect("각주 넣기");
            // 새 각주 문단에는 번호 컨트롤과 빈칸이 있다. 그 뒤에 글을 넣는다.
            let len = doc.document().sections[0].paragraphs[1]
                .controls
                .iter()
                .find_map(|c| match c {
                    rhwp::model::control::Control::Footnote(f) => {
                        Some(f.paragraphs[0].text.chars().count())
                    }
                    _ => None,
                })
                .expect("각주 컨트롤");
            doc.insert_text_in_footnote_native(0, 1, 0, 0, len, "각주 글").expect("각주 글");
            doc
        }
        EditFixture::HeaderFooter => {
            let mut doc = blank();
            push_paragraphs(&mut doc, &["본문 첫 문단"]);
            doc.create_header_footer_native(0, true, 0).expect("머리말 만들기");
            doc.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말 글").expect("머리말 글");
            doc
        }
        EditFixture::TwoSections => {
            let mut doc = blank();
            push_paragraphs(
                &mut doc,
                &["첫 구역 문단", "첫 구역 끝 문단", "둘째 구역 문단", "둘째 구역 끝 문단"],
            );
            doc.split_section_native(0, 2, 0).expect("구역 나누기");
            doc
        }
    }
}

/// 편집 시험 문서(hwp).
pub fn edit_fixture(kind: EditFixture) -> Vec<u8> {
    build_edit(kind).export_hwp_native().expect("hwp 내보내기")
}

/// 편집 시험 문서(hwpx). 내용과 번호는 `edit_fixture`와 같다.
pub fn edit_fixture_hwpx(kind: EditFixture) -> Vec<u8> {
    build_edit(kind).export_hwpx_native().expect("hwpx 내보내기")
}

/// 시험 폴더를 만든다(이름 고정, T8·T15가 쓴다). 쓴 파일 경로를 아래 순서로 돌려준다.
pub fn write_fixture_dir(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let four_hwp = hwp_fixture(4);
    let truncated = four_hwp[..four_hwp.len() / 2].to_vec();
    let mut drm = b"SCDSA002".to_vec();
    drm.extend_from_slice(&[0u8; 24]);
    let mut fake_zip = b"PK\x03\x04".to_vec();
    fake_zip.extend_from_slice(&[0u8; 8]);

    let files: Vec<(&str, Vec<u8>)> = vec![
        ("four-pages.hwp", four_hwp),
        ("four-pages.hwpx", hwpx_fixture(4)),
        ("long-120.hwpx", hwpx_fixture(120)),
        ("encrypted.hwpx", encrypted_hwpx_fixture()),
        ("empty.hwp", Vec::new()),
        ("garbage.hwp", b"hello".to_vec()),
        ("truncated.hwp", truncated),
        ("drm.hwp", drm),
        ("fake-zip.hwpx", fake_zip),
        ("한글 이름 문서.hwpx", hwpx_fixture(1)),
        ("edit-long.hwp", edit_fixture(EditFixture::LongParagraph)),
        ("edit-table.hwp", edit_fixture(EditFixture::Table)),
        ("edit-table.hwpx", edit_fixture_hwpx(EditFixture::Table)),
        ("edit-footnote.hwp", edit_fixture(EditFixture::Footnote)),
        ("edit-header.hwp", edit_fixture(EditFixture::HeaderFooter)),
        ("edit-header.hwpx", edit_fixture_hwpx(EditFixture::HeaderFooter)),
    ];
    let mut written = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        written.push(path);
    }
    Ok(written)
}

// ---- 개체를 지키는 지우기(T2b) 시험 문서 ----

/// `object_fixture`가 문단에 붙이는 개체 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    /// 1×1 표(글자처럼 취급 아님).
    Table,
    /// 1×1 픽셀 PNG 그림(글자처럼 취급 아님).
    Picture,
}

/// 1×1 픽셀 PNG.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0A, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9C, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0D, 0x0A, 0x2D, 0xB4, 0, 0, 0, 0, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn put_picture(doc: &mut DocumentCore, para: usize, offset: usize, cell: &[(usize, usize, usize)]) {
    let r = if cell.is_empty() {
        doc.insert_picture_native(
            0, para, offset, cell, TINY_PNG, 1000, 1000, 1, 1, "png", "", None, None,
        )
    } else {
        doc.insert_picture_in_cell_native(
            0, para, offset, cell, TINY_PNG, 1000, 1000, 1, 1, "png", "", None, None,
        )
    };
    r.expect("그림 넣기");
}

/// `object_fixture`의 모형(내보내기 전).
fn build_object(kind: ObjectKind) -> DocumentCore {
    let mut doc = blank();
    doc.insert_text_native(0, 0, 0, "첫 문단").expect("글 넣기");
    doc.split_paragraph_native(0, 0, 4, None).expect("문단 나누기");
    for (before, after) in [("가나다라", ""), ("", "마바사아"), ("자차", "카타"), ("", "")] {
        // 끝의 빈 문단을 둘로 나눠 앞 것에 개체 문단을 만든다(뒤 것은 다음 차례의 빈 문단).
        let p = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
        doc.split_paragraph_native(0, p, 0, None).expect("문단 나누기");
        match kind {
            ObjectKind::Table => {
                // 빈 문단에 표를 만들면 표 문단 + 빈 문단이 된다. 뒤 글은 빈 문단에 넣고 합쳐
                // 표 뒤에 붙이고, 앞 글은 같은 자리의 개체 앞에 들어가는 넣기로 붙인다.
                doc.create_table_native(0, p, 0, 1, 1).expect("표 만들기");
                doc.insert_text_native(0, p + 1, 0, after).expect("뒤 글");
                doc.merge_paragraph_native(0, p + 1).expect("합치기");
                doc.insert_text_native(0, p, 0, before).expect("앞 글");
            }
            ObjectKind::Picture => {
                doc.insert_text_native(0, p, 0, &format!("{before}{after}")).expect("글 넣기");
                put_picture(&mut doc, p, before.chars().count(), &[]);
            }
        }
    }
    let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
    doc.insert_text_native(0, last, 0, "파하").expect("글 넣기");
    doc
}

/// 1쪽, 구역 0에 문단 6개. 개체(`kind`)는 모두 컨트롤 0이고 글자처럼 취급하지 않는다.
/// 개체 위치는 `Paragraph::control_text_positions()` 값이다.
/// - 문단 0: "첫 문단"(구역·단 정의 컨트롤 0·1).
/// - 문단 1: "가나다라", 개체가 글 끝(4).
/// - 문단 2: "마바사아", 개체가 글 처음(0).
/// - 문단 3: "자차카타", 개체가 글 가운데(2).
/// - 문단 4: 글 없음, 개체 하나(0).
/// - 문단 5: "파하"(개체 없음).
pub fn object_fixture(kind: ObjectKind) -> Vec<u8> {
    build_object(kind).export_hwp_native().expect("hwp 내보내기")
}

/// `object_fixture(ObjectKind::Picture)`에서 그림 컨트롤 머리만 rhwp가 다르게 쓰게 한 문서(문단 번호·글은 같다, 그림 문단은 1~4).
/// M2 규칙으로는 그림 문단 단위가 통째로 잠기고, `top_text`가 켜지면 문단 자기 글이 열린다. 개체(그림) 자체는 늘 잠긴다.
///
/// 손잡이(둘 다 `inner_object_fixture_is_inner` 시험이 확인한다):
/// - hwp: 그림(gso) CTRL_HEADER 몸을 옛 판 길이(44바이트)로 줄인다. rhwp는 읽은 뒤 46바이트로 다시 쓴다(조사 1-2 #5).
/// - hwpx: `pic` 안 `hc:img` 요소를 `hp:imgRect` 앞으로 옮긴다. rhwp는 읽은 뒤 `imgRect` → … → `img` 차례로 다시 쓴다(조사 1-3 #3).
pub fn inner_object_fixture(hwpx: bool) -> Vec<u8> {
    picture_heads_differ(&build_object(ObjectKind::Picture), hwpx, &[1, 2, 3, 4])
}

/// 구역 0의 최상위 문단 `which`(오름차순, 문단마다 그림 하나)의 그림 머리만 rhwp가 다르게 쓰게 한 문서
/// (손잡이는 `inner_object_fixture` 주석). 그 문단 단위는 통째로 열리지 않는다.
fn picture_heads_differ(doc: &DocumentCore, hwpx: bool, which: &[usize]) -> Vec<u8> {
    use crate::preserve::hwpx::top_units;
    use crate::preserve::records::{parse_recs, units, TAG_CTRL_HEADER};

    if hwpx {
        return rewrite_hwpx_section0(&doc.export_hwpx_native().expect("hwpx 내보내기"), |x, pfx| {
            let img = "<hc:img ";
            let rect = format!("<{pfx}:imgRect>");
            let units = top_units(x, pfx).expect("단위");
            for r in which.iter().map(|&i| &units[i]).rev() {
                let u = x[r.clone()].to_string();
                let a = u.find(img).expect("img 요소");
                let end = a + u[a..].find("/>").expect("img 끝") + 2;
                let b = u.find(&rect).expect("imgRect 요소");
                assert!(b < a, "imgRect가 img보다 앞(rhwp가 쓰는 차례)");
                let moved = format!("{}{}{}{}", &u[..b], &u[a..end], &u[b..a], &u[end..]);
                x.replace_range(r.clone(), &moved);
            }
        });
    }
    rewrite_hwp_section0(doc.export_hwp_native().expect("hwp 내보내기"), |sec| {
        let recs = parse_recs(&sec).expect("레코드");
        let us = units(&recs);
        // 뒤에서부터 줄여 앞 레코드의 자리가 밀리지 않게 한다.
        let mut cut: Vec<_> = Vec::new();
        for u in which.iter().map(|&i| &us[i]) {
            let r = recs
                .iter()
                .find(|r| r.start >= u.start && r.end <= u.end && r.tag == TAG_CTRL_HEADER && sec[r.body..r.end].starts_with(b" osg"))
                .expect("그림 CTRL_HEADER");
            assert_eq!(r.end - r.body, 46, "rhwp가 쓰는 그림 머리 길이");
            cut.push((r.start, r.body, r.end, r.tag, r.level));
        }
        let mut out = sec.clone();
        for (start, body, end, tag, level) in cut.into_iter().rev() {
            let head = u32::from(tag) | (u32::from(level) << 10) | (44 << 20);
            let mut piece = head.to_le_bytes().to_vec();
            piece.extend_from_slice(&sec[body..body + 44]);
            out.splice(start..end, piece);
        }
        out
    })
}

/// `EditFixture::Table`에서 칸 문단에 개체를 붙인 문서. 최상위 문단 3개(문단 1 = 2×2 표, 컨트롤 0).
/// - 칸 0: 칸 문단 0 "칸1" + 안쪽 1×1 표가 글 끝(2, 컨트롤 0, 안쪽 칸 글 "안칸"), 칸 문단 1 빈 문단.
/// - 칸 1: "칸2", 그림이 글 처음(0).
/// - 칸 2: "칸3", 그림이 글 가운데(1).
/// - 칸 3: "칸4", 그림이 글 끝(2).
pub fn cell_object_fixture() -> Vec<u8> {
    let mut doc = build_edit(EditFixture::Table);
    doc.merge_paragraph_in_cell_by_path(0, 1, &[(0, 0, 1)]).expect("칸 문단 합치기");
    put_picture(&mut doc, 1, 0, &[(0, 1, 0)]);
    put_picture(&mut doc, 1, 1, &[(0, 2, 0)]);
    put_picture(&mut doc, 1, 2, &[(0, 3, 0)]);
    doc.export_hwp_native().expect("hwp 내보내기")
}

// ---- 그림 명령(M3c T3) 시험 문서 ----

/// `picture_fixture`에서 표를 품은 최상위 문단.
pub const PICTURE_FIXTURE_TABLE_PARA: u32 = 6;

/// 그림 명령 시험 문서(1쪽, 구역 0). `hwpx`면 hwpx로 내보낸다.
/// - 문단 0~5: `object_fixture(ObjectKind::Picture)`와 같다(문단 1~4에 떠 있는 그림 하나씩, 묶음 번호 1~4, 문단 5 "파하").
/// - 문단 6: 2×2 표(컨트롤 0). 칸 0~3에 칸 문단 하나씩 "칸1"~"칸4". 칸 1의 글 처음(0)에 떠 있는 그림(컨트롤 0, 묶음 번호 5).
/// - 문단 7: "표 뒤 문단".
/// - 문단 8부터 끝까지: "채움 {n}". 끝 문단은 1쪽 맨 아래 줄이다(한 문단 더 넣으면 쪽이 는다).
pub fn picture_fixture(hwpx: bool) -> Vec<u8> {
    let doc = build_picture();
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// `picture_fixture`의 모형(내보내기 전).
fn build_picture() -> DocumentCore {
    let mut doc = build_object(ObjectKind::Picture);
    let t = PICTURE_FIXTURE_TABLE_PARA as usize;
    doc.split_paragraph_native(0, t - 1, 2, None).expect("문단 나누기");
    doc.create_table_native(0, t, 0, 2, 2).expect("표 만들기");
    for (cell, text) in ["칸1", "칸2", "칸3", "칸4"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, t, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    put_picture(&mut doc, t, 0, &[(0, 1, 0)]);
    doc.insert_text_native(0, t + 1, 0, "표 뒤 문단").expect("표 뒤 글");
    for n in 1.. {
        let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
        let len = doc.get_paragraph_length_native(0, last).expect("문단 길이");
        doc.split_paragraph_native(0, last, len, None).expect("문단 나누기");
        let text = format!("채움 {n}");
        doc.insert_text_native(0, last + 1, 0, &text).expect("채움 글");
        if doc.page_count() > 1 {
            doc.delete_text_native(0, last + 1, 0, text.chars().count()).expect("채움 지우기");
            doc.merge_paragraph_native(0, last + 1).expect("합치기");
            break;
        }
    }
    assert_eq!(doc.page_count(), 1, "1쪽 문서");
    doc
}

/// 브라우저 길 시험의 그림 문서(1쪽, 구역 0). 그림은 모두 떠 있는 것(둘러싸기)이고 쪽 오른쪽에 따로 놓여 서로 겹치지 않는다.
/// - 문단 0: "그림 시험 첫 문단".
/// - 문단 1: "본문 그림 문단" + 본문 그림 하나(80×60px, 쪽 위 약 (600, 200)).
/// - 문단 2: "잠긴 그림 문단" + 그림 하나(80×60px, 약 (600, 400)). 이 그림 머리만 rhwp가 다르게 쓰게 해 단위가 잠긴다.
/// - 문단 3: 2×2 표(칸 "칸1"~"칸4"). 칸 1에 칸 그림 하나(40×30px).
/// - 문단 4: "표 뒤 문단".
/// - 문단 5부터: "채움 {n}". 끝 문단은 1쪽 맨 아래 줄이다(글자처럼 그림 하나를 넣으면 쪽이 는다).
fn build_e2e_pictures() -> DocumentCore {
    let mut doc = blank();
    doc.insert_text_native(0, 0, 0, "그림 시험 첫 문단").expect("글 넣기");
    for (para, text) in [(1usize, "본문 그림 문단"), (2, "잠긴 그림 문단")] {
        let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
        let len = doc.get_paragraph_length_native(0, last).expect("문단 길이");
        doc.split_paragraph_native(0, last, len, None).expect("문단 나누기");
        doc.insert_text_native(0, para, 0, text).expect("글 넣기");
    }
    // 표 문단과 그 뒤 문단.
    let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
    let len = doc.get_paragraph_length_native(0, last).expect("문단 길이");
    doc.split_paragraph_native(0, last, len, None).expect("문단 나누기");
    doc.create_table_native(0, 3, 0, 2, 2).expect("표 만들기");
    for (cell, text) in ["칸1", "칸2", "칸3", "칸4"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, 3, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    doc.insert_text_native(0, 4, 0, "표 뒤 문단").expect("표 뒤 글");
    let png_a = png_bytes(80, 60);
    let png_c = png_bytes(40, 30);
    for (para, y_hu) in [(1usize, 15_000), (2, 30_000)] {
        doc.insert_picture_native(0, para, 0, &[], &png_a, 6000, 4500, 80, 60, "png", "", Some(45_000), Some(y_hu))
            .expect("본문 그림");
    }
    doc.insert_picture_in_cell_native(0, 3, 0, &[(0, 1, 0)], &png_c, 3000, 2250, 40, 30, "png", "", None, None)
        .expect("칸 그림");
    for n in 1.. {
        let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
        let len = doc.get_paragraph_length_native(0, last).expect("문단 길이");
        doc.split_paragraph_native(0, last, len, None).expect("문단 나누기");
        let text = format!("채움 {n}");
        doc.insert_text_native(0, last + 1, 0, &text).expect("채움 글");
        if doc.page_count() > 1 {
            doc.delete_text_native(0, last + 1, 0, text.chars().count()).expect("채움 지우기");
            doc.merge_paragraph_native(0, last + 1).expect("합치기");
            break;
        }
    }
    assert_eq!(doc.page_count(), 1, "1쪽 문서");
    doc
}

/// `build_e2e_pictures`를 내보낸 문서(문단 2의 그림 머리만 `locked_picture_fixture`와 같은 손잡이로 다르게 쓴다).
pub fn e2e_pictures_fixture(hwpx: bool) -> Vec<u8> {
    picture_heads_differ(&build_e2e_pictures(), hwpx, &[2])
}

/// 잠긴 단위의 그림과 열린 단위의 그림이 든 문서. 문단 번호·글·그림은 `object_fixture(ObjectKind::Picture)`와 같다
/// (문단 1~4의 그림 묶음 번호 1~4). 문단 2의 그림 머리만 rhwp가 다르게 쓴다(`inner_object_fixture`와 같은 손잡이)
/// → 문단 2 단위는 통째로 열리지 않고(M2 규칙으로 잠김, 단위 안 병합이면 `Inner`), 문단 1·3·4는 열린다.
pub fn locked_picture_fixture(hwpx: bool) -> Vec<u8> {
    picture_heads_differ(&build_object(ObjectKind::Picture), hwpx, &[2])
}

/// 번호가 달린 문서: `build_e2e_pictures`의 그림 셋(본문 둘, 칸 하나)과 표(문단 3) 뒤에 표 둘을 더하고(문단 5·7) 둘째 표와 칸의 그림 말고는
/// 모두 rhwp로 캡션을 달았다. 번호는 캡션이 없는 개체도 센다.
pub fn numbered_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = build_e2e_pictures();
    let para = |doc: &mut DocumentCore, at: usize| {
        let len = doc.get_paragraph_length_native(0, at).expect("문단 길이");
        doc.split_paragraph_native(0, at, len, None).expect("문단 나누기");
    };
    para(&mut doc, 4);
    doc.create_table_native(0, 5, 0, 2, 2).expect("둘째 표");
    para(&mut doc, 6);
    doc.create_table_native(0, 7, 0, 1, 2).expect("셋째 표");
    for p in [3, 7] {
        doc.set_table_properties_native(0, p, 0, r#"{"hasCaption":true}"#).expect("표 캡션");
    }
    for p in [1, 2] {
        doc.set_picture_properties_native(0, p, 0, r#"{"hasCaption":true,"captionDirection":"Bottom"}"#).expect("그림 캡션");
    }
    if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기")
}

/// `EditFixture::Table`의 바깥 표(구역 0 문단 1, 컨트롤 0)에 캡션(문단 하나, 글 "표 제목")을 단 문서.
/// 칸·칸 문단 번호는 `EditFixture::Table`과 같다(캡션은 칸 순번에 들지 않는다). `hwpx`면 hwpx로 내보낸다.
///
/// rhwp 편집 명령에는 표 캡션 붙이기가 없어 모형에서 직접 단다(그 구역의 `raw_stream`을 비워 다시 쓰게 한다).
/// rhwp는 hwp에서 캡션 LIST_HEADER를 표 CTRL_HEADER 바로 뒤(HWPTAG_TABLE 앞)에, hwpx에서 `tbl > caption > subList`로 쓴다.
pub fn caption_table_fixture(hwpx: bool) -> Vec<u8> {
    use rhwp::model::control::Control;
    use rhwp::model::paragraph::Paragraph;
    use rhwp::model::shape::Caption;

    let mut doc = build_edit(EditFixture::Table);
    let section = &mut doc.document_mut().sections[0];
    let Some(Control::Table(table)) = section.paragraphs[1].controls.get_mut(0) else {
        panic!("문단 1 컨트롤 0이 표가 아님");
    };
    let mut para = Paragraph::new_empty_like(&table.cells[1].paragraphs[0]);
    para.insert_text_at(0, "표 제목");
    table.caption = Some(Caption { paragraphs: vec![para], ..Default::default() });
    table.common.attr |= 1 << 29;
    section.raw_stream = None;
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

// ---- 잠긴 단위가 든 시험 문서(T10b) ----

/// 구역 0 문단 1이 잠긴 1쪽 hwp(`hwp_fixture(1)`과 글이 같다).
///
/// 잠기는 까닭: 그 문단의 PARA_HEADER 몸을 옛 판 길이(22바이트, 끝의 2바이트 없음)로 줄였다. rhwp는 읽은 뒤
/// 24바이트로 다시 쓰므로 O 단위와 R0' 단위가 전체 해시로도 줄 배치를 뺀 해시로도 다르다(표본에서 본 22→24 차이).
pub fn locked_hwp_fixture() -> Vec<u8> {
    use crate::preserve::records::{parse_recs, units};

    rewrite_hwp_section0(hwp_fixture(1), |sec| {
        let recs = parse_recs(&sec).expect("레코드");
        let start = units(&recs)[1].start;
        shrink_para_header(&sec, start)
    })
}

/// hwp 구역 0 스트림(풀린 레코드)을 `f`로 고친 문서. 원본 압축 플래그대로 다시 싼다.
fn rewrite_hwp_section0(o: Vec<u8>, f: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    use std::io::{Cursor, Write};

    use crate::preserve::records::{cfb_streams, compressed, deflate, plain};

    let s = cfb_streams(&o).expect("시험 문서 CFB");
    let comp = compressed(&s).expect("압축 플래그");
    let out = f(plain(&s, "/BodyText/Section0", comp).expect("Section0"));
    let data = if comp { deflate(&out) } else { out };
    let mut c = cfb::CompoundFile::open(Cursor::new(o)).expect("CFB 열기");
    c.create_stream("/BodyText/Section0").expect("Section0 쓰기").write_all(&data).expect("Section0 쓰기");
    c.flush().expect("CFB 쓰기");
    c.into_inner().into_inner()
}

/// 구역 0의 필드 끝 표지(코드 4)마다 예비 값을 0이 아니게 바꾼 hwp. 한/글이 쓴 누름틀이 그렇고 rhwp는 0으로 다시 쓰므로, 그 문단은
/// 글만 열리고 통째로는 열리지 않는다.
pub fn mark_field_ends(o: Vec<u8>) -> Vec<u8> {
    use crate::preserve::records::{ext_payloads, parse_recs, TAG_PARA_TEXT};

    rewrite_hwp_section0(o, |mut sec| {
        let texts: Vec<_> = parse_recs(&sec).expect("레코드").into_iter().filter(|r| r.tag == TAG_PARA_TEXT).collect();
        for r in texts {
            for (code, p) in ext_payloads(&sec[r.body..r.end]).expect("덧붙은 값") {
                if code == 4 {
                    let reserved = r.body + p.start + 4;
                    sec[reserved..reserved + 2].copy_from_slice(&0x1234u16.to_le_bytes());
                }
            }
        }
        sec
    })
}

/// 스트림 `sec`의 `at`에서 시작하는 PARA_HEADER(몸 24바이트)를 옛 판 길이 22바이트로 줄인다.
/// rhwp는 읽은 뒤 24바이트로 다시 쓰므로 그 문단 자기 부분이 R0'에서 달라진다.
fn shrink_para_header(sec: &[u8], at: usize) -> Vec<u8> {
    use crate::preserve::records::{parse_recs, TAG_PARA_HEADER};

    let recs = parse_recs(sec).expect("레코드");
    let r = recs.iter().find(|r| r.start == at).expect("문단 머리 레코드");
    assert!(r.tag == TAG_PARA_HEADER && r.end - r.body == 24, "PARA_HEADER 24바이트");
    let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (22 << 20);
    let mut out = sec[..r.start].to_vec();
    out.extend_from_slice(&head.to_le_bytes());
    out.extend_from_slice(&sec[r.body..r.body + 22]);
    out.extend_from_slice(&sec[r.end..]);
    out
}

/// 구역 0 문단 1이 잠긴 1쪽 hwpx(`hwpx_fixture(1)`과 글이 같다).
///
/// 잠기는 까닭: 그 문단의 글 조각 `<hp:t>`에 글자 스타일 참조 `charStyleIDRef="0"`을 붙였다. rhwp는 이 속성을
/// 읽지 않고 다시 쓸 때 빼므로 O 단위와 R0' 단위의 정규화 토큰열이 다르다(표본에서 본 차이).
pub fn locked_hwpx_fixture() -> Vec<u8> {
    lock_hwpx_paras(&hwpx_fixture(1), |i| i == 1)
}

/// 모든 문단이 잠긴 1쪽 hwpx. 잠기는 까닭은 `locked_hwpx_fixture`와 같다(모든 문단의 첫 `<hp:t>`).
/// 첫 고침에서 보기만(`NOT_PRESERVABLE`)으로 바뀐다.
pub fn all_locked_hwpx_fixture() -> Vec<u8> {
    lock_hwpx_paras(&hwpx_fixture(1), |_| true)
}

/// `/공문`의 본보기: 지어낸 공문. 본문의 기한 하나와 기간 하나, 기한이 아닌 기간 하나, 이름표 칸 옆의 날짜, 머리말과 각주의 글.
pub fn brief_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(
        &mut doc,
        &[
            "수신: 빛글초등학교장",
            "제목  자료 제출 안내",
            "1. 아래 자료를 2026. 12. 5.(토) 18:00까지 제출해 주시기 바랍니다.",
            "2. 신청 기간: 12. 1.(화) ~ 12. 9.(수)",
            "3. 근무 기간: 2026. 3. 1.부터 2027. 2. 28.까지",
            "",
        ],
    );
    doc.create_table_native(0, 5, 0, 2, 2).expect("표 만들기");
    for (cell, text) in ["제출 기한", "12월 11일", "담당", "홍길동"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, 5, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    doc.insert_footnote_native(0, 1, 3).expect("각주 넣기");
    doc.insert_text_in_footnote_native(0, 1, 0, 0, 1, "각주의 12. 20.까지").expect("각주 글");
    doc.create_header_footer_native(0, true, 0).expect("머리말 만들기");
    doc.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말의 12. 31.까지").expect("머리말 글");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 기한 하나, 기간 하나, 살펴볼 날짜 둘이 든 지어낸 공문.
const BRIEF_TWO: &str = "수신: 빛글초등학교장\n제목  청사 이용과 자료 제출 안내\n\
    1. 12. 9.(수)까지 청사 주차장 이용이 제한됩니다.\n\
    2. 붙임 자료를 12. 5.(토)까지 제출해 주시기 바랍니다.\n\
    3. 12. 15.(화)까지 별관 승강기를 운행하지 않습니다.\n\
    4. 신청 기간: 12. 7.(월) ~ 12. 11.(금)";

/// AI가 할 일을 정리할 지어낸 공문: 규칙이 찾는 기한 둘과 기간 하나, 규칙이 못 읽는 기한 하나, 기한이 없는 할 일 하나, 살펴볼 날짜 하나, 가릴
/// 전화번호. 답은 `ai::fake::FakeDigest::Sample`이 이 글에서 고른다.
const BRIEF_ASKS: &str = "발신: 빛글교육지원청\n수신: 빛글초등학교장\n제목  자료 제출과 연수 안내\n\
    1. 붙임 자료를 12. 5.(토) 18:00까지 공문으로 제출해 주시기 바랍니다.\n\
    2. 연수 신청 기간: 12. 7.(월) ~ 12. 11.(금)\n\
    3. 참가 명단은 12월 넷째 주 수요일까지 보내 주시기 바랍니다.\n\
    4. 이 내용을 학급에 안내해 주시기 바랍니다.\n\
    5. 12. 15.(화)까지 별관 승강기를 운행하지 않습니다.\n\
    제출 기한 | 12. 18.(금)\n담당 | 교무부 홍길동\n문의 | 010-1234-5678";

/// [`BRIEF_ASKS`]로 지은 공문(hwpx).
pub fn brief_asks_fixture() -> Vec<u8> {
    due_case_fixture(BRIEF_ASKS, true)
}

/// `/공문` 재기의 글 하나를 진짜 문서(hwpx)로 짓는다. 줄은 `\n`, `table`이면 `|`가 든 잇닿은 줄들이 표 하나가 되고
/// 칸은 `|`로 가른다. 그 밖의 줄은 문단이다.
pub fn due_case_fixture(text: &str, table: bool) -> Vec<u8> {
    enum Block<'a> {
        Para(&'a str),
        Table(Vec<Vec<&'a str>>),
    }
    let mut blocks: Vec<Block> = Vec::new();
    for line in text.split('\n') {
        if table && line.contains('|') {
            let row = line.split('|').map(str::trim).collect();
            match blocks.last_mut() {
                Some(Block::Table(rows)) => rows.push(row),
                _ => blocks.push(Block::Table(vec![row])),
            }
        } else {
            blocks.push(Block::Para(line));
        }
    }
    let mut paras: Vec<&str> = blocks.iter().map(|b| if let Block::Para(t) = b { t } else { "" }).collect();
    paras.push("");
    let mut doc = blank();
    push_paragraphs(&mut doc, &paras);
    // 뒤의 표부터 놓아야 앞의 문단 번호가 밀리지 않는다.
    for (para, block) in blocks.iter().enumerate().rev() {
        let Block::Table(rows) = block else { continue };
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
        let made = doc.create_table_native(0, para, 0, rows.len() as u16, cols as u16).expect("표 만들기");
        // 첫 문단은 구역 정의 뒤에 표가 놓여 컨트롤 번호가 0이 아니다.
        let made: serde_json::Value = serde_json::from_str(&made).expect("표 만든 답");
        let (at, control) = (made["paraIdx"].as_u64().unwrap() as usize, made["controlIdx"].as_u64().unwrap() as usize);
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                doc.insert_text_in_cell_by_path(0, at, &[(control, r * cols + c, 0)], 0, cell).expect("칸 글");
            }
        }
    }
    doc.export_hwpx_native().expect("hwpx 내보내기")
}

/// 기한이 든 문단 하나뿐이고 그 문단이 잠겨 병합 기준을 만들면 보기만 되는 hwpx.
pub fn view_only_brief_fixture() -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(&mut doc, &["12월 5일까지 냅니다."]);
    lock_hwpx_paras(&doc.export_hwpx_native().expect("hwpx 내보내기"), |_| true)
}

/// 구역 0에서 `which(문단 번호)`인 최상위 문단의 첫 `<hp:t>`에 `charStyleIDRef="0"`을 붙인다.
fn lock_hwpx_paras(o: &[u8], which: impl Fn(usize) -> bool) -> Vec<u8> {
    use crate::preserve::hwpx::top_units;

    rewrite_hwpx_section0(o, |x, pfx| {
        let open = format!("<{pfx}:t>");
        let units = top_units(x, pfx).expect("단위");
        // 뒤에서부터 고쳐 앞 단위의 자리가 밀리지 않게 한다.
        for (k, u) in units.iter().enumerate().rev() {
            if !which(k) {
                continue;
            }
            let at = u.start + x[u.clone()].find(&open).expect("문단의 글 조각");
            x.replace_range(at..at + open.len(), &format!("<{pfx}:t charStyleIDRef=\"0\">"));
        }
    })
}

/// hwpx 구역 0 XML을 `f(XML, 문단 접두어)`로 고친 문서. 다른 항목은 그대로 옮긴다.
fn rewrite_hwpx_section0(o: &[u8], f: impl FnOnce(&mut String, &str)) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};

    use crate::preserve::hwpx::{section_paths, section_prefix};

    let path = section_paths(o).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip 열기");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut f = Some(f);
    for i in 0..z.len() {
        let name = z.by_index_raw(i).expect("항목").name().expect("이름").into_owned();
        if name != path.trim_start_matches('/') {
            w.raw_copy_file(z.by_index_raw(i).expect("항목")).expect("항목 옮기기");
            continue;
        }
        let mut x = String::new();
        z.by_index(i).expect("구역").read_to_string(&mut x).expect("구역 읽기");
        let pfx = section_prefix(&x).expect("접두어");
        if let Some(f) = f.take() {
            f(&mut x, &pfx);
        }
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file(name, opts).expect("구역 쓰기");
        w.write_all(x.as_bytes()).expect("구역 쓰기");
    }
    w.finish().expect("zip 쓰기").into_inner()
}

// ---- 단위 안 잠금(M3a T3) 시험 문서 ----
//
// "머리만 다른 표": rhwp가 표 머리(목록 머리)를 원본과 다르게 다시 쓰고 칸 문단은 그대로 쓰는 표 문단 단위.
// M2 규칙으로는 단위가 통째로 잠기고, 단위 안 지도(`CaptureOptions::inner`)로는 칸 문단 글이 열린다.

/// hwp 표 머리 손잡이: 칸 LIST_HEADER 속성(몸 2..6, u32)의 비트 25. rhwp는 칸 목록 속성을 글 방향·줄바꿈·세로
/// 정렬 비트만으로 다시 짜므로(rhwp `serializer/control.rs` `write_cell_list`) R0'에서 이 비트가 0이 된다.
const HWP_CELL_LIST_MARK: u32 = 1 << 25;

/// 스트림 `sec`의 단위 `unit` 안 모든 LIST_HEADER 속성에 `HWP_CELL_LIST_MARK`를 켠다(크기는 그대로).
fn mark_hwp_cell_lists(sec: &mut [u8], unit: usize) {
    use crate::preserve::records::{parse_recs, units, TAG_LIST_HEADER};

    let recs = parse_recs(sec).expect("레코드");
    let u = units(&recs)[unit];
    let mut n = 0;
    for r in recs.iter().filter(|r| r.start >= u.start && r.end <= u.end && r.tag == TAG_LIST_HEADER) {
        assert!(r.end - r.body >= 6, "LIST_HEADER 몸");
        let a = r.body + 2..r.body + 6;
        let v = u32::from_le_bytes(sec[a.clone()].try_into().expect("4바이트")) | HWP_CELL_LIST_MARK;
        sec[a].copy_from_slice(&v.to_le_bytes());
        n += 1;
    }
    assert!(n > 0, "단위 {unit}에 목록 머리가 없음");
}

/// `edit_fixture(Table)`의 표 머리만 rhwp가 다르게 쓰게 하고 칸4 하나만 참으로 잠근 hwp.
///
/// - 모든 칸 LIST_HEADER(안쪽 표 칸 포함) 속성의 비트 25를 켠다(`HWP_CELL_LIST_MARK`, rhwp는 다시 쓸 때 버린다).
///   그래서 구역 0 문단 1(표 단위)은 M2 규칙으로 잠기고, 칸 문단들은 O = R0'라 단위 안 지도로 열린다.
///   안쪽 표의 칸 목록 머리도 달라 안쪽 표를 품은 칸 0 문단 1은 통째(`whole`)가 아니다.
/// - 칸 3 문단 0("칸4")의 PARA_HEADER를 22바이트로 줄인다(`locked_hwp_fixture`와 같은 손질). 그 칸 문단만 참으로 잠긴다.
///
/// 문단·칸 번호는 `EditFixture::Table`과 같다.
pub fn inner_hwp_fixture() -> Vec<u8> {
    use crate::preserve::records::{parse_recs, units};
    use crate::preserve::tree::hwp_tree;

    rewrite_hwp_section0(edit_fixture(EditFixture::Table), |mut sec| {
        mark_hwp_cell_lists(&mut sec, 1);
        let u = units(&parse_recs(&sec).expect("레코드"))[1];
        let root = hwp_tree(&sec[u.start..u.end]).expect("표 단위 나무");
        let at = root
            .children()
            .next()
            .and_then(|t| t.children().nth(3))
            .and_then(|l| l.children().next())
            .and_then(|p| p.own().next())
            .expect("칸 3 문단 0의 머리")
            .start;
        shrink_para_header(&sec, u.start + at)
    })
}

/// `inner_hwp_fixture`에서 칸 0 문단 1(안쪽 표를 품음)의 PARA_TEXT 안 표 컨트롤 글자(코드 11) 예약 단위를 0 아닌 값으로
/// 바꾼 hwp(③ 확장 컨트롤 덧붙은 값). rhwp는 예약 단위(넷째~일곱째 단위)를 0으로 다시 쓰므로(rhwp `serializer/body_text.rs`
/// `push_extended_ctrl`) 그 칸 문단은 덧붙은 값만 다르다. 바꾼 값은 넷째 단위 `0x1234`(컨트롤 id 둘째·셋째 단위는 그대로).
/// 문단·칸 번호와 글은 `inner_hwp_fixture`와 같다.
pub fn ext_payload_fixture() -> Vec<u8> {
    use crate::preserve::records::{ext_payloads, parse_recs, units, TAG_PARA_TEXT};
    use crate::preserve::tree::hwp_tree;

    rewrite_hwp_section0(inner_hwp_fixture(), |mut sec| {
        let u = units(&parse_recs(&sec).expect("레코드"))[1];
        let root = hwp_tree(&sec[u.start..u.end]).expect("표 단위 나무");
        let para = root
            .children()
            .next()
            .and_then(|t| t.children().next())
            .and_then(|l| l.children().nth(1))
            .expect("칸 0 문단 1");
        let text = para
            .own()
            .map(|r| u.start + r.start..u.start + r.end)
            .find_map(|r| parse_recs(&sec[r.clone()]).ok()?.first().filter(|x| x.tag == TAG_PARA_TEXT).map(|x| (r.start, *x)))
            .expect("칸 0 문단 1의 PARA_TEXT");
        let (at, rec) = text;
        let body = at + rec.body..at + rec.end;
        let pl = ext_payloads(&sec[body.clone()]).expect("덧붙은 값");
        let (_, r) = pl.iter().find(|(c, _)| *c == 11).expect("표 컨트롤 글자(11)");
        let reserved = body.start + r.start + 4;
        assert_eq!(sec[reserved..reserved + 8], [0; 8], "rhwp가 쓴 예약 단위는 0");
        sec[reserved..reserved + 2].copy_from_slice(&0x1234u16.to_le_bytes());
        sec
    })
}

/// hwpx 표 머리 손잡이: 단위 XML `u`의 칸 목록(`tc` 바로 아래 `subList`)마다 `textWidth`를 그 칸의 글 너비
/// (`cellSz@width` − `cellMargin@left` − `cellMargin@right`)로 쓴다.
///
/// 계획이 적은 후보를 차례로 rhwp 0.9.2로 시험해 골랐다(`edit_fixture_hwpx(Table)` 표 단위를 고쳐 열고 다시 쓴 단위가
/// 원본과 같은지): ① `tc`의 `cellMargin` 값(이미 0이 아님, 다른 값으로 바꿔도 rhwp가 그대로 씀), ② `cellSz@width`
/// (그대로 씀), ③ `tc` 속성(OWPML `tc` 속성 `name`·`header`·`hasMargin`·`protect`·`editable`·`dirty`·
/// `borderFillIDRef`를 rhwp가 모두 읽어 그대로 씀; 표 `sz@height`·칸 `cellSz@height`도 그대로)는 모두 원본과 같게
/// 다시 써서 손잡이가 되지 못했다. 칸 목록 머리 `subList`의 `textWidth`·`textHeight`·`hasTextRef`·`linkListIDRef`는
/// rhwp가 읽지 않고 기본값(0)으로 다시 쓴다. 그 가운데 hwp 손잡이(칸 LIST_HEADER 속성)와 같은 자리(칸 목록 머리)이고
/// 값이 뜻을 가질 수 있는 `textWidth`를 골랐다. 차이는 목록 머리에만 있어 칸 문단 글은 O = R0'다.
fn mark_hwpx_cell_lists(u: &str, pfx: &str) -> String {
    #[derive(Default)]
    struct Frame {
        text_width: Option<std::ops::Range<usize>>,
        width: Option<i64>,
        margin: i64,
    }
    // 태그 이름 `<{pfx}:{name}` 뒤 속성 `name="값"`의 값 범위(`u` 안).
    let attr = |tag_at: usize, name: &str| -> Option<std::ops::Range<usize>> {
        let end = tag_at + u[tag_at..].find('>')?;
        let key = format!(" {name}=\"");
        let s = tag_at + u[tag_at..end].find(&key)? + key.len();
        Some(s..s + u[s..end].find('"')?)
    };
    let num = |r: Option<std::ops::Range<usize>>| r.and_then(|r| u[r].parse::<i64>().ok());
    let names = ["tc", "subList", "cellSz", "cellMargin"];
    let mut marks: Vec<(usize, &str, bool)> = Vec::new();
    for n in names {
        for open in [format!("<{pfx}:{n} "), format!("<{pfx}:{n}>")] {
            marks.extend(u.match_indices(&open).map(|(i, _)| (i, n, true)));
        }
        if n == "tc" {
            marks.extend(u.match_indices(&format!("</{pfx}:tc>")).map(|(i, _)| (i, n, false)));
        }
    }
    marks.sort();
    let mut stack: Vec<Frame> = Vec::new();
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for (at, n, open) in marks {
        match (n, open) {
            ("tc", true) => stack.push(Frame::default()),
            ("tc", false) => {
                let f = stack.pop().expect("tc 짝");
                let r = f.text_width.expect("칸 목록의 textWidth");
                edits.push((r, (f.width.expect("cellSz@width") - f.margin).to_string()));
            }
            ("subList", _) => {
                if let Some(f) = stack.last_mut().filter(|f| f.text_width.is_none()) {
                    f.text_width = attr(at, "textWidth");
                }
            }
            ("cellSz", _) => {
                if let Some(f) = stack.last_mut() {
                    f.width = num(attr(at, "width"));
                }
            }
            (_, _) => {
                if let Some(f) = stack.last_mut() {
                    f.margin = num(attr(at, "left")).unwrap_or(0) + num(attr(at, "right")).unwrap_or(0);
                }
            }
        }
    }
    assert!(!edits.is_empty(), "칸이 없는 단위");
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = u.to_string();
    for (r, v) in edits {
        out.replace_range(r, &v);
    }
    out
}

/// hwpx 구역 0의 최상위 문단 `unit`에 표 머리 손잡이(`mark_hwpx_cell_lists`)를 단다. `more`는 그 단위 XML을 더 고친다.
fn mark_hwpx_table_unit(o: &[u8], unit: usize, more: impl FnOnce(String, &str) -> String) -> Vec<u8> {
    use crate::preserve::hwpx::top_units;

    rewrite_hwpx_section0(o, |x, pfx| {
        let r = top_units(x, pfx).expect("단위").swap_remove(unit);
        let marked = more(mark_hwpx_cell_lists(&x[r.clone()], pfx), pfx);
        x.replace_range(r, &marked);
    })
}

/// `edit_fixture_hwpx(Table)`의 표 머리만 rhwp가 다르게 쓰게 하고 칸4 하나만 참으로 잠근 hwpx.
///
/// - 표 머리 손잡이(`mark_hwpx_cell_lists`): 모든 칸 목록(안쪽 표 칸 포함) `subList@textWidth`를 칸 글 너비로 쓴다.
///   rhwp는 이 속성을 읽지 않고 0으로 다시 쓴다(고른 까닭은 그 함수 주석).
/// - 칸 3 문단 0("칸4")의 첫 `<hp:t>`에 `charStyleIDRef="0"`(`locked_hwpx_fixture`와 같은 손질). 그 칸 문단만 참으로 잠긴다.
///
/// 문단·칸 번호는 `EditFixture::Table`과 같다.
pub fn inner_hwpx_fixture() -> Vec<u8> {
    mark_hwpx_table_unit(&edit_fixture_hwpx(EditFixture::Table), 1, |u, pfx| {
        let open = format!("<{pfx}:t>칸4<");
        assert_eq!(u.matches(&open).count(), 1, "칸4 글 조각 하나");
        u.replacen(&open, &format!("<{pfx}:t charStyleIDRef=\"0\">칸4<"), 1)
    })
}

/// 구역 0의 최상위 문단 `unit`에 든 표(안쪽 표까지)의 높이를 모두 `height`로 적고 표 머리 손잡이를 단 문서: 그 문단은 단위 안에서
/// 병합하고, 칸을 고치면 rhwp가 표 높이를 다시 재 더 크게 적는다. hwp의 표 머리는 한/글이 쓰는 길이(몸 46바이트)로 늘린다: rhwp가 만든 문서의
/// 짧은 머리는 다시 쓸 때 길어지고, 길이가 바뀐 머리는 통째로 받는다.
pub fn short_tables(o: Vec<u8>, unit: usize, height: u32, hwpx: bool) -> Vec<u8> {
    use crate::preserve::records::{parse_recs, units, TAG_CTRL_HEADER};

    if hwpx {
        return mark_hwpx_table_unit(&o, unit, |u, pfx| {
            let mut parts = u.split(&format!("<{pfx}:sz ")).map(str::to_string).collect::<Vec<_>>();
            for x in &mut parts[1..] {
                let at = x.find("height=\"").expect("표 높이") + 8;
                let end = at + x[at..].find('"').expect("높이 끝");
                x.replace_range(at..end, &height.to_string());
            }
            parts.join(&format!("<{pfx}:sz "))
        });
    }
    rewrite_hwp_section0(o, |mut sec| {
        mark_hwp_cell_lists(&mut sec, unit);
        let recs = parse_recs(&sec).expect("레코드");
        let u = units(&recs)[unit];
        for r in recs.iter().rev().filter(|r| r.start >= u.start && r.end <= u.end && r.tag == TAG_CTRL_HEADER) {
            if sec[r.body..r.body + 4] == *b" lbt" {
                assert!(r.end - r.body <= 46 && r.body == r.start + 4, "표 머리");
                sec[r.body + 20..r.body + 24].copy_from_slice(&height.to_le_bytes());
                let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (46 << 20);
                sec[r.start..r.body].copy_from_slice(&head.to_le_bytes());
                sec.splice(r.end..r.end, vec![0; 46 - (r.end - r.body)]);
            }
        }
        sec
    })
}

/// `long_table_fixture`의 행 수. 계획은 40행이었으나 rhwp 0.9.2 조판으로 40행은 한 쪽에 들어가 60행으로 했다.
pub const LONG_TABLE_ROWS: u16 = 60;

/// 쪽을 넘는 표 문서(2쪽). 구역 0에 최상위 문단 3개: 문단 0 "표 앞 문단", 문단 1 = `LONG_TABLE_ROWS`행×2열 표
/// (컨트롤 0, 칸 순번은 행 순서, 칸마다 칸 문단 하나 "행{r}-{c}", r·c는 1부터), 문단 2 "표 뒤 문단". 표 머리만 다르게 했다(hwp는
/// `inner_hwp_fixture`, hwpx는 `inner_hwpx_fixture`와 같은 손잡이. 칸 문단은 모두 열린다). `hwpx`면 hwpx.
pub fn long_table_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(&mut doc, &["표 앞 문단", ""]);
    doc.create_table_native(0, 1, 0, LONG_TABLE_ROWS, 2).expect("표 만들기");
    for r in 0..usize::from(LONG_TABLE_ROWS) {
        for c in 0..2 {
            let text = format!("행{}-{}", r + 1, c + 1);
            doc.insert_text_in_cell_by_path(0, 1, &[(0, r * 2 + c, 0)], 0, &text).expect("칸 글");
        }
    }
    let after = doc.get_paragraph_count_native(0).expect("문단 수");
    doc.insert_text_native(0, after - 1, 0, "표 뒤 문단").expect("표 뒤 글");
    inner_table(if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기"), hwpx)
}

/// 문단 1의 표 머리만 rhwp가 다르게 쓰게 한 문서(칸 문단은 모두 열린다): 그 문단은 단위 안에서 병합한다.
pub fn inner_table(o: Vec<u8>, hwpx: bool) -> Vec<u8> {
    if hwpx {
        return mark_hwpx_table_unit(&o, 1, |u, _| u);
    }
    rewrite_hwp_section0(o, |mut sec| {
        mark_hwp_cell_lists(&mut sec, 1);
        sec
    })
}

// ---- M3e 표 고치기 시험 문서(T3) ----

/// 모형 표(구역 0 문단 `para` 컨트롤 0)의 (줄, 칸)을 덮는 칸 순번.
fn model_cell(doc: &DocumentCore, para: usize, path: &[(usize, usize, usize)], row: u16, col: u16) -> usize {
    use rhwp::model::control::Control;

    let mut p = &doc.document().sections[0].paragraphs[para];
    for &(c, cell, cp) in path {
        let Some(Control::Table(t)) = p.controls.get(c) else { panic!("표가 아님") };
        p = &t.cells[cell].paragraphs[cp];
    }
    let Some(Control::Table(t)) = p.controls.first() else { panic!("표가 아님") };
    t.cells
        .iter()
        .position(|c| c.row <= row && row < c.row + c.row_span && c.col <= col && col < c.col + c.col_span)
        .expect("격자 칸")
}

/// 구역 0 문단 `para`의 표(컨트롤 0)에 칸마다 `text(줄, 칸)`을 넣는다(합친 칸은 왼쪽 위 좌표로 한 번).
fn fill_table(doc: &mut DocumentCore, para: usize, text: impl Fn(u16, u16) -> String) {
    use rhwp::model::control::Control;

    let Some(Control::Table(t)) = doc.document().sections[0].paragraphs[para].controls.first() else {
        panic!("표가 아님")
    };
    let cells: Vec<(usize, u16, u16)> = t.cells.iter().enumerate().map(|(i, c)| (i, c.row, c.col)).collect();
    for (i, r, c) in cells {
        doc.insert_text_in_cell_by_path(0, para, &[(0, i, 0)], 0, &text(r, c)).expect("칸 글");
    }
}

/// 문단 `para` 끝에서 나누고 새 문단(그다음 번호)에 `text`를 넣는다.
fn push_after(doc: &mut DocumentCore, para: usize, text: &str) {
    let len = doc.get_paragraph_length_native(0, para).expect("문단 길이");
    doc.split_paragraph_native(0, para, len, None).expect("문단 나누기");
    doc.insert_text_native(0, para + 1, 0, text).expect("글 넣기");
}

/// `table_fixture2`의 구역 첫 문단 표의 컨트롤 순번(문단 0).
pub const TABLE2_FIRST_CONTROL: u32 = 2;
/// `table_fixture2`의 본문 큰 표 자리(구역 0 문단 2, 컨트롤 0).
pub const TABLE2_MAIN_PARA: u32 = 2;
/// `table_fixture2`의 안쪽 2×2 표를 품은 큰 표 칸 (줄, 칸).
pub const TABLE2_INNER_HOST: (u16, u16) = (3, 3);

/// M3e 줄·칸 시험 문서. 구역 0에 최상위 문단 5개(1쪽).
///
/// - 문단 0: 구역 첫 문단 표. 컨트롤 0·1 = 구역·단 정의, 컨트롤 2(`TABLE2_FIRST_CONTROL`) = 2×2 표, 칸 글 "첫{줄}{칸}".
/// - 문단 1: "표 앞 문단".
/// - 문단 2(`TABLE2_MAIN_PARA`): 4×4 표(컨트롤 0). 세로로 합친 칸 (1,0)–(2,0)(row_span 2), 가로로 합친 칸
///   (0,2)–(0,3)(col_span 2). 칸 글 "칸{줄}{칸}"(합친 칸은 왼쪽 위 좌표). 칸 (3,3)(`TABLE2_INNER_HOST`)의 칸 문단 1이
///   안쪽 2×2 표(그 문단의 컨트롤 0, 칸 글 "안{줄}{칸}"), 칸 문단 2는 빈 문단이다.
/// - 문단 3: "표 뒤 문단".
/// - 문단 4: 2×2 표(문서 마지막 문단, 컨트롤 0). 칸 글 "끝{줄}{칸}".
///
/// 큰 표 칸 순번(14칸): 0 (0,0), 1 (0,1), 2 (0,2)·cs2, 3 (1,0)·rs2, 4~6 (1,1)~(1,3), 7~9 (2,1)~(2,3), 10~13 (3,0)~(3,3).
/// 안쪽 표는 칸 13의 칸 문단 1이다(`cell: [{control:0, cell:13, para:1}]`, 컨트롤 0).
///
/// 칸 순번은 합친 뒤의 모형 순번이라 좌표로 찾는다(시험은 `cell_at`·모형을 읽는다). `hwpx`면 hwpx로 내보낸다.
pub fn table_fixture2(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    // 문단 0(빈 문단)을 표로 바꾸면 아래에 빈 문단이 하나 생긴다.
    doc.create_table_native(0, 0, 0, 2, 2).expect("첫 문단 표");
    let first_ctrl = TABLE2_FIRST_CONTROL as usize;
    let cells = 4;
    for i in 0..cells {
        let (r, c) = (i / 2, i % 2);
        doc.insert_text_in_cell_by_path(0, 0, &[(first_ctrl, i, 0)], 0, &format!("첫{r}{c}")).expect("첫 표 글");
    }
    doc.insert_text_native(0, 1, 0, "표 앞 문단").expect("글");
    push_after(&mut doc, 1, "");
    doc.create_table_native(0, 2, 0, 4, 4).expect("큰 표");
    doc.merge_table_cells_native(0, 2, 0, 1, 0, 2, 0).expect("세로 합치기");
    doc.merge_table_cells_native(0, 2, 0, 0, 2, 0, 3).expect("가로 합치기");
    fill_table(&mut doc, 2, |r, c| format!("칸{r}{c}"));
    let host = model_cell(&doc, 2, &[], TABLE2_INNER_HOST.0, TABLE2_INNER_HOST.1);
    doc.create_table_in_cell_by_path_native(0, 2, &[(0, host, 0)], 3, 2, 2, None, None, false).expect("안쪽 표");
    for i in 0..4 {
        let (r, c) = (i / 2, i % 2);
        doc.insert_text_in_cell_by_path(0, 2, &[(0, host, 1), (0, i, 0)], 0, &format!("안{r}{c}")).expect("안쪽 글");
    }
    doc.insert_text_native(0, 3, 0, "표 뒤 문단").expect("글");
    push_after(&mut doc, 3, "");
    doc.create_table_native(0, 4, 0, 2, 2).expect("끝 표");
    fill_table(&mut doc, 4, |r, c| format!("끝{r}{c}"));
    // 표 아래 생긴 빈 문단을 표 문단에 합쳐 표 문단을 문서 마지막 문단으로 둔다.
    let n = doc.get_paragraph_count_native(0).expect("문단 수");
    if n > 5 {
        doc.merge_paragraph_native(0, 5).expect("끝 빈 문단 합치기");
    }
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 큰 표 문서: 문단 0 "표 앞 문단", 문단 1 = `rows`줄×10칸 표(컨트롤 0, 칸 글 "{줄}-{칸}"), 문단 2 "표 뒤 문단".
pub fn big_table_fixture(hwpx: bool, rows: u16) -> Vec<u8> {
    let mut doc = blank();
    doc.begin_batch_native().expect("묶음 시작");
    push_paragraphs(&mut doc, &["표 앞 문단", ""]);
    doc.create_table_native(0, 1, 0, rows, 10).expect("표 만들기");
    fill_table(&mut doc, 1, |r, c| format!("{r}-{c}"));
    let after = doc.get_paragraph_count_native(0).expect("문단 수");
    doc.insert_text_native(0, after - 1, 0, "표 뒤 문단").expect("표 뒤 글");
    doc.end_batch_native().expect("묶음 끝");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// `big_table_fixture`의 표를 한컴이 저장한 문서처럼 만든 것: 줄 경계에서 쪽을 넘고, 칸 문단마다 저장된 줄이 하나 있다. 줄이 없으면 rhwp가 쪽을
/// 나눌 때마다 칸의 수의 제곱만큼 일해서, 큰 표의 시간을 재는 데 맞지 않는다.
pub fn paged_table_fixture(hwpx: bool, rows: u16) -> Vec<u8> {
    let mut doc = DocumentCore::from_bytes(&big_table_fixture(hwpx, rows)).expect("열기");
    doc.set_table_properties_native(0, 1, 0, r#"{"pageBreak":2}"#).expect("쪽에서 나누기");
    let section = &mut doc.document_mut().sections[0];
    let rhwp::model::control::Control::Table(table) = &mut section.paragraphs[1].controls[0] else { panic!("표가 아님") };
    for cell in &mut table.cells {
        let line = LineSeg {
            line_height: 1000,
            text_height: 1000,
            baseline_distance: 850,
            line_spacing: 600,
            segment_width: cell.width as i32 - 1020,
            tag: LineSeg::TAG_SINGLE_SEGMENT_LINE,
            ..Default::default()
        };
        cell.paragraphs.iter_mut().for_each(|p| p.line_segs = vec![line.clone()]);
    }
    section.raw_stream = None;
    if hwpx { doc.export_hwpx_native().expect("hwpx 내보내기") } else { doc.export_hwp_native().expect("hwp 내보내기") }
}

/// 잠김 표 문서. 구역 0에 최상위 문단 7개.
///
/// - 문단 0~2: `EditFixture::Table`과 같다(문단 1 = 2×2 표, 칸 0 문단 1에 안쪽 1×1 표). 문단 1은 표 머리 손잡이
///   (`inner_hwp_fixture`·`inner_hwpx_fixture`와 같은 것)로 Inner 단위다.
/// - 문단 3: 2×2 표(컨트롤 0, 칸 글 "잠{줄}{칸}"). 단위가 잠겼다(hwp는 문단 머리를 22바이트로, hwpx는 첫 `<hp:t>`에
///   `charStyleIDRef`).
/// - 문단 4: "가운데".
/// - 문단 5: 2×2 표(컨트롤 0, 칸 글 "열{줄}{칸}"). 손대지 않아 통째로 열린 단위다.
/// - 문단 6: "끝".
pub fn locked_table_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = build_edit(EditFixture::Table);
    push_after(&mut doc, 2, "");
    doc.create_table_native(0, 3, 0, 2, 2).expect("잠글 표");
    fill_table(&mut doc, 3, |r, c| format!("잠{r}{c}"));
    doc.insert_text_native(0, 4, 0, "가운데").expect("글");
    push_after(&mut doc, 4, "");
    doc.create_table_native(0, 5, 0, 2, 2).expect("열린 표");
    fill_table(&mut doc, 5, |r, c| format!("열{r}{c}"));
    doc.insert_text_native(0, 6, 0, "끝").expect("글");
    if hwpx {
        let x = mark_hwpx_table_unit(&doc.export_hwpx_native().expect("hwpx 내보내기"), 1, |u, _| u);
        lock_hwpx_paras(&x, |i| i == 3)
    } else {
        use crate::preserve::records::{parse_recs, units};

        rewrite_hwp_section0(doc.export_hwp_native().expect("hwp 내보내기"), |mut sec| {
            mark_hwp_cell_lists(&mut sec, 1);
            let start = units(&parse_recs(&sec).expect("레코드"))[3].start;
            shrink_para_header(&sec, start)
        })
    }
}

// ---- 구역 첫 문단(두 번째 바퀴 N3) ----

/// 구역 첫 문단에 심는 차이 하나(rhwp가 원본과 다르게 다시 쓰는 자리. 조사에서 표본에 많던 것들이다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadDiff {
    /// 없음: 첫 문단이 통째로 열린다.
    None,
    /// hwpx: 구역 정의의 `grid`에 `strikeContinue`가 더 있다(rhwp는 읽지 않는다). 구역 정의만 다르다.
    GridAttr,
    /// hwpx: 구역 정의에 `tabStopVal`·`tabStopUnit`이 없다(rhwp는 늘 적는다). 구역 정의만 다르다.
    TabStop,
    /// hwp: 구역 정의 컨트롤 머리(`secd`)가 28바이트다(rhwp는 더 길게 쓴다). 구역 정의만 다르다.
    SecdHead,
    /// 첫 문단에 2×2 표(칸 글 "첫{줄}{칸}")가 있고 표 머리만 다르다(`inner_hwp_fixture`·`inner_hwpx_fixture`와 같은 손잡이).
    TableHead,
    /// 첫 문단 글이 다르다: 통째로 잠긴다(`locked_hwp_fixture`·`locked_hwpx_fixture`와 같은 손질).
    Locked,
    /// 용지 정의를 틀림없이 읽을 수 없다(hwpx: 제본 글자가 rhwp가 모르는 것, hwp: PAGE_DEF 몸이 36바이트): 용지 값을 심지 못한다.
    PageDef,
}

/// `head_fixture`의 최상위 문단 수(표가 있으면 문단 0이 표 문단).
pub const HEAD_PARAS: u32 = 14;
/// `head_fixture`에서 각주가 달린 문단.
pub const HEAD_NOTE_PARA: u32 = 2;
/// `head_fixture`에서 2×2 표(통째로 열림, 칸 글이 두 줄 이상)인 문단.
pub const HEAD_TABLE_PARA: u32 = 4;

/// 두 쪽이 넘는 문서의 구역 첫 문단에 `diff`를 심은 것. 형식에 없는 차이를 부르면 패닉한다.
///
/// 구역 0에 최상위 문단 `HEAD_PARAS`개: 문단 0 "구역 첫 문단"(표가 있으면 표 문단. 구역 정의·단 정의·머리말 "머리말 글"·쪽 번호
/// 자리를 품는다), 문단 `HEAD_NOTE_PARA`에 두 줄이 넘는 각주, 문단 `HEAD_TABLE_PARA`에 표, 나머지는 세 줄쯤 되는 글.
/// 한/글이 쓴 문서처럼 줄 배치가 파일에 적혀 있다(rhwp가 스스로 잰 줄이라는 표지, 비트 31을 껐다. rhwp는 그 표지가 선 줄
/// 배치를 hwpx에 적지 않는다).
pub fn head_fixture(hwpx: bool, diff: HeadDiff) -> Vec<u8> {
    let mut doc = build_head(diff == HeadDiff::TableHead);
    clear_synth_lines(&mut doc);
    if hwpx {
        let x = doc.export_hwpx_native().expect("hwpx 내보내기");
        match diff {
            HeadDiff::None => x,
            HeadDiff::GridAttr => inner_first_para(x, true),
            HeadDiff::TabStop => rewrite_hwpx_section0(&x, |x, _| {
                for name in [" tabStopVal=\"", " tabStopUnit=\""] {
                    let at = x.find(name).expect("탭 속성");
                    let end = at + name.len() + x[at + name.len()..].find('"').expect("속성 끝") + 1;
                    x.replace_range(at..end, "");
                }
            }),
            HeadDiff::TableHead => mark_hwpx_table_unit(&x, 0, |u, _| u),
            HeadDiff::Locked => lock_hwpx_paras(&x, |i| i == 0),
            HeadDiff::PageDef => rewrite_hwpx_section0(&x, |x, _| {
                let at = x.find(" gutterType=\"").expect("제본") + 13;
                let end = at + x[at..].find('"').expect("속성 끝");
                x.replace_range(at..end, "LEFT_AND_RIGHT");
            }),
            HeadDiff::SecdHead => panic!("hwp 전용 차이"),
        }
    } else {
        let o = doc.export_hwp_native().expect("hwp 내보내기");
        match diff {
            HeadDiff::None => o,
            HeadDiff::SecdHead => inner_first_para(o, false),
            HeadDiff::TableHead => rewrite_hwp_section0(o, |mut sec| {
                mark_hwp_cell_lists(&mut sec, 0);
                sec
            }),
            HeadDiff::Locked => rewrite_hwp_section0(o, |sec| shrink_para_header(&sec, 0)),
            HeadDiff::PageDef => rewrite_hwp_section0(o, |sec| shrink_page_def(&sec)),
            HeadDiff::GridAttr | HeadDiff::TabStop => panic!("hwpx 전용 차이"),
        }
    }
}

/// 구역 첫 문단의 구역 정의만 rhwp가 다르게 다시 쓰는 문서로 만든다(`HeadDiff::GridAttr`·`SecdHead`): 그 문단은 안쪽만 열린다.
pub fn inner_first_para(o: Vec<u8>, hwpx: bool) -> Vec<u8> {
    if !hwpx {
        return rewrite_hwp_section0(o, |sec| shrink_secd(&sec));
    }
    rewrite_hwpx_section0(&o, |x, pfx| {
        let at = x.find(&format!("<{pfx}:grid ")).expect("grid") + pfx.len() + 6;
        x.insert_str(at, " strikeContinue=\"0\"");
    })
}

fn build_head(table: bool) -> DocumentCore {
    let mut doc = blank();
    if table {
        doc.create_table_native(0, 0, 0, 2, 2).expect("첫 문단 표");
        // 표는 구역 정의·단 정의 뒤의 컨트롤이라 `fill_table`(컨트롤 0)로는 못 채운다.
        let (ci, cells) = doc.document().sections[0].paragraphs[0]
            .controls
            .iter()
            .enumerate()
            .find_map(|(i, c)| match c {
                rhwp::model::control::Control::Table(t) => {
                    Some((i, t.cells.iter().map(|c| (c.row, c.col)).collect::<Vec<_>>()))
                }
                _ => None,
            })
            .expect("첫 문단 표");
        for (k, (r, c)) in cells.into_iter().enumerate() {
            doc.insert_text_in_cell_by_path(0, 0, &[(ci, k, 0)], 0, &format!("첫{r}{c}")).expect("칸 글");
        }
    } else {
        doc.insert_text_native(0, 0, 0, "구역 첫 문단").expect("첫 문단 글");
        push_after(&mut doc, 0, "");
    }
    let long = |k: u32| format!("{k}번째 문단입니다. {}", "여백을 바꾸면 줄이 다시 나뉘는 본문 글 ".repeat(6).trim_end());
    let mut at = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
    let mut note = false;
    while (at as u32) < HEAD_PARAS {
        if at as u32 == HEAD_TABLE_PARA {
            doc.create_table_native(0, at, 0, 2, 2).expect("표");
            fill_table(&mut doc, at, |r, c| format!("칸{r}{c} {}", "칸 안의 긴 글 ".repeat(8).trim_end()));
            at += 1;
            continue;
        }
        doc.insert_text_native(0, at, 0, &long(at as u32)).expect("본문 글");
        if at as u32 == HEAD_NOTE_PARA {
            doc.insert_footnote_native(0, at, 3).expect("각주");
            let (ci, len) = doc.document().sections[0].paragraphs[at]
                .controls
                .iter()
                .enumerate()
                .find_map(|(i, c)| match c {
                    rhwp::model::control::Control::Footnote(f) => Some((i, f.paragraphs[0].text.chars().count())),
                    _ => None,
                })
                .expect("각주 컨트롤");
            let text = "두 줄이 넘는 각주 글 ".repeat(10);
            doc.insert_text_in_footnote_native(0, at, ci, 0, len, text.trim_end()).expect("각주 글");
            note = true;
        }
        if at as u32 + 1 < HEAD_PARAS {
            push_after(&mut doc, at, "");
        }
        at += 1;
    }
    assert!(note, "각주 문단");
    doc.create_header_footer_native(0, true, 0).expect("머리말 만들기");
    doc.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말 글").expect("머리말 글");
    doc.set_page_number_position_native(0, 5, 0, true).expect("쪽 번호 자리");
    doc
}

/// 모든 문단(칸·머리말·각주 안까지)의 줄 배치에서 rhwp가 스스로 쟀다는 표지(비트 31)를 끈다. hwpx에는 표지가 있는 줄이 적히지 않는다.
pub fn clear_synth_lines(doc: &mut DocumentCore) {
    use rhwp::model::control::Control;
    use rhwp::model::paragraph::Paragraph;

    fn walk(p: &mut Paragraph) {
        for s in &mut p.line_segs {
            s.tag &= 0x7fff_ffff;
        }
        for c in &mut p.controls {
            match c {
                Control::Table(t) => t.cells.iter_mut().for_each(|c| c.paragraphs.iter_mut().for_each(walk)),
                Control::Header(h) => h.paragraphs.iter_mut().for_each(walk),
                Control::Footer(h) => h.paragraphs.iter_mut().for_each(walk),
                Control::Footnote(h) => h.paragraphs.iter_mut().for_each(walk),
                _ => {}
            }
        }
    }
    for s in &mut doc.document_mut().sections {
        s.paragraphs.iter_mut().for_each(walk);
        s.raw_stream = None;
    }
}

/// 스트림 첫 단위의 구역 정의 컨트롤 머리(CTRL_HEADER `secd`) 몸을 28바이트로 줄인다.
fn shrink_secd(sec: &[u8]) -> Vec<u8> {
    use crate::preserve::records::TAG_CTRL_HEADER;

    shrink_first(sec, 28, |r, body| r.tag == TAG_CTRL_HEADER && body.starts_with(b"dces"))
}

/// 스트림 첫 용지 정의(PAGE_DEF)의 몸 40바이트를 36바이트로 줄인다(속성 칸이 없다).
fn shrink_page_def(sec: &[u8]) -> Vec<u8> {
    shrink_first(sec, 36, |r, _| r.tag == crate::preserve::records::TAG_PAGE_DEF)
}

/// 스트림에서 `f`인 첫 레코드의 몸을 앞 `len`바이트만 남긴다.
fn shrink_first(sec: &[u8], len: usize, f: impl Fn(&crate::preserve::records::Rec, &[u8]) -> bool) -> Vec<u8> {
    use crate::preserve::records::parse_recs;

    let recs = parse_recs(sec).expect("레코드");
    let r = recs.iter().find(|r| f(r, &sec[r.body..r.end])).expect("줄일 레코드");
    assert!(r.end - r.body > len, "몸이 {len}바이트보다 길다: {}", r.end - r.body);
    let head = u32::from(r.tag) | (u32::from(r.level) << 10) | ((len as u32) << 20);
    let mut out = sec[..r.start].to_vec();
    out.extend_from_slice(&head.to_le_bytes());
    out.extend_from_slice(&sec[r.body..r.body + len]);
    out.extend_from_slice(&sec[r.end..]);
    out
}

/// `object_fixture(ObjectKind::Table)`의 문단 2(글 "마바사아", 표가 글 처음)의 글자 2 자리에 각주를 더한 문서.
/// 끝에 표가 있는 문단 1의 끝(4)부터 문단 3의 글자 1까지 지우면 경계의 표를 지켜야 하는데 사이 문단에
/// 각주가 있어 고침이 거절된다(`EDIT_FAILED`, 문서 그대로. `tests/edit_body.rs`
/// `unsupported_protected_range_is_rejected_without_change`와 같은 문서).
pub fn refuse_fixture() -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&object_fixture(ObjectKind::Table)).expect("열기");
    core.insert_footnote_native(0, 2, 2).expect("각주 넣기");
    core.export_hwp_native().expect("hwp 내보내기")
}

/// 브라우저 길 시험(e2e)만 쓰는 시험 문서를 더한다(`write_fixture_dir`의 목록과 수는 그대로 둔다).
/// - `edit-objects.hwp`: `object_fixture(ObjectKind::Table)` — 표를 지키는 지우기 장면.
/// - `edit-refuse.hwp`: `refuse_fixture()` — 고침 거절 알림 장면.
/// - `edit-locked.hwp`·`edit-locked.hwpx`: 문단 1이 잠긴 문서 — 잠긴 부분 알림 장면.
/// - `edit-all-locked.hwpx`: 문단이 모두 잠긴 문서 — 첫 고침에서 보기만으로 바뀌는 장면.
/// - `edit-inner.hwp`·`edit-inner.hwpx`: `inner_hwp_fixture()`·`inner_hwpx_fixture()` — 전에는 잠겼던 표 칸에 글을 넣는 장면
///   (문단 1 = 2×2 표, 칸 머리만 rhwp가 다르게 쓴다. 칸4만 참으로 잠겨 있다).
/// - `format.hwp`·`format.hwpx`: `format_fixture(false/true)` — 글자·문단 모양 장면(표 칸 포함).
/// - `format-locked.hwp`·`format-locked.hwpx`: `locked_format_fixture(false/true)` — 홀수 문단이 잠긴 문서(건너뛴 알림 장면).
/// - `pictures.hwp`·`pictures.hwpx`: `e2e_pictures_fixture(false/true)` — 그림 장면.
/// - `tables.hwp`·`tables.hwpx`: `table_fixture2(false/true)` — 표 고치기 장면(구역 첫 문단 표, 합친 칸과 칸 안 표가 든 4×4 표,
///   문서 끝 표).
/// - `tables-locked.hwp`·`tables-locked.hwpx`: `locked_table_fixture(false/true)` — 잠긴 표(문단 3)와 열린 표(문단 5) 장면.
/// - `md-sample.md`: `md_sample()` — 마크다운 장면(제목, 문단 둘, 목록, 표, 코드 덩어리).
/// - `odt-sample.odt`: `odt_sample()` — ODT 열기·고치기·저장 장면(첫 바퀴 F3).
/// - `odt-table.odt`: `odt_table_sample()` — ODT 표 칸 글 고치기 장면.
/// - `letter.hwp`·`letter.hwpx`: `letter_fixture(false/true)` — 공문 표기 검사 장면(두 번째 바퀴 K1).
/// - `letter-locked.hwpx`: `locked_letter_fixture()` — 찾은 곳 하나가 잠긴 공문.
/// - `margin-table.hwp`·`.hwpx`: `margin_table_fixture(false/true)` — 머리말·꼬리말 안의 표 장면.
/// - `cell-note.hwp`·`.hwpx`: `cell_note_fixture(false/true, false)` — 표 칸 안의 각주 장면.
/// - `wide.hwp`·`.hwpx`: `wide_fixture(false/true, 3, ..)` — 머리말·꼬리말·각주까지 찾는 장면.
/// - `wide-long.hwp`: 머리말이 "시험 머리말 둘째 머리말"이고, 첫 쪽의 문단 6이 세 쪽에 걸쳐 처음과 끝에 "별말"이 있는 여덟 쪽 넘는 문서.
/// - `apply-form.hwp`·`.hwpx`: `apply_form_fixture(false/true)` — `/채우기`로 빈칸을 채우는 장면.
/// - `form.hwp`·`.hwpx`: `form_fixture(false/true)` — 빈 양식의 채울 곳을 Tab으로 옮겨 다니며 채우는 장면.
/// - `endnote.hwp`·`.hwpx`, `endnote-long.hwp`·`.hwpx`: `endnote_fixture(false/true, false/true)` — 짧은 미주와 두 단에 걸친 미주 장면.
pub fn write_e2e_fixtures(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let files = [
        ("edit-objects.hwp", object_fixture(ObjectKind::Table)),
        ("edit-refuse.hwp", refuse_fixture()),
        ("edit-locked.hwp", locked_hwp_fixture()),
        ("edit-locked.hwpx", locked_hwpx_fixture()),
        ("edit-all-locked.hwpx", all_locked_hwpx_fixture()),
        ("edit-inner.hwp", inner_hwp_fixture()),
        ("edit-inner.hwpx", inner_hwpx_fixture()),
        ("format.hwp", format_fixture(false)),
        ("format.hwpx", format_fixture(true)),
        ("format-locked.hwp", locked_format_fixture(false)),
        ("format-locked.hwpx", locked_format_fixture(true)),
        ("pictures.hwp", e2e_pictures_fixture(false)),
        ("pictures.hwpx", e2e_pictures_fixture(true)),
        ("tables.hwp", table_fixture2(false)),
        ("tables.hwpx", table_fixture2(true)),
        ("tables-locked.hwp", locked_table_fixture(false)),
        ("tables-locked.hwpx", locked_table_fixture(true)),
        ("md-sample.md", md_sample()),
        ("odt-sample.odt", odt_sample()),
        ("odt-table.odt", odt_table_sample()),
        ("letter.hwp", letter_fixture(false)),
        ("letter.hwpx", letter_fixture(true)),
        ("letter-locked.hwpx", locked_letter_fixture()),
        ("faint.hwp", faint_fixture(false)),
        ("faint.hwpx", faint_fixture(true)),
        ("many.hwp", many_fixture(false)),
        ("many.hwpx", many_fixture(true)),
        ("unseen.hwpx", unseen_fixture()),
        ("margin-table.hwp", margin_table_fixture(false)),
        ("margin-table.hwpx", margin_table_fixture(true)),
        ("cell-note.hwp", cell_note_fixture(false, false)),
        ("cell-note.hwpx", cell_note_fixture(true, false)),
        ("wide.hwp", wide_fixture(false, 3, |_| {})),
        ("wide.hwpx", wide_fixture(true, 3, |_| {})),
        ("wide-long.hwp", wide_fixture(false, 6, |d| {
            d.insert_text_in_header_footer_native(0, true, 0, 0, 6, " 둘째 머리말").expect("머리말 글");
            let long = format!("별말 {}별말 ", "가나다라 마바사 ".repeat(500));
            d.insert_text_native(0, 6, 0, &long).expect("긴 문단");
        })),
        ("boxes.hwp", box_fixture(false, false)),
        ("boxes.hwpx", box_fixture(true, true)),
        ("endnote.hwp", endnote_fixture(false, false)),
        ("endnote.hwpx", endnote_fixture(true, false)),
        ("endnote-long.hwp", endnote_fixture(false, true)),
        ("endnote-long.hwpx", endnote_fixture(true, true)),
        ("brief.hwp", brief_fixture(false)),
        ("brief.hwpx", brief_fixture(true)),
        ("brief-two.hwpx", due_case_fixture(BRIEF_TWO, false)),
        ("brief-asks.hwpx", brief_asks_fixture()),
        ("brief.md", "# 안내\n\n12월 5일까지 냅니다.\n".as_bytes().to_vec()),
        ("memo-link.hwp", memo_link_fixture(false)),
        ("memo-link.hwpx", memo_link_fixture(true)),
        ("zone-link.hwp", zone_link_fixture(false).0),
        ("zone-link.hwpx", zone_link_fixture(true).0),
        ("form.hwp", form_fixture(false)),
        ("form.hwpx", form_fixture(true)),
        ("apply-form.hwp", apply_form_fixture(false)),
        ("apply-form.hwpx", apply_form_fixture(true)),
    ];
    let mut written = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        written.push(path);
    }
    Ok(written)
}

/// 마크다운 장면용 짧은 글(직접 쓴 것, 이름·주소는 지어낸 것). 제목, 문단 둘, 목록, 표 하나, 코드 덩어리 하나.
pub fn md_sample() -> Vec<u8> {
    "# 모임 안내\n\
\n\
이번 달 독서 모임은 둘째 주 토요일에 엽니다. 장소는 가상의 한빛 작은도서관입니다.\n\
\n\
참석하실 분은 미리 알려 주세요. 준비물은 읽은 책 한 권입니다.\n\
\n\
- 첫째 모임 안내\n\
- 둘째 자리 정하기\n\
\n\
| 이름 | 맡은 일 |\n\
| --- | --- |\n\
| 가람 | 장소 |\n\
| 나래 | 간식 |\n\
\n\
```\n\
print(\"모임 시작\")\n\
```\n"
        .as_bytes()
        .to_vec()
}

// ---- M3c 그림 시험 바이트. 저장소에 그림 파일을 두지 않고 `image` 인코더로 만든다. ----

fn picture_pixels(w: u32, h: u32, gray: bool, noise: bool) -> image::DynamicImage {
    let mut seed = 0x2545_f491_u32;
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        if noise {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (seed >> 24) as u8;
            image::Rgb([v, v.wrapping_add(85), v.wrapping_add(170)])
        } else if gray {
            let v = ((x + y) % 256) as u8;
            image::Rgb([v, v, v])
        } else {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        }
    });
    image::DynamicImage::ImageRgb8(img)
}

fn encode_picture(img: &image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).expect("그림 인코딩");
    out.into_inner()
}

/// `w`×`h` PNG.
pub fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    encode_picture(&picture_pixels(w, h, false, false), image::ImageFormat::Png)
}

/// `w`×`h` JPEG. `gray`면 회색 기울기, `noise`면 압축이 안 되는 잡음(큰 파일 만들기).
pub fn jpeg_bytes(w: u32, h: u32, gray: bool, noise: bool) -> Vec<u8> {
    encode_picture(&picture_pixels(w, h, gray, noise), image::ImageFormat::Jpeg)
}

/// `w`×`h` GIF.
pub fn gif_bytes(w: u32, h: u32) -> Vec<u8> {
    encode_picture(&picture_pixels(w, h, false, false), image::ImageFormat::Gif)
}

/// `w`×`h` BMP.
pub fn bmp_bytes(w: u32, h: u32) -> Vec<u8> {
    encode_picture(&picture_pixels(w, h, false, false), image::ImageFormat::Bmp)
}

/// WebP 머리만 있는 바이트(내용으로 가려 거절하는 시험용. 디코딩은 하지 않는다).
pub fn webp_header_bytes() -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&30u32.to_le_bytes());
    v.extend_from_slice(b"WEBPVP8 ");
    v.extend_from_slice(&[0u8; 22]);
    v
}

// ---- M3d 글자·문단 모양 시험 문서 ----

/// `format_fixture`의 모형(내보내기 전).
fn build_format() -> DocumentCore {
    let mut doc = blank();
    push_paragraphs(
        &mut doc,
        &["첫 문단 글", "하나둘셋넷다섯", "둘째 문단 글", "셋째 문단 글", "가\u{0301}나😀다", "다섯째 문단", ""],
    );
    // 빈 문단 6을 표 문단으로 바꾸고 그 아래 빈 문단을 하나 더 만든다(`EditFixture::Table`과 같은 길).
    doc.create_table_native(0, 6, 0, 2, 2).expect("표 만들기");
    // 칸 0: 칸 문단 셋.
    doc.insert_text_in_cell_by_path(0, 6, &[(0, 0, 0)], 0, "칸 첫째").expect("칸 글");
    doc.split_paragraph_in_cell_by_path(0, 6, &[(0, 0, 0)], 4, None).expect("칸 나누기");
    doc.insert_text_in_cell_by_path(0, 6, &[(0, 0, 1)], 0, "칸 둘째").expect("칸 글");
    doc.split_paragraph_in_cell_by_path(0, 6, &[(0, 0, 1)], 4, None).expect("칸 나누기");
    doc.insert_text_in_cell_by_path(0, 6, &[(0, 0, 2)], 0, "칸 셋째").expect("칸 글");
    for (cell, text) in [(1usize, "칸2"), (2, "칸3"), (3, "칸4")] {
        doc.insert_text_in_cell_by_path(0, 6, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    // 칸 1 안, "칸2" 뒤에 1×1 표를 만든다.
    doc.create_table_in_cell_by_path_native(0, 6, &[(0, 1, 0)], 2, 1, 1, None, None, false)
        .expect("칸 안 표 만들기");
    doc.insert_text_in_cell_by_path(0, 6, &[(0, 1, 1), (0, 0, 0)], 0, "안칸 글")
        .expect("안쪽 칸 글");
    let after = doc.get_paragraph_count_native(0).expect("문단 수");
    doc.insert_text_native(0, after - 1, 0, "표 뒤 문단").expect("표 뒤 글");
    doc
}

/// 모양 명령 시험 문서(1쪽, 구역 0). `hwpx`면 hwpx로 내보낸다. 번호는 `tests/format_edit.rs`
/// `format_fixture_layout`이 다시 열어 확인한다.
/// - 문단 0~5: "첫 문단 글"(구역·단 정의 컨트롤 0·1), "하나둘셋넷다섯", "둘째 문단 글", "셋째 문단 글",
///   "가\u{0301}나😀다"(스칼라 5개: 가, 결합 악센트, 나, 😀, 다 → 결합 글자 둘째 자리 1, 😀 자리 3),
///   "다섯째 문단".
/// - 문단 6: 2×2 표(컨트롤 0, 글 없음).
///   - 칸 0: 칸 문단 셋 "칸 첫째"·"칸 둘째"·"칸 셋째" → `cell: [{control:0, cell:0, para:n}]`.
///   - 칸 1: 칸 문단 0 "칸2", 칸 문단 1 = 안쪽 1×1 표 문단, 칸 문단 2 빈 문단.
///     안쪽 칸 글 "안칸 글" → `cell: [{control:0, cell:1, para:1}, {control:0, cell:0, para:0}]`.
///   - 칸 2·3: "칸3"·"칸4".
/// - 문단 7: "표 뒤 문단".
///
/// 스타일·글자 모양은 rhwp 빈 문서 그대로다(스타일 목록은 빈 문서 서식 것: 바탕글·본문·개요 1… 와 글자 스타일).
pub fn format_fixture(hwpx: bool) -> Vec<u8> {
    format_fixture_with(hwpx, false)
}

/// `format_fixture`와 같은 문서. `with_heads`면 글머리표 모양 하나('●')와 번호 모양 하나(1수준 "^1.")를
/// 모형에 직접 덧붙인다(rhwp 빈 문서에는 둘 다 없다). 문단은 아직 아무 머리도 쓰지 않는다.
/// 문단 모양의 `numbering_id`는 1부터 센 순번이다(0 = 없음, 계획 "번호·글머리표" 절, `format_style.rs`
/// `head_path_probe`가 확인한다).
pub fn format_fixture_with(hwpx: bool, with_heads: bool) -> Vec<u8> {
    let mut doc = build_format();
    if with_heads {
        add_heads(&mut doc);
    }
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 글머리표 모양 하나와 번호 모양 하나를 문서 정보 끝에 덧붙인다(원본 DocInfo 바이트는 버린다).
fn add_heads(doc: &mut DocumentCore) {
    use rhwp::model::style::{Bullet, Numbering};

    let info = &mut doc.document_mut().doc_info;
    info.bullets.push(Bullet { bullet_char: '●', check_bullet_char: '☑', ..Bullet::default() });
    let mut n = Numbering { start_number: 1, level_start_numbers: [1; 10], ..Numbering::default() };
    n.level_formats[0] = "^1.".into();
    info.numberings.push(n);
    info.raw_stream = None;
    info.raw_stream_dirty = true;
}

/// 열린 문단과 잠긴 문단이 번갈아 드는 1쪽 문서(`hwp_fixture(1)`과 글이 같다, 문단 10개).
/// 홀수 문단(1·3·5·7·9)이 잠기고 짝수 문단이 열린다. 잠그는 손잡이는 `locked_hwp_fixture`(hwp, PARA_HEADER 22바이트)·
/// `locked_hwpx_fixture`(hwpx, `charStyleIDRef`)와 같다.
pub fn locked_format_fixture(hwpx: bool) -> Vec<u8> {
    lock_paras(if hwpx { hwpx_fixture(1) } else { hwp_fixture(1) }, hwpx, |i| i % 2 == 1)
}

/// `o`(시험 코드가 만든 문서)의 구역 0에서 `which(문단 번호)`인 최상위 문단을 잠근 문서. 글과 문단 수는 같다.
/// hwpx는 그 문단에 글이 있어야 한다.
pub fn lock_paras(o: Vec<u8>, hwpx: bool, which: impl Fn(usize) -> bool) -> Vec<u8> {
    if hwpx {
        return lock_hwpx_paras(&o, which);
    }
    use crate::preserve::records::{parse_recs, units};

    rewrite_hwp_section0(o, |mut sec| {
        let n = units(&parse_recs(&sec).expect("레코드")).len();
        // 뒤에서부터 줄여 앞 단위의 자리가 밀리지 않게 한다.
        for k in (0..n).rev().filter(|k| which(*k)) {
            let start = units(&parse_recs(&sec).expect("레코드"))[k].start;
            sec = shrink_para_header(&sec, start);
        }
        sec
    })
}

// ---- 공문 표기 검사(두 번째 바퀴 K1) ----

/// 표기가 여러 곳 틀린 1쪽 공문(지어낸 글). 구역 0, 최상위 문단 13개. 표기 검사가 찾는 곳은 11곳이고 7곳이 확실하다.
///
/// | 문단 | 글 | 찾는 것 |
/// |---|---|---|
/// | 0~2 | 수신·제목·빈 문단 | 없음 |
/// | 3 | `1. 초등교육과-1234(2026.11.2.)호와 …` | 날짜(문서 번호는 그대로) |
/// | 4 | `2. 다음과 같이 …` | 없음 |
/// | 5 | `  가. 때: 2026년 12월 1일(수) 오후 3시 20분` | 날짜, 요일(화요일이다), 시각 |
/// | 6 | `  나. 곳: 도서관 2026호` | 없음 |
/// | 7 | `  나. 대상: …` | 항목 번호(다) |
/// | 8 | `  라. 예산: 1,200,000원(1인당 2.5점)` | 없음 |
/// | 9 | `2. 문의: …`(전화번호·버전) | 항목 번호(3, 뒤가 없어 확실하지 않음) |
/// | 10 | 2×2 표(컨트롤 0), 칸 3에 `2026.12.1` | 날짜 |
/// | 11·12 | `첨부: 계획서 1부`, `      명단 1부` | 붙임 번호 둘, 수량 뒤 온점, 끝 표시 |
pub fn letter_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(
        &mut doc,
        &[
            "수신: 빛글초등학교장",
            "제목  독서 행사 안내",
            "",
            "1. 초등교육과-1234(2026.11.2.)호와 관련입니다.",
            "2. 다음과 같이 독서 행사를 엽니다.",
            "  가. 때: 2026년 12월 1일(수) 오후 3시 20분",
            "  나. 곳: 도서관 2026호",
            "  나. 대상: 5학년 23명",
            "  라. 예산: 1,200,000원(1인당 2.5점)",
            "2. 문의: 031-2026-1201, 버전 2026.12.1",
            "",
        ],
    );
    // 빈 문단 10을 표 문단으로 바꾸고 그 아래 빈 문단을 하나 더 만든다(`EditFixture::Table`과 같은 길).
    doc.create_table_native(0, 10, 0, 2, 2).expect("표 만들기");
    for (cell, text) in ["모임", "날짜", "첫 모임", "2026.12.1"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, 10, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
    let attach = "첨부: 계획서 1부";
    doc.insert_text_native(0, last, 0, attach).expect("붙임 글");
    doc.split_paragraph_native(0, last, attach.chars().count(), None).expect("문단 나누기");
    doc.insert_text_native(0, last + 1, 0, "      명단 1부").expect("붙임 글");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 종이에서 잘 보이지 않는 글이 섞인 1쪽 문서.
///
/// | 문단 | 글 | 잘 보이는가 |
/// |---|---|---|
/// | 0 | `모임 안내` | 보인다 |
/// | 1 | `일시: 12월 3일 오후 3시` | 보인다 |
/// | 2 | `장소: 도서관 흰 메모` | `흰 메모`가 흰 글자다 |
/// | 3 | `준비물: 연필 작은 메모` | `작은 메모`가 1pt다 |
/// | 4 | `회비: 없음   ` | 보인다(끝의 빈칸만 흰 글자다) |
/// | 5 | `제목 띠` | 보인다(짙은 음영에 흰 글자) |
/// | 6 | `노란 띠 메모` | `메모`가 음영과 같은 노란색이다 |
/// | 7 | `자리: 2층 작은 쪽지` | `작은 쪽지`의 상대 크기가 20%라 2pt로 그려진다 |
/// | 8 | `순서: 노래와 놀이` | 보인다(뒤의 상대 크기가 80%다) |
/// | 9 | 2×2 표(컨트롤 0): `담당`·`홍길동`·`기간`·`이틀` | 짙은 칸의 흰 `담당`은 보이고, 같은 짙은 색의 `홍길동`은 안 보인다 |
pub fn faint_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    let texts = [
        "모임 안내",
        "일시: 12월 3일 오후 3시",
        "장소: 도서관 흰 메모",
        "준비물: 연필 작은 메모",
        "회비: 없음   ",
        "제목 띠",
        "노란 띠 메모",
        "자리: 2층 작은 쪽지",
        "순서: 노래와 놀이",
        "",
    ];
    let table = texts.len() - 1;
    push_paragraphs(&mut doc, &texts);
    for (para, from, look) in [
        (2, 8, r##"{"textColor":"#ffffff"}"##),
        (3, 8, r#"{"fontSize":100}"#),
        (4, 6, r##"{"textColor":"#ffffff"}"##),
        (5, 0, r##"{"textColor":"#ffffff","shadeColor":"#1f3864"}"##),
        (6, 5, r##"{"textColor":"#ffff00","shadeColor":"#ffff00"}"##),
        (7, 7, r#"{"relativeSizes":[20,20,20,20,20,20,20]}"#),
        (8, 4, r#"{"relativeSizes":[80,80,80,80,80,80,80]}"#),
    ] {
        let to = texts[para].chars().count();
        doc.apply_char_format_native(0, para, from, to, look).expect("글자 모양");
    }
    doc.create_table_native(0, table, 0, 2, 2).expect("표 만들기");
    for (cell, text) in ["담당", "홍길동", "기간", "이틀"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, table, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    for (cell, color) in [(0, "#ffffff"), (1, "#1f3864")] {
        doc.set_cell_properties_native(0, table, 0, cell, r##"{"fillType":"solid","fillColor":"#1f3864"}"##).expect("칸 배경");
        doc.apply_char_format_in_cell_by_path(0, table, &[(0, cell, 0)], 0, 3, &format!(r#"{{"textColor":"{color}"}}"#)).expect("칸 글자 모양");
    }
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 같은 말이 든 긴 문단이 많은 문서. 문단 0 `봉사 활동 계획`, 1~20 `활동 N. …`(저마다 두 줄쯤), 21 4×3 표(컨트롤 0): 첫 줄 `이름·학년·맡은 일`, 다음
/// 세 줄은 사람 셋.
pub fn many_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    let mut texts = vec!["봉사 활동 계획".to_owned()];
    texts.extend((1..=20).map(|n| {
        format!("활동 {n}. 마을 도서관에서 책을 닦고 꽂으며, 어린이에게 그림책을 읽어 줍니다. 모이는 곳은 {n}층 큰 방이고 끝나면 함께 자리를 치웁니다.")
    }));
    texts.push(String::new());
    push_paragraphs(&mut doc, &texts.iter().map(String::as_str).collect::<Vec<_>>());
    doc.create_table_native(0, 21, 0, 4, 3).expect("표 만들기");
    let cells = ["이름", "학년", "맡은 일", "하늘", "3학년", "안내", "바다", "4학년", "정리", "나무", "5학년", "기록"];
    for (cell, text) in cells.iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, 21, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 종이만 보아서는 나가는 줄 모를 글이 있는 hwpx. 문단 0 `나들이 안내`, 1 `가린 말: …`(글 앞에 놓인 칠한 글상자가 덮었다), 2 40×3 표(컨트롤 0):
/// 첫 줄 `모둠·아이·할 일`, 첫 열은 모두 합쳐 `가 모둠`, 줄마다 `아이 N`과 `할 일 N`이라 다음 쪽까지 이어진다. 그 뒤 `챙길 것 N`이 70문단.
pub fn unseen_fixture() -> Vec<u8> {
    let mut doc = blank();
    let mut texts = vec!["나들이 안내".to_owned(), "가린 말: 도형 뒤에 숨은 메모".to_owned(), String::new()];
    texts.extend((1..=70).map(|n| format!("챙길 것 {n}")));
    push_paragraphs(&mut doc, &texts.iter().map(String::as_str).collect::<Vec<_>>());
    put_box(&mut doc, 1, (8000, 9500), (40_000, 3000), &["덮은 글상자"]);
    let shape = doc.document().sections[0].paragraphs[1].controls.len() - 1;
    doc.set_shape_properties_native(0, 1, shape, r#"{"fillType":"solid","fillBgColor":14540253}"#).expect("글상자 칠하기");
    doc.create_table_native(0, 2, 0, 41, 3).expect("표 만들기");
    doc.merge_table_cells_native(0, 2, 0, 1, 0, 40, 0).expect("세로 합치기");
    for (cell, text) in ["모둠", "아이", "할 일", "가 모둠"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, 2, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    for n in 1..=40 {
        for (k, text) in [format!("아이 {n}"), format!("할 일 {n}")].iter().enumerate() {
            doc.insert_text_in_cell_by_path(0, 2, &[(0, 2 + 2 * n + k, 0)], 0, text).expect("칸 글");
        }
    }
    doc.export_hwpx_native().expect("hwpx 내보내기")
}

/// `letter_fixture(true)`에서 문단 3(확실한 날짜 하나)이 잠긴 hwpx.
pub fn locked_letter_fixture() -> Vec<u8> {
    lock_hwpx_paras(&letter_fixture(true), |k| k == 3)
}

// ---- 머리말·꼬리말·각주의 글 자리(두 번째 바퀴 N5) ----

/// `zone_fixture`에서 글이 든 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZoneSpot {
    /// 본문 문단 0.
    Body,
    /// 표 칸 1.
    Cell,
    Header,
    Footer,
    Footnote,
    Endnote,
    /// 머리말 문단 1에 든 표의 칸 0.
    TableInHeader,
    /// 표 칸 3에 든 각주(표는 본문 문단 1).
    NoteInCell,
}

impl ZoneSpot {
    /// 그 자리의 처음(글자 0).
    pub fn find(self, core: &DocumentCore) -> crate::protocol::TextPos {
        use crate::protocol::{CellStep, TextPos};
        use rhwp::model::control::Control;
        use rhwp::model::paragraph::Paragraph;

        fn first(paras: &[Paragraph], f: impl Fn(&Control) -> bool) -> (u32, u32) {
            paras
                .iter()
                .enumerate()
                .find_map(|(p, x)| x.controls.iter().position(&f).map(|c| (p as u32, c as u32)))
                .expect("시험 문서의 컨트롤")
        }
        let paras = &core.document().sections[0].paragraphs;
        let step = |control, cell, para| CellStep { control, cell, para };
        let pos = |para, cell| TextPos { section: 0, para, offset: 0, cell };
        let one = |f: fn(&Control) -> bool| {
            let (p, c) = first(paras, f);
            pos(p, vec![step(c, 0, 0)])
        };
        let table = |c: &Control| matches!(c, Control::Table(_));
        match self {
            ZoneSpot::Body => pos(0, vec![]),
            ZoneSpot::Cell => {
                let (p, c) = first(paras, table);
                pos(p, vec![step(c, 1, 0)])
            }
            ZoneSpot::Header => one(|c| matches!(c, Control::Header(_))),
            ZoneSpot::Footer => one(|c| matches!(c, Control::Footer(_))),
            ZoneSpot::Footnote => one(|c| matches!(c, Control::Footnote(_))),
            ZoneSpot::Endnote => one(|c| matches!(c, Control::Endnote(_))),
            ZoneSpot::TableInHeader => {
                let (p, c) = first(paras, |c| matches!(c, Control::Header(_)));
                let Control::Header(h) = &paras[p as usize].controls[c as usize] else { unreachable!() };
                let (q, t) = first(&h.paragraphs, table);
                pos(p, vec![step(c, 0, q), step(t, 0, 0)])
            }
            ZoneSpot::NoteInCell => {
                let (p, c) = first(paras, table);
                let Control::Table(t) = &paras[p as usize].controls[c as usize] else { unreachable!() };
                let (q, n) = first(&t.cells[3].paragraphs, |c| matches!(c, Control::Footnote(_)));
                pos(p, vec![step(c, 3, q), step(n, 0, 0)])
            }
        }
    }
}

/// 구역의 머리말(`header`)이나 꼬리말을 만들고 글을 넣는다. `apply`는 0 양쪽, 1 짝수, 2 홀수.
pub fn put_margin(d: &mut DocumentCore, section: usize, header: bool, apply: u8, text: &str) {
    d.create_header_footer_native(section, header, apply).expect("머리말 만들기");
    d.insert_text_in_header_footer_native(section, header, apply, 0, 0, text).expect("머리말 글");
}

/// 구역 0의 본문 문단 `para`의 글자 1에 각주를 달고 글을 넣는다. 그 문단에 각주가 없어야 한다.
pub fn put_note(d: &mut DocumentCore, para: usize, text: &str) {
    use rhwp::model::control::Control;

    d.insert_footnote_native(0, para, 1).expect("각주 넣기");
    let c = d.document().sections[0].paragraphs[para].controls.iter().position(|c| matches!(c, Control::Footnote(_))).expect("각주");
    d.insert_text_in_footnote_native(0, para, c, 0, 2, text).expect("각주 글");
}

/// 본문 문단 `para`의 글자 `at`에 미주를 달고 문단마다 글을 넣는다. 그 문단에 미주가 없어야 한다.
pub fn put_endnote(d: &mut DocumentCore, para: usize, at: usize, texts: &[&str]) {
    use rhwp::model::control::Control;

    d.insert_endnote_native(0, para, at).expect("미주 넣기");
    let c = d.document().sections[0].paragraphs[para].controls.iter().position(|c| matches!(c, Control::Endnote(_))).expect("미주");
    let mut end = 2;
    for (i, t) in texts.iter().enumerate() {
        if i > 0 {
            d.split_paragraph_in_footnote_native(0, para, c, i - 1, end, None).expect("나누기");
            end = 0;
        }
        d.insert_text_in_footnote_native(0, para, c, i, end, t).expect("미주 글");
        end += t.chars().count();
    }
}

/// 본문이 "첫째 문단"부터 "넷째 문단"까지이고 둘째·셋째·넷째 문단의 첫 글자 뒤에 "봄 미주", "여름 미주", "가을 미주"가 하나씩 있는 문서.
///
/// `long`이면 낮은 종이의 두 단이다. 둘째 미주는 "여름 끝"으로 끝나며 옆 단으로, 셋째 미주는 둘째 쪽으로 넘어간다. 셋째 미주는 옆 단에서
/// 둘째 미주의 처음보다 높은 곳에 있고, 둘째 쪽에는 미주만 있다. rhwp가 미주를 놓는 시간은 줄 수보다 빨리 늘어나므로 글은 넘어갈 만큼만 둔다.
pub fn endnote_fixture(hwpx: bool, long: bool) -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(&mut doc, &["첫째 문단", "둘째 문단", "셋째 문단", "넷째 문단"]);
    let lines = "이어지는 긴 미주의 글 ".repeat(8);
    let lines = lines.trim_end();
    let (mut summer, mut autumn) = (vec!["여름 미주"], vec!["가을 미주"]);
    if long {
        doc.set_column_def_native(0, 2, 0, true, 1134).expect("단 나누기");
        doc.set_page_def_native(0, r#"{"height":30000}"#).expect("용지");
        summer.extend([lines, "여름 끝"]);
        autumn.extend([lines; 3]);
    }
    for (para, texts) in [(1, &vec!["봄 미주"]), (2, &summer), (3, &autumn)] {
        put_endnote(&mut doc, para, 1, texts);
    }
    doc.document_mut().sections[0].raw_stream = None;
    if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기")
}

/// `EditFixture::Plain`(쪽마다 열 문단, "빛글 시험 …")에 모든 쪽의 머리말 "시험 머리말"과 꼬리말 "시험 꼬리말", 문단 2와 4의 각주("시험
/// 각주", "둘째 시험 각주")를 더하고 `f`로 고친 문서.
pub fn wide_fixture(hwpx: bool, pages: u32, f: impl FnOnce(&mut DocumentCore)) -> Vec<u8> {
    let mut doc = build_edit(EditFixture::Plain { pages });
    put_margin(&mut doc, 0, true, 0, "시험 머리말");
    put_margin(&mut doc, 0, false, 0, "시험 꼬리말");
    put_note(&mut doc, 2, "시험 각주");
    put_note(&mut doc, 4, "둘째 시험 각주");
    f(&mut doc);
    doc.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기")
}

/// `EditFixture::Table`에 머리말(문단 0 "머리말 글", 문단 1 표), 꼬리말("꼬리말 글"), 본문 문단 2의 각주("각주 글")와 미주, 칸 3 안의
/// 각주를 더한 문서. 자리는 `ZoneSpot::find`로 찾는다.
pub fn zone_fixture(hwpx: bool) -> Vec<u8> {
    use rhwp::model::control::Control;

    let mut doc = build_edit(EditFixture::Table);
    doc.insert_footnote_native(0, 2, 1).expect("각주 넣기");
    doc.insert_text_in_footnote_native(0, 2, 0, 0, 2, "각주 글").expect("각주 글");
    for (header, text) in [(true, "머리말 글"), (false, "꼬리말 글")] {
        doc.create_header_footer_native(0, header, 0).expect("머리말·꼬리말 만들기");
        doc.insert_text_in_header_footer_native(0, header, 0, 0, 0, text).expect("머리말·꼬리말 글");
    }
    let sec = &mut doc.document_mut().sections[0];
    let (table, noted) = (sec.paragraphs[1].clone(), sec.paragraphs[2].clone());
    for c in sec.paragraphs.iter_mut().take(2).flat_map(|p| &mut p.controls) {
        match c {
            Control::Header(h) => h.paragraphs.push(table.clone()),
            Control::Table(t) => t.cells[3].paragraphs.push(noted.clone()),
            _ => {}
        }
    }
    sec.raw_stream = None;
    doc.insert_endnote_native(0, 2, 3).expect("미주 넣기");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 머리말·꼬리말에 표가 든 한 쪽 문서(머리말 자리가 넉넉해 본문을 덮지 않는다).
///
/// - 본문 문단 0 "본문 첫 문단"(구역·단 정의 뒤에 머리말·꼬리말 컨트롤), 문단 1 = 2×3 표(칸 글 "본{줄}{칸}"), 문단 2 "본문 끝 문단".
/// - 머리말: 문단 0 "머리말 글", 문단 1 = 글자처럼 놓인 2×3 표(칸 글 "머{줄}{칸}", 칸 3에는 문단 "둘째 줄"이 하나 더).
/// - 꼬리말: 문단 0 = 글자처럼 놓이지 않은 2×3 표(칸 글 "꼬{줄}{칸}", 칸 5의 글 뒤에 쪽 번호 필드).
pub fn margin_table_fixture(hwpx: bool) -> Vec<u8> {
    use rhwp::model::control::{AutoNumber, AutoNumberType, Control};

    let mut doc = blank();
    push_paragraphs(&mut doc, &["본문 첫 문단", ""]);
    doc.create_table_native(0, 1, 0, 2, 3).expect("표");
    let mut tables = Vec::new();
    for k in ["머", "꼬", "본"] {
        for i in 0..6 {
            let old = doc.document().sections[0].paragraphs[1].controls.first().map_or(0, |c| match c {
                Control::Table(t) => t.cells[i].paragraphs[0].text.chars().count(),
                _ => 0,
            });
            if old > 0 {
                doc.delete_text_in_cell_by_path(0, 1, &[(0, i, 0)], 0, old).expect("칸 비우기");
            }
            doc.insert_text_in_cell_by_path(0, 1, &[(0, i, 0)], 0, &format!("{k}{}{}", i / 3, i % 3)).expect("칸 글");
        }
        tables.push(doc.document().sections[0].paragraphs[1].clone());
    }
    let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
    doc.insert_text_native(0, last, 0, "본문 끝 문단").expect("글");
    doc.create_header_footer_native(0, true, 0).expect("머리말");
    doc.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말 글").expect("머리말 글");
    doc.create_header_footer_native(0, false, 0).expect("꼬리말");
    let (mut head, foot) = (tables.remove(0), tables.remove(0));
    for c in &mut head.controls {
        if let Control::Table(t) = c {
            t.common.treat_as_char = true;
            t.common.attr |= 1;
        }
    }
    let sec = &mut doc.document_mut().sections[0];
    sec.raw_stream = None;
    for d in std::iter::once(&mut sec.section_def.page_def).chain(sec.paragraphs[0].controls.iter_mut().filter_map(|c| match c {
        Control::SectionDef(d) => Some(&mut d.page_def),
        _ => None,
    })) {
        (d.margin_header, d.margin_footer) = (9000, 9000);
    }
    for c in &mut sec.paragraphs[0].controls {
        match c {
            Control::Header(h) => h.paragraphs.push(head.clone()),
            Control::Footer(f) => f.paragraphs = vec![foot.clone()],
            _ => {}
        }
    }
    let at = |doc: &DocumentCore, header: bool| {
        let is = |c: &Control| if header { matches!(c, Control::Header(_)) } else { matches!(c, Control::Footer(_)) };
        doc.document().sections[0].paragraphs[0].controls.iter().position(is).expect("머리말·꼬리말")
    };
    let h = at(&doc, true);
    doc.split_paragraph_in_cell_by_path(0, 0, &[(h, 0, 1), (0, 3, 0)], 3, None).expect("칸 문단 나누기");
    doc.insert_text_in_cell_by_path(0, 0, &[(h, 0, 1), (0, 3, 1)], 0, "둘째 줄").expect("칸 글");
    let f = at(&doc, false);
    doc.insert_text_in_cell_by_path(0, 0, &[(f, 0, 0), (0, 5, 0)], 3, " ").expect("자리표");
    if let Control::Footer(x) = &mut doc.document_mut().sections[0].paragraphs[0].controls[f] {
        if let Control::Table(t) = &mut x.paragraphs[0].controls[0] {
            let number = AutoNumber { number_type: AutoNumberType::Page, number: 1, assigned_number: 1, ..AutoNumber::default() };
            crate::engine::into_field(&mut t.cells[5].paragraphs[0], 3, Control::AutoNumber(number)).expect("쪽 번호");
        }
    }
    doc.refresh_section_native(0).expect("다시 조판");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 메모와 링크가 든 문서(`tests/memo_link.rs`, `e2e/memo-link.spec.ts`).
///
/// | 문단 | 글 | 든 것 |
/// |---|---|---|
/// | 0 | "메모 둘과 링크" | 0..2 메모(쓴 이 "홍길동", "첫 메모"/"둘째 줄") |
/// | 1 | 2×2 표 | 칸 1 "칸2" 메모(쓴 이 없음, "칸 메모"), 칸 3 "칸4" 메일 링크 |
/// | 2 | (빈 문단) | |
/// | 3 | "웹 주소와 파일 주소" | 0..4 웹 링크, 6..11 파일 링크 |
/// | 4 | "마지막 문단" | |
pub fn memo_link_fixture(hwpx: bool) -> Vec<u8> {
    use rhwp::document_core::hyperlink::HyperlinkTarget;
    use rhwp::model::control::Control;

    let mut doc = blank();
    push_paragraphs(&mut doc, &["메모 둘과 링크", "", "웹 주소와 파일 주소", "마지막 문단"]);
    doc.create_table_native(0, 1, 0, 2, 2).expect("표 만들기");
    for (cell, text) in ["칸1", "칸2", "칸3", "칸4"].iter().enumerate() {
        doc.insert_text_in_cell_by_path(0, 1, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    let body = |p| HyperlinkTarget::body(0, p);
    let cell = |c| HyperlinkTarget { section: 0, para: 1, cell_path: vec![(0, c, 0)] };
    let web = doc.document().sections[0].paragraphs.iter().position(|p| p.text.starts_with("웹")).expect("링크 문단");
    // 메모도 링크처럼 글의 범위에 걸린 필드다. rhwp의 링크 넣기로 자리를 잡고 종류와 내용을 바꾼다.
    let spots = [
        (body(0), 0, 2, "https://a.kr"),
        (cell(1), 0, 2, "https://a.kr"),
        (cell(3), 0, 2, "mailto:a@example.com"),
        (body(web), 0, 4, "https://example.com/길?a=1"),
        (body(web), 6, 11, "https://a.kr"),
    ];
    for (at, from, to, uri) in &spots {
        doc.insert_hyperlink_native(at, *from, *to, uri).expect("링크 넣기");
    }
    let sec = &mut doc.document_mut().sections[0];
    sec.raw_stream = None;
    into_memo(last_field(&mut sec.paragraphs[0]), 1, "홍길동", &["첫 메모", "둘째 줄"]);
    if let Some(Control::Table(t)) = sec.paragraphs[1].controls.iter_mut().find(|c| matches!(c, Control::Table(_))) {
        into_memo(last_field(&mut t.cells[1].paragraphs[0]), 2, "", &["칸 메모"]);
    }
    last_field(&mut sec.paragraphs[web]).command = "file\\:///home/a.hwp;1;0;0;".into();
    doc.refresh_section_native(0).expect("다시 조판");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

fn last_field(p: &mut rhwp::model::paragraph::Paragraph) -> &mut rhwp::model::control::Field {
    use rhwp::model::control::Control;
    p.controls.iter_mut().rev().find_map(|c| if let Control::Field(f) = c { Some(f) } else { None }).expect("필드")
}

/// 링크 필드를 `n`번 메모로 바꾼다.
fn into_memo(f: &mut rhwp::model::control::Field, n: u32, author: &str, texts: &[&str]) {
    use rhwp::model::paragraph::Paragraph;
    f.field_type = rhwp::model::control::FieldType::Memo;
    f.ctrl_id = rhwp::parser::tags::FIELD_MEMO;
    f.command = format!("MEMO/65535/{n}/1650281184/31247371/{author}{}\\;;", if author.is_empty() { "" } else { "/" });
    f.memo_index = n;
    f.hyperlink_format = None;
    f.memo_paragraphs = texts.iter().map(|t| Paragraph { text: (*t).into(), ..Paragraph::new_empty() }).collect();
    for p in &mut f.memo_paragraphs {
        p.char_offsets = (0..p.text.chars().count() as u32).collect();
        p.char_count = p.char_offsets.len() as u32 + 1;
    }
}

/// 여러 쪽에 걸친 메모 넷: 첫 쪽의 문단 0("첫 쪽"), 쪽 나누기 뒤 둘째 쪽의 맨 위 문단("새 쪽의 첫 문단"), 그 아래에서 시작해 넷째 쪽
/// 뒤까지 이어지는 표의 첫 줄("표의 첫 줄")과 끝 줄("표의 끝 줄"). 메모의 글은 저마다 걸린 자리의 이름이다.
pub fn paged_memo_fixture(hwpx: bool) -> Vec<u8> {
    use rhwp::document_core::hyperlink::HyperlinkTarget;
    use rhwp::model::control::Control;

    const ROWS: usize = 160;
    let mut doc = blank();
    push_paragraphs(&mut doc, &["첫째 쪽", "새 쪽 제목", "", "끝"]);
    doc.insert_page_break_native(0, 1, 0).expect("쪽 나눔");
    let title = doc.document().sections[0].paragraphs.iter().position(|p| p.text == "새 쪽 제목").expect("제목");
    let host = title + 1;
    doc.create_table_native(0, host, 0, ROWS as u16, 2).expect("표 만들기");
    let last = (ROWS - 1) * 2;
    for cell in [0, last] {
        doc.insert_text_in_cell_by_path(0, host, &[(0, cell, 0)], 0, "칸글").expect("칸 글");
    }
    let body = |p| HyperlinkTarget::body(0, p);
    let cell = |c| HyperlinkTarget { section: 0, para: host, cell_path: vec![(0, c, 0)] };
    for at in [body(0), body(title), cell(0), cell(last)] {
        doc.insert_hyperlink_native(&at, 0, 2, "https://a.kr").expect("링크 넣기");
    }
    let sec = &mut doc.document_mut().sections[0];
    sec.raw_stream = None;
    into_memo(last_field(&mut sec.paragraphs[0]), 1, "", &["첫 쪽"]);
    into_memo(last_field(&mut sec.paragraphs[title]), 2, "", &["새 쪽의 첫 문단"]);
    if let Some(Control::Table(t)) = sec.paragraphs[host].controls.iter_mut().find(|c| matches!(c, Control::Table(_))) {
        t.page_break = rhwp::model::table::TablePageBreak::RowBreak;
        into_memo(last_field(&mut t.cells[0].paragraphs[0]), 3, "", &["표의 첫 줄"]);
        into_memo(last_field(&mut t.cells[last].paragraphs[0]), 4, "", &["표의 끝 줄"]);
    }
    doc.refresh_section_native(0).expect("다시 조판");
    if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("내보내기")
}

/// 글 자리 `at`의 문단(본문, 표 칸, 머리말·꼬리말, 각주).
pub fn paragraph_at<'a>(core: &'a mut DocumentCore, at: &crate::protocol::TextPos) -> &'a mut rhwp::model::paragraph::Paragraph {
    use rhwp::model::control::Control;
    let mut p = &mut core.document_mut().sections[at.section as usize].paragraphs[at.para as usize];
    for step in &at.cell {
        let paras = match &mut p.controls[step.control as usize] {
            Control::Table(t) => &mut t.cells[step.cell as usize].paragraphs,
            Control::Header(h) => &mut h.paragraphs,
            Control::Footer(f) => &mut f.paragraphs,
            Control::Footnote(n) => &mut n.paragraphs,
            Control::Shape(s) => &mut s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs,
            _ => unreachable!("글이 든 자리"),
        };
        p = &mut paras[step.para as usize];
    }
    p
}

/// `paragraph_at`과 같은 문단을 읽기만 한다.
pub fn paragraph_of<'a>(core: &'a DocumentCore, at: &crate::protocol::TextPos) -> &'a rhwp::model::paragraph::Paragraph {
    use rhwp::model::control::Control;
    at.cell.iter().fold(&core.document().sections[at.section as usize].paragraphs[at.para as usize], |p, step| {
        let paras = match &p.controls[step.control as usize] {
            Control::Table(t) => &t.cells[step.cell as usize].paragraphs,
            Control::Header(h) => &h.paragraphs,
            Control::Footer(f) => &f.paragraphs,
            Control::Footnote(n) => &n.paragraphs,
            Control::Shape(s) => &s.drawing().and_then(|d| d.text_box.as_ref()).expect("글상자").paragraphs,
            _ => unreachable!("글이 든 자리"),
        };
        &paras[step.para as usize]
    })
}

/// 글 자리 `at`에 글자를 차지하지 않는 컨트롤을 놓는다(그 자리에 있던 것들 뒤).
pub fn put_mark(core: &mut DocumentCore, at: &crate::protocol::TextPos, c: rhwp::model::control::Control) {
    let p = paragraph_at(core, at);
    let i = p.control_text_positions().iter().filter(|x| **x <= at.offset as usize).count();
    let raw = p.char_offsets.get(at.offset as usize).copied().unwrap_or(p.char_count);
    crate::engine::open_slot(p, i, raw, c);
}

/// `slot_fixture`가 글 사이에 놓는 것. 앞의 넷은 글자 자리 하나에 놓인 개체이고, 뒤의 셋은 글의 범위에 걸린 필드다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotKind {
    Footnote,
    Equation,
    /// 글자처럼 놓인 그림.
    Picture,
    /// 떠 있는 그림.
    Float,
    Memo,
    Link,
    /// 누름틀.
    ClickHere,
}

impl SlotKind {
    pub const ALL: [SlotKind; 7] =
        [SlotKind::Footnote, SlotKind::Equation, SlotKind::Picture, SlotKind::Float, SlotKind::Memo, SlotKind::Link, SlotKind::ClickHere];

    pub fn is_field(self) -> bool {
        matches!(self, SlotKind::Memo | SlotKind::Link | SlotKind::ClickHere)
    }
}

/// 글이 "앞말뒷말끝말"인 본문 문단 2와 표(문단 1)의 칸 1에 `kind`를 하나씩 놓은 문서(`EditFixture::Table`의 문단들). 개체는 글자 2 앞에
/// 놓이고 필드는 글자 2..4("뒷말")에 걸린다. 메모의 내용은 본문 "본문 메모", 칸 "칸 메모"다.
pub fn slot_fixture(hwpx: bool, kind: SlotKind) -> Vec<u8> {
    use rhwp::document_core::hyperlink::HyperlinkTarget;
    use rhwp::model::control::{Control, Field, FieldType};
    use rhwp::model::paragraph::Paragraph;

    fn cell(doc: &mut DocumentCore) -> &mut Paragraph {
        let Control::Table(t) = &mut doc.document_mut().sections[0].paragraphs[1].controls[0] else { unreachable!() };
        &mut t.cells[1].paragraphs[0]
    }
    const TEXT: &str = "앞말뒷말끝말";
    let mut doc = build_edit(EditFixture::Table);
    let old = doc.document().sections[0].paragraphs[2].text.chars().count();
    doc.delete_text_native(0, 2, 0, old).expect("비우기");
    doc.insert_text_native(0, 2, 0, TEXT).expect("글");
    doc.delete_text_in_cell_by_path(0, 1, &[(0, 1, 0)], 0, 2).expect("칸 비우기");
    doc.insert_text_in_cell_by_path(0, 1, &[(0, 1, 0)], 0, TEXT).expect("칸 글");
    match kind {
        SlotKind::Footnote | SlotKind::Equation => {
            if kind == SlotKind::Footnote {
                doc.insert_footnote_native(0, 2, 2).expect("각주");
                doc.insert_text_in_footnote_native(0, 2, 0, 0, 2, "주").expect("각주 글");
            } else {
                doc.insert_equation_native(0, 2, 2, "a over b", 1000, 0).expect("수식");
            }
            // 칸에는 같은 것을 손으로 옮겨 놓는다. 표가 앞에 있으므로 각주 번호는 칸의 것이 1이다.
            let mut twin = doc.document().sections[0].paragraphs[2].controls[0].clone();
            for (c, n) in [(&mut twin, 1), (&mut doc.document_mut().sections[0].paragraphs[2].controls[0], 2)] {
                let Control::Footnote(f) = c else { continue };
                f.number = n;
                for c in f.paragraphs.iter_mut().flat_map(|p| &mut p.controls) {
                    if let Control::AutoNumber(a) = c {
                        (a.number, a.assigned_number) = (n, n);
                    }
                }
            }
            let mask = doc.document().sections[0].paragraphs[2].control_mask;
            let p = cell(&mut doc);
            crate::engine::open_slot(p, 0, p.char_offsets[2], twin);
            p.control_mask |= mask;
        }
        SlotKind::Picture | SlotKind::Float => {
            put_picture(&mut doc, 2, 2, &[]);
            put_picture(&mut doc, 1, 2, &[(0, 1, 0)]);
            if kind == SlotKind::Picture {
                let inline = |p: &mut Paragraph| {
                    let Some(Control::Picture(x)) = p.controls.iter_mut().find(|c| matches!(c, Control::Picture(_))) else { unreachable!() };
                    x.common.treat_as_char = true;
                    x.common.attr |= 1;
                };
                inline(&mut doc.document_mut().sections[0].paragraphs[2]);
                inline(cell(&mut doc));
            }
        }
        SlotKind::Memo | SlotKind::Link | SlotKind::ClickHere => {
            let at = [HyperlinkTarget::body(0, 2), HyperlinkTarget { section: 0, para: 1, cell_path: vec![(0, 1, 0)] }];
            for t in &at {
                doc.insert_hyperlink_native(t, 2, 4, "https://example.com").expect("링크");
            }
            let change = |p: &mut Paragraph, text: &str, n: u32| {
                let Some(Control::Field(f)) = p.controls.iter_mut().find(|c| matches!(c, Control::Field(_))) else { unreachable!() };
                if kind == SlotKind::Link {
                    return;
                }
                f.hyperlink_format = None;
                if kind == SlotKind::ClickHere {
                    (f.field_type, f.ctrl_id) = (FieldType::ClickHere, rhwp::parser::tags::FIELD_CLICKHERE);
                    f.command = Field::build_clickhere_command("여기에 쓰세요", "");
                    return;
                }
                (f.field_type, f.ctrl_id, f.memo_index) = (FieldType::Memo, rhwp::parser::tags::FIELD_MEMO, n);
                f.command = format!("MEMO/65535/{n}/1650281184/31247371/홍길동/\\;;");
                let mut memo = Paragraph { text: text.into(), ..Paragraph::new_empty() };
                memo.char_offsets = (0..text.chars().count() as u32).collect();
                memo.char_count = memo.char_offsets.len() as u32 + 1;
                f.memo_paragraphs = vec![memo];
            };
            change(cell(&mut doc), "칸 메모", 1);
            change(&mut doc.document_mut().sections[0].paragraphs[2], "본문 메모", 2);
        }
    }
    doc.document_mut().sections[0].raw_stream = None;
    doc.refresh_section_native(0).expect("다시 조판");
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 글 자리 `at`(본문, 칸, 글상자)에 안내문이 `guide`인 누름틀을 만들고 `value`를 넣는다. 값이 안내문과 같으면 파일에서 다시 열 때
/// 빈 틀이 된다.
pub fn put_slot(doc: &mut DocumentCore, at: &crate::protocol::TextPos, guide: &str, value: &str) {
    let (p, o) = (at.para as usize, at.offset as usize);
    let path: Vec<_> = at.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect();
    if path.is_empty() {
        doc.insert_click_here_field_at(0, p, o, guide, "", guide, true).expect("누름틀");
        doc.insert_text_native(0, p, o, value).map(drop)
    } else {
        doc.insert_click_here_field_at_by_path(0, p, &path, o, guide, "", guide, true).expect("누름틀");
        doc.insert_text_in_cell_by_path(0, p, &path, o, value).map(drop)
    }
    .expect("누름틀 글");
}

/// 채울 곳이 셋인 빈 양식.
///
/// | 문단 | 글 | 채울 곳 |
/// |---|---|---|
/// | 0 | "신청서" | |
/// | 1 | 3×2 표: "이름", "", "소속", "", "비고", "" | 칸 1 "이름을 적으세요", 칸 3 "소속을 적으세요" |
/// | 2 | (빈 문단) | |
/// | 3 | "기간은 까지" | 글자 4 앞 "기간을 적으세요" |
/// | 4 | "마지막 문단" | |
pub fn form_fixture(hwpx: bool) -> Vec<u8> {
    use crate::protocol::{CellStep, TextPos};

    let mut doc = blank();
    push_paragraphs(&mut doc, &["신청서", "", "기간은 까지", "마지막 문단"]);
    doc.create_table_native(0, 1, 0, 3, 2).expect("표 만들기");
    for (cell, text) in [(0, "이름"), (2, "소속"), (4, "비고")] {
        doc.insert_text_in_cell_by_path(0, 1, &[(0, cell, 0)], 0, text).expect("칸 글");
    }
    let cell = |cell| TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell, para: 0 }] };
    let line = doc.document().sections[0].paragraphs.iter().position(|p| p.text.starts_with("기간")).expect("기간 문단");
    let spots = [
        (cell(1), "이름을 적으세요"),
        (cell(3), "소속을 적으세요"),
        (TextPos { section: 0, para: line as u32, offset: 4, cell: vec![] }, "기간을 적으세요"),
    ];
    for (at, guide) in &spots {
        put_slot(&mut doc, at, guide, guide);
    }
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// `/채우기`의 본보기: 지어낸 연수 신청서.
///
/// | 문단 | 글 |
/// |---|---|
/// | 0 | "연수 신청서" |
/// | 1 | 3×4 표: "성명", "", "연락처", "" / "소속", "새봄초", "직위", "" / "신청 사유", ""(세 칸을 합친 칸) |
/// | 2 | "같이 가는 사람" |
/// | 3 | 3×3 표: "번호", "이름", "학년" / "1", "", "" / "2", "", "" |
/// | 4 | "신청일:" |
/// | 5 | "보낸 사람: " |
/// | 6 | "위와 같이 신청합니다." |
pub fn apply_form_fixture(hwpx: bool) -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(&mut doc, &["연수 신청서", "", "같이 가는 사람", "", "신청일:", "보낸 사람: ", "위와 같이 신청합니다."]);
    let put = |doc: &mut DocumentCore, para: usize, cells: &[(usize, &str)]| {
        for (cell, text) in cells {
            doc.insert_text_in_cell_by_path(0, para, &[(0, *cell, 0)], 0, text).expect("칸 글");
        }
    };
    // 아래 표부터 만들면 위 문단의 번호가 그대로다.
    doc.create_table_native(0, 3, 0, 3, 3).expect("목록 표");
    put(&mut doc, 3, &[(0, "번호"), (1, "이름"), (2, "학년"), (3, "1"), (6, "2")]);
    doc.create_table_native(0, 1, 0, 3, 4).expect("신청 표");
    doc.merge_table_cells_native(0, 1, 0, 2, 1, 2, 3).expect("합치기");
    put(&mut doc, 1, &[(0, "성명"), (2, "연락처"), (4, "소속"), (5, "새봄초"), (6, "직위"), (8, "신청 사유")]);
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

/// 쌍점으로 끝난 글이 둘인 양식(hwpx): "신청서", "성명:"(잠겼다), "연락처:".
pub fn locked_form_fixture() -> Vec<u8> {
    let mut doc = blank();
    push_paragraphs(&mut doc, &["신청서", "성명:", "연락처:"]);
    lock_hwpx_paras(&doc.export_hwpx_native().expect("hwpx 내보내기"), |i| i == 1)
}

/// `zone_fixture`의 머리말·꼬리말·각주·머리말 안 표의 칸·표 칸의 각주에서, 글의 마지막 한 글자에 링크를 건 문서. 주소는
/// `https://example.com/<순번>`이고 순번은 돌려주는 차례다.
pub fn zone_link_fixture(hwpx: bool) -> (Vec<u8>, Vec<ZoneSpot>) {
    use rhwp::model::control::{Control, Field, FieldType};
    use rhwp::model::hyperlink::destination_command;
    use rhwp::model::paragraph::FieldRange;

    let spots = vec![ZoneSpot::Header, ZoneSpot::Footer, ZoneSpot::Footnote, ZoneSpot::TableInHeader, ZoneSpot::NoteInCell];
    let mut doc = DocumentCore::from_bytes(&zone_fixture(hwpx)).expect("열기");
    for (i, spot) in spots.iter().enumerate() {
        let pos = spot.find(&doc);
        // rhwp의 링크 넣기는 본문과 칸의, 개체가 없는 문단만 받는다. 필드의 시작 칸과 끝 칸을 손으로 연다.
        let p = paragraph_at(&mut doc, &pos);
        let (n, control_idx) = (p.text.chars().count(), p.controls.len());
        let link = Control::Field(Field {
            field_type: FieldType::Hyperlink,
            ctrl_id: rhwp::parser::tags::FIELD_HYPERLINK,
            command: destination_command(&format!("https://example.com/{i}")).expect("주소"),
            field_id: 900 + i as u32,
            ..Default::default()
        });
        crate::engine::open_slot(p, control_idx, p.char_offsets[n - 1], link);
        p.char_count += 8;
        p.control_mask |= 1 << 3 | 1 << 4;
        p.field_ranges.push(FieldRange { start_char_idx: n - 1, end_char_idx: n, control_idx, ..Default::default() });
    }
    doc.document_mut().sections[0].raw_stream = None;
    doc.refresh_section_native(0).expect("조판");
    let o = if hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() };
    (o.expect("내보내기"), spots)
}

/// `EditFixture::Table`에 각주 다섯을 더한 문서. 번호는 문서 차례다.
///
/// | 번호 | 달린 곳(글자 1 자리) | 글 |
/// |---|---|---|
/// | 1 | 본문 문단 0 | "앞 각주" |
/// | 2 | 칸 0 안쪽 표의 칸 "안칸" | "안 각주" |
/// | 3 | 칸 1 "칸2" | "둘째 칸 각주" |
/// | 4 | 칸 3 "칸4" | "주 첫째", "주 둘째", "주 셋째"(세 문단) |
/// | 5 | 본문 문단 2 | "뒤 각주" |
///
/// 각주의 줄 높이가 rhwp의 계산과 다르고 rhwp의 줄 배치 표지가 없다(한/글이 쓴 문서처럼). `inner`면 표의 칸 머리를 rhwp가 다르게
/// 쓰게 해(`inner_hwp_fixture`의 손잡이) 표 문단이 안쪽만 열린다.
pub fn cell_note_fixture(hwpx: bool, inner: bool) -> Vec<u8> {
    cell_notes(hwpx, inner, false)
}

/// `cell_note_fixture`의 각주가 모두 미주인 문서. 앱은 칸에 미주를 달지 않지만 받은 문서에는 있을 수 있다.
pub fn cell_endnote_fixture(hwpx: bool, inner: bool) -> Vec<u8> {
    cell_notes(hwpx, inner, true)
}

fn cell_notes(hwpx: bool, inner: bool, end: bool) -> Vec<u8> {
    use rhwp::model::control::{AutoNumberType, Control};
    use rhwp::model::footnote::Endnote;
    use rhwp::model::paragraph::Paragraph;

    let mut doc = build_edit(EditFixture::Table);
    let mut notes = Vec::new();
    for texts in [&["앞 각주"][..], &["안 각주"], &["둘째 칸 각주"], &["주 첫째", "주 둘째", "주 셋째"], &["뒤 각주"]] {
        doc.insert_footnote_native(0, 2, 1).expect("각주 넣기");
        for (i, t) in texts.iter().enumerate() {
            let end = i.checked_sub(1).map_or(2, |k| texts[k].chars().count() + if k == 0 { 2 } else { 0 });
            if i > 0 {
                doc.split_paragraph_in_footnote_native(0, 2, 0, i - 1, end, None).expect("나누기");
            }
            doc.insert_text_in_footnote_native(0, 2, 0, i, if i > 0 { 0 } else { end }, t).expect("각주 글");
        }
        notes.push(doc.document().sections[0].paragraphs[2].controls[0].clone());
        doc.delete_footnote_native(0, 2, 0).expect("각주 빼기");
    }
    for (c, n) in notes.iter_mut().zip(1..) {
        let Control::Footnote(f) = c else { unreachable!() };
        f.number = n;
        for p in &mut f.paragraphs {
            for l in &mut p.line_segs {
                l.line_height += 100;
                l.text_height += 100;
                l.tag &= !(1u32 << 31);
            }
            for c in &mut p.controls {
                if let Control::AutoNumber(a) = c {
                    (a.number, a.assigned_number) = (n, n);
                    if end {
                        a.number_type = AutoNumberType::Endnote;
                    }
                }
            }
        }
        if end {
            let f = std::mem::take(&mut **f);
            *c = Control::Endnote(Box::new(Endnote { number: f.number, paragraphs: f.paragraphs, after_decoration_letter: f.after_decoration_letter, ..Default::default() }));
        }
    }
    fn cell(p: &mut Paragraph, cell: usize, para: usize) -> &mut Paragraph {
        let Control::Table(t) = &mut p.controls[0] else { unreachable!() };
        &mut t.cells[cell].paragraphs[para]
    }
    let sec = &mut doc.document_mut().sections[0];
    sec.raw_stream = None;
    for (k, note) in notes.into_iter().enumerate() {
        let p = match k {
            0 => &mut sec.paragraphs[0],
            1 => cell(cell(&mut sec.paragraphs[1], 0, 1), 0, 0),
            2 => cell(&mut sec.paragraphs[1], 1, 0),
            3 => cell(&mut sec.paragraphs[1], 3, 0),
            _ => &mut sec.paragraphs[2],
        };
        let (i, raw) = (p.controls.len(), p.char_offsets[1]);
        crate::engine::open_slot(p, i, raw, note);
        p.control_mask |= 1 << 0x11;
    }
    doc.document_mut().extra_streams.retain(|(n, _)| n != "/RhwpLineSegTags");
    if hwpx {
        let o = doc.export_hwpx_native().expect("hwpx 내보내기");
        return if inner { mark_hwpx_table_unit(&o, 1, |u, _| u) } else { o };
    }
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(doc.export_hwp_native().expect("hwp 내보내기"))).expect("CFB");
    if c.is_stream("/RhwpLineSegTags") {
        c.remove_stream("/RhwpLineSegTags").expect("표지 빼기");
    }
    c.flush().expect("CFB 쓰기");
    let o = c.into_inner().into_inner();
    if !inner {
        return o;
    }
    rewrite_hwp_section0(o, |mut sec| {
        mark_hwp_cell_lists(&mut sec, 1);
        sec
    })
}

/// 문단 1의 표를 글자처럼 놓은 문서. 표가 놓인 줄은 한/글이 적는 꼴(표 높이 + 바깥 여백)이고 뒤 문단은 그 아래에 이어진다. 그래야
/// 칸의 줄이 늘 때 rhwp가 표의 높이와 그 줄, 뒤 문단의 자리를 함께 맞춘다(rhwp `tac_host_rows`).
pub fn inline_table(doc: &[u8], hwpx: bool) -> Vec<u8> {
    use rhwp::model::control::Control;

    let mut core = DocumentCore::from_bytes(doc).expect("열기");
    core.set_table_properties_native(0, 1, 0, r#"{"treatAsChar":true}"#).expect("글자처럼");
    clear_synth_lines(&mut core);
    let sec = &mut core.document_mut().sections[0];
    let p = &mut sec.paragraphs[1];
    let Control::Table(t) = &p.controls[0] else { panic!("표") };
    let high = t.common.height as i32 + i32::from(t.outer_margin_top) + i32::from(t.outer_margin_bottom);
    let mut line = p.line_segs.first().cloned().unwrap_or_default();
    (line.line_height, line.text_height, line.baseline_distance, line.tag) = (high, high, high * 17 / 20, 0x60000);
    let mut y = line.vertical_pos + high + line.line_spacing;
    p.line_segs = vec![line];
    for l in sec.paragraphs[2..].iter_mut().flat_map(|q| &mut q.line_segs) {
        l.vertical_pos = y;
        y += l.line_height + l.line_spacing;
    }
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

/// `cell_note_fixture`에서 문단 하나만 rhwp가 다르게 쓰게 한 문서(손질은 `locked_*`와 같다): 칸 1의 각주 문단, `host`면 각주 4가 달린
/// 칸 3의 문단.
pub fn odd_cell_note_fixture(hwpx: bool, host: bool) -> Vec<u8> {
    use crate::preserve::records::{parse_recs, TAG_PARA_HEADER};

    let text = if host { "주 첫째" } else { "둘째 칸 각주" };
    let o = cell_note_fixture(hwpx, true);
    if hwpx {
        return rewrite_hwpx_section0(&o, |x, pfx| {
            let open = format!("<{pfx}:t>");
            let note = x.find(text).expect("각주 글");
            let end = if host { x[..note].rfind(&format!("<{pfx}:footNote")).expect("각주") } else { note };
            let at = x[..end].rfind(&open).expect("글 조각");
            x.replace_range(at..at + open.len(), &format!("<{pfx}:t charStyleIDRef=\"0\">"));
        });
    }
    rewrite_hwp_section0(o, |sec| {
        let raw: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let at = sec.windows(raw.len()).position(|w| w == raw).expect("각주 글");
        let recs = parse_recs(&sec).expect("레코드");
        let mut heads = recs.iter().rev().filter(|r| r.tag == TAG_PARA_HEADER && r.start < at);
        let note = heads.next().expect("각주 문단 머리");
        let odd = if host { heads.find(|r| r.level < note.level).expect("칸 문단 머리") } else { note };
        shrink_para_header(&sec, odd.start)
    })
}

/// 한 쪽짜리 본문에 미주 다섯(hwpx). 수식의 크기를 한/글이 적는 꼴(`sz@protect`)로 바꿔, 수식이 든 최상위 문단은 안쪽만 열린다.
///
/// | 번호 | 달린 본문 문단 | 미주의 문단 |
/// |---|---|---|
/// | 1 | 2 | "앞 미주", 수식 문단 |
/// | 2 | 4(본문에도 수식이 있다) | "주 첫째", "주 둘째", 수식 문단, "주 셋째" |
/// | 3 | 4 | "곁 미주" |
/// | 4 | 6(본문에도 수식이 있다) | "다른 미주". 글 조각도 rhwp가 다르게 써서 이 미주는 잠긴다 |
/// | 5 | 8(통째로 열린다) | "뒤 미주" |
///
/// 미주의 줄 높이는 rhwp의 계산과 다르고 rhwp의 줄 배치 표지가 없다(한/글이 쓴 문서처럼).
pub fn inner_endnote_fixture(columns: u16) -> Vec<u8> {
    use rhwp::model::control::Control;

    let mut doc = build_edit(EditFixture::Plain { pages: 1 });
    if columns > 1 {
        doc.set_column_def_native(0, columns, 0, true, 1134).expect("단 나누기");
    }
    for at in [1, 4, 6] {
        doc.insert_equation_native(0, at, 3, "a over b", 1000, 0).expect("수식");
    }
    let equation = doc.document().sections[0].paragraphs[1].clone();
    let texts: [(usize, usize, &[&str]); 5] =
        [(2, 1, &["앞 미주", ""]), (4, 1, &["주 첫째", "주 둘째", "", "주 셋째"]), (4, 6, &["곁 미주"]), (6, 1, &["다른 미주"]), (8, 1, &["뒤 미주"])];
    for (para, at, texts) in texts {
        doc.insert_endnote_native(0, para, at).expect("미주 넣기");
        let notes = |doc: &DocumentCore| -> Vec<usize> {
            let controls = doc.document().sections[0].paragraphs[para].controls.iter().enumerate();
            controls.filter(|(_, c)| matches!(c, Control::Endnote(_))).map(|(i, _)| i).collect()
        };
        let c = *notes(&doc).last().expect("미주");
        let mut end = 2;
        for (i, t) in texts.iter().enumerate() {
            if i > 0 {
                doc.split_paragraph_in_footnote_native(0, para, c, i - 1, end, None).expect("나누기");
                end = 0;
            }
            doc.insert_text_in_footnote_native(0, para, c, i, end, t).expect("미주 글");
            end += t.chars().count();
        }
    }
    let notes = doc.document_mut().sections[0].paragraphs.iter_mut().flat_map(|p| &mut p.controls);
    for n in notes.filter_map(|c| if let Control::Endnote(n) = c { Some(n) } else { None }) {
        n.paragraphs.iter_mut().filter(|p| p.text.is_empty()).for_each(|p| *p = equation.clone());
        let mut at = 0;
        for l in n.paragraphs.iter_mut().flat_map(|p| &mut p.line_segs) {
            l.line_height += 100;
            l.text_height += 100;
            l.vertical_pos = at;
            l.tag &= !(1u32 << 31);
            at += l.line_height + l.line_spacing;
        }
    }
    doc.document_mut().sections[0].raw_stream = None;
    doc.document_mut().extra_streams.retain(|(n, _)| n != "/RhwpLineSegTags");
    let o = doc.export_hwpx_native().expect("hwpx 내보내기");
    rewrite_hwpx_section0(&o, |x, pfx| {
        let (open, size) = (format!("<{pfx}:equation "), format!("<{pfx}:sz "));
        let mut parts = x.split(&open);
        let mut out = parts.next().expect("앞").to_string();
        for p in parts {
            out += &(open.clone() + &p.replacen(&size, &format!("{size}protect=\"0\" "), 1));
        }
        let word = out.find("다른 미주").expect("잠글 미주");
        out.insert_str(out[..word].rfind(&format!("<{pfx}:t>")).expect("글 조각") + pfx.len() + 3, " charStyleIDRef=\"0\"");
        *x = out;
    })
}

/// `margin_table_fixture`(hwpx)의 머리말 글 끝과 머리말 표의 칸 2 글 끝에 글자처럼 놓인 그림을 넣고, 그 `pic`의 자식 차례를 한/글처럼
/// 바꾼 문서. rhwp는 차례를 자기 것으로 다시 쓰므로 머리말이 하위 나무째로는 같지 않다.
pub fn margin_picture_fixture() -> Vec<u8> {
    margin_objects(false)
}

/// `margin_picture_fixture`의 머리말 글 끝에 글자처럼 놓인 글상자(글 "상자 글")를 하나 더 넣은 문서. 글상자와 머리말 표의 칸에는 줄 배치도
/// 적힌다.
pub fn margin_box_fixture() -> Vec<u8> {
    margin_objects(true)
}

fn margin_objects(boxed: bool) -> Vec<u8> {
    use rhwp::model::control::Control;

    let mut doc = DocumentCore::from_bytes(&margin_table_fixture(true)).expect("열기");
    let shape = boxed.then(|| {
        let mut d = blank();
        d.create_shape_control_native(0, 0, 0, 6000, 2000, 0, 0, true, "TopAndBottom", "textbox", false, false, &[]).expect("글상자");
        let found = d.document().sections[0].paragraphs.iter().flat_map(|p| &p.controls).find(|c| matches!(c, Control::Shape(_))).cloned();
        let Some(Control::Shape(mut s)) = found else { panic!("글상자") };
        let text = s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자 글");
        let first = &mut text.paragraphs[0];
        first.insert_text_at(0, "상자 글");
        first.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
        s
    });
    put_picture(&mut doc, 2, 0, &[]);
    let sec = &mut doc.document_mut().sections[0];
    sec.raw_stream = None;
    let found = sec.paragraphs[2..].iter().flat_map(|p| &p.controls).find(|c| matches!(c, Control::Picture(_))).cloned();
    let Some(Control::Picture(mut pic)) = found else { panic!("그림") };
    pic.common.treat_as_char = true;
    pic.common.attr |= 1;
    for c in &mut sec.paragraphs[0].controls {
        let Control::Header(h) = c else { continue };
        let mut put = |p: &mut rhwp::model::paragraph::Paragraph, width: u32| {
            pic.common.width = width;
            // 문단 끝에 여덟 칸을 차지한다.
            p.controls.push(Control::Picture(pic.clone()));
            p.ctrl_data_records.push(None);
            p.char_count += 8;
        };
        put(&mut h.paragraphs[0], 1000);
        if let Some(s) = &shape {
            let p = &mut h.paragraphs[0];
            p.controls.push(Control::Shape(s.clone()));
            p.ctrl_data_records.push(None);
            p.char_count += 8;
        }
        for c in &mut h.paragraphs[1].controls {
            if let Control::Table(t) = c {
                put(&mut t.cells[2].paragraphs[0], 1200);
            }
        }
    }
    doc.refresh_section_native(0).expect("다시 조판");
    if boxed {
        let header = doc.document().sections[0].paragraphs[0].controls.iter().position(|c| matches!(c, Control::Header(_))).expect("머리말");
        for cell in 0..6 {
            // 빈 글을 넣어 칸의 줄을 잰다.
            doc.insert_text_in_cell_by_path(0, 0, &[(header, 0, 1), (0, cell, 0)], 0, "").expect("칸 줄 재기");
        }
        let sec = &mut doc.document_mut().sections[0];
        let heads = sec.paragraphs[0].controls.iter_mut().filter_map(|c| if let Control::Header(h) = c { Some(h) } else { None });
        for c in heads.flat_map(|h| &mut h.paragraphs[1].controls) {
            let Control::Table(t) = c else { continue };
            for l in t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).flat_map(|p| &mut p.line_segs) {
                l.tag &= !(1 << 31);
            }
        }
    }
    let o = doc.export_hwpx_native().expect("hwpx 내보내기");
    rewrite_hwpx_section0(&o, |x, pfx| {
        let end = x.find(&format!("</{pfx}:header>")).expect("머리말 끝");
        let (head, rest) = x.split_at(end);
        // `imgRect`를 `img` 바로 앞이나 뒤로 옮긴다: 어느 쪽이든 rhwp가 쓴 차례와 다르다.
        let close = format!("</{pfx}:imgRect>");
        let mut out = String::new();
        let open = format!("<{pfx}:pic ");
        let mut parts = head.split(&open);
        out.push_str(parts.next().unwrap_or_default());
        for part in parts {
            let rect = part.find(&format!("<{pfx}:imgRect>")).expect("imgRect")..part.find(&close).expect("imgRect 끝") + close.len();
            let img = part.find("<hc:img ").expect("img");
            let img = img..img + part[img..].find("/>").expect("img 끝") + 2;
            let (a, b) = if rect.start < img.start { (rect, img) } else { (img, rect) };
            let moved = [&part[..a.start], &part[b.clone()], &part[a.end..b.start], &part[a.clone()], &part[b.end..]].concat();
            out.push_str(&format!("{open}{moved}"));
        }
        *x = out + rest;
    })
}

// ---- 본문과 표 칸에 붙은 글상자의 글 ----

/// `box_fixture`에서 글이 든 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoxSpot {
    /// 문단 0의 떠 있는 글상자("상자의 캡션"이 달렸다): 문단 셋("상자 첫째", "상자 둘째", "상자 셋째").
    Plain,
    /// 문단 1의 묶음 안 글상자 둘: "묶음 하나"와 "묶음 둘".
    GroupFirst,
    GroupSecond,
    /// 문단 2의 글상자: "표 앞"과 1×2 표가 든 문단.
    WithTable,
    /// 그 표의 칸 0("왼칸")과 칸 1("오른칸").
    TableCell(u32),
    /// 문단 3의 글자처럼 놓인 글상자: "줄 안 상자".
    Inline,
    /// 문단 4의 세로쓰기 글상자: "세로 글".
    Vertical,
    /// 문단 5의 표 칸 안에 든 글상자: "칸 안 상자".
    InCell,
}

impl BoxSpot {
    /// 그 자리의 처음(글자 0).
    pub fn find(self, core: &DocumentCore) -> crate::protocol::TextPos {
        use crate::protocol::{CellStep, TextPos};
        use rhwp::model::control::Control;

        let step = |control, cell, para| CellStep { control, cell, para };
        let (para, cells): (u32, Vec<(u32, u32)>) = match self {
            BoxSpot::Plain => (0, vec![(0, 0)]),
            BoxSpot::GroupFirst => (1, vec![(0, 0)]),
            BoxSpot::GroupSecond => (1, vec![(1, 0)]),
            BoxSpot::WithTable => (2, vec![(0, 0)]),
            BoxSpot::TableCell(c) => (2, vec![(0, 1), (c, 0)]),
            BoxSpot::Inline => (3, vec![(0, 0)]),
            BoxSpot::Vertical => (4, vec![(0, 0)]),
            BoxSpot::InCell => (5, vec![(0, 0), (0, 0)]),
        };
        // 문단마다 표나 도형은 하나뿐이다.
        let mut p = &core.document().sections[0].paragraphs[para as usize];
        let mut cell = Vec::new();
        for (c, q) in cells {
            let i = p.controls.iter().position(|c| matches!(c, Control::Table(_) | Control::Shape(_))).expect("시험 문서의 개체");
            let paras = match &p.controls[i] {
                Control::Table(t) => &t.cells[c as usize].paragraphs,
                Control::Shape(s) => {
                    let shape = s.textbox_shape_at(c as usize).and_then(|s| s.drawing()).expect("글상자");
                    &shape.text_box.as_ref().expect("글상자").paragraphs
                }
                _ => unreachable!(),
            };
            p = &paras[q as usize];
            cell.push(step(i as u32, c, q));
        }
        TextPos { section: 0, para, offset: 0, cell }
    }
}

/// 글상자마다의 자리(1/7200인치, 종이 왼쪽 위에서)와 크기, 글.
fn put_box(doc: &mut DocumentCore, para: usize, (x, y): (u32, u32), (w, h): (u32, u32), texts: &[&str]) {
    let n = doc.document().sections[0].paragraphs[para].text.chars().count();
    let inline = (x, y) == (0, 0);
    let wrap = if inline { "Square" } else { "InFrontOfText" };
    doc.create_shape_control_native(0, para, n, w, h, x, y, inline, wrap, "textbox", false, false, &[]).expect("글상자 넣기");
    let control = doc.document().sections[0].paragraphs[para].controls.len() - 1;
    for (i, t) in texts.iter().enumerate() {
        if i > 0 {
            let end = texts[i - 1].chars().count();
            doc.split_paragraph_in_cell_by_path(0, para, &[(control, 0, i - 1)], end, None).expect("글상자 문단 나누기");
        }
        doc.insert_text_in_cell_by_path(0, para, &[(control, 0, i)], 0, t).expect("글상자 글");
    }
}

/// 글상자가 여러 꼴로 든 한 쪽 문서(본문 문단 일곱). 자리는 `BoxSpot::find`로 찾는다. `differ`면 문단 0의 글상자 도형을 rhwp가 다르게
/// 다시 쓰게 한다: hwp는 그 SHAPE_COMPONENT 끝에 rhwp가 버리는 네 바이트를, hwpx는 rhwp가 모르는 속성을 붙인다. 그 문단은
/// 통째로 열리지 않고 글상자의 문단만 열린다.
pub fn box_fixture(hwpx: bool, differ: bool) -> Vec<u8> {
    boxes_with(hwpx, differ.then_some(true))
}

/// `box_fixture`와 같고, 표 칸 안 글상자(`BoxSpot::InCell`)의 도형을 rhwp가 다르게 다시 쓰게 한다. 그 표의 문단은 안쪽만 열린다.
pub fn cell_box_fixture(hwpx: bool) -> Vec<u8> {
    boxes_with(hwpx, Some(false))
}

/// `odd`가 참이면 첫 도형을, 거짓이면 마지막 도형(표 칸의 것)을 rhwp가 다르게 다시 쓰게 한다.
fn boxes_with(hwpx: bool, odd: Option<bool>) -> Vec<u8> {
    let doc = build_boxes();
    if hwpx {
        let o = doc.export_hwpx_native().expect("hwpx 내보내기");
        let Some(first) = odd else { return o };
        return rewrite_hwpx_section0(&o, |x, pfx| {
            let open = format!("<{pfx}:rect ");
            let at = if first { x.find(&open) } else { x.rfind(&open) }.expect("사각형 요소") + open.len();
            x.insert_str(at, "keepMe=\"7\" ");
        });
    }
    let o = doc.export_hwp_native().expect("hwp 내보내기");
    let Some(first) = odd else { return o };
    rewrite_hwp_section0(o, |sec| {
        use crate::preserve::records::{parse_recs, TAG_SHAPE_COMPONENT};
        let mut shapes: Vec<_> = parse_recs(&sec).expect("레코드").into_iter().filter(|r| r.tag == TAG_SHAPE_COMPONENT).collect();
        let r = shapes.swap_remove(if first { 0 } else { shapes.len() - 1 });
        let size = (r.end - r.body + 4) as u32;
        assert!(size < 0xfff && r.body == r.start + 4, "짧은 레코드 머리");
        let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (size << 20);
        let mut out = sec[..r.start].to_vec();
        out.extend(head.to_le_bytes());
        out.extend(&sec[r.body..r.end]);
        out.extend([7, 0, 0, 7]);
        out.extend(&sec[r.end..]);
        out
    })
}

fn build_boxes() -> DocumentCore {
    use rhwp::model::control::Control;

    let mut doc = blank();
    push_paragraphs(&mut doc, &["첫째 문단", "둘째 문단", "셋째 문단", "넷째 문단", "다섯째 문단", "", "표 뒤 문단"]);
    doc.create_table_ex_native(0, 5, 0, 1, 2, false, Some(&[9000, 9000]), None).expect("표 만들기");
    put_box(&mut doc, 0, (22000, 12000), (20000, 9000), &["상자 첫째", "상자 둘째", "상자 셋째"]);
    put_box(&mut doc, 1, (10000, 26000), (14000, 5000), &["묶음 하나"]);
    put_box(&mut doc, 1, (28000, 26000), (14000, 5000), &["묶음 둘"]);
    doc.group_shapes_native(0, &[(1, 0), (1, 1)]).expect("묶기");
    put_box(&mut doc, 2, (10000, 36000), (30000, 9000), &["표 앞", ""]);
    put_box(&mut doc, 3, (0, 0), (12000, 3000), &["줄 안 상자"]);
    put_box(&mut doc, 4, (44000, 36000), (6000, 12000), &["세로 글"]);
    // 본문의 표에 글을 넣고, 그 문단을 글상자의 빈 문단 자리에 옮겨 둔다.
    for (c, text) in ["왼칸", "오른칸"].iter().enumerate() {
        doc.insert_text_in_cell_native(0, 5, 0, c, 0, 0, text).expect("표 글");
    }
    let table = doc.document().sections[0].paragraphs[5].clone();
    let Some(Control::Shape(s)) = doc.document_mut().sections[0].paragraphs[2].controls.first_mut() else { unreachable!() };
    s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").paragraphs[1] = table;
    // 본문 문단에 만든 글상자를 문단째 표의 칸에 옮긴다.
    put_box(&mut doc, 6, (30000, 60000), (12000, 4000), &["칸 안 상자"]);
    let sec = &mut doc.document_mut().sections[0];
    // 문단 0의 글상자에 캡션을 단다. 캡션의 글은 글상자의 글이 아니다.
    let mut caption = rhwp::model::paragraph::Paragraph::new_empty_like(&sec.paragraphs[3]);
    caption.insert_text_at(0, "상자의 캡션");
    let s = sec.paragraphs[0].controls.iter_mut().find_map(|c| if let Control::Shape(s) = c { Some(s) } else { None }).expect("도형");
    s.common_mut().attr |= 1 << 29;
    s.drawing_mut().expect("도형").caption = Some(rhwp::model::shape::Caption { paragraphs: vec![caption], ..Default::default() });
    let boxed = sec.paragraphs[6].clone();
    let Some(Control::Table(t)) = sec.paragraphs[5].controls.first_mut() else { unreachable!() };
    t.cells[0].paragraphs[0] = boxed;
    sec.raw_stream = None;
    doc.delete_shape_control_native(0, 6, 0).expect("본문 글상자 지우기");
    doc.document_mut().sections[0].paragraphs[4].controls.iter_mut().for_each(|c| {
        if let Control::Shape(s) = c {
            s.drawing_mut().and_then(|d| d.text_box.as_mut()).expect("글상자").list_attr |= 1;
        }
    });
    doc
}

/// 본문 문단마다 보이는 기호나 번호와 그 깊이(목록 밖이면 `None`), 글.
pub fn outline(core: &DocumentCore) -> Vec<(Option<(String, u8)>, String)> {
    use rhwp::model::paragraph::NumberingMarker;
    use rhwp::model::style::HeadType;
    let info = &core.document().doc_info;
    let one = |p: &rhwp::model::paragraph::Paragraph| {
        let ps = &info.para_shapes[usize::from(p.para_shape_id)];
        let head = match (ps.head_type, &p.numbering_marker) {
            (HeadType::Bullet, _) => Some(info.bullets[usize::from(ps.numbering_id) - 1].bullet_char.to_string()),
            (HeadType::Number, NumberingMarker::Text(t, _)) => Some(t.clone()),
            (HeadType::Number, _) => Some("?".to_owned()),
            _ if ps.para_level >= 110 => return (Some((String::new(), ps.para_level - 110)), p.text.clone()),
            _ => None,
        };
        (head.map(|h| (h, ps.para_level)), p.text.clone())
    };
    core.document().sections[0].paragraphs.iter().map(one).collect()
}

// ---- ODT(첫 바퀴 F1) ----

/// 시험용 ODT `content.xml`: 이름공간을 선언한 뿌리와 `office:body > office:text` 안에 `body`를 그대로 넣는다.
pub fn odt_content_xml(body: &str) -> String {
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<office:document-content",
            " xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"",
            " xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\"",
            " xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"",
            " xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"",
            " xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\"",
            " xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
            " office:version=\"1.3\">",
            "<office:automatic-styles/>",
            "<office:body><office:text>{}</office:text></office:body>",
            "</office:document-content>"
        ),
        body
    )
}

/// 시험용 ODT 묶음: `mimetype`(첫 항목·무압축), `META-INF/manifest.xml`, `content.xml`, `styles.xml`.
pub fn make_odt_parts(mimetype: &str, manifest: &str, content: &str) -> Vec<u8> {
    odt_zip(mimetype, manifest, content, "<office:styles/>")
}

/// 본문(`body`)과 `styles.xml`의 뿌리 안쪽(`styles`)을 함께 정하는 ODT 묶음.
pub fn make_odt_with_styles(body: &str, styles: &str) -> Vec<u8> {
    odt_zip(crate::odt::ODT_MIME, ODT_MANIFEST, &odt_content_xml(body), styles)
}

fn odt_zip(mimetype: &str, manifest: &str, content: &str, styles: &str) -> Vec<u8> {
    use std::io::{Cursor, Write};

    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let styles = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<office:document-styles xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"",
            " xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\"",
            " xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"",
            " office:version=\"1.3\">{}</office:document-styles>"
        ),
        styles
    );
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let entries: [(&str, &str, SimpleFileOptions); 4] = [
        ("mimetype", mimetype, stored),
        ("META-INF/manifest.xml", manifest, deflated),
        ("content.xml", content, deflated),
        ("styles.xml", &styles, deflated),
    ];
    for (name, body, opts) in entries {
        w.start_file(name, opts).expect("ODT 항목");
        w.write_all(body.as_bytes()).expect("ODT 항목 쓰기");
    }
    w.finish().expect("ODT 묶음").into_inner()
}

/// 시험용 ODT `manifest.xml`(암호 정보 없음).
pub const ODT_MANIFEST: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">",
    "<manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>",
    "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/>",
    "<manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/>",
    "</manifest:manifest>"
);

/// `content.xml` 글을 그대로 넣은 ODT 묶음.
pub fn make_odt_with_content(xml: &str) -> Vec<u8> {
    make_odt_parts(crate::odt::ODT_MIME, ODT_MANIFEST, xml)
}

/// 문단 글로 짓는 최소 ODT. 본문 앞에 LibreOffice처럼 `text:sequence-decls`를 둔다(보일 글 없음).
pub fn make_odt(paras: &[&str]) -> Vec<u8> {
    let mut body = String::from(
        "<text:sequence-decls><text:sequence-decl text:display-outline-level=\"0\" text:name=\"Figure\"/></text:sequence-decls>",
    );
    for p in paras {
        let esc = p.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        body.push_str("<text:p text:style-name=\"Standard\">");
        body.push_str(&esc);
        body.push_str("</text:p>");
    }
    make_odt_with_content(&odt_content_xml(&body))
}

/// `odt_sample`의 블록(= 엔진 최상위 문단) 글, 차례대로. 넷째는 표의 칸 글이다(표가 든 문단의 제 글은 비어 있다).
pub const ODT_SAMPLE_TEXTS: [&str; 5] =
    ["빛글 ODT 예", "첫 문단입니다.", "앞 글 굵은 글 뒤 글", "칸 글", "마지막 문단입니다."];

/// 시험·e2e용 ODT 예(첫 바퀴 F3): 제목 하나, 문단 셋(둘째는 `text:span`이 가운데에 섞임), 그 사이에 한 칸짜리 표 하나.
pub fn odt_sample() -> Vec<u8> {
    let body = concat!(
        "<text:sequence-decls><text:sequence-decl text:display-outline-level=\"0\" text:name=\"Table\"/></text:sequence-decls>",
        "<text:h text:style-name=\"Heading_20_1\" text:outline-level=\"1\">빛글 ODT 예</text:h>",
        "<text:p text:style-name=\"Standard\">첫 문단입니다.</text:p>",
        "<text:p text:style-name=\"Standard\">앞 글 <text:span text:style-name=\"T1\">굵은 글</text:span> 뒤 글</text:p>",
        "<table:table table:name=\"표1\"><table:table-column/><table:table-row><table:table-cell>",
        "<text:p text:style-name=\"Standard\">칸 글</text:p></table:table-cell></table:table-row></table:table>",
        "<text:p text:style-name=\"Standard\">마지막 문단입니다.</text:p>",
    );
    make_odt_with_content(&odt_content_xml(body))
}

/// e2e용 ODT 표(받은 신청서 꼴, 값은 지어낸 것): 합친 제목 칸, 이름·빈 칸, 금액(값을 지닌 잠긴 칸)·비고. 열은 4cm와 10cm다.
pub fn odt_table_sample() -> Vec<u8> {
    let col = |name: &str, cm: u32| {
        format!("<style:style style:name=\"{name}\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{cm}cm\"/></style:style>")
    };
    let cell = |attrs: &str, text: &str| format!("<table:table-cell{attrs}><text:p text:style-name=\"Standard\">{text}</text:p></table:table-cell>");
    let rows = [
        cell(" table:number-columns-spanned=\"2\" office:value-type=\"string\"", "신청서") + "<table:covered-table-cell/>",
        cell(" office:value-type=\"string\"", "이름") + "<table:table-cell/>",
        cell("", "금액") + &cell(" office:value-type=\"float\" office:value=\"1000\"", "1,000"),
        cell("", "비고") + &cell("", "없음"),
    ];
    let rows: String = rows.iter().map(|r| format!("<table:table-row>{r}</table:table-row>\n")).collect();
    let body = format!(
        "<text:p text:style-name=\"Standard\">아래를 적어 내세요.</text:p>\n<table:table table:name=\"신청\"><table:table-column table:style-name=\"A\"/><table:table-column table:style-name=\"B\"/>\n{rows}</table:table>\n<text:p text:style-name=\"Standard\">끝.</text:p>"
    );
    let styles = format!("<office:automatic-styles>{}{}</office:automatic-styles>", col("A", 4), col("B", 10));
    make_odt_with_content(&odt_content_xml(&body).replace("<office:automatic-styles/>", &styles))
}

/// 문서의 모든 필드(글상자와 칸 안까지).
pub fn each_field(doc: &rhwp::model::document::Document, visit: &mut impl FnMut(&rhwp::model::control::Field)) {
    crate::preserve::unpen::each(doc, &mut |p| {
        for c in &p.controls {
            if let rhwp::model::control::Control::Field(f) = c {
                visit(f);
            }
        }
    });
}
