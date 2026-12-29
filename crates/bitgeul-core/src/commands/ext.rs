//! 기능별 명령으로 넘기는 갈림목(첫 바퀴 P0). `commands::dispatch`의 match에 없는 이름이 모두 여기로 온다.
//!
//! 이름 머리로 한 모듈을 고른다(머리가 겹치지 않으므로 차례는 export → md → ai → rec → settings로 적어 둔 것일 뿐이다):
//!
//! | 머리 | 모듈 | 과제 |
//! |---|---|---|
//! | `pdf_*`, `print_*`, 그리고 이름 그대로 `doc_print` | `export.rs` | B1·B2 |
//! | `md_*` | `md.rs` | C3 |
//! | `ai_*`, `secret_*` | `ai.rs` | D1·D2·D3·E3 |
//! | `rec_*`, `model_*` | `rec.rs` | E1·E2 |
//! | `wipe_*`, `settings_*`, `defaults_*`, 이름 그대로 `data_open` | `settings.rs` | A3 |
//! | `doc_open_copy`, `doc_convert` | `copy.rs` | 사본, 다른 형식으로 저장 |
//! | `recent_*` | `recent.rs` | 최근 문서 |
//! | `session_*` | `session.rs` | 열어 둔 탭 |
//! | `doc_outside`·`doc_reload` | `outside.rs` | 바깥에서 바뀐 파일 |
//! | 이름 그대로 `doc_check` | `check.rs` | K1 |
//! | `update_*` | `update.rs` | U2 |
//!
//! `doc_print`(B2의 인쇄 명령)와 `doc_check`(K1의 표기 검사)는 `doc_*` 머리지만 `commands.rs`의 `doc_*` 갈래는 모두
//! 이름 하나하나로 적혀 있고 `doc_` 머리 전체를 잡는 갈래가 없어서 여기까지 내려온다. 그래서 이 표에 **이름 그대로**
//! 적어 보낸다. 누가 `commands.rs`에 `doc_` 머리 전체를 잡는 갈래를 더하면 이 둘이 거기 걸리므로 그때는 그 갈래에서
//! 빼야 한다(`doc_print_goes_to_export`·`doc_check_goes_to_check` 시험이 이 표를 지킨다).
//!
//! 모듈의 `dispatch`는 자기 이름이 아니면 `None`을 준다. `None`이면 `commands::dispatch`가 `UNKNOWN_COMMAND`로 답한다.

use serde_json::Value;

use super::Core;
use crate::protocol::CmdError;

/// 이름이 갈 기능 모듈.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Export,
    Md,
    Ai,
    Rec,
    Settings,
    Check,
    Update,
    Copy,
    Recent,
    Session,
    Outside,
}

/// 머리 표. 위에서부터 본다.
const ROUTES: &[(&str, Family)] = &[
    ("pdf_", Family::Export),
    ("print_", Family::Export),
    ("md_", Family::Md),
    ("ai_", Family::Ai),
    ("secret_", Family::Ai),
    ("form_", Family::Ai),
    ("rec_", Family::Rec),
    ("model_", Family::Rec),
    ("wipe_", Family::Settings),
    ("settings_", Family::Settings),
    ("defaults_", Family::Settings),
    ("update_", Family::Update),
    ("recent_", Family::Recent),
    ("session_", Family::Session),
];

/// 머리 밖에서 이름 그대로 받는 명령.
const EXACT: &[(&str, Family)] = &[("doc_print", Family::Export), ("doc_check", Family::Check), ("doc_open_copy", Family::Copy), ("doc_convert", Family::Copy),
    ("doc_outside", Family::Outside), ("doc_reload", Family::Outside), ("data_open", Family::Settings)];

fn route(name: &str) -> Option<Family> {
    EXACT
        .iter()
        .find(|(n, _)| *n == name)
        .or_else(|| ROUTES.iter().find(|(p, _)| name.starts_with(p)))
        .map(|(_, f)| *f)
}

