//! 명령 규약(dispatch) 시험. `cargo test -p bitgeul-core --all-features --test commands`
//!
//! 순서는 `sleep`이 아니라 채널(열기 고리의 걸쇠)과 `wait_settled`로 만든다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::protocol::{CmdError, DocSummary, ErrorCode};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{all_locked_hwpx_fixture, hwpx_fixture, locked_hwpx_fixture, write_fixture_dir};
use serde_json::{json, Value};

const SETTLE: Duration = Duration::from_secs(20);

/// 시험 문서 폴더(프로세스마다 하나) = 개발 서버의 `BITGEUL_FIXTURE_DIR` 역할.
fn root() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("bitgeul-commands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_fixture_dir(&dir).unwrap();
        // 같은 파일을 가리키는 폴더 안 링크, 폴더 밖 파일, 밖을 가리키는 링크들.
        std::fs::write(dir.join("slow.hwpx"), hwpx_fixture(1)).unwrap();
        // 문단 1이 잠긴 hwpx, 문단이 모두 잠긴 hwpx(첫 고침에서 보기만으로 바뀜).
        std::fs::write(dir.join("locked.hwpx"), locked_hwpx_fixture()).unwrap();
        std::fs::write(dir.join("all-locked.hwpx"), all_locked_hwpx_fixture()).unwrap();
        let outside = dir
            .parent()
            .unwrap()
            .join(format!("bitgeul-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.hwpx"), hwpx_fixture(1)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(outside.join("secret.hwpx"), dir.join("link-out.hwpx")).unwrap();
            symlink(&outside, dir.join("link-dir")).unwrap();
            symlink(dir.join("four-pages.hwpx"), dir.join("link-in.hwpx")).unwrap();
            symlink("/etc/passwd", dir.join("link-passwd")).unwrap();
        }
        dir
    })
}

fn core() -> Core {
    Core::with_fixture_root(root().to_path_buf())
}

fn ok(core: &Core, name: &str, args: Value) -> Value {
    dispatch(core, name, args).unwrap_or_else(|e| panic!("{name} 실패: {e:?}"))
}

fn err(core: &Core, name: &str, args: Value) -> CmdError {
    match dispatch(core, name, args) {
        Ok(v) => panic!("{name}이 실패해야 한다: {v}"),
        Err(e) => e,
    }
}

fn open(core: &Core, path: &str) -> DocSummary {
    serde_json::from_value(ok(core, "doc_open_path", json!({ "path": path }))).unwrap()
}

/// 열기가 끝날 때까지 기다린 뒤 `doc_status` 명령으로 요약을 받는다.
fn settled(core: &Core, id: &str) -> Value {
    core.docs.wait_settled(id, SETTLE).unwrap();
    ok(core, "doc_status", json!({ "docId": id }))
}

// ---------- 규약 ----------

