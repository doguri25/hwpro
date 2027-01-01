//! HWP5 레코드 스트림과 CFB 도구(스파이크 `spikes/m2-preserve/src/preserve.rs`에서 옮겨 정리).
//!
//! 레코드 머리 4바이트: 태그 10비트, level 10비트, 크기 12비트(0xfff면 뒤 4바이트가 크기).
//! 보존 단위 = level 0 레코드 하나와 그 뒤 level>0 레코드 묶음. 본문에서는 최상위 문단 하나.
//! 여기 함수는 모두 패닉하지 않고 잘못된 입력을 `PreserveError::Parse`로 돌려준다.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use sha2::{Digest, Sha256};

use super::{PreserveError, UnitHash};

pub const TAG_DOCUMENT_PROPERTIES: u16 = 16;
pub const TAG_PARA_HEADER: u16 = 66;
pub const TAG_PARA_LINE_SEG: u16 = 69;
pub const TAG_PARA_TEXT: u16 = 67;
pub const TAG_CTRL_HEADER: u16 = 71;
pub const TAG_LIST_HEADER: u16 = 72;
pub const TAG_PAGE_DEF: u16 = 73;
pub const TAG_SHAPE_COMPONENT: u16 = 76;
pub const TAG_TABLE: u16 = 77;
pub const TAG_MEMO_LIST: u16 = 93;
/// PARA_HEADER 몸에서 줄 수(u16)가 놓인 자리.
pub(super) const LINE_COUNT_AT: std::ops::Range<usize> = 16..18;
/// PARA_LINE_SEG 항목 하나의 크기.
const LINE_SEG_ITEM: usize = 36;

/// 레코드 하나의 자리(스트림 안 바이트 위치).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rec {
    pub tag: u16,
    pub level: u16,
    /// 머리 시작.
    pub start: usize,
    /// 몸 시작.
    pub body: usize,
    /// 몸 끝(다음 레코드 시작).
    pub end: usize,
}

/// 보존 단위 하나: 스트림 안 `[start, end)`, 첫 레코드 태그.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub start: usize,
    pub end: usize,
    pub tag: u16,
}

fn parse_err(what: impl Into<String>) -> PreserveError {
    PreserveError::Parse(what.into())
}

/// 풀린 레코드 스트림을 레코드 열로 자른다. 머리가 잘렸거나 크기가 스트림을 넘으면 `Parse`.
pub fn parse_recs(b: &[u8]) -> Result<Vec<Rec>, PreserveError> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let start = i;
        let head = b.get(i..i + 4).ok_or_else(|| parse_err(format!("레코드 머리가 잘림({start})")))?;
        let h = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        i += 4;
        let tag = (h & 0x3ff) as u16;
        let level = ((h >> 10) & 0x3ff) as u16;
        let mut size = (h >> 20) as usize;
        if size == 0xfff {
            let ext = b.get(i..i + 4).ok_or_else(|| parse_err(format!("레코드 확장 크기가 잘림({start})")))?;
            size = u32::from_le_bytes([ext[0], ext[1], ext[2], ext[3]]) as usize;
            i += 4;
        }
        let end = i.checked_add(size).filter(|e| *e <= b.len()).ok_or_else(|| {
            parse_err(format!("레코드 크기 {size}가 스트림 끝을 넘음({start}, 스트림 {}B)", b.len()))
        })?;
        out.push(Rec { tag, level, start, body: i, end });
        i = end;
    }
    Ok(out)
}

/// level 0 레코드마다 새 단위. 첫 레코드가 level>0이어도 단위 하나로 시작한다.
pub fn units(recs: &[Rec]) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    for r in recs {
        match out.last_mut() {
            Some(last) if r.level != 0 => last.end = r.end,
            _ => out.push(Unit { start: r.start, end: r.end, tag: r.tag }),
        }
    }
    out
}

