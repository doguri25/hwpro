//! 네트워크로 나가지 않음 확인용 순회: `no_net_tour <fixture_dir>` (`scripts/check-no-network.sh`가 strace 아래 돌린다).
//!
//! 임시 데이터 폴더로 핵심부를 만들고 앱이 쓰는 것과 같은 `dispatch` 명령으로 문서 열기·고치기·저장(hwpx·md·odt),
//! PDF 내보내기, 보낼 글 짜기(`ai_prepare`)와 키 없는 `ai_suggest`·`ai_brief`·`ai_summarize`(`AI_NO_KEY`), 모델 없는 녹음(사인파)과 그 소리 조각 읽기(`rec_audio`), 비밀 값 상태와 키 없는 `secret_test`(`AI_NO_KEY`), 모두 제거 미리 보기를 차례로 한다.
//! 네트워크 정책·AI 제공자는 가짜로 바꾸지 않는다: 진짜 제공자가 키가 없어 소켓을 만들기 전에 멈추는 것을 보는 것이 목적이다.
//! 단계마다 기대와 다르면 한 줄 적고 종료 코드 1, 쓰임새 오류는 2. 문서는 `<fixture_dir>`에 있으면 그것을 복사해 쓰고,
//! 없으면 `testkit`으로 임시 폴더에 만든다(원본은 고치지 않는다).
//!
//! 단계를 더하려면 아래 `steps()` 목록에 `("이름", 함수)` 한 줄을 넣는다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::testkit;
use serde_json::{json, Value};

/// 열기·저장을 기다리는 한도.
const WAIT: Duration = Duration::from_secs(120);

/// 순회가 단계 사이에 쥐는 것.
struct Tour {
    core: Core,
    /// 문서 이름(픽스처 폴더 기준) → 문서 번호.
    ids: Vec<(String, String)>,
    /// 첫 문서(hwpx)의 번호.
    first: String,
    /// 마지막으로 짠 것의 번호.
    prep: String,
}

