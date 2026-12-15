//! 질문 7: 고치지 않고 저장했을 때와 문단 하나를 고쳐 저장했을 때, 원본 대비 무엇이 바뀌는지.
//! 사용: cargo run --release --bin q7_save -- <파일.hwp|파일.hwpx>
use rhwp::DocumentCore;
use rhwp_spike::*;
use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let bytes = std::fs::read(&path).unwrap();
    let is_hwpx = path.to_lowercase().ends_with(".hwpx");
    let doc = DocumentCore::from_bytes(&bytes).expect("open");
    let pages0 = doc.page_count();
    println!("원본 {}B, {}쪽, 형식 {}", bytes.len(), pages0, if is_hwpx { "hwpx" } else { "hwp" });

    // 1) 고치지 않고 같은 형식으로 저장
    let same = if is_hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("export");
    println!("\n[무편집 저장] {}B, 바이트 동일: {}", same.len(), same == bytes);
    compare(&bytes, &same, is_hwpx);

    // 다른 형식으로도 저장되는지 (변환)
    let other = if is_hwpx { doc.export_hwp_native() } else { doc.export_hwpx_native() };
    match &other {
        Ok(o) => {
            let re = DocumentCore::from_bytes(o).map(|d| d.page_count());
            println!("\n[형식 변환 저장] {}B, 다시 열기 쪽수 {:?} (원본 {pages0})", o.len(), re.as_ref().map_err(|e| e.to_string()));
        }
        Err(e) => println!("\n[형식 변환 저장] 실패: {e}"),
    }
    // 손실 보고서
    if is_hwpx {
        if let Ok(r) = doc.export_hwpx_native_with_report() {
            println!("hwpx 손실 보고서: {:?}", format!("{:?}", r.content_loss()).chars().take(300).collect::<String>());
        }
    } else if let Ok(r) = doc.export_hwp_with_adapter_snapshot_with_report() {
        println!("hwp 손실 보고서: {:?}", format!("{:?}", r.content_loss()).chars().take(300).collect::<String>());
    }

    // 2) 본문 문단 하나(가운데쯤, 글자가 있는 것)를 고쳐 저장
    let mut doc = DocumentCore::from_bytes(&bytes).unwrap();
    let paras = &doc.document().sections[0].paragraphs;
    let cand: Vec<usize> = (0..paras.len()).filter(|&i| paras[i].text.chars().count() > 5 && paras[i].controls.is_empty()).collect();
    let Some(&pi) = cand.get(cand.len() / 2) else {
        println!("고칠 문단 없음");
        return;
    };
    println!("\n[편집] 구역0 문단{pi} (전체 {}개) 앞: {:?}", paras.len(), paras[pi].text.chars().take(30).collect::<String>());
    let t = std::time::Instant::now();
    let r = doc.insert_text_native(0, pi, 2, "가나다");
    println!("insert_text_native: {:.1}ms → {}", t.elapsed().as_secs_f64() * 1e3, r.map(|s| s.chars().take(200).collect::<String>()).unwrap_or_else(|e| e.to_string()));
    let edited = if is_hwpx { doc.export_hwpx_native() } else { doc.export_hwp_native() }.expect("export");
    let re = DocumentCore::from_bytes(&edited).expect("reopen");
    println!(
        "편집 후 저장 {}B, 다시 열기 {}쪽 (원본 {pages0}), 문단 텍스트: {:?}",
        edited.len(),
        re.page_count(),
        re.document().sections[0].paragraphs[pi].text.chars().take(30).collect::<String>()
    );
    println!("-- 원본 대비");
    compare(&bytes, &edited, is_hwpx);
    println!("-- 무편집 저장본 대비");
    compare(&same, &edited, is_hwpx);
    let out = std::path::Path::new("out");
    std::fs::create_dir_all(out).unwrap();
    let stem = std::path::Path::new(&path).file_stem().unwrap().to_string_lossy().to_string();
    let ext = if is_hwpx { "hwpx" } else { "hwp" };
    std::fs::write(out.join(format!("{stem}_resave.{ext}")), &same).unwrap();
    std::fs::write(out.join(format!("{stem}_edited.{ext}")), &edited).unwrap();
}

