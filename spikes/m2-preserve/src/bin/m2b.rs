//! 질문 B: 편집 API 고르기.
//! m2b units                 위치 단위(한글·영문·탭·이모지·그림이 섞인 문단)
//! m2b undo <파일> [횟수]     NativeEditor 되돌리기(스냅샷)의 메모리·시간, 역연산(지우기)과 비교
//! m2b ime <파일>             조합 begin/update/commit/cancel, 취소 뒤 바이트 비교
//! m2b pages <파일>           편집 뒤 바뀐 쪽 찾기(쪽 SVG 해시, pages_covering_paragraphs)
use m2_spike::preserve::{cfb_streams, compressed, is_record_stream, plain};
use rhwp::document_core::native_interaction::{NativeTextPosition, NativeTextSelection};
use rhwp::native_host::{editor::NativeEditor, NativeDocumentSession};
use rhwp::DocumentCore;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 1e5).round() / 100.0
}
fn rss() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix("VmRSS:")).map(|v| v.trim().trim_end_matches("kB").trim().parse().unwrap_or(0)).unwrap_or(0)
}
fn trim() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    unsafe {
        malloc_trim(0);
    }
}
fn pos(s: u32, p: u32, o: u32) -> NativeTextPosition {
    NativeTextPosition { section: s, paragraph: p, scalar_offset: o, cell_path: vec![] }
}
fn target(core: &DocumentCore) -> (usize, usize, usize) {
    let mut c = Vec::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 && !para.controls.iter().any(|c| c.is_logical_inline()) {
                c.push((s, p, n / 2));
            }
        }
    }
    c[c.len() / 2]
}
fn record_streams(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let s = cfb_streams(b).unwrap();
    let c = compressed(&s);
    s.keys().filter(|n| is_record_stream(n)).map(|n| (n.clone(), plain(&s, n, c).unwrap())).collect()
}
fn dump_para(core: &DocumentCore, label: &str) {
    let p = &core.document().sections[0].paragraphs[0];
    println!(
        "[{label}] text={:?} chars={} char_count(UTF-16+제어)={} char_offsets={:?} controls={}",
        p.text,
        p.text.chars().count(),
        p.char_count,
        p.char_offsets,
        p.controls.len()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args[1].as_str() {
        "units" => units(),
        "undo" => undo(&args[2], args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10)),
        "ime" => ime(&args[2]),
        "pages" => pages(&args[2]),
        "savecheck" => savecheck(&args[2], args.get(3).map(|s| s.as_str()).unwrap_or("ins")),
        "textcheck" => textcheck(&args[2]),
        "items" => items(&args[2]),
        "svgdiff" => svgdiff(&args[2], args[3].parse().unwrap()),
        _ => panic!("?"),
    }
}

