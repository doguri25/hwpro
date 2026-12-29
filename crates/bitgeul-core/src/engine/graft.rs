//! 문단을 통째로 떠서 다른 자리나 다른 문서에 심기. 표 칸 복사(`table/clip.rs`)가 쓴다.
//!
//! 뜰 때([`Soil::take`]) 옮길 수 없는 것(각주·미주, 메모, 책갈피, 쪽에 매인 것)을 표지째 빼고 센다. 글과 모양, 안쪽 표, 그림, 도형, 글상자, 수식, 링크,
//! 누름틀은 그대로 있다. 심을 때([`Soil::plant`])는 떠 온 문단이 가리키는 번호를 모두 대상 문서의 것으로 바꾼다.
//!
//! - **모양은 [`Brush`]로 찾는다.** 같은 문서에서도 그사이 되돌리기로 모양 표가 줄었다가 다른 것이 그 번호에 놓였을 수 있어, 번호가 아니라 뜻을 견준다.
//!   없는 모양은 덧붙인다. 다른 문서에 없는 글꼴·글머리표·탭은 대상의 것을 두고 알린다(`EditResult.left_out`).
//! - 테두리·배경은 같은 정의를 찾고 없으면 덧붙인다. 다른 문서의 배경 그림은 옮기지 않는다.
//! - 그림은 같은 바이트가 이미 있으면 함께 쓰고, 없으면 문서에 담는다.
//! - 개체와 필드의 제 번호는 문서에서 하나뿐이어야 하므로 새로 매긴다. 연결선과 여러 문단에 걸친 필드의 끝은 새 번호를 따라간다.
//! - 차트와 OLE는 딸린 것이 많아 같은 문서에서만 옮긴다.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use rhwp::model::bin_data::{BinData, BinDataBytes, BinDataCompression, BinDataContent, BinDataStatus, BinDataType};
use rhwp::model::control::{Control, FieldType};
use rhwp::model::document::{DocInfo, Document};
use rhwp::model::image::Picture;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::raw_provenance::record_digest;
use rhwp::model::shape::{Caption, CommonObjAttr, DrawingObjAttr, ShapeObject};
use rhwp::model::style::{BorderFill, Fill};
use rhwp::DocumentCore;

use super::brush::{self, Brush};
use super::memo::is_memo;
use super::zone_make::close_slot;
use super::lift;
use crate::protocol::{Dropped, LeftOut};

/// `raw_ctrl_data`에서 개체의 제 번호가 놓인 자리.
const RAW_ID: std::ops::Range<usize> = 32..36;

