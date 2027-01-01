//! 문서를 다른 형식의 파일로 만들고 바꾸면 달라지는 것을 찾는다('다른 형식으로 저장').
//!
//! 길은 넷이다. hwp와 hwpx를 서로 바꾸기와 옛 형식(hwp 3.x, hml)을 hwpx로 바꾸기([`exchange`]), 한글 문서를 마크다운([`to_markdown`])이나
//! odt([`to_odt`])로 적기, 마크다운과 odt의 화면 문서를 hwpx로 다듬기([`shown`]). 뒤의 둘은 형식이 담지 못하는 것이 있어 잃는 것을 종류마다 말한다.
//!
//! 한글 형식끼리 바꾸는 것은 rhwp가 한다. 여기서는 바꾼 파일을 정말로 다시 열어 바꾸기 전과 견준다: 쪽 수, 모든 문단의 글과 모양, 표·그림·메모 같은 것의 수와
//! 자리, 쪽마다 그려진 모습. 달라진 것은 막지 않고 말한다(`ConvertNote`). 원본은 그대로 있고 바꾼 것은 새 파일이기 때문이다. 다시 열리지 않는
//! 파일만 내주지 않는다.
//!
//! 그린 모습은 숫자마다 [`NEAR_PX`]까지 봐준다. 형식마다 줄의 자리를 적는 법이 달라, 눈에 보이지 않는 만큼은 늘 움직인다.
//!
//! 견줄 수 없는 것도 있다. 파일에는 있는데 rhwp가 읽지 않는 것(변경 내용 추적, 스크립트, 전자 서명 따위)은 받은 파일에서 따로 찾아
//! 말한다(`left_behind`).

mod cut;
mod flow;
mod to_md;
mod to_odt;

pub(crate) use flow::level_of;
pub(crate) use to_md::place_pictures;

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;

use rhwp::model::control::{Control, Field, FieldType};
use rhwp::model::document::Document;
use rhwp::model::shape::ShapeObject;
use rhwp::parser::tags::HWPTAG_TRACK_CHANGE;
use rhwp::DocumentCore;

use crate::engine::bare::{bare, Ties};
use crate::engine::bare_lists;
use crate::engine::crop::Seen;
use crate::engine::save::with_preview;
use crate::engine::{DocEngine, EngineError, Spelled};
use crate::odt::scan::{decode_text, local, EvKind, Walker};
use crate::preserve::{self, BaseFormat, FirstPage, field_walk, format_walk, memo_walk, picture_walk, records, slot_walk, unpen};
use crate::protocol::{ConvertNote, ConvertThing, DocFormat, ErrorCode};

/// 그린 모습을 견줄 때 봐주는 거리(px. 0.4mm쯤).
const NEAR_PX: f64 = 1.5;

/// 문서와 따로 둘 그림 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// 확장자(점 없이 소문자).
    pub ext: String,
    pub bytes: Arc<[u8]>,
}

impl Picture {
    /// 문서의 그림 표에서 찾는다. 바이트가 없으면(바깥 파일을 가리키는 그림) `None`.
    fn of(doc: &Document, id: u16) -> Option<Picture> {
        let all = &doc.bin_data_content;
        let c = all.get(usize::from(id.checked_sub(1)?)).or_else(|| all.iter().find(|c| c.id == id))?;
        let ext = c.extension.trim_start_matches('.').to_ascii_lowercase();
        let ext = if ext.is_empty() || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) { "png".to_owned() } else { ext };
        Some(Picture { ext, bytes: c.data.load_shared() }).filter(|p| !p.bytes.is_empty())
    }
}

/// 문서 정보 가운데 형식마다 적을 자리가 있는 것. 비었거나 빈칸뿐인 것은 없는 것으로 친다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct About {
    pub title: Option<String>,
    pub author: Option<String>,
}

impl About {
    fn new(title: Option<String>, author: Option<String>) -> About {
        let some = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        About { title: some(title), author: some(author) }
    }

    fn of(core: &DocumentCore) -> About {
        let s = core.document_summary();
        About::new(s.title, s.author)
    }

