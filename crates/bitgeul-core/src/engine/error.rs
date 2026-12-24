//! rhwp 오류를 우리 `ErrorCode`로 나눈다.
//!
//! rhwp 0.9.2는 열기 오류를 대부분 `HwpError::InvalidFile(String)` 하나로 돌려준다.
//! 그래서 (1) 읽기 전에 `detect_format`으로 형식을 보고, (2) 메시지 안의 고정 문구로 나눈다.
//! 문구는 rhwp 0.9.2 소스(`parser/mod.rs`, `parser/hwp3/mod.rs`)에서 확인했다. rhwp를 올릴 때 다시 본다.

use std::fmt;

use rhwp::parser::FileFormat;
use rhwp::HwpError;

use crate::protocol::{DocFormat, ErrorCode};

/// 엔진 오류. `detail`은 rhwp 원문으로 로그용이다(화면에 보내지 않는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError {
    pub code: ErrorCode,
    pub detail: String,
}

impl EngineError {
    pub fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self { code, detail: detail.into() }
    }

    /// 위치가 문서에 맞지 않는다(없는 문단, 길이를 넘는 offset, 다른 컨테이너 사이 범위 등).
    pub fn bad_position() -> Self {
        Self::new(ErrorCode::BadPosition, "위치가 맞지 않음")
    }

    /// rhwp 편집 호출이 실패했다. `detail`은 로그용.
    pub fn edit_failed(detail: impl Into<String>) -> Self {
        Self::new(ErrorCode::EditFailed, detail)
    }

    /// 고칠 수 없는 문서(hwpx 관문 전, HWP 3.0·HML 등).
    pub fn not_editable() -> Self {
        Self::new(ErrorCode::NotEditable, "고칠 수 없는 문서")
    }

    /// 잠긴 문단을 고치려 함(`PART_LOCKED`).
    pub fn part_locked(section: u32, para: u32) -> Self {
        Self::new(ErrorCode::PartLocked, format!("잠긴 문단: 구역 {section} 원본 문단 {para}"))
    }

    /// 머리말·꼬리말·각주·미주 안에서는 아직 되지 않는 일(`zone.rs`).
    pub fn zone_unsupported() -> Self {
        Self::new(ErrorCode::ZoneUnsupported, "머리말·꼬리말·각주·미주 자리에서 지원하지 않는 일")
    }

    /// 고치면 글상자의 그 아래 글이 그려지지 않는다(`zone_edit::hidden`).
    pub fn box_too_tight() -> Self {
        Self::new(ErrorCode::BoxTooTight, "글상자의 문단이 다른 글상자의 이어진 글로 그려져 사라짐")
    }

    /// 아직 지원하지 않는 위치·동작. 화면부에는 `BAD_POSITION`으로 간다.
    pub fn unsupported() -> Self {
        Self::new(ErrorCode::BadPosition, "지원하지 않는 위치·동작")
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.detail)
    }
}

impl std::error::Error for EngineError {}

/// rhwp가 암호 문서에 붙이는 문구(HWP5·HWPX·HWP3 공통).
const ENCRYPTED_MARK: &str = "비밀번호가 필요한 암호 문서";
const DRM_MARK: &str = "DRM_PROTECTED";
const EMPTY_MARK: &str = "EMPTY_FILE";
const UNSUPPORTED_MARK: &str = "UNSUPPORTED_FILE_FORMAT";

/// rhwp에 넘기기 전에 형식만 보고 거를 수 있는 것을 거른다.
/// Empty→`EmptyFile`, DrmProtected→`DrmProtected`, Pdf·Unknown→`UnsupportedFormat`.
pub fn precheck_format(bytes: &[u8]) -> Result<DocFormat, ErrorCode> {
    format_from_detected(rhwp::parser::detect_format(bytes))
}

pub(crate) fn format_from_detected(format: FileFormat) -> Result<DocFormat, ErrorCode> {
    match format {
        FileFormat::Hwp => Ok(DocFormat::Hwp),
        FileFormat::Hwpx => Ok(DocFormat::Hwpx),
        // 정할 것 C3: HWP 3.x와 HML도 보기로 연다.
        FileFormat::Hwp3 => Ok(DocFormat::Hwp3),
        FileFormat::Hml => Ok(DocFormat::Hml),
        FileFormat::Empty => Err(ErrorCode::EmptyFile),
        FileFormat::DrmProtected => Err(ErrorCode::DrmProtected),
        FileFormat::Pdf | FileFormat::Unknown => Err(ErrorCode::UnsupportedFormat),
    }
}

