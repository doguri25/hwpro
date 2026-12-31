//! 화면이 부르는 명령의 단일 정의. Tauri 앱과 개발 서버가 둘 다 `dispatch`를 쓴다.
//! 새 명령은 `dispatch`의 match에만 추가하면 두 곳에 함께 생긴다.
//! 첫 바퀴 기능(PDF·인쇄, 마크다운, AI, 녹음, 설정)의 명령은 이 파일이 아니라 `commands/<기능>.rs`의
//! `dispatch`에 더한다. 이 파일의 match에 없는 이름은 마지막 갈래가 `commands/ext.rs`로 넘긴다.
//!
//! 오류는 문자열이 아니라 `CmdError { code, message }`다. 문구는 규약 표(`CmdError::new`)에서만 나가고,
//! rhwp 원문 오류는 응답에 들어가지 않는다.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::config::CoreConfig;
use crate::protocol::{
    CatalogArgs, CmdError, ComposeArgs, CopyCellsArgs, CopyRichArgs, DocArgs, DocDiscardArgs, DocFormat, DocNewArgs, EditArgs, ErrorCode, FindArgs, FindRectsArgs, FormatArgs, HitArgs, MoveArgs,
    HistoryArgs, HistoryPageArgs, OpenPathArgs, PageArgs, PageBox, PageSvg, PagesInfo, PicPutArgs, PicturesArgs, PosArgs, RangeArgs, SelectArgs, SlotArgs,
    FIND_QUERY_MAX_CHARS, FIND_RECTS_MAX, PICTURES_PAGES_MAX, TablesArgs, TABLES_PAGES_MAX, UndoArgs, ZoneArgs,
};
use crate::session::{default_config, DocManager};

// 기능별 명령 모듈(첫 바퀴 P0). 이름 머리로 나누는 규칙은 `ext.rs`에 있다.
mod ai;
mod check;
mod copy;
mod export;
mod ext;
mod md;
mod rec;
mod recent;
mod session;
mod outside;
mod settings;
mod update;

/// 앱(`src-tauri`)의 PDF 저장 대화 상자가 `pdf_export`와 같은 JSON을 돌려주도록 응답 타입만 내보낸다(B4).
pub use export::export_types::PdfExported;

/// `doc_flush`가 저장이 가라앉기를 기다리는 한도. 넘으면 그때의 요약(보통 저장 중)을 준다.
pub const FLUSH_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// 명령이 쓰는 핵심부 상태. 요청마다 스레드를 써도 되도록 `Sync`다(`Arc<Core>`로 나눠 쓴다).
pub struct Core {
    pub docs: DocManager,
    /// 개발 서버의 `doc_open_path`가 읽을 수 있는 폴더(`BITGEUL_FIXTURE_DIR`). 없으면 그 명령은 `FORBIDDEN`.
    pub fixture_root: Option<PathBuf>,
}

impl Core {
    /// 임시 데이터 폴더(`<임시 폴더>/bitgeul-core-<pid>`), 기본 임시 폴더 규칙, 실제 시계.
    pub fn new() -> Self {
        Self::with_config(default_config())
    }

    /// `new`와 같고 개발용 픽스처 폴더만 더한다.
    pub fn with_fixture_root(root: PathBuf) -> Self {
        let mut cfg = default_config();
        cfg.fixture_root = Some(root);
        Self::with_config(cfg)
    }

    /// 설정으로 만든다(Tauri: 앱 데이터 폴더, 개발 서버: `BITGEUL_DATA_DIR`, 시험: 임시 폴더·`ManualClock`).
    pub fn with_config(cfg: CoreConfig) -> Self {
        let fixture_root = cfg.fixture_root.clone();
        Core { docs: DocManager::with_config(Arc::new(cfg)), fixture_root }
    }
}

impl Core {
    /// 이 핵심부의 설정(문서 관리자와 같은 것). 기능 명령(`commands/<기능>.rs`)이 비밀 값 저장소(`secret`)·
    /// 바깥 프로그램 실행기(`runner`)·캐시 폴더(`cache_dir`)를 여기서 읽는다.
    pub fn config(&self) -> &CoreConfig {
        self.docs.config()
    }
}

