//! 병합본의 단위 검사 `verify_units`(M3a T8).
//!
//! 병합(`merge`)과 따로, 잠금 지도의 `text`·`whole`을 보지 않고 O·R0'·R1·병합본 바이트와 편집 지도만 보고 다시 판단한다
//! (지도가 틀려도 독립). 다시 짠 구역(병합본 구역 ≠ O 구역)만 본다. 병합본 단위 i ↔ R1 단위 i ↔ 원본 o = 구역 지도[i]
//! (문단 아닌 hwp 꼬리 단위는 같은 순번끼리):
//! - 병합본 단위 수 ≠ R1 단위 수, 지도 길이가 맞지 않음 → `Structure`.
//! - o가 Locked → 병합본 단위 = O 단위. o가 Open이거나 새 단위 → 병합본 단위 = O 또는 R1. 아니면 `Outside`.
//! - o가 Inner → 병합본 단위 = O면 받는다. 아니면 **구조**(병합본 나무가 서고 모양 = R1 나무 모양, hwp는 모든 목록 머리
//!   문단 수 = 그 목록 문단 수이고 레코드 level이 0에서 시작해 한 번에 1보다 크게 오르지 않음. 어기면 `Structure`)와
//!   **밖**(네 나무를 편집 지도로 함께 걷는다, 어기면 `Outside`).
//! - 출력에 들지 않은(구역 지도에 없는) Locked·Inner 원본 단위 → `Outside`. hwpx는 구역 머리·꼬리 원문도 O여야 한다.
//!
//! 밖 규칙(마디 하나): 병합본 하위 나무 = O 하위 나무면 받는다. 문단 마디는 O = R0' 하위 나무째일 때 병합본 = R1 하위
//! 나무도 받는다(나눈·합친 문단, 통째). 그 밖은 네 마디의 자식 모양이 같아야 하고, 자기 부분이 O와 같거나(허용 필드·
//! 줄 배치 말고) O = R0'인 자기 부분에서 R1과 같아야 하며(고친 마디), 자식으로 내려간다. 칸 목록은 편집 지도로 짝짓고
//! (새 문단은 병합본 = R1), 지도에 없는 원본 문단은 O = R0' 하위 나무째여야 한다. 짝 없는 컨트롤·캡션·짝 없는 목록은
//! 병합본 = O여야 한다. 다만 정해 둔 종류의 컨트롤(`Trees::plain`: 구역 정의, 단 정의, 머리말, 꼬리말, 각주, 쪽 번호 위치,
//! 감추기, 새 번호. 두 번째 바퀴 N3)은 O = R0' 하위 나무째일 때 병합본 = R1 하위 나무도 받는다.
//!
//! "같다"는 줄 배치를 가린다(hwp: PARA_LINE_SEG를 빼고 PARA_HEADER 몸 16..18을 0으로. hwpx: 정규화 토큰열이라 접두어·
//! 문단 `id`·`linesegarray`·같은 묶음 경계를 보지 않는다). 허용 필드는 계획 "허용 필드 표"의 것: hwp 표 CTRL_HEADER 몸
//! 20..24, 목록 머리 LIST_HEADER 몸 0..2·20..24, hwpx 표 자기 부분의 `sz@height`·`cellSz@height`. 값이 맞는지는 보지
//! 않는다(문단 수는 구조 검사가 본다). hwpx에서 R1 쪽과 견줄 때는 묶음 항목 참조 값(`binaryItemIDRef`·`idRef`)을 보지
//! 않는다: 병합은 R1 조각을 `Fixer`로 O 항목 id로 바꿔 쓰는데, 이 검사는 `Fixer`를 다시 만들지 않는다(접두어는 토큰열이
//! 이미 보지 않는다).
//!
//! ③ 확장 컨트롤 덧붙은 값(기준이 `CaptureOptions::ext_payload`로 만들어졌을 때, hwp만): 문단 마디의 자기 부분이 O ≠ R0'이지만
//! PARA_TEXT 덧붙은 값을 가리면 O = R0'인 마디(③이 실제로 쓰인 마디)에서만, 병합본 자기 부분 = R1(덧붙은 값 가림)이고
//! 병합본 덧붙은 값(코드와 바이트) = O 것이면 받는다. 덧붙은 값을 가린 비교는 그 밖 어디에도 쓰지 않는다.
//!
//! 바깥 바이트를 읽으므로 패닉하지 않는다(색인 대신 `get`. 그래도 안에서 난 패닉은 `Structure{0, 0}`).