/// `DocumentCore::from_bytes`가 낸 오류를 나눈다. `format`은 열기 전에 본 형식이다.
pub fn classify_open_error(format: FileFormat, err: &HwpError) -> ErrorCode {
    if let Err(code) = format_from_detected(format) {
        return code;
    }
    let msg = match err {
        HwpError::ResourceLimit(_) => return ErrorCode::TooLarge,
        HwpError::InvalidFile(m) => m.as_str(),
        // 열기 중에 그 밖의 종류가 나오면 문서가 깨진 것으로 본다.
        HwpError::PageOutOfRange(_) | HwpError::RenderError(_) | HwpError::InvalidField(_) => {
            return ErrorCode::Corrupt
        }
    };
    if msg.contains(ENCRYPTED_MARK) {
        ErrorCode::Encrypted
    } else if msg.contains(rhwp::parser::HWPX_DISTRIBUTION_CODE) {
        ErrorCode::Distribution
    } else if msg.contains(DRM_MARK) {
        ErrorCode::DrmProtected
    } else if msg.contains(EMPTY_MARK) {
        ErrorCode::EmptyFile
    } else if msg.contains(UNSUPPORTED_MARK) {
        ErrorCode::UnsupportedFormat
    } else {
        ErrorCode::Corrupt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invalid(msg: &str) -> HwpError {
        HwpError::InvalidFile(msg.to_string())
    }

    #[test]
    fn precheck() {
        assert_eq!(precheck_format(b""), Err(ErrorCode::EmptyFile));
        assert_eq!(precheck_format(b"hello"), Err(ErrorCode::UnsupportedFormat));
        assert_eq!(precheck_format(b"%PDF-1.4 ..."), Err(ErrorCode::UnsupportedFormat));
        assert_eq!(precheck_format(b"SCDSA002\0\0\0\0\0\0\0\0"), Err(ErrorCode::DrmProtected));
        assert_eq!(precheck_format(b"\x9b DRMONE\0\0\0\0"), Err(ErrorCode::DrmProtected));
        assert_eq!(
            precheck_format(b"HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05"),
            Ok(DocFormat::Hwp3)
        );
        assert_eq!(
            precheck_format(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]),
            Ok(DocFormat::Hwp)
        );
    }

    #[test]
    fn classify_by_message() {
        let f = FileFormat::Hwpx;
        let cases = [
            ("암호: 비밀번호가 필요한 암호 문서입니다 (parse…)", ErrorCode::Encrypted),
            ("배포용 HWPX_DISTRIBUTION_UNSUPPORTED 문서", ErrorCode::Distribution),
            ("… 오류코드: DRM_PROTECTED …", ErrorCode::DrmProtected),
            ("… 오류코드: EMPTY_FILE …", ErrorCode::EmptyFile),
            ("… 오류코드: UNSUPPORTED_FILE_FORMAT …", ErrorCode::UnsupportedFormat),
            ("헤더 오류: FileHeader 크기 부족", ErrorCode::Corrupt),
        ];
        for (msg, want) in cases {
            assert_eq!(classify_open_error(f, &invalid(msg)), want, "{msg}");
        }
        assert_eq!(classify_open_error(f, &HwpError::ResourceLimit("x".into())), ErrorCode::TooLarge);
        assert_eq!(classify_open_error(f, &HwpError::RenderError("x".into())), ErrorCode::Corrupt);
    }

    #[test]
    fn classify_prefers_detected_format() {
        let e = invalid("무엇이든");
        assert_eq!(classify_open_error(FileFormat::Empty, &e), ErrorCode::EmptyFile);
        assert_eq!(classify_open_error(FileFormat::DrmProtected, &e), ErrorCode::DrmProtected);
        assert_eq!(classify_open_error(FileFormat::Unknown, &e), ErrorCode::UnsupportedFormat);
        assert_eq!(classify_open_error(FileFormat::Pdf, &e), ErrorCode::UnsupportedFormat);
    }
}
