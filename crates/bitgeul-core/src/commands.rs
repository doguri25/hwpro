//! 화면이 부르는 명령의 단일 정의. Tauri 앱과 개발 서버가 둘 다 `dispatch`를 쓴다.
//! 새 명령은 `dispatch`의 match에만 추가하면 두 곳에 함께 생긴다.
//!
//! 오류는 문자열이 아니라 `CmdError { code, message }`다. 문구는 규약 표(`CmdError::new`)에서만 나가고,
//! rhwp 원문 오류는 응답에 들어가지 않는다.

use std::path::{Component, Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::protocol::{
    CmdError, ComposeArgs, DocArgs, EditArgs, ErrorCode, HitArgs, MoveArgs, OpenPathArgs, PageArgs,
    PageBox, PageSvg, PagesInfo, PosArgs, RangeArgs, SelectArgs,
};
use crate::session::DocManager;

/// 명령이 쓰는 핵심부 상태. 요청마다 스레드를 써도 되도록 `Sync`다(`Arc<Core>`로 나눠 쓴다).
pub struct Core {
    pub docs: DocManager,
    /// 개발 서버의 `doc_open_path`가 읽을 수 있는 폴더(`BITGEUL_FIXTURE_DIR`). 없으면 그 명령은 `FORBIDDEN`.
    pub fixture_root: Option<PathBuf>,
}

impl Core {
    pub fn new() -> Self {
        Core {
            docs: DocManager::new(),
            fixture_root: None,
        }
    }

    pub fn with_fixture_root(root: PathBuf) -> Self {
        Core {
            docs: DocManager::new(),
            fixture_root: Some(root),
        }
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
            json_short(&core.docs.edit(&a.doc_id, a.cmds).map_err(CmdError::new)?)
        }
        "doc_undo" => {
            let a: DocArgs = parse(args)?;
            json_short(&core.docs.undo(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_redo" => {
            let a: DocArgs = parse(args)?;
            json_short(&core.docs.redo(&a.doc_id).map_err(CmdError::new)?)
        }
        "doc_compose" => {
            let a: ComposeArgs = parse(args)?;
            json_short(&core.docs.compose(&a.doc_id, a.at, a.text).map_err(CmdError::new)?)
        }
        "doc_hit" => {
            let a: HitArgs = parse(args)?;
            json_short(&core.docs.hit(&a.doc_id, a.page, a.x, a.y).map_err(CmdError::new)?)
        }
        "doc_caret" => {
            let a: PosArgs = parse(args)?;
            json_short(&core.docs.caret(&a.doc_id, a.pos).map_err(CmdError::new)?)
        }
        "doc_select" => {
            let a: SelectArgs = parse(args)?;
            json_short(&core.docs.select(&a.doc_id, a.anchor, a.focus).map_err(CmdError::new)?)
        }
        "doc_move" => {
            let a: MoveArgs = parse(args)?;
            let moved = core
                .docs
                .move_caret(&a.doc_id, a.pos, a.motion, a.preferred_x)
                .map_err(CmdError::new)?;
            json_short(&moved)
        }
        "doc_text" => {
            let a: RangeArgs = parse(args)?;
            json(&core.docs.text(&a.doc_id, a.from, a.to).map_err(CmdError::new)?)
        }
        "doc_close" => {
            let a: DocArgs = parse(args)?;
            core.docs.close(&a.doc_id).map_err(CmdError::new)?;
            Ok(Value::Null)
        }
        "doc_open_path" => {
            let a: OpenPathArgs = parse(args)?;
            let path = resolve_fixture_path(core.fixture_root.as_deref(), &a.path)?;
            json(&core.docs.open_path(&path))
        }
        _ => Err(CmdError::new(ErrorCode::UnknownCommand)),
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
