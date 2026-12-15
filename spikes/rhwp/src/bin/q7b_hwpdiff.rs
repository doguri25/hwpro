//! 질문 7 보조: 두 HWP 파일의 BodyText 를 레코드 단위로 비교해, 어느 문단의 어떤 레코드가 달라졌는지 보인다.
//! 사용: cargo run --release --bin q7b_hwpdiff -- <a.hwp> <b.hwp>
use rhwp_spike::*;
use std::collections::BTreeMap;

fn main() {
    let a = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let b = std::fs::read(std::env::args().nth(2).unwrap()).unwrap();
    let sa = cfb_streams(&a);
    let sb = cfb_streams(&b);
    let (ca, cb) = (hwp_compressed(&sa), hwp_compressed(&sb));
    for (name, va) in sa.iter().filter(|(n, _)| n.starts_with("/BodyText/") || n.as_str() == "/DocInfo") {
        let Some(vb) = sb.get(name) else { continue };
        let ra = records(&if ca { inflate(va).unwrap() } else { va.clone() });
        let rb = records(&if cb { inflate(vb).unwrap() } else { vb.clone() });
        // 레코드마다 소속 최상위 문단 번호
        let owner = |r: &[(u16, u16, Vec<u8>)]| {
            let mut p = -1i64;
            r.iter().map(|(t, l, _)| { if *t == 66 && *l == 0 { p += 1; } p }).collect::<Vec<_>>()
        };
        let oa = owner(&ra);
        let mut by_para: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for (i, (x, y)) in ra.iter().zip(rb.iter()).enumerate() {
            if x != y {
                let first = x.2.iter().zip(y.2.iter()).position(|(p, q)| p != q).unwrap_or(x.2.len().min(y.2.len()));
                by_para.entry(oa[i]).or_default().push(format!("tag{} lv{} len{}→{} @{}", x.0, x.1, x.2.len(), y.2.len(), first));
            }
        }
        println!("{name}: 레코드 {}→{}, 다른 레코드가 있는 최상위 문단 {}개", ra.len(), rb.len(), by_para.len());
        for (p, v) in by_para.iter().take(8) {
            println!("  문단 {p}: {}", v.iter().take(4).cloned().collect::<Vec<_>>().join(", "));
        }
        // 첫 차이 PARA_TEXT 하나를 글자로 보이기
        if let Some((x, y)) = ra.iter().zip(rb.iter()).find(|(x, y)| x != y && x.0 == 67) {
            let dec = |p: &[u8]| String::from_utf16_lossy(&p.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
                .chars().map(|c| if (c as u32) < 32 { '·' } else { c }).take(60).collect::<String>();
            println!("  예) PARA_TEXT A: {:?}\n            B: {:?}", dec(&x.2), dec(&y.2));
        }
    }
}
