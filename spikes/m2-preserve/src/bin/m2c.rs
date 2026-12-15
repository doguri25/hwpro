//! 질문 C: 편집 지연 분포. 글자 하나 넣기 + 커서 쪽 SVG 다시 그리기, 지우기·굵게 뒤 미뤄진 조판 비용, 묶음 입력.
//! 사용: m2c <파일> <결과.json>
use rhwp::DocumentCore;
use serde_json::json;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 1e5).round() / 100.0
}
fn med(v: &mut Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
}
fn caret_page(core: &DocumentCore, s: usize, p: usize, off: usize) -> u32 {
    core.get_cursor_rect_native(s, p, off)
        .ok()
        .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
        .and_then(|v| v["pageIndex"].as_u64())
        .unwrap_or(0) as u32
}

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let outp = std::env::args().nth(2).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut r = serde_json::Map::new();
    r.insert("bytes".into(), json!(bytes.len()));
    let t = Instant::now();
    let mut core = match DocumentCore::from_bytes(&bytes) {
        Ok(c) => c,
        Err(e) => {
            r.insert("error".into(), json!(e.to_string()));
            std::fs::write(&outp, serde_json::to_string(&r).unwrap()).unwrap();
            return;
        }
    };
    r.insert("open_ms".into(), json!(ms(t)));
    r.insert("pages".into(), json!(core.page_count()));
    let mut cands = Vec::new();
    for (s, sec) in core.document().sections.iter().enumerate() {
        for (p, para) in sec.paragraphs.iter().enumerate() {
            let n = para.text.chars().count();
            if n > 5 && p > 0 {
                cands.push((s, p, n / 2));
            }
        }
    }
    r.insert("paras".into(), json!(core.document().sections.iter().map(|s| s.paragraphs.len()).sum::<usize>()));
    let Some(&(s, p, off)) = cands.get(cands.len() / 2) else {
        r.insert("skip".into(), json!("대상 없음"));
        std::fs::write(&outp, serde_json::to_string(&r).unwrap()).unwrap();
        return;
    };
    let pg = caret_page(&core, s, p, off);
    r.insert("caret_page".into(), json!(pg));
    let _ = core.render_page_svg_native(pg); // 화면에 이미 그려져 있던 상태
    // 1) 글자 하나 넣기 ×5: 넣기, 커서 쪽 찾기, 그 쪽 SVG
    let (mut ins, mut ren, mut tot) = (vec![], vec![], vec![]);
    for i in 0..5 {
        let t0 = Instant::now();
        let t = Instant::now();
        core.insert_text_native(s, p, off + i, "가").unwrap();
        ins.push(ms(t));
        let t = Instant::now();
        let pg = caret_page(&core, s, p, off + i + 1);
        let _ = core.render_page_svg_native(pg);
        ren.push(ms(t));
        tot.push(ms(t0));
    }
    r.insert("ins_ms".into(), json!(med(&mut ins)));
    r.insert("ins_render_ms".into(), json!(med(&mut ren)));
    r.insert("ins_total_ms".into(), json!(med(&mut tot)));
    r.insert("ins_total_max_ms".into(), json!(tot.iter().cloned().fold(0.0, f64::max)));
    // 2) 지우기: 지우기 자체, 그 직후 repaginate_if_needed, 쪽 그리기
    let pages_before = core.page_count();
    let t = Instant::now();
    core.delete_text_native(s, p, off, 1).unwrap();
    r.insert("del_ms".into(), json!(ms(t)));
    let t = Instant::now();
    core.repaginate_if_needed();
    r.insert("del_repaginate_ms".into(), json!(ms(t)));
    let t = Instant::now();
    let _ = core.render_page_svg_native(caret_page(&core, s, p, off));
    r.insert("del_render_ms".into(), json!(ms(t)));
    r.insert("pages_after_del".into(), json!([pages_before, core.page_count()]));
    // 3) 굵게
    let t = Instant::now();
    let fr = core.apply_char_format_native(s, p, 0, 3, r#"{"bold":true}"#);
    r.insert("bold_ms".into(), json!(ms(t)));
    r.insert("bold_ok".into(), json!(fr.is_ok()));
    let t = Instant::now();
    core.repaginate_if_needed();
    r.insert("bold_repaginate_ms".into(), json!(ms(t)));
    let t = Instant::now();
    let _ = core.render_page_svg_native(caret_page(&core, s, p, off));
    r.insert("bold_render_ms".into(), json!(ms(t)));
    // 4) 묶음: 글자 10개를 한 호출로 / 배치 모드에서 10번 / 그냥 10번
    let t = Instant::now();
    core.insert_text_native(s, p, off, "가나다라마바사아자차").unwrap();
    r.insert("ins10_one_call_ms".into(), json!(ms(t)));
    let t = Instant::now();
    core.begin_batch_native().unwrap();
    for i in 0..10 {
        core.insert_text_native(s, p, off + i, "가").unwrap();
    }
    let t_in = ms(t);
    core.end_batch_native().unwrap();
    r.insert("ins10_batch_ms".into(), json!(ms(t)));
    r.insert("ins10_batch_inner_ms".into(), json!(t_in));
    let t = Instant::now();
    for i in 0..10 {
        core.insert_text_native(s, p, off + i, "가").unwrap();
    }
    r.insert("ins10_separate_ms".into(), json!(ms(t)));
    // 5) 쪽 SVG 전부 그리는 비용(바뀐 쪽 찾기를 해시로 할 때의 상한)
    if core.page_count() <= 400 {
        let t = Instant::now();
        let mut h = 0u64;
        for pg in 0..core.page_count() {
            if let Ok(svg) = core.render_page_svg_native(pg) {
                h = h.wrapping_add(svg.len() as u64);
            }
        }
        r.insert("all_pages_svg_ms".into(), json!(ms(t)));
        let _ = h;
    }
    std::fs::write(&outp, serde_json::to_string(&r).unwrap()).unwrap();
}