#[test]
fn app_info() {
    let v = ok(&core(), "app_info", Value::Null);
    assert_eq!(v["name"], "빛글");
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn unknown_command() {
    let e = err(&core(), "no_such_command", Value::Null);
    assert_eq!(e.code, ErrorCode::UnknownCommand);
    assert_eq!(e.message, "내부 오류입니다(코드: UNKNOWN_COMMAND).");
}

#[test]
fn bad_args() {
    let c = core();
    for (name, args) in [
        ("doc_status", json!({})),
        ("doc_status", Value::Null),
        ("doc_status", json!({ "docId": 5 })),
        ("doc_pages", json!([])),
        ("doc_close", json!("d1")),
        ("page_svg", json!({ "docId": "d1" })),
        ("page_svg", json!({ "docId": "d1", "page": -1 })),
        ("page_svg", json!({ "docId": "d1", "page": "0" })),
        ("doc_open_path", json!({})),
        ("doc_open_path", json!({ "path": 7 })),
    ] {
        let e = err(&c, name, args.clone());
        assert_eq!(e.code, ErrorCode::BadArgs, "{name} {args}");
    }
}

#[test]
fn close_unknown() {
    let c = core();
    assert_eq!(
        err(&c, "doc_close", json!({ "docId": "d99" })).code,
        ErrorCode::UnknownDoc
    );
    assert_eq!(
        err(&c, "doc_status", json!({ "docId": "d99" })).code,
        ErrorCode::UnknownDoc
    );
    assert_eq!(
        err(&c, "doc_pages", json!({ "docId": "d99" })).code,
        ErrorCode::UnknownDoc
    );
    assert_eq!(
        err(&c, "page_svg", json!({ "docId": "d99", "page": 0 })).code,
        ErrorCode::UnknownDoc
    );
    assert_eq!(
        err(&c, "doc_close", json!({ "docId": "d99" })).message,
        "이미 닫힌 문서입니다."
    );
}

// ---------- 경로 ----------

#[test]
fn doc_open_path_forbidden_without_root() {
    let c = Core::new();
    assert!(c.fixture_root.is_none());
    for p in ["four-pages.hwpx", "/etc/passwd", ""] {
        assert_eq!(
            err(&c, "doc_open_path", json!({ "path": p })).code,
            ErrorCode::Forbidden,
            "{p}"
        );
    }
    assert!(c.docs.list().is_empty());
}

#[test]
fn doc_open_path_rejects_escape() {
    let c = core();
    let outside_dir = root()
        .parent()
        .unwrap()
        .join(format!("bitgeul-outside-{}", std::process::id()));
    let outside_file = outside_dir.join("secret.hwpx");
    let mut paths: Vec<String> = vec![
        "../../etc/passwd".into(),
        "../".into(),
        "..".into(),
        "sub/../../x.hwpx".into(),
        "/etc/passwd".into(),
        "../nonexistent-file.hwpx".into(),
        outside_file.to_string_lossy().into_owned(),
        // 폴더 안 절대 경로도 받지 않는다(상대 경로만 규약).
        root()
            .join("four-pages.hwpx")
            .to_string_lossy()
            .into_owned(),
    ];
    #[cfg(unix)]
    paths.extend([
        "link-out.hwpx".into(),
        "link-dir/secret.hwpx".into(),
        "link-passwd".into(),
    ]);
    for p in &paths {
        let e = err(&c, "doc_open_path", json!({ "path": p }));
        assert_eq!(e.code, ErrorCode::Forbidden, "{p}");
    }
    // 막힌 요청은 문서를 만들지 않는다.
    assert!(c.docs.list().is_empty());
}

#[test]
fn doc_open_path_allows_link_inside_root_and_reuses() {
    let c = core();
    let a = open(&c, "four-pages.hwpx");
    assert!(!a.existing);
    #[cfg(unix)]
    {
        let b = open(&c, "link-in.hwpx");
        assert!(b.existing, "같은 파일이라 기존 탭으로 간다");
        assert_eq!(b.doc_id, a.doc_id);
    }
}

#[test]
fn doc_open_path_missing_file_is_failed_summary() {
    let c = core();
    let s = open(&c, "없는-파일.hwpx");
    let v = ok(&c, "doc_status", json!({ "docId": s.doc_id }));
    assert_eq!(v["status"]["state"], "failed");
    assert_eq!(v["status"]["error"]["code"], "NOT_FOUND");
}

// ---------- 흐름 ----------

#[test]
fn open_then_pages_then_svg() {
    let c = core();
    let s = open(&c, "four-pages.hwpx");
    assert!(s.doc_id.starts_with('d'));
    assert_eq!(s.name, "four-pages.hwpx");
    let done = settled(&c, &s.doc_id);
    assert_eq!(done["status"], json!({
            "state": "ready",
            "pageCount": 4,
            "revision": 0,
            "editable": { "editable": true, "reason": null },
            "save": { "state": "saved" },
            "originalKept": false,
            "historyCount": 0,
            "historyFailed": false,
            "aiOffLost": false,
        }));
    assert_eq!(done["format"], "hwpx");
    // 경로는 화면부로 가지 않는다.
    assert!(!done.to_string().contains(root().to_str().unwrap()));

    let list = ok(&c, "doc_list", Value::Null);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["docId"], done["docId"]);

    let pages = ok(&c, "doc_pages", json!({ "docId": s.doc_id }));
    assert_eq!(pages["docId"], s.doc_id.as_str());
    assert_eq!(pages["pageCount"], 4);
    let boxes = pages["pages"].as_array().unwrap();
    assert_eq!(boxes.len(), 4);
    for (i, b) in boxes.iter().enumerate() {
        assert_eq!(b["index"], i);
        assert_eq!(b["pageNumber"], i + 1);
        assert!(b["width"].as_f64().unwrap() > 500.0);
        assert!(b["height"].as_f64().unwrap() > 500.0);
    }
    // 쪽 크기는 f32 최단 표기로 나간다(793.7000122…가 아니다).
    let w = boxes[0]["width"].to_string();
    assert!(w.len() < 10, "{w}");

    let svg = ok(&c, "page_svg", json!({ "docId": s.doc_id, "page": 0 }));
    assert_eq!(svg["docId"], s.doc_id.as_str());
    assert_eq!(svg["page"], 0);
    assert_eq!(svg["rev"], 0);
    let text = svg["svg"].as_str().unwrap();
    assert!(
        text.starts_with("<svg") || text.contains("<svg"),
        "{}",
        &text[..text.len().min(80)]
    );
    assert!(text.contains("<text"));

    let e = err(&c, "page_svg", json!({ "docId": s.doc_id, "page": 4 }));
    assert_eq!(e.code, ErrorCode::PageOutOfRange);
    assert_eq!(e.message, "없는 쪽입니다.");

    assert_eq!(
        ok(&c, "doc_close", json!({ "docId": s.doc_id })),
        Value::Null
    );
    assert_eq!(
        err(&c, "doc_status", json!({ "docId": s.doc_id })).code,
        ErrorCode::UnknownDoc
    );
    assert_eq!(ok(&c, "doc_list", Value::Null), json!([]));
}

#[test]
fn failed_doc_gives_its_own_code_and_no_engine_text() {
    let c = core();
    let s = open(&c, "encrypted.hwpx");
    let v = settled(&c, &s.doc_id);
    assert_eq!(v["status"]["state"], "failed");
    assert_eq!(v["format"], Value::Null);
    let error = &v["status"]["error"];
    assert_eq!(error["code"], "ENCRYPTED");
    assert_eq!(
        error["message"],
        "암호가 걸린 문서입니다. 암호를 넣어 여는 기능은 다음 판에 들어갑니다."
    );
    // 오류 객체에는 code와 message뿐이다(rhwp 원문 detail은 나가지 않는다).
    let keys: Vec<&String> = error.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    // 실패한 문서의 쪽 명령은 NOT_READY가 아니라 그 실패 code.
    assert_eq!(
        err(&c, "doc_pages", json!({ "docId": s.doc_id })).code,
        ErrorCode::Encrypted
    );
    assert_eq!(
        err(&c, "page_svg", json!({ "docId": s.doc_id, "page": 0 })).code,
        ErrorCode::Encrypted
    );

    for (name, code) in [
        ("empty.hwp", "EMPTY_FILE"),
        ("garbage.hwp", "UNSUPPORTED_FORMAT"),
        ("drm.hwp", "DRM_PROTECTED"),
        ("fake-zip.hwpx", "UNSUPPORTED_FORMAT"),
        ("truncated.hwp", "CORRUPT"),
    ] {
        let s = open(&c, name);
        let v = settled(&c, &s.doc_id);
        assert_eq!(v["status"]["error"]["code"], code, "{name}: {v}");
    }
}