/// 걷다가 만나는 것. 문단을 먼저 만나고, 그 안의 컨트롤은 문단이 바뀐 뒤의 것을 만난다.
enum Node<'a> {
    Para(&'a mut Paragraph),
    Control(&'a mut Control),
    /// 도형(묶음의 것까지). 묶음 안의 그림도 여기로 온다.
    Shape(&'a mut ShapeObject),
}

fn list(paras: &mut [Paragraph], f: &mut dyn FnMut(Node)) {
    for p in paras {
        f(Node::Para(p));
        for c in &mut p.controls {
            f(Node::Control(c));
            match c {
                Control::Table(t) => {
                    caption(&mut t.caption, f);
                    t.cells.iter_mut().for_each(|c| list(&mut c.paragraphs, f));
                }
                Control::Picture(p) => caption(&mut p.caption, f),
                Control::Shape(s) => shape(s, f),
                _ => {}
            }
        }
    }
}

fn caption(c: &mut Option<Caption>, f: &mut dyn FnMut(Node)) {
    if let Some(c) = c {
        list(&mut c.paragraphs, f);
    }
}

fn shape(s: &mut ShapeObject, f: &mut dyn FnMut(Node)) {
    f(Node::Shape(s));
    match s {
        ShapeObject::Group(g) => {
            caption(&mut g.caption, f);
            g.children.iter_mut().for_each(|s| shape(s, f));
        }
        ShapeObject::Picture(p) => caption(&mut p.caption, f),
        ShapeObject::Chart(c) => {
            caption(&mut c.caption, f);
            drawing(&mut c.drawing, f);
        }
        ShapeObject::Ole(o) => {
            caption(&mut o.caption, f);
            drawing(&mut o.drawing, f);
        }
        _ => {
            if let Some(d) = s.drawing_mut() {
                drawing(d, f);
            }
        }
    }
}

fn drawing(d: &mut DrawingObjAttr, f: &mut dyn FnMut(Node)) {
    caption(&mut d.caption, f);
    if let Some(b) = &mut d.text_box {
        list(&mut b.paragraphs, f);
    }
}

/// 차트나 OLE가 든 도형인가.
fn embeds(s: &ShapeObject) -> bool {
    match s {
        ShapeObject::Chart(_) | ShapeObject::Ole(_) => true,
        ShapeObject::Group(g) => g.children.iter().any(embeds),
        _ => false,
    }
}

/// 옮기는 컨트롤인가.
fn moves(c: &Control) -> bool {
    match c {
        // 글을 감싼 책갈피도 책갈피다. 이름이 문서에 하나뿐이어야 한다.
        Control::Field(f) => !is_memo(f) && f.field_type != FieldType::Bookmark,
        Control::Table(_)
        | Control::Picture(_)
        | Control::Shape(_)
        | Control::Equation(_)
        | Control::AutoNumber(_)
        | Control::Hyperlink(_)
        | Control::Ruby(_)
        | Control::CharOverlap(_)
        | Control::IndexMark(_)
        | Control::Form(_) => true,
        _ => false,
    }
}

/// 옮기지 않는 컨트롤을 문단에서 표지째 빼고 센다. 책갈피는 보이지 않는 표시라 세지 않는다. 표지의 자리를 모르는 메모가 있으면 컨트롤을 모두 뺀다.
fn clean(p: &mut Paragraph, dropped: &mut Dropped, stays: &dyn Fn(&Control) -> bool) {
    for i in (0..p.controls.len()).rev() {
        let c = &p.controls[i];
        if stays(c) {
            continue;
        }
        match c {
            Control::Footnote(_) | Control::Endnote(_) => dropped.notes += 1,
            Control::Shape(_) => dropped.others += 1,
            _ => {}
        }
        if let Control::Field(f) = c {
            let mark = f.field_type == FieldType::Bookmark;
            dropped.fields += u32::from(!mark);
            if mark && !p.field_ranges.iter().any(|r| r.control_idx == i) {
                // 뒤 문단에서 끝나는 책갈피의 시작. 끝은 `pair_ends`가 뺀다.
                close_slot(p, i);
            } else if lift::field(p, i).is_none() {
                *p = bare(p);
                return;
            }
        } else {
            close_slot(p, i);
        }
    }
}

/// 글과 글자 모양만 남긴 문단.
fn bare(p: &Paragraph) -> Paragraph {
    let mut out = Paragraph { para_shape_id: p.para_shape_id, style_id: p.style_id, raw_header_extra: p.raw_header_extra.clone(), ..Paragraph::default() };
    let first = p.char_shapes.first().map_or(0, |r| r.char_shape_id);
    out.char_shapes = vec![rhwp::model::paragraph::CharShapeRef { start_pos: 0, char_shape_id: first }];
    out.char_count = 1;
    out.insert_text_at(0, &p.text);
    for (a, b, id) in brush::runs(p, 0, p.text.chars().count() as u32) {
        if a < b {
            out.apply_char_shape_range(a as usize, b as usize, id);
        }
    }
    out.has_para_text = !out.text.is_empty();
    out
}

/// 떠 온 문단들이 가리키는 것: 그때의 모양 표와 그림.
#[derive(Debug)]
pub(super) struct Soil {
    info: DocInfo,
    pictures: HashMap<u16, (Arc<[u8]>, String)>,
}

/// 심으며 이 문서에 없어 뺀 것.
#[derive(Debug, Default)]
pub(super) struct Lost {
    pub left_out: Vec<LeftOut>,
    pub dropped: Dropped,
}

impl Soil {
    /// `paras`에서 옮길 수 없는 것을 빼고(`dropped`에 센다) 그것들이 가리키는 것을 함께 든다.
    pub fn take(core: &DocumentCore, paras: &mut [&mut Vec<Paragraph>], dropped: &mut Dropped) -> Soil {
        let doc = core.document();
        let mut ids = BTreeSet::new();
        for list_ in paras.iter_mut() {
            list(list_, &mut |node| match node {
                Node::Para(p) => {
                    clean(p, dropped, &moves);
                    // 여러 문단에 걸친 필드의 한쪽만 떠 온 것은 짝이 없다.
                    p.raw_break_type = 0;
                    p.column_type = Default::default();
                }
                Node::Control(Control::Picture(p)) => {
                    ids.insert(p.image_attr.bin_data_id);
                }
                Node::Control(_) => {}
                Node::Shape(s) => {
                    if let ShapeObject::Picture(p) = s {
                        ids.insert(p.image_attr.bin_data_id);
                    }
                    if let Some(i) = s.drawing().and_then(|d| d.fill.image.as_ref()) {
                        ids.insert(i.bin_data_id);
                    }
                }
            });
            pair_ends(list_);
        }
        let pictures = ids.into_iter().filter_map(|id| content(doc, id).map(|c| (id, (c.data.load_shared(), c.extension.clone())))).collect();
        let info = DocInfo { raw_stream: None, ..doc.doc_info.clone() };
        Soil { info, pictures }
    }

    /// 떠 온 문서의 모양 표가 그대로인가(뒤에 덧붙은 것은 괜찮다). 되돌리면 모양 표가 줄고 그 번호에 다른 모양이 놓일 수 있다.
    pub fn still(&self, core: &DocumentCore) -> bool {
        fn kept<T: std::fmt::Debug>(was: &[T], now: &[T]) -> bool {
            now.len() >= was.len() && was.iter().zip(now).all(|(a, b)| format!("{a:?}") == format!("{b:?}"))
        }
        let (was, now) = (&self.info, &core.document().doc_info);
        kept(&was.border_fills, &now.border_fills) && kept(&was.para_shapes, &now.para_shapes) && kept(&was.char_shapes, &now.char_shapes)
    }

    /// 떠 온 때의 테두리·배경 정의.
    pub fn border(&self, id: u16) -> Option<&BorderFill> {
        usize::from(id).checked_sub(1).and_then(|i| self.info.border_fills.get(i))
    }

    /// `paras`(뜬 문단의 사본)의 번호를 모두 `core`의 것으로 바꾼다. `here`는 떠 온 그 문서인가, `base`는 없는 모양을 지을 바탕(글자, 문단 모양)이다.
    ///
    /// `above`는 받은 파일이 쓴 가장 큰 필드 번호다. 새 필드는 그보다 큰 번호를 받는다: 그사이 지운 필드의 번호를 다시 쓰면 저장이 새 필드로 보지 않는다.
    pub fn plant(&self, core: &mut DocumentCore, here: bool, above: u32, base: (u32, u16), paras: &mut [&mut Vec<Paragraph>], lost: &mut Lost) {
        let mut work = Planting {
            soil: self,
            here,
            base,
            chars: HashMap::new(),
            shapes: HashMap::new(),
            borders: HashMap::new(),
            bins: HashMap::new(),
            ids: Ids::of(core.document()),
            above,
            subjects: HashMap::new(),
            fields: HashMap::new(),
        };
        for list_ in paras.iter_mut() {
            list(list_, &mut |node| work.node(core, node, lost));
        }
        for list_ in paras.iter_mut() {
            list(list_, &mut |node| work.reconnect(node));
        }
    }

    /// 테두리·배경 하나를 `core`에서 찾거나 덧붙인 번호.
    pub fn plant_border(&self, core: &mut DocumentCore, here: bool, id: u16, lost: &mut Lost) -> u16 {
        let Some(want) = self.border(id) else { return if here { id } else { 0 } };
        let mut want = BorderFill { raw_data: None, ..want.clone() };
        if !here && want.fill.image.is_some() {
            want.fill = Fill::default();
            note(&mut lost.left_out, LeftOut::Border);
        }
        let info = &mut core.document_mut().doc_info;
        let own = usize::from(id).checked_sub(1).filter(|i| *i < info.border_fills.len());
        let same = |b: &BorderFill| BorderFill { raw_data: None, ..b.clone() } == want;
        if let Some(i) = own.filter(|i| same(&info.border_fills[*i])).or_else(|| info.border_fills.iter().position(same)) {
            return i as u16 + 1;
        }
        let Ok(id) = u16::try_from(info.border_fills.len() + 1) else { return 0 };
        info.border_fills.push(want);
        info.raw_stream_dirty = true;
        id
    }
}

fn note(list: &mut Vec<LeftOut>, what: LeftOut) {
    if !list.contains(&what) {
        list.push(what);
    }
}

/// 여러 문단에 걸친 필드의 시작만 또는 끝만 있으면 뺀다.
fn pair_ends(paras: &mut [Paragraph]) {
    let mut begins = HashSet::new();
    let mut ends = HashSet::new();
    list(paras, &mut |node| {
        if let Node::Para(p) = node {
            for (i, c) in p.controls.iter().enumerate() {
                if let Control::Field(f) = c {
                    if !p.field_ranges.iter().any(|r| r.control_idx == i) {
                        begins.insert(f.field_id);
                    }
                }
            }
            ends.extend(p.orphan_field_ends.iter().map(|e| e.begin_id_ref));
        }
    });
    if begins == ends {
        return;
    }
    list(paras, &mut |node| {
        if let Node::Para(p) = node {
            for i in (0..p.controls.len()).rev() {
                let alone = matches!(&p.controls[i], Control::Field(f) if !ends.contains(&f.field_id)) && !p.field_ranges.iter().any(|r| r.control_idx == i);
                if alone {
                    close_slot(p, i);
                }
            }
            if p.orphan_field_ends.iter().any(|e| !begins.contains(&e.begin_id_ref)) {
                *p = bare(p);
            }
        }
    });
}

/// 묶음 번호(1부터)가 가리키는 그림.
fn content(doc: &Document, id: u16) -> Option<&BinDataContent> {
    let i = usize::from(id.checked_sub(1)?);
    doc.bin_data_content.get(i).or_else(|| doc.bin_data_content.iter().find(|c| c.id == id))
}

/// 문서에서 쓰는 개체·필드·문단의 제 번호와, 다음에 줄 번호.
struct Ids {
    used: HashSet<u32>,
    next: u32,
}

/// 연결선이 도형을 가리킬 때 쓰는 다른 이름(rhwp `subject_alias`와 같다).
fn alias(id: u32) -> u32 {
    if id == 0 { 0 } else { (id & 0x3fff_ffff) + 1 }
}

impl Ids {
    fn of(doc: &Document) -> Ids {
        fn common(used: &mut HashSet<u32>, c: &CommonObjAttr) {
            used.extend([c.instance_id, alias(c.instance_id)]);
        }
        fn object(used: &mut HashSet<u32>, s: &ShapeObject) {
            common(used, s.common());
            used.extend(s.drawing().map(|d| d.inst_id));
            match s {
                ShapeObject::Picture(p) => {
                    used.insert(p.instance_id);
                }
                ShapeObject::Group(g) => g.children.iter().for_each(|s| object(used, s)),
                _ => {}
            }
        }
        let mut used = HashSet::from([0]);
        crate::preserve::unpen::each(doc, &mut |p: &Paragraph| {
            used.extend(p.raw_header_extra.get(6..10).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes));
            for c in &p.controls {
                match c {
                    Control::Table(t) => common(&mut used, &t.common),
                    Control::Equation(e) => common(&mut used, &e.common),
                    Control::Form(f) => common(&mut used, &f.common),
                    Control::Picture(p) => {
                        common(&mut used, &p.common);
                        used.insert(p.instance_id);
                    }
                    Control::Shape(s) => object(&mut used, s),
                    Control::Field(f) => {
                        used.insert(f.field_id);
                    }
                    Control::Footnote(n) => {
                        used.insert(n.instance_id);
                    }
                    Control::Endnote(n) => {
                        used.insert(n.instance_id);
                    }
                    _ => {}
                }
            }
        });
        Ids { used, next: 1 }
    }

    fn fresh(&mut self) -> u32 {
        loop {
            let id = self.next;
            self.next = self.next.wrapping_add(1).max(1);
            if !self.used.contains(&id) && !self.used.contains(&alias(id)) {
                self.used.extend([id, alias(id)]);
                return id;
            }
        }
    }

    /// `last`보다 큰 번호 가운데 처음 비어 있는 것. 끝까지 찼으면 아무 빈 번호나 준다.
    fn after(&mut self, last: &mut u32) -> u32 {
        while let Some(id) = last.checked_add(1) {
            *last = id;
            if self.used.insert(id) {
                return id;
            }
        }
        self.fresh()
    }

    /// 번호가 있던 것이면 새 번호를 준다.
    fn renew(&mut self, id: &mut u32) {
        if *id != 0 {
            *id = self.fresh();
        }
    }
}

/// 새로 놓는 도형의 앞뒤 차례와 제 번호 둘(개체의 것, 그림 요소의 것): 문서의 어느 개체보다 앞에 오고, 어느 번호와도 겹치지 않는다.
pub(super) fn next_object(doc: &Document) -> (i32, [u32; 2]) {
    let mut top = 0;
    crate::preserve::unpen::each(doc, &mut |p: &Paragraph| {
        top = p.controls.iter().filter_map(super::band::common).map(|c| c.z_order).fold(top, i32::max);
    });
    // 한글은 개체의 번호에 이 비트를 세운다.
    let mut ids = Ids::of(doc);
    ids.next = 0x4000_0001;
    (top.saturating_add(1), [ids.fresh(), ids.fresh()])
}

struct Planting<'a> {
    soil: &'a Soil,
    here: bool,
    base: (u32, u16),
    chars: HashMap<u32, u32>,
    shapes: HashMap<u16, u16>,
    borders: HashMap<u16, u16>,
    bins: HashMap<u16, u16>,
    ids: Ids,
    /// 마지막에 쓴 필드 번호.
    above: u32,
    /// 연결선이 가리키는 도형, 여러 문단에 걸친 필드의 시작: 옛 번호 → 새 번호.
    subjects: HashMap<u32, u32>,
    fields: HashMap<u32, u32>,
}