/// 구역 스트림에서 본문 문단이 끝나고 구역 끝 목록이 시작하는 바이트 자리. 목록이 없으면 스트림의 끝이다.
///
/// 구역 끝 목록은 마지막 최상위 문단 뒤에 level 1로 놓인 것들이다: 메모의 글(MEMO_LIST와 LIST_HEADER와 문단들, 문서의 메모가 모두 마지막
/// 구역에 모인다)과 마지막 쪽·임의 쪽 바탕쪽(LIST_HEADER와 문단들). 레코드의 수준만 보면 마지막 문단의 것처럼 보이지만 그 문단과 상관없다.
pub fn tail_start(recs: &[Rec], len: usize) -> usize {
    let last = recs.iter().rposition(|r| r.tag == TAG_PARA_HEADER && r.level == 0);
    let list = |r: &&Rec| r.level == 1 && matches!(r.tag, TAG_LIST_HEADER | TAG_MEMO_LIST);
    last.and_then(|at| recs[at + 1..].iter().find(list)).map_or(len, |r| r.start)
}

/// 구역 스트림을 (본문, 구역 끝 목록)으로 자른다.
pub fn split_tail(b: &[u8]) -> Result<(&[u8], &[u8]), PreserveError> {
    Ok(b.split_at(tail_start(&parse_recs(b)?, b.len())))
}

/// 스트림을 단위 바이트 조각들로.
pub fn unit_slices(b: &[u8]) -> Result<Vec<&[u8]>, PreserveError> {
    Ok(units(&parse_recs(b)?).into_iter().map(|u| &b[u.start..u.end]).collect())
}

/// raw deflate 풀기.
pub fn inflate(b: &[u8]) -> Result<Vec<u8>, PreserveError> {
    let mut d = flate2::read::DeflateDecoder::new(b);
    let mut v = Vec::new();
    d.read_to_end(&mut v).map_err(|e| parse_err(format!("압축 풀기: {e}")))?;
    Ok(v)
}

/// raw deflate 묶기.
pub fn deflate(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    // Vec에 쓰는 것이라 실패하지 않는다.
    let _ = e.write_all(b);
    e.finish().unwrap_or_default()
}

/// CFB의 모든 스트림(이름 → 바이트). 이름은 `/DocInfo`, `/BodyText/Section0`처럼 앞에 `/`가 붙는다.
pub fn cfb_streams(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, PreserveError> {
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|e| parse_err(format!("CFB 열기: {e}")))?;
    let paths: Vec<std::path::PathBuf> =
        c.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
    let mut out = BTreeMap::new();
    for p in paths {
        let name = p.to_string_lossy().replace('\\', "/");
        let mut v = Vec::new();
        let opened = c.open_stream(&p).map_err(|e| parse_err(format!("CFB 스트림 열기: {e}")));
        match opened.and_then(|mut s| s.read_to_end(&mut v).map_err(|e| parse_err(format!("CFB 스트림 읽기: {e}")))) {
            // 미리보기는 저장을 막지 않는다. 읽을 수 없으면 없는 것으로 본다.
            Err(_) if matches!(&*name, "/PrvText" | "/PrvImage") => continue,
            read => read?,
        };
        out.insert(name, v);
    }
    Ok(out)
}

/// FileHeader 속성(바이트 36..40).
pub fn header_attr(streams: &BTreeMap<String, Vec<u8>>) -> Result<u32, PreserveError> {
    let h = streams.get("/FileHeader").ok_or_else(|| parse_err("FileHeader 없음"))?;
    let a = h.get(36..40).ok_or_else(|| parse_err("FileHeader가 짧음"))?;
    Ok(u32::from_le_bytes([a[0], a[1], a[2], a[3]]))
}

/// FileHeader 속성 비트 0(압축).
pub fn compressed(streams: &BTreeMap<String, Vec<u8>>) -> Result<bool, PreserveError> {
    Ok(header_attr(streams)? & 1 == 1)
}

pub fn is_record_stream(name: &str) -> bool {
    name == "/DocInfo" || section_index(name).is_some()
}

