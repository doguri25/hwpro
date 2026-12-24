//! 열어 둔 탭(`session_*`). 경로는 주고받지 않는다(문서 번호와 쪽만).
//!
//! - `session_remember { tabs: [{ docId, page }], active }` → `null`. 탭이 바뀔 때마다 부른다.
//! - `session_restore {}` → `SessionRestore`. 지난번 탭을 연다(실행마다 한 번, 두 번째부터는 빈 목록).

use serde::Deserialize;
use serde_json::Value;

use super::Core;
use crate::protocol::{CmdError, RestoredTab, SessionRestore, TabRef};

#[derive(Deserialize)]
struct RememberArgs {
    tabs: Vec<TabRef>,
    active: Option<String>,
}

pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    Some(match name {
        "session_remember" => super::parse::<RememberArgs>(args).and_then(|a| {
            let tabs: Vec<(String, u32)> = a.tabs.into_iter().map(|t| (t.doc_id, t.page)).collect();
            core.docs.remember_tabs(&tabs, a.active.as_deref()).map_err(CmdError::new)?;
            Ok(Value::Null)
        }),
        "session_restore" => {
            let (tabs, active) = core.docs.restore_tabs();
            let tabs = tabs.into_iter().map(|(doc, page)| RestoredTab { doc, page }).collect();
            super::json(&SessionRestore { tabs, active })
        }
        _ => return None,
    })
}
