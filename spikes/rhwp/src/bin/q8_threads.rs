//! 질문 8: Send/Sync, 여러 문서 동시 열기, 문서당 RSS 증가량.
//! 사용: cargo run --release --bin q8_threads -- <파일> [개수]
use rhwp::DocumentCore;
use rhwp_spike::rss_kib;

// 자동 트레이트 판별 (특수화 없이 쓰는 고전 기법: 고유 메서드가 트레이트 메서드보다 우선)
struct Probe<T>(std::marker::PhantomData<T>);
trait NotSend { fn is_send(&self) -> bool { false } }
impl<T> NotSend for Probe<T> {}
impl<T: Send> Probe<T> { fn is_send(&self) -> bool { true } }
struct ProbeS<T>(std::marker::PhantomData<T>);
trait NotSync { fn is_sync(&self) -> bool { false } }
impl<T> NotSync for ProbeS<T> {}
impl<T: Sync> ProbeS<T> { fn is_sync(&self) -> bool { true } }

macro_rules! report {
    ($t:ty) => {
        println!(
            "{:<45} Send={} Sync={}",
            stringify!($t),
            Probe::<$t>(Default::default()).is_send(),
            ProbeS::<$t>(Default::default()).is_sync()
        );
    };
}

fn main() {
    report!(rhwp::DocumentCore);
    report!(rhwp::model::document::Document);
    report!(rhwp::paint::PageLayerTree);
    report!(rhwp::native_host::NativeDocumentSession);
    report!(rhwp::native_host::editor::NativeEditor);
    report!(rhwp::native_host::runtime::NativeRuntime);

    let path = std::env::args().nth(1).expect("file");
    let n: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(5);
    let bytes = std::fs::read(&path).unwrap();
    let base = rss_kib();
    let mut docs = Vec::new();
    for i in 0..n {
        let d = DocumentCore::from_bytes(&bytes).unwrap();
        // 모든 쪽을 한 번 그려 캐시까지 채운 상태도 잰다
        let before = rss_kib();
        for p in 0..d.page_count() {
            let _ = d.render_page_svg_native(p);
        }
        let after = rss_kib();
        println!("문서 {i}: 연 뒤 RSS {} KiB(+{}), 전 쪽 SVG 뒤 +{} KiB", before, before - base, after - before);
        docs.push(d);
    }
    println!("파일 {}B × {n}개: RSS 증가 합계 {} KiB, 문서당 약 {} KiB", bytes.len(), rss_kib() - base, (rss_kib() - base) / n as u64);

    // 문서를 다른 스레드로 옮겨 쓰기 (Send 이면 컴파일된다)
    let t = std::time::Instant::now();
    let handles: Vec<_> = docs
        .into_iter()
        .map(|d| std::thread::spawn(move || (0..d.page_count()).map(|p| d.render_page_svg_native(p).map(|s| s.len()).unwrap_or(0)).sum::<usize>()))
        .collect();
    let total: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
    println!("스레드 {n}개에서 각자 문서 전 쪽 SVG: {:.1}ms, 총 {}B", t.elapsed().as_secs_f64() * 1e3, total);
}
