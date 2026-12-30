//! 용지 값 심기와 본문 폭이 바뀐 구역의 줄 배치(두 번째 바퀴 N3).
//!
//! **용지 값 심기.** 값 열 가지(폭, 높이, 방향, 여백 일곱(제본 여백 포함), 제본)가 바뀐 구역 정의는 원본에 바뀐 값만 심는다.
//! hwp는 PAGE_DEF 레코드 몸의 그 4바이트(방향·제본은 속성의 아래 세 비트), hwpx는 `pagePr`·`margin`의 그 속성 글자다.
//! 받는 조건은 셋이고 하나라도 어긋나면 심지 않는다(부른 쪽이 예전 규칙으로 돌아간다: 열린 단위는 R1, 잠긴 단위는 거절):
//! 1. 용지 정의가 O와 R1에 꼭 하나씩 있고 열 값을 모두 틀림없이 읽는다(모르는 글자·모자란 몸은 읽지 못한 것으로 본다).
//! 2. O의 열 값 = R0'의 열 값(rhwp가 원본의 값을 그대로 옮겼다).
//! 3. R1에서 열 값만 R0' 것으로 되돌리면 R0'와 같다(줄 배치를 가린다. 단위는 기준의 해시로, 마디는 R0' 바이트로 견준다).
//!    곧 바뀐 것은 용지 값뿐이다. 그래서 통째로 잠긴 단위에도 심을 수 있다.
//!
//! **본문 폭이 바뀐 구역의 줄 배치.** rhwp는 본문 폭이 바뀌면 그 구역의 최상위 문단과 그 문단에 바로 달린 각주의 문단을 새
//! 폭으로 다시 접는다(표 칸·머리말·꼬리말·미주는 그대로다). 원본에서 가져온 단위에 옛 폭의 줄 배치가 남으면 다시 열었을 때
//! 화면과 달라지므로 그 문단들의 줄 배치는 R1을 따른다: R1에 없으면 빼고(hwpx에서 rhwp는 스스로 잰 줄 배치를 적지 않는다),
//! 있으면 R1 것으로 바꾼다. 폭을 바꿨다가 처음 폭으로 돌아온 구역도 다시 접힌 것이라 같다(편집 지도의 `refolded`). 원본에
//! 없던 줄 배치는 넣지 않는다(다시 열 때 잰다). 나무를 세울 수 없거나 R1과 짝이 맞지 않으면 하지 않는다(`None`).
//!
//! **hwp의 표지.** rhwp가 스스로 잰 줄은 줄마다 비트 31을 세우고, 그 뜻은 `/RhwpLineSegTags`가 그 구역을 인증할 때만 통한다
//! (`hwp.rs`의 `Base::strip_synth`). 인증하지 않은 구역(한/글이 쓴 문서)에 그런 줄을 넣으면 저장된 줄로 읽혀 표 둘레의 자리가
//! 화면과 달라진다. 그래서 그런 구역에서는 R1에서 스스로 잰 줄을 옮기지 않고 뺀다(R1에서 온 단위도).
//!
//! 바깥 바이트를 읽으므로 패닉하지 않는다(색인 대신 `get`).

use std::ops::Range;

use super::hwp::mask_ext_payloads;
use super::hwpx::{self, attr_spans, local, scan_tags, tok_eq, TagKind};
use super::inner_hwpx::{masked_eq, own_toks};
use super::records::{
    self, parse_recs, TAG_PAGE_DEF, TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT,
};
use super::tree::{hwp_tree, hwpx_tree, Node};
use super::{PreserveError, UnitHash};

/// 용지 값의 수: 폭, 높이, 왼쪽, 오른쪽, 위, 아래, 머리말, 꼬리말, 제본 여백, 방향·제본.
const N: usize = 10;
/// 방향(비트 0: 가로)과 제본(비트 1..3) 값의 자리.
const FLAGS: usize = 9;

/// 구역 하나의 용지 값. 앞 아홉은 HWPUNIT, 마지막은 hwp PAGE_DEF 속성의 아래 세 비트와 같은 꼴(`FLAGS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageVals([u32; N]);