use std::io::Cursor;
use std::ops::Range;

use zip::ZipArchive;

use super::hwpx::{norm_tokens, para_prefix, read_text, root_namespaces, section_paths, tok_eq, top_units, Tok};
use super::inner_hwpx::{drop_run_seams, own_toks};
use super::locks::{CellLock, InnerUnit, ParaLock, TableLock, UnitAt};
use super::records::{
    cfb_streams, compressed, ext_payloads, header_attr, parse_recs, plain, section_names, units, TAG_CTRL_HEADER,
    TAG_LIST_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT,
};
use super::hwp::mask_ext_payloads;
use super::tree::{hwp_tree, hwpx_tree, same_shape, Kind, Node};
use super::{BaseFormat, PreserveBase, UnitLock, VerifyFailure};
use crate::engine::journal::{EditJournal, ListKey};
use crate::protocol::CellStep;

/// 파일을 풀지 못함(병합본·R1·O). 구역을 모르므로 0.
const BROKEN: VerifyFailure = VerifyFailure::Structure { section: 0, unit: 0 };

/// 병합본의 단위 검사(파일을 쓰기 전에 부른다). `unit`은 R1(=병합본) 단위 순번.
pub fn verify_units(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    if merged == &base.orig[..] {
        return Ok(());
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match base.format {
        BaseFormat::Hwp => hwp_sections(base, merged, r1, journal),
        BaseFormat::Hwpx => hwpx_sections(base, merged, r1, journal),
    }))
    .unwrap_or(Err(BROKEN))
}

// ---- 구역 하나: 단위 짝 ----

/// 형식마다 단위 하나를 견주는 도구.
trait Units {
    type Buf: ?Sized;
    /// 단위 둘이 줄 배치를 가려 같은가. `r1`이면 한쪽이 R1 단위다.
    fn eq(&self, a: &Self::Buf, b: &Self::Buf, r1: bool) -> bool;
    /// `Inner` 단위(병합본 ≠ O): 구조가 틀리면 `Err`, 밖이 O와 다르면 `Ok(false)`.
    fn inner(&self, o: &Self::Buf, inner: &InnerUnit, r: &Self::Buf, x: &Self::Buf, at: UnitAt<'_>)
        -> Result<bool, ()>;
}

/// 구역 하나의 단위 조각들. `nop`·`nrp`는 O·R1의 앞쪽 문단 단위 수(hwpx는 모두).
struct Sec<'a, B: ?Sized> {
    o: Vec<&'a B>,
    x: Vec<&'a B>,
    r: Vec<&'a B>,
    nop: usize,
    nrp: usize,
}

fn check_section<U: Units>(
    u: &U,
    section: u32,
    s: &Sec<'_, U::Buf>,
    locks: &[UnitLock],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    let n32 = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let st = |unit: usize| VerifyFailure::Structure { section, unit: n32(unit) };
    let out = |unit: usize| VerifyFailure::Outside { section, unit: n32(unit) };
    if s.x.len() != s.r.len() {
        return Err(st(s.x.len().min(s.r.len())));
    }
    let identity: Vec<Option<u32>>;
    let map = match journal.section(section) {
        Some(m) => m,
        None => {
            identity = (0..n32(s.nop)).map(Some).collect();
            &identity
        }
    };
    let tails = (s.r.len().checked_sub(s.nrp), s.o.len().checked_sub(s.nop));
    let (Some(tr), Some(to)) = tails else { return Err(st(0)) };
    if map.len() != s.nrp || tr != to {
        return Err(st(map.len().min(s.nrp)));
    }
    let pairs = map.iter().copied().chain((0..tr).map(|t| Some(n32(s.nop + t))));
    let mut used = vec![false; s.o.len()];
    for (i, m) in pairs.enumerate() {
        let (Some(x), Some(r)) = (s.x.get(i), s.r.get(i)) else { return Err(st(i)) };
        let ok = match m {
            None => u.eq(x, r, true),
            Some(oi) => {
                let oi = oi as usize;
                let (Some(o), Some(seen)) = (s.o.get(oi), used.get_mut(oi)) else { return Err(st(i)) };
                *seen = true;
                match locks.get(oi).unwrap_or(&UnitLock::Locked) {
                    UnitLock::Open => u.eq(x, o, false) || u.eq(x, r, true),
                    UnitLock::Locked => u.eq(x, o, false),
                    UnitLock::Inner(inner) => {
                        let at = UnitAt { section, para: n32(oi), journal };
                        u.eq(x, o, false) || u.inner(o, inner, r, x, at).map_err(|()| st(i))?
                    }
                }
            }
        };
        if !ok {
            return Err(out(i));
        }
    }
    // 출력에 들지 않은 잠긴·단위 안 원본 단위(그 자리 = 그 뒤 원본이 처음 나오는 병합본 단위).
    for (oi, seen) in used.iter().enumerate() {
        if !seen && !matches!(locks.get(oi), Some(UnitLock::Open)) {
            let at = map.iter().position(|m| m.is_some_and(|p| p as usize > oi)).unwrap_or(s.nrp);
            return Err(out(at));
        }
    }
    Ok(())
}

