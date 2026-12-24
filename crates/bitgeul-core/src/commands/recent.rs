//! 최근 문서(`recent_*`). 경로는 주고받지 않는다(번호만).
//!
//! - `recent_list {}` → `RecentList { enabled, items: [{ id, name, openedAt }] }`. 문서 파일을 보지 않고 바로 준다.
//! - `recent_check {}` → 파일이 있는지 확인한 `RecentList`(없는 것을 뺀다, 늦으면 둔다).
//! - `recent_open { id }` → `DocSummary`. 목록에 없거나 파일이 없으면 `NOT_FOUND`.
//! - `recent_remove { id }`·`recent_clear {}`·`recent_set_enabled { enabled }` → 바뀐 `RecentList`

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::{CmdError, ErrorCode};
use crate::recent;

#[derive(Deserialize)]
struct IdArgs {
    id: u32,
}

#[derive(Deserialize)]
struct OnArgs {
    enabled: bool,
}

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    let dir = &core.config().data_dir;
    let list = |done: Result<(), ErrorCode>| done.map_err(CmdError::new).and_then(|()| super::json(&recent::list(dir)));
    Some(match name {
        "recent_list" => list(Ok(())),
        "recent_check" => super::json(&recent::check(dir)),
        "recent_open" => super::parse::<IdArgs>(args).and_then(|a| {
            let path = recent::path_of(dir, a.id).ok_or(CmdError::new(ErrorCode::NotFound))?;
            super::json(&core.docs.open_path(&path))
        }),
        "recent_remove" => super::parse::<IdArgs>(args).and_then(|a| list(recent::remove(dir, a.id))),
        "recent_clear" => list(recent::clear(dir)),
        "recent_set_enabled" => super::parse::<OnArgs>(args).and_then(|a| list(recent::set_enabled(dir, a.enabled))),
        _ => return None,
    })
}