fn units() {
    let mut core = DocumentCore::new_empty();
    core.create_blank_document_native().unwrap();
    // 가0 나1 A2 B3 \t4 C5 😀6 D7
    println!("{:?}", core.insert_text_native(0, 0, 0, "가나AB\tC😀D"));
    dump_para(&core, "처음");
    println!("넣기 'X'@7 → {:?}", core.insert_text_native(0, 0, 7, "X"));
    dump_para(&core, "X@7 뒤 (스칼라 순번이면 😀X D)");
    for o in 0..=9u32 {
        let rect = core.get_cursor_rect_native(0, 0, o as usize).unwrap_or_else(|e| e.to_string());
        let v = core.validate_native_text_position(&pos(0, 0, o)).map_err(|e| e.to_string());
        println!("  offset {o}: cursor {rect} / validate {:?}", v);
    }
    // 그림(글자처럼) 넣기 @2
    let png: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 15, 4, 0, 9, 251, 3, 253, 227, 85, 242, 156, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
    println!("그림@2 → {:?}", core.insert_picture_native(0, 0, 2, &[], png, 1000, 1000, 1, 1, "png", "", None, None));
    dump_para(&core, "그림 뒤");
    println!("  그림 뒤 inline? {:?}", core.document().sections[0].paragraphs[0].controls.iter().map(|c| c.is_logical_inline()).collect::<Vec<_>>());
    println!("넣기 'Y'@3 → {:?}", core.insert_text_native(0, 0, 3, "Y"));
    dump_para(&core, "Y@3 뒤");
    for o in [2u32, 3, 4] {
        println!(
            "  check_native_interaction_support @{o}: {:?}",
            core.check_native_interaction_support(&pos(0, 0, o)).map_err(|e| e.to_string())
        );
    }
    // 저장했을 때 PARA_TEXT의 UTF-16 단위
    let b = core.export_hwp_native().unwrap();
    for (n, v) in record_streams(&b) {
        if !n.starts_with("/BodyText") {
            continue;
        }
        let recs = m2_spike::preserve::parse_recs(&v).unwrap();
        for r in recs.iter().filter(|r| r.tag == 67).take(1) {
            let units: Vec<u16> = v[r.body..r.end].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            println!("PARA_TEXT UTF-16 단위 {}개: {:?}", units.len(), units.iter().map(|u| if *u < 32 { format!("<{u}>") } else { char::from_u32(*u as u32).map(|c| c.to_string()).unwrap_or(format!("{u:#x}")) }).collect::<Vec<_>>().join(""));
        }
    }
    // NativeEditor는 탭·줄바꿈을 받나
    let session = NativeDocumentSession::from_core(core);
    let sel = NativeTextSelection { anchor: pos(0, 0, 0), focus: pos(0, 0, 0) };
    match NativeEditor::new(session, sel) {
        Ok(mut ed) => {
            println!("NativeEditor 탭 넣기: {:?}", ed.replace_selection(0, "\t").map(|o| o.revision).map_err(|e| e.to_string()));
            println!("NativeEditor 셀 위치 이모지: {:?}", ed.replace_selection(0, "😀").map(|o| o.selection).map_err(|e| e.to_string()));
        }
        Err(e) => println!("NativeEditor::new: {e}"),
    }
}

fn undo(path: &str, n: usize) {
    let bytes = std::fs::read(path).unwrap();
    let r_base = rss();
    let session = NativeDocumentSession::open_bytes(&bytes, None).unwrap();
    let r_open = rss();
    let (s, p, off) = target(session.document());
    println!("쪽 {} 대상 ({s},{p},{off}) 열기 RSS +{}KiB", session.document().page_count(), r_open - r_base);
    let sel = NativeTextSelection { anchor: pos(s as u32, p as u32, off as u32), focus: pos(s as u32, p as u32, off as u32) };
    let mut ed = NativeEditor::with_history_capacity(session, sel, 48.min(n + 2)).unwrap();
    let mut rev = ed.session().revision();
    let before = record_streams(&ed.session().document().export_hwp_native().unwrap());
    let mut times = vec![];
    trim();
    let r0 = rss();
    for _ in 0..n {
        let t = Instant::now();
        let o = ed.replace_selection(rev, "가").unwrap();
        times.push(ms(t));
        rev = o.revision;
    }
    trim();
    let r1 = rss();
    println!("replace_selection ×{n}: 시간 {:?}ms, RSS +{}KiB (한 단계 {:.0}KiB)", times, r1 as i64 - r0 as i64, (r1 as f64 - r0 as f64) / n as f64);
    let mut ut = vec![];
    for _ in 0..n {
        let t = Instant::now();
        let o = ed.undo(rev).unwrap();
        ut.push(ms(t));
        rev = o.revision;
    }
    println!("undo ×{n}: {:?}ms", ut);
    let after = record_streams(&ed.session().document().export_hwp_native().unwrap());
    println!("전부 되돌린 뒤 레코드 스트림 같음: {}", before == after);
    // 역연산 방식: 같은 위치에 넣고 지우기
    let mut core = DocumentCore::from_bytes(&bytes).unwrap();
    let before = record_streams(&core.export_hwp_native().unwrap());
    let t = Instant::now();
    core.insert_text_native(s, p, off, "가").unwrap();
    let ti = ms(t);
    let t = Instant::now();
    core.delete_text_native(s, p, off, 1).unwrap();
    let td = ms(t);
    let t = Instant::now();
    core.repaginate_if_needed();
    let tr = ms(t);
    let after = record_streams(&core.export_hwp_native().unwrap());
    let same: Vec<(String, bool)> = before.iter().zip(after.iter()).map(|(a, b)| (a.0.clone(), a.1 == b.1)).collect();
    for ((n, a), (_, b)) in before.iter().zip(after.iter()) {
        if a == b { continue; }
        let (ra, rb) = (m2_spike::preserve::parse_recs(a).unwrap(), m2_spike::preserve::parse_recs(b).unwrap());
        let (ua, ub) = (m2_spike::preserve::units(&ra), m2_spike::preserve::units(&rb));
        let diff: Vec<usize> = (0..ua.len().min(ub.len())).filter(|&i| a[ua[i].0..ua[i].1] != b[ub[i].0..ub[i].1]).collect();
        let lo = diff.iter().filter(|&&i| m2_spike::preserve::layout_only_diff(&a[ua[i].0..ua[i].1], &b[ub[i].0..ub[i].1])).count();
        let tags: Vec<u16> = if n == "/DocInfo" { ra.iter().zip(rb.iter()).filter(|(x, y)| a[x.start..x.end] != b[y.start..y.end]).map(|(x, _)| x.tag).collect() } else { vec![] };
        println!("  {n}: 다른 단위 {} 개 {:?} (줄 배치만 다른 것 {lo}) DocInfo 다른 태그 {:?}", diff.len(), &diff[..diff.len().min(5)], tags);
    }
    println!("역연산: 넣기 {ti}ms, 지우기 {td}ms, 지운 뒤 repaginate {tr}ms, 스트림 같음 {:?}", same);
}

