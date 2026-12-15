//! 질문 3·4·5: 쪽 정보, SVG 한 쪽, 그리기 목록(PageLayerTree), PDF 내보내기, 글꼴 계획.
//! 사용: cargo run --release --bin q3_render -- <파일> [쪽번호]
use rhwp::DocumentCore;
use std::time::Instant;

fn count(h: &str, n: &str) -> usize {
    h.matches(n).count()
}

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let page: u32 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let out = std::path::Path::new("out");
    std::fs::create_dir_all(out).unwrap();
    let stem = std::path::Path::new(&path).file_stem().unwrap().to_string_lossy().to_string();
    let bytes = std::fs::read(&path).unwrap();

    let t = Instant::now();
    let doc = DocumentCore::from_bytes(&bytes).expect("open");
    println!("open: {:.1}ms, pages={}", t.elapsed().as_secs_f64() * 1e3, doc.page_count());
    println!("page_info[{page}]: {}", doc.get_page_info_native(page).unwrap());

    // SVG (첫 호출 = 조판 포함, 두 번째 = 캐시)
    let t = Instant::now();
    let svg = doc.render_page_svg_native(page);
    let svg_ms = t.elapsed().as_secs_f64() * 1e3;
    match &svg {
        Ok(svg) => {
            let t = Instant::now();
            let _ = doc.render_page_svg_native(page).unwrap();
            println!(
                "svg: {:.1}ms (재호출 {:.1}ms), {}B, <text {} <path {} <use {} <image {} font-family= {} @font-face {} <glyph {}",
                svg_ms,
                t.elapsed().as_secs_f64() * 1e3,
                svg.len(),
                count(svg, "<text"),
                count(svg, "<path"),
                count(svg, "<use"),
                count(svg, "<image"),
                count(svg, "font-family="),
                count(svg, "@font-face"),
                count(svg, "<glyph")
            );
            let fams: std::collections::BTreeSet<String> = svg
                .split("font-family=\"")
                .skip(1)
                .map(|s| s.split('"').next().unwrap_or("").to_string())
                .collect();
            println!("svg font-family 값: {:?}", fams.iter().take(6).collect::<Vec<_>>());
            std::fs::write(out.join(format!("{stem}_p{page}.svg")), svg).unwrap();
        }
        Err(e) => println!("svg 실패: {e}"),
    }

    // 그리기 목록 (구조체와 JSON)
    let t = Instant::now();
    match doc.build_page_layer_tree(page) {
        Ok(tree) => println!(
            "layer_tree(struct): {:.1}ms, page {}x{}",
            t.elapsed().as_secs_f64() * 1e3,
            tree.page_width,
            tree.page_height
        ),
        Err(e) => println!("layer_tree 실패: {e}"),
    }
    let t = Instant::now();
    match doc.get_page_layer_tree_native(page) {
        Ok(j) => {
            println!("layer_tree(json): {:.1}ms, {}B", t.elapsed().as_secs_f64() * 1e3, j.len());
            std::fs::write(out.join(format!("{stem}_p{page}_layers.json")), &j).unwrap();
        }
        Err(e) => println!("layer_tree json 실패: {e}"),
    }

    // PDF (SVG→PDF 경로, Skia 불필요)
    let t = Instant::now();
    match doc.render_pages_pdf_native(&[page]) {
        Ok(pdf) => {
            let s = String::from_utf8_lossy(&pdf);
            println!(
                "pdf(1쪽, svg2pdf): {:.1}ms {}B, /FontFile {} /Type0 {} BT {} /ToUnicode {}",
                t.elapsed().as_secs_f64() * 1e3,
                pdf.len(),
                count(&s, "/FontFile"),
                count(&s, "/Type0"),
                count(&s, "BT"),
                count(&s, "/ToUnicode")
            );
            std::fs::write(out.join(format!("{stem}_p{page}.pdf")), &pdf).unwrap();
        }
        Err(e) => println!("pdf 실패: {e}"),
    }
    let t = Instant::now();
    match if std::env::var("SKIP_FULL").is_ok() { Err(rhwp::HwpError::RenderError("SKIP_FULL".into())) } else { doc.render_document_pdf_native() } {
        Ok(pdf) => {
            println!("pdf(전체 {}쪽): {:.1}ms {}B", doc.page_count(), t.elapsed().as_secs_f64() * 1e3, pdf.len());
            std::fs::write(out.join(format!("{stem}_all.pdf")), &pdf).unwrap();
        }
        Err(e) => println!("pdf 전체 실패: {e}"),
    }

    #[cfg(feature = "skia")]
    {
        let t = Instant::now();
        match doc.render_page_png_native(page) {
            Ok(png) => {
                println!("png(skia): {:.1}ms {}B", t.elapsed().as_secs_f64() * 1e3, png.len());
                std::fs::write(out.join(format!("{stem}_p{page}.png")), &png).unwrap();
            }
            Err(e) => println!("png 실패: {e}"),
        }
        let t = Instant::now();
        match doc.render_document_pdf_direct_native() {
            Ok(pdf) => {
                let s = String::from_utf8_lossy(&pdf);
                println!(
                    "pdf(skia direct): {:.1}ms {}B /FontFile {} /ToUnicode {}",
                    t.elapsed().as_secs_f64() * 1e3,
                    pdf.len(),
                    count(&s, "/FontFile"),
                    count(&s, "/ToUnicode")
                );
                std::fs::write(out.join(format!("{stem}_skia.pdf")), &pdf).unwrap();
            }
            Err(e) => println!("pdf direct 실패: {e}"),
        }
    }

    // 글꼴: 문서가 요구하는 글꼴과 현재 환경
    let plan = doc.get_document_font_selection_plan();
    println!("font_plan: {}", &plan.chars().take(600).collect::<String>());
}