// ---------- 느린 문서 ----------

/// 이름이 `slow`로 시작하는 문서의 열기를 걸쇠로 붙잡는 고리.
struct Slow {
    entered: Mutex<Receiver<()>>,
    release: Sender<()>,
}

fn core_with_slow_hook() -> (Arc<Core>, Slow) {
    let (entered_tx, entered_rx) = channel::<()>();
    let (release_tx, release_rx) = channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let entered_tx = Mutex::new(entered_tx);
    let hook: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |name: &str| {
        if name.starts_with("slow") {
            entered_tx.lock().unwrap().send(()).unwrap();
            // 풀어 주거나 보내는 쪽이 사라질 때까지.
            let _ = release_rx.lock().unwrap().recv();
        }
    });
    let core = Core {
        docs: DocManager::with_open_hook(hook),
        fixture_root: Some(root().to_path_buf()),
    };
    (
        Arc::new(core),
        Slow {
            entered: Mutex::new(entered_rx),
            release: release_tx,
        },
    )
}

#[test]
fn slow_open_does_not_block_other_commands() {
    let (core, slow) = core_with_slow_hook();
    let fast = open(&core, "four-pages.hwpx");
    settled(&core, &fast.doc_id);

    // 느린 문서 열기는 고리 안에서 멈춘다. 열기 명령 자체는 바로 돌아온다.
    let s = open(&core, "slow.hwpx");
    slow.entered
        .lock()
        .unwrap()
        .recv_timeout(SETTLE)
        .expect("느린 문서가 열기에 들어가야 한다");

    // 멈춘 동안 다른 스레드에서 다른 명령이 답한다. 막히면 시간 초과로 실패한다(걸리지 않고).
    let (done_tx, done_rx) = channel();
    let worker = {
        let core = core.clone();
        let fast_id = fast.doc_id.clone();
        thread::spawn(move || {
            let list = dispatch(&core, "doc_list", Value::Null).unwrap();
            let svg = dispatch(&core, "page_svg", json!({ "docId": fast_id, "page": 1 })).unwrap();
            let pages = dispatch(&core, "doc_pages", json!({ "docId": fast_id })).unwrap();
            done_tx.send((list, svg, pages)).unwrap();
        })
    };
    let (list, svg, pages) = done_rx
        .recv_timeout(SETTLE)
        .expect("느린 열기가 다른 명령을 막으면 안 된다");
    worker.join().unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(svg["svg"].as_str().unwrap().contains("<text"));
    assert_eq!(pages["pageCount"], 4);

    // 그동안 느린 문서는 여전히 여는 중이고, 그 문서의 쪽 명령은 NOT_READY.
    let v = ok(&core, "doc_status", json!({ "docId": s.doc_id }));
    assert_eq!(v["status"]["state"], "opening");
    assert!(v["status"]["elapsedMs"].is_u64());
    assert_eq!(
        err(&core, "doc_pages", json!({ "docId": s.doc_id })).code,
        ErrorCode::NotReady
    );
    assert_eq!(
        err(&core, "page_svg", json!({ "docId": s.doc_id, "page": 0 })).message,
        "문서를 아직 여는 중입니다."
    );

    // 여는 중에 닫으면 바로 사라진다(스레드는 기다리지 않는다).
    assert_eq!(
        ok(&core, "doc_close", json!({ "docId": s.doc_id })),
        Value::Null
    );
    assert_eq!(
        err(&core, "doc_status", json!({ "docId": s.doc_id })).code,
        ErrorCode::UnknownDoc
    );
    slow.release.send(()).unwrap();
    core.docs.join_closed_for_test();
}

#[test]
fn slow_open_becomes_ready_after_release() {
    let (core, slow) = core_with_slow_hook();
    let s = open(&core, "slow.hwpx");
    slow.entered.lock().unwrap().recv_timeout(SETTLE).unwrap();
    slow.release.send(()).unwrap();
    let v = settled(&core, &s.doc_id);
    assert_eq!(v["status"], json!({
            "state": "ready",
            "pageCount": 1,
            "revision": 0,
            "editable": { "editable": true, "reason": null },
            "save": { "state": "saved" },
            "originalKept": false,
            "historyCount": 0,
            "historyFailed": false,
            "aiOffLost": false,
        }));
}

// ---------- 편집 ----------

fn body(para: u32, offset: u32) -> Value {
    json!({ "section": 0, "para": para, "offset": offset, "cell": [] })
}

