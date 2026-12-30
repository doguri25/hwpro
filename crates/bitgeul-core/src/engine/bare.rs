//! 마크다운과 odt의 화면 문서를 여느 hwpx로 다듬는다(다른 형식으로 저장).
//!
//! 화면 문서는 저장하지 않는 모델이라 앱만 아는 꼬리표(`marks`, `looks`)가 글자와 문단 모양에 달려 있고, 링크는 모양뿐이다. 꼬리표를 떼고, 링크를
//! 진짜 링크로 바꾸고, 제목에 개요 스타일을 단다. 문서 안으로 가는 링크는 그 자리에 책갈피를 달아 잇는다. 보이는 모습은 그대로다.

use std::collections::{BTreeMap, BTreeSet};

use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::document_core::queries::document_info::DocumentSummary;
use rhwp::model::control::Control;
use rhwp::model::hyperlink::bookmark_command;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::{CharShape, HeadType};
use rhwp::DocumentCore;

use super::build::{kind_of, ParaKind};
use super::{anchor, bare_lists, looks, marks, Spelled};
use crate::convert::About;
use crate::markdown::link_address;
use crate::preserve;
use crate::protocol::{DocFormat, ErrorCode};

pub(crate) struct Bare {
    pub bytes: Vec<u8>,
    /// 글로만 남긴 링크의 수.
    pub dead_links: u32,
    /// 달지 못한 책갈피의 수.
    pub dead_marks: u32,
}

/// 글이 놓인 문단: 본문의 문단이거나, 그 문단에 놓인 표의 (칸, 칸 안의 문단).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub para: usize,
    pub cell: Option<(usize, usize)>,
}

/// 링크 하나: 문단, 처음과 끝(글자), 주소.
pub(crate) type Tie = (Place, usize, usize, String);

/// 원문의 링크와 책갈피. 화면 문서에는 모양뿐이거나 아예 없다.
#[derive(Debug, Default)]
pub(crate) struct Ties {
    /// 마크다운의 링크 표(`SourceMap::links`). 글자의 표시가 이 번호를 지닌다.
    pub table: Vec<String>,
    /// 마크다운의 주소 가운데 제목으로 가는 것(`#이름`)마다 그 제목의 문단과 달 책갈피의 이름.
    pub headings: BTreeMap<String, (usize, String)>,
    /// 글자에 표시가 없는 링크(odt의 모든 링크와 마크다운의 잠긴 글에 든 것). 책갈피로 가는 것은 `#이름`이다.
    pub links: Vec<Tie>,
    /// odt의 책갈피: (문단, 자리, 이름).
    pub marks: Vec<(Place, usize, String)>,
    /// 번호를 새로 세는 목록 항목: (문단, 번호).
    pub starts: Vec<(usize, u32)>,
}

/// `built`는 화면 문서를 내보낸 hwpx다.
pub(crate) fn bare(built: &[u8], ties: &Ties, about: &About) -> Result<Bare, ErrorCode> {
    let fail = |e: &dyn std::fmt::Display| {
        eprintln!("빛글: 화면 문서 다듬기 실패: {e}");
        ErrorCode::ConvertFailed
    };
    let mut core = preserve::open_core(built).map_err(|e| fail(&e))?;
    let (dead_links, dead_marks) = put_ties(&mut core, ties);
    name_headings(&mut core);
    bare_lists::own_numbers(&mut core, &ties.starts);
    // rhwp의 바탕에 적힌 만든 사람과 날짜를 남기지 않는다. 없는 것은 빈 글로 지운다.
    let own = |v: &Option<String>| Some(v.clone().unwrap_or_default());
    core.update_document_summary(DocumentSummary {
        title: own(&about.title),
        author: own(&about.author),
        last_saved_by: own(&None),
        date: own(&None),
        created_at: own(&None),
        last_saved_at: own(&None),
        ..DocumentSummary::default()
    });
    let plain = CharShape::default();
    let info = &mut core.document_mut().doc_info;
    for c in info.char_shapes.iter_mut().filter(|c| marks::read_tag(c).is_some() || looks::is_look(c)) {
        (c.shadow_color, c.shadow_offset_x, c.raw_data) = (plain.shadow_color, plain.shadow_offset_x, None);
    }
    // 번호와 글머리표의 수준은 꼬리표가 아니라 목록의 깊이다.
    for p in info.para_shapes.iter_mut().filter(|p| p.head_type == HeadType::None && looks::tagged(p).is_some()) {
        (p.para_level, p.raw_data) = (0, None);
    }
    let bytes = preserve::export_hwpx(&Spelled::new(&mut core, DocFormat::Hwpx)).map_err(|e| fail(&e))?;
    Ok(Bare { bytes, dead_links, dead_marks })
}