fn ime(path: &str) {
    let bytes = std::fs::read(path).unwrap();
    let session = NativeDocumentSession::open_bytes(&bytes, None).unwrap();
    let (s, p, off) = target(session.document());
    let sel = NativeTextSelection { anchor: pos(s as u32, p as u32, off as u32), focus: pos(s as u32, p as u32, off as u32) };
    let mut ed = NativeEditor::new(session, sel).unwrap();
    let before = record_streams(&ed.session().document().export_hwp_native().unwrap());
    let pages = ed.session().document().page_count();
    let mut rev = ed.session().revision();
    let t = Instant::now();
    let o = ed.begin_composition(rev).unwrap();
    println!("쪽 {pages}: begin {}ms", ms(t));
    let id = o.composition_id.unwrap();
    rev = o.revision;
    for txt in ["ㅎ", "하", "한", "한ㄱ", "한그", "한글"] {
        let t = Instant::now();
        let o = ed.update_composition(rev, id, txt).unwrap();
        let dt = ms(t);
        let t = Instant::now();
        let _ = ed.session().document().render_page_svg_native(0);
        println!("  update {txt:?}: {dt}ms (rev {}→{}, changed {}), 0쪽 SVG {}ms", rev, o.revision, o.document_changed, ms(t));
        rev = o.revision;
    }
    let t = Instant::now();
    let o = ed.cancel_composition(rev, id).unwrap();
    println!("cancel: {}ms changed {}", ms(t), o.document_changed);
    rev = o.revision;
    let after = record_streams(&ed.session().document().export_hwp_native().unwrap());
    println!("취소 뒤 레코드 스트림 바이트 같음: {:?}", before.iter().zip(after.iter()).map(|(a, b)| a.1 == b.1).collect::<Vec<_>>());
    println!("취소 뒤 can_undo={}", ed.can_undo());
    // 다시 조합해 확정
    let o = ed.begin_composition(rev).unwrap();
    let id = o.composition_id.unwrap();
    let o = ed.update_composition(o.revision, id, "한").unwrap();
    let t = Instant::now();
    let o = ed.commit_composition(o.revision, id).unwrap();
    println!("commit: {}ms history_changed {} can_undo {}", ms(t), o.history_changed, ed.can_undo());
    let o = ed.undo(o.revision).unwrap();
    let after = record_streams(&ed.session().document().export_hwp_native().unwrap());
    println!("확정 뒤 undo 한 번 → 바이트 같음: {:?} (rev {})", before.iter().zip(after.iter()).map(|(a, b)| a.1 == b.1).collect::<Vec<_>>(), o.revision);
}

