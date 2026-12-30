//! 화면 문서를 여느 hwpx로 다듬을 때 진짜 링크를 건다.
//!
//! rhwp의 링크 명령은 하나를 걸 때마다 그 문단을 베끼고 줄을 다시 짜며 문서의 모양을 모두 다시 푼다. 한 문단이나 한 표에 링크가 몰리면 수의
//! 제곱으로 느려진다. 화면 문서에는 줄 배치가 없고 표지는 너비가 없으므로, 여느 문단에는 표지를 한꺼번에 끼우고 그 뒤에 있는 것들의 자리만 민다.
//! 그림처럼 다른 것이 든 문단은 rhwp의 명령에 맡긴다.

use std::collections::BTreeMap;

use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::hyperlink::{bookmark_command, destination_command};
use rhwp::model::hyperlink_format::OriginalFormat;
use rhwp::model::paragraph::{FieldRange, Paragraph};
use rhwp::model::style::CharShape;
use rhwp::parser::tags;
use rhwp::DocumentCore;

use super::bare::para_mut;

/// 걸 링크 하나.
#[derive(Debug, Clone)]
pub(crate) struct Link {
    pub at: HyperlinkTarget,
    /// 글자 `[from, to)`.
    pub from: usize,
    pub to: usize,
    /// 주소나 `#책갈피`. 책갈피는 아직 없어도 된다.
    pub uri: String,
}

impl Link {
    /// 문서에 적는 꼴.
    fn command(&self) -> Option<String> {
        match self.uri.strip_prefix('#') {
            Some(name) => bookmark_command(name).ok(),
            None => destination_command(&self.uri).ok(),
        }
    }
}

/// 문단의 자리: (본문 문단, 칸 길).
type Seat = (usize, Vec<(usize, usize, usize)>);

/// 표지 하나의 칸 수(UTF-16).
const SLOT: u32 = 8;

/// 링크를 모두 걸고 걸지 못한 것의 수를 준다. 뒤의 링크부터 번호를 매기고, 겹치면 뒤의 것을 남긴다.
pub(crate) fn hang_all(core: &mut DocumentCore, links: Vec<Link>) -> u32 {
    let mut seats: BTreeMap<Seat, usize> = BTreeMap::new();
    let mut paras: Vec<Vec<Link>> = Vec::new();
    for l in links.into_iter().rev() {
        let n = *seats.entry((l.at.para, l.at.cell_path.clone())).or_insert(paras.len());
        if n == paras.len() {
            paras.push(Vec::new());
        }
        paras[n].push(l);
    }
    let (mut dead, mut id, mut rest) = (0, highest(core), Vec::new());
    let shapes = std::mem::take(&mut core.document_mut().doc_info.char_shapes);
    for mut links in paras {
        match para_mut(core, &links[0].at).filter(|p| plain(p)) {
            Some(p) => dead += hang(p, &shapes, &links, &mut id),
            None => rest.append(&mut links),
        }
    }
    let doc = core.document_mut();
    doc.doc_info.char_shapes = shapes;
    doc.sections.iter_mut().for_each(|s| s.raw_stream = None);
    rest.reverse();
    dead + one_by_one(core, rest)
}

/// 문서에 있는 필드 번호의 가장 큰 것.
fn highest(core: &DocumentCore) -> u32 {
    fn of(paras: &[Paragraph]) -> u32 {
        let inner = |c: &Control| match c {
            Control::Field(f) => f.field_id.max(f.instance_id.unwrap_or(0)),
            Control::Table(t) => t.cells.iter().map(|c| of(&c.paragraphs)).max().unwrap_or(0),
            _ => 0,
        };
        paras.iter().flat_map(|p| p.controls.iter().map(inner)).max().unwrap_or(0)
    }
    core.document().sections.iter().map(|s| of(&s.paragraphs)).max().unwrap_or(0)
}