// ---- 단위 안: 네 나무 함께 걷기 ----

/// 네 나무의 바이트 가운데 어느 것인가.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    O,
    B,
    R,
    X,
}

/// 형식마다 마디를 견주는 도구(줄 배치를 가림).
trait Trees {
    /// 자기 부분이 같은가. `fields`면 그 마디의 허용 필드도 가린다.
    fn own_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who, fields: bool) -> bool;
    /// 하위 나무째 같은가.
    fn span_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who) -> bool;
    /// 하위 나무째 바꿔도 되는 종류의 컨트롤인가(그림·표·글상자·필드·미주는 아니다).
    fn plain(&self, n: &Node, w: Who) -> bool;
    /// ③ 문단 자기 부분: O ≠ R0'이고 덧붙은 값을 가리면 O = R0', 병합본 = R1(덧붙은 값 가림), 병합본 덧붙은 값 = O.
    fn ext_own_ok(&self, _n: Four<'_>) -> bool {
        false
    }
}

/// 같은 자리의 네 마디.
#[derive(Clone, Copy)]
struct Four<'n> {
    o: &'n Node,
    b: &'n Node,
    r: &'n Node,
    x: &'n Node,
}

impl<'n> Four<'n> {
    /// 네 마디의 바로 아래 자식 수·종류·라벨·캡션 표시가 같은가.
    fn same_kids(&self) -> bool {
        let same = |p: &Node, q: &Node| {
            p.children().count() == q.children().count()
                && p.children().zip(q.children()).all(|(a, b)| a.kind == b.kind && a.label == b.label && a.caption == b.caption)
        };
        same(self.o, self.b) && same(self.b, self.r) && same(self.r, self.x)
    }

    fn kids(&self) -> impl Iterator<Item = Four<'n>> {
        self.o
            .children()
            .zip(self.b.children())
            .zip(self.r.children().zip(self.x.children()))
            .map(|((o, b), (r, x))| Four { o, b, r, x })
    }
}

struct Walk<'a, T> {
    t: &'a T,
    at: UnitAt<'a>,
    /// ③(기준의 `ext_payload`): 문단 자기 부분에 `Trees::ext_own_ok`도 받는다.
    ext: bool,
}