fn pages(path: &str) {
    let bytes = std::fs::read(path).unwrap();
    let mut core = DocumentCore::from_bytes(&bytes).unwrap();
    let n = core.page_count();
    let hash = |c: &DocumentCore| -> (Vec<u64>, f64) {
        let t = Instant::now();
        let v = (0..c.page_count())
            .map(|p| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                c.render_page_svg_native(p).unwrap_or_default().hash(&mut h);
                h.finish()
            })
            .collect();
        (v, ms(t))
    };
    let (mut h0, t0) = hash(&core);
    let (_, t0b) = hash(&core);
    let (s, p, off) = target(&core);
    for (label, op) in [("글자 넣기", 0), ("문단 나누기", 1)] {
        let t = Instant::now();
        if op == 0 {
            core.insert_text_native(s, p, off, "가").unwrap();
        } else {
            core.split_paragraph_native(s, p, off, None).unwrap();
        }
        let te = ms(t);
        let t = Instant::now();
        let cov = core.pages_covering_paragraphs(&[(s, p)]);
        let tc = ms(t);
        let (h1, t1) = hash(&core);
        let changed: Vec<usize> = (0..h0.len().max(h1.len())).filter(|i| h0.get(*i) != h1.get(*i)).collect();
        println!(
            "{label}: 쪽 {n}→{} 편집 {te}ms; 해시 전부(첫 {t0}ms, 캐시 {t0b}ms, 편집 뒤 {t1}ms); 바뀐 쪽 {}개 {:?}; pages_covering_paragraphs {:?} ({tc}ms)",
            core.page_count(),
            changed.len(),
            &changed[..changed.len().min(12)],
            cov,
        );
        h0 = h1;
    }
}

fn svgdiff(path: &str, page: u32) {
    let bytes = std::fs::read(path).unwrap();
    let mut core = DocumentCore::from_bytes(&bytes).unwrap();
    let a = core.render_page_svg_native(page).unwrap();
    let a2 = core.render_page_svg_native(page).unwrap();
    let (s, p, off) = target(&core);
    core.insert_text_native(s, p, off, "가").unwrap();
    let b = core.render_page_svg_native(page).unwrap();
    println!("같은 쪽 두 번 그리기 같음: {}, 편집 뒤 같음: {}, 길이 {}→{}", a == a2, a == b, a.len(), b.len());
    let i = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(0);
    let cut = |x: &str| { let mut k = i.saturating_sub(80); while !x.is_char_boundary(k) { k -= 1; } let mut e = (i + 120).min(x.len()); while !x.is_char_boundary(e) { e -= 1; } x[k..e].to_string() };
    println!("A: {}\nB: {}", cut(&a), cut(&b));
}

fn textcheck(path: &str) {
    let bytes = std::fs::read(path).unwrap();
    let base = DocumentCore::from_bytes(&bytes).unwrap();
    let rt = DocumentCore::from_bytes(&base.export_hwp_native().unwrap()).unwrap();
    let cmp = |a: &DocumentCore, b: &DocumentCore, label: &str| {
        for (si, (sa, sb)) in a.document().sections.iter().zip(b.document().sections.iter()).enumerate() {
            if sa.paragraphs.len() != sb.paragraphs.len() { println!("{label}: 구역{si} 문단 수 {}→{}", sa.paragraphs.len(), sb.paragraphs.len()); }
            for (pi, (pa, pb)) in sa.paragraphs.iter().zip(sb.paragraphs.iter()).enumerate() {
                if pa.text != pb.text {
                    let ca: Vec<u32> = pa.text.chars().map(|c| c as u32).filter(|c| *c < 0x20 || (0xe000..0xf900).contains(c)).collect();
                    let cb: Vec<u32> = pb.text.chars().map(|c| c as u32).filter(|c| *c < 0x20 || (0xe000..0xf900).contains(c)).collect();
                    println!("{label}: 구역{si} 문단{pi} 글자 수 {}→{} 제어/PUA {:?}→{:?}", pa.text.chars().count(), pb.text.chars().count(), &ca[..ca.len().min(8)], &cb[..cb.len().min(8)]);
                    break;
                }
            }
        }
    };
    cmp(&base, &rt, "무편집 R0 다시 열기");
    let mut c = DocumentCore::from_bytes(&bytes).unwrap();
    let mut cands = vec![];
    for (s, sec) in c.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 { cands.push((s, p, n / 2)); }
        }
    }
    let (s, p, off) = cands[cands.len() / 2];
    let para = &c.document().sections[s].paragraphs[p];
    println!("대상 문단 컨트롤 {:?}", para.controls.iter().map(|x| format!("{}", std::any::type_name_of_val(x))).count());
    println!("대상 문단 제어/PUA 문자 {:?}", para.text.chars().map(|c| c as u32).filter(|c| *c < 0x20 || (0xe000..0xf900).contains(c)).collect::<Vec<_>>());
    c.insert_text_native(s, p, off, "가").unwrap();
    let rt1 = DocumentCore::from_bytes(&c.export_hwp_native().unwrap()).unwrap();
    cmp(&c, &rt1, "편집 R1 다시 열기");
}