fn compare(a: &[u8], b: &[u8], is_hwpx: bool) {
    if is_hwpx {
        let ea = zip_entries(a);
        let eb = zip_entries(b);
        let mb: BTreeMap<_, _> = eb.iter().map(|e| (e.0.clone(), e)).collect();
        let ma: BTreeMap<_, _> = ea.iter().map(|e| (e.0.clone(), e)).collect();
        println!("  zip 항목 순서 같음: {}", ea.iter().map(|e| &e.0).eq(eb.iter().map(|e| &e.0)));
        for (n, m, cs, crc, v) in &ea {
            match mb.get(n) {
                None => println!("  - {n}: 사라짐"),
                Some((_, m2, cs2, crc2, v2)) => {
                    let st = if crc == crc2 && v == v2 { "같음" } else { "다름" };
                    let extra = if n.ends_with(".xml") && v != v2 { xml_diff(v, v2) } else { String::new() };
                    println!("  {st} {n}: {m}/{cs} → {m2}/{cs2} 풀린 {}→{}B {extra}", v.len(), v2.len());
                }
            }
        }
        for (n, ..) in &eb {
            if !ma.contains_key(n) {
                println!("  + {n}: 새로 생김");
            }
        }
    } else {
        let sa = cfb_streams(a);
        let sb = cfb_streams(b);
        let ca = hwp_compressed(&sa);
        let cb = hwp_compressed(&sb);
        println!("  압축: {ca} → {cb}");
        for (n, v) in &sa {
            match sb.get(n) {
                None => println!("  - {n}: 사라짐"),
                Some(v2) => {
                    if v == v2 {
                        println!("  같음 {n} ({}B)", v.len());
                        continue;
                    }
                    let is_rec = n.starts_with("/BodyText/") || n == "/DocInfo";
                    if is_rec {
                        let ra = if ca { inflate(v).unwrap_or_default() } else { v.clone() };
                        let rb = if cb { inflate(v2).unwrap_or_default() } else { v2.clone() };
                        let reca = records(&ra);
                        let recb = records(&rb);
                        let same_rec = reca.iter().zip(recb.iter()).filter(|(x, y)| x == y).count();
                        let mut s = format!(
                            "  다름 {n}: 원시 {}→{}B, 풀린 {}→{}B 동일:{}; 레코드 {}→{} 앞에서부터 같은 위치 동일 {}",
                            v.len(), v2.len(), ra.len(), rb.len(), ra == rb, reca.len(), recb.len(), same_rec
                        );
                        if n.starts_with("/BodyText/") {
                            let pa = paragraphs(&reca);
                            let pb = paragraphs(&recb);
                            let set_b: std::collections::HashSet<&Vec<u8>> = pb.iter().collect();
                            let kept = pa.iter().filter(|p| set_b.contains(p)).count();
                            let pos_same = pa.iter().zip(pb.iter()).filter(|(x, y)| x == y).count();
                            s += &format!("; 최상위 문단 {}→{}, 바이트가 같은 문단 {} (같은 위치 {})", pa.len(), pb.len(), kept, pos_same);
                            // 다른 레코드의 태그 분포
                            let mut tags = BTreeMap::<u16, u32>::new();
                            for (x, y) in reca.iter().zip(recb.iter()) {
                                if x != y {
                                    *tags.entry(x.0).or_default() += 1;
                                }
                            }
                            s += &format!("; 다른 레코드 태그별 {:?}", tags);
                        } else {
                            let mut tags = BTreeMap::<u16, u32>::new();
                            for (x, y) in reca.iter().zip(recb.iter()) {
                                if x != y {
                                    *tags.entry(x.0).or_default() += 1;
                                }
                            }
                            s += &format!("; 다른 레코드 태그별 {:?}", tags);
                        }
                        println!("{s}");
                    } else {
                        println!("  다름 {n}: {}→{}B", v.len(), v2.len());
                    }
                }
            }
        }
        for n in sb.keys() {
            if !sa.contains_key(n) {
                println!("  + {n}: 새로 생김");
            }
        }
    }
}

/// XML 을 문단(<hp:p ...>...</hp:p>) 수준으로 대충 나눠 같은 조각 수를 센다.
fn xml_diff(a: &[u8], b: &[u8]) -> String {
    let sa = String::from_utf8_lossy(a);
    let sb = String::from_utf8_lossy(b);
    let split = |s: &str| -> Vec<String> { s.split("<hp:p ").map(|x| x.to_string()).collect() };
    let pa = split(&sa);
    let pb = split(&sb);
    let set_b: std::collections::HashSet<&String> = pb.iter().collect();
    let kept = pa.iter().filter(|p| set_b.contains(p)).count();
    // 첫 차이 위치
    let first = sa.bytes().zip(sb.bytes()).position(|(x, y)| x != y).unwrap_or(sa.len().min(sb.len()));
    let cut = |s: &str| {
        let mut k = first.saturating_sub(40).min(s.len());
        while !s.is_char_boundary(k) {
            k -= 1;
        }
        s[k..].chars().take(90).collect::<String>()
    };
    let ctx_a = cut(&sa);
    let ctx_b = cut(&sb);
    format!(
        "| <hp:p 조각 {}→{} 그대로 {} | 첫 차이 @{first}\n      A: {:?}\n      B: {:?}",
        pa.len(), pb.len(), kept, ctx_a, ctx_b
    )
}