    /// odt의 `meta.xml`에서. 지은이는 처음 쓴 사람이고, 없으면 마지막에 고친 사람이다. 읽지 못하면 비워 둔다.
    pub(crate) fn of_odt(odt: &[u8]) -> About {
        let xml = part(odt, "meta.xml").and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
        let mut found: BTreeMap<&str, String> = BTreeMap::new();
        let mut open = None;
        let mut w = Walker::new(&xml);
        while let Ok(Some(ev)) = w.next_ev() {
            match ev.kind {
                EvKind::Open { name, empty: false, .. } => open = ["title", "initial-creator", "creator"].into_iter().find(|k| local(&name) == *k),
                EvKind::Close { .. } => open = None,
                EvKind::Text => {
                    if let (Some(k), Some(raw)) = (open, xml.get(ev.range)) {
                        let _ = decode_text(raw, found.entry(k).or_default());
                    }
                }
                EvKind::CData { inner } => {
                    if let (Some(k), Some(raw)) = (open, xml.get(inner)) {
                        found.entry(k).or_default().push_str(raw);
                    }
                }
                _ => {}
            }
        }
        let first = found.remove("initial-creator").filter(|s| !s.trim().is_empty());
        About::new(found.remove("title"), first.or_else(|| found.remove("creator")))
    }
}

/// 함께 내보내는 그림들. 같은 모습의 그림은 한 번만 든다.
#[derive(Default)]
struct Pictures {
    all: Vec<Picture>,
    /// (그림 번호, 보이는 네모) → `all`의 차례. 자르지 않았거나 자르지 못한 것은 네모가 없다.
    at: BTreeMap<(u16, Option<Seen>), usize>,
    /// 잘라 낸 부분까지 들어간 그림의 수.
    uncut: u32,
}

impl Pictures {
    /// 그림을 더하고 `all`의 차례를 준다. 바이트가 없으면 `None`.
    fn add(&mut self, doc: &Document, pic: &flow::Pic) -> Option<usize> {
        let id = pic.of.image_attr.bin_data_id;
        let mut key = (id, pic.seen);
        if let Some(k) = self.at.get(&key) {
            return Some(*k);
        }
        let mut found = None;
        if let Some(seen) = pic.seen {
            let whole = Picture::of(doc, id)?;
            match cut::cut(&whole.bytes, seen) {
                Some(bytes) => found = Some(Picture { ext: "png".into(), bytes: bytes.into() }),
                None => {
                    self.uncut += 1;
                    key.1 = None;
                    if let Some(k) = self.at.get(&key) {
                        return Some(*k);
                    }
                    found = Some(whole);
                }
            }
        }
        self.all.push(found.or_else(|| Picture::of(doc, id))?);
        self.at.insert(key, self.all.len() - 1);
        Some(self.all.len() - 1)
    }

    /// 그림에 일어나는 일. `turned`는 돌리거나 뒤집은 그림의 수다.
    fn notes(&self, turned: u32) -> impl Iterator<Item = ConvertNote> {
        let uncut = (self.uncut > 0).then_some(ConvertNote::Uncut { count: self.uncut });
        uncut.into_iter().chain((turned > 0).then_some(ConvertNote::Moved { what: ConvertThing::Picture, count: turned }))
    }
}

/// 바꾼 파일.
#[derive(Debug, Clone)]
pub struct Converted {
    pub to: DocFormat,
    /// 마크다운에 그림이 있으면 그림 주소는 아직 자리표다. 저장할 자리를 안 뒤에 바꾼다([`Converted::at`]).
    pub bytes: Vec<u8>,
    /// 마크다운 옆에 둘 그림.
    pub pictures: Vec<Picture>,
    /// 바꾸면 달라지는 것. 비어 있으면 모두 그대로다.
    pub notes: Vec<ConvertNote>,
}

/// 바꿔 저장할 수 있는 형식들. 첫째가 먼저 권하는 것이다. 화면의 `convertTo`(`convertText.ts`)와 같다.
pub fn targets(format: DocFormat) -> &'static [DocFormat] {
    match format {
        DocFormat::Hwp => &[DocFormat::Hwpx, DocFormat::Markdown, DocFormat::Odt],
        DocFormat::Hwpx => &[DocFormat::Hwp, DocFormat::Markdown, DocFormat::Odt],
        DocFormat::Markdown | DocFormat::Odt | DocFormat::Hwp3 | DocFormat::Hml => &[DocFormat::Hwpx],
    }
}

/// 바꿀 것 한 벌.
pub(crate) enum From {
    /// 고친 것까지 담은 hwp나 hwpx.
    Hancom(Vec<u8>),
    /// 고칠 수 없는 옛 형식(hwp 3.x, hml)의 받은 파일.
    Old(Arc<[u8]>),
    /// 마크다운이나 odt의 화면 문서.
    Shown(Box<Shown>),
}

pub(crate) struct Shown {
    /// 화면 문서를 내보낸 hwpx.
    pub bytes: Vec<u8>,
    pub ties: Ties,
    pub about: About,
    /// 원문의 링크 가운데 이을 수 없어 글로만 남는 것의 수.
    pub dead_links: u32,
    /// 화면에 보이지 않아 함께 가지 못하는 것.
    pub lost: Vec<ConvertNote>,
    /// 화면에 보이는 목록의 번호와 기호(`bare_lists::heads`).
    pub heads: Vec<String>,
}