/// `/BodyText/SectionN`의 N.
pub fn section_index(name: &str) -> Option<usize> {
    let n = name.strip_prefix("/BodyText/Section")?;
    if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// 풀린 레코드 스트림(압축이면 풀어서). 스트림이 없으면 `Parse`.
pub fn plain(streams: &BTreeMap<String, Vec<u8>>, name: &str, comp: bool) -> Result<Vec<u8>, PreserveError> {
    let raw = streams.get(name).ok_or_else(|| parse_err(format!("{name} 스트림 없음")))?;
    if comp {
        inflate(raw)
    } else {
        Ok(raw.clone())
    }
}

/// 구역 스트림들(번호 순). 번호가 0부터 이어지지 않으면 `Parse`.
pub fn section_names(streams: &BTreeMap<String, Vec<u8>>) -> Result<Vec<String>, PreserveError> {
    let mut idx: Vec<usize> = streams.keys().filter_map(|n| section_index(n)).collect();
    idx.sort_unstable();
    for (want, got) in idx.iter().enumerate() {
        if want != *got {
            return Err(parse_err(format!("구역 스트림 번호가 이어지지 않음({got})")));
        }
    }
    Ok(idx.into_iter().map(|i| format!("/BodyText/Section{i}")).collect())
}

/// 단위 해시. full = 단위 바이트 전체, masked = 줄 배치(PARA_LINE_SEG 레코드 통째, PARA_HEADER 16..18)를 뺀 것.
/// PARA_LINE_SEG는 있고 없음도 보지 않는다: 한컴이 줄 배치 없이 쓴 문단(다시 열 때 계산)을 rhwp는 줄 배치를
/// 붙여 쓰는데, 글이 같으면 손대지 않은 문단으로 봐야 한다.
pub fn unit_hash(unit: &[u8]) -> Result<UnitHash, PreserveError> {
    let full: [u8; 32] = Sha256::digest(unit).into();
    let mut m = Sha256::new();
    for r in parse_recs(unit)? {
        if r.tag == TAG_PARA_LINE_SEG {
            continue;
        }
        m.update(r.tag.to_le_bytes());
        m.update(r.level.to_le_bytes());
        let body = &unit[r.body..r.end];
        m.update((body.len() as u32).to_le_bytes());
        if r.tag == TAG_PARA_HEADER && body.len() >= LINE_COUNT_AT.end {
            m.update(&body[..LINE_COUNT_AT.start]);
            m.update(&body[LINE_COUNT_AT.end..]);
        } else {
            m.update(body);
        }
    }
    Ok(UnitHash { full, masked: m.finalize().into() })
}

/// O 단위에 R1 단위의 줄 배치(PARA_LINE_SEG 레코드 통째, PARA_HEADER 줄 수)를 끼운다.
/// 두 단위의 레코드 배치(태그·level 열)가 다르면(칸을 고쳤다 되돌려 칸 문단에 줄이 생겼다) 최상위 문단의 줄만 끼운다. 그마저 없으면 `None`.
pub fn graft_layout(o: &[u8], r1: &[u8]) -> Option<Vec<u8>> {
    let (ro, rr) = (parse_recs(o).ok()?, parse_recs(r1).ok()?);
    if ro.len() != rr.len() || ro.iter().zip(&rr).any(|(x, y)| x.tag != y.tag || x.level != y.level) {
        return graft_top(o, &ro, r1, &rr);
    }
    let mut out = Vec::with_capacity(o.len().max(r1.len()));
    for (x, y) in ro.iter().zip(&rr) {
        let (ob, rb) = (&o[x.body..x.end], &r1[y.body..y.end]);
        if x.tag == TAG_PARA_LINE_SEG {
            out.extend_from_slice(&r1[y.start..y.end]);
        } else if x.tag == TAG_PARA_HEADER && ob.len() >= LINE_COUNT_AT.end && ob.len() == rb.len() {
            out.extend_from_slice(&o[x.start..x.body + LINE_COUNT_AT.start]);
            out.extend_from_slice(&rb[LINE_COUNT_AT]);
            out.extend_from_slice(&o[x.body + LINE_COUNT_AT.end..x.end]);
        } else {
            out.extend_from_slice(&o[x.start..x.end]);
        }
    }
    Some(out)
}

/// 최상위 문단의 줄 배치만 R1의 것으로 바꾼다. 둘 가운데 하나라도 그 줄이 없거나 문단 머리가 짧으면 `None`.
fn graft_top(o: &[u8], ro: &[Rec], r1: &[u8], rr: &[Rec]) -> Option<Vec<u8>> {
    let top = |recs: &[Rec]| {
        let head = recs.first().filter(|x| x.tag == TAG_PARA_HEADER && x.level == 0 && x.end - x.body >= LINE_COUNT_AT.end)?;
        let mut lines = recs.iter().filter(|x| x.tag == TAG_PARA_LINE_SEG && x.level == 1);
        let line = lines.next().filter(|_| lines.next().is_none())?;
        Some((head.body, line.start..line.end))
    };
    let ((head, line), (r_head, r_line)) = (top(ro)?, top(rr)?);
    let mut out = o[..line.start].to_vec();
    out[head + LINE_COUNT_AT.start..head + LINE_COUNT_AT.end].copy_from_slice(&r1[r_head + LINE_COUNT_AT.start..r_head + LINE_COUNT_AT.end]);
    out.extend_from_slice(&r1[r_line]);
    out.extend_from_slice(&o[line.end..]);
    Some(out)
}

/// 최상위 문단의 줄 배치를 뺀다: level 1 PARA_LINE_SEG를 지우고 level 0 PARA_HEADER 줄 수를 0으로(한컴 꾸러미 C).
pub fn strip_line_seg(unit: &[u8]) -> Result<Vec<u8>, PreserveError> {
    let mut out = Vec::with_capacity(unit.len());
    for x in parse_recs(unit)? {
        if x.tag == TAG_PARA_LINE_SEG && x.level == 1 {
            continue;
        }
        if x.tag == TAG_PARA_HEADER && x.level == 0 && x.end - x.body >= LINE_COUNT_AT.end {
            out.extend_from_slice(&unit[x.start..x.body + LINE_COUNT_AT.start]);
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&unit[x.body + LINE_COUNT_AT.end..x.end]);
        } else {
            out.extend_from_slice(&unit[x.start..x.end]);
        }
    }
    Ok(out)
}

