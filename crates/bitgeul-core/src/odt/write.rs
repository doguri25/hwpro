//! ODT 쓰기와 검증(첫 바퀴 F2, O1). 고친 조각만 바꿔 끼우고 `content.xml`의 나머지 바이트와 다른 zip 항목은 그대로 둔다.
//! 문단을 더하고 빼고 다시 묶는 규칙은 `blocks.rs`에 있다.
//!
//! 조각 하나를 고칠 때(`plan_frag`):
//! - 조각 안쪽을 "글 노드"로 나눈다. 글 노드는 같은 부모 요소 안에서 이어지는 글·CDATA·`text:s`·`text:tab`이다
//!   (`text:span`의 여는·닫는 태그와 쪽 자리 표시가 노드를 가른다).
//! - 원래 화면 글과 새 글의 같은 앞머리·같은 꼬리를 뺀 "바뀐 구간"을 찾고, 그 구간을 맡은 글 노드 **하나**의 바이트만
//!   새로 쓴다. 다른 노드와 `text:span`·속성 바이트는 그대로다. 안쪽이 노드 하나뿐이면(글만 있거나 span 하나가 감쌈)
//!   그 노드 = 안쪽 글 전체를 다시 쓰는 셈이다. 빈 구간에 끼워 넣기는 맞닿은 노드 가운데 왼쪽 것(없으면 오른쪽)에 붙인다.
//! - 노드 하나로 새 글을 만들 수 없으면(바뀐 구간이 노드 둘 이상에 걸침) `ODT_EDIT_UNSUPPORTED`로 거절한다.
//! - 새로 쓴 노드는 ODF 공백 규칙(`read.rs` 머리 주석)대로 다시 읽어 새 글과 같아지는지 **쓰기 전에** 흉내 내어
//!   확인한다(`collapse`). 같지 않으면 거절한다. `can_edit`도 같은 판단을 문서를 짓지 않고 한다.
//!
//! 글 쓰기: XML 이스케이프(`& < >`), 낱 공백은 앞뒤가 보이는 글자일 때만 그대로, 그 밖의 공백(이어진 공백, 노드 머리·꼬리)은
//! `text:s`(`text:c`), 탭은 `text:tab`, 줄바꿈은 `text:line-break`.
//! XML에 쓸 수 없는 글자(탭·줄바꿈 밖의 제어 문자, CR, U+FFFE·U+FFFF)는 거절한다.
//!
//! zip(`write`): 원래 차례대로, `content.xml` 밖의 항목은 `raw_copy_file`(압축된 바이트·항목 머리 그대로, `mimetype`은 첫 항목·
//! 무압축 그대로), `content.xml`만 원래 압축 방식·시각·권한·덧붙임 필드로 새로 쓴다. 고친 조각이 없으면 받은 바이트를 그대로 돌려준다.
//!
//! 검증(`verify`)과 묶음(`save`): 다시 읽은 지도에서 안 고친 조각·빈틈 바이트가 같고(문서 머리의 자동 스타일 묶음도 빈틈이라
//! 여기서 함께 본다), 고친 조각의 글이 화면 글과 같고, 더한 문단의 자리·종류·이름·스타일·글이 기대와 같고, 뺀 조각만 없고,
//! 다시 묶은 문단에 남은 글자의 `text:span`이 원래와 같고, 칸을 고친 표에서 고친 칸 밖의 바이트가 모두 같고(`verify_table`), `xml:id`가 늘지 않았고, 다른 항목의 원래 바이트·차례가 같고,
//! `mimetype`이 첫 항목·무압축으로 남았는지 본다. `save`는 검증이 실패하면 바이트를 돌려주지 않는다 — 부르는 쪽(F3)은 파일을
//! 쓰지 않는다.
//!
//! 미리 묻기: `can_write`(`can_edit`은 글 고치기 하나만)는 `save`가 쓰는 계획을 그대로 세워 보고 답한다. 원본 묶음이 다시 지어지지 않는
//! 것이면(`probe`, 열 때 한 번 해 본다) 늘 거절이다. 그래서 받아 놓고 저장에서 거절하는 일이 없다.

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use std::ops::Range;

use zip::write::FullFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::blocks::{expected, ids, marks_match, opened, plan, plan_dyed, Expected, OdtEdits, Op, Want};
use super::ink;
use super::look::Styles;
use super::object::{self, NewFile};
use super::read::{Frag, FragKind, Manifest, OdtMap, Span, CONTENT_XML, MAX_CONTENT_BYTES, MAX_MANIFEST_BYTES, MAX_SPACE_RUN, MAX_ZIP_ENTRIES};
use super::scan::{decode_text, local, EvKind, Walker};
use super::weave;
use crate::protocol::ErrorCode;

/// Zip64 덧붙임 필드 머리 번호. 쓰는 쪽이 새 크기로 따로 만든다.
const ZIP64_EXTRA_ID: u16 = 0x0001;

/// `save`가 거절한 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// 쓰기 전에 거절함(잠긴 조각 `PART_LOCKED`, 적을 수 없는 고침 `ODT_EDIT_UNSUPPORTED`, 지도와 원본이 다름 `CORRUPT`,
    /// 한도 `TOO_LARGE`, zip 쓰기 실패 `WRITE_FAILED`).
    Refused(ErrorCode),
    /// 저장본을 다시 읽어 보니 기대와 다름(`SaveReason::VerifyFailed`로 알린다).
    VerifyFailed(VerifyMismatch),
}

