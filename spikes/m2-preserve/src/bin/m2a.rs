//! 질문 A: HWP 원본 보존 저장 시제품을 한 문서에 돌려 성질 (1)~(5)를 잰다.
//! 사용: m2a <파일.hwp> <결과.json> [저장본을 남길 디렉터리]
//! 시나리오: ins(글자 넣기) split(문단 나누기) cell(표 칸 글자) merge(문단 합치기) bold(굵게)
//! 방식: three(세 벌 비교) track(편집 추적)
use m2_spike::preserve::*;
use rhwp::model::control::Control;
use rhwp::DocumentCore;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 1e4).round() / 10.0
}

fn hwm_reset() {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
}
fn status_kib(key: &str) -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find_map(|l| l.strip_prefix(key))
        .map(|v| v.trim().trim_end_matches("kB").trim().parse().unwrap_or(0))
        .unwrap_or(0)
}

/// 원본을 raw 재사용 없이 직렬화(R0').
fn export_forced(core: &mut DocumentCore) -> Result<Vec<u8>, String> {
    let doc = core.document_mut();
    let saved_di = doc.doc_info.raw_stream.take();
    let saved: Vec<_> = doc.sections.iter_mut().map(|s| s.raw_stream.take()).collect();
    let r = core.export_hwp_native().map_err(|e| e.to_string());
    let doc = core.document_mut();
    doc.doc_info.raw_stream = saved_di;
    for (s, raw) in doc.sections.iter_mut().zip(saved) {
        s.raw_stream = raw;
    }
    r
}

fn para_units(b: &[u8]) -> Vec<Vec<u8>> {
    let Some(r) = parse_recs(b) else { return vec![] };
    units(&r).into_iter().filter(|u| u.2 == TAG_PARA_HEADER).map(|u| b[u.0..u.1].to_vec()).collect()
}

/// 편집 이벤트(JSON) → 구역별 '편집 뒤 문단 → 원본 문단' 지도. 모르는 이벤트면 Err.
fn tracked_map(core: &DocumentCore, orig_counts: &[usize], events: &str) -> Result<BTreeMap<usize, Vec<Option<usize>>>, String> {
    let root: Value = serde_json::from_str(events).map_err(|e| e.to_string())?;
    let ev: Vec<Value> = root["events"].as_array().cloned().ok_or("events 없음")?;
    let mut map: BTreeMap<usize, Vec<Option<usize>>> = BTreeMap::new();
    for e in &ev {
        let ty = e["type"].as_str().unwrap_or("");
        let s = e["section"].as_u64().ok_or(format!("section 없음 {ty}"))? as usize;
        let p = e["para"].as_u64().ok_or(format!("para 없음 {ty}"))? as usize;
        let v = map.entry(s).or_insert_with(|| (0..orig_counts[s]).map(Some).collect());
        match ty {
            "TextInserted" | "TextDeleted" | "CharFormatChanged" | "ParaFormatChanged" | "CellTextChanged" | "HyperlinkChanged" | "PictureInserted" | "PictureDeleted" | "PictureResized" | "PictureMoved" => {
                *v.get_mut(p).ok_or("범위 밖")? = None;
            }
            "ParagraphSplit" => {
                *v.get_mut(p).ok_or("범위 밖")? = None;
                v.insert(p + 1, None);
            }
            "ParagraphMerged" => {
                if p == 0 || p >= v.len() {
                    return Err("merge 범위".into());
                }
                v.remove(p);
                v[p - 1] = None;
            }
            "ParagraphDeleted" => {
                v.remove(p);
            }
            "ParagraphInserted" => v.insert(p, None),
            other => return Err(format!("모르는 이벤트 {other}")),
        }
    }
    for (s, v) in &map {
        let now = core.document().sections[*s].paragraphs.len();
        if v.len() != now {
            return Err(format!("구역{s} 지도 길이 {}≠현재 {}", v.len(), now));
        }
    }
    Ok(map)
}

fn lineseg_only(a: &[u8], b: &[u8]) -> bool {
    let (Some(ra), Some(rb)) = (parse_recs(a), parse_recs(b)) else { return false };
    ra.len() == rb.len() && ra.iter().zip(rb.iter()).all(|(x, y)| a[x.start..x.end] == b[y.start..y.end] || (x.tag == TAG_PARA_LINE_SEG && y.tag == TAG_PARA_LINE_SEG))
}