impl From {
    pub(crate) fn convert(&self, to: DocFormat) -> Result<Converted, EngineError> {
        match self {
            From::Hancom(b) => convert_to(b, to),
            From::Old(b) => exchange(b, to),
            From::Shown(s) if to == DocFormat::Hwpx => shown(s),
            From::Shown(_) => Err(EngineError::new(ErrorCode::NotEditable, "바꿔 저장할 수 없는 형식")),
        }
    }
}

/// hwp나 hwpx 파일 `bytes`를 `to`로.
pub fn convert_to(bytes: &[u8], to: DocFormat) -> Result<Converted, EngineError> {
    match to {
        DocFormat::Markdown => to_markdown(bytes),
        DocFormat::Odt => to_odt(bytes),
        to => exchange(bytes, to),
    }
}

/// 마크다운이나 odt의 화면 문서를 여느 hwpx로 다듬는다.
fn shown(s: &Shown) -> Result<Converted, EngineError> {
    let failed = |what: String| EngineError::new(ErrorCode::ConvertFailed, what);
    let was = preserve::open_core(&s.bytes).map_err(|e| failed(format!("화면 문서 읽기: {e}")))?;
    let before = texts(&was);
    let made = bare(was, &s.ties, &s.about).map_err(|_| failed("화면 문서 다듬기".into()))?;
    let now = DocEngine::open(&made.bytes).map_err(|e| failed(format!("바꾼 파일 열기: {e}")))?;
    if now.format() != DocFormat::Hwpx || !now.editability().editable {
        return Err(failed("바꾼 파일의 형식이나 편집 여부가 다름".into()));
    }
    let mut notes = Vec::new();
    let wrong = differing(&before, &texts(now.core_ref()));
    if wrong > 0 {
        notes.push(ConvertNote::Text { count: wrong });
    }
    let heads = differing(&s.heads, &bare_lists::heads(now.core_ref()));
    if heads > 0 {
        notes.push(ConvertNote::Moved { what: ConvertThing::Listing, count: heads });
    }
    notes.extend(s.lost.iter().cloned());
    if made.dead_marks > 0 {
        notes.push(ConvertNote::Lost { what: ConvertThing::Bookmark, count: made.dead_marks });
    }
    let dead = made.dead_links + s.dead_links;
    if dead > 0 {
        notes.push(ConvertNote::Flat { what: ConvertThing::Link, count: dead });
    }
    Ok(Converted { to: DocFormat::Hwpx, bytes: previewed(now, made.bytes)?, pictures: Vec::new(), notes })
}

/// 바꾼 파일 `bytes`의 미리보기를 그것을 연 `now`의 글과 첫 쪽으로 간 것. rhwp가 넣는 것은 빈 문서의 것이거나 받은 파일의 것이다.
fn previewed(mut now: DocEngine, bytes: Vec<u8>) -> Result<Vec<u8>, EngineError> {
    let format = if now.format() == DocFormat::Hwpx { BaseFormat::Hwpx } else { BaseFormat::Hwp };
    let first = now.render_svg(0).map_or(FirstPage::Unknown, FirstPage::Changed);
    with_preview(format, bytes, None, &first, Some(&Default::default())).map_err(|e| EngineError::new(ErrorCode::ConvertFailed, format!("미리보기: {e}")))
}

/// odt에서 화면에 보이지 않아 hwpx로 가지 못하는 것.
pub(crate) fn unseen_in_odt(xml: &str) -> Vec<ConvertNote> {
    let mut found: BTreeMap<ConvertThing, u32> = BTreeMap::new();
    // 칸 안의 표는 화면에 글로만 보인다.
    let (mut tables, mut inner) = (0u32, 0u32);
    let mut w = Walker::new(xml);
    while let Ok(Some(ev)) = w.next_ev() {
        let name = match ev.kind {
            EvKind::Open { name, empty, .. } => {
                if name == "table:table" && !empty {
                    inner += u32::from(tables > 0);
                    tables += 1;
                }
                name
            }
            EvKind::Close { name, .. } => {
                tables -= u32::from(name == "table:table");
                continue;
            }
            _ => continue,
        };
        let what = match name.as_str() {
            "draw:image" => ConvertThing::Picture,
            "draw:text-box" => ConvertThing::Box,
            "text:note" => ConvertThing::Note,
            "office:annotation" => ConvertThing::Memo,
            "draw:object" | "draw:object-ole" => ConvertThing::Ole,
            _ => continue,
        };
        *found.entry(what).or_default() += 1;
    }
    let flat = (inner > 0).then_some(ConvertNote::Flat { what: ConvertThing::Table, count: inner });
    found.into_iter().map(|(what, count)| ConvertNote::Lost { what, count }).chain(flat).collect()
}

