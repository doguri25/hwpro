//! 질문 6: 편집 API, 편집 시간(증분 여부), 위치 찾기·커서·선택 기하, 서식·표·그림, 되돌리기.
//! 사용: cargo run --release --bin q6_edit -- <파일>
use rhwp::document_core::native_interaction::{NativeTextPosition, NativeTextSelection};
use rhwp::native_host::editor::NativeEditor;
use rhwp::native_host::NativeDocumentSession;
use rhwp::DocumentCore;
use std::time::Instant;

fn ms(t: Instant) -> String {
    format!("{:.1}ms", t.elapsed().as_secs_f64() * 1e3)
}
fn short<E: std::fmt::Display>(r: Result<String, E>) -> String {
    match r {
        Ok(s) => s.chars().take(160).collect(),
        Err(e) => format!("ERR {e}"),
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let bytes = std::fs::read(&path).unwrap();
    let mut doc = DocumentCore::from_bytes(&bytes).unwrap();
    let paras = &doc.document().sections[0].paragraphs;
    let cand: Vec<usize> = (0..paras.len()).filter(|&i| paras[i].text.chars().count() > 5 && paras[i].controls.is_empty()).collect();
    let pi = cand[cand.len() / 2];
    println!("쪽 {} / 문단 {} / 대상 문단 {pi}", doc.page_count(), paras.len());

    // 1) 글자 넣기 반복: 첫 호출과 이어지는 호출 시간
    for i in 0..5 {
        let t = Instant::now();
        let r = doc.insert_text_native(0, pi, 2 + i, "가");
        println!("insert_text_native #{i}: {} {}", ms(t), short(r));
    }
    let t = Instant::now();
    println!("delete_text_native: {} {}", ms(t), short(doc.delete_text_native(0, pi, 2, 5)));

    // 2) 편집 뒤 쪽 다시 그리기 (캐시 무효화 범위)
    let t = Instant::now();
    let _ = doc.render_page_svg_native(0);
    println!("편집 뒤 0쪽 SVG: {}", ms(t));
    let t = Instant::now();
    let _ = doc.render_page_svg_native(0);
    println!("같은 쪽 재호출: {}", ms(t));

    // 3) 위치 찾기·커서·선택
    let t = Instant::now();
    println!("get_cursor_rect_native: {} {}", ms(t), short(doc.get_cursor_rect_native(0, pi, 3)));
    let cur: serde_json::Value = serde_json::from_str(&doc.get_cursor_rect_native(0, pi, 3).unwrap()).unwrap();
    let (pg, x, y) = (cur["pageIndex"].as_u64().unwrap_or(0) as u32, cur["x"].as_f64().unwrap_or(100.0), cur["y"].as_f64().unwrap_or(100.0) + 2.0);
    let t = Instant::now();
    println!("hit_test_native({pg},{x:.1},{y:.1}): {} {}", ms(t), short(doc.hit_test_native(pg, x, y)));
    let pos = NativeTextPosition { section: 0, paragraph: pi as u32, scalar_offset: 1, cell_path: vec![] };
    let pos2 = NativeTextPosition { section: 0, paragraph: pi as u32 + 2, scalar_offset: 3, cell_path: vec![] };
    let sel = NativeTextSelection { anchor: pos.clone(), focus: pos2.clone() };
    println!("native_hit_test: {:?}", doc.native_hit_test(pg, x, y).map(|h| format!("{:?}", h.position)).map_err(|e| format!("{e:?}")));
    println!("native_caret_rect: {:?}", doc.native_caret_rect(&pos).map(|c| format!("{c:?}")).map_err(|e| format!("{e:?}")));
    println!("native_selection_rects: {:?}", doc.native_selection_rects(&sel).map(|v| format!("{}개 첫 {:?}", v.len(), v.first())).map_err(|e| format!("{e:?}")));

    // 4) 서식
    let t = Instant::now();
    println!("apply_char_format_native(bold): {} {}", ms(t), short(doc.apply_char_format_native(0, pi, 0, 4, r#"{"bold":true}"#)));
    let t = Instant::now();
    println!("apply_para_format_native(center): {} {}", ms(t), short(doc.apply_para_format_native(0, pi, r#"{"alignment":"center"}"#)));

    // 5) 표 칸 글자: 첫 표를 찾는다
    let mut table = None;
    for (p, para) in doc.document().sections[0].paragraphs.iter().enumerate() {
        for (c, ctrl) in para.controls.iter().enumerate() {
            if matches!(ctrl, rhwp::model::control::Control::Table(_)) {
                table = Some((p, c));
                break;
            }
        }
        if table.is_some() { break; }
    }
    if let Some((p, c)) = table {
        let t = Instant::now();
        println!("insert_text_in_cell_native(문단{p}, 표{c}, 칸0): {} {}", ms(t), short(doc.insert_text_in_cell_native(0, p, c, 0, 0, 0, "표")));
    } else {
        println!("표 없음");
    }

    // 6) 그림 넣기 (1x1 PNG)
    let png: &[u8] = &[137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,1,0,0,0,1,8,6,0,0,0,31,21,196,137,0,0,0,13,73,68,65,84,120,156,99,248,15,4,0,9,251,3,253,227,85,242,156,0,0,0,0,73,69,78,68,174,66,96,130];
    let t = Instant::now();
    println!("insert_picture_native: {} {}", ms(t), short(doc.insert_picture_native(0, pi, 1, &[], png, 7200, 7200, 1, 1, "png", "", None, None)));
    println!("편집 뒤 쪽 수: {}", doc.page_count());

    // 7) 고수준 편집기(NativeEditor): 선택 교체·되돌리기
    let session = NativeDocumentSession::open_bytes(&bytes, None).unwrap();
    let mut ed = NativeEditor::new(session, NativeTextSelection { anchor: pos.clone(), focus: pos.clone() }).unwrap();
    let rev = ed.session().revision();
    let t = Instant::now();
    let out = ed.replace_selection(rev, "한");
    println!("NativeEditor.replace_selection: {} {:?}", ms(t), out.as_ref().map(|o| (o.revision, o.document_changed)).map_err(|e| e.to_string()));
    let rev = ed.session().revision();
    let t = Instant::now();
    println!("NativeEditor.undo: {} {:?} can_redo={}", ms(t), ed.undo(rev).map(|o| o.revision).map_err(|e| e.to_string()), ed.can_redo());
    let rev = ed.session().revision();
    let t = Instant::now();
    let c = ed.begin_composition(rev);
    println!("begin_composition: {} {:?}", ms(t), c.map(|o| o.composition_id).map_err(|e| e.to_string()));
}