struct Target {
    sec: usize,
    para: usize,
    off: usize,
}

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let outp = std::env::args().nth(2).expect("out json");
    let keep = std::env::args().nth(3);
    let mut res = serde_json::Map::new();
    let bytes = std::fs::read(&path).unwrap();
    res.insert("bytes".into(), json!(bytes.len()));
    let write = |res: &serde_json::Map<String, Value>| std::fs::write(&outp, serde_json::to_string(res).unwrap()).unwrap();

    let so = match cfb_streams(&bytes) {
        Ok(s) => s,
        Err(e) => {
            res.insert("error".into(), json!(format!("cfb: {e}")));
            write(&res);
            return;
        }
    };
    let t = Instant::now();
    let core0 = std::panic::catch_unwind(|| DocumentCore::from_bytes(&bytes));
    let mut core0 = match core0 {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            res.insert("error".into(), json!(format!("open: {e}")));
            write(&res);
            return;
        }
        Err(_) => {
            res.insert("error".into(), json!("open panic"));
            write(&res);
            return;
        }
    };
    res.insert("open_ms".into(), json!(ms(t)));
    let pages0 = core0.page_count();
    res.insert("pages".into(), json!(pages0));
    res.insert("rss_after_open_kib".into(), json!(status_kib("VmRSS:")));
    let comp_o = compressed(&so);
    let orig_counts: Vec<usize> = core0.document().sections.iter().map(|s| s.paragraphs.len()).collect();
    res.insert("sections".into(), json!(orig_counts.len()));
    res.insert("paras".into(), json!(orig_counts.iter().sum::<usize>()));

    // R0: 보통 무편집 저장
    let t = Instant::now();
    let r0 = core0.export_hwp_native();
    res.insert("r0_ms".into(), json!(ms(t)));
    match &r0 {
        Ok(r0) => {
            let s0 = cfb_streams(r0).unwrap_or_default();
            let c0 = compressed(&s0);
            let same = so.keys().filter(|n| is_record_stream(n)).all(|n| plain(&so, n, comp_o) == plain(&s0, n, c0));
            res.insert("r0_records_equal".into(), json!(same));
            let extra: Vec<&String> = s0.keys().filter(|n| !so.contains_key(*n)).collect();
            res.insert("r0_extra_streams".into(), json!(extra));
        }
        Err(e) => {
            res.insert("r0_error".into(), json!(e.to_string()));
        }
    }
    // R0': raw 재사용 없이
    let t = Instant::now();
    let r0p = export_forced(&mut core0);
    res.insert("r0p_ms".into(), json!(ms(t)));
    let r0p = match r0p {
        Ok(b) => b,
        Err(e) => {
            res.insert("error".into(), json!(format!("R0' export: {e}")));
            write(&res);
            return;
        }
    };
    let s0p = cfb_streams(&r0p).unwrap();
    let c0p = compressed(&s0p);
    {
        // R0' 충실도: 구역 단위 수 같음, 단위 바이트 같음 비율, DocInfo 레코드 같음
        let (mut tot, mut same, mut count_eq) = (0usize, 0usize, true);
        for n in so.keys().filter(|n| n.starts_with("/BodyText/Section")) {
            let a = para_units(&plain(&so, n, comp_o).unwrap_or_default());
            let b = para_units(&plain(&s0p, n, c0p).unwrap_or_default());
            if a.len() != b.len() {
                count_eq = false;
            }
            tot += a.len();
            same += a.iter().zip(b.iter()).filter(|(x, y)| x == y).count();
        }
        res.insert("r0p_units".into(), json!(tot));
        res.insert("r0p_units_same".into(), json!(same));
        res.insert("r0p_count_eq".into(), json!(count_eq));
        let di_eq = plain(&so, "/DocInfo", comp_o) == plain(&s0p, "/DocInfo", c0p);
        res.insert("r0p_docinfo_eq".into(), json!(di_eq));
    }

    // 대상 문단·표 고르기
    let doc = core0.document();
    let mut cands = Vec::new();
    for (s, sec) in doc.sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push(Target { sec: s, para: p, off: n / 2 });
            }
        }
    }
    let mut tables = Vec::new();
    for (s, sec) in doc.sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            for (ci, c) in para.controls.iter().enumerate() {
                if let Control::Table(t) = c {
                    if t.cells.first().map(|c| !c.paragraphs.is_empty()).unwrap_or(false) {
                        tables.push((s, p, ci));
                    }
                }
            }
        }
    }
    res.insert("tables".into(), json!(tables.len()));
    drop(doc);
    let target = cands.get(cands.len() / 2).map(|t| Target { sec: t.sec, para: t.para, off: t.off });
    let table = tables.get(tables.len() / 2).copied();

    let mut scen = serde_json::Map::new();
    let open_ms = res["open_ms"].as_f64().unwrap_or(0.0);
    let names: &[&str] = if open_ms > 3000.0 { &["ins", "split"] } else { &["ins", "split", "cell", "merge", "bold"] };
    res.insert("reduced".into(), json!(open_ms > 3000.0));
    for &name in names {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_scenario(name, &bytes, &so, &s0p, &orig_counts, target.as_ref(), table, keep.as_deref(), &path)));
        let v = match r {
            Ok(v) => v,
            Err(_) => json!({"error": "panic"}),
        };
        scen.insert(name.into(), v);
    }
    res.insert("scen".into(), Value::Object(scen));
    write(&res);
}