/// `bytes`(hwp, hwpx나 옛 형식)를 hwp나 hwpx로 바꾸고 견준다. 바꾸지 못하거나 다시 열리지 않으면 `CONVERT_FAILED`.
pub fn exchange(bytes: &[u8], to: DocFormat) -> Result<Converted, EngineError> {
    let failed = |what: &str, e: &dyn std::fmt::Display| EngineError::new(ErrorCode::ConvertFailed, format!("{what}: {e}"));
    let mut was = DocEngine::open(bytes)?;
    if !matches!(was.format(), DocFormat::Hwp3 | DocFormat::Hml) {
        was.ensure_editable()?;
    }
    if !targets(was.format()).contains(&to) || !matches!(to, DocFormat::Hwp | DocFormat::Hwpx) {
        return Err(EngineError::new(ErrorCode::NotEditable, "바꿔 저장할 수 없는 형식"));
    }

    let mut core = preserve::open_core(bytes).map_err(|e| failed("다시 읽기", &e))?;
    // 적지 않으면 문서 정보가 만든 프로그램의 것으로 바뀐다. 없는 날짜는 빈 글로 지운다.
    let mut summary = core.document_summary();
    for date in [&mut summary.created_at, &mut summary.last_saved_at] {
        date.get_or_insert_with(String::new);
    }
    core.update_document_summary(summary);
    let out = match to {
        DocFormat::Hwpx => preserve::export_hwpx(&Spelled::new(&mut core, DocFormat::Hwpx)),
        _ => core.export_hwp_with_adapter_snapshot(),
    }
    .map_err(|e| failed("내보내기", &e))?;

    let mut now = DocEngine::open(&out).map_err(|e| failed("바꾼 파일 열기", &e))?;
    if now.format() != to || !now.editability().editable {
        return Err(failed("바꾼 파일", &"형식이나 편집 여부가 다름"));
    }
    let mut notes = compare(&mut was, &mut now)?;
    let left = left_behind(bytes, &out);
    let at = notes.iter().position(|n| !matches!(n, ConvertNote::Text { .. } | ConvertNote::Lost { .. })).unwrap_or(notes.len());
    notes.splice(at..at, left.into_iter().map(|what| ConvertNote::Dropped { what }));
    Ok(Converted { to, bytes: previewed(now, out)?, pictures: Vec::new(), notes })
}

/// 한글 문서를 마크다운으로 적는다.
pub fn to_markdown(bytes: &[u8]) -> Result<Converted, EngineError> {
    let core = preserve::open_core(bytes).map_err(|e| EngineError::new(ErrorCode::ConvertFailed, format!("다시 읽기: {e}")))?;
    let flow = flow::read(&core);
    let mut made = to_md::write(&flow, &to_md::Goals::new());
    // 문서 안 링크가 갈 제목이 있으면 그 주소를 알아내 다시 적는다. 제목의 글은 달라지지 않으므로 주소도 그대로다.
    if made.headings.iter().flatten().any(|n| flow.inner.contains(n)) {
        let slugs = crate::session::heading_slugs(&made.text).filter(|s| s.len() == made.headings.len()).unwrap_or_default();
        let goals = made.headings.iter().zip(slugs).filter(|x| !x.1.is_empty()).flat_map(|(names, slug)| names.iter().map(move |n| (n.clone(), slug.clone()))).collect();
        made = to_md::write(&flow, &goals);
    }
    Ok(Converted { to: DocFormat::Markdown, bytes: made.text.into_bytes(), pictures: made.pictures, notes: made.notes })
}

/// 한글 문서를 odt로 적는다. 다시 읽어 문단마다 글이 같은지 본다.
pub fn to_odt(bytes: &[u8]) -> Result<Converted, EngineError> {
    let failed = |what: &str| EngineError::new(ErrorCode::ConvertFailed, what.to_owned());
    let core = preserve::open_core(bytes).map_err(|e| failed(&format!("다시 읽기: {e}")))?;
    let mut made = to_odt::write(&flow::read(&core), &flow::openings(&core), &About::of(&core)).map_err(|_| failed("odt 짓기"))?;
    let got = crate::odt::OdtMap::parse(&made.bytes).map_err(|_| failed("바꾼 odt 열기"))?;
    let xml = std::str::from_utf8(got.content_xml()).map_err(|_| failed("바꾼 odt의 글자"))?;
    let read = odt_texts(xml).map_err(|_| failed("바꾼 odt 읽기"))?;
    let clean = |s: String| s.chars().filter(|c| !c.is_control() || matches!(c, '\t' | '\n')).collect::<String>().trim().to_owned();
    let said = |v: Vec<String>| v.into_iter().map(clean).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let wrong = differing(&said(made.texts), &said(read));
    if wrong > 0 {
        made.notes.insert(0, ConvertNote::Text { count: wrong });
    }
    Ok(Converted { to: DocFormat::Odt, bytes: made.bytes, pictures: Vec::new(), notes: made.notes })
}