fn savecheck(path: &str, op: &str) {
    use m2_spike::preserve::*;
    use m2_spike::preserve::align;
    let bytes = std::fs::read(path).unwrap();
    let so = cfb_streams(&bytes).unwrap();
    let mut c = DocumentCore::from_bytes(&bytes).unwrap();
    let r0p = {
        let doc = c.document_mut();
        let di = doc.doc_info.raw_stream.take();
        let saved: Vec<_> = doc.sections.iter_mut().map(|s| s.raw_stream.take()).collect();
        let r = c.export_hwp_native().unwrap();
        let doc = c.document_mut();
        doc.doc_info.raw_stream = di;
        for (s, raw) in doc.sections.iter_mut().zip(saved) { s.raw_stream = raw; }
        r
    };
    let s0p = cfb_streams(&r0p).unwrap();
    let mut cands = vec![];
    for (s, sec) in c.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 { cands.push((s, p, n / 2)); }
        }
    }
    let (s, p, off) = cands[cands.len() / 2];
    if op == "bold" { c.apply_char_format_native(s, p, 0, 3, r#"{"bold":true}"#).unwrap(); } else { c.insert_text_native(s, p, off, "가").unwrap(); }
    let r1 = c.export_hwp_native().unwrap();
    let s1 = cfb_streams(&r1).unwrap();
    let out = preserve_save(&bytes, &Inputs { o: &so, r0p: &s0p, r1: &s1 }, &Strategy::ThreeWay).unwrap();
    {
        let sx = cfb_streams(&out.bytes).unwrap();
        let recs = |m: &std::collections::BTreeMap<String, Vec<u8>>| { let b = plain(m, "/DocInfo", compressed(m)).unwrap(); let r = parse_recs(&b).unwrap(); r.iter().map(|x| (x.tag, b[x.start..x.end].to_vec())).collect::<Vec<_>>() };
        let (ro, rx, r1r, r0r) = (recs(&so), recs(&sx), recs(&s1), recs(&s0p));
        for (lab, other) in [("저장본", &rx), ("R1", &r1r), ("R0'", &r0r)] {
            let al = align(&ro, other, 50_000_000).unwrap();
            let mut tags = std::collections::BTreeMap::<u16, u32>::new();
            for (k, m) in al.iter().enumerate() { if m.is_none() { *tags.entry(other[k].0).or_default() += 1; } }
            println!("  DocInfo 원본 {} 레코드 대비 {lab} {} 레코드, 짝 없는 레코드 태그별 {:?}", ro.len(), other.len(), tags);
        }
    }
    let d = DocumentCore::from_bytes(&out.bytes).unwrap();
    let o = DocumentCore::from_bytes(&bytes).unwrap();
    println!("편집 문단 ({s},{p}) docinfo {} stats {:?}", out.docinfo_mode, out.stats);
    let c1 = compressed(&s1); let co = compressed(&so); let c0 = compressed(&s0p);
    for n in so.keys().filter(|n| is_record_stream(n)) {
        let (a, b, z) = (plain(&so, n, co).unwrap(), plain(&s1, n, c1).unwrap(), plain(&s0p, n, c0).unwrap());
        let ua = units(&parse_recs(&a).unwrap()); let ub = units(&parse_recs(&b).unwrap()); let uz = units(&parse_recs(&z).unwrap());
        println!("  {n}: O {}B {}단위, R1 {}B {}단위, R0' {}단위; O==R1 {}", a.len(), ua.len(), b.len(), ub.len(), uz.len(), a == b);
    }
    println!("  FileHeader 압축 O {} R1 {} R0' {}", co, c1, c0);
    let d1 = DocumentCore::from_bytes(&r1).unwrap();
    println!("  R1 다시 열기 해당 문단 글자 수 {} (편집본 {})", d1.document().sections[s].paragraphs[p].text.chars().count(), c.document().sections[s].paragraphs[p].text.chars().count());
    let sx = cfb_streams(&out.bytes).unwrap();
    let n = format!("/BodyText/Section{s}");
    let x = plain(&sx, &n, compressed(&sx)).unwrap(); let b = plain(&s1, &n, c1).unwrap(); let a = plain(&so, &n, co).unwrap();
    let (ux, ub, ua) = (units(&parse_recs(&x).unwrap()), units(&parse_recs(&b).unwrap()), units(&parse_recs(&a).unwrap()));
    let diffs: Vec<usize> = (0..ux.len()).filter(|&i| x[ux[i].0..ux[i].1] != a[ua[i].0..ua[i].1]).collect();
    println!("  저장본 구역에서 원본과 다른 단위 {:?}; 그 단위 == R1 단위 {}", diffs, diffs.iter().all(|&i| x[ux[i].0..ux[i].1] == b[ub[i].0..ub[i].1]));
    for &i in &diffs { let r = parse_recs(&b[ub[i].0..ub[i].1]).unwrap(); println!("  R1 단위 {i} 레코드 {:?}", r.iter().map(|r| (r.tag, r.level, r.end - r.body)).collect::<Vec<_>>()); let r = parse_recs(&a[ua[i].0..ua[i].1]).unwrap(); println!("  O  단위 {i} 레코드 {:?}", r.iter().map(|r| (r.tag, r.level, r.end - r.body)).collect::<Vec<_>>()); }
    for (si, sa) in c.document().sections.iter().enumerate() {
        for (pi, pa) in sa.paragraphs.iter().enumerate() {
            let pb = &d.document().sections[si].paragraphs[pi];
            let po = &o.document().sections[si].paragraphs[pi];
            if pa.text != pb.text {
                println!("다름 ({si},{pi}) 편집본 {}자 / 저장본 다시열기 {}자 / 원본 다시열기 {}자 / 원본과 같음 {}", pa.text.chars().count(), pb.text.chars().count(), po.text.chars().count(), po.text == pb.text);
                let i = pa.text.chars().zip(pb.text.chars()).position(|(x, y)| x != y);
                println!("  첫 차이 위치 {:?} 코드 {:?}", i, i.map(|i| (pa.text.chars().nth(i).map(|c| c as u32), pb.text.chars().nth(i).map(|c| c as u32))));
            }
        }
    }
}

fn items(path: &str) {
    let bytes = std::fs::read(path).unwrap();
    let mut core = DocumentCore::from_bytes(&bytes).unwrap();
    let sig = |c: &DocumentCore| -> (Vec<String>, f64) {
        let t = Instant::now();
        let v = (0..c.page_count()).map(|p| c.dump_page_items_json(Some(p)).to_string()).collect();
        (v, ms(t))
    };
    let (mut a, ta) = sig(&core);
    println!("쪽 {} 쪽 항목 서명 전부 {ta}ms, 0쪽 예 {}바이트", core.page_count(), a[0].len());
    let (s, p, off) = target(&core);
    for op in 0..3 {
        match op { 0 => { core.insert_text_native(s, p, off, "가").unwrap(); } 1 => { core.split_paragraph_native(s, p, off, None).unwrap(); } _ => { core.insert_text_native(s, p, off, &"가나다라마바사아자차".repeat(30)).unwrap(); } }
        let (b, tb) = sig(&core);
        let ch: Vec<usize> = (0..a.len().max(b.len())).filter(|i| a.get(*i) != b.get(*i)).collect();
        println!("편집{op}: 서명 {tb}ms, 바뀐 쪽 {}개 {:?}", ch.len(), &ch[..ch.len().min(10)]);
        a = b;
    }
}