type Step = (&'static str, fn(&mut Tour) -> Result<(), String>);

/// 단계 목록. 순서대로 돈다.
fn steps() -> Vec<Step> {
    vec![
        ("hwpx 열기", |t| t.open("tour.hwpx")),
        ("hwpx 글 넣고 저장", |t| t.edit_and_save("tour.hwpx")),
        ("md 열기", |t| t.open("tour.md")),
        ("md 글 넣고 저장", |t| t.edit_and_save("tour.md")),
        ("odt 열기", |t| t.open("tour.odt")),
        ("odt 글 넣고 저장", |t| t.edit_and_save("tour.odt")),
        ("PDF 내보내기", pdf_export),
        ("키 없이 ai_prepare", ai_prepare_no_key),
        ("ai_prepare(고른 글, 고르지 않은 요청)", ai_prepare),
        ("키 없이 ai_suggest", ai_no_key),
        ("키 없이 ai_brief(공문 정리)", brief_no_key),
        ("form_read, 키 없이 ai_prepare(양식 채우기)", form_no_key),
        ("secret_status", secret_status),
        ("키 없이 secret_test", secret_test_no_key),
        ("model_status", model_status),
        ("rec_start·rec_status·rec_stop(사인파)", rec_cycle),
        ("rec_list", rec_list),
        ("rec_audio(소리 조각)", rec_audio),
        ("키 없이 ai_summarize", summary_no_key),
        ("wipe_plan(미리 보기만)", wipe_plan),
    ]
}

fn call(core: &Core, name: &str, args: Value) -> Result<Value, String> {
    dispatch(core, name, args).map_err(|e| format!("{name}이 실패함: {:?} {}", e.code, e.message))
}

fn pos(para: u32, offset: u32) -> Value {
    json!({ "section": 0, "para": para, "offset": offset, "cell": [] })
}

impl Tour {
    fn id(&self, name: &str) -> Result<String, String> {
        self.ids.iter().find(|(n, _)| n == name).map(|(_, i)| i.clone()).ok_or_else(|| format!("{name}이 열려 있지 않음"))
    }

    /// 준비·실패가 될 때까지 `doc_status`를 부른다.
    fn settle(&self, id: &str) -> Result<Value, String> {
        let t0 = Instant::now();
        loop {
            let s = call(&self.core, "doc_status", json!({ "docId": id }))?;
            match s["status"]["state"].as_str() {
                Some("ready") => return Ok(s),
                Some("failed") => return Err(format!("문서 열기 실패: {}", s["status"]["error"]["code"])),
                _ => {}
            }
            if t0.elapsed() > WAIT {
                return Err("문서 열기가 시간 안에 끝나지 않음".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn open(&mut self, name: &str) -> Result<(), String> {
        let r = call(&self.core, "doc_open_path", json!({ "path": name }))?;
        let id = r["docId"].as_str().ok_or("doc_open_path 답에 docId가 없음")?.to_string();
        let s = self.settle(&id)?;
        if s["status"]["pageCount"].as_u64().unwrap_or(0) < 1 {
            return Err(format!("{name}: 쪽이 0개"));
        }
        if self.ids.is_empty() {
            self.first = id.clone();
        }
        self.ids.push((name.to_string(), id));
        Ok(())
    }

    fn edit_and_save(&mut self, name: &str) -> Result<(), String> {
        let id = self.id(name)?;
        let cmds = json!([{ "kind": "InsertText", "at": pos(0, 0), "text": "순회 " }]);
        call(&self.core, "doc_edit", json!({ "docId": id, "cmds": cmds }))?;
        let r = call(&self.core, "doc_flush", json!({ "docId": id }))?;
        let save = r["status"]["save"]["state"].as_str().unwrap_or("?");
        if save != "saved" {
            return Err(format!("{name}: 저장 뒤 상태가 saved가 아님({save}, {})", r["status"]["save"]["reason"]));
        }
        if r["status"]["revision"].as_u64() != Some(1) {
            return Err(format!("{name}: 수정 번호가 1이 아님({})", r["status"]["revision"]));
        }
        Ok(())
    }
}

fn pdf_export(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "pdf_export", json!({ "docId": t.first }))?;
    if r["needsPlace"] != false || r["pages"].as_u64().unwrap_or(0) < 1 {
        return Err(format!("pdf_export가 문서 옆에 쓰지 못함: {r}"));
    }
    Ok(())
}

fn ai_prepare_no_key(t: &mut Tour) -> Result<(), String> {
    let args = json!({ "docId": t.first, "from": pos(0, 0), "to": pos(0, 2), "prompt": "더 공손하게" });
    match dispatch(&t.core, "ai_prepare", args) {
        Err(e) if e.code == ErrorCode::AiNoKey => Ok(()),
        Err(e) => Err(format!("ai_prepare가 AI_NO_KEY가 아닌 오류를 줌: {:?}", e.code)),
        Ok(_) => Err("ai_prepare가 키 없이 성공함".into()),
    }
}

/// 가짜 키를 넣고 짠다: 화면에 보일 글을 만드는 데에는 네트워크가 필요 없다. 끝나면 키를 지운다.
fn ai_prepare(t: &mut Tour) -> Result<(), String> {
    call(&t.core, "secret_set", json!({ "provider": "anthropic", "key": "test-key-not-real" }))?;
    for (args, state) in [
        (json!({ "docId": t.first, "from": pos(0, 0), "to": pos(0, 2), "prompt": "더 공손하게" }), "ready"),
        (json!({ "docId": t.first, "from": pos(0, 0), "prompt": "더 공손하게 고쳐 줘" }), "ready"),
        (json!({ "docId": t.first, "from": pos(0, 0), "prompt": "순회를 여행으로 바꿔 줘", "typing": true }), "ready"),
        (json!({ "docId": t.first, "prompt": "문서에 없는 낱말을 바꿔 줘" }), "miss"),
    ] {
        let r = call(&t.core, "ai_prepare", args)?;
        if r["state"] != state {
            return Err(format!("ai_prepare의 답이 {state}가 아님: {}", r["state"]));
        }
        if state == "ready" {
            t.prep = r["prepId"].as_str().unwrap_or_default().to_string();
        }
    }
    call(&t.core, "secret_delete", json!({ "provider": "anthropic" })).map(drop)
}

fn ai_no_key(t: &mut Tour) -> Result<(), String> {
    match dispatch(&t.core, "ai_suggest", json!({ "docId": t.first, "prepId": t.prep })) {
        Err(e) if e.code == ErrorCode::AiNoKey => Ok(()),
        Err(e) => Err(format!("ai_suggest가 AI_NO_KEY가 아닌 오류를 줌: {:?}", e.code)),
        Ok(_) => Err("ai_suggest가 키 없이 성공함".into()),
    }
}

/// 공문 정리도 키를 넣고 문서 전체를 짜는 데까지는 네트워크가 필요 없다. 키를 지우면 보내지 않는다.
fn brief_no_key(t: &mut Tour) -> Result<(), String> {
    call(&t.core, "secret_set", json!({ "provider": "anthropic", "key": "test-key-not-real" }))?;
    let r = call(&t.core, "ai_prepare", json!({ "docId": t.first, "purpose": "brief" }))?;
    call(&t.core, "secret_delete", json!({ "provider": "anthropic" }))?;
    if r["state"] != "ready" {
        return Err(format!("ai_prepare(공문)의 답이 ready가 아님: {}", r["state"]));
    }
    match dispatch(&t.core, "ai_brief", json!({ "docId": t.first, "prepId": r["prepId"] })) {
        Err(e) if e.code == ErrorCode::AiNoKey => Ok(()),
        Err(e) => Err(format!("ai_brief가 AI_NO_KEY가 아닌 오류를 줌: {:?}", e.code)),
        Ok(_) => Err("ai_brief가 키 없이 성공함".into()),
    }
}

/// 양식의 빈칸 읽기와 규칙으로 채우기는 네트워크도 키도 필요 없다. 키가 없으면 AI에 보낼 것은 짜지도 않는다.
fn form_no_key(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "form_read", json!({ "docId": t.first, "text": "성명: 홍길동" }))?;
    if !r["blanks"].is_array() {
        return Err(format!("form_read의 답에 blanks가 없음: {r}"));
    }
    match dispatch(&t.core, "ai_prepare", json!({ "docId": t.first, "purpose": "fill", "prompt": "성명은 홍길동" })) {
        Err(e) if e.code == ErrorCode::AiNoKey => Ok(()),
        Err(e) => Err(format!("ai_prepare(양식)가 AI_NO_KEY가 아닌 오류를 줌: {:?}", e.code)),
        Ok(_) => Err("ai_prepare(양식)가 키 없이 성공함".into()),
    }
}

fn secret_status(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "secret_status", json!({ "provider": "anthropic" }))?;
    if r["saved"] != false || r["available"] != true {
        return Err(format!("secret_status가 {{saved:false, available:true}}가 아님: {r}"));
    }
    Ok(())
}

fn secret_test_no_key(t: &mut Tour) -> Result<(), String> {
    match dispatch(&t.core, "secret_test", json!({ "provider": "anthropic" })) {
        Err(e) if e.code == ErrorCode::AiNoKey => Ok(()),
        Err(e) => Err(format!("secret_test가 AI_NO_KEY가 아닌 오류를 줌: {:?}", e.code)),
        Ok(_) => Err("secret_test가 키 없이 답함".into()),
    }
}

fn model_status(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "model_status", Value::Null)?;
    if r["present"] != false || r["downloading"] != false {
        return Err(format!("model_status가 모델 없음·받는 중 아님이 아님: {r}"));
    }
    Ok(())
}

fn rec_cycle(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "rec_start", json!({ "docId": t.first }))?;
    if r["recId"].is_null() {
        return Err(format!("rec_start 답에 recId가 없음: {r}"));
    }
    // 사인파가 조금 쌓이길 기다린다.
    let t0 = Instant::now();
    loop {
        let s = call(&t.core, "rec_status", Value::Null)?;
        if s["recording"] != true {
            return Err(format!("rec_status가 녹음 중이 아님: {s}"));
        }
        if s["ms"].as_u64().unwrap_or(0) > 0 {
            break;
        }
        if t0.elapsed() > Duration::from_secs(10) {
            return Err("rec_status의 ms가 늘지 않음".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let info = call(&t.core, "rec_stop", Value::Null)?;
    if info["ms"].as_u64().unwrap_or(0) == 0 {
        return Err(format!("rec_stop의 ms가 0: {info}"));
    }
    let s = call(&t.core, "rec_status", Value::Null)?;
    if s["recording"] != false {
        return Err(format!("rec_stop 뒤에도 녹음 중: {s}"));
    }
    Ok(())
}

fn rec_list(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "rec_list", json!({ "docId": t.first }))?;
    if r.as_array().map(Vec::len) != Some(1) {
        return Err(format!("rec_list가 녹음 하나가 아님: {r}"));
    }
    Ok(())
}

/// 방금 멈춘 녹음에서 소리 조각을 읽는다(H1): 있는 자리는 담겨 오고, 끝을 넘은 자리는 빈 조각이다. 읽기뿐이라 네트워크와 상관없다.
fn rec_audio(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "rec_list", json!({ "docId": t.first }))?;
    let rec_id = r[0]["recId"].as_str().ok_or("rec_list 답에 recId가 없음")?.to_string();
    let total = r[0]["ms"].as_u64().unwrap_or(0);
    let head = call(&t.core, "rec_audio", json!({ "recId": rec_id, "fromMs": 0, "ms": 500 }))?;
    let ms = head["ms"].as_u64().unwrap_or(0);
    if ms == 0 || ms > 500 || head["wav"].as_str().is_none_or(str::is_empty) || head["totalMs"].as_u64().unwrap_or(0) == 0 {
        return Err(format!("rec_audio가 앞쪽 조각을 주지 않음: ms {ms}, totalMs {}", head["totalMs"]));
    }
    let past = call(&t.core, "rec_audio", json!({ "recId": rec_id, "fromMs": total + 10_000, "ms": 500 }))?;
    if past["ms"] != 0 {
        return Err(format!("rec_audio가 끝을 넘은 자리에서 빈 조각이 아님: {}", past["ms"]));
    }
    Ok(())
}

/// 방금 멈춘 녹음에 받아 적은 글을 한 줄 놓고 요약을 부른다: 보낼 것이 있어도 키가 없으면 소켓을 만들기 전에 멈춘다.
fn summary_no_key(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "rec_list", json!({ "docId": t.first }))?;
    let rec_id = r[0]["recId"].as_str().ok_or("rec_list 답에 recId가 없음")?.to_string();
    let file = t.core.config().data_dir.join("recordings").join(&rec_id).join("transcript.json");
    let transcript = json!({ "version": 1, "lines": [{ "startMs": 0, "endMs": 5000, "text": "순회에서 쓰는 글" }] });
    std::fs::write(&file, transcript.to_string()).map_err(|_| "transcript.json을 쓰지 못함".to_string())?;
    match dispatch(&t.core, "ai_summarize", json!({ "recId": rec_id })) {
        Err(e) if e.code == ErrorCode::AiNoKey => Ok(()),
        Err(e) => Err(format!("ai_summarize가 AI_NO_KEY가 아닌 오류를 줌: {:?}", e.code)),
        Ok(_) => Err("ai_summarize가 키 없이 성공함".into()),
    }
}