/// `content.xml`의 문단마다의 글(나오는 차례). 각주와 틀(그림, 글상자) 안의 것은 넣지 않는다.
fn odt_texts(xml: &str) -> Result<Vec<String>, ErrorCode> {
    let mut w = Walker::new(xml);
    let mut out: Vec<String> = Vec::new();
    // 열린 요소마다: (넘길 요소, 문단이면 `out`의 차례).
    let mut open: Vec<(bool, Option<usize>)> = Vec::new();
    while let Some(ev) = w.next_ev()? {
        let hidden = open.iter().any(|o| o.0);
        let para = open.iter().rev().find_map(|o| o.1).filter(|_| !hidden);
        match ev.kind {
            EvKind::Open { name, attrs, empty, .. } => {
                let mut mine = None;
                match name.as_str() {
                    _ if hidden => {}
                    "text:p" | "text:h" => {
                        out.push(String::new());
                        mine = Some(out.len() - 1);
                    }
                    "text:s" => {
                        let n = attrs.iter().find(|a| a.0 == "text:c").and_then(|a| a.1.parse().ok()).unwrap_or(1);
                        para.iter().for_each(|p| out[*p].push_str(&" ".repeat(n)));
                    }
                    "text:tab" => para.iter().for_each(|p| out[*p].push('\t')),
                    "text:line-break" => para.iter().for_each(|p| out[*p].push('\n')),
                    _ => {}
                }
                if !empty {
                    open.push((matches!(name.as_str(), "text:note" | "draw:frame"), mine));
                }
            }
            EvKind::Close { .. } => {
                open.pop();
            }
            EvKind::Text => {
                if let (Some(p), Some(raw)) = (para, xml.get(ev.range)) {
                    decode_text(raw, &mut out[p])?;
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// 두 문서를 견준다. 큰 것부터 차례로 적는다.
fn compare(was: &mut DocEngine, now: &mut DocEngine) -> Result<Vec<ConvertNote>, EngineError> {
    let mut notes = Vec::new();
    let (a, b) = (was.core_ref(), now.core_ref());
    let count = |x: &[String], y: &[String]| differing(x, y);
    let text = count(&texts(a), &texts(b));
    if text > 0 {
        notes.push(ConvertNote::Text { count: text });
    }
    let (mine, theirs) = (tally(a.document()), tally(b.document()));
    for (what, n) in &mine {
        let left = theirs.get(what).copied().unwrap_or(0);
        if left < *n {
            notes.push(ConvertNote::Lost { what: *what, count: n - left });
        }
    }
    let same = |what: ConvertThing| mine.get(&what) == theirs.get(&what);
    // 수는 같은데 자리나 내용이 달라진 것.
    let moved = [
        (ConvertThing::Slot, count(&slot_walk(a), &slot_walk(b))),
        (ConvertThing::Memo, count(&memo_walk(a), &memo_walk(b))),
        (ConvertThing::Link, count(&field_walk(a), &field_walk(b))),
        (ConvertThing::Picture, count(&hashes(a), &hashes(b))),
    ];
    for (what, n) in moved {
        if n > 0 && text == 0 && same(what) {
            notes.push(ConvertNote::Moved { what, count: n });
        }
    }
    let looks = if text == 0 { count(&format_walk(a), &format_walk(b)) } else { 0 };
    if looks > 0 {
        notes.push(ConvertNote::Looks { count: looks });
    }
    let (from, to) = (was.page_count(), now.page_count());
    if from != to {
        notes.push(ConvertNote::Pages { from, to });
    } else {
        // 큰 사진이 여럿인 쪽은 화면에 보낼 수 있는 크기를 넘는다. 견주기만 하므로 가리지 않는다.
        was.uncap_svg();
        now.uncap_svg();
        let mut pages = Vec::new();
        for p in 0..from {
            let same = match (was.render_svg(p), now.render_svg(p)) {
                (Ok(a), Ok(b)) => near(&a, &b),
                // 어느 쪽도 그리지 못하면 달라진 것이 없다.
                (a, b) => a.is_err() == b.is_err(),
            };
            if !same {
                pages.push(p);
            }
        }
        if !pages.is_empty() {
            notes.push(ConvertNote::Drawn { pages });
        }
    }
    Ok(notes)
}

/// 차례로 놓은 두 목록에서 다른 줄의 수. 길이가 다르면 한쪽에만 있는 줄을 센다(가운데가 빠진 것을 그 뒤 모두가 다르다고 하지 않게).
fn differing(x: &[String], y: &[String]) -> u32 {
    let n = if x.len() == y.len() {
        x.iter().zip(y).filter(|(a, b)| a != b).count()
    } else {
        let mut left: BTreeMap<&str, i64> = BTreeMap::new();
        x.iter().for_each(|s| *left.entry(s).or_default() += 1);
        y.iter().for_each(|s| *left.entry(s).or_default() -= 1);
        let gone: i64 = left.values().filter(|n| **n > 0).sum();
        let new: i64 = -left.values().filter(|n| **n < 0).sum::<i64>();
        gone.max(new) as usize
    };
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// 문서의 모든 문단 글: 본문, 칸, 글상자, 머리말, 각주, 메모, 캡션, 바탕쪽.
fn texts(core: &DocumentCore) -> Vec<String> {
    let mut out = Vec::new();
    unpen::once(core.document(), &mut |p| out.push(p.text.clone()));
    out
}

fn hashes(core: &DocumentCore) -> Vec<String> {
    picture_walk(core).iter().map(|h| format!("{h:?}")).collect()
}

/// 종류마다의 수.
fn tally(doc: &Document) -> BTreeMap<ConvertThing, u32> {
    let mut out = BTreeMap::new();
    unpen::once(doc, &mut |p| {
        for c in &p.controls {
            if let Control::Shape(s) = c {
                shapes(s, &mut out);
            } else if let Some(what) = thing(c) {
                *out.entry(what).or_default() += 1;
            }
        }
    });
    let sheets = doc.sections.iter().map(|s| s.section_def.master_pages.len()).sum::<usize>();
    if sheets > 0 {
        out.insert(ConvertThing::MasterPage, sheets as u32);
    }
    out
}

fn shapes(s: &ShapeObject, out: &mut BTreeMap<ConvertThing, u32>) {
    let what = match s {
        ShapeObject::Group(g) => {
            g.children.iter().for_each(|c| shapes(c, out));
            ConvertThing::Shape
        }
        ShapeObject::Picture(_) => ConvertThing::Picture,
        ShapeObject::Chart(_) => ConvertThing::Chart,
        ShapeObject::Ole(_) => ConvertThing::Ole,
        s if s.drawing().is_some_and(|d| d.text_box.is_some()) => ConvertThing::Box,
        _ => ConvertThing::Shape,
    };
    *out.entry(what).or_default() += 1;
}

/// 컨트롤의 종류. 구역과 단처럼 사람이 세지 않는 것은 `None`(달라지면 쪽의 모습으로 드러난다).
fn thing(c: &Control) -> Option<ConvertThing> {
    Some(match c {
        Control::Table(_) => ConvertThing::Table,
        Control::Picture(_) => ConvertThing::Picture,
        Control::Equation(_) => ConvertThing::Equation,
        Control::Header(_) | Control::Footer(_) => ConvertThing::HeadFoot,
        Control::Footnote(_) | Control::Endnote(_) => ConvertThing::Note,
        Control::Bookmark(_) => ConvertThing::Bookmark,
        Control::Hyperlink(_) => ConvertThing::Link,
        Control::Field(f) => field(f),
        Control::Form(_) => ConvertThing::Form,
        Control::AutoNumber(_) | Control::NewNumber(_) | Control::PageNumberPos(_) | Control::PageNumCtrl(_) | Control::PageHide(_) => ConvertThing::Number,
        Control::Ruby(_) | Control::CharOverlap(_) => ConvertThing::Ruby,
        Control::HiddenComment(_) | Control::IndexMark(_) | Control::Unknown(_) => ConvertThing::Other,
        Control::SectionDef(_) | Control::ColumnDef(_) | Control::Shape(_) => return None,
    })
}

fn field(f: &Field) -> ConvertThing {
    match f.field_type {
        FieldType::Memo => ConvertThing::Memo,
        _ if f.command.starts_with("MEMO/") => ConvertThing::Memo,
        FieldType::ClickHere => ConvertThing::Slot,
        FieldType::Hyperlink => ConvertThing::Link,
        FieldType::Bookmark => ConvertThing::Bookmark,
        _ => ConvertThing::Field,
    }
}

/// 받은 파일에는 있는데 바꾼 파일에는 없는, 문서 모형에 드러나지 않는 것.
fn left_behind(was: &[u8], now: &[u8]) -> Vec<ConvertThing> {
    let (a, b) = (parts(was), parts(now));
    let named = |p: &Parts, word: &str| p.iter().any(|(k, v)| k.to_ascii_lowercase().contains(word) && !v.is_empty());
    let holds = |p: &Parts| {
        [
            (ConvertThing::Tracked, tracked(p)),
            (ConvertThing::Script, scripted(p)),
            (ConvertThing::History, named(p, "history")),
            (ConvertThing::Signature, named(p, "signature")),
        ]
    };
    holds(&a).into_iter().zip(holds(&b)).filter(|((_, was), (_, now))| *was && !now).map(|((what, _), _)| what).collect()
}

/// 파일 안의 조각들(hwp의 스트림, hwpx의 항목). 읽지 못한 것은 없는 것으로 친다.
type Parts = BTreeMap<String, Vec<u8>>;

fn parts(file: &[u8]) -> Parts {
    if let Ok(streams) = records::cfb_streams(file) {
        return streams;
    }
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(file)) else { return Parts::new() };
    let mut out = Parts::new();
    for i in 0..z.len() {
        let Ok(f) = z.by_index(i) else { continue };
        let Ok(name) = f.name().map(|n| n.to_string()) else { continue };
        let mut v = Vec::new();
        if f.take(PART_MAX).read_to_end(&mut v).is_ok() {
            out.insert(name, v);
        }
    }
    out
}

/// 묶음의 항목 하나.
fn part(file: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(file)).ok()?;
    let mut v = Vec::new();
    z.by_name(name).ok()?.take(PART_MAX).read_to_end(&mut v).ok()?;
    Some(v)
}

/// 조각 하나에서 읽는 양의 한도.
const PART_MAX: u64 = 256 * 1024 * 1024;

/// 변경 내용 추적 기록이 있는가. 켜고 끄는 설정(`trackchageConfig`)만 있는 문서는 아니다.
fn tracked(p: &Parts) -> bool {
    let head = |x: &Vec<u8>| {
        let x = String::from_utf8_lossy(x);
        x.contains(":trackChange ") || x.contains(":trackChange>")
    };
    let info = || {
        let raw = records::plain(p, "/DocInfo", records::compressed(p).ok()?).ok()?;
        Some(records::parse_recs(&raw).ok()?.iter().any(|r| r.tag == HWPTAG_TRACK_CHANGE))
    };
    p.get("Contents/header.xml").is_some_and(head) || info().unwrap_or(false)
}

/// 한글이 새 문서마다 넣어 두는 빈 스크립트(빈칸을 뺀 것).
const BARE_SCRIPT: [&str; 4] =
    ["varDocuments=XHwpDocuments;", "varDocument=Documents.Active_XHwpDocument;", "functionOnDocument_New(){//todo:}", "functionOnDocument_Open(){//todo:}"];

/// 사람이 넣은 스크립트가 있는가.
fn scripted(p: &Parts) -> bool {
    let wide = |b: &[u8]| String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
    let mut code = String::new();
    if let Some(raw) = p.get("/Scripts/DefaultJScript") {
        let raw = records::inflate(raw).unwrap_or_else(|_| raw.clone());
        // 머리와 몸이 저마다 글자 수(u32) 뒤에 온다.
        let mut rest = raw.as_slice();
        for _ in 0..2 {
            let Some((n, tail)) = rest.split_first_chunk::<4>() else { break };
            let (text, tail) = tail.split_at((u32::from_le_bytes(*n) as usize).saturating_mul(2).min(tail.len()));
            code.push_str(&wide(text));
            rest = tail;
        }
    }
    for b in p.iter().filter(|(k, _)| k.starts_with("Scripts/")).map(|(_, v)| v) {
        code.push_str(&if b.contains(&0) { wide(b) } else { String::from_utf8_lossy(b).into_owned() });
    }
    let mut code: String = code.chars().filter(|c| !c.is_whitespace() && !c.is_control() && *c != '\u{feff}').collect();
    BARE_SCRIPT.iter().for_each(|b| code = code.replace(b, ""));
    !code.is_empty()
}

/// 두 그림이 사람 눈에 같은가: 숫자가 아닌 글은 같고, 자리와 크기를 적는 숫자(태그 안의 것)는 [`NEAR_PX`] 안에서 같다. 쪽 번호나 목록 번호처럼 글로
/// 그려진 숫자는 똑같아야 한다. 그리는 차례로 붙는 이름의 번호(`cell-clip-16`)는 보지 않는다.
fn near(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    let mut tag = false;
    loop {
        let (x, y) = (word(&mut a), word(&mut b));
        if x != y {
            return false;
        }
        if let Some(edge) = x.iter().rfind(|c| matches!(c, b'<' | b'>')) {
            tag = *edge == b'<';
        }
        match (number(&mut a), number(&mut b)) {
            (None, None) if a.is_empty() && b.is_empty() => return true,
            (Some(m), Some(n)) if m == n || tag && ((m - n).abs() <= NEAR_PX || matches!(x, [.., b'a'..=b'z', b'-'])) => {}
            _ => return false,
        }
    }
}

/// 숫자 앞까지의 글을 떼어 낸다. 빼기표는 글로 본다(부호가 다르면 다른 그림이다. 0 언저리의 떨림은 드물다).
fn word<'a>(s: &mut &'a [u8]) -> &'a [u8] {
    let n = s.iter().position(u8::is_ascii_digit).unwrap_or(s.len());
    let (head, tail) = s.split_at(n);
    *s = tail;
    head
}

fn number(s: &mut &[u8]) -> Option<f64> {
    let n = s.iter().position(|c| !c.is_ascii_digit() && *c != b'.').unwrap_or(s.len());
    let (head, tail) = s.split_at(n);
    *s = tail;
    std::str::from_utf8(head).ok()?.trim_end_matches('.').parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_forgives_small_moves_only() {
        let at = |y: &str| format!("<text x=\"10\" y=\"{y}\" fill=\"#000000\">글 1</text>");
        assert!(near(&at("164.93"), &at("164.27")));
        assert!(near(&at("164"), &at("164.")));
        assert!(!near(&at("164.93"), &at("171.2")));
        assert!(!near(&at("164.93"), &at("-164.93")));
        assert!(!near(&at("1"), &at("1").replace('글', "말")));
        assert!(!near(&at("1"), &format!("{}<rect/>", at("1"))));
        assert!(!near("a1", "a"));
        // 글로 그려진 숫자는 하나만 달라도 다르다.
        assert!(!near(&at("1"), &at("1").replace("글 1", "글 2")));
        assert!(!near("<text x=\"1\">1</text>", "<text x=\"1\">2</text>"));
        assert!(near("<text x=\"1\">12</text><text x=\"3\"/>", "<text x=\"2\">12</text><text x=\"3.5\"/>"));
        assert!(near("<clipPath id=\"cell-clip-16\">", "<clipPath id=\"cell-clip-24\">"));
        assert!(!near("<path d=\"M0 0L-16 3\"/>", "<path d=\"M0 0L-24 3\"/>"));
    }

    /// 화면에 보낼 수 없을 만큼 큰 쪽도 견준다.
    #[test]
    fn a_page_too_big_to_show_is_compared() {
        let bytes = crate::testkit::hwp_fixture(2);
        let mut two = [&bytes, &bytes].map(|b| DocEngine::open(b).unwrap());
        two.iter_mut().for_each(|e| e.set_svg_cap_for_test(16));
        assert!(two[0].render_svg(0).is_err());
        let [was, now] = &mut two;
        assert_eq!(compare(was, now).unwrap(), []);
    }

    #[test]
    fn differing_counts_what_is_gone() {
        let v = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(differing(&v("가 나 다"), &v("가 나 다")), 0);
        assert_eq!(differing(&v("가 나 다"), &v("가 라 다")), 1);
        assert_eq!(differing(&v("가 나 다 라"), &v("나 다 라")), 1);
        assert_eq!(differing(&v("가"), &v("가 가 나")), 2);
    }

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn stream(head: &str, body: &str) -> Vec<u8> {
        let one = |s: &str| [&(s.encode_utf16().count() as u32).to_le_bytes()[..], &wide(s)].concat();
        records::deflate(&[one(head), one(body), vec![0; 8], vec![0xff; 4]].concat())
    }

    #[test]
    fn a_bare_script_is_not_a_script() {
        const HEAD: &str = "var Documents = XHwpDocuments;\r\nvar Document = Documents.Active_XHwpDocument;\r\n";
        const BODY: &str = "function OnDocument_New()\r\n{\r\n\t//todo : \r\n}\r\n\r\nfunction OnDocument_Open()\r\n{\r\n\t//todo : \r\n}\r\n\r\n";
        let hwp = |head: &str, body: &str| Parts::from([("/Scripts/DefaultJScript".to_string(), stream(head, body))]);
        let hwpx = |head: &str, body: &str| Parts::from([("Scripts/headerScripts".to_string(), wide(head)), ("Scripts/sourceScripts.js".to_string(), wide(body))]);
        for make in [&hwp as &dyn Fn(&str, &str) -> Parts, &hwpx] {
            assert!(!scripted(&make("", "")));
            assert!(!scripted(&make(HEAD, BODY)));
            assert!(scripted(&make(HEAD, &format!("{BODY}function 인사() {{ }}"))));
        }
        assert!(!scripted(&Parts::new()));
    }
}