/// 최상위 문단에 바로 달린 머리말·꼬리말의 문단 가운데 그리기 개체를 품고 rhwp가 스스로 계산한 줄(bit 31)이 있는 것의 줄 배치를
/// 뺀다(`strip_line_seg`와 같은 꼴). 최상위 문단과 그 밖의 문단은 그대로 둔다.
pub fn strip_head_line_seg(unit: &[u8]) -> Result<Vec<u8>, PreserveError> {
    let recs = parse_recs(unit)?;
    let body = |x: &Rec| &unit[x.body..x.end];
    let mut out = Vec::with_capacity(unit.len());
    let (mut in_head, mut strip) = (false, false);
    for (i, x) in recs.iter().enumerate() {
        if x.level <= 1 {
            (in_head, strip) = (x.tag == TAG_CTRL_HEADER && matches!(body(x).get(..4), Some(b"daeh" | b"toof")), false);
        } else if in_head && x.level == 2 {
            let own = || recs[i + 1..].iter().take_while(|y| y.level > 2);
            strip = x.tag == TAG_PARA_HEADER
                && x.end - x.body >= LINE_COUNT_AT.end
                && own().any(|y| y.tag == TAG_CTRL_HEADER && body(y).starts_with(b" osg"))
                && own().any(|y| y.tag == TAG_PARA_LINE_SEG && y.level == 3 && self_laid(body(y)));
        }
        if strip && x.level == 2 {
            out.extend_from_slice(&unit[x.start..x.body + LINE_COUNT_AT.start]);
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&unit[x.body + LINE_COUNT_AT.end..x.end]);
        } else if !(strip && x.tag == TAG_PARA_LINE_SEG && x.level == 3) {
            out.extend_from_slice(&unit[x.start..x.end]);
        }
    }
    Ok(out)
}

/// 줄 배치 레코드 몸에 rhwp가 스스로 계산한 줄(bit 31)이 있는가.
pub(super) fn self_laid(body: &[u8]) -> bool {
    body.as_chunks::<LINE_SEG_ITEM>().0.iter().any(|item| item[LINE_SEG_ITEM - 1] & 0x80 != 0)
}

/// 최상위 문단 줄 배치 항목마다 tag의 bit 31(rhwp가 스스로 계산했다는 표지)을 지운다(한컴 꾸러미 D).
pub fn clear_line_seg_bit31(unit: &[u8]) -> Result<Vec<u8>, PreserveError> {
    let mut out = unit.to_vec();
    for x in parse_recs(unit)?.iter().filter(|x| x.tag == TAG_PARA_LINE_SEG && x.level == 1) {
        let n = (x.end - x.body) / LINE_SEG_ITEM;
        for i in 0..n {
            out[x.body + i * LINE_SEG_ITEM + LINE_SEG_ITEM - 1] &= 0x7f;
        }
    }
    Ok(out)
}