#[test]
fn doc_edit_roundtrip() {
    let c = core();
    let s = open(&c, "four-pages.hwp");
    let ready = settled(&c, &s.doc_id);
    assert_eq!(ready["status"]["revision"], 0);
    assert_eq!(ready["status"]["editable"], json!({ "editable": true, "reason": null }));

    let r = ok(
        &c,
        "doc_edit",
        json!({ "docId": s.doc_id, "cmds": [
            { "kind": "InsertText", "at": body(1, 0), "text": "가" },
        ]}),
    );
    assert_eq!(r["docId"], s.doc_id.as_str());
    assert_eq!(r["revision"], 1);
    assert_eq!(r["pageCount"], 4);
    assert_eq!(r["caret"]["pos"], body(1, 1));
    assert!(r["caret"].get("rect").is_some(), "rect 자리는 늘 있다(null 가능): {r}");

    let st = ok(&c, "doc_status", json!({ "docId": s.doc_id }));
    assert_eq!(st["status"]["revision"], 1);
    assert_eq!(st["status"]["editable"]["editable"], true);

    // 그린 쪽의 수정 번호가 따라온다. 쪽 상자도 그대로 받을 수 있다.
    let svg = ok(&c, "page_svg", json!({ "docId": s.doc_id, "page": 0 }));
    assert_eq!(svg["rev"], 1);
    assert!(svg["svg"].as_str().unwrap().contains("<svg"));
    assert_eq!(ok(&c, "doc_pages", json!({ "docId": s.doc_id }))["pageCount"], 4);

    // 잘못된 위치는 BAD_POSITION, 수정 번호는 그대로.
    let e = err(
        &c,
        "doc_edit",
        json!({ "docId": s.doc_id, "cmds": [{ "kind": "InsertText", "at": body(999, 0), "text": "가" }]}),
    );
    assert_eq!(e.code, ErrorCode::BadPosition);
    assert_eq!(e.message, "커서 위치가 맞지 않습니다. 문서를 다시 눌러 주세요.");
    // 칸 위치(없는 표)도 BAD_POSITION.
    let in_cell = json!({ "section": 0, "para": 1, "offset": 0,
        "cell": [{ "control": 9, "cell": 0, "para": 0 }] });
    let e = err(
        &c,
        "doc_edit",
        json!({ "docId": s.doc_id, "cmds": [{ "kind": "InsertText", "at": in_cell, "text": "가" }]}),
    );
    assert_eq!(e.code, ErrorCode::BadPosition);
    assert_eq!(ok(&c, "doc_status", json!({ "docId": s.doc_id }))["status"]["revision"], 1);
}

/// `extend`면 위아래가 표 속으로 들어가지 않고 통째로 지난다. 없으면 지금처럼 들어간다.
#[test]
fn doc_move_that_extends_passes_a_table() {
    let c = core();
    let s = open(&c, "edit-table.hwp");
    settled(&c, &s.doc_id);
    let go = |pos: Value, motion: &str, extend: Value| {
        let mut args = json!({ "docId": s.doc_id, "pos": pos, "motion": motion, "preferredX": null });
        if !extend.is_null() {
            args["extend"] = extend;
        }
        ok(&c, "doc_move", args)["pos"].clone()
    };
    for extend in [Value::Null, json!(false)] {
        assert_eq!(go(body(0, 0), "down", extend)["cell"][0]["cell"], 0);
    }
    assert_eq!(go(body(0, 0), "down", json!(true)), body(1, 0));
    assert_eq!(go(body(1, 0), "down", json!(true)), body(2, 0));
    assert_eq!(go(body(2, 0), "up", json!(true)), body(1, 0));
    assert_eq!(go(body(1, 0), "up", json!(true)), body(0, 0));
}

#[test]
fn doc_edit_refusals() {
    let c = core();
    let cmd = json!({ "kind": "SplitParagraph", "at": body(0, 0) });
    // 잠긴 문단: PART_LOCKED, 문서와 상태는 그대로.
    let l = open(&c, "locked.hwpx");
    settled(&c, &l.doc_id);
    let locked = json!({ "kind": "InsertText", "at": body(1, 0), "text": "가" });
    let e = err(&c, "doc_edit", json!({ "docId": l.doc_id, "cmds": [locked] }));
    assert_eq!(e.code, ErrorCode::PartLocked);
    assert_eq!(e.message, "이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.");
    let v = ok(&c, "doc_status", json!({ "docId": l.doc_id }));
    assert_eq!(v["status"]["revision"], 0);
    assert_eq!(v["status"]["editable"], json!({ "editable": true, "reason": null }));
    // 문단이 모두 잠긴 문서: 첫 고침에서 보기만으로 바뀌고 NOT_EDITABLE. 상태도 곧바로 따른다.
    let x = open(&c, "all-locked.hwpx");
    settled(&c, &x.doc_id);
    let e = err(&c, "doc_edit", json!({ "docId": x.doc_id, "cmds": [cmd.clone()] }));
    assert_eq!(e.code, ErrorCode::NotEditable);
    assert_eq!(e.message, "이 문서는 아직 고칠 수 없습니다.");
    let v = ok(&c, "doc_status", json!({ "docId": x.doc_id }));
    assert_eq!(v["status"]["editable"], json!({ "editable": false, "reason": "NOT_PRESERVABLE" }));
    assert_eq!(v["status"]["revision"], 0);
    let e = err(&c, "doc_edit", json!({ "docId": x.doc_id, "cmds": [cmd.clone()] }));
    assert_eq!(e.code, ErrorCode::NotEditable);
    assert_eq!(
        err(&c, "doc_edit", json!({ "docId": "d999", "cmds": [cmd.clone()] })).code,
        ErrorCode::UnknownDoc
    );

    let h = open(&c, "four-pages.hwp");
    settled(&c, &h.doc_id);
    for args in [
        json!({ "docId": h.doc_id, "cmds": [] }),
        json!({ "docId": h.doc_id }),
        json!({ "docId": h.doc_id, "cmds": [{ "kind": "Nope", "at": body(0, 0) }] }),
        json!({ "docId": h.doc_id, "cmds": [{ "kind": "InsertText", "at": body(0, 0) }] }),
    ] {
        assert_eq!(err(&c, "doc_edit", args.clone()).code, ErrorCode::BadArgs, "{args}");
    }
    for (name, args) in [
        ("doc_compose", json!({ "docId": h.doc_id, "at": 1, "text": "" })),
        ("doc_hit", json!({ "docId": h.doc_id, "page": 0 })),
        ("doc_caret", json!({ "docId": h.doc_id })),
        ("doc_select", json!({ "docId": h.doc_id, "anchor": body(0, 0) })),
        ("doc_move", json!({ "docId": h.doc_id, "pos": body(0, 0), "motion": "sideways", "preferredX": null })),
        ("doc_text", json!({ "docId": h.doc_id, "from": body(0, 0) })),
        ("doc_undo", json!({})),
        ("doc_redo", json!({ "docId": 3 })),
    ] {
        assert_eq!(err(&c, name, args.clone()).code, ErrorCode::BadArgs, "{name} {args}");
    }
    // 없는 쪽을 누르면 PAGE_OUT_OF_RANGE.
    assert_eq!(
        err(&c, "doc_hit", json!({ "docId": h.doc_id, "page": 99, "x": 1.0, "y": 1.0 })).code,
        ErrorCode::PageOutOfRange
    );
}