impl PageVals {
    /// 본문 폭(가로면 용지의 폭과 높이를 바꾼 뒤 왼쪽·오른쪽·제본 여백을 뺀 것). 제본이 맞쪽이어도 폭은 같다.
    pub fn body_width(&self) -> i64 {
        let [w, h, l, r, _, _, _, _, g, f] = self.0.map(i64::from);
        (if f & 1 == 1 { h } else { w }) - l - r - g
    }
}

/// 구역 하나의 용지를 바꿔도 저장이 받는가(기준을 만들 때 정한다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageGate {
    /// R0'의 용지 값. 읽지 못하면 `None`.
    pub vals: Option<PageVals>,
    /// 용지 값을 원본에 심을 수 있다(O의 값 = R0'의 값이고 고칠 자리가 모두 있다).
    pub plant: bool,
    /// 본문 폭을 바꿔도 된다: 통째로 열리지 않은 단위마다 줄 배치를 R1에 맞출 수 있다.
    pub relayout: bool,
    /// rhwp가 스스로 잰 줄 배치가 저장본에 남는다(hwp이고 원본 구역을 rhwp 표지가 인증한다).
    pub made: bool,
    /// 받은 본문 문단의 줄 배치를 rhwp가 모두 버린다(hwpx이고, 적힌 자리가 모두 0이면 그렇다).
    pub flat: bool,
}

// ---- hwp ----

/// PAGE_DEF 몸의 길이(최소)와 속성 자리.
const PAGE_BODY: usize = 40;
const ATTR_AT: usize = 36;
const FLAG_BITS: u32 = 0b111;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// 레코드 열에 하나뿐인 PAGE_DEF의 몸 자리. 없거나 둘 이상이거나 몸이 짧으면 `None`.
fn hwp_page(u: &[u8]) -> Option<Range<usize>> {
    let recs = parse_recs(u).ok()?;
    let mut it = recs.iter().filter(|r| r.tag == TAG_PAGE_DEF);
    let (one, more) = (it.next()?, it.next());
    (more.is_none() && one.end - one.body >= PAGE_BODY).then_some(one.body..one.end)
}

pub(super) fn hwp_vals(u: &[u8]) -> Option<PageVals> {
    let body = u.get(hwp_page(u)?)?;
    let mut v = [0u32; N];
    for (i, x) in v.iter_mut().enumerate() {
        *x = u32_at(body, i * 4)?;
    }
    v[FLAGS] &= FLAG_BITS;
    Some(PageVals(v))
}

/// 용지 값을 `v`로 바꾼 것. 속성의 나머지 비트와 다른 바이트는 그대로다.
fn hwp_set(u: &[u8], v: &PageVals) -> Option<Vec<u8>> {
    let at = hwp_page(u)?.start;
    let attr = u32_at(u, at + ATTR_AT)?;
    let mut out = u.to_vec();
    for (i, x) in v.0.iter().enumerate() {
        let x = if i == FLAGS { (attr & !FLAG_BITS) | x } else { *x };
        out.get_mut(at + i * 4..at + i * 4 + 4)?.copy_from_slice(&x.to_le_bytes());
    }
    Some(out)
}

/// 단위에 심기. `b`는 R0'의 용지 값, `h0`은 R0' 단위의 해시. 용지 값이 바뀌지 않았거나 조건이 어긋나면 `None`.
pub(super) fn hwp_plant(o: &[u8], b: &PageVals, h0: &UnitHash, r: &[u8]) -> Option<Vec<u8>> {
    let v = hwp_vals(r)?;
    if v == *b || hwp_vals(o)? != *b {
        return None;
    }
    let back = records::unit_hash(&hwp_set(r, b)?).ok()?;
    if back.masked != h0.masked {
        return None;
    }
    hwp_set(o, &v)
}

/// 구역 정의 마디에 심기(단위 안 병합). 조건은 단위와 같고, R0'는 바이트로 견준다.
pub(super) fn hwp_plant_node(o: &[u8], b: &[u8], r: &[u8]) -> Option<Vec<u8>> {
    let h0 = records::unit_hash(b).ok()?;
    hwp_plant(o, &hwp_vals(b)?, &h0, r)
}

/// 레코드 하나: 태그, 수준, 단위 안 범위, 몸의 시작.
type OwnRec = (u16, u16, Range<usize>, usize);