/// 기능 명령을 실행한다. 받는 모듈이 없으면 `None`.
pub(super) fn dispatch(core: &Core, name: &str, args: Value) -> Option<Result<Value, CmdError>> {
    match route(name)? {
        Family::Export => super::export::dispatch(core, name, args),
        Family::Md => super::md::dispatch(core, name, args),
        Family::Ai => super::ai::dispatch(core, name, args),
        Family::Rec => super::rec::dispatch(core, name, args),
        Family::Settings => super::settings::dispatch(core, name, args),
        Family::Check => super::check::dispatch(core, name, args),
        Family::Update => super::update::dispatch(core, name, args),
        Family::Copy => super::copy::dispatch(core, name, args),
        Family::Recent => super::recent::dispatch(core, name, args),
        Family::Session => super::session::dispatch(core, name, args),
        Family::Outside => super::outside::dispatch(core, name, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ErrorCode;

    #[test]
    fn form_commands_reach_the_ai_module() {
        assert_eq!(route("form_read"), Some(Family::Ai));
        assert_eq!(super::super::dispatch(&Core::new(), "form_read", Value::Null).unwrap_err().code, ErrorCode::BadArgs);
        assert_eq!(super::super::dispatch(&Core::new(), "form_nope", Value::Null).unwrap_err().code, ErrorCode::UnknownCommand);
    }

    #[test]
    fn ext_unknown_name_is_unknown_command() {
        let core = Core::new();
        // 기능 머리마다 없는 이름 하나(`*_nope`), 머리가 없는 이름, 빈 이름 모두 모르는 명령이다.
        // 기능 과제가 명령을 더해도 이 목록은 고치지 않는다(실제 명령 이름을 넣지 않는다).
        for name in [
            "pdf_nope", "print_nope", "md_nope", "ai_nope", "secret_nope", "rec_nope",
            "model_nope", "wipe_nope", "settings_nope", "defaults_nope", "update_nope", "recent_nope", "session_nope", "zzz", "", "doc_nope",
        ] {
            let e = super::super::dispatch(&core, name, Value::Null).unwrap_err();
            assert_eq!(e.code, ErrorCode::UnknownCommand, "{name}");
        }
        // B1: `pdf_export`는 export가 받는다(인자가 없으면 BAD_ARGS).
        assert_eq!(super::super::dispatch(&core, "pdf_export", Value::Null).unwrap_err().code, ErrorCode::BadArgs);
        // B2: `doc_print`도 export가 받는다(인자가 없으면 BAD_ARGS — 바깥 프로그램을 부르기 전에 멈춘다).
        assert_eq!(super::super::dispatch(&core, "doc_print", Value::Null).unwrap_err().code, ErrorCode::BadArgs);
        // B2: `print_list`는 export가 받는다. 실행기에 답이 없으면(lpstat 없음) NO_PRINTER. 실제 lpstat은 부르지 않는다.
        let data = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::CoreConfig::new(data.path().to_path_buf());
        let fake = std::sync::Arc::new(crate::runner::FakeRunner::new(Vec::new()));
        cfg.runner = fake.clone();
        let printing = Core::with_config(cfg);
        assert_eq!(super::super::dispatch(&printing, "print_list", Value::Null).unwrap_err().code, ErrorCode::NoPrinter);
        assert_eq!(fake.calls().len(), 1);
        // 기존 명령은 그대로 기존 갈래가 받는다.
        assert_eq!(super::super::dispatch(&core, "app_info", Value::Null).unwrap()["name"], "빛글");
    }

    #[test]
    fn doc_check_goes_to_check() {
        assert_eq!(route("doc_check"), Some(Family::Check));
        assert_eq!(route("doc_checks"), None);
        let core = Core::new();
        assert_eq!(super::super::dispatch(&core, "doc_check", Value::Null).unwrap_err().code, ErrorCode::BadArgs);
    }

    #[test]
    fn doc_print_goes_to_export() {
        assert_eq!(route("doc_print"), Some(Family::Export));
        assert_eq!(route("pdf_export"), Some(Family::Export));
        assert_eq!(route("print_list"), Some(Family::Export));
        assert_eq!(route("md_x"), Some(Family::Md));
        assert_eq!(route("secret_set"), Some(Family::Ai));
        assert_eq!(route("ai_doc"), Some(Family::Ai));
        assert_eq!(route("ai_prepare"), Some(Family::Ai));
        assert_eq!(route("ai_suggest"), Some(Family::Ai));
        assert_eq!(route("model_download"), Some(Family::Rec));
        assert_eq!(route("rec_stop"), Some(Family::Rec));
        assert_eq!(route("wipe_plan"), Some(Family::Settings));
        assert_eq!(route("settings_x"), Some(Family::Settings));
        assert_eq!(route("update_check"), Some(Family::Update));
        // 기존 이름 머리(doc_·page_·pic_·history_·app_·dev_)는 여기로 오지 않는다.
        for n in ["doc_open", "doc_printx", "page_svg", "pic_put", "history_list", "app_info", "dev_restart"] {
            assert_eq!(route(n), None, "{n}");
        }
    }
}
