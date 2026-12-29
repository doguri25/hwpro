//! 마크다운과 odt의 화면 문서를 여느 hwpx로 다듬는다(다른 형식으로 저장).
//!
//! 화면 문서는 저장하지 않는 모델이라 앱만 아는 꼬리표(`marks`, `looks`)가 글자와 문단 모양에 달려 있고, 링크는 모양뿐이다. 꼬리표를 떼고, 링크를
//! 진짜 링크로 바꾸고, 제목에 개요 스타일을 단다. 보이는 모습은 그대로다.

use rhwp::document_core::hyperlink::HyperlinkTarget;
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::style::CharShape;
use rhwp::DocumentCore;

use super::build::{kind_of, ParaKind};
use super::{looks, marks, Spelled};
use crate::markdown::link_address;
use crate::preserve;
use crate::protocol::{DocFormat, ErrorCode};

pub(crate) struct Bare {
    pub bytes: Vec<u8>,
    /// 글로만 남긴 링크의 수.
    pub dead_links: u32,
}

/// `built`는 화면 문서를 내보낸 hwpx, `links`는 원문의 링크 표다(`SourceMap::links`).
pub(crate) fn bare(built: &[u8], links: &[String]) -> Result<Bare, ErrorCode> {
    let fail = |e: &dyn std::fmt::Display| {
        eprintln!("빛글: 화면 문서 다듬기 실패: {e}");
        ErrorCode::ConvertFailed
    };
    let mut core = preserve::open_core(built).map_err(|e| fail(&e))?;
    let dead_links = put_links(&mut core, links);
    name_headings(&mut core);
    let plain = CharShape::default();
    let info = &mut core.document_mut().doc_info;
    for c in info.char_shapes.iter_mut().filter(|c| marks::read_tag(c).is_some() || looks::is_look(c)) {
        (c.shadow_color, c.shadow_offset_x, c.raw_data) = (plain.shadow_color, plain.shadow_offset_x, None);
    }
    for p in info.para_shapes.iter_mut().filter(|p| looks::tagged(p).is_some()) {
        (p.para_level, p.raw_data) = (0, None);
    }
    let bytes = preserve::export_hwpx(&Spelled::new(&mut core, DocFormat::Hwpx)).map_err(|e| fail(&e))?;
    Ok(Bare { bytes, dead_links })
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

fn put_links(core: &mut DocumentCore, links: &[String]) -> u32 {
    let mut found: Vec<(HyperlinkTarget, (usize, usize, u16))> = Vec::new();
    for (para, p) in core.document().sections.first().map_or(&[][..], |s| &s.paragraphs).iter().enumerate() {
        let mut add = |cell_path: Vec<(usize, usize, usize)>, p: &Paragraph| {
            found.extend(spans(core, p).into_iter().map(|s| (HyperlinkTarget { section: 0, para, cell_path: cell_path.clone() }, s)));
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
    let mut dead = 0;
    // 뒤에서부터: 앞 링크의 자리가 그대로다.
    for (at, (from, to, link)) in found.into_iter().rev() {
        let uri = links.get(usize::from(link) - 1).and_then(|tail| link_address(tail));
        let done = uri.is_some_and(|u| core.insert_hyperlink_native(&at, from, to, &u).is_ok());
        dead += u32::from(!done);
    }
    dead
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