#[test]
fn edit_and_query_commands_are_wired() {
    let c = core();
    let h = open(&c, "four-pages.hwp");
    settled(&c, &h.doc_id);
    let id = h.doc_id.as_str();
    // 할 일이 없으면 null(되돌리기 기록이 비었거나 아직 없는 기능).
    assert_eq!(ok(&c, "doc_undo", json!({ "docId": id })), Value::Null);
    assert_eq!(ok(&c, "doc_redo", json!({ "docId": id })), Value::Null);
    // 지금 용지(N4): 값과 수정 번호를 주고, 없는 쪽은 거절한다.
    let page = ok(&c, "doc_page_setup", json!({ "docId": id, "page": 0 }));
    assert_eq!((&page["docId"], &page["revision"], &page["locked"]), (&json!(id), &json!(0), &json!(false)));
    assert!(page["width"].as_i64().unwrap() > 0 && page["margins"]["gutter"].is_i64(), "{page}");
    assert_eq!((&page["section"], &page["sections"], &page["wide"]), (&json!(0), &json!(1), &json!(0)));
    assert!(page["body"]["width"].as_f64().unwrap() > 0.0, "{page}");
    assert_eq!(err(&c, "doc_page_setup", json!({ "docId": id, "page": 9 })).code, ErrorCode::PageOutOfRange);
    // 질의 명령은 모두 연결되어 있다: 성공하거나 규약 안의 오류로 답한다(UNKNOWN_COMMAND가 아니다).
    for (name, args) in [
        ("doc_hit", json!({ "docId": id, "page": 0, "x": 100.0, "y": 100.0 })),
        ("doc_caret", json!({ "docId": id, "pos": body(1, 0) })),
        ("doc_select", json!({ "docId": id, "anchor": body(1, 0), "focus": body(1, 2) })),
        ("doc_move", json!({ "docId": id, "pos": body(1, 0), "motion": "right", "preferredX": null })),
        ("doc_text", json!({ "docId": id, "from": body(1, 0), "to": body(1, 2) })),
        ("doc_compose", json!({ "docId": id, "at": body(1, 0), "text": "ㅎ" })),
    ] {
        if let Err(e) = dispatch(&c, name, args) {
            assert!(
                matches!(e.code, ErrorCode::BadPosition | ErrorCode::NotEditable),
                "{name}: {e:?}"
            );
        }
    }
    // 문서는 여전히 쓸 수 있다.
    assert_eq!(settled(&c, id)["status"]["state"], "ready");
}

// ---------- 개발 명령(dev_*, T9) ----------

#[test]
fn dev_commands_forbidden_without_fixture_root() {
    let c = Core::new();
    for (name, args) in [
        ("dev_copy_fixture", json!({ "src": "four-pages.hwp", "dst": "work/a.hwp" })),
        ("dev_inspect_file", json!({ "path": "four-pages.hwp" })),
        ("dev_alter_file", json!({ "path": "work/a.hwp", "op": "makeReadOnly" })),
        ("dev_save_as", json!({ "docId": "d1", "path": "work/b.hwp" })),
    ] {
        assert_eq!(err(&c, name, args).code, ErrorCode::Forbidden, "{name}");
    }
}

#[test]
fn dev_copy_and_inspect() {
    let c = core();
    let dst = format!("work/copy-{}.hwp", std::process::id());
    assert_eq!(ok(&c, "dev_copy_fixture", json!({ "src": "four-pages.hwp", "dst": dst })), Value::Null);
    let r = ok(&c, "dev_inspect_file", json!({ "path": dst }));
    assert_eq!(r["pageCount"], 4);
    assert_eq!(r["paragraphs"][0], "빛글 시험 1-1");
    assert_eq!(r["size"], std::fs::metadata(root().join("four-pages.hwp")).unwrap().len());
    assert_eq!(r["sha256"].as_str().unwrap().len(), 64);
    // 없는 파일은 NOT_FOUND.
    assert_eq!(err(&c, "dev_inspect_file", json!({ "path": "work/없음.hwp" })).code, ErrorCode::NotFound);
    // 쓰는 자리는 work/·mail-tmp/ 아래만. 폴더 밖·다른 자리는 FORBIDDEN.
    for dst in ["copy.hwp", "../x.hwp", "/tmp/x.hwp", "work/../x.hwp", "link-dir/x.hwp"] {
        let e = err(&c, "dev_copy_fixture", json!({ "src": "four-pages.hwp", "dst": dst }));
        assert_eq!(e.code, ErrorCode::Forbidden, "{dst}");
    }
    assert_eq!(
        err(&c, "dev_copy_fixture", json!({ "src": "../secret.hwpx", "dst": "work/s.hwpx" })).code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        err(&c, "dev_alter_file", json!({ "path": "four-pages.hwp", "op": "remove" })).code,
        ErrorCode::Forbidden,
        "픽스처 원본은 바꾸지 못한다"
    );
    // 바꾸기: 한 바이트 덧붙이기, 읽기 전용, 지우기.
    let before = r["size"].as_u64().unwrap();
    ok(&c, "dev_alter_file", json!({ "path": dst, "op": "appendByte" }));
    assert_eq!(ok(&c, "dev_inspect_file", json!({ "path": dst }))["size"], before + 1);
    ok(&c, "dev_alter_file", json!({ "path": dst, "op": "makeReadOnly" }));
    assert!(std::fs::metadata(root().join(&dst)).unwrap().permissions().readonly());
    ok(&c, "dev_alter_file", json!({ "path": dst, "op": "remove" }));
    assert!(!root().join(&dst).exists());
}