/// 검증에서 어긋난 곳(로그용 짧은 이름. 문서 글은 넣지 않는다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifyMismatch(pub &'static str);

/// 고침을 끼우고 검증까지 한다. 성공하면 디스크에 쓸 바이트, 실패하면 아무것도 돌려주지 않는다.
pub fn save(orig: &[u8], map: &OdtMap, edits: &OdtEdits) -> Result<Vec<u8>, SaveError> {
    let out = write(orig, map, edits).map_err(SaveError::Refused)?;
    if out.as_slice() == orig {
        as_seen(map, edits).map_err(SaveError::VerifyFailed)?;
        return Ok(out);
    }
    verify(map, orig, &out, edits).map_err(SaveError::VerifyFailed)?;
    Ok(out)
}

/// 조각 `frag`(`map.spans` 안 자리)의 글을 `new_text`로 바꿔 원본 서식대로 적을 수 있는가. 문서를 짓지 않는다.
/// 잠긴 조각·조각이 아닌 자리는 거짓. 글이 같으면 참. 다른 고침과 함께라면 `can_write`로 묻는다.
pub fn can_edit(map: &OdtMap, frag: usize, new_text: &str) -> bool {
    map.rewritable && plan_frag(map, frag, new_text).is_ok()
}

/// 고침 묶음(글 고치기·더하기·빼기·나누기·합치기) 전체를 원본 서식대로 적을 수 있는가. 문서를 짓지 않는다.
/// `Ok`면 이 지도의 원본에 대한 `save`가 거절하지 않는다. 잠긴 조각을 건드리면 `PART_LOCKED`, 그 밖은 `ODT_EDIT_UNSUPPORTED`.
pub fn can_write(map: &OdtMap, edits: &OdtEdits) -> Result<(), ErrorCode> {
    let ops = plan(map, edits)?;
    if ops.is_empty() {
        return Ok(());
    }
    if !map.rewritable || (!edits.files.is_empty() && map.manifest.is_none()) {
        return Err(ErrorCode::OdtEditUnsupported);
    }
    let more: usize = ops.iter().map(|o| o.bytes.len()).sum();
    if (map.content_xml().len() + more) as u64 > MAX_CONTENT_BYTES {
        return Err(ErrorCode::TooLarge);
    }
    Ok(())
}

/// 원본 묶음에서 `content.xml`만 바꿔 다시 짓고 나머지 항목이 그대로인지 해 본다. 지도를 만들 때 한 번 부른다.
pub(super) fn probe(orig: &[u8], map: &OdtMap) -> bool {
    rezip(orig, map, b"<x/>", &[]).is_ok_and(|out| same_other_entries(orig, &out, map, &[]).is_ok())
}

/// 고침을 끼운 `.odt` 바이트. 검증은 하지 않는다(`save`를 쓴다). 바꿀 것이 없으면 받은 바이트 그대로다.
/// - 조각이 아닌 자리, 같은 자리 두 번, 적을 수 없는 고침 → `ODT_EDIT_UNSUPPORTED`. 잠긴 조각 → `PART_LOCKED`.
/// - `map`이 `orig`에서 읽은 것이 아님, 항목 이름 겹침 → `CORRUPT`. 한도 → `TOO_LARGE`.
pub fn write(orig: &[u8], map: &OdtMap, edits: &OdtEdits) -> Result<Vec<u8>, ErrorCode> {
    let ops = plan(map, edits)?;
    if ops.is_empty() {
        return Ok(orig.to_vec());
    }
    let xml = map.content_xml();
    let mut content = Vec::with_capacity(xml.len() + 64);
    let mut cursor = 0;
    for op in &ops {
        content.extend_from_slice(xml.get(cursor..op.at.start).ok_or(ErrorCode::OdtEditUnsupported)?);
        content.extend_from_slice(&op.bytes);
        cursor = op.at.end;
    }
    content.extend_from_slice(&xml[cursor..]);
    if content.len() as u64 > MAX_CONTENT_BYTES {
        return Err(ErrorCode::TooLarge);
    }
    let out = rezip(orig, map, &content, &edits.files)?;
    if out.len() as u64 > crate::fsio::MAX_FILE_BYTES {
        return Err(ErrorCode::TooLarge);
    }
    Ok(out)
}

/// 저장본 `out`을 다시 읽어 원본(`orig_map`·`orig`)과 기대(`edits`)에 맞는지 본다.
pub fn verify(orig_map: &OdtMap, orig: &[u8], out: &[u8], edits: &OdtEdits) -> Result<(), VerifyMismatch> {
    let bad = VerifyMismatch;
    let out_map = OdtMap::read(out, usize::MAX, &orig_map.shut_lists()).map_err(|_| bad("다시 열 수 없음"))?;
    if orig_map.mimetype_first_stored && !out_map.mimetype_first_stored {
        return Err(bad("mimetype 자리"));
    }
    if out_map.content.index != orig_map.content.index || out_map.content.compression != orig_map.content.compression
    {
        return Err(bad("content.xml 항목"));
    }
    // 문서 머리에는 새 스타일만 더해졌어야 한다. 그 스타일이 화면의 모양을 내는지는 글자마다 풀어서 본다.
    let (dye, _) = plan_dyed(orig_map, edits).map_err(|_| bad("고침을 세울 수 없음"))?;
    verify_flow(orig_map, &out_map, edits, dye.as_ref(), Some(out_map.styles()))?;
    if edits.makes_paras() {
        // 하나뿐이어야 하는 값이 새 문단으로 베껴지지 않았는가(원본에 이미 겹친 것은 원본 탓이다).
        let (before, after) = (ids(orig_map), ids(&out_map));
        let mut before = before.map_err(|_| bad("id 읽기"))?.into_iter().peekable();
        for id in after.map_err(|_| bad("id 읽기"))? {
            while before.next_if(|b| *b < id).is_some() {}
            if before.next_if_eq(&id).is_none() {
                return Err(bad("id 겹침"));
            }
        }
    }
    as_seen(&out_map, edits)?;
    same_other_entries(orig, out, orig_map, &edits.files).map_err(bad)
}