/// 문단마다 링크 표시가 이어진 구간: (처음, 끝, 링크 번호).
fn spans(core: &DocumentCore, p: &Paragraph) -> Vec<(usize, usize, u16)> {
    let mut out: Vec<(usize, usize, u16)> = Vec::new();
    for (i, (_, m)) in marks::rich_of(core, p).chars().enumerate() {
        match out.last_mut() {
            _ if m.link == 0 => {}
            Some(l) if l.2 == m.link && l.1 == i => l.1 = i + 1,
            _ => out.push((i, i + 1, m.link)),
        }
    }
    out
}

/// 문서에 걸 링크 하나. 주소를 모르면 `None`이다.
type Found = (HyperlinkTarget, usize, usize, Option<String>);

/// 글자의 표시로 있는 링크들(마크다운).
fn tagged_links(core: &DocumentCore, ties: &Ties) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for (para, p) in core.document().sections.first().map_or(&[][..], |s| &s.paragraphs).iter().enumerate() {
        let mut add = |cell_path: Vec<(usize, usize, usize)>, p: &Paragraph| {
            let uri = |n: u16| ties.table.get(usize::from(n) - 1).and_then(|tail| link_address(tail));
            found.extend(spans(core, p).into_iter().map(|(a, b, n)| (HyperlinkTarget { section: 0, para, cell_path: cell_path.clone() }, a, b, uri(n))));
        };
        add(Vec::new(), p);
        for (k, c) in p.controls.iter().enumerate() {
            if let Control::Table(t) = c {
                for (n, cell) in t.cells.iter().enumerate() {
                    cell.paragraphs.iter().enumerate().for_each(|(q, p)| add(vec![(k, n, q)], p));
                }
            }
        }
    }
    found
}

/// 문단 자리를 지금 문서의 것으로. 표는 그 문단의 첫 표다(화면 문서는 문단 하나에 표를 하나만 둔다).
fn target(core: &DocumentCore, at: &Place) -> Option<HyperlinkTarget> {
    let p = core.document().sections.first()?.paragraphs.get(at.para)?;
    let cell_path = match at.cell {
        Some((cell, q)) => vec![(p.controls.iter().position(|c| matches!(c, Control::Table(_)))?, cell, q)],
        None => Vec::new(),
    };
    Some(HyperlinkTarget { section: 0, para: at.para, cell_path })
}

fn para_mut<'a>(core: &'a mut DocumentCore, at: &HyperlinkTarget) -> Option<&'a mut Paragraph> {
    let p = core.document_mut().sections.first_mut()?.paragraphs.get_mut(at.para)?;
    match at.cell_path[..] {
        [] => Some(p),
        [(k, cell, q)] => match p.controls.get_mut(k)? {
            Control::Table(t) => t.cells.get_mut(cell)?.paragraphs.get_mut(q),
            _ => None,
        },
        _ => None,
    }
}

/// 책갈피 `name`으로 가는 링크를 건다. 책갈피는 아직 없어도 된다.
fn to_mark(core: &mut DocumentCore, at: &HyperlinkTarget, from: usize, to: usize, name: &str) -> Option<()> {
    let command = bookmark_command(name).ok()?;
    let id = core.insert_hyperlink_native(at, from, to, "https://localhost/").ok()?;
    let link = para_mut(core, at)?.controls.iter_mut().find_map(|c| if let Control::Field(f) = c { Some(f).filter(|f| f.field_id == id) } else { None })?;
    link.command = command;
    Some(())
}