/// 최상위 문단 줄 배치에 bit 31(rhwp가 스스로 계산한 줄)이 선 항목이 있는가.
pub fn has_line_seg_bit31(unit: &[u8]) -> Result<bool, PreserveError> {
    Ok(parse_recs(unit)?.iter().any(|x| x.tag == TAG_PARA_LINE_SEG && x.level == 1 && self_laid(&unit[x.body..x.end])))
}

/// 단위 안에 그리기 개체(그림 포함) 컨트롤(`gso `, CTRL_HEADER 몸 앞 4바이트 LE)이 있는가. 깊이는 가리지 않는다.
pub fn has_gso_control(unit: &[u8]) -> Result<bool, PreserveError> {
    Ok(parse_recs(unit)?.iter().any(|x| x.tag == TAG_CTRL_HEADER && unit[x.body..x.end].starts_with(b" osg")))
}

/// 8단위(16바이트) 컨트롤 글자 코드인가: 1..=9, 11, 12, 14..=23. 나머지 32 아래 코드(0, 10, 13, 24..=31)는 한 단위.
fn is_wide_ctrl(c: u16) -> bool {
    matches!(c, 1..=9 | 11 | 12 | 14..=23)
}

/// PARA_TEXT 몸에서 8단위 컨트롤 글자(코드 1..=9, 11, 12, 14..=23)마다 (코드, 덧붙은 값 바이트 자리 = 둘째~일곱째 단위).
/// 차례대로. 몸이 짝수 길이가 아니거나 8단위가 잘리면 None.
pub fn ext_payloads(body: &[u8]) -> Option<Vec<(u16, std::ops::Range<usize>)>> {
    if !body.len().is_multiple_of(2) {
        return None;
    }
    let n = body.len() / 2;
    let unit = |i: usize| -> Option<u16> { body.get(2 * i..2 * i + 2).map(|b| u16::from_le_bytes([b[0], b[1]])) };
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < n {
        let c = unit(i)?;
        if is_wide_ctrl(c) {
            if i + 8 > n {
                return None;
            }
            out.push((c, 2 * (i + 1)..2 * (i + 7)));
            i += 8;
        } else {
            i += 1;
        }
    }
    Some(out)
}

/// 탭 글자의 코드.
pub(super) const TAB: u16 = 9;
/// 탭의 덧붙은 값: 앞 네 바이트가 너비, 그다음이 채움, 종류(1 왼쪽, 2 오른쪽, ...)다.
pub(super) const TAB_WIDTH: usize = 4;
pub(super) const TAB_KIND_AT: usize = 5;
pub(super) const RIGHT_TAB: u8 = 2;

/// PARA_TEXT의 글자 하나: (코드, 8단위 컨트롤이면 덧붙은 값).
pub(super) type Glyph<'a> = (u16, Option<&'a [u8]>);

/// PARA_TEXT 몸의 글자들. 8단위 컨트롤도 하나로 센다.
pub(super) fn glyphs(body: &[u8]) -> Option<Vec<Glyph<'_>>> {
    let mut out = Vec::new();
    let mut i = 0;
    let plain = |r: std::ops::Range<usize>| Some(body.get(r)?.as_chunks::<2>().0.iter().map(|c| (u16::from_le_bytes(*c), None)));
    for (code, at) in ext_payloads(body)? {
        out.extend(plain(i..at.start - 2)?);
        i = at.end + 2;
        out.push((code, Some(&body[at])));
    }
    out.extend(plain(i..body.len())?);
    Some(out)
}

/// 고친 글 `r`의 글자마다, 앞뒤 글로 짝이 정해지는 받은 글 `o`의 글자 순번. 같은 앞부분을 가장 길게 잡아도 같은 뒷부분을 가장 길게 잡아도
/// 같은 짝일 때만 정해진 것이다("가가"에서 하나를 지운 "가"는 어느 쪽이 남은 것인지 모른다).
pub(super) fn settled<T: PartialEq>(o: &[T], r: &[T]) -> Vec<Option<usize>> {
    let most = o.len().min(r.len());
    let pre = o.iter().zip(r).take_while(|(a, b)| a == b).count();
    let suf = o.iter().rev().zip(r.iter().rev()).take_while(|(a, b)| a == b).count();
    let pair = |pre: usize, suf: usize, i: usize| match i {
        i if i < pre => Some(i),
        i if i >= r.len() - suf => Some(i + o.len() - r.len()),
        _ => None,
    };
    (0..r.len()).map(|i| pair(pre, suf.min(most - pre), i).filter(|j| pair(pre.min(most - suf), suf, i) == Some(*j))).collect()
}

