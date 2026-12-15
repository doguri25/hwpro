//! 고친 문단의 줄 배치 선택지 시험 파일 만들기 + rhwp 다시 열기 확인.
//! 사용: m2e <원본.hwp> <출력 디렉터리 또는 -> [결과.json]
//! 만드는 것(가운데쯤 글 있는 문단 하나에 "가" 넣기 / 그 문단 나누기):
//!   A_ins_rhwp.hwp        rhwp 저장 그대로(R1, /RhwpLineSegTags 포함)
//!   B_ins_keep.hwp        보존 저장(추적+줄 배치 갱신), 고친 문단 줄 배치 = rhwp 계산값
//!   C_ins_noseg.hwp       B에서 고친 문단의 PARA_LINE_SEG를 빼고 줄 수 0
//!   D_ins_nobit31.hwp     B에서 고친 문단 줄 배치의 bit31(rhwp 합성 표지)을 지움
//!   E_split_stale.hwp     문단 나누기, 안 고친 문단은 원본 그대로(뒤 문단 줄 배치 vpos가 옛 값)
//!   F_split_graft.hwp     문단 나누기, 안 고친 문단의 줄 배치만 rhwp 갱신값
use m2_spike::preserve::*;
use rhwp::DocumentCore;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{Cursor, Write};

fn replace_stream(file: &[u8], name: &str, plainb: &[u8]) -> Vec<u8> {
    let so = cfb_streams(file).unwrap();
    let data = if compressed(&so) { deflate(plainb) } else { plainb.to_vec() };
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).unwrap();
    c.create_stream(name).unwrap().write_all(&data).unwrap();
    c.flush().unwrap();
    c.into_inner().into_inner()
}

/// 구역 스트림에서 k번째 문단 단위를 f로 바꾼다.
fn edit_unit(file: &[u8], sec: usize, k: usize, f: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let so = cfb_streams(file).unwrap();
    let name = format!("/BodyText/Section{sec}");
    let b = plain(&so, &name, compressed(&so)).unwrap();
    let recs = parse_recs(&b).unwrap();
    let us: Vec<_> = units(&recs).into_iter().filter(|u| u.2 == TAG_PARA_HEADER).collect();
    let u = us[k];
    let mut out = b[..u.0].to_vec();
    out.extend(f(&b[u.0..u.1]));
    out.extend_from_slice(&b[u.1..]);
    replace_stream(file, &name, &out)
}

fn strip_seg(u: &[u8]) -> Vec<u8> {
    let r = parse_recs(u).unwrap();
    let mut out = vec![];
    for x in &r {
        if x.tag == TAG_PARA_LINE_SEG && x.level == 1 {
            continue;
        }
        if x.tag == TAG_PARA_HEADER && x.end - x.body >= 18 {
            out.extend_from_slice(&u[x.start..x.body + 16]);
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&u[x.body + 18..x.end]);
        } else {
            out.extend_from_slice(&u[x.start..x.end]);
        }
    }
    out
}

fn clear_bit31(u: &[u8]) -> Vec<u8> {
    let r = parse_recs(u).unwrap();
    let mut out = u.to_vec();
    for x in r.iter().filter(|x| x.tag == TAG_PARA_LINE_SEG && x.level == 1) {
        let n = (x.end - x.body) / 36;
        for i in 0..n {
            out[x.body + i * 36 + 35] &= 0x7f;
        }
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let dir = &a[2];
    let so = cfb_streams(&bytes).unwrap();
    let mut core = DocumentCore::from_bytes(&bytes).unwrap();
    let r0p = {
        let doc = core.document_mut();
        let di = doc.doc_info.raw_stream.take();
        let saved: Vec<_> = doc.sections.iter_mut().map(|s| s.raw_stream.take()).collect();
        let r = core.export_hwp_native().unwrap();
        let doc = core.document_mut();
        doc.doc_info.raw_stream = di;
        for (s, raw) in doc.sections.iter_mut().zip(saved) {
            s.raw_stream = raw;
        }
        r
    };
    let s0p = cfb_streams(&r0p).unwrap();
    let mut cands = vec![];
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push((s, p, n / 2));
            }
        }
    }
    let (s, p, off) = cands[cands.len() / 2];
    let n = core.document().sections[s].paragraphs.len();
    let mut res = serde_json::Map::new();
    let mut outs: Vec<(&str, Vec<u8>, u32)> = vec![];
    for op in ["ins", "split"] {
        let mut c = DocumentCore::from_bytes(&bytes).unwrap();
        if op == "ins" {
            c.insert_text_native(s, p, off, "가").unwrap();
        } else {
            c.split_paragraph_native(s, p, off, None).unwrap();
        }
        let pe = c.page_count();
        let r1 = c.export_hwp_native().unwrap();
        let s1 = cfb_streams(&r1).unwrap();
        let gt: Vec<Option<usize>> = if op == "ins" {
            (0..n).map(|k| if k == p { None } else { Some(k) }).collect()
        } else {
            (0..n + 1).map(|k| if k < p { Some(k) } else if k <= p + 1 { None } else { Some(k - 1) }).collect()
        };
        let mut map = BTreeMap::new();
        map.insert(s, gt);
        let inp = Inputs { o: &so, r0p: &s0p, r1: &s1 };
        let keep = preserve_save(&bytes, &inp, &Strategy::Hybrid(&map)).unwrap().bytes;
        if op == "ins" {
            outs.push(("A_ins_rhwp", r1.clone(), pe));
            outs.push(("B_ins_keep", keep.clone(), pe));
            outs.push(("C_ins_noseg", edit_unit(&keep, s, p, strip_seg), pe));
            outs.push(("D_ins_nobit31", edit_unit(&keep, s, p, clear_bit31), pe));
        } else {
            let stale = preserve_save(&bytes, &inp, &Strategy::Tracked(&map)).unwrap().bytes;
            outs.push(("E_split_stale", stale, pe));
            outs.push(("F_split_graft", keep, pe));
        }
    }
    for (name, b, pe) in &outs {
        let re = DocumentCore::from_bytes(b).map(|d| d.page_count()).map_err(|e| e.to_string());
        res.insert(name.to_string(), json!({"pages_edit": pe, "reopen": format!("{re:?}"), "ok": re == Ok(*pe)}));
        if dir != "-" {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(format!("{dir}/{name}.hwp"), b).unwrap();
        }
    }
    let line = serde_json::to_string(&res).unwrap();
    match a.get(3) {
        Some(p) => std::fs::write(p, line).unwrap(),
        None => println!("{line}"),
    }
}
