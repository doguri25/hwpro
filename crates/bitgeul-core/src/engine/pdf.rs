//! PDF 만들기(첫 바퀴 B1). rhwp의 호환 길(쪽 SVG → svg2pdf)만 쓴다. 직접 Skia 길은 두 번째 바퀴.
//!
//! - 문서 작업 스레드에서 돈다(`DocumentCore`는 `Sync`가 아니다). 문서를 바꾸지 않는다(`&self`).
//! - 인쇄용 모양(`RenderProfile::Print`)으로 그린다: 편집 표시(빈 누름틀 안내문 등)는 들어가지 않는다.
//! - 글꼴은 이 컴퓨터에 깔린 것과 앱에 실린 것(`docfonts`)만 읽는다. 웹 글꼴 내려받기(`native_webfonts::prepare`)는 부르지 않는다
//!   (`clippy.toml`이 막는다) — PDF 만들기는 소켓을 만들지 않는다.
//! - 글꼴을 넣지 못한 쪽은 rhwp가 글자를 윤곽선으로 그린다(`PathsFallback`). 그 쪽 번호를 `text_as_paths`로
//!   알려 화면이 "그 쪽의 글자는 선택·검색이 되지 않는다"고 말하게 한다. 그마저 못 해 쪽을 건너뛴 경우
//!   (`SkippedSubsetError`)는 쪽이 빠진 PDF이므로 실패(`PDF_FAILED`)로 본다.
//!
//! 파일에 쓰기 전 확인(`check_pdf`)도 여기 둔다. 쓰기 자체는 `session`이 `fsio`의 단계 쓰기로 한다.

use std::path::Path;

use rhwp::paint::RenderProfile;
use rhwp::renderer::pdf::{PdfExportOptions, SvgPdfPageStatus};

use super::DocEngine;
use crate::fsio;
use crate::protocol::ErrorCode;

/// 만든 PDF.
#[derive(Debug, Clone)]
pub struct PdfOut {
    pub bytes: Vec<u8>,
    /// 요청한 쪽 수(= PDF의 쪽 수).
    pub pages: u32,
    /// 글자가 글꼴이 아니라 윤곽선으로 들어간 쪽(**1부터**인 문서 쪽 번호, 오름차순). 그 쪽 글은 선택·검색되지 않는다.
    pub text_as_paths: Vec<u32>,
}

/// PDF로 쓴 결과. 경로는 들지 않는다(화면에는 이름만 간다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfWritten {
    /// 쓴 파일 이름(`보고서.pdf`, 겹치면 `보고서 (2).pdf`).
    pub name: String,
    pub pages: u32,
    /// `PdfOut::text_as_paths`와 같다(1부터).
    pub text_as_paths: Vec<u32>,
}

impl DocEngine {
    /// 고른 쪽(**0부터**, `pages_range::parse`의 결과)만 PDF로 만든다. 빈 목록이나 없는 쪽이면 `PAGE_RANGE`.
    /// rhwp가 실패하거나 한 쪽이라도 건너뛰었으면(`SkippedSubsetError`) `PDF_FAILED`.
    pub fn export_pdf(&mut self, pages: &[u32]) -> Result<PdfOut, ErrorCode> {
        self.export_pdf_with(pages, None)
    }