/// 저장본이 화면에 보이던 모양과 같은가.
fn as_seen(out: &OdtMap, edits: &OdtEdits) -> Result<(), VerifyMismatch> {
    edits.seen.as_ref().map_or(Ok(()), |s| super::seen::check(out, s).map_err(VerifyMismatch))
}

/// 본문(또는 칸 하나) 안쪽이 기대와 같은가.
/// `dye`는 문서 머리에 끼운 새 스타일이고, `styles`는 저장본의 스타일이다(없으면 글자의 모양은 보지 않는다).
pub(super) fn verify_flow(orig_map: &OdtMap, out_map: &OdtMap, edits: &OdtEdits, dye: Option<&Op>, styles: Option<&Styles>) -> Result<(), VerifyMismatch> {
    let bad = VerifyMismatch;
    let inked = |f: &Frag, inks: &Option<ink::Inks>| match (inks, styles) {
        (Some(i), Some(s)) => ink::matches(s, f, i),
        _ => true,
    };
    let Expected { frags: want, tail: want_tail, places } = expected(orig_map, edits, dye).map_err(|_| bad("기대를 세울 수 없음"))?;
    if out_map.spans.iter().filter(|s| matches!(s, Span::Frag(_))).count() != want.len() {
        return Err(bad("조각 수"));
    }
    let open_tag = |m: &OdtMap, f: &Frag| m.content_xml().get(f.open_tag.clone()).map(<[u8]>::to_vec);
    let mut want = want.into_iter();
    // 문서 머리와 본문 첫 공백처럼 빈틈이 잇달아 오기도 한다.
    let mut gap: Vec<u8> = Vec::new();
    for (at, span) in out_map.spans.iter().enumerate() {
        let Span::Frag(got) = span else {
            gap.extend_from_slice(out_map.slice(span));
            continue;
        };
        let Some((want_gap, want)) = want.next() else { return Err(bad("조각 수")) };
        if std::mem::take(&mut gap) != want_gap {
            return Err(bad("빈틈 바이트"));
        }
        match want {
            Want::Same(f) => {
                if f.hash != got.hash {
                    return Err(bad("안 고친 조각 바이트"));
                }
            }
            Want::Table(i) => verify_table(orig_map, i, out_map, at, edits, styles)?,
            Want::Object(o, style) => object::check(orig_map, o, &style, out_map, at, styles).map_err(bad)?,
            Want::Sized(i, size) => object::check_size(orig_map, i, size, out_map, at).map_err(bad)?,
            Want::Edited { frag: f, text, marks, inks } => {
                if got.plain_text != text || got.kind != f.kind || got.qname != f.qname {
                    return Err(bad("고친 조각 글"));
                }
                if !f.empty_element && open_tag(orig_map, f) != open_tag(out_map, got) {
                    return Err(bad("고친 조각 여는 태그"));
                }
                if got.style != f.style {
                    return Err(bad("고친 조각 스타일"));
                }
                if !marks_match(out_map, got, &marks) {
                    return Err(bad("고친 조각 서식"));
                }
                if !inked(got, &inks) {
                    return Err(bad("고친 조각 모양"));
                }
            }
            Want::New { kind, qname, style, text, marks, inks } => {
                if got.kind != kind || got.qname != qname || !got.editable {
                    return Err(bad("더한 조각 종류"));
                }
                if got.plain_text != text {
                    return Err(bad("더한 조각 글"));
                }
                if got.style != style {
                    return Err(bad("더한 조각 스타일"));
                }
                if !marks_match(out_map, got, &marks) {
                    return Err(bad("더한 조각 서식"));
                }
                if !inked(got, &inks) {
                    return Err(bad("더한 조각 모양"));
                }
            }
        }
    }
    if gap != want_tail {
        return Err(bad("빈틈 바이트"));
    }
    // 문단마다 목록의 깊이와 번호가 화면과 같아야 한다.
    let own = |m: &OdtMap| m.spans.iter().filter_map(|s| if let Span::Frag(f) = s { Some(weave::place_of(f)) } else { None }).collect::<Vec<_>>();
    let (got, was) = (own(out_map), own(orig_map));
    if if places.is_empty() { got.iter().flatten().ne(was.iter().flatten()) } else { got != places } {
        return Err(bad("목록의 자리"));
    }
    Ok(())
}

