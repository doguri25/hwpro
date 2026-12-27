//! 값은 가운데/가장 큰 것이다. 큰 문서에서 보낼 것을 짜는 데(`ai_prepare`) 드는 시간과, 그 바로 뒤에 친 글자 하나가 기다리는 시간. 재기만 하고 문턱은 없다.
//! `BITGEUL_AI_DOCS=<한 줄에 경로 하나인 파일> cargo test -p bitgeul-core --all-features --test ai_speed -- --ignored --nocapture`
//! 이름과 글은 찍지 않는다.
#![cfg(feature = "testkit")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use bitgeul_core::ai::fake::FakeProvider;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::protocol::{DocStatus, TextPos};
use bitgeul_core::secret::MemoryStore;
use serde_json::{json, Value};

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// 가운데 값과 가장 큰 값.
fn mid_max(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[v.len() - 1])
}

#[test]
#[ignore = "표본 문서로 재기: BITGEUL_AI_DOCS"]
fn prepare_time_on_big_documents() {
    let list = std::env::var("BITGEUL_AI_DOCS").expect("BITGEUL_AI_DOCS");
    for (k, path) in std::fs::read_to_string(list).unwrap().lines().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = CoreConfig::new(dir.path().join("data"));
        cfg.secret = Arc::new(MemoryStore::new());
        cfg.ai = Some(Arc::new(FakeProvider::append_to_selection("")));
        cfg.temp_roots = Vec::new();
        let core = Arc::new(Core::with_config(cfg));
        let kind = path.rsplit('.').next().unwrap().to_owned();
        let bytes = std::fs::read(path).unwrap();
        let id = core.docs.open_bytes(&format!("표본.{kind}"), bytes).doc_id;
        let call = |name: &str, args: Value| dispatch(&core, name, args).map_err(|e| e.code);
        let settled = core.docs.wait_settled(&id, Duration::from_secs(300)).map(|s| s.status);
        let Ok(DocStatus::Ready { page_count, .. }) = settled else {
            println!("{k} {kind}: 열지 못함");
            continue;
        };
        let at = TextPos { section: 0, para: 0, offset: 0, cell: Vec::new() };
        let type_one = |n: usize| {
            let t = Instant::now();
            let r = call("doc_edit", json!({ "docId": id, "cmds": [{ "kind": "InsertText", "at": at, "text": "가" }] }));
            if n == 0 {
                if let Err(code) = r {
                    println!("  글자 치기 {code:?}");
                }
            }
            ms(t.elapsed())
        };
        println!("{k} {kind}: {page_count}쪽");
        type_one(0);
        for (what, prompt) in [
            ("커서 문단", "더 공손하게 고쳐 줘"),
            ("있는 말", "기간을 바꿔 줘"),
            ("없는 말", "꿹뷁을 바꿔 줘"),
            ("모든 날짜", "모든 날짜를 12월 23일로 바꿔 줘"),
            ("문서 전체", "문서 전체를 공손하게 고쳐 줘"),
        ] {
            let ask = || json!({ "docId": id, "from": at, "prompt": prompt, "typing": true });
            let mut code = String::new();
            let own = (0..7)
                .map(|_| {
                    let t = Instant::now();
                    code = match call("ai_prepare", ask()) {
                        Ok(v) => match v["parts"].as_array() {
                            Some(parts) => format!("{}문단", parts.len()),
                            None => format!("{}", v["why"]),
                        },
                        Err(e) => format!("{e:?}"),
                    };
                    ms(t.elapsed())
                })
                .collect();
            // 글자를 친 바로 뒤에 짜기: 쪽을 다시 나눈 것까지 든다.
            let fresh = (0..7)
                .map(|n| {
                    type_one(n + 1);
                    let t = Instant::now();
                    let _ = call("ai_prepare", ask());
                    ms(t.elapsed())
                })
                .collect();
            // 짜기 바로 뒤에 친 글자는 같은 문서의 줄에서 기다린다. 견줄 것(문서에 묻지 않는 명령 뒤의 글자)과 번갈아 잰다:
            // 자동 저장과 다른 일이 함께 돌아 때마다 다르다.
            let letter = |name: &'static str, args: Value, n: usize| {
                std::thread::scope(|s| {
                    s.spawn(move || call(name, args));
                    std::thread::sleep(Duration::from_micros(500));
                    type_one(n + 1)
                })
            };
            let (behind, alone): (Vec<f64>, Vec<f64>) =
                (0..15).map(|n| (letter("ai_prepare", ask(), n), letter("ai_cancel", json!({}), n))).unzip();
            let ((a, b), (e, f), (c, d), (g, h)) = (mid_max(own), mid_max(fresh), mid_max(behind), mid_max(alone));
            println!("  {what}({code}): 짜기 {a:.1}/{b:.1}ms, 고친 바로 뒤 짜기 {e:.1}/{f:.1}ms, 뒤의 글자 {c:.1}/{d:.1}ms (견줌 {g:.1}/{h:.1}ms)");
        }
    }
}
