//! 질문 D(얕게): HWPX 세 벌 비교를 section*.xml 의 최상위 <hp:p> 단위로.
//! 사용: m2d <파일.hwpx> <결과.json> [ins|split|bold]
//! 원본 zip 항목은 raw 그대로 복사하고, 고친 section 만 O의 XML 위에 R1의 바뀐 <hp:p>를 끼워 다시 압축한다.
use m2_spike::preserve::align;
use rhwp::DocumentCore;
use serde_json::json;
use std::io::{Cursor, Read, Write};

/// 최상위 <hp:p> 요소의 (시작, 끝) 바이트 범위. 깊이를 세어 표 안 문단은 건너뛴다.
fn top_paras(x: &str) -> Vec<(usize, usize)> {
    let b = x.as_bytes();
    let mut out = vec![];
    let mut depth = 0i32;
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            let rest = &x[i..];
            let open = rest.starts_with("<hp:p ") || rest.starts_with("<hp:p>");
            let close = rest.starts_with("</hp:p>");
            if open {
                // 자기 닫힘 <hp:p .../> 처리
                let end = rest.find('>').unwrap();
                let selfclose = rest[..end].ends_with('/');
                if depth == 0 {
                    start = i;
                }
                if selfclose {
                    if depth == 0 {
                        out.push((start, i + end + 1));
                    }
                } else {
                    depth += 1;
                }
                i += end + 1;
                continue;
            } else if close {
                depth -= 1;
                if depth == 0 {
                    out.push((start, i + 7));
                }
                i += 7;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn entries(b: &[u8]) -> Vec<(String, zip::CompressionMethod, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut v = vec![];
            f.read_to_end(&mut v).unwrap();
            (f.name().map(|c| c.to_string()).unwrap_or_default(), f.compression(), v)
        })
        .collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (path, outp) = (&a[1], &a[2]);
    let op = a.get(3).map(|s| s.as_str()).unwrap_or("ins");
    let bytes = std::fs::read(path).unwrap();
    let mut r = serde_json::Map::new();
    let mut core = match DocumentCore::from_bytes(&bytes) {
        Ok(c) => c,
        Err(e) => {
            std::fs::write(outp, json!({"error": e.to_string()}).to_string()).unwrap();
            return;
        }
    };
    r.insert("pages".into(), json!(core.page_count()));
    let r0 = core.export_hwpx_native().unwrap();
    let mut cands = vec![];
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push((s, p, n / 2));
            }
        }
    }
    let Some(&(s, p, off)) = cands.get(cands.len() / 2) else {
        std::fs::write(outp, json!({"skip": "대상 없음"}).to_string()).unwrap();
        return;
    };
    let er = match op {
        "ins" => core.insert_text_native(s, p, off, "가"),
        "split" => core.split_paragraph_native(s, p, off, None),
        _ => core.apply_char_format_native(s, p, 0, 3, r#"{"bold":true}"#),
    };
    r.insert("edit".into(), json!(er.is_ok()));
    let pages_edit = core.page_count();
    let r1 = core.export_hwpx_native().unwrap();
    let eo = entries(&bytes);
    let e0 = entries(&r0);
    let e1 = entries(&r1);
    let get = |e: &Vec<(String, zip::CompressionMethod, Vec<u8>)>, n: &str| e.iter().find(|x| x.0 == n).map(|x| x.2.clone());
    r.insert("header_r1_eq_r0".into(), json!(get(&e1, "Contents/header.xml") == get(&e0, "Contents/header.xml")));
    let only_r1: Vec<&String> = e1.iter().map(|x| &x.0).filter(|n| !eo.iter().any(|o| &o.0 == *n)).collect();
    r.insert("r1_only_entries".into(), json!(only_r1));
    // 구역별 세 벌 비교
    let mut replaced = std::collections::BTreeMap::new();
    let mut fail = None;
    for (name, _, ov) in eo.iter().filter(|x| x.0.starts_with("Contents/section") && x.0.ends_with(".xml")) {
        let (Some(v0), Some(v1)) = (get(&e0, name), get(&e1, name)) else { continue };
        if v0 == v1 {
            continue;
        }
        let (xo, x0, x1) = (String::from_utf8_lossy(ov).to_string(), String::from_utf8_lossy(&v0).to_string(), String::from_utf8_lossy(&v1).to_string());
        let (po, p0, p1) = (top_paras(&xo), top_paras(&x0), top_paras(&x1));
        r.insert(format!("{name}_counts"), json!([po.len(), p0.len(), p1.len()]));
        if po.len() != p0.len() {
            fail = Some(format!("{name}: O/R0 최상위 문단 수 다름"));
            continue;
        }
        let s0: Vec<&str> = p0.iter().map(|(a, b)| &x0[*a..*b]).collect();
        let s1: Vec<&str> = p1.iter().map(|(a, b)| &x1[*a..*b]).collect();
        let al = align(&s0, &s1, 50_000_000).unwrap();
        // O의 첫 문단 앞과 마지막 문단 뒤는 그대로, 문단 사이 구분(공백 등)은 O 첫 구분을 쓴다
        let mut out = String::new();
        out.push_str(&xo[..po[0].0]);
        let mut new_units = 0;
        for (k, m) in al.iter().enumerate() {
            match m {
                Some(j) => out.push_str(&xo[po[*j].0..po[*j].1]),
                None => {
                    new_units += 1;
                    out.push_str(s1[k]);
                }
            }
        }
        out.push_str(&xo[po.last().unwrap().1..]);
        r.insert(format!("{name}_new_units"), json!(new_units));
        replaced.insert(name.clone(), out.into_bytes());
    }
    if let Some(f) = fail {
        r.insert("fail".into(), json!(f));
    }
    // zip 다시 쓰기: O의 항목을 순서대로 raw 복사, 고친 구역만 Deflated로
    let mut zr = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zr.len() {
        let f = zr.by_index_raw(i).unwrap();
        let name = f.name().map(|c| c.to_string()).unwrap_or_default();
        if let Some(data) = replaced.get(&name) {
            let method = f.compression();
            drop(f);
            let opt = zip::write::SimpleFileOptions::default().compression_method(method);
            zw.start_file(&name, opt).unwrap();
            zw.write_all(data).unwrap();
        } else {
            zw.raw_copy_file(f).unwrap();
        }
    }
    let out = zw.finish().unwrap().into_inner();
    let ex = entries(&out);
    r.insert("order_same".into(), json!(ex.iter().map(|x| &x.0).eq(eo.iter().map(|x| &x.0))));
    r.insert("methods_same".into(), json!(ex.iter().map(|x| x.1).eq(eo.iter().map(|x| x.1))));
    match DocumentCore::from_bytes(&out) {
        Ok(d) => {
            let text_ok = d.document().sections.get(s).and_then(|x| x.paragraphs.get(p)).map(|x| x.text.clone())
                == core.document().sections.get(s).and_then(|x| x.paragraphs.get(p)).map(|x| x.text.clone());
            r.insert("reopen_pages".into(), json!([d.page_count(), pages_edit]));
            r.insert("reopen_text_ok".into(), json!(text_ok));
        }
        Err(e) => {
            r.insert("reopen_error".into(), json!(e.to_string()));
        }
    }
    std::fs::write(outp, serde_json::to_string(&r).unwrap()).unwrap();
}