/// 칸 안만 고친 표: 고친 칸의 안쪽은 본문과 같은 검사로 보고, 그 밖의 바이트(다른 칸, 칸 태그, 덮인 칸, 열 정의)는 모두 같아야 한다.
fn verify_table(orig_map: &OdtMap, i: usize, out_map: &OdtMap, j: usize, edits: &OdtEdits, styles: Option<&Styles>) -> Result<(), VerifyMismatch> {
    let bad = VerifyMismatch;
    if let Some(shape) = edits.shapes.get(&i) {
        return super::reshape::check_at(orig_map, i, edits, shape, out_map, j, styles).map_err(bad);
    }
    let (Some(f), Some(g), Some(a), Some(b)) = (orig_map.frag(i), out_map.frag(j), orig_map.table(i), out_map.table(j)) else {
        return Err(bad("표가 사라짐"));
    };
    if a.grid != b.grid || a.cells.len() != b.cells.len() {
        return Err(bad("표 짜임"));
    }
    let (x, y) = (orig_map.content_xml(), out_map.content_xml());
    let (mut from, mut to) = (f.range.start, g.range.start);
    for ((_, k), e) in edits.cells.range((i, 0)..=(i, usize::MAX)) {
        let (Some(c), Some(d)) = (a.cells.get(*k), b.cells.get(*k)) else { return Err(bad("표 짜임")) };
        let opens = c.empty_element && !d.empty_element;
        let (c_tag, d_tag) = (&x[c.open_tag.clone()], &y[d.open_tag.clone()]);
        if x[from..c.range.start] != y[to..d.range.start] || (if opens { opened(c_tag) != d_tag } else { c_tag != d_tag }) {
            return Err(bad("칸 밖 바이트"));
        }
        verify_flow(&c.map, &d.map, e, None, styles)?;
        (from, to) = if opens { (c.range.end, d.range.end) } else { (c.inner_range.end, d.inner_range.end) };
    }
    if x[from..f.range.end] != y[to..g.range.end] {
        return Err(bad("칸 밖 바이트"));
    }
    Ok(())
}

// ---- 조각 고치기 ----

/// 글 노드 안의 낱 글자. `Soft`는 원문 글(공백 글자는 공백 규칙을 받음), `Hard`는 `text:s`·`text:tab`·`text:line-break`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Soft(char),
    Hard(char),
}

struct Node {
    /// `content.xml` 안 바이트 범위.
    bytes: Range<usize>,
    /// `Inner::items` 안 범위.
    items: Range<usize>,
}

struct Inner {
    /// (글자, 노드 번호).
    items: Vec<(Item, usize)>,
    nodes: Vec<Node>,
}

/// 조각 하나의 새 바이트. 글이 같으면 `None`.
pub(super) fn plan_frag(map: &OdtMap, i: usize, new_text: &str) -> Result<Option<Vec<u8>>, ErrorCode> {
    let f = map.frag(i).ok_or(ErrorCode::OdtEditUnsupported)?;
    if !f.editable || f.kind == FragKind::Locked {
        return Err(ErrorCode::PartLocked);
    }
    if new_text == f.plain_text {
        return Ok(None);
    }
    if !new_text.chars().all(writable) {
        return Err(ErrorCode::OdtEditUnsupported);
    }
    // 조각 바이트만 본다(고칠 때마다 부르므로 문서 전체를 훑지 않는다).
    let xml = map.content_xml();
    let src = xml
        .get(f.range.clone())
        .and_then(|b| std::str::from_utf8(b).ok())
        .ok_or(ErrorCode::Corrupt)?;
    let inner = scan_inner(src, f.range.start)?;
    let (old, owners) = collapse(&inner.items);
    if old.iter().collect::<String>() != f.plain_text {
        // 우리 흉내가 읽기와 다르게 본다 — 고쳐 쓰면 무엇이 바뀔지 장담할 수 없다.
        return Err(ErrorCode::OdtEditUnsupported);
    }
    let new: Vec<char> = new_text.chars().collect();
    let prefix = text_prefix(&f.qname);

    if inner.nodes.is_empty() {
        // 안쪽에 글이 없다(빈 문단, 빈 span뿐). 새 글을 통째로 넣는다.
        let (enc, items) = encode(&new, false, false, prefix);
        let sim: Vec<(Item, usize)> = items.into_iter().map(|it| (it, 0)).collect();
        if collapse(&sim).0 != new {
            return Err(ErrorCode::OdtEditUnsupported);
        }
        return Ok(Some(insert_into_empty(xml, f, &enc)));
    }

    for n in candidates(&inner, &old, &owners, &new) {
        if let Some(enc) = try_node(&inner, &old, &owners, &new, n, prefix) {
            let node = &inner.nodes[n];
            let mut out = Vec::with_capacity(f.range.len() + enc.len());
            out.extend_from_slice(&xml[f.range.start..node.bytes.start]);
            out.extend_from_slice(enc.as_bytes());
            out.extend_from_slice(&xml[node.bytes.end..f.range.end]);
            return Ok(Some(out));
        }
    }
    Err(ErrorCode::OdtEditUnsupported)
}

/// `text:s`가 뜻하는 공백 수(`text:c`, 없으면 1).
pub(super) fn space_run(attrs: &[(String, String)]) -> usize {
    attrs
        .iter()
        .find(|(k, _)| local(k) == "c")
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, MAX_SPACE_RUN)
}