impl<T: Trees> Walk<'_, T> {
    /// 병합본 하위 나무 = O 하위 나무.
    fn same_o(&self, n: Four<'_>) -> bool {
        self.t.span_eq(n.x, Who::X, n.o, Who::O)
    }

    /// 자기 부분: O와 같거나(허용 필드 가림), O = R0'이고 R1과 같다.
    fn own_ok(&self, n: Four<'_>, fields: bool) -> bool {
        self.t.own_eq(n.x, Who::X, n.o, Who::O, fields)
            || (self.t.own_eq(n.o, Who::O, n.b, Who::B, false) && self.t.own_eq(n.x, Who::X, n.r, Who::R, false))
    }

    /// 문단 마디. `lock`은 이 문단의 지도(짝지은 표의 나무 순번을 찾는다), `path`는 이 문단까지의 원본 칸 길.
    fn para(&self, n: Four<'_>, lock: Option<&ParaLock>, path: &[CellStep]) -> bool {
        if self.same_o(n) {
            return true;
        }
        // 통째(나눈·합친 문단 포함): O = R0'이면 R1 하위 나무.
        if self.t.span_eq(n.o, Who::O, n.b, Who::B) && self.t.span_eq(n.x, Who::X, n.r, Who::R) {
            return true;
        }
        if !n.same_kids() || !(self.own_ok(n, false) || (self.ext && self.t.ext_own_ok(n))) {
            return false;
        }
        n.kids().enumerate().all(|(t, c)| {
            let table = lock.and_then(|l| {
                l.controls
                    .iter()
                    .enumerate()
                    .find_map(|(k, tl)| tl.as_ref().filter(|tl| tl.tree as usize == t).map(|tl| (k, tl)))
            });
            match table {
                Some((k, tl)) => self.table(c, k, tl, path),
                None => self.same_o(c) || self.plain(c),
            }
        })
    }

    /// 짝지은 표가 아닌 컨트롤: 네 마디가 모두 정해 둔 종류이고 O = R0'이며 병합본 = R1(모두 하위 나무째).
    fn plain(&self, n: Four<'_>) -> bool {
        [(n.o, Who::O), (n.b, Who::B), (n.r, Who::R), (n.x, Who::X)].iter().all(|(c, w)| self.t.plain(c, *w))
            && self.t.span_eq(n.o, Who::O, n.b, Who::B)
            && self.t.span_eq(n.x, Who::X, n.r, Who::R)
    }

    /// 짝지은 표 마디. `control`은 모형 컨트롤 순번.
    fn table(&self, n: Four<'_>, control: usize, tl: &TableLock, path: &[CellStep]) -> bool {
        if self.same_o(n) {
            return true;
        }
        if !n.same_kids() || !self.own_ok(n, true) {
            return false;
        }
        let Ok(control) = u32::try_from(control) else { return false };
        n.kids().enumerate().all(|(li, l)| {
            let cell = (!l.b.caption).then(|| tl.cells.iter().enumerate().find(|(_, c)| c.tree as usize == li)).flatten();
            match cell {
                Some((k, cl)) => {
                    let Ok(cell) = u32::try_from(k) else { return false };
                    let key = ListKey { section: self.at.section, para: self.at.para, outer: path.to_vec(), control, cell };
                    self.list(l, &key, cl)
                }
                None => self.same_o(l),
            }
        })
    }

    /// 짝지은 칸 목록 마디.
    fn list(&self, n: Four<'_>, key: &ListKey, cell: &CellLock) -> bool {
        if self.same_o(n) {
            return true;
        }
        if !self.own_ok(n, true) {
            return false;
        }
        let (oc, bc): (Vec<&Node>, Vec<&Node>) = (n.o.children().collect(), n.b.children().collect());
        let (rc, xc): (Vec<&Node>, Vec<&Node>) = (n.r.children().collect(), n.x.children().collect());
        if oc.len() != bc.len() || rc.len() != xc.len() || [&oc, &bc, &rc, &xc].iter().any(|v| v.iter().any(|p| p.kind != Kind::Para)) {
            return false;
        }
        let (Ok(n0), Ok(n1)) = (u32::try_from(bc.len()), u32::try_from(rc.len())) else { return false };
        let Some(map) = self.at.journal.list_map(key, n0, n1) else { return false };
        let mut used = vec![false; bc.len()];
        for (i, m) in map.iter().enumerate() {
            let (Some(r), Some(x)) = (rc.get(i), xc.get(i)) else { return false };
            let ok = match m {
                Some(oi) => {
                    let j = *oi as usize;
                    let (Some(o), Some(b), Some(seen)) = (oc.get(j), bc.get(j), used.get_mut(j)) else { return false };
                    *seen = true;
                    let mut p = key.outer.clone();
                    p.push(CellStep { control: key.control, cell: key.cell, para: *oi });
                    self.para(Four { o, b, r, x }, cell.paras.get(j), &p)
                }
                None => self.t.span_eq(x, Who::X, r, Who::R),
            };
            if !ok {
                return false;
            }
        }
        // 합치기·지우기로 사라진 원본 문단은 O = R0'여야 한다.
        used.iter().zip(oc.iter().zip(&bc)).all(|(seen, (o, b))| *seen || self.t.span_eq(o, Who::O, b, Who::B))
    }
}

/// 단위 범위들의 조각. 범위가 밖이면 `None`.
fn cut<'b>(b: &'b [u8], us: &[Range<usize>]) -> Option<Vec<&'b [u8]>> {
    us.iter().map(|u| b.get(u.clone())).collect()
}