/// a, b의 최장 공통 부분열 짝(앞뒤 공통 부분을 먼저 잘라 가운데만 DP).
/// b의 각 원소에 대해 짝지은 a 순번(Some) 또는 None. 가운데 표가 `max_cells`를 넘으면 `None`.
pub fn align<T: PartialEq>(a: &[T], b: &[T], max_cells: usize) -> Option<Vec<Option<usize>>> {
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let am = &a[pre..a.len() - suf];
    let bm = &b[pre..b.len() - suf];
    let mut res: Vec<Option<usize>> = vec![None; b.len()];
    for (i, r) in res.iter_mut().enumerate().take(pre) {
        *r = Some(i);
    }
    for k in 0..suf {
        res[b.len() - 1 - k] = Some(a.len() - 1 - k);
    }
    if am.is_empty() || bm.is_empty() {
        return Some(res);
    }
    let (n, m) = (am.len(), bm.len());
    if (n + 1).saturating_mul(m + 1) > max_cells {
        return None;
    }
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if am[i] == bm[j] {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if am[i] == bm[j] {
            res[pre + j] = Some(pre + i);
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(tag: u16, level: u16, body: &[u8]) -> Vec<u8> {
        let h = (tag as u32) | ((level as u32) << 10) | ((body.len() as u32) << 20);
        let mut v = h.to_le_bytes().to_vec();
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn a_glyph_is_settled_only_when_both_ends_agree() {
        let of = |s: &str| s.chars().collect::<Vec<_>>();
        let run = |o: &str, r: &str| settled(&of(o), &of(r));
        assert_eq!(run("가나다", "가나다"), [Some(0), Some(1), Some(2)], "그대로");
        assert_eq!(run("가나다", "가나x다"), [Some(0), Some(1), None, Some(2)], "넣음");
        assert_eq!(run("가나다", "가다"), [Some(0), Some(2)], "지움");
        assert_eq!(run("가나다", "가x다"), [Some(0), None, Some(2)], "바꿈");
        assert_eq!(run("가가", "가"), [None], "어느 것이 남았는지 모름");
        assert_eq!(run("가가", "가가가"), [None, None, None], "어느 것이 새것인지 모름");
        assert_eq!(run("나가가다", "나가다"), [Some(0), None, Some(3)]);
        assert_eq!((run("", "가"), run("가", "")), (vec![None], vec![]));
    }

    #[test]
    fn glyphs_count_a_wide_control_once() {
        let body: Vec<u8> = [0xAC00u16, 9, 1, 2, 3, 4, 5, 6, 9, 0x41, 13].iter().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(glyphs(&body), Some(vec![(0xAC00, None), (9, Some(&body[4..16])), (0x41, None), (13, None)]));
        assert_eq!(glyphs(&body[..12]), None, "8단위가 잘림");
    }

    #[test]
    fn parse_and_units() {
        let mut s = rec(TAG_PARA_HEADER, 0, &[0; 22]);
        s.extend(rec(67, 1, b"ab"));
        s.extend(rec(TAG_PARA_HEADER, 0, &[1; 22]));
        let r = parse_recs(&s).unwrap();
        assert_eq!(r.len(), 3);
        let u = units(&r);
        assert_eq!(u.len(), 2);
        assert_eq!(u[0].end, u[1].start);
        assert_eq!(u[1].end, s.len());
    }

    #[test]
    fn extended_size_and_overrun() {
        let body = vec![7u8; 5000];
        let mut s = ((TAG_PARA_HEADER as u32) | (0xfff << 20)).to_le_bytes().to_vec();
        s.extend((body.len() as u32).to_le_bytes());
        s.extend(&body);
        assert_eq!(parse_recs(&s).unwrap()[0].end, s.len());
        // 크기가 스트림을 넘는다.
        assert!(matches!(parse_recs(&s[..s.len() - 1]), Err(PreserveError::Parse(_))));
        // 머리가 잘림.
        assert!(matches!(parse_recs(&s[..2]), Err(PreserveError::Parse(_))));
        // 확장 크기가 잘림.
        assert!(matches!(parse_recs(&s[..6]), Err(PreserveError::Parse(_))));
        // 확장 크기가 아주 큼(넘침 없이 거절).
        let mut big = ((TAG_PARA_HEADER as u32) | (0xfff << 20)).to_le_bytes().to_vec();
        big.extend(u32::MAX.to_le_bytes());
        assert!(parse_recs(&big).is_err());
    }

    #[test]
    fn masked_hash_ignores_layout_only() {
        let mut hdr = vec![0u8; 22];
        let mut a = rec(TAG_PARA_HEADER, 0, &hdr);
        a.extend(rec(TAG_PARA_LINE_SEG, 1, &[1; 36]));
        hdr[16] = 2;
        let mut b = rec(TAG_PARA_HEADER, 0, &hdr);
        b.extend(rec(TAG_PARA_LINE_SEG, 1, &[2; 72]));
        let (ha, hb) = (unit_hash(&a).unwrap(), unit_hash(&b).unwrap());
        assert_ne!(ha.full, hb.full);
        assert_eq!(ha.masked, hb.masked);
        let g = graft_layout(&a, &b).unwrap();
        assert_eq!(g, b);
        // 글이 다르면 masked도 다르다.
        let mut c = rec(TAG_PARA_HEADER, 0, &hdr);
        c.extend(rec(67, 1, b"x"));
        assert_ne!(unit_hash(&c).unwrap().masked, ha.masked);
        assert!(graft_layout(&a, &c).is_none());
        // 줄 배치 레코드가 아예 없는 단위도 masked는 같다(이식은 못 한다).
        let mut d = rec(TAG_PARA_HEADER, 0, &[0u8; 22]);
        d.extend(rec(67, 1, b"x"));
        let mut d2 = d.clone();
        d2.extend(rec(TAG_PARA_LINE_SEG, 1, &[3; 36]));
        assert_eq!(unit_hash(&d).unwrap().masked, unit_hash(&d2).unwrap().masked);
        assert!(graft_layout(&d, &d2).is_none());
        // 안쪽 문단에만 줄이 생겼으면 최상위 문단의 줄만 옮긴다.
        let inner = |lines: &[u8]| [rec(TAG_CTRL_HEADER, 1, b" lbt"), rec(TAG_LIST_HEADER, 2, &[0; 8]), rec(TAG_PARA_HEADER, 2, &[0; 22]), lines.to_vec()].concat();
        let (top_a, top_b) = (a, b);
        let mut long = top_b.clone();
        long.extend(inner(&rec(TAG_PARA_LINE_SEG, 3, &[4; 36])));
        let grafted = graft_layout(&[top_a, inner(&[])].concat(), &long).unwrap();
        assert_eq!(grafted, [top_b, inner(&[])].concat());
    }

    #[test]
    fn strip_and_bit31() {
        let mut hdr = vec![0u8; 22];
        hdr[16] = 1;
        let mut seg = [0u8; 36];
        seg[35] = 0x80;
        let mut u = rec(TAG_PARA_HEADER, 0, &hdr);
        u.extend(rec(TAG_PARA_LINE_SEG, 1, &seg));
        let s = strip_line_seg(&u).unwrap();
        let r = parse_recs(&s).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(s[r[0].body + 16], 0);
        let c = clear_line_seg_bit31(&u).unwrap();
        assert_eq!(c[c.len() - 1], 0);
    }

    #[test]
    fn align_basic() {
        let a = [1, 2, 3, 4];
        let b = [1, 9, 3, 4];
        assert_eq!(align(&a, &b, 100).unwrap(), vec![Some(0), None, Some(2), Some(3)]);
        let b2 = [1, 2, 5, 3, 4];
        assert_eq!(align(&a, &b2, 100).unwrap(), vec![Some(0), Some(1), None, Some(2), Some(3)]);
    }

    #[test]
    fn section_name_parse() {
        assert_eq!(section_index("/BodyText/Section12"), Some(12));
        assert_eq!(section_index("/BodyText/Section"), None);
        assert_eq!(section_index("/BodyText/Section1x"), None);
    }
}