    /// `export_pdf`와 같되, 글꼴을 `fonts` 폴더에서 먼저 찾는다(앱에 실린 글꼴을 푼 폴더).
    pub fn export_pdf_with(&mut self, pages: &[u32], fonts: Option<&Path>) -> Result<PdfOut, ErrorCode> {
        if pages.is_empty() || pages.iter().any(|&p| p >= self.page_count()) {
            return Err(ErrorCode::PageRange);
        }
        // 한 번에 여러 쪽을 이어 그리므로 쪽 사이에는 버리지 못한다.
        self.settle();
        let options = PdfExportOptions { font_paths: fonts.map(Path::to_path_buf).into_iter().collect(), ..PdfExportOptions::default() };
        let export = self
            .core
            .render_pages_pdf_native_with_report(pages, RenderProfile::Print, &options)
            .map_err(|e| {
                // rhwp 원문은 로그에만(문서 내용·경로가 들어 있지 않은 렌더 오류 문구다).
                eprintln!("빛글: PDF 만들기 실패: {e}");
                ErrorCode::PdfFailed
            })?;
        let mut text_as_paths = Vec::new();
        for report in &export.pages {
            let page = pages.get(report.request_index).copied().ok_or(ErrorCode::PdfFailed)?;
            match report.status {
                SvgPdfPageStatus::EmbeddingEnabled => {}
                SvgPdfPageStatus::PathsRequested | SvgPdfPageStatus::PathsFallback => text_as_paths.push(page + 1),
                SvgPdfPageStatus::SkippedSubsetError => {
                    eprintln!("빛글: PDF 만들기 실패: {}쪽을 넣지 못함", page + 1);
                    return Err(ErrorCode::PdfFailed);
                }
            }
        }
        text_as_paths.sort_unstable();
        text_as_paths.dedup();
        #[allow(unused_mut)]
        let mut bytes = export.bytes;
        #[cfg(feature = "testkit")]
        if FAIL_ONCE.with(|f| f.replace(false)) {
            // 망가진 PDF를 흉내 낸다: 끝 표시(`%%EOF`)를 지운다. 쓰기 전 확인에서 걸려야 한다.
            while let Some(i) = find_last(&bytes, b"%%EOF") {
                bytes.truncate(i);
            }
        }
        Ok(PdfOut { bytes, pages: pages.len() as u32, text_as_paths })
    }
}

impl DocEngine {
    /// 문서가 쓰는 글꼴 이름: 글꼴 표에 적힌 것과, 그것을 그릴 때의 이름(신명 궁서 → 궁서).
    pub fn font_names(&self) -> Vec<String> {
        let info = &self.core.document().doc_info;
        let mut names: Vec<String> = Vec::new();
        for f in info.font_faces.iter().flatten() {
            if !names.contains(&f.name) {
                names.push(f.name.clone());
            }
        }
        let hangul: Vec<String> = info.font_faces.first().into_iter().flatten().map(|f| f.name.clone()).collect();
        for f in super::format_state::drawn_fonts(info, &hangul) {
            if !names.contains(&f.drawn) {
                names.push(f.drawn);
            }
        }
        names
    }
}

/// 겹치는 이름을 피할 때 `(2)`부터 몇까지 볼지.
const MAX_SUFFIX: u32 = 999;

/// 이름 바이트 한도. 파일 이름은 255바이트까지인데 ` (999).pdf`를 붙일 자리를 남긴다(한글은 글자당 3바이트).
const MAX_STEM_BYTES: usize = 200;

/// 쓰기 실패의 갈래.
enum WriteFail {
    /// 폴더에 쓸 권한이 없다.
    ReadOnly,
    /// 확인하는 사이 같은 이름이 생겼다(덮지 않는 쓰기에서만).
    Taken,
    Code(ErrorCode),
}

/// 문서 옆(`dir`)에 `<stem>.pdf`로 쓴다. 겹치면 `(2)`부터 빈 이름을 고른다. 폴더에 쓸 수 없으면 `Ok(None)`(자리 필요).
pub(crate) fn write_beside(dir: &Path, stem: &str, out: &PdfOut) -> Result<Option<PdfWritten>, ErrorCode> {
    let stem = clip(stem, MAX_STEM_BYTES);
    // 고른 이름이 확인과 바꿔 넣기 사이에 생기면 다음 이름으로 한 번 더 해 본다.
    for _ in 0..2 {
        let name = free_name(dir, stem).ok_or(ErrorCode::WriteFailed)?;
        match write_checked(&dir.join(&name), out, false) {
            Ok(()) => return Ok(Some(written(name, out))),
            Err(WriteFail::ReadOnly) => return Ok(None),
            Err(WriteFail::Taken) => continue,
            Err(WriteFail::Code(code)) => return Err(code),
        }
    }
    Err(ErrorCode::WriteFailed)
}

