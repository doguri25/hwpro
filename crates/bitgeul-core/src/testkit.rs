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
    ];
    let mut written = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        written.push(path);
    }
    Ok(written)
}
