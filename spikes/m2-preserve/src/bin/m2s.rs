//! 스트림 이름과 크기만 보인다. 사용: m2s <파일...>
fn main() {
    for p in std::env::args().skip(1) {
        let b = std::fs::read(&p).unwrap();
        let s = m2_spike::preserve::cfb_streams(&b).unwrap();
        println!("{}", s.iter().map(|(n, v)| format!("{n}({})", v.len())).collect::<Vec<_>>().join(" "));
    }
}