impl Default for Core {
    fn default() -> Self {
        Self::new()
    }
}

/// 이름과 JSON 인자로 명령을 실행하고 JSON 결과를 돌려준다.
pub fn dispatch(core: &Core, name: &str, args: Value) -> Result<Value, CmdError> {
    match name {
        "app_info" => json(&crate::app_info()),
        "app_power" => json(&crate::power::app_power(&core.config().runner)),
        "doc_list" => json(&core.docs.list()),
        "doc_status" => {
            let a: DocArgs = parse(args)?;
            json(&core.docs.status(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_pages" => {
            let a: DocArgs = parse(args)?;
            let pages = core.docs.pages(&a.doc_id).map_err(CmdError::new)?;
            pages_info(a.doc_id, pages)
        }
        "page_svg" => {
            let a: PageArgs = parse(args)?;
            let (svg, rev) = core
                .docs
                .render_svg_rev(&a.doc_id, a.page)
                .map_err(CmdError::new)?;
            json(&PageSvg {
                doc_id: a.doc_id,
                page: a.page,
                rev,
                svg: svg.to_string(),
            })
        }
        "doc_edit" => {
            let a: EditArgs = parse(args)?;
            if a.cmds.is_empty() {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            json_short(&core.docs.edit_held(&a.doc_id, a.cmds, a.caret).map_err(CmdError::new)?)
        }
        "doc_undo" => {
            let a: UndoArgs = parse(args)?;
            json_short(&core.docs.undo_held(&a.doc_id, a.caret).map_err(CmdError::new)?)
        }
        "doc_redo" => {
            let a: UndoArgs = parse(args)?;
            json_short(&core.docs.redo_held(&a.doc_id, a.caret).map_err(CmdError::new)?)
        }
        "doc_compose" => {
            let a: ComposeArgs = parse(args)?;
            json_short(&core.docs.compose_at(&a.doc_id, a.at, a.after, a.text).map_err(CmdError::new)?)
        }
        "doc_hit" => {
            let a: HitArgs = parse(args)?;
            json_short(&core.docs.hit(&a.doc_id, a.page, a.x, a.y).map_err(CmdError::new)?)
        }
        "doc_memos" => {
            let a: DocArgs = parse(args)?;
            json_short(&core.docs.memos(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_bookmarks" => {
            let a: DocArgs = parse(args)?;
            json_short(&core.docs.bookmarks(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_dues" => {
            let a: DocArgs = parse(args)?;
            json_short(&core.docs.dues(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_source" => {
            let a: DocArgs = parse(args)?;
            json_short(&core.docs.source(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_link_at" => {
            let a: HitArgs = parse(args)?;
            json_short(&core.docs.link_at(&a.doc_id, a.page, a.x, a.y).map_err(CmdError::new)?)
        }
        "doc_caret" => {
            let a: PosArgs = parse(args)?;
            json_short(&core.docs.caret_beside(&a.doc_id, a.pos, a.after).map_err(CmdError::new)?)
        }
        "doc_select" => {
            let a: SelectArgs = parse(args)?;
            json_short(&core.docs.select(&a.doc_id, a.anchor, a.focus).map_err(CmdError::new)?)
        }
        "doc_move" => {
            let a: MoveArgs = parse(args)?;
            let moved = if a.extend {
                core.docs.extend_from(&a.doc_id, a.pos, a.after, a.motion, a.preferred_x)
            } else {
                core.docs.move_from(&a.doc_id, a.pos, a.after, a.motion, a.preferred_x)
            };
            json_short(&moved.map_err(CmdError::new)?)
        }
        "doc_slot" => {
            let a: SlotArgs = parse(args)?;
            if !matches!(a.dir, 1 | -1) {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            json(&core.docs.slot(&a.doc_id, a.from, a.start, a.dir < 0, a.empty, a.enter).map_err(CmdError::new)?)
        }
        "doc_text" => {
            let a: RangeArgs = parse(args)?;
            json(&core.docs.text(&a.doc_id, a.from, a.to).map_err(CmdError::new)?)
        }
        "doc_find" => {
            let a: FindArgs = parse(args)?;
            if a.query.chars().count() > FIND_QUERY_MAX_CHARS {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            json(&core.docs.find_with(&a.doc_id, a.query, a.options, a.skip).map_err(CmdError::new)?)
        }
        "doc_find_rects" => {
            let a: FindRectsArgs = parse(args)?;
            if a.ranges.len() > FIND_RECTS_MAX {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            json_short(&core.docs.find_rects_on(&a.doc_id, a.ranges, a.pages).map_err(CmdError::new)?)
        }
        "pic_put" => {
            use base64::engine::general_purpose::STANDARD;
            use base64::Engine as _;
            let a: PicPutArgs = parse(args)?;
            let bytes = STANDARD.decode(a.data_b64.as_bytes()).map_err(|_| CmdError::new(ErrorCode::BadArgs))?;
            json(&core.docs.put_picture_bytes(&a.doc_id, bytes).map_err(CmdError::new)?)
        }
        "doc_pictures" => {
            let a: PicturesArgs = parse(args)?;
            if a.pages.len() > PICTURES_PAGES_MAX {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            json_short(&core.docs.pictures(&a.doc_id, a.pages).map_err(CmdError::new)?)
        }
        "doc_tables" => {
            let a: TablesArgs = parse(args)?;
            if a.pages.len() > TABLES_PAGES_MAX {
                return Err(CmdError::new(ErrorCode::BadArgs));
            }
            json_short(&core.docs.tables(&a.doc_id, a.pages).map_err(CmdError::new)?)
        }
        "doc_format" => {
            let a: FormatArgs = parse(args)?;
            json(&core.docs.format_state(&a.doc_id, a.start, a.end).map_err(CmdError::new)?)
        }
        "doc_copy_format" => {
            let a: FormatArgs = parse(args)?;
            core.docs.copy_format(&a.doc_id, a.start, a.end).map_err(CmdError::new)?;
            Ok(Value::Null)
        }
        "doc_copy_rich" => {
            let a: CopyRichArgs = parse(args)?;
            json(&core.docs.copy_rich(&a.doc_id, a.revision, a.from, a.to).map_err(CmdError::new)?)
        }
        "doc_copy_cells" => {
            let a: CopyCellsArgs = parse(args)?;
            json(&core.docs.copy_cells(&a.doc_id, a.revision, a.table, a.range).map_err(CmdError::new)?)
        }
        "doc_page_number" => {
            let a: PageArgs = parse(args)?;
            json(&core.docs.page_number(&a.doc_id, a.page).map_err(CmdError::new)?)
        }
        "doc_zone" => {
            let a: ZoneArgs = parse(args)?;
            let at = match (a.x, a.y) {
                (None, None) => None,
                (Some(x), Some(y)) => Some((x, y)),
                _ => return Err(CmdError::new(ErrorCode::BadArgs)),
            };
            json_short(&core.docs.zone_info(&a.doc_id, a.page, a.which, at).map_err(CmdError::new)?)
        }
        "doc_page_setup" => {
            let a: PageArgs = parse(args)?;
            json(&core.docs.page_setup(&a.doc_id, a.page).map_err(CmdError::new)?)
        }
        "doc_catalog" => {
            let a: CatalogArgs = parse(args)?;
            json(&core.docs.catalog(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_close" => {
            let a: DocArgs = parse(args)?;
            core.docs.close(&a.doc_id).map_err(CmdError::new)?;
            Ok(Value::Null)
        }
        "doc_new" => {
            let a: DocNewArgs = parse(args)?;
            // 형식을 먼저 거른다(이름 없는 문서는 hwp·hwpx·md·odt뿐).
            let format = match a.format.unwrap_or(DocFormat::Hwpx) {
                f @ (DocFormat::Hwp | DocFormat::Hwpx | DocFormat::Markdown | DocFormat::Odt) => f,
                _ => return Err(CmdError::new(ErrorCode::BadArgs)),
            };
            json(&core.docs.new_doc(format)?)
        }
        "doc_discard" => {
            let a: DocDiscardArgs = parse(args)?;
            core.docs.discard(&a.doc_id)?;
            Ok(Value::Null)
        }
        "doc_open_path" => {
            let a: OpenPathArgs = parse(args)?;
            let path = resolve_fixture_path(core.fixture_root.as_deref(), &a.path)?;
            json(&core.docs.open_path(&path))
        }
        "doc_flush" => {
            let a: DocArgs = parse(args)?;
            json(&core.docs.flush(&a.doc_id, FLUSH_WAIT).map_err(CmdError::new)?)
        }
        "doc_revert_original" => {
            let a: DocArgs = parse(args)?;
            json(&core.docs.revert_original(&a.doc_id).map_err(CmdError::new)?)
        }
        "history_list" => {
            let a: DocArgs = parse(args)?;
            json(&core.docs.history_list(&a.doc_id).map_err(CmdError::new)?)
        }
        "history_page_svg" => {
            let a: HistoryPageArgs = parse(args)?;
            json(&core.docs.history_page_svg(&a.doc_id, a.version, a.page).map_err(CmdError::new)?)
        }
        "history_diff" => {
            let a: HistoryArgs = parse(args)?;
            json(&core.docs.history_diff(&a.doc_id, a.version).map_err(CmdError::new)?)
        }
        "history_count" => {
            let a: DocArgs = parse(args)?;
            json(&core.docs.history_count(&a.doc_id).map_err(CmdError::new)?)
        }
        "history_restore" => {
            let a: HistoryArgs = parse(args)?;
            json(&core.docs.history_restore(&a.doc_id, a.version).map_err(CmdError::new)?)
        }
        "history_close" => {
            let a: DocArgs = parse(args)?;
            core.docs.history_close(&a.doc_id);
            Ok(Value::Null)
        }
        #[cfg(feature = "testkit")]
        name if name.starts_with("dev_") => dev::dispatch(core, name, args),
        // 기능별 명령(`pdf_*`·`print_*`·`doc_print`·`doc_check`·`md_*`·`ai_*`·`secret_*`·`rec_*`·`model_*`·`wipe_*`·`settings_*`).
        // 어느 모듈도 받지 않으면 모르는 명령이다.
        name => ext::dispatch(core, name, args).unwrap_or_else(|| Err(CmdError::new(ErrorCode::UnknownCommand))),
    }
}

fn parse<T: DeserializeOwned>(args: Value) -> Result<T, CmdError> {
    serde_json::from_value(args).map_err(|_| CmdError::new(ErrorCode::BadArgs))
}

fn json<T: Serialize>(v: &T) -> Result<Value, CmdError> {
    // 직렬화는 이 타입들에서 실패하지 않는다. 실패하면 규약 밖 내부 오류로 본다.
    serde_json::to_value(v).map_err(|_| CmdError::new(ErrorCode::EngineGone))
}

/// f32가 든 결과(쪽 상자, 커서·선택 사각형)는 가장 짧은 표기로 내보낸다(`793.7`, `793.7000122…`가 아니다).
/// `to_value`는 f32를 f64로 넓혀 긴 표기가 되므로 문자열을 거친다. 큰 문자열(SVG)에는 쓰지 않는다.
fn json_short<T: Serialize>(v: &T) -> Result<Value, CmdError> {
    let text = serde_json::to_string(v).map_err(|_| CmdError::new(ErrorCode::EngineGone))?;
    serde_json::from_str(&text).map_err(|_| CmdError::new(ErrorCode::EngineGone))
}

fn pages_info(doc_id: String, pages: Vec<PageBox>) -> Result<Value, CmdError> {
    json_short(&PagesInfo { doc_id, page_count: pages.len() as u32, pages })
}

/// `doc_open_path`의 경로를 정해 준 폴더 안으로 가둔다.
///
/// - 폴더가 없으면 `FORBIDDEN`.
/// - 절대 경로, `..`, 접두(Windows 드라이브) 성분은 곧바로 `FORBIDDEN`(없는 파일이라도 `NOT_FOUND`로 알려 주지 않는다).
/// - 있는 파일은 정규화(심볼릭 링크를 따라간 실제 위치)해서 정규화한 폴더 아래인지 본다. 아니면 `FORBIDDEN`.
/// - 없는 파일이면 폴더 안의 경로를 그대로 돌려준다(`open_path`가 `NOT_FOUND` 요약을 만든다).
///   돌려주는 경로는 정규화한 것이라 검사한 곳과 여는 곳이 같다.
fn resolve_fixture_path(root: Option<&Path>, rel: &str) -> Result<PathBuf, CmdError> {
    let forbidden = || CmdError::new(ErrorCode::Forbidden);
    let root = root.ok_or_else(forbidden)?;
    let rel = Path::new(rel);
    if rel.has_root()
        || rel
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(forbidden());
    }
    let root = std::fs::canonicalize(root).map_err(|_| forbidden())?;
    let joined = root.join(rel);
    match std::fs::canonicalize(&joined) {
        Ok(real) if real.starts_with(&root) => Ok(real),
        Ok(_) => Err(forbidden()),
        // 없는 파일(또는 읽을 수 없는 길). 위에서 `..`와 절대 경로를 막았으므로 폴더 안이다.
        // 폴더 안의 끊어진 링크는 `open_path`도 정규화에 실패해 `NOT_FOUND`가 된다.
        Err(_) => Ok(joined),
    }
}

/// 개발 전용 명령(`dev_*`). `testkit` 기능에서만 컴파일된다(배포 앱에는 문자열조차 없다).
/// 켜져 있어도 픽스처 폴더가 없으면 `FORBIDDEN`. 읽는 경로는 `resolve_fixture_path`와 같은 검사,
/// 쓰는 경로(`dst`·`path`)는 픽스처 폴더의 `work/`·`mail-tmp/` 아래만(`dev_save_as`는 `work/`만).
/// "다른 프로그램이 파일을 바꿈"을 흉내 내는 일이라 `dev_alter_file`과 폴더 만들기는 `std::fs`를 직접 쓴다.
#[cfg(feature = "testkit")]
mod dev {
    use super::*;
    use serde::Deserialize;
    use crate::protocol::{
        AlterOp, DevAlterArgs, DevCopyArgs, DevPathArgs, DevSaveAsArgs, FileReport, UntitledFileReport,
    };

    /// `dev_save_convert`의 인자.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DevSaveConvertArgs {
        doc_id: String,
        ticket: u32,
        path: String,
    }

    /// `dev_history_shift`의 인자: 기록 줄 시각을 앞당길 밀리초.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DevShiftArgs {
        doc_id: String,
        ms: u64,
    }

    /// `dev_rename_file`의 인자(둘 다 픽스처 폴더 기준, `work/` 아래).
    #[derive(Deserialize)]
    struct DevRenameArgs {
        path: String,
        to: String,
    }

    pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Result<Value, CmdError> {
        let root = core.fixture_root.as_deref().ok_or_else(forbidden)?;
        match name {
            "dev_restart" => restart(core),
            "dev_untitled_files" => untitled_files(core),
            "dev_untitled_reset" => untitled_reset(core),
            "dev_copy_fixture" => {
                let a: DevCopyArgs = parse(args)?;
                let src = resolve_fixture_path(Some(root), &a.src)?;
                let dst = writable(root, &a.dst, &["work", "mail-tmp"])?;
                let bytes = crate::fsio::read_plain(&src).map_err(CmdError::new)?;
                crate::fsio::write_atomic(&dst, &bytes).map_err(CmdError::new)?;
                Ok(Value::Null)
            }
            "dev_inspect_file" => {
                let a: DevPathArgs = parse(args)?;
                let path = resolve_fixture_path(Some(root), &a.path)?;
                json(&inspect(&path)?)
            }
            "dev_alter_file" => {
                let a: DevAlterArgs = parse(args)?;
                let path = writable(root, &a.path, &["work", "mail-tmp"])?;
                alter(&path, a.op).map_err(|_| CmdError::new(ErrorCode::WriteFailed))?;
                Ok(Value::Null)
            }
            "dev_history_files" => {
                let a: DocArgs = parse(args)?;
                json(&core.docs.history_files_for_dev(&a.doc_id).map_err(CmdError::new)?)
            }
            "dev_history_shift" => {
                let a: DevShiftArgs = parse(args)?;
                core.docs.history_shift_for_dev(&a.doc_id, a.ms).map_err(CmdError::new)?;
                Ok(Value::Null)
            }
            "dev_rename_file" => {
                let a: DevRenameArgs = parse(args)?;
                // 두 경로 모두 `work/` 아래만. 이미 있는 이름으로 덮어쓰지 않는다.
                let from = writable(root, &a.path, &["work"])?;
                let to = writable(root, &a.to, &["work"])?;
                if !std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
                    return Err(CmdError::new(ErrorCode::NotFound));
                }
                if std::fs::symlink_metadata(&to).is_ok() {
                    return Err(forbidden());
                }
                std::fs::rename(&from, &to).map_err(|_| CmdError::new(ErrorCode::WriteFailed))?;
                Ok(Value::Null)
            }
            "dev_save_copy" => {
                let a: DevSaveAsArgs = parse(args)?;
                let path = writable(root, &a.path, &["work"])?;
                json(&core.docs.save_copy(&a.doc_id, &path).map_err(CmdError::new)?)
            }
            "dev_save_convert" => {
                let a: DevSaveConvertArgs = parse(args)?;
                let path = writable(root, &a.path, &["work"])?;
                json(&core.docs.save_converted(&a.doc_id, a.ticket, &path).map_err(CmdError::new)?)
            }
            "dev_save_as" => {
                let a: DevSaveAsArgs = parse(args)?;
                let path = writable(root, &a.path, &["work"])?;
                json(&core.docs.save_as_told(&a.doc_id, &path).map_err(CmdError::new)?)
            }
            _ => Err(CmdError::new(ErrorCode::UnknownCommand)),
        }
    }

    fn forbidden() -> CmdError {
        CmdError::new(ErrorCode::Forbidden)
    }

    /// 끝내기 저장을 기다리는 가장 긴 시간(개발 전용).
    const RESTART_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

    /// 앱을 끄고 다시 켬을 흉내 낸다(서버는 다시 띄우지 않는다): 끝내기 저장 → 모든 문서를 닫음 →
    /// 작업 스레드가 끝나기를 기다림(이름 없는 파일 지우기는 스레드가 끝나기 전에 한다) → 되살리기.
    /// 되살린 문서의 요약 목록을 준다.
    fn restart(core: &Core) -> Result<Value, CmdError> {
        if !core.docs.flush_all(RESTART_WAIT) {
            return Err(CmdError::new(ErrorCode::WriteFailed));
        }
        for s in core.docs.list() {
            let _ = core.docs.close(&s.doc_id);
        }
        core.docs.join_closed_for_test();
        core.docs.forget_restored_for_test();
        json(&core.docs.restore_untitled())
    }

    /// 이름 없는 폴더의 파일 이름과 내용 보고. 경로는 담지 않는다. 폴더 경로는 `untitled::dir`에서만 얻는다.
    fn untitled_files(core: &Core) -> Result<Value, CmdError> {
        let list = crate::session::untitled::list(core.docs.config_for_dev());
        let mut out = Vec::new();
        for (path, _, _, _) in list {
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
            out.push(UntitledFileReport { file_name, file: inspect(&path)? });
        }
        json(&out)
    }

    /// 이름 없는 문서(`newDoc.untitled`)를 모두 버리고 끝나기를 기다린 뒤, 이름 없는 폴더 바로 안의 보통 파일을 지운다.
    /// 받은 문서·이름을 정한 문서는 건드리지 않는다. 폴더 밖·하위 폴더·심볼릭 링크는 지우지 않는다.
    fn untitled_reset(core: &Core) -> Result<Value, CmdError> {
        for s in core.docs.list() {
            if s.new_doc.is_some_and(|n| n.untitled) {
                // 그사이 닫혀 없어졌어도 괜찮다.
                let _ = core.docs.discard(&s.doc_id);
            }
        }
        core.docs.join_closed_for_test();
        let dir = crate::session::untitled::dir(core.docs.config_for_dev());
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let path = ent.path();
                if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                    std::fs::remove_file(&path).map_err(|_| CmdError::new(ErrorCode::WriteFailed))?;
                }
            }
        }
        Ok(Value::Null)
    }

    /// 쓰는 경로: 첫 성분이 `tops` 가운데 하나인 픽스처 폴더 안 상대 경로. 부모 폴더를 만들고,
    /// 정규화한 부모가 정규화한 `<픽스처>/<top>` 아래인지(링크로 빠져나가지 않는지) 본다.
    /// 대상이 이미 있으면 그것도 정규화해 같은 검사를 한다.
    fn writable(root: &Path, rel: &str, tops: &[&str]) -> Result<PathBuf, CmdError> {
        let rel_path = Path::new(rel);
        let parts: Vec<Component> = rel_path.components().collect();
        if rel_path.has_root() || parts.len() < 2 || parts.iter().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(forbidden());
        }
        let top = parts[0].as_os_str().to_string_lossy().into_owned();
        if !tops.contains(&top.as_str()) {
            return Err(forbidden());
        }
        let root = std::fs::canonicalize(root).map_err(|_| forbidden())?;
        let top_dir = root.join(&top);
        std::fs::create_dir_all(&top_dir).map_err(|_| forbidden())?;
        let top_dir = std::fs::canonicalize(&top_dir).map_err(|_| forbidden())?;
        if !top_dir.starts_with(&root) {
            return Err(forbidden());
        }
        let joined = root.join(rel_path);
        let parent = joined.parent().ok_or_else(forbidden)?;
        // 부모를 만들기 전에 이미 있는 앞부분이 밖을 가리키지 않는지 본다.
        let mut probe = parent.to_path_buf();
        while !probe.exists() {
            probe = probe.parent().ok_or_else(forbidden)?.to_path_buf();
        }
        if !std::fs::canonicalize(&probe).map_err(|_| forbidden())?.starts_with(&top_dir) {
            return Err(forbidden());
        }
        std::fs::create_dir_all(parent).map_err(|_| forbidden())?;
        let parent = std::fs::canonicalize(parent).map_err(|_| forbidden())?;
        if !parent.starts_with(&top_dir) {
            return Err(forbidden());
        }
        let target = parent.join(joined.file_name().ok_or_else(forbidden)?);
        if let Ok(real) = std::fs::canonicalize(&target) {
            if !real.starts_with(&top_dir) {
                return Err(forbidden());
            }
        }
        Ok(target)
    }

    /// 파일 하나를 다시 열어 본다. 마크다운과 ODT는 rhwp가 읽지 못하므로 앱이 여는 길(원문 지도)로 연다.
    fn inspect(path: &Path) -> Result<FileReport, CmdError> {
        use crate::session::source::{open, open_as};
        use sha2::{Digest, Sha256};
        let bytes = crate::fsio::read_plain(path).map_err(CmdError::new)?;
        let size = bytes.len() as u64;
        let sha: [u8; 32] = Sha256::digest(&bytes).into();
        let (engine, _) = open(open_as(path.as_os_str()), bytes, path.parent()).map_err(|e| CmdError::new(e.code))?;
        Ok(FileReport {
            size,
            sha256: sha.iter().map(|b| format!("{b:02x}")).collect(),
            page_count: engine.page_count(),
            paragraphs: crate::preserve::text_walk(engine.core_for_test()),
        })
    }

    fn alter(path: &Path, op: AlterOp) -> std::io::Result<()> {
        match op {
            AlterOp::MakeReadOnly => {
                let mut perms = std::fs::metadata(path)?.permissions();
                perms.set_readonly(true);
                std::fs::set_permissions(path, perms)
            }
            AlterOp::AppendByte => {
                use std::io::Write;
                std::fs::OpenOptions::new().append(true).open(path)?.write_all(&[0])
            }
            AlterOp::Remove => std::fs::remove_file(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_app_info() {
        let v = dispatch(&Core::new(), "app_info", Value::Null).unwrap();
        assert_eq!(v["name"], "빛글");
    }

    #[test]
    fn dispatch_unknown() {
        let e = dispatch(&Core::new(), "nope", Value::Null).unwrap_err();
        assert_eq!(e.code, ErrorCode::UnknownCommand);
    }
}