fn cut_str<'b>(x: &'b str, us: &[Range<usize>]) -> Option<Vec<&'b str>> {
    us.iter().map(|u| x.get(u.clone())).collect()
}

// ---- hwp ----

/// 레코드 하나의 (태그, level, 가린 몸).
type MaskedRec = (u16, u16, Vec<u8>);

/// 목록 머리의 허용 필드(문단 수, 칸 높이).
const LIST_FIELDS: [(u16, Range<usize>); 2] = [(TAG_LIST_HEADER, 0..2), (TAG_LIST_HEADER, 20..24)];
/// 표 컨트롤 머리의 허용 필드(높이).
const TABLE_FIELDS: [(u16, Range<usize>); 1] = [(TAG_CTRL_HEADER, 20..24)];

/// 하위 나무째 바꿔도 되는 컨트롤 id(파일에 적힌 바이트 차례): secd, cold, head, foot, fn, pgnp, pghd, nwno.
const PLAIN_IDS: [&[u8; 4]; 8] = [b"dces", b"dloc", b"daeh", b"toof", b"  nf", b"pngp", b"dhgp", b"onwn"];

/// 레코드 열을 줄 배치를 가려 읽는다: PARA_LINE_SEG는 빼고 PARA_HEADER 몸 16..18(줄 수)은 0으로 본다.
fn hwp_masked(b: &[u8]) -> Option<Vec<MaskedRec>> {
    let recs = parse_recs(b).ok()?;
    let mut out = Vec::with_capacity(recs.len());
    for x in recs.iter().filter(|x| x.tag != TAG_PARA_LINE_SEG) {
        let mut body = b.get(x.body..x.end)?.to_vec();
        if x.tag == TAG_PARA_HEADER {
            if let Some(lc) = body.get_mut(16..18) {
                lc.fill(0);
            }
        }
        out.push((x.tag, x.level, body));
    }
    Some(out)
}

/// 마디 자기 레코드들(줄 배치 가림). `fields`면 마디 첫 레코드(목록 머리·표 컨트롤 머리)의 허용 필드도 0으로 본다.
fn hwp_own(buf: &[u8], n: &Node, fields: bool) -> Option<Vec<MaskedRec>> {
    let mut out = Vec::new();
    for r in n.own() {
        out.extend(hwp_masked(buf.get(r.clone())?)?);
    }
    let allowed: &[(u16, Range<usize>)] = match (fields, n.kind) {
        (false, _) => &[],
        (true, Kind::List) => &LIST_FIELDS,
        (true, _) if n.is_table() => &TABLE_FIELDS,
        _ => &[],
    };
    if let Some(first) = out.first_mut() {
        for (tag, at) in allowed {
            if first.0 == *tag {
                if let Some(s) = first.2.get_mut(at.clone()) {
                    s.fill(0);
                }
            }
        }
    }
    Some(out)
}

fn hwp_eq(a: &[u8], b: &[u8]) -> bool {
    matches!((hwp_masked(a), hwp_masked(b)), (Some(p), Some(q)) if p == q)
}

struct HwpUnits {
    /// ③ 기준이 덧붙은 값을 가려 글을 열었다.
    ext: bool,
}

impl Units for HwpUnits {
    type Buf = [u8];

    fn eq(&self, a: &[u8], b: &[u8], _r1: bool) -> bool {
        hwp_eq(a, b)
    }

    fn inner(&self, o: &[u8], inner: &InnerUnit, r: &[u8], x: &[u8], at: UnitAt<'_>) -> Result<bool, ()> {
        // 구조: level 열이 0에서 시작해 한 번에 1보다 크게 오르지 않고(`hwp_tree`가 본다), 나무 모양 = R1, 목록 머리 문단 수.
        let first = parse_recs(x).map_err(drop)?.first().map(|r| r.level);
        let (Some(0), Some(xt), Some(rt)) = (first, hwp_tree(x), hwp_tree(r)) else { return Err(()) };
        if !same_shape(&xt, &rt) || !list_counts_ok(x, &xt) {
            return Err(());
        }
        let b: &[u8] = &inner.r0;
        let (Some(ot), Some(bt)) = (hwp_tree(o), hwp_tree(b)) else { return Ok(false) };
        let t = HwpTrees { bufs: [o, b, r, x] };
        Ok(Walk { t: &t, at, ext: self.ext }.para(Four { o: &ot, b: &bt, r: &rt, x: &xt }, Some(&inner.root), &[]))
    }
}