/// 문단 마디의 자기 레코드들.
fn own_recs(u: &[u8], p: &Node) -> Option<Vec<OwnRec>> {
    let mut out = Vec::new();
    for rg in p.own() {
        for x in parse_recs(u.get(rg.clone())?).ok()? {
            out.push((x.tag, x.level, rg.start + x.start..rg.start + x.end, rg.start + x.body));
        }
    }
    Some(out)
}

/// 본문 폭을 따라 다시 접히는 문단들: 최상위 문단과, `foot`인 바로 아래 컨트롤(각주)의 목록 문단들.
fn body_paras(root: &Node, foot: impl Fn(&Node) -> bool) -> Vec<&Node> {
    let mut out = vec![root];
    for c in root.children().filter(|c| foot(c)) {
        for l in c.children() {
            out.extend(l.children());
        }
    }
    out
}

/// 두 단위의 다시 접히는 문단 짝. 자식 컨트롤의 수·라벨이나 각주 문단 수가 다르면 `None`.
fn pair_body<'n>(
    (o, r): (&'n Node, &'n Node),
    (fo, fr): (impl Fn(&Node) -> bool, impl Fn(&Node) -> bool),
) -> Option<Vec<(&'n Node, &'n Node)>> {
    let same = o.children().count() == r.children().count()
        && o.children().zip(r.children()).all(|(a, b)| a.label == b.label && fo(a) == fr(b));
    let (po, pr) = (body_paras(o, fo), body_paras(r, fr));
    (same && po.len() == pr.len()).then(|| po.into_iter().zip(pr).collect())
}

/// 줄 배치가 가리키는 글이 같은가: 자기 PARA_TEXT가 덧붙은 값 말고 같다.
fn hwp_same_text(o: &[u8], po: &Node, r: &[u8], pr: &Node) -> bool {
    let text = |u: &[u8], p: &Node| {
        let mut v = Vec::new();
        for (tag, level, _, body) in own_recs(u, p)?.into_iter().filter(|x| x.0 == TAG_PARA_TEXT) {
            let end = own_recs(u, p)?.into_iter().find(|y| y.3 == body)?.2.end;
            v.push((tag, level, u.get(body..end)?.to_vec()));
        }
        mask_ext_payloads(&mut v).map(|()| v)
    };
    matches!((text(o, po), text(r, pr)), (Some(a), Some(b)) if a == b)
}

/// PARA_HEADER 몸의 줄 수(u16) 자리.
const LINE_COUNT: Range<usize> = 16..18;

/// 줄 배치 한 줄의 길이. 마지막 바이트의 위 비트가 비트 31(rhwp가 스스로 잰 줄)이다.
const LINE_ITEM: usize = 36;

/// 본문 폭이 바뀐 구역에서 원본에서 온 단위 `o`의 다시 접힌 문단들의 줄 배치를 R1 단위 `r`에 맞춘 것. 못 맞추면 `None`.
/// `strip`이면 rhwp가 스스로 잰 줄 배치는 옮기지 않고 뺀다(파일 머리 "hwp의 표지").
pub(super) fn hwp_relayout(o: &[u8], r: &[u8], strip: bool) -> Option<Vec<u8>> {
    if !parse_recs(o).ok()?.iter().any(|x| x.tag == TAG_PARA_LINE_SEG) {
        return Some(o.to_vec());
    }
    let (to, tr) = (hwp_tree(o)?, hwp_tree(r)?);
    let foot = |c: &Node| c.label == "fn  ";
    // (원본에서 바꿀 범위, 넣을 바이트)
    let mut edits: Vec<(Range<usize>, Vec<u8>)> = Vec::new();
    for (po, pr) in pair_body((&to, &tr), (foot, foot))? {
        let (ro, rr) = (own_recs(o, po)?, own_recs(r, pr)?);
        let segs = |v: &[OwnRec]| -> Vec<Range<usize>> {
            v.iter().filter(|x| x.0 == TAG_PARA_LINE_SEG).map(|x| x.2.clone()).collect()
        };
        let (so, sr) = (segs(&ro), segs(&rr));
        let bytes = |u: &[u8], v: &[Range<usize>]| -> Option<Vec<u8>> {
            v.iter().map(|s| u.get(s.clone())).collect::<Option<Vec<_>>>().map(|v| v.concat())
        };
        let synth = |x: &OwnRec| {
            let items = r.get(x.3..x.2.end).unwrap_or(&[]).as_chunks::<LINE_ITEM>().0;
            x.0 == TAG_PARA_LINE_SEG && items.iter().any(|i| i[LINE_ITEM - 1] & 0x80 != 0)
        };
        // R1에 줄 배치가 없으면(화면이 스스로 잰 줄을 비운 문단, `engine::page_fit`) 빼는 것이라 hwpx와 같이 글을 보지 않는다.
        let drop = sr.is_empty() || (strip && rr.iter().any(synth));
        let (bo, br) = (bytes(o, &so)?, if drop { Vec::new() } else { bytes(r, &sr)? });
        if so.is_empty() || bo == br {
            continue;
        }
        let (ho, hr) = (ro.first()?, rr.first()?);
        let heads = ho.0 == TAG_PARA_HEADER && hr.0 == TAG_PARA_HEADER && ho.1 == hr.1;
        // 줄은 글 자리를 가리키므로 같은 글일 때만 옮긴다. 빼는 것은 글을 보지 않는다.
        if !heads || !(drop || hwp_same_text(o, po, r, pr)) {
            return None;
        }
        let at = |h: &OwnRec| {
            let rg = h.3 + LINE_COUNT.start..h.3 + LINE_COUNT.end;
            (rg.end <= h.2.end).then_some(rg)
        };
        edits.push((at(ho)?, if drop { vec![0, 0] } else { r.get(at(hr)?)?.to_vec() }));
        for (i, s) in so.iter().enumerate() {
            edits.push((s.clone(), if i == 0 { br.clone() } else { Vec::new() }));
        }
    }
    splice(o, edits)
}