fn wipe_plan(t: &mut Tour) -> Result<(), String> {
    let r = call(&t.core, "wipe_plan", Value::Null)?;
    if r["items"].as_array().is_none_or(|a| a.is_empty()) {
        return Err(format!("wipe_plan에 항목이 없음: {r}"));
    }
    // 미리 보기만: 방금 만든 녹음이 목록에 잡혀야 한다(지우지 않는다).
    let again = call(&t.core, "rec_list", json!({ "docId": t.first }))?;
    if again.as_array().map(Vec::len) != Some(1) {
        return Err("wipe_plan 뒤 녹음이 사라짐".into());
    }
    Ok(())
}

/// 문서 하나: 픽스처 폴더에 있으면 복사, 없으면 만들어 쓴다.
fn stage(src_dir: &Path, work: &Path, src_name: &str, dst_name: &str, make: impl FnOnce() -> Vec<u8>) -> std::io::Result<()> {
    let src = src_dir.join(src_name);
    let bytes = if src.is_file() { std::fs::read(&src)? } else { make() };
    std::fs::write(work.join(dst_name), bytes)
}

fn main() -> ExitCode {
    let Some(arg) = std::env::args_os().nth(1) else {
        eprintln!("사용법: no_net_tour <fixture_dir>");
        return ExitCode::from(2);
    };
    let src_dir = PathBuf::from(arg);
    let base = std::env::temp_dir().join(format!("bitgeul-no-net-tour-{}", std::process::id()));
    let (fix, data) = (base.join("fix"), base.join("data"));
    let setup = (|| -> std::io::Result<()> {
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&fix)?;
        std::fs::create_dir_all(&data)?;
        stage(&src_dir, &fix, "four-pages.hwpx", "tour.hwpx", || testkit::hwpx_fixture(2))?;
        stage(&src_dir, &fix, "md-sample.md", "tour.md", testkit::md_sample)?;
        stage(&src_dir, &fix, "odt-sample.odt", "tour.odt", testkit::odt_sample)?;
        Ok(())
    })();
    if let Err(e) = setup {
        eprintln!("준비 실패: {e}");
        return ExitCode::from(2);
    }
    bitgeul_core::env::scrub_rhwp_env();

    // 임시 폴더 규칙은 비워 둔다(시험 폴더가 임시 폴더 안이라 "그 자리에 저장 안 함"이 되지 않게).
    // 비밀 값 저장소는 기본 `MemoryStore`, AI 제공자는 비움(진짜 `ClaudeProvider`), 녹음기는 사인파, 전사기는 기본(모델 없음).
    let mut cfg = CoreConfig::new(data);
    cfg.fixture_root = Some(fix);
    cfg.recorder = std::sync::Arc::new(bitgeul_core::rec::Recorder::new(bitgeul_core::rec::SineSource::opener(48_000, 1)));
    let mut tour = Tour { core: Core::with_config(cfg), ids: Vec::new(), first: String::new(), prep: String::new() };

    let list = steps();
    let mut done = 0usize;
    let mut failed = false;
    for (name, step) in &list {
        match step(&mut tour) {
            Ok(()) => {
                done += 1;
                println!("[단계 {done}] {name}: 통과");
            }
            Err(why) => {
                eprintln!("[실패] {name}: {why}");
                failed = true;
                break;
            }
        }
    }
    let _ = tour.core.docs.close_all(Duration::from_secs(5));
    drop(tour);
    let _ = std::fs::remove_dir_all(&base);
    println!("순회 끝: {done}단계");
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