/// 모든 목록 머리(LIST_HEADER) 몸 0..2(u16) = 그 목록 문단 수.
fn list_counts_ok(buf: &[u8], n: &Node) -> bool {
    if n.kind == Kind::List {
        if let Some(first) = n.own().next() {
            let Some(rec) = buf.get(first.clone()).and_then(|b| parse_recs(b).ok()).and_then(|v| v.first().copied())
            else {
                return false;
            };
            if rec.tag == TAG_LIST_HEADER {
                let at = first.start + rec.body;
                match buf.get(at..at + 2) {
                    Some(c) if usize::from(u16::from_le_bytes([c[0], c[1]])) == n.children().count() => {}
                    _ => return false,
                }
            }
        }
    }
    n.children().all(|c| list_counts_ok(buf, c))
}

struct HwpTrees<'a> {
    /// O, B, R, X 차례.
    bufs: [&'a [u8]; 4],
}

impl HwpTrees<'_> {
    fn buf(&self, w: Who) -> &[u8] {
        self.bufs[w as usize]
    }
}

impl Trees for HwpTrees<'_> {
    fn own_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who, fields: bool) -> bool {
        matches!((hwp_own(self.buf(wa), a, fields), hwp_own(self.buf(wb), b, fields)), (Some(p), Some(q)) if p == q)
    }

    fn span_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who) -> bool {
        match (self.buf(wa).get(a.span()), self.buf(wb).get(b.span())) {
            (Some(p), Some(q)) => hwp_eq(p, q),
            _ => false,
        }
    }

    fn plain(&self, n: &Node, w: Who) -> bool {
        // 라벨이 아니라 CTRL_HEADER 몸의 컨트롤 id(LE)를 직접 본다.
        let Some(rec) = n.own().next().and_then(|r| self.buf(w).get(r.clone())) else { return false };
        let Some(h) = parse_recs(rec).ok().and_then(|v| v.first().copied()) else { return false };
        let id = rec.get(h.body..h.end).and_then(|b| b.get(..4));
        h.tag == TAG_CTRL_HEADER && id.is_some_and(|id| PLAIN_IDS.iter().any(|p| p.as_slice() == id))
    }

    fn ext_own_ok(&self, n: Four<'_>) -> bool {
        let own = |a: &Node, w: Who| hwp_own(self.buf(w), a, false);
        let (Some(o), Some(b), Some(r), Some(x)) = (own(n.o, Who::O), own(n.b, Who::B), own(n.r, Who::R), own(n.x, Who::X))
        else {
            return false;
        };
        if o == b {
            // ③이 쓰인 마디가 아니다(그 마디는 `own_ok`가 본다).
            return false;
        }
        let pay = |v: &[MaskedRec]| -> Option<Vec<(u16, Vec<u8>)>> {
            let mut out = Vec::new();
            for (_, _, body) in v.iter().filter(|(t, _, _)| *t == TAG_PARA_TEXT) {
                for (c, rg) in ext_payloads(body)? {
                    out.push((c, body.get(rg)?.to_vec()));
                }
            }
            Some(out)
        };
        let same_pay = matches!((pay(&x), pay(&o)), (Some(p), Some(q)) if p == q);
        let masked = |mut v: Vec<MaskedRec>| mask_ext_payloads(&mut v).map(|()| v);
        same_pay
            && matches!((masked(o), masked(b)), (Some(p), Some(q)) if p == q)
            && matches!((masked(x), masked(r)), (Some(p), Some(q)) if p == q)
    }
}