/// 겹치지 않는 범위들을 바꿔 끼운다.
fn splice(o: &[u8], mut edits: Vec<(Range<usize>, Vec<u8>)>) -> Option<Vec<u8>> {
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = Vec::with_capacity(o.len());
    let mut at = 0usize;
    for (rg, v) in &edits {
        out.extend_from_slice(o.get(at..rg.start)?);
        out.extend_from_slice(v);
        at = rg.end;
    }
    out.extend_from_slice(o.get(at..)?);
    Some(out)
}

/// 원본 단위를 `hwp_relayout`이 나중에(R1이 정해지기 전에) 받을 수 있는가. 다시 접힌 최상위 문단의 줄은 rhwp가 스스로 잰
/// 것이므로 `strip`이면 빼면 된다. 그 밖에 줄 배치가 있는 문단은 R1 것을 옮기므로 글이 같아야 한다.
fn hwp_can_relay(o: &[u8], b: &[u8], strip: bool) -> bool {
    let foot = |c: &Node| c.label == "fn  ";
    let (Some(to), Some(tb)) = (hwp_tree(o), hwp_tree(b)) else { return false };
    pair_body((&to, &tb), (foot, foot)).is_some_and(|v| {
        v.into_iter().enumerate().all(|(i, (po, pb))| {
            let lines = own_recs(o, po).is_none_or(|v| v.iter().any(|x| x.0 == TAG_PARA_LINE_SEG));
            (strip && i == 0) || !lines || hwp_same_text(o, po, b, pb)
        })
    })
}

/// 구역 하나의 기준 판정. `units`는 (O 단위, R0' 단위, 통째로 열렸나), `strip`은 원본 구역이 rhwp 표지로 인증되지 않았는가.
pub(super) fn hwp_gate(units: &[(&[u8], &[u8], bool)], strip: bool) -> PageGate {
    let Some((o, b, _)) = units.first() else { return PageGate::default() };
    let vals = hwp_vals(b);
    PageGate {
        vals,
        plant: vals.is_some() && hwp_vals(o) == vals,
        relayout: units.iter().all(|(o, b, open)| *open || hwp_can_relay(o, b, strip)),
        made: !strip,
        flat: false,
    }
}

// ---- hwpx ----

/// 용지 값마다 (요소, 속성). `FLAGS`는 `pagePr`의 `landscape`·`gutterType` 둘이라 따로 다룬다.
const HWPX_AT: [(&str, &str); FLAGS] = [
    ("pagePr", "width"),
    ("pagePr", "height"),
    ("margin", "left"),
    ("margin", "right"),
    ("margin", "top"),
    ("margin", "bottom"),
    ("margin", "header"),
    ("margin", "footer"),
    ("margin", "gutter"),
];
const LANDSCAPE: [&str; 2] = ["WIDELY", "NARROWLY"];
const BINDING: [&str; 3] = ["LEFT_ONLY", "LEFT_RIGHT", "TOP_BOTTOM"];