impl Planting<'_> {
    fn brush(&self, char_id: u32, para_id: u16) -> Option<Brush> {
        let b = brush::of(&self.soil.info, char_id, para_id)?;
        Some(if self.here { b } else { b.away() })
    }

    fn char_id(&mut self, core: &mut DocumentCore, id: u32, lost: &mut Lost) -> u32 {
        if let Some(new) = self.chars.get(&id) {
            return *new;
        }
        let new = self.brush(id, 0).map_or(self.base.0, |b| {
            b.missing(core, true, false).into_iter().for_each(|x| note(&mut lost.left_out, x));
            b.chars_in(core, self.base.0)
        });
        self.chars.insert(id, new);
        new
    }

    fn para_id(&mut self, core: &mut DocumentCore, id: u16, lost: &mut Lost) -> u16 {
        if let Some(new) = self.shapes.get(&id) {
            return *new;
        }
        let new = self.brush(0, id).map_or(self.base.1, |b| {
            b.missing(core, false, true).into_iter().for_each(|x| note(&mut lost.left_out, x));
            b.paras_in(core, self.base.1)
        });
        self.shapes.insert(id, new);
        new
    }

    fn border(&mut self, core: &mut DocumentCore, id: &mut u16, lost: &mut Lost) {
        if *id != 0 {
            *id = *self.borders.entry(*id).or_insert_with(|| self.soil.plant_border(core, self.here, *id, lost));
        }
    }

    /// 같은 이름의 스타일. 없으면 바탕글.
    fn style(&self, core: &DocumentCore, id: u8) -> u8 {
        let name = |info: &DocInfo, i: usize| info.styles.get(i).map(|s| (s.local_name.clone(), s.style_type));
        let info = &core.document().doc_info;
        let want = name(&self.soil.info, usize::from(id));
        if want.is_none() || name(info, usize::from(id)) == want {
            return id;
        }
        (0..info.styles.len()).find(|i| name(info, *i) == want).and_then(|i| u8::try_from(i).ok()).unwrap_or(0)
    }

    fn bin(&mut self, core: &mut DocumentCore, id: &mut u16) {
        if *id == 0 {
            return;
        }
        if let Some(new) = self.bins.get(id) {
            *id = *new;
            return;
        }
        let old = *id;
        *id = self.soil.pictures.get(&old).map_or(if self.here { old } else { 0 }, |(bytes, ext)| store(core.document_mut(), old, bytes, ext));
        self.bins.insert(old, *id);
    }

    fn common(&mut self, c: &mut CommonObjAttr) {
        let old = c.instance_id;
        self.ids.renew(&mut c.instance_id);
        self.subject(old, c.instance_id);
    }

    fn subject(&mut self, old: u32, new: u32) {
        if old != 0 {
            self.subjects.insert(old, new);
            self.subjects.entry(alias(old)).or_insert(new);
        }
    }

    /// 받은 바이트를 함께 지닌 개체의 제 번호. 그 바이트가 지금 값과 같은 것이면 거기에도 적고 다시 봉한다.
    fn common_raw(&mut self, c: &mut CommonObjAttr, raw: &mut [u8], seal: &mut Option<[u8; 32]>) {
        let good = seal.is_some_and(|s| s == record_digest(c));
        self.common(c);
        if let Some(slot) = raw.get_mut(RAW_ID) {
            slot.copy_from_slice(&c.instance_id.to_le_bytes());
        }
        if good {
            *seal = Some(record_digest(c));
        }
    }

    fn picture(&mut self, core: &mut DocumentCore, p: &mut Picture) {
        self.bin(core, &mut p.image_attr.bin_data_id);
        self.common(&mut p.common);
        self.ids.renew(&mut p.instance_id);
        if let Some(raw) = p.raw_picture_extra.get_mut(1..5) {
            raw.copy_from_slice(&p.instance_id.to_le_bytes());
        }
    }

    fn node(&mut self, core: &mut DocumentCore, node: Node, lost: &mut Lost) {
        match node {
            Node::Para(p) => {
                if !self.here {
                    let had = lost.dropped.others;
                    clean(p, &mut lost.dropped, &|c| !matches!(c, Control::Shape(s) if embeds(s)));
                    if lost.dropped.others > had {
                        note(&mut lost.left_out, LeftOut::Object);
                    }
                }
                p.para_shape_id = self.para_id(core, p.para_shape_id, lost);
                p.style_id = self.style(core, p.style_id);
                for r in &mut p.char_shapes {
                    r.char_shape_id = self.char_id(core, r.char_shape_id, lost);
                }
                if let Some(raw) = p.raw_header_extra.get_mut(6..10) {
                    if raw.iter().any(|b| *b != 0) {
                        raw.copy_from_slice(&self.ids.fresh().to_le_bytes());
                    }
                }
                p.source_line_seg_vertical_pos = None;
                p.layout_stored_first_origin = None;
            }
            Node::Control(c) => match c {
                Control::Table(t) => {
                    self.border(core, &mut t.border_fill_id, lost);
                    t.zones.iter_mut().for_each(|z| self.border(core, &mut z.border_fill_id, lost));
                    t.cells.iter_mut().for_each(|c| self.border(core, &mut c.border_fill_id, lost));
                    self.common_raw(&mut t.common, &mut t.raw_ctrl_data, &mut t.raw_ctrl_seal);
                }
                Control::Equation(e) => self.common_raw(&mut e.common, &mut e.raw_ctrl_data, &mut e.raw_ctrl_seal),
                Control::Form(f) => self.common(&mut f.common),
                Control::Picture(p) => self.picture(core, p),
                Control::CharOverlap(o) => {
                    for id in &mut o.char_shape_ids {
                        if (*id as usize) < self.soil.info.char_shapes.len() {
                            *id = self.char_id(core, *id, lost);
                        }
                    }
                }
                Control::Field(f) => {
                    let old = f.field_id;
                    f.field_id = self.ids.after(&mut self.above);
                    self.fields.insert(old, f.field_id);
                }
                _ => {}
            },
            Node::Shape(s) => {
                if let ShapeObject::Picture(p) = s {
                    return self.picture(core, p);
                }
                let old = s.common().instance_id;
                self.common(s.common_mut());
                if let Some(d) = s.drawing_mut() {
                    let was = d.inst_id;
                    self.ids.renew(&mut d.inst_id);
                    if d.inst_id != 0 {
                        self.subject(was, d.inst_id);
                        self.subject(old, d.inst_id);
                    }
                    if let Some(i) = d.fill.image.as_mut() {
                        self.bin(core, &mut i.bin_data_id);
                    }
                }
            }
        }
    }

    fn reconnect(&self, node: Node) {
        match node {
            Node::Para(p) => {
                for e in &mut p.orphan_field_ends {
                    e.begin_id_ref = self.fields.get(&e.begin_id_ref).copied().unwrap_or(e.begin_id_ref);
                }
            }
            Node::Shape(ShapeObject::Line(l)) => {
                if let Some(c) = &mut l.connector {
                    for id in [&mut c.start_subject_id, &mut c.end_subject_id] {
                        // 함께 떠 오지 않은 도형에 붙어 있던 끝은 떼어 놓는다.
                        *id = self.subjects.get(id).copied().unwrap_or(0);
                    }
                }
            }
            _ => {}
        }
    }
}