fn hwp_sections(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    let o = cfb_streams(&base.orig).map_err(|_| BROKEN)?;
    let x = cfb_streams(merged).map_err(|_| BROKEN)?;
    let r = cfb_streams(r1).map_err(|_| BROKEN)?;
    let comp_o = header_attr(&o).map_err(|_| BROKEN)? & 1 == 1;
    let comp_x = compressed(&x).map_err(|_| BROKEN)?;
    let comp_r = compressed(&r).map_err(|_| BROKEN)?;
    let names = section_names(&o).map_err(|_| BROKEN)?;
    for (k, name) in names.iter().enumerate() {
        let section = u32::try_from(k).map_err(|_| BROKEN)?;
        let st = VerifyFailure::Structure { section, unit: 0 };
        let ob = plain(&o, name, comp_o).map_err(|_| st)?;
        let xb = plain(&x, name, comp_x).map_err(|_| st)?;
        if ob == xb {
            continue;
        }
        let rb = plain(&r, name, comp_r).map_err(|_| st)?;
        let slices = |b: &[u8]| -> Option<(Vec<Range<usize>>, usize)> {
            let us = units(&parse_recs(b).ok()?);
            let paras = us.iter().take_while(|u| u.tag == TAG_PARA_HEADER).count();
            Some((us.iter().map(|u| u.start..u.end).collect(), paras))
        };
        let (Some((uo, nop)), Some((ux, _)), Some((ur, nrp))) = (slices(&ob), slices(&xb), slices(&rb)) else {
            return Err(st);
        };
        let (Some(o), Some(x), Some(r)) = (cut(&ob, &uo), cut(&xb, &ux), cut(&rb, &ur)) else { return Err(st) };
        let sec = Sec { o, x, r, nop, nrp };
        let locks = base.locks.get(k).map(Vec::as_slice).unwrap_or(&[]);
        check_section(&HwpUnits { ext: base.options.ext_payload }, section, &sec, locks, journal)?;
    }
    Ok(())
}

// ---- hwpx ----

/// R1 쪽과 견줄 때 보지 않는 묶음 항목 참조 속성(병합이 `Fixer`로 O 항목 id로 바꾼다).
const ITEM_REFS: &[&str] = &["binaryItemIDRef", "idRef"];

/// 하위 나무째 바꿔도 되는 `ctrl`의 바로 아래 요소.
const PLAIN_ELEMS: &[&str] = &["colPr", "header", "footer", "footNote", "pageNum", "pageHiding", "newNum"];

/// 토큰열에서 요소 `els`의 속성 `attr` 값(들)을 비운다.
fn blank_attrs(t: &mut [Tok], els: Option<&[&str]>, attrs: &[&str]) {
    for tok in t.iter_mut() {
        if let Tok::Open(n, a) = tok {
            if els.is_some_and(|e| !e.contains(&n.as_str())) {
                continue;
            }
            for (k, v) in a.iter_mut() {
                if attrs.contains(&k.as_str()) {
                    v.clear();
                }
            }
        }
    }
}

fn toks_eq(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tok_eq(x, y))
}

/// 글 `s`의 정규화 토큰열(같은 묶음 경계 뺌). `r1`이면 묶음 항목 참조 값을 비운다.
fn hwpx_toks(s: &str, r1: bool) -> Option<Vec<Tok>> {
    let mut t = drop_run_seams(norm_tokens(s).ok()?);
    if r1 {
        blank_attrs(&mut t, None, ITEM_REFS);
    }
    Some(t)
}

fn hwpx_eq(a: &str, b: &str, r1: bool) -> bool {
    matches!((hwpx_toks(a, r1), hwpx_toks(b, r1)), (Some(p), Some(q)) if toks_eq(&p, &q))
}

struct HwpxUnits;

impl Units for HwpxUnits {
    type Buf = str;

    fn eq(&self, a: &str, b: &str, r1: bool) -> bool {
        hwpx_eq(a, b, r1)
    }

    fn inner(&self, o: &str, inner: &InnerUnit, r: &str, x: &str, at: UnitAt<'_>) -> Result<bool, ()> {
        let (Some(xt), Some(rt)) = (hwpx_tree(x), hwpx_tree(r)) else { return Err(()) };
        if !same_shape(&xt, &rt) {
            return Err(());
        }
        let Ok(b) = std::str::from_utf8(&inner.r0) else { return Ok(false) };
        let (Some(ot), Some(bt)) = (hwpx_tree(o), hwpx_tree(b)) else { return Ok(false) };
        let t = HwpxTrees { bufs: [o, b, r, x] };
        Ok(Walk { t: &t, at, ext: false }.para(Four { o: &ot, b: &bt, r: &rt, x: &xt }, Some(&inner.root), &[]))
    }
}

struct HwpxTrees<'a> {
    /// O, B, R, X 차례.
    bufs: [&'a str; 4],
}

impl HwpxTrees<'_> {
    fn buf(&self, w: Who) -> &str {
        self.bufs[w as usize]
    }
}