/// 책갈피를 달고 링크를 건다. (글로만 남긴 링크, 달지 못한 책갈피)의 수를 준다.
fn put_ties(core: &mut DocumentCore, ties: &Ties) -> (u32, u32) {
    let mut links = tagged_links(core, ties);
    let mut dead_links = 0;
    for (at, from, to, uri) in &ties.links {
        match target(core, at) {
            Some(at) => links.push((at, *from, *to, Some(uri.clone()))),
            None => dead_links += 1,
        }
    }
    // 이름마다 달 자리 하나. 제목의 책갈피는 그리로 가는 링크가 있을 때만 단다.
    let mut marks: Vec<(HyperlinkTarget, usize, String)> = Vec::new();
    let mut taken: BTreeMap<String, usize> = BTreeMap::new();
    for uri in links.iter_mut().filter_map(|l| l.3.as_mut().filter(|u| u.starts_with('#'))) {
        let Some((para, name)) = ties.headings.get(uri.as_str()).filter(|h| anchor::name_ok(&h.1)) else { continue };
        *uri = format!("#{name}");
        if *taken.entry(name.clone()).or_insert_with(|| {
            marks.push((HyperlinkTarget::body(0, *para), 0, name.clone()));
            *para
        }) != *para
        {
            *uri = "#".into();
        }
    }
    let mut dead_marks = 0;
    for (at, from, name) in &ties.marks {
        match target(core, at) {
            Some(at) => marks.push((at, *from, name.clone())),
            None => dead_marks += 1,
        }
    }
    // 표지에는 글이 없어 글자의 순번은 그대로이고, 표의 순번만 밀릴 수 있다. 표가 든 문단에는 달지 않는다.
    let mut here: BTreeSet<String> = BTreeSet::new();
    marks.retain(|(at, from, name)| {
        let fits = |p: &mut Paragraph| {
            !p.controls.iter().any(|c| matches!(c, Control::Table(_))) && *from <= p.text.chars().count() && anchor::put(&mut p.clone(), *from, name).is_some()
        };
        let ok = anchor::name_ok(name) && !here.contains(name) && para_mut(core, at).is_some_and(fits);
        if ok {
            here.insert(name.clone());
        }
        dead_marks += u32::from(!ok);
        ok
    });
    // rhwp는 책갈피가 든 문단에 링크를 걸지 않으므로 링크를 먼저 건다. 책갈피로 가는 링크는 아무 주소로 걸고 명령을 바꾼다. 한 번에 하나씩 쪽을 다시
    // 나누지 않게 묶는다. 뒤에서부터 걸면 앞 링크의 자리가 그대로다.
    let _ = core.begin_batch_native();
    for (at, from, to, uri) in links.into_iter().rev() {
        let done = uri.is_some_and(|u| match u.strip_prefix('#') {
            Some(name) => here.contains(name) && to_mark(core, &at, from, to, name).is_some(),
            None => core.insert_hyperlink_native(&at, from, to, &u).is_ok(),
        });
        dead_links += u32::from(!done);
    }
    let _ = core.end_batch_native();
    for (at, from, name) in &marks {
        dead_marks += u32::from(para_mut(core, at).and_then(|p| anchor::put(p, *from, name)).is_none());
    }
    (dead_links, dead_marks)
}

/// 제목 문단에 그 수준의 개요 스타일을 단다. 모양은 문단의 것이 그대로 있다.
fn name_headings(core: &mut DocumentCore) {
    let named = |n: u8| core.document().doc_info.styles.iter().position(|s| s.local_name.trim() == format!("개요 {n}")).and_then(|i| u8::try_from(i).ok());
    let styles: Vec<Option<u8>> = (1..=6).map(named).collect();
    let Some(s) = core.document().sections.first() else { return };
    let kinds: Vec<Option<ParaKind>> = s.paragraphs.iter().map(|p| kind_of(core, p)).collect();
    let doc = core.document_mut();
    for (p, kind) in doc.sections[0].paragraphs.iter_mut().zip(kinds) {
        if let Some(ParaKind::Heading(n)) = kind {
            if let Some(Some(id)) = styles.get(usize::from(n) - 1) {
                p.style_id = *id;
            }
        }
    }
}
