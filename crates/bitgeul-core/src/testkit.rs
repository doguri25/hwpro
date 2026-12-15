//! rhwp만으로 시험 문서를 만든다. 남의 표본 파일을 저장소에 넣지 않기 위해서다.
//! 통합 시험·개발 서버는 feature `testkit`으로 켠다.

use std::path::{Path, PathBuf};

use rhwp::DocumentCore;

/// 한 쪽에 넣는 문단 수.
pub const LINES_PER_PAGE: u32 = 10;
/// `encrypted_hwpx_fixture`의 암호.
pub const ENCRYPTED_FIXTURE_PASSWORD: &[u8] = b"1234";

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
    ];
    let mut written = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        written.push(path);
    }
    Ok(written)
}
