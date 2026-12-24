//! 맥의 기본 앱(`bitgeul_core::defaults::DefaultApps`): `NSWorkspace`(macOS 12부터). 규칙은 핵심부가 맡고 여기는 묻고 바꾸기만 한다.
//!
//! 확장자의 형식(UTI)은 `UTType`에게 묻는다. 한컴 오피스처럼 그 형식을 내보낸 앱이 있으면 그 이름이, 없으면 `Info.plist`의
//! `UTImportedTypeDeclarations`가 쓰인다. 바꿀 때 시스템이 사람에게 한 번 더 물을 수 있어 답(완료 처리기)을 기다린다.
//! 빌드는 맥에서만 된다.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::defaults::{DefaultApps, DocKind};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::update::install::bundle_of;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;
use serde_json::{json, Value};

/// 사람이 시스템의 물음에 답하기를 기다리는 시간.
const ANSWER_WAIT: Duration = Duration::from_secs(120);

pub struct MacDefaults {
    /// 지금 도는 앱 묶음. dmg 안이나 옮기지 않고 연 자리, 묶음이 아닌 실행이면 `None`.
    bundle: Option<PathBuf>,
}

impl MacDefaults {
    pub fn new(exe: &Path) -> Self {
        let moved = !exe.starts_with("/Volumes") && !exe.components().any(|c| c.as_os_str() == "AppTranslocation");
        MacDefaults { bundle: bundle_of(exe).filter(|_| moved) }
    }

    fn kind_type(kind: DocKind) -> Result<Retained<UTType>, ErrorCode> {
        UTType::typeWithFilenameExtension(&NSString::from_str(kind.ext())).ok_or(ErrorCode::WriteFailed)
    }

    /// 지금 그 형식을 여는 앱 묶음. 없으면 `None`.
    fn current(kind: DocKind) -> Result<Option<PathBuf>, ErrorCode> {
        let kind = Self::kind_type(kind)?;
        let url = NSWorkspace::sharedWorkspace().URLForApplicationToOpenContentType(&kind);
        Ok(url.and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string())))
    }

    fn set(app: &Path, kind: DocKind) -> Result<(), ErrorCode> {
        let kind = Self::kind_type(kind)?;
        let app = NSURL::fileURLWithPath(&NSString::from_str(app.to_str().ok_or(ErrorCode::WriteFailed)?));
        let (tx, rx) = mpsc::channel();
        let done = block2::RcBlock::new(move |error: *mut NSError| {
            let _ = tx.send(error.is_null());
        });
        NSWorkspace::sharedWorkspace().setDefaultApplicationAtURL_toOpenContentType_completionHandler(&app, &kind, Some(&done));
        match rx.recv_timeout(ANSWER_WAIT) {
            Ok(true) => Ok(()),
            _ => Err(ErrorCode::WriteFailed),
        }
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

impl DefaultApps for MacDefaults {
    fn usable(&self) -> bool {
        self.bundle.is_some()
    }

    fn is_ours(&self, kind: DocKind) -> Result<bool, ErrorCode> {
        let Some(ours) = &self.bundle else { return Ok(false) };
        Ok(Self::current(kind)?.is_some_and(|app| same(&app, ours)))
    }

    /// 바꾸기 전에 그 형식을 열던 앱 묶음(없으면 null).
    fn prior(&self, kind: DocKind) -> Result<Option<Value>, ErrorCode> {
        Ok(Some(json!(Self::current(kind)?.as_deref().and_then(Path::to_str))))
    }

    fn take(&self, kind: DocKind) -> Result<(), ErrorCode> {
        Self::set(self.bundle.as_deref().ok_or(ErrorCode::WriteFailed)?, kind)
    }

    /// 맥에는 "기본 앱 없음"으로 되돌리는 길이 없다: 전의 앱이 없거나 지워졌으면 사람이 시스템에서 고른다.
    fn give_back(&self, kind: DocKind, prior: &Value) -> Result<bool, ErrorCode> {
        if !self.is_ours(kind)? {
            return Ok(true);
        }
        match prior.as_str().map(Path::new) {
            Some(app) if app.is_dir() => Self::set(app, kind).map(|()| true),
            _ => Ok(false),
        }
    }
}