#[test]
fn dev_save_as_and_revert_are_wired() {
    let c = core();
    let s = open(&c, "four-pages.hwp");
    settled(&c, &s.doc_id);
    let dst = format!("work/saved-{}.hwp", std::process::id());
    let r = ok(&c, "dev_save_as", json!({ "docId": s.doc_id, "path": dst }));
    assert_eq!(r["docId"], s.doc_id.as_str());
    assert_eq!(r["status"]["save"]["state"], "saved");
    assert_eq!(r["status"]["originalKept"], true);
    assert_eq!(ok(&c, "dev_inspect_file", json!({ "path": dst }))["pageCount"], 4);
    assert_eq!(
        err(&c, "dev_save_as", json!({ "docId": s.doc_id, "path": "mail-tmp/x.hwp" })).code,
        ErrorCode::Forbidden,
        "dev_save_as는 work/ 아래만"
    );
    // 되돌리기 명령도 연결되어 있다(원본이 보관돼 있으니 다시 연다).
    let r = ok(&c, "doc_revert_original", json!({ "docId": s.doc_id }));
    assert_eq!(r["docId"], s.doc_id.as_str());
    assert_eq!(settled(&c, &s.doc_id)["status"]["state"], "ready");
    assert_eq!(err(&c, "doc_revert_original", json!({ "docId": "d999" })).code, ErrorCode::UnknownDoc);
    let _ = std::fs::remove_file(root().join(&dst));
}

#[test]
fn doc_flush_returns_summary() {
    // 기본 임시 폴더 규칙은 시험 폴더(임시 폴더 안)를 "그 자리에 저장하지 않음"으로 본다. 규칙 없이 만든다.
    let data = std::env::temp_dir().join(format!("bitgeul-flush-data-{}", std::process::id()));
    let mut cfg = bitgeul_core::config::CoreConfig::new(data.clone());
    cfg.fixture_root = Some(root().to_path_buf());
    let c = Core::with_config(cfg);
    let dst = format!("work/flush-{}.hwp", std::process::id());
    ok(&c, "dev_copy_fixture", json!({ "src": "four-pages.hwp", "dst": dst }));
    let s = open(&c, &dst);
    settled(&c, &s.doc_id);
    // 고친 것이 없으면 바로 저장됨.
    let r = ok(&c, "doc_flush", json!({ "docId": s.doc_id }));
    assert_eq!(r["docId"], s.doc_id.as_str());
    assert_eq!(r["status"]["save"]["state"], "saved");
    let cmd = json!({ "kind": "InsertText", "at": body(0, 0), "text": "지금 " });
    ok(&c, "doc_edit", json!({ "docId": s.doc_id, "cmds": [cmd] }));
    let r = ok(&c, "doc_flush", json!({ "docId": s.doc_id }));
    let back: DocSummary = serde_json::from_value(r.clone()).expect("DocSummary 모양");
    assert_eq!(back.doc_id, s.doc_id);
    assert_eq!(r["status"]["save"]["state"], "saved", "{r}");
    assert_eq!(r["status"]["revision"], 1);
    let f = ok(&c, "dev_inspect_file", json!({ "path": dst }));
    assert_eq!(f["paragraphs"][0], "지금 빛글 시험 1-1");
    assert_eq!(err(&c, "doc_flush", json!({})).code, ErrorCode::BadArgs);
    assert_eq!(err(&c, "doc_flush", Value::Null).code, ErrorCode::BadArgs);
    assert_eq!(err(&c, "doc_flush", json!({ "docId": "d999" })).code, ErrorCode::UnknownDoc);
    ok(&c, "doc_close", json!({ "docId": s.doc_id }));
    let _ = std::fs::remove_file(root().join(&dst));
    let _ = std::fs::remove_dir_all(&data);
}

// ---------- 찾기(M3b T3) ----------

#[test]
fn doc_find_roundtrip() {
    let c = core();
    let s = open(&c, "four-pages.hwp");
    settled(&c, &s.doc_id);
    let id = s.doc_id.as_str();
    let r = ok(&c, "doc_find", json!({ "docId": id, "query": "시험" }));
    assert_eq!(r["docId"], id);
    assert_eq!(r["total"], 40);
    assert_eq!(r["truncated"], false);
    assert_eq!(r["revision"], 0);
    let m = &r["matches"][0];
    assert_eq!(m["start"], body(0, 3));
    assert_eq!(m["end"], body(0, 5));
    assert_eq!(m["text"], "시험");
    assert_eq!(m["page"], 0);
    assert_eq!(m["lastPage"], 0);
    assert_eq!(m["locked"], false);

    let ranges = json!([{ "start": m["start"], "end": m["end"] }, { "start": body(99, 0), "end": body(99, 1) }]);
    let rects = ok(&c, "doc_find_rects", json!({ "docId": id, "ranges": ranges }));
    assert_eq!(rects["docId"], id);
    assert_eq!(rects["revision"], 0);
    assert_eq!(rects["rects"][0][0]["page"], 0);
    assert_eq!(rects["rects"][1], json!([]));

    // 찾은 자리를 그대로 바꾸기에 넣는다.
    let cmd = json!({ "kind": "ReplaceRange", "start": m["start"], "end": m["end"], "text": "검사", "expect": m["text"] });
    assert_eq!(ok(&c, "doc_edit", json!({ "docId": id, "cmds": [cmd] }))["revision"], 1);
    assert_eq!(ok(&c, "doc_find", json!({ "docId": id, "query": "시험" }))["total"], 39);
    assert_eq!(err(&c, "doc_find", json!({ "docId": "d999", "query": "가" })).code, ErrorCode::UnknownDoc);
    assert_eq!(err(&c, "doc_find", json!({ "docId": id })).code, ErrorCode::BadArgs);
    assert_eq!(err(&c, "doc_find_rects", json!({ "docId": id })).code, ErrorCode::BadArgs);
}

