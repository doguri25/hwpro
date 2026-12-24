//! 문서 사본(`save_snapshot_native`) 하나가 차지하는 메모리의 어림. 되돌리기 기록이 사본을 몇 개까지 들지(`history::snapshot_cap`)를
//! 정한다.
//!
//! 받은 파일의 길이로는 알 수 없다: 그림은 파일의 대부분이어도 사본이 원본을 함께 가리키고(`BinDataBytes::Lazy`), 글과 표는 압축돼 있다가
//! 몇 배로 풀린다. 그래서 문단과 표를 걸으며 센다. 잰 값과 견주는 시험은 `tests/copy_weight.rs`다.

use std::mem::size_of;

use rhwp::model::bin_data::BinDataBytes;
use rhwp::model::control::Control;
use rhwp::model::document::{Document, SectionDef};
use rhwp::model::paragraph::{CharShapeRef, LineSeg, Paragraph};
use rhwp::model::shape::{Caption, ShapeObject};
use rhwp::model::table::{Cell, Table};

/// 할당 하나에 할당기가 덧붙이는 것.
const BLOCK: usize = 16;
/// 따로 세지 않는 컨트롤이나 모양 하나의 어림.
const OTHER: usize = 256;
/// 문서마다 드는 자잘한 것(이름, 모양 색인 따위).
const FIXED: usize = 16 << 10;

/// 문서 사본 하나의 바이트 수.
pub(crate) fn copy_of(d: &Document) -> usize {
    let pairs = |v: &[(String, Vec<u8>)]| v.iter().map(|(name, data)| name.len() + data.len() + 2 * BLOCK).sum::<usize>();
    let bins = d.bin_data_content.iter().map(|b| OTHER + if let BinDataBytes::Loaded(v) = &b.data { v.len() } else { 0 }).sum::<usize>();
    let info = &d.doc_info;
    let fonts = info.font_faces.iter().map(Vec::len).sum::<usize>();
    let listed = info.char_shapes.len() + info.para_shapes.len() + info.border_fills.len() + info.styles.len() + info.tab_defs.len() + info.bin_data_list.len() + fonts;
    let numbered = info.numberings.iter().map(size_of_val).sum::<usize>() + info.bullets.iter().map(size_of_val).sum::<usize>();
    let records = info.extra_records.iter().map(|r| r.data.len() + 3 * BLOCK).sum::<usize>();
    let preview = d.preview.as_ref().and_then(|p| p.image.as_ref()).map_or(0, |i| i.data.len());
    let raw = info.raw_stream.as_ref().map_or(0, Vec::len);
    let sections = d.sections.iter().map(|s| {
        let tail = s.trailing_lists.iter().flat_map(|t| &t.records).map(|r| r.data.len() + 3 * BLOCK).sum::<usize>();
        s.raw_stream.as_ref().map_or(0, Vec::len) + tail + section_def(&s.section_def) + paras(&s.paragraphs)
    });
    FIXED + size_of::<Document>() + raw + listed * OTHER + numbered + records + preview + bins + pairs(&d.extra_streams) + pairs(&d.hwpx_aux_entries) + sections.sum::<usize>()
}

fn paras<'p>(list: impl IntoIterator<Item = &'p Paragraph>) -> usize {
    list.into_iter().map(para).sum()
}

fn para(p: &Paragraph) -> usize {
    let vecs = [
        p.text.len(),
        p.char_offsets.len() * size_of::<u32>(),
        p.char_shapes.len() * size_of::<CharShapeRef>(),
        p.line_segs.len() * size_of::<LineSeg>(),
        p.controls.len() * size_of::<Control>(),
        p.tab_extended.len() * 14,
        p.range_tags.len() * 12,
        p.raw_header_extra.len(),
        p.ctrl_data_records.iter().map(|r| 24 + r.as_ref().map_or(0, Vec::len)).sum(),
    ];
    size_of::<Paragraph>() + vecs.iter().filter(|&&n| n > 0).map(|n| n + BLOCK).sum::<usize>() + p.controls.iter().map(control).sum::<usize>()
}

fn control(c: &Control) -> usize {
    match c {
        Control::Table(t) => {
            let cells = t.cells.iter().map(|c| size_of::<Cell>() + BLOCK + c.raw_list_extra.len() + paras(&c.paragraphs));
            size_of::<Table>() + t.cell_grid.len() * size_of::<Option<usize>>() + t.raw_ctrl_data.len() + caption(&t.caption) + cells.sum::<usize>()
        }
        Control::Shape(s) => size_of::<ShapeObject>() + shape(s),
        Control::Picture(p) => size_of_val(&**p) + OTHER + caption(&p.caption),
        Control::Header(h) => OTHER + paras(&h.paragraphs),
        Control::Footer(f) => OTHER + paras(&f.paragraphs),
        Control::Footnote(n) => OTHER + paras(&n.paragraphs),
        Control::Endnote(n) => OTHER + paras(&n.paragraphs),
        Control::HiddenComment(h) => OTHER + paras(&h.paragraphs),
        Control::SectionDef(d) => size_of::<SectionDef>() + section_def(d),
        Control::Equation(e) => size_of_val(&**e) + OTHER,
        Control::Form(f) => size_of_val(&**f) + OTHER,
        _ => OTHER,
    }
}

fn section_def(d: &SectionDef) -> usize {
    OTHER + d.master_pages.iter().map(|m| size_of_val(m) + paras(&m.paragraphs)).sum::<usize>()
}

fn shape(s: &ShapeObject) -> usize {
    let own = match s {
        ShapeObject::Group(g) => g.children.iter().map(|c| size_of::<ShapeObject>() + shape(c)).sum::<usize>() + caption(&g.caption),
        ShapeObject::Picture(p) => size_of_val(&**p) + caption(&p.caption),
        ShapeObject::Chart(c) => size_of_val(&**c) + caption(&c.caption),
        ShapeObject::Ole(o) => size_of_val(&**o) + caption(&o.caption),
        _ => 0,
    };
    let drawn = s.drawing().map_or(0, |d| caption(&d.caption) + d.text_box.as_ref().map_or(0, |t| paras(&t.paragraphs)));
    OTHER + own + drawn
}

fn caption(c: &Option<Caption>) -> usize {
    c.as_ref().map_or(0, |c| paras(&c.paragraphs))
}