/// 하나뿐인 용지 정의의 값과 속성 값 자리. 자리는 `HWPX_AT` 차례에 `landscape`·`gutterType`을 이은 것이다.
struct XmlPage {
    vals: PageVals,
    at: [Option<Range<usize>>; FLAGS + 2],
}

/// `pagePr`이 하나, 그 안에 `margin`이 하나 있고, 있는 속성을 모두 틀림없이 읽을 때만. 없는 속성은 rhwp가 읽는 기본값(0,
/// 세로, 한쪽)으로 본다. 같은 속성이 두 번 있으면 읽지 못한 것으로 본다.
fn hwpx_page(u: &str) -> Option<XmlPage> {
    let tags = scan_tags(u).ok()?;
    let name = |i: usize| local(tags[i].name(u));
    let mut opens = (0..tags.len()).filter(|i| tags[*i].kind != TagKind::Close && name(*i) == "pagePr");
    let (page, more) = (opens.next()?, opens.next());
    if more.is_some() || tags[page].kind != TagKind::Open {
        return None;
    }
    let end = (page..tags.len()).find(|i| tags[*i].kind == TagKind::Close && name(*i) == "pagePr")?;
    let mut margins = (page + 1..end).filter(|i| tags[*i].kind != TagKind::Close && name(*i) == "margin");
    let (margin, more) = (margins.next()?, margins.next());
    if more.is_some() {
        return None;
    }
    let find = |tag: usize, attr: &str| -> Option<Option<Range<usize>>> {
        let spans = attr_spans(u, &tags[tag]);
        let mut it = spans.into_iter().filter(|(n, _)| &u[n.clone()] == attr).map(|(_, v)| v);
        let (one, more) = (it.next(), it.next());
        more.is_none().then_some(one)
    };
    let mut at: [Option<Range<usize>>; FLAGS + 2] = Default::default();
    let mut v = [0u32; N];
    for (i, (el, attr)) in HWPX_AT.iter().enumerate() {
        at[i] = find(if *el == "pagePr" { page } else { margin }, attr)?;
        if let Some(rg) = &at[i] {
            let s = &u[rg.clone()];
            v[i] = s.parse().ok()?;
            // 앞의 0이나 부호가 붙은 글자는 다루지 않는다.
            if v[i].to_string() != s {
                return None;
            }
        }
    }
    for (k, (attr, names, shift)) in [("landscape", &LANDSCAPE[..], 0), ("gutterType", &BINDING[..], 1)].iter().enumerate() {
        at[FLAGS + k] = find(page, attr)?;
        if let Some(rg) = &at[FLAGS + k] {
            v[FLAGS] |= u32::try_from(names.iter().position(|n| *n == &u[rg.clone()])?).ok()? << shift;
        }
    }
    Some(XmlPage { vals: PageVals(v), at })
}

pub(super) fn hwpx_vals(u: &str) -> Option<PageVals> {
    hwpx_page(u).map(|p| p.vals)
}

/// 용지 값을 `v`로 바꾼 것. 다른 값의 속성 글자만 바꾸고, 바꿀 속성이 없으면 `None`.
fn hwpx_set(u: &str, v: &PageVals) -> Option<String> {
    let p = hwpx_page(u)?;
    let mut edits: Vec<(Range<usize>, Vec<u8>)> = Vec::new();
    for i in 0..FLAGS {
        if p.vals.0[i] != v.0[i] {
            edits.push((p.at[i].clone()?, v.0[i].to_string().into_bytes()));
        }
    }
    let (old, new) = (p.vals.0[FLAGS], v.0[FLAGS]);
    if old & 1 != new & 1 {
        edits.push((p.at[FLAGS].clone()?, LANDSCAPE[(new & 1) as usize].as_bytes().to_vec()));
    }
    if old >> 1 != new >> 1 {
        edits.push((p.at[FLAGS + 1].clone()?, BINDING.get((new >> 1) as usize)?.as_bytes().to_vec()));
    }
    String::from_utf8(splice(u.as_bytes(), edits)?).ok()
}

