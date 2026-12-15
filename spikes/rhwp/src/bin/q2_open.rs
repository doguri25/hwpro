//! 질문 2·3: 표본 전체를 바이트로 열고 쪽 수·첫 쪽 크기·여는 시간을 잰다. 실패 종류를 모은다.
//! 사용: cargo run --release --bin q2_open -- <표본 디렉터리> [최대개수]
use rhwp::DocumentCore;
use rhwp_spike::collect;
use std::collections::BTreeMap;
use std::time::Instant;

fn main() {
    let dir = std::env::args().nth(1).expect("dir");
    let max: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let mut files = Vec::new();
    collect(std::path::Path::new(&dir), &mut files);
    files.sort();
    files.truncate(max);
    let mut ok = BTreeMap::<String, u32>::new();
    let mut fail = BTreeMap::<String, u32>::new();
    let mut panics = 0u32;
    let mut fail_kinds = BTreeMap::<String, u32>::new();
    let mut total_ms = 0f64;
    std::panic::set_hook(Box::new(|_| {}));
    for f in &files {
        let ext = f.extension().unwrap().to_string_lossy().to_lowercase();
        let bytes = std::fs::read(f).unwrap();
        let t = Instant::now();
        let r = std::panic::catch_unwind(|| DocumentCore::from_bytes(&bytes).map(|d| d.page_count()));
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total_ms += ms;
        match r {
            Ok(Ok(pages)) => {
                *ok.entry(ext.clone()).or_default() += 1;
                println!("OK   {ext:4} {:>8}B {pages:>4}p {ms:>8.1}ms {}", bytes.len(), f.display());
            }
            Ok(Err(e)) => {
                *fail.entry(ext.clone()).or_default() += 1;
                let k = format!("{e}");
                let k: String = k.chars().take(70).collect();
                *fail_kinds.entry(k.clone()).or_default() += 1;
                println!("FAIL {ext:4} {:>8}B {k} {}", bytes.len(), f.display());
            }
            Err(_) => {
                panics += 1;
                *fail.entry(ext.clone()).or_default() += 1;
                println!("PANIC {ext:4} {}", f.display());
            }
        }
    }
    println!("\n== 요약: 파일 {} / 성공 {:?} / 실패 {:?} / panic {panics} / 총 {:.1}s", files.len(), ok, fail, total_ms / 1000.0);
    for (k, n) in fail_kinds {
        println!("  {n:4} × {k}");
    }
}