/// 같은 바이트가 문서에 있으면 그 번호, 없으면 담고 새 번호(rhwp `register_embedded_bin_data`와 같다). `own`은 떠 온 문서에서의 번호.
fn store(doc: &mut Document, own: u16, bytes: &Arc<[u8]>, ext: &str) -> u16 {
    let same = |c: &BinDataContent| c.extension.eq_ignore_ascii_case(ext) && *c.data.load_shared() == **bytes;
    if content(doc, own).is_some_and(same) {
        return own;
    }
    if let Some(i) = doc.bin_data_content.iter().position(same) {
        return i as u16 + 1;
    }
    let ids = doc.bin_data_content.iter().map(|c| c.id).chain(doc.doc_info.bin_data_list.iter().map(|b| b.storage_id));
    let storage_id = ids.max().unwrap_or(0).saturating_add(1);
    doc.bin_data_content.push(BinDataContent { id: storage_id, data: BinDataBytes::from_shared(bytes.clone()), extension: ext.to_string() });
    doc.doc_info.bin_data_list.push(BinData {
        raw_data: None,
        attr: 0x0101,
        data_type: BinDataType::Embedding,
        compression: BinDataCompression::Default,
        status: BinDataStatus::Success,
        abs_path: None,
        rel_path: None,
        storage_id,
        extension: Some(ext.to_string()),
    });
    doc.doc_info.raw_stream = None;
    doc.bin_data_content.len() as u16
}