/// 단위에 심기(`hwp_plant`와 같은 조건). `r`은 고치지 않은 R1 단위, `pfx`는 R1의 문단 접두어.
pub(super) fn hwpx_plant(o: &str, b: &PageVals, h0: &UnitHash, r: &str, pfx: &str) -> Option<String> {
    let v = hwpx_vals(r)?;
    if v == *b || hwpx_vals(o)? != *b {
        return None;
    }
    let back = hwpx::unit_hash(&hwpx_set(r, b)?, pfx).ok()?;
    if back.masked != h0.masked {
        return None;
    }
    hwpx_set(o, &v)
}

/// 구역 정의 마디에 심기(단위 안 병합). `b`·`r`은 O 꼴로 고친 것이라 바이트가 아니라 정규화 토큰열로 견준다.
pub(super) fn hwpx_plant_node(o: &str, b: &str, r: &str) -> Option<String> {
    let (vb, v) = (hwpx_vals(b)?, hwpx_vals(r)?);
    if v == vb || hwpx_vals(o)? != vb || !masked_eq(&hwpx_set(r, &vb)?, b) {
        return None;
    }
    hwpx_set(o, &v)
}

/// 각주를 담은 `ctrl` 마디인가.
pub(super) fn is_footnote(n: &Node, x: &str) -> bool {
    let first = || {
        let s = x.get(n.span())?;
        scan_tags(s).ok()?.get(1).map(|t| local(t.name(s)) == "footNote")
    };
    n.label == "ctrl" && first().unwrap_or(false)
}

/// 문단 마디의 자기 줄 배치 요소들(단위 안 범위). 자식 컨트롤 안의 것은 세지 않는다.
fn own_seg_ranges(p: &Node, all: &[Range<usize>]) -> Vec<Range<usize>> {
    all.iter().filter(|s| p.own().any(|o| o.start <= s.start && s.end <= o.end)).cloned().collect()
}

/// 두 문단의 자기 부분이 줄 배치를 가리면 같은가(정규화 토큰열).
fn hwpx_same_text((p, u): (&Node, &str), (q, v): (&Node, &str)) -> bool {
    matches!((own_toks(p, u), own_toks(q, v)), (Some(x), Some(y))
        if x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| tok_eq(a, b)))
}

/// 줄 배치 요소들의 범위(접두어를 보지 않는다).
fn all_segs(u: &str) -> Option<Vec<Range<usize>>> {
    let tags = scan_tags(u).ok()?;
    let name = tags.iter().map(|t| t.name(u)).find(|n| local(n) == "linesegarray");
    match name.map(hwpx::prefix) {
        None => Some(Vec::new()),
        Some(p) => hwpx::lineseg_spans(u, &tags, p?).ok(),
    }
}

/// 본문 폭이 바뀐 구역에서 원본에서 온 단위 `o`의 다시 접힌 문단들의 줄 배치를 R1 단위 `r`에 맞춘 것. `fix`는 R1 조각을 O
/// 꼴로 고친다(접두어). 못 맞추면 `None`.
pub(super) fn hwpx_relayout(
    o: &str,
    r: &str,
    fix: &mut dyn FnMut(&str) -> Result<String, PreserveError>,
) -> Option<String> {
    let so = all_segs(o)?;
    if so.is_empty() {
        return Some(o.to_string());
    }
    let sr = all_segs(r)?;
    let (to, tr) = (hwpx_tree(o)?, hwpx_tree(r)?);
    let mut edits: Vec<(Range<usize>, Vec<u8>)> = Vec::new();
    for (po, pr) in pair_body((&to, &tr), (|c: &Node| is_footnote(c, o), |c: &Node| is_footnote(c, r)))? {
        let (a, b) = (own_seg_ranges(po, &so), own_seg_ranges(pr, &sr));
        if a.is_empty() {
            continue;
        }
        if b.is_empty() {
            edits.extend(a.into_iter().map(|s| (s, Vec::new())));
            continue;
        }
        // R1이 줄 배치를 지녔다(다시 접지 않은 문단): 같은 글을 가리킬 때만 그대로 옮긴다.
        if a.len() != b.len() || !hwpx_same_text((po, o), (pr, r)) {
            return None;
        }
        for (s, t) in a.into_iter().zip(b) {
            edits.push((s, fix(r.get(t)?).ok()?.into_bytes()));
        }
    }
    String::from_utf8(splice(o.as_bytes(), edits)?).ok()
}