impl Trees for HwpxTrees<'_> {
    fn own_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who, fields: bool) -> bool {
        let r1 = wa == Who::R || wb == Who::R;
        let own = |n: &Node, w: Who| -> Option<Vec<Tok>> {
            let mut t = own_toks(n, self.buf(w))?;
            if fields && n.label == "tbl" {
                blank_attrs(&mut t, Some(&["sz", "cellSz"]), &["height"]);
            }
            if r1 {
                blank_attrs(&mut t, None, ITEM_REFS);
            }
            Some(t)
        };
        matches!((own(a, wa), own(b, wb)), (Some(p), Some(q)) if toks_eq(&p, &q))
    }

    fn span_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who) -> bool {
        match (self.buf(wa).get(a.span()), self.buf(wb).get(b.span())) {
            (Some(p), Some(q)) => hwpx_eq(p, q, wa == Who::R || wb == Who::R),
            _ => false,
        }
    }

    fn plain(&self, n: &Node, w: Who) -> bool {
        let Some(t) = self.buf(w).get(n.span()).and_then(|s| norm_tokens(s).ok()) else { return false };
        match t.first() {
            Some(Tok::Open(n, _)) if n == "secPr" => return true,
            Some(Tok::Open(n, _)) if n == "ctrl" => {}
            _ => return false,
        }
        // `ctrl` 바로 아래 요소가 모두 정해 둔 것이어야 한다.
        let (mut depth, mut kids) = (0i32, 0u32);
        for x in &t {
            match x {
                Tok::Open(n, _) => {
                    if depth == 1 {
                        if !PLAIN_ELEMS.contains(&n.as_str()) {
                            return false;
                        }
                        kids += 1;
                    }
                    depth += 1;
                }
                Tok::Close(_) => depth -= 1,
                Tok::Text(_) => {}
            }
        }
        kids > 0
    }
}

fn open_zip(b: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>, VerifyFailure> {
    ZipArchive::new(Cursor::new(b)).map_err(|_| BROKEN)
}

fn hwpx_sections(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    let o_paths = section_paths(&base.orig).map_err(|_| BROKEN)?;
    let r_paths = section_paths(r1).map_err(|_| BROKEN)?;
    let (mut oz, mut xz, mut rz) = (open_zip(&base.orig)?, open_zip(merged)?, open_zip(r1)?);
    for k in 0..base.sections.len() {
        let section = u32::try_from(k).map_err(|_| BROKEN)?;
        let st = VerifyFailure::Structure { section, unit: 0 };
        let (Some(op), Some(rp)) = (o_paths.get(k), r_paths.get(k)) else { return Err(st) };
        let ox = read_text(&mut oz, op).map_err(|_| st)?;
        let xx = read_text(&mut xz, op).map_err(|_| st)?;
        if ox == xx {
            continue;
        }
        let rx = read_text(&mut rz, rp).map_err(|_| st)?;
        let pfx = |x: &str| root_namespaces(x).and_then(|n| para_prefix(&n)).map_err(|_| st);
        let (o_pfx, r_pfx) = (pfx(&ox)?, pfx(&rx)?);
        let uo = top_units(&ox, &o_pfx).map_err(|_| st)?;
        let ux = top_units(&xx, &o_pfx).map_err(|_| st)?;
        let ur = top_units(&rx, &r_pfx).map_err(|_| st)?;
        // 구역 머리(뿌리 시작 태그 등)와 꼬리 원문은 O 그대로여야 한다.
        let head = |x: &'_ str, u: &[Range<usize>]| x.get(..u.first().map_or(x.len(), |r| r.start)).map(str::to_string);
        let tail = |x: &'_ str, u: &[Range<usize>]| x.get(u.last().map_or(x.len(), |r| r.end)..).map(str::to_string);
        if head(&xx, &ux) != head(&ox, &uo) {
            return Err(VerifyFailure::Outside { section, unit: 0 });
        }
        if tail(&xx, &ux) != tail(&ox, &uo) {
            let last = u32::try_from(ux.len().saturating_sub(1)).unwrap_or(u32::MAX);
            return Err(VerifyFailure::Outside { section, unit: last });
        }
        let (Some(o), Some(x), Some(r)) = (cut_str(&ox, &uo), cut_str(&xx, &ux), cut_str(&rx, &ur)) else {
            return Err(st);
        };
        let sec = Sec { nop: o.len(), nrp: r.len(), o, x, r };
        let locks = base.locks.get(k).map(Vec::as_slice).unwrap_or(&[]);
        check_section(&HwpxUnits, section, &sec, locks, journal)?;
    }
    Ok(())
}