/// 정해 준 경로에 쓴다(저장 대화 상자). `.pdf`로 끝나면 그대로(있으면 덮는다), 아니면 `.pdf`를 붙이고 겹치지 않게.
/// `own`은 문서 파일의 정규화 경로 — 그 파일을 덮지 않는다.
pub(crate) fn write_to(target: &Path, own: Option<&Path>, out: &PdfOut) -> Result<PdfWritten, ErrorCode> {
    let dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => return Err(ErrorCode::WriteFailed),
    };
    if !dir.is_dir() {
        return Err(ErrorCode::WriteFailed);
    }
    let file = target.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or(ErrorCode::WriteFailed)?;
    let is_pdf = Path::new(&file).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let fail = |e: WriteFail| match e {
        WriteFail::Code(code) => code,
        WriteFail::ReadOnly | WriteFail::Taken => ErrorCode::WriteFailed,
    };
    if is_pdf {
        let path = dir.join(&file);
        let same_as_doc = own.is_some_and(|own| std::fs::canonicalize(&path).is_ok_and(|p| p == own));
        if same_as_doc || std::fs::metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err(ErrorCode::WriteFailed);
        }
        write_checked(&path, out, true).map_err(fail)?;
        return Ok(written(file, out));
    }
    let name = free_name(&dir, clip(&file, MAX_STEM_BYTES)).ok_or(ErrorCode::WriteFailed)?;
    write_checked(&dir.join(&name), out, false).map_err(fail)?;
    Ok(written(name, out))
}

fn written(name: String, out: &PdfOut) -> PdfWritten {
    PdfWritten { name, pages: out.pages, text_as_paths: out.text_as_paths.clone() }
}

/// `dir` 안에서 아직 없는 `<stem>.pdf` / `<stem> (n).pdf`. 끊어진 링크도 있는 것으로 본다.
fn free_name(dir: &Path, stem: &str) -> Option<String> {
    (1..=MAX_SUFFIX)
        .map(|n| if n == 1 { format!("{stem}.pdf") } else { format!("{stem} ({n}).pdf") })
        .find(|name| std::fs::symlink_metadata(dir.join(name)).is_err())
}

/// 단계 쓰기: 같은 폴더 임시 파일에 쓰고 → 다시 읽어 `check_pdf` → 이름 바꾸기(덮지 않는 쓰기면 덮어쓰지 않는 이름 바꾸기).
/// 어디서 멈추든 임시 파일은 지워지고(`Staged`의 drop) 대상은 그대로다.
fn write_checked(target: &Path, out: &PdfOut, overwrite: bool) -> Result<(), WriteFail> {
    let staged = fsio::stage(target, &out.bytes).map_err(|e| match e {
        fsio::StageError::ReadOnly => WriteFail::ReadOnly,
        fsio::StageError::Write(code) => WriteFail::Code(code),
    })?;
    let back = staged.read_back().map_err(|_| WriteFail::Code(ErrorCode::WriteFailed))?;
    if !check_pdf(&back, out.pages) {
        eprintln!("빛글: PDF 확인 실패(머리·끝 표시나 쪽 수가 맞지 않음). 파일을 만들지 않는다");
        return Err(WriteFail::Code(ErrorCode::PdfFailed));
    }
    let committed = if overwrite { staged.commit(None) } else { staged.commit_new() };
    committed.map(|_| ()).map_err(|e| match e {
        fsio::CommitError::ChangedOnDisk => WriteFail::Taken,
        _ => WriteFail::Code(ErrorCode::WriteFailed),
    })
}