#[allow(clippy::too_many_arguments)]
fn run_scenario(
    name: &str,
    bytes: &[u8],
    so: &BTreeMap<String, Vec<u8>>,
    s0p: &BTreeMap<String, Vec<u8>>,
    orig_counts: &[usize],
    target: Option<&Target>,
    table: Option<(usize, usize, usize)>,
    keep: Option<&str>,
    path: &str,
) -> Value {
    let mut r = serde_json::Map::new();
    let mut core = DocumentCore::from_bytes(bytes).unwrap();
    // 편집과 정답 지도(구역, 편집 뒤 문단→원본 문단)
    let (sec, gt): (usize, Vec<Option<usize>>) = match name {
        "cell" => {
            let Some((s, p, ci)) = table else { return json!({"skip": "표 없음"}) };
            let t = Instant::now();
            if let Err(e) = core.insert_text_in_cell_native(s, p, ci, 0, 0, 0, "가") {
                return json!({"error": format!("edit: {e}")});
            }
            r.insert("edit_ms".into(), json!(ms(t)));
            let mut g: Vec<Option<usize>> = (0..orig_counts[s]).map(Some).collect();
            g[p] = None;
            (s, g)
        }
        _ => {
            let Some(tg) = target else { return json!({"skip": "글 있는 문단 없음"}) };
            let (s, p, off) = (tg.sec, tg.para, tg.off);
            let n = orig_counts[s];
            let t = Instant::now();
            let er = match name {
                "ins" => core.insert_text_native(s, p, off, "가"),
                "split" => core.split_paragraph_native(s, p, off, None),
                "merge" => core.merge_paragraph_native(s, p),
                "bold" => core.apply_char_format_native(s, p, 0, 3, r#"{"bold":true}"#),
                _ => unreachable!(),
            };
            if let Err(e) = er {
                return json!({"error": format!("edit: {e}")});
            }
            r.insert("edit_ms".into(), json!(ms(t)));
            let g: Vec<Option<usize>> = match name {
                "split" => (0..n + 1).map(|k| if k < p { Some(k) } else if k <= p + 1 { None } else { Some(k - 1) }).collect(),
                "merge" => (0..n - 1).map(|k| if k + 1 < p { Some(k) } else if k + 1 == p { None } else { Some(k + 1) }).collect(),
                _ => (0..n).map(|k| if k == p { None } else { Some(k) }).collect(),
            };
            (s, g)
        }
    };
    if core.document().sections[sec].paragraphs.len() != gt.len() {
        r.insert("gt_len_mismatch".into(), json!([core.document().sections[sec].paragraphs.len(), gt.len()]));
    }
    let events = core.serialize_event_log();
    r.insert("events".into(), json!(events.chars().take(400).collect::<String>()));
    let tracked = tracked_map(&core, orig_counts, &events);
    match &tracked {
        Ok(m) => {
            r.insert("track_matches_gt".into(), json!(m.len() == 1 && m.get(&sec) == Some(&gt)));
        }
        Err(e) => {
            r.insert("track_error".into(), json!(e));
        }
    }
    let pages_edit = core.page_count();
    r.insert("pages_edit".into(), json!(pages_edit));

    // R1 저장(+ 최대 RSS)
    hwm_reset();
    let rss_before = status_kib("VmRSS:");
    let t = Instant::now();
    let r1 = match core.export_hwp_native() {
        Ok(b) => b,
        Err(e) => return json!({"error": format!("export: {e}")}),
    };
    let export_ms = ms(t);
    r.insert("export_ms".into(), json!(export_ms));
    let s1 = cfb_streams(&r1).unwrap();
    let r1_extra: Vec<&String> = s1.keys().filter(|n| !so.contains_key(*n)).collect();
    r.insert("r1_extra".into(), json!(r1_extra));

    // 부작용 단위: 안 고친 문단인데 R1≠R0'
    {
        let mut st = MergeStats::default();
        let n = format!("/BodyText/Section{sec}");
        let a = plain(s0p, &n, compressed(s0p)).unwrap_or_default();
        let b = plain(&s1, &n, compressed(&s1)).unwrap_or_default();
        count_spill(&a, &b, &gt, &mut st);
        r.insert("spill".into(), json!(st.spill));
        r.insert("spill_lineseg_only".into(), json!(st.spill_lineseg_only));
        // 고친 문단의 줄 배치: O 단위와 R1 단위의 PARA_LINE_SEG
        let ou = para_units(&plain(so, &n, compressed(so)).unwrap_or_default());
        let ru = para_units(&b);
        if let Some(k) = gt.iter().position(|x| x.is_none()) {
            let ls = |u: &[u8]| -> (usize, usize) {
                let rr = parse_recs(u).unwrap_or_default();
                rr.iter()
                    .filter(|x| x.tag == TAG_PARA_LINE_SEG && x.level == 1)
                    .map(|x| {
                        let body = &u[x.body..x.end];
                        let n = body.len() / 36;
                        let tagged = (0..n).filter(|i| u32::from_le_bytes(body[i * 36 + 32..i * 36 + 36].try_into().unwrap()) & 0x8000_0000 != 0).count();
                        (n, tagged)
                    })
                    .next()
                    .unwrap_or((0, 0))
            };
            let orig_k = match name {
                "merge" => k,
                _ => k,
            };
            if let (Some(o), Some(n1)) = (ou.get(orig_k), ru.get(k)) {
                r.insert("lineseg_o".into(), json!(ls(o)));
                r.insert("lineseg_r1".into(), json!(ls(n1)));
            }
        }
    }

    let reopen_r1 = DocumentCore::from_bytes(&r1).map(|d| d.page_count()).map_err(|e| e.to_string());
    r.insert("r1_reopen_pages".into(), json!(format!("{:?}", reopen_r1)));

    for strat_name in ["three", "track", "hybrid"] {
        let mut m = serde_json::Map::new();
        let strat = match strat_name {
            "three" => Strategy::ThreeWay,
            _ => match &tracked {
                Ok(t) if strat_name == "track" => Strategy::Tracked(t),
                Ok(t) => Strategy::Hybrid(t),
                Err(_) => {
                    r.insert(strat_name.into(), json!({"error": "추적 지도 없음"}));
                    continue;
                }
            },
        };
        let t = Instant::now();
        let inp = Inputs { o: so, r0p: s0p, r1: &s1 };
        let out = preserve_save(bytes, &inp, &strat);
        let merge_ms = ms(t);
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                r.insert(strat_name.into(), json!({"error": e}));
                continue;
            }
        };
        m.insert("merge_ms".into(), json!(merge_ms));
        if strat_name == "three" {
            r.insert("save_peak_rss_kib".into(), json!(status_kib("VmHWM:")));
            r.insert("rss_before_save_kib".into(), json!(rss_before));
        }
        m.insert("docinfo_mode".into(), json!(out.docinfo_mode));
        m.insert("from_orig".into(), json!(out.stats.from_orig));
        m.insert("from_new".into(), json!(out.stats.from_new));
        m.insert("grafted".into(), json!(out.stats.spill_lineseg_only));
        m.insert("dropped".into(), json!(out.dropped_streams));
        let sx = cfb_streams(&out.bytes).unwrap();
        let cx = compressed(&sx);
        let co = compressed(so);
        // (1) 고치지 않은 문단 단위가 원본과 같은가
        let mut bad1 = 0usize;
        let mut bad1_ls = 0usize;
        let mut count_ok = true;
        for name in so.keys().filter(|n| n.starts_with("/BodyText/Section")) {
            let o = plain(so, name, co).unwrap_or_default();
            let x = plain(&sx, name, cx).unwrap_or_default();
            let s: usize = name.trim_start_matches("/BodyText/Section").parse().unwrap();
            if s != sec {
                if o != x {
                    bad1 += 1;
                }
                continue;
            }
            let ou = para_units(&o);
            let xu = para_units(&x);
            if xu.len() != gt.len() {
                count_ok = false;
                bad1 += 1;
                continue;
            }
            for (k, g) in gt.iter().enumerate() {
                if let Some(p) = g {
                    if ou.get(*p) != xu.get(k) {
                        bad1 += 1;
                        if let (Some(a), Some(b)) = (ou.get(*p), xu.get(k)) {
                            if lineseg_only(a, b) {
                                bad1_ls += 1;
                            }
                        }
                    }
                }
            }
            // 꼬리 단위(문단 아닌 level 0)도 같아야 한다
            let tail = |b: &[u8]| -> Vec<Vec<u8>> {
                parse_recs(b).map(|r| units(&r).into_iter().filter(|u| u.2 != TAG_PARA_HEADER).map(|u| b[u.0..u.1].to_vec()).collect()).unwrap_or_default()
            };
            if tail(&o) != tail(&x) {
                bad1 += 1;
            }
        }
        m.insert("p1_bad_units".into(), json!(bad1));
        m.insert("p1_bad_lineseg_only".into(), json!(bad1_ls));
        m.insert("p1_count_ok".into(), json!(count_ok));
        // (2) DocInfo
        m.insert("p2_docinfo_same".into(), json!(plain(so, "/DocInfo", co) == plain(&sx, "/DocInfo", cx)));
        // (3) rhwp 전용 스트림 없음, (4) 나머지 스트림 원본 그대로
        let extra: Vec<&String> = sx.keys().filter(|n| !so.contains_key(*n)).collect();
        m.insert("p3_extra_streams".into(), json!(extra));
        let p4 = so.iter().filter(|(n, _)| !is_record_stream(n)).all(|(n, v)| sx.get(n) == Some(v));
        let missing: Vec<&String> = so.keys().filter(|n| !sx.contains_key(*n)).collect();
        m.insert("p4_other_streams_same".into(), json!(p4 && missing.is_empty()));
        // (5) 다시 열기
        let t = Instant::now();
        match std::panic::catch_unwind(|| DocumentCore::from_bytes(&out.bytes)) {
            Ok(Ok(d)) => {
                m.insert("reopen_ms".into(), json!(ms(t)));
                m.insert("p5_pages".into(), json!(d.page_count()));
                let mut text_bad = 0;
                let a = core.document();
                let b = d.document();
                if a.sections.len() != b.sections.len() {
                    text_bad += 1000;
                } else {
                    for (sa, sb) in a.sections.iter().zip(b.sections.iter()) {
                        if sa.paragraphs.len() != sb.paragraphs.len() {
                            text_bad += 1000;
                            continue;
                        }
                        for (pa, pb) in sa.paragraphs.iter().zip(sb.paragraphs.iter()) {
                            if pa.text != pb.text {
                                text_bad += 1;
                            }
                        }
                    }
                }
                if let ("cell", Some((s, p, ci))) = (name, table) {
                    let get = |doc: &rhwp::model::document::Document| -> Option<String> {
                        match doc.sections.get(s)?.paragraphs.get(p)?.controls.get(ci)? {
                            Control::Table(t) => Some(t.cells.first()?.paragraphs.first()?.text.clone()),
                            _ => None,
                        }
                    };
                    let ca = get(a);
                    m.insert("cell_text_ok".into(), json!(ca.is_some() && ca == get(b) && ca.as_deref().unwrap_or("").starts_with('가')));
                }
                m.insert("p5_text_bad".into(), json!(text_bad));
                m.insert("p5_ok".into(), json!(d.page_count() == pages_edit && text_bad == 0));
            }
            Ok(Err(e)) => {
                m.insert("p5_error".into(), json!(e.to_string()));
            }
            Err(_) => {
                m.insert("p5_error".into(), json!("panic"));
            }
        }
        if let Some(dir) = keep {
            let stem = std::path::Path::new(path).file_stem().unwrap().to_string_lossy().to_string();
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(format!("{dir}/{stem}.{name}.{strat_name}.hwp"), &out.bytes);
            let _ = std::fs::write(format!("{dir}/{stem}.{name}.r1.hwp"), &r1);
        }
        r.insert(strat_name.into(), Value::Object(m));
    }
    Value::Object(r)
}