/// XML 1.0 글로 쓸 수 있고 우리가 적을 줄 아는 글자인가.
pub(super) fn writable(c: char) -> bool {
    !matches!(c, '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// 조각 요소 이름의 접두어(`text:p` → `text`). 기본 이름공간이면 빈 글.
pub(super) fn text_prefix(qname: &str) -> &str {
    qname.split_once(':').map_or("", |(p, _)| p)
}

/// 조각 안쪽을 글 노드로 나눈다. `src`는 조각 바이트, `base`는 그 시작 자리. 고칠 수 있는 조각(F1 `editable`)만 온다.
fn scan_inner(src: &str, base: usize) -> Result<Inner, ErrorCode> {
    let mut w = Walker::new(src);
    let mut items: Vec<(Item, usize)> = Vec::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut open = false;
    let unsupported = ErrorCode::OdtEditUnsupported;

    while let Some(ev) = w.next_ev().map_err(|_| ErrorCode::Corrupt)? {
        if ev.depth == 0 {
            // 조각 자신의 여는·닫는 태그.
            continue;
        }
        let at = base + ev.range.start..base + ev.range.end;
        let mut add: Vec<Item> = Vec::new();
        match &ev.kind {
            EvKind::Text => {
                let mut s = String::new();
                decode_text(&src[ev.range.clone()], &mut s)?;
                add.extend(s.chars().map(Item::Soft));
            }
            EvKind::CData { inner } => add.extend(src[inner.clone()].chars().map(Item::Soft)),
            EvKind::Open { name, attrs, empty, .. } => match local(name) {
                "span" => {
                    open = false;
                    continue;
                }
                // 쪽 자리 표시는 그 자리에 둔다.
                "soft-page-break" if *empty => {
                    open = false;
                    continue;
                }
                "s" if *empty => add.extend(std::iter::repeat_n(Item::Hard(' '), space_run(attrs))),
                "tab" if *empty => add.push(Item::Hard('\t')),
                "line-break" if *empty => add.push(Item::Hard('\n')),
                _ => return Err(unsupported),
            },
            EvKind::Close { name, .. } => {
                if local(name) == "span" {
                    open = false;
                    continue;
                }
                return Err(unsupported);
            }
            EvKind::Comment | EvKind::Pi | EvKind::Doctype => return Err(unsupported),
        }
        if !open {
            nodes.push(Node { bytes: at.clone(), items: items.len()..items.len() });
            open = true;
        }
        let idx = nodes.len() - 1;
        let node = &mut nodes[idx];
        node.bytes.end = at.end;
        items.extend(add.into_iter().map(|it| (it, idx)));
        node.items.end = items.len();
    }
    Ok(Inner { items, nodes })
}

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// 문단 하나의 글자들을 ODF 공백 규칙대로 읽은 화면 글(`read.rs`의 `Collect`와 같은 규칙)과 글자마다 맡은 노드.
/// 미뤄 둔 공백 하나는 그 공백 줄을 연 노드가 맡는다.
pub(super) fn collapse(items: &[(Item, usize)]) -> (Vec<char>, Vec<usize>) {
    let mut out = Vec::new();
    let mut owners = Vec::new();
    let mut started = false;
    let mut pending: Option<usize> = None;
    for &(it, n) in items {
        let c = match it {
            Item::Soft(c) if is_ws(c) => {
                if started && pending.is_none() {
                    pending = Some(n);
                }
                continue;
            }
            Item::Soft(c) | Item::Hard(c) => c,
        };
        if let Some(p) = pending.take() {
            out.push(' ');
            owners.push(p);
        }
        started = true;
        out.push(c);
        owners.push(n);
    }
    (out, owners)
}

/// 바뀐 구간을 맡을 수 있는 노드 차례. 구간을 맡은 노드들, 그다음 왼쪽·오른쪽 이웃.
/// 빈 구간(끼워 넣기)은 왼쪽 노드를 먼저 본다.
fn candidates(inner: &Inner, old: &[char], owners: &[usize], new: &[char]) -> Vec<usize> {
    if old.is_empty() {
        return (0..inner.nodes.len()).collect();
    }
    let p = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = (old.len() - p).min(new.len() - p);
    let s = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    let oe = old.len() - s;
    let mut order: Vec<usize> = Vec::new();
    let mut push = |n: usize| {
        if !order.contains(&n) {
            order.push(n);
        }
    };
    if oe == p {
        if p > 0 {
            push(owners[p - 1]);
        }
        if p < old.len() {
            push(owners[p]);
        }
    } else {
        for &n in &owners[p..oe] {
            push(n);
        }
        if p > 0 {
            push(owners[p - 1]);
        }
        if oe < old.len() {
            push(owners[oe]);
        }
    }
    order
}

/// 노드 `n` 하나만 새로 써서 새 글을 만들 수 있으면 그 노드의 새 바이트.
fn try_node(
    inner: &Inner,
    old: &[char],
    owners: &[usize],
    new: &[char],
    n: usize,
    prefix: &str,
) -> Option<String> {
    // 노드 n이 맡은 글자 범위(맡은 것이 없으면 그 자리의 빈 범위). 맡은 노드 번호는 글 차례대로 늘어난다.
    let ns = owners.iter().take_while(|&&o| o < n).count();
    let ne = ns + owners[ns..].iter().take_while(|&&o| o == n).count();
    let left = &old[..ns];
    let right = &old[ne..];
    let node = &inner.nodes[n];
    let before = &inner.items[..node.items.start];
    let after = &inner.items[node.items.end..];

    for lcut in 0..=usize::from(left.last() == Some(&' ')) {
        for rcut in 0..=usize::from(right.first() == Some(&' ')) {
            let lp = &left[..left.len() - lcut];
            let rp = &right[rcut..];
            if lp.len() + rp.len() > new.len() || !new.starts_with(lp) || !new.ends_with(rp) {
                continue;
            }
            let x = &new[lp.len()..new.len() - rp.len()];
            // 그대로 적은 공백(원문에 가까운 꼴)을 먼저 해 보고, 읽기가 어긋나면 `text:s`로.
            let lead_opts: &[bool] = if x.first() == Some(&' ') { &[true, false] } else { &[false] };
            let trail_opts: &[bool] = if x.last() == Some(&' ') { &[true, false] } else { &[false] };
            for &lead in lead_opts {
                for &trail in trail_opts {
                    let (enc, items) = encode(x, lead, trail, prefix);
                    let mut sim = Vec::with_capacity(before.len() + items.len() + after.len());
                    sim.extend_from_slice(before);
                    sim.extend(items.into_iter().map(|it| (it, n)));
                    sim.extend_from_slice(after);
                    if collapse(&sim).0 == new {
                        return Some(enc);
                    }
                }
            }
        }
    }
    None
}

/// 글을 ODT 글 노드 바이트로 적는다. `lead_soft`·`trail_soft`가 참이면 머리·꼬리의 낱 공백을 `text:s` 대신 그대로 적는다
/// (이웃 노드의 공백과 하나로 읽히게 해야 할 때).
pub(super) fn encode(x: &[char], lead_soft: bool, trail_soft: bool, prefix: &str) -> (String, Vec<Item>) {
    let el = |name: &str| {
        if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}:{name}")
        }
    };
    let mut out = String::with_capacity(x.len() + 16);
    let mut items = Vec::with_capacity(x.len());
    let mut i = 0;
    while i < x.len() {
        let c = x[i];
        if c == ' ' {
            let j = i + x[i..].iter().take_while(|&&c| c == ' ').count();
            let k = j - i;
            let inside = i > 0 && j < x.len() && !is_ws(x[i - 1]) && !is_ws(x[j]);
            let soft = k == 1 && (inside || (i == 0 && lead_soft) || (j == x.len() && trail_soft));
            if soft {
                out.push(' ');
                items.push(Item::Soft(' '));
            } else if prefix.is_empty() {
                // 기본 이름공간이면 `text:c`를 붙일 접두어가 없다 — 낱 `s`를 여럿 쓴다.
                for _ in 0..k {
                    out.push_str("<s/>");
                }
                items.extend(std::iter::repeat_n(Item::Hard(' '), k));
            } else {
                let mut left = k;
                while left > 0 {
                    let run = left.min(MAX_SPACE_RUN);
                    if run == 1 {
                        out.push_str(&format!("<{}/>", el("s")));
                    } else {
                        out.push_str(&format!("<{} {}=\"{run}\"/>", el("s"), el("c")));
                    }
                    left -= run;
                }
                items.extend(std::iter::repeat_n(Item::Hard(' '), k));
            }
            i = j;
            continue;
        }
        match c {
            '\t' => {
                out.push_str(&format!("<{}/>", el("tab")));
                items.push(Item::Hard('\t'));
            }
            '\n' => {
                out.push_str(&format!("<{}/>", el("line-break")));
                items.push(Item::Hard('\n'));
            }
            '&' => {
                out.push_str("&amp;");
                items.push(Item::Soft(c));
            }
            '<' => {
                out.push_str("&lt;");
                items.push(Item::Soft(c));
            }
            '>' => {
                out.push_str("&gt;");
                items.push(Item::Soft(c));
            }
            _ => {
                out.push(c);
                items.push(Item::Soft(c));
            }
        }
        i += 1;
    }
    (out, items)
}