#[test]
fn doc_find_rejects_long_query() {
    let c = core();
    let s = open(&c, "four-pages.hwp");
    settled(&c, &s.doc_id);
    let long = "가".repeat(257);
    let e = err(&c, "doc_find", json!({ "docId": s.doc_id, "query": long }));
    assert_eq!(e.code, ErrorCode::BadArgs);
    // 256자는 된다.
    let r = ok(&c, "doc_find", json!({ "docId": s.doc_id, "query": "가".repeat(256) }));
    assert_eq!(r["total"], 0);
}

#[test]
fn doc_find_rects_rejects_65() {
    let c = core();
    let s = open(&c, "four-pages.hwp");
    settled(&c, &s.doc_id);
    let one = json!({ "start": body(0, 0), "end": body(0, 1) });
    let e = err(&c, "doc_find_rects", json!({ "docId": s.doc_id, "ranges": vec![one.clone(); 65] }));
    assert_eq!(e.code, ErrorCode::BadArgs);
    let r = ok(&c, "doc_find_rects", json!({ "docId": s.doc_id, "ranges": vec![one; 64] }));
    assert_eq!(r["rects"].as_array().unwrap().len(), 64);
}

#[test]
fn doc_find_status_after_view_only_switch() {
    let c = core();
    let x = open(&c, "all-locked.hwpx");
    let v = settled(&c, &x.doc_id);
    assert_eq!(v["status"]["editable"]["editable"], true);
    let r = ok(&c, "doc_find", json!({ "docId": x.doc_id, "query": "시험" }));
    assert!(r["matches"].as_array().unwrap().iter().all(|m| m["locked"] == true));
    let v = ok(&c, "doc_status", json!({ "docId": x.doc_id }));
    assert_eq!(v["status"]["editable"], json!({ "editable": false, "reason": "NOT_PRESERVABLE" }));
}

// ---------- 지난 모습 개발 명령(M3g T8) ----------

/// 기록 시험용 핵심부: 시험마다 따로 만든 데이터·픽스처·문서 폴더, 손으로 가는 시계.
struct Hist {
    core: Core,
    clock: Arc<bitgeul_core::clock::ManualClock>,
    fixture: tempfile::TempDir,
    docs: tempfile::TempDir,
    _data: tempfile::TempDir,
}

const HQUIET: u64 = 50;
const NOW0: u64 = 1_800_000_000_000;
const DAY: u64 = 86_400_000;

fn hist_core(with_fixture: bool) -> Hist {
    use bitgeul_core::config::{CoreConfig, SaveTiming};
    let fixture = tempfile::tempdir().unwrap();
    let docs = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(bitgeul_core::clock::ManualClock::new(NOW0));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: HQUIET, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    if with_fixture {
        cfg.fixture_root = Some(fixture.path().to_path_buf());
    }
    Hist { core: Core::with_config(cfg), clock, fixture, docs, _data: data }
}

impl Hist {
    /// 문서를 열어 `n`번 고치고 저장한다(모습 n개 + 받은 원본). 문서 번호를 준다.
    fn saved(&self, n: usize) -> String {
        let path = self.docs.path().join("a.hwp");
        std::fs::write(&path, bitgeul_core::testkit::hwp_fixture(4)).unwrap();
        let s = self.core.docs.open_path(&path);
        self.core.docs.wait_settled(&s.doc_id, SETTLE).unwrap();
        for i in 0..n {
            let at = bitgeul_core::protocol::TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
            let text = format!("글{i}");
            self.core
                .docs
                .edit(&s.doc_id, vec![bitgeul_core::protocol::EditCmd::InsertText { at, text }])
                .expect("편집");
            self.clock.advance(HQUIET + 10);
            self.core.docs.wait_saved(&s.doc_id, SETTLE).unwrap();
        }
        s.doc_id
    }

    fn files(&self, id: &str) -> Value {
        ok(&self.core, "dev_history_files", json!({ "docId": id }))
    }

    fn history_count(&self, id: &str) -> u64 {
        ok(&self.core, "doc_status", json!({ "docId": id }))["status"]["historyCount"].as_u64().unwrap()
    }
}

#[test]
fn dev_history_files_reports_counts_only() {
    let h = hist_core(true);
    let id = h.saved(3);
    let r = h.files(&id);
    assert_eq!(r["lines"], 3);
    assert!((1..=3).contains(&r["packs"].as_u64().unwrap()), "{r}");
    assert!(r["packBytes"].as_u64().unwrap() > 0);
    assert_eq!(r["hasOriginal"], true);
    // 응답의 키는 이 넷뿐이고 값은 수·참거짓뿐이다(경로·번호·파일 이름이 없다).
    let obj = r.as_object().unwrap();
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["hasOriginal", "lines", "packBytes", "packs"]);
    assert!(obj.values().all(|v| v.is_u64() || v.is_boolean()), "{r}");
    let text = r.to_string();
    assert!(!text.contains('/') && !text.contains("history") && !text.contains(".pack"), "{text}");
}