/// 바이트 한도 안으로 자른다(글자 가운데서 자르지 않는다).
fn clip(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(feature = "testkit")]
thread_local! {
    static FAIL_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 시험 고리: 이 스레드의 다음 `export_pdf` 하나가 끝 표시 없는(망가진) PDF를 낸다.
/// 문서 작업 스레드에서 불러야 하므로 `DocManager::engine_for_test` 안에서 부른다.
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn fail_pdf_once() {
    FAIL_ONCE.with(|f| f.set(true));
}

/// 파일에 쓰기 전에 PDF 바이트를 확인한다. 모두 맞아야 `true`.
///
/// 1. `%PDF-`로 시작한다.
/// 2. 끝 쪽(마지막 1KiB)에 `%%EOF`가 있다.
/// 3. 쪽 수가 `expected_pages`와 같다. rhwp의 PDF 읽기(`pdf-import`)는 꺼져 있으므로 바이트를 직접 센다.
///    rhwp(pdf-writer)는 개체 흐름(object stream)을 쓰지 않아 사전이 모두 평문이다. 그래서
///    (가) 쪽 사전 표시 `/Type /Page`(바로 뒤가 이름 글자가 아닌 것 — `/Pages`는 세지 않는다)의 수와
///    (나) 쪽 나무 사전(`/Type /Pages`)의 `/Count` 값이 **둘 다** `expected_pages`여야 한다.
///    둘은 서로 다른 곳에 따로 적히므로, 쪽이 빠지거나 더 들어간 PDF를 한쪽만 보고 놓치지 않는다.
///    압축된 내용 흐름 안에서 우연히 같은 글자가 나올 수는 있으나 그러면 (가)가 맞지 않아 실패 쪽으로 기운다.
pub fn check_pdf(bytes: &[u8], expected_pages: u32) -> bool {
    if !bytes.starts_with(b"%PDF-") {
        return false;
    }
    let tail = &bytes[bytes.len().saturating_sub(1024)..];
    if find_last(tail, b"%%EOF").is_none() {
        return false;
    }
    let pages = count_page_dicts(bytes);
    let count = pages_tree_count(bytes);
    pages == expected_pages as usize && count == Some(expected_pages as u64)
}

/// `/Type /Page` 뒤가 이름 글자가 아닌 곳의 수(`/Type /Pages`는 빼고).
fn count_page_dicts(bytes: &[u8]) -> usize {
    const MARK: &[u8] = b"/Type /Page";
    let mut n = 0;
    let mut from = 0;
    while let Some(i) = find_from(bytes, MARK, from) {
        let after = bytes.get(i + MARK.len()).copied();
        if !after.is_some_and(is_name_char) {
            n += 1;
        }
        from = i + MARK.len();
    }
    n
}

/// 쪽 나무 사전(`/Type /Pages`가 든 사전)의 `/Count` 값. 사전이 하나가 아니거나 값을 못 읽으면 `None`.
fn pages_tree_count(bytes: &[u8]) -> Option<u64> {
    const MARK: &[u8] = b"/Type /Pages";
    let at = find_from(bytes, MARK, 0)?;
    if find_from(bytes, MARK, at + MARK.len()).is_some() {
        // 쪽 나무가 여러 층이면(rhwp는 만들지 않는다) 이 간단한 셈으로는 믿을 수 없다.
        return None;
    }
    // 그 사전의 시작(`<<`)과 끝(`>>`) 사이에서 `/Count`를 찾는다. 쪽 나무 사전에는 안쪽 사전이 없다.
    let start = find_last(&bytes[..at], b"<<")?;
    let end = at + find_from(&bytes[at..], b">>", 0)?;
    let dict = &bytes[start..end];
    let c = find_from(dict, b"/Count", 0)? + b"/Count".len();
    let digits: Vec<u8> = dict[c..]
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take_while(u8::is_ascii_digit)
        .collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

fn is_name_char(b: u8) -> bool {
    // PDF 이름을 끝내는 글자: 공백류와 구분 글자.
    !(b.is_ascii_whitespace() || b"()<>[]{}/%".contains(&b))
}

fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() || needle.is_empty() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

fn find_last(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).rposition(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_pdf(page_dicts: usize, count: usize) -> Vec<u8> {
        let mut s = String::from("%PDF-1.7\n1 0 obj\n<<\n  /Type /Pages\n  /Count ");
        s.push_str(&format!("{count}\n  /Kids []\n>>\nendobj\n"));
        for _ in 0..page_dicts {
            s.push_str("2 0 obj\n<<\n  /Type /Page\n  /Parent 1 0 R\n>>\nendobj\n");
        }
        s.push_str("trailer\n<< >>\n%%EOF\n");
        s.into_bytes()
    }

    #[test]
    fn check_pdf_counts_pages_both_ways() {
        assert!(check_pdf(&fake_pdf(3, 3), 3));
        assert!(!check_pdf(&fake_pdf(3, 3), 4));
        // 쪽 사전과 `/Count`가 어긋나면 실패.
        assert!(!check_pdf(&fake_pdf(2, 3), 3));
        assert!(!check_pdf(&fake_pdf(3, 2), 3));
        // 머리·끝 표시.
        let mut b = fake_pdf(1, 1);
        b[1] = b'X';
        assert!(!check_pdf(&b, 1));
        let b = fake_pdf(1, 1);
        let cut = find_last(&b, b"%%EOF").unwrap();
        assert!(!check_pdf(&b[..cut], 1));
    }
}