/// 글 노드가 없는 조각에 글을 넣는다. 빈 요소(`<text:p/>`)는 여닫는 태그로 풀어 쓴다.
fn insert_into_empty(b: &[u8], f: &Frag, enc: &str) -> Vec<u8> {
    if f.empty_element {
        let tag = &b[f.open_tag.clone()];
        let head = tag.strip_suffix(b"/>").unwrap_or(tag).trim_ascii_end();
        let mut out = Vec::with_capacity(tag.len() + enc.len() + f.qname.len() + 4);
        out.extend_from_slice(head);
        out.push(b'>');
        out.extend_from_slice(enc.as_bytes());
        out.extend_from_slice(format!("</{}>", f.qname).as_bytes());
        return out;
    }
    let at = f.outer_span.as_ref().map_or(f.inner_range.end, |s| s.open.end);
    let mut out = Vec::with_capacity(f.range.len() + enc.len());
    out.extend_from_slice(&b[f.range.start..at]);
    out.extend_from_slice(enc.as_bytes());
    out.extend_from_slice(&b[at..f.range.end]);
    out
}

// ---- zip ----

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// 항목 이름이 겹치지 않는가(이름 바이트로). 항목 수 한도도 본다.
fn check_names(z: &mut Zip<'_>) -> Result<(), ErrorCode> {
    if z.len() > MAX_ZIP_ENTRIES {
        return Err(ErrorCode::Corrupt);
    }
    let mut names = HashSet::new();
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|_| ErrorCode::Corrupt)?;
        if !names.insert(f.name_raw().to_vec()) {
            return Err(ErrorCode::Corrupt);
        }
    }
    Ok(())
}