#[test]
fn dev_history_files_without_history_is_empty_and_unknown_doc_fails() {
    let h = hist_core(true);
    let id = h.saved(0);
    let r = h.files(&id);
    assert_eq!((r["lines"].as_u64(), r["packs"].as_u64(), r["packBytes"].as_u64()), (Some(0), Some(0), Some(0)));
    assert_eq!(err(&h.core, "dev_history_files", json!({ "docId": "없는문서" })).code, ErrorCode::UnknownDoc);
}

#[test]
fn dev_history_shift_then_prunes() {
    let h = hist_core(true);
    let id = h.saved(5);
    assert_eq!(h.files(&id)["lines"], 5);
    assert_eq!(h.history_count(&id), 6);
    assert_eq!(ok(&h.core, "dev_history_shift", json!({ "docId": id, "ms": 40 * DAY })), Value::Null);
    // 40일 앞당기면 모두 같은 날 → 마지막 하나만 남는다(받은 원본 + 1).
    let r = h.files(&id);
    assert_eq!(r["lines"], 1, "{r}");
    assert_eq!(r["hasOriginal"], true);
    assert_eq!(h.history_count(&id), 2, "수가 곧바로 새 값이다");
    // 남은 모습은 읽힌다(바이트 해시 확인 포함): 목록 한 줄 + 원본.
    let list = ok(&h.core, "history_list", json!({ "docId": id }));
    let entries = list["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|e| e["readable"] == true));
    let kept = entries[0]["version"].as_u64().unwrap();
    assert_eq!(kept, 5);
    assert!(entries[0]["atMs"].as_u64().unwrap() <= NOW0 - 39 * DAY);
    ok(&h.core, "history_page_svg", json!({ "docId": id, "version": kept, "page": 0 }));
    // 솎아 낸 모습은 더는 읽을 수 없다.
    assert_eq!(
        err(&h.core, "history_page_svg", json!({ "docId": id, "version": 2, "page": 0 })).code,
        ErrorCode::BadArgs
    );
}

#[test]
fn dev_history_shift_saturates_at_zero() {
    let h = hist_core(true);
    let id = h.saved(2);
    ok(&h.core, "dev_history_shift", json!({ "docId": id, "ms": u64::MAX }));
    let list = ok(&h.core, "history_list", json!({ "docId": id }));
    let e = list["entries"].as_array().unwrap();
    // 모두 0시각 → 같은 날 하나만 남고(마지막 것), 그 시각은 0.
    assert_eq!(e[0]["atMs"], 0);
    assert_eq!(h.files(&id)["lines"], 1);
}

#[test]
fn dev_rename_file_stays_in_work() {
    let h = hist_core(true);
    let root = h.fixture.path().to_path_buf();
    std::fs::write(root.join("original.hwp"), b"fixture").unwrap();
    ok(&h.core, "dev_copy_fixture", json!({ "src": "original.hwp", "dst": "work/a.hwp" }));
    ok(&h.core, "dev_copy_fixture", json!({ "src": "original.hwp", "dst": "work/c.hwp" }));
    assert_eq!(ok(&h.core, "dev_rename_file", json!({ "path": "work/a.hwp", "to": "work/b.hwp" })), Value::Null);
    assert!(!root.join("work/a.hwp").exists() && root.join("work/b.hwp").is_file());
    // 이미 있는 이름으로 덮어쓰지 않는다. 없는 파일은 NOT_FOUND.
    assert_eq!(
        err(&h.core, "dev_rename_file", json!({ "path": "work/b.hwp", "to": "work/c.hwp" })).code,
        ErrorCode::Forbidden
    );
    assert!(root.join("work/b.hwp").is_file() && root.join("work/c.hwp").is_file());
    assert_eq!(
        err(&h.core, "dev_rename_file", json!({ "path": "work/없음.hwp", "to": "work/d.hwp" })).code,
        ErrorCode::NotFound
    );
    // 어느 쪽이든 work/ 밖이면 FORBIDDEN이고 아무것도 옮겨지지 않는다.
    for (path, to) in [
        ("work/b.hwp", "../out.hwp"),
        ("work/b.hwp", "out.hwp"),
        ("work/b.hwp", "mail-tmp/b.hwp"),
        ("work/b.hwp", "work/../out.hwp"),
        ("work/b.hwp", "/tmp/out.hwp"),
        ("original.hwp", "work/x.hwp"),
        ("../original.hwp", "work/x.hwp"),
        ("work/../original.hwp", "work/x.hwp"),
        ("/etc/passwd", "work/x.hwp"),
    ] {
        let e = err(&h.core, "dev_rename_file", json!({ "path": path, "to": to }));
        assert_eq!(e.code, ErrorCode::Forbidden, "{path} -> {to}");
    }
    assert!(root.join("original.hwp").is_file() && root.join("work/b.hwp").is_file());
    assert!(!root.join("work/x.hwp").exists() && !root.parent().unwrap().join("out.hwp").exists());
    // 인자가 틀리면 BAD_ARGS.
    assert_eq!(err(&h.core, "dev_rename_file", json!({ "path": "work/b.hwp" })).code, ErrorCode::BadArgs);
}

#[test]
fn dev_history_needs_fixture_root() {
    let h = hist_core(false);
    for (name, args) in [
        ("dev_history_files", json!({ "docId": "d1" })),
        ("dev_history_shift", json!({ "docId": "d1", "ms": 1 })),
        ("dev_rename_file", json!({ "path": "work/a.hwp", "to": "work/b.hwp" })),
    ] {
        assert_eq!(err(&h.core, name, args).code, ErrorCode::Forbidden, "{name}");
    }
}