/// 글과 구역의 정의만 든 문단인가. 화면 문서에는 줄 배치가 없으므로 밀 줄도 없다.
fn plain(p: &Paragraph) -> bool {
    p.controls.iter().all(|c| matches!(c, Control::SectionDef(_) | Control::ColumnDef(_)))
        && p.field_ranges.is_empty()
        && p.orphan_field_ends.is_empty()
        && p.title_marks.is_empty()
        && p.markpen_marks.is_empty()
        && p.line_segs.is_empty()
        && p.char_offsets.len() == p.text.chars().count()
}

/// 문단 하나에 링크를 모두 건다(`links`는 뒤의 것부터). 겹치면 먼저 온 것을 남긴다. 걸지 못한 것의 수를 준다.
fn hang(p: &mut Paragraph, shapes: &[CharShape], links: &[Link], id: &mut u32) -> u32 {
    let mut kept: BTreeMap<usize, (usize, String)> = BTreeMap::new();
    for l in links {
        let free = kept.range(..l.to).next_back().is_none_or(|(_, (to, _))| *to <= l.from);
        if let Some(command) = l.command().filter(|_| free && l.from < l.to && l.to <= p.char_offsets.len()) {
            kept.insert(l.from, (l.to, command));
        }
    }
    let raw = |at: usize| p.char_offsets.get(at).copied().unwrap_or(p.char_count.saturating_sub(1));
    // 표지를 끼울 자리들(앞에서부터). 그 자리와 뒤의 것이 표지 하나씩 밀린다.
    let cuts: Vec<u32> = kept.iter().flat_map(|(from, (to, _))| [raw(*from), raw(*to)]).collect();
    let slide = |v: u32| SLOT * cuts.partition_point(|c| *c <= v) as u32;
    let mut fields = Vec::with_capacity(kept.len());
    for (from, (to, command)) in kept.iter().rev() {
        *id += 1;
        fields.push((*from, *to, Field {
            field_type: FieldType::Hyperlink,
            command: command.clone(),
            ctrl_id: tags::FIELD_HYPERLINK,
            field_id: *id,
            hyperlink_format: OriginalFormat::capture(p, shapes, *from, *to).map(Box::new),
            ..Field::default()
        }));
    }
    p.char_offsets.iter_mut().for_each(|v| *v += slide(*v));
    p.char_shapes.iter_mut().filter(|s| s.start_pos != 0).for_each(|s| s.start_pos += slide(s.start_pos));
    for r in &mut p.range_tags {
        (r.start, r.end) = (r.start + slide(r.start), r.end + slide(r.end));
    }
    p.char_count += SLOT * cuts.len() as u32;
    for (from, to, field) in fields.into_iter().rev() {
        p.field_ranges.push(FieldRange { start_char_idx: from, end_char_idx: to, control_idx: p.controls.len(), ..FieldRange::default() });
        p.controls.push(Control::Field(field));
    }
    p.ctrl_data_records.resize(p.controls.len(), None);
    (links.len() - kept.len()) as u32
}

/// rhwp의 명령으로 하나씩 건다. 쪽은 끝에 한 번만 나눈다. 뒤에서부터 걸면 앞 링크의 자리가 그대로다.
pub(crate) fn one_by_one(core: &mut DocumentCore, links: Vec<Link>) -> u32 {
    if links.is_empty() {
        return 0;
    }
    let _ = core.begin_batch_native();
    let dead = links.iter().rev().filter(|l| one(core, l).is_none()).count();
    let _ = core.end_batch_native();
    dead as u32
}

fn one(core: &mut DocumentCore, l: &Link) -> Option<()> {
    let command = l.command()?;
    // 책갈피로 가는 링크는 아무 주소로 걸고 명령을 바꾼다.
    let uri = if l.uri.starts_with('#') { "https://localhost/" } else { &l.uri };
    let id = core.insert_hyperlink_native(&l.at, l.from, l.to, uri).ok()?;
    let link = para_mut(core, &l.at)?.controls.iter_mut().find_map(|c| if let Control::Field(f) = c { Some(f).filter(|f| f.field_id == id) } else { None })?;
    link.command = command;
    Some(())
}