/// 더할 파일들 가운데 원본에 아직 없는 것. 같은 이름의 다른 파일이 있으면 거절한다.
fn missing<'a>(z: &mut Zip<'_>, files: &'a [NewFile]) -> Result<Vec<&'a NewFile>, ErrorCode> {
    let mut out: Vec<&NewFile> = Vec::new();
    for f in files {
        let same = match z.index_for_name(&f.name) {
            Some(i) => {
                let mut v = Vec::new();
                let e = z.by_index(i).map_err(|_| ErrorCode::Corrupt)?;
                e.take(f.bytes.len() as u64 + 1).read_to_end(&mut v).map_err(|_| ErrorCode::Corrupt)?;
                Some(v == f.bytes[..])
            }
            None => out.iter().find(|o| o.name == f.name).map(|o| o.bytes == f.bytes),
        };
        match same {
            Some(true) => {}
            Some(false) => return Err(ErrorCode::OdtEditUnsupported),
            None => out.push(f),
        }
    }
    Ok(out)
}

/// 새 파일의 줄을 더한 `manifest.xml`.
fn listed(m: &Manifest, files: &[&NewFile]) -> Result<String, ErrorCode> {
    let mut out = m.xml[..m.at].to_owned();
    let p = &m.prefix;
    for f in files {
        let kind = object::media(&f.name).ok_or(ErrorCode::OdtEditUnsupported)?;
        out.push_str(&format!("<{p}file-entry {p}full-path=\"{}\" {p}media-type=\"{kind}\"/>", super::blocks::attr_value(&f.name)));
    }
    out.push_str(&m.xml[m.at..]);
    Ok(out)
}

/// 원래 차례대로 항목을 옮기고 `content.xml`만 새로 쓴다. 새 그림 파일(`files`)이 있으면 끝에 더하고 `manifest.xml`에 적는다.
fn rezip(orig: &[u8], map: &OdtMap, content: &[u8], files: &[NewFile]) -> Result<Vec<u8>, ErrorCode> {
    let mut z = ZipArchive::new(Cursor::new(orig)).map_err(|_| ErrorCode::Corrupt)?;
    check_names(&mut z)?;
    let fresh = missing(&mut z, files)?;
    let manifest = match (&map.manifest, fresh.is_empty()) {
        (_, true) => None,
        (Some(m), false) => Some((m.index, listed(m, &fresh)?)),
        (None, false) => return Err(ErrorCode::OdtEditUnsupported),
    };
    let ci = map.content.index;
    // 지도가 이 원본에서 읽은 것인지: 같은 자리의 `content.xml`을 풀어 지도의 바이트와 견준다.
    {
        let f = z.by_index(ci).map_err(|_| ErrorCode::Corrupt)?;
        if f.name_raw() != CONTENT_XML.as_bytes() || f.size() > MAX_CONTENT_BYTES {
            return Err(ErrorCode::Corrupt);
        }
        let mut v = Vec::new();
        f.take(MAX_CONTENT_BYTES + 1).read_to_end(&mut v).map_err(|_| ErrorCode::Corrupt)?;
        if v != map.content_xml() {
            return Err(ErrorCode::Corrupt);
        }
    }

    let werr = |_| ErrorCode::WriteFailed;
    let mut zw = ZipWriter::new(Cursor::new(Vec::with_capacity(orig.len() + content.len() / 4)));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|_| ErrorCode::Corrupt)?;
        let content = match &manifest {
            _ if i == ci => content,
            Some((k, xml)) if i == *k => xml.as_bytes(),
            _ => {
                zw.raw_copy_file(f).map_err(werr)?;
                continue;
            }
        };
        let opts = content_options(&f, content.len())?;
        let name = f.name().map_err(|_| ErrorCode::Corrupt)?.into_owned();
        drop(f);
        zw.start_file(name, opts).map_err(werr)?;
        zw.write_all(content).map_err(|_| ErrorCode::WriteFailed)?;
    }
    for f in fresh {
        // 그림은 이미 눌러 담은 것이라 그대로 둔다.
        let opts = FullFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zw.start_file(f.name.as_str(), opts).map_err(werr)?;
        zw.write_all(&f.bytes).map_err(|_| ErrorCode::WriteFailed)?;
    }
    zw.set_raw_comment(z.comment().into()).map_err(werr)?;
    Ok(zw.finish().map_err(werr)?.into_inner())
}

/// 새로 쓰는 `content.xml` 항목의 머리: 원래 압축 방식·시각·권한·주석·덧붙임 필드(Zip64는 쓰는 쪽이 새로 만든다).
fn content_options<R: Read>(
    f: &zip::read::ZipFile<'_, R>,
    len: usize,
) -> Result<FullFileOptions<'static, 'static>, ErrorCode> {
    let mut opts = f
        .options()
        .large_file(len as u64 >= u32::MAX as u64 || f.compressed_size().max(f.size()) >= u32::MAX as u64)
        .into_full_options();
    if !f.comment().is_empty() {
        opts = opts.with_file_comment(f.comment());
    }
    if let Some(extra) = f.extra_data() {
        let mut rest = extra.as_slice();
        while rest.len() >= 4 {
            let id = u16::from_le_bytes([rest[0], rest[1]]);
            let n = usize::from(u16::from_le_bytes([rest[2], rest[3]]));
            let Some(data) = rest.get(4..4 + n) else {
                break;
            };
            if id != ZIP64_EXTRA_ID {
                opts.add_extra_field(id, data, false).map_err(|_| ErrorCode::WriteFailed)?;
            }
            rest = &rest[4 + n..];
        }
    }
    Ok(opts)
}