/// 구역 하나의 기준 판정. `units`는 (O 단위, R0' 단위, 통째로 열렸나).
pub(super) fn hwpx_gate(units: &[(&str, &str, bool)]) -> PageGate {
    let Some((o, b, _)) = units.first() else { return PageGate::default() };
    let vals = hwpx_vals(b);
    let plant = vals.is_some() && hwpx_page(o).is_some_and(|p| Some(p.vals) == vals && p.at.iter().all(Option::is_some));
    // R1이 그 문단들의 줄 배치를 버렸을 때(본문 폭이 바뀌면 그렇다)를 본다.
    let relayout = units.iter().all(|(o, b, open)| {
        *open || !o.contains("linesegarray") || {
            let trees = (hwpx_tree(o), hwpx_tree(b));
            let (Some(x), Some(y), Some(segs)) = (&trees.0, &trees.1, all_segs(o)) else { return false };
            // 각주 문단은 R1 것을 옮기므로 글이 같아야 한다.
            pair_body((x, y), (|c: &Node| is_footnote(c, o), |c: &Node| is_footnote(c, b))).is_some_and(|v| {
                v.into_iter()
                    .skip(1)
                    .all(|(p, q)| own_seg_ranges(p, &segs).is_empty() || hwpx_same_text((p, o), (q, b)))
            })
        }
    });
    // 최상위 문단의 줄 배치는 단위의 맨 끝에 있다.
    let lined = |u: &str| u.rfind("</").is_some_and(|at| u[..at].trim_end().ends_with("linesegarray>"));
    let flat = units.iter().any(|(o, ..)| lined(o)) && !units.iter().any(|(_, b, _)| lined(b));
    PageGate { vals, plant, relayout, made: false, flat }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(tag: u16, level: u32, body: &[u8]) -> Vec<u8> {
        let head = u32::from(tag) | level << 10 | (body.len() as u32) << 20;
        [&head.to_le_bytes()[..], body].concat()
    }

    /// 문단 하나: 글자 `c`, 줄 배치 한 줄(`made`면 rhwp가 스스로 쟀다는 비트 31). `None`이면 줄 배치가 없다.
    fn para(c: u8, made: Option<bool>) -> Vec<u8> {
        let mut head = [0u8; 22];
        head[LINE_COUNT.start] = u8::from(made.is_some());
        let mut line = [7u8; LINE_ITEM];
        line[LINE_ITEM - 1] = if made == Some(true) { 0x80 } else { 0 };
        let mut u = [rec(TAG_PARA_HEADER, 0, &head), rec(TAG_PARA_TEXT, 1, &[c, 0, 13, 0])].concat();
        if made.is_some() {
            u.extend(rec(TAG_PARA_LINE_SEG, 1, &line));
        }
        u
    }

    /// R1에 줄 배치가 없으면 원본의 옛 줄 배치를 뺀다: rhwp가 글을 다르게 다시 쓴 잠긴 단위여도 된다(빼는 것은 글 자리와 상관없다).
    /// 줄을 옮기는 것은 글이 같을 때만이다.
    #[test]
    fn lines_missing_in_r1_are_dropped_whatever_the_text() {
        let o = para(0x41, Some(false));
        for strip in [false, true] {
            assert_eq!(hwp_relayout(&o, &para(0x41, None), strip), Some(para(0x41, None)), "같은 글, strip {strip}");
            assert_eq!(hwp_relayout(&o, &para(0x42, None), strip), Some(para(0x41, None)), "다른 글, strip {strip}");
        }
        let other = |made| para(0x42, Some(made));
        assert_eq!(hwp_relayout(&o, &other(true), true), Some(para(0x41, None)), "스스로 잰 줄은 뺀다");
        assert_eq!(hwp_relayout(&o, &other(true), false), None, "인증된 구역: 다른 글의 줄은 옮기지 않는다");
        // 옮길 줄이 원본과 같으면 할 일이 없고, 다르면 거절한다.
        assert_eq!(hwp_relayout(&o, &other(false), true), Some(o.clone()));
        let mut moved = other(false);
        let last = moved.len() - 2;
        moved[last] = 9;
        assert_eq!(hwp_relayout(&o, &moved, true), None, "한/글이 잰 줄: 다른 글의 줄은 옮기지 않는다");
    }
}