/// `content.xml` 밖의 항목이 이름·차례·압축된 바이트·머리 값까지 같은가. 새 그림 파일(`files`)이 있으면 그것만 끝에 더해졌고 `manifest.xml`에는
/// 그 줄들만 늘었어야 한다.
fn same_other_entries(orig: &[u8], out: &[u8], map: &OdtMap, files: &[NewFile]) -> Result<(), &'static str> {
    let ci = map.content.index;
    let mut a = ZipArchive::new(Cursor::new(orig)).map_err(|_| "원본 zip")?;
    let mut b = ZipArchive::new(Cursor::new(out)).map_err(|_| "저장본 zip")?;
    let more = missing(&mut a, files).map_err(|_| "새 파일")?;
    if a.len() + more.len() != b.len() {
        return Err("항목 수");
    }
    for (i, f) in more.iter().enumerate() {
        let mut v = Vec::new();
        let e = b.by_index(a.len() + i).map_err(|_| "새 파일 읽기")?;
        if e.name_raw() != f.name.as_bytes() {
            return Err("새 파일 이름");
        }
        e.take(f.bytes.len() as u64 + 1).read_to_end(&mut v).map_err(|_| "새 파일 읽기")?;
        if v != f.bytes[..] {
            return Err("새 파일 바이트");
        }
    }
    let manifest = map.manifest.as_ref().filter(|_| !more.is_empty());
    if manifest.is_none() && !more.is_empty() {
        return Err("파일 목록");
    }
    if a.comment() != b.comment() {
        return Err("zip 주석");
    }
    let mut names = HashSet::new();
    for i in 0..a.len() {
        let fa = a.by_index_raw(i).map_err(|_| "원본 항목")?;
        let fb = b.by_index_raw(i).map_err(|_| "저장본 항목")?;
        if fa.name_raw() != fb.name_raw() {
            return Err("항목 이름·차례");
        }
        if !names.insert(fb.name_raw().to_vec()) {
            return Err("항목 이름 겹침");
        }
        if fa.compression() != fb.compression() {
            return Err("항목 압축");
        }
        if let Some(m) = manifest.filter(|m| m.index == i) {
            drop((fa, fb));
            same_list(&m.xml, &text_of(&mut b, i)?, &more)?;
            continue;
        }
        if i == ci {
            // 새로 쓴 항목. 시각은 원래 값이 zip 날짜로 맞지 않으면 쓰는 쪽이 기본값으로 바꾸므로 견주지 않는다.
            continue;
        }
        if fa.last_modified() != fb.last_modified() || fa.unix_mode() != fb.unix_mode() {
            return Err("항목 머리");
        }
        if fa.crc32() != fb.crc32() || fa.compressed_size() != fb.compressed_size() || fa.size() != fb.size() {
            return Err("항목 크기");
        }
        drop((fa, fb));
        let (ra, rb) = (raw_bytes(&mut a, i)?, raw_bytes(&mut b, i)?);
        if ra != rb {
            return Err("항목 바이트");
        }
    }
    Ok(())
}

fn text_of(z: &mut Zip<'_>, i: usize) -> Result<String, &'static str> {
    let mut v = String::new();
    let f = z.by_index(i).map_err(|_| "항목 읽기")?;
    f.take(2 * MAX_MANIFEST_BYTES).read_to_string(&mut v).map_err(|_| "항목 읽기")?;
    Ok(v)
}

/// 저장본의 파일 목록 `now`가 원본 `was`에 `more`의 줄만 끝에 더한 것인가. 바이트로도 뜻으로도 본다.
fn same_list(was: &str, now: &str, more: &[&NewFile]) -> Result<(), &'static str> {
    let read = |xml: &str| Manifest::entries(xml).map_err(|_| "파일 목록 읽기");
    let (mut want, got) = (read(was)?, read(now)?);
    want.extend(more.iter().map(|f| (f.name.clone(), object::media(&f.name).unwrap_or_default().to_owned())));
    let head = was.bytes().zip(now.bytes()).take_while(|(a, b)| a == b).count();
    let tail = was.bytes().rev().zip(now.bytes().rev()).take_while(|(a, b)| a == b).count();
    if want == got && head + tail >= was.len() { Ok(()) } else { Err("파일 목록") }
}

fn raw_bytes(z: &mut Zip<'_>, i: usize) -> Result<Vec<u8>, &'static str> {
    let f = z.by_index_raw(i).map_err(|_| "항목 읽기")?;
    let mut v = Vec::new();
    f.take(crate::fsio::MAX_FILE_BYTES + 1)
        .read_to_end(&mut v)
        .map_err(|_| "항목 읽기")?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soft(s: &str) -> Vec<(Item, usize)> {
        s.chars().map(|c| (Item::Soft(c), 0)).collect()
    }

    #[test]
    fn collapse_follows_odf_rules() {
        let (out, _) = collapse(&soft("  가  \n 나 "));
        assert_eq!(out.iter().collect::<String>(), "가 나");
    }

    #[test]
    fn encode_roundtrips_alone() {
        for x in ["가 나", "  앞", "뒤  ", "a  b\tc", " ", "x\ny", "<&>"] {
            let chars: Vec<char> = x.chars().collect();
            let (_, items) = encode(&chars, false, false, "text");
            let sim: Vec<(Item, usize)> = items.into_iter().map(|i| (i, 0)).collect();
            assert_eq!(collapse(&sim).0, chars, "{x:?}");
        }
        let (enc, _) = encode(&"a   b".chars().collect::<Vec<_>>(), false, false, "t");
        assert_eq!(enc, "a<t:s t:c=\"3\"/>b");
    }
}
