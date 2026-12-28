//! hwp 단위 안 세 갈래 병합(M3a T6).
//!
//! 단위 하나(최상위 문단)의 O·B(R0')·R(R1) 나무를 마디마다 맞대어 병합한다(계획 "잠금 지도와 병합 모형"의
//! 마디 규칙). 세 마디 O·B·R에 대해 차례로:
//! 1. R 하위 나무 = B 하위 나무(바이트) → O 그대로.
//! 2. 문단 마디이고 R의 자식 모양이 B와 다르면(나눈·합친 문단): O = B 하위 나무째(줄 배치 가림)면 R 통째, 아니면 거절.
//! 3. 자기 부분: (가) R = B(줄 배치 가림)면 O 것(줄 배치만 다르면 O = B이고 레코드 배치가 같을 때 R 줄 배치 이식).
//!    (다) 문단 아닌 마디에서 R − B 차이가 모두 허용 필드면 O + (R − B)(높이 규칙). (나) O = B면 R 것. (라) 그 밖은 거절.
//! 4. 목록 마디: 편집 지도의 칸 목록 지도로 R 문단 i ↔ 원본 o. `Some(o)` → 재귀, `None` → R 문단 통째.
//!    지도에 없는 원본 문단은 O = B 하위 나무째여야 한다. 캡션 목록은 1을 따라야 한다.
//! 5. 그 밖 마디: O·B·R 자식 수·종류·라벨·캡션 표시가 같아야 하고 차례로 재귀.
//! 6. 짜 맞추기: 자기 부분을 R에서 가져오면 R 틀, 아니면 O 틀에 자식 결과를 끼운다.
//! 7. 짝지은 표나 그리기 개체가 아닌 컨트롤(두 번째 바퀴 N3): 1을 따르고, 아니면 정해 둔 종류(`PLAIN_CTRLS`: 구역 정의, 단 정의, 머리말,
//!    꼬리말, 각주, 쪽 번호 위치, 감추기, 새 번호)이고 O = B 하위 나무째(줄 배치 가림)일 때만 R 하위 나무째 받는다.
//!    그 밖(그림, 짝 없는 표와 도형, 필드, 미주 등)은 거절. 구역 정의는 그보다 먼저 용지 값만 심기를 본다(`page_def`. O ≠ B여도
//!    된다). 본문 폭이 바뀐 구역에서 줄 배치만 다른 각주는 O를 둔다(줄 배치는 단위를 다 짠 뒤 `page_def`가 R1에 맞춘다).
//!    머리말·꼬리말은 O = B를 견줄 때 그 안 자동 번호(`atno`)의 번호 값 두 바이트도 가린다(두 번째 바퀴 N5-2. rhwp가 열 때
//!    번호를 다시 매겨 고치지 않은 것도 다르다). 가린 만큼 지킨다: R의 번호 가운데 B에 있던 것에는 O의 값을 심고, 새로 넣은
//!    것은 R의 값을 둔다. 어느 것이 B에 있던 번호인지 가릴 수 없으면 거절.
//! 8. 규칙 7이 받은 하위 나무 안에서도(머리말 안의 표, 문단이 여럿인 각주) R이 B와 바이트까지 같은 마디는 O 것을 둔다. 자기 부분도
//!    그렇다. 이미 O = B이므로 어느 쪽을 골라도 글은 같고, 줄 배치와 번호 값이 원본대로 남는다. 문단 수가 달라진 목록은 앞과
//!    뒤에서 같은 문단끼리만 짝짓는다(`tree::pair_paras`). 편집 지도에는 이 안이 없다.
//! 9. 짝지은 그리기 개체(글상자): 목록과 문단은 4를 따르되, 개체의 자기 부분은 R = B(바이트)여야 하고 O를 둔다. 글상자 목록 머리도
//!    문단 수(몸 0..2) 말고는 그렇다. O = B라도 R 것을 받지 않으므로, 글을 고쳐도 도형의 크기, 테두리, 채우기, 모르는 확장은 원본
//!    바이트 그대로다. 높이 규칙은 없다(그 안의 표는 자기 규칙을 따른다).
//! 10. 누름틀: 사람이 비워 글이 안내문이 된 것이면 O에서 "고쳤음" 비트만 내리고, 채운 것이면 그 비트만 세운다(`slot_bit`). 그 밖의 필드 변화는 거절.
//!
//! 높이 규칙: 표 높이(표 CTRL_HEADER 몸 20..24)와 칸 높이(칸 LIST_HEADER 몸 20..24)는 그 표 안(모든 깊이) 칸 목록
//! 가운데 하나라도 문단 수가 바뀌었거나 짝지은 문단의 줄 수(PARA_HEADER 몸 16..18)가 바뀌었을 때만 O + (R − B),
//! 아니면 O 값. LIST_HEADER 문단 수(몸 0..2)는 늘 O + (R − B). 비운 누름틀의 문단처럼 줄 배치를 빼고 내보낸 문단은 R에 적힌 0이 아니라
//! 화면의 줄 수로 견준다(`EditJournal::unlined`).
//!
//! "빈 설명" 규칙(`without_empty_note`): 표 머리에 개체 설명문이 없는 문서(CTRL_HEADER 몸 44바이트)가 있다. rhwp는 표의 높이가 바뀌면
//! 그 머리를 새로 쓰면서 설명문의 길이 0(두 바이트)을 덧붙인다. 그 두 바이트만 늘었으면 없는 것으로 보고 (다)를 쓴다. 저장본의 머리는
//! O의 것 그대로 44바이트다. 다른 값이나 다른 길이가 늘었으면 지금처럼 거절한다.
//!
//! ③ 확장 컨트롤 덧붙은 값(`merge_unit_with`의 `ext`, 기준이 `CaptureOptions::ext_payload`로 만들어졌을 때만): 문단 자기
//! 부분이 O ≠ B이지만 PARA_TEXT의 8단위 컨트롤 글자 덧붙은 값(`records::ext_payloads`)을 가리면 같을 때, (나) 대신 R 자기
//! 부분에 O의 덧붙은 값을 같은 차례·같은 코드 자리에 되심어 쓴다(R 틀). O와 R의 코드 열이 다르면 거절("덧붙은 값").
//! "새 탭" 규칙(`refill`): 탭(코드 9)은 컨트롤이 아니라 사람이 넣고 지우는 글이므로 코드 열에서 빼고 견준다. 나머지(필드의 시작과 끝, 표,
//! 각주 따위)는 앞의 규칙 그대로다. 탭의 값은 R이 적은 것이 받은 탭의 값이면 그것을 둔다(rhwp가 탭마다 값을 들고 다닌다). 빈 값이면
//! 앞뒤 글로 짝이 정해지는(`records::settled`) 받은 탭의 값, 짝이 없거나 정할 수 없으면 새 탭으로 보고 빈 값이다(탭 자리는 문단 모양이
//! 정한다). 받은 파일에 없던 값인데 짝도 없으면 거절("덧붙은 값").
//! "비운 너비" 규칙(`emptied`): rhwp는 글을 넣은 문단에서 오른쪽 탭의 너비만 0으로 지운다(다음에 문단의 탭 자리로 다시 잰다). 너비를 뺀
//! 나머지가 받은 어느 오른쪽 탭의 것과 같으면 받은 탭으로 보고, 저장본에도 너비를 비워 둔다(글이 바뀐 줄에 옛 너비를 심으면 탭 뒤 글이
//! 밀린다). 글이 받은 것과 완전히 같을 때만(되돌린 문단) 같은 자리의 받은 탭의 값을 되심는다.
//! 덧붙은 값을 가린 비교는 이 갈래에만 쓴다(규칙 1·2·(가)·(나)·목록의 "O = B 하위 나무째"는 가리지 않는다).
//!
//! 잠금 지도의 `text`·`whole`은 보지 않는다(나무만 보고 판단한다. 지도는 컨트롤·목록의 모형 순번을 찾는 데만 쓴다).
//! 바깥 바이트를 읽으므로 패닉하지 않는다(색인 대신 `get`).

use std::collections::BTreeMap;
use std::ops::Range;

use super::locks::{CellLock, InnerUnit, ParaLock, TableLock, UnitAt};
use super::hwp::mask_ext_payloads;
use super::page_def;
use super::slot_bit;
use super::records::{
    ext_payloads, glyphs, graft_layout, parse_recs, settled, Glyph, RIGHT_TAB, TAB, TAB_KIND_AT, TAB_WIDTH, TAG_CTRL_HEADER,
    TAG_LIST_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT,
};
use super::tree::{hwp_tree, pair_paras, same_shape, Item, Kind, Node};
use super::{EditedLineSeg, LayoutPolicy, PreserveError, PreserveOptions};
use crate::engine::journal::ListKey;
use crate::protocol::CellStep;

/// 거절 까닭(규약의 고정 글).
type Why = &'static str;
const W_OWN: Why = "자기 부분";
const W_SHAPE: Why = "자식 모양";
const W_SPLIT: Why = "나눔·합침 자리";
const W_MAP: Why = "목록 지도";
const W_CAPTION: Why = "캡션";
const W_TREE: Why = "나무";
const W_EXT: Why = "덧붙은 값";

/// 규칙 7이 하위 나무째 받는 컨트롤(CTRL_HEADER 몸 앞 4바이트를 뒤집은 글, `tree` 라벨).
const PLAIN_CTRLS: [&str; 8] = ["secd", "cold", "head", "foot", "fn  ", "pgnp", "pghd", "nwno"];

/// 그 가운데 안의 자동 번호 값을 가려 견주는 것.
const NUMBERED_CTRLS: [&str; 2] = ["head", "foot"];

/// 자동 번호 CTRL_HEADER의 컨트롤 id(파일에 적힌 바이트 차례)와 몸의 번호 값(u16).
const NUMBER_ID: &[u8] = b"onta";
const NUMBER: Range<usize> = 8..10;

/// LIST_HEADER 몸의 문단 수(u16).
const LIST_COUNT: Range<usize> = 0..2;
/// 표 CTRL_HEADER 몸의 높이, 칸 LIST_HEADER 몸의 칸 높이(u32).
const HEIGHT: Range<usize> = 20..24;
/// PARA_HEADER 몸의 줄 수(u16).
const LINE_COUNT: Range<usize> = 16..18;

/// O 단위·기준의 Inner·R1 단위 → 병합한 단위 바이트. 마디 규칙을 못 따르면 `InnerConflict`.
/// `opt.edited_lineseg`가 Keep이 아니면 `Unsupported`.
/// `wide`: 이 구역의 본문 폭이 바뀌었다(`page_def`).
/// ③: `ext`(기준이 덧붙은 값을 가려 글을 열었다)가 참이면 덧붙은 값만 다른 문단 자기 부분도 되심어 받는다.
pub(crate) fn merge_unit_with(
    o: &[u8],
    inner: &InnerUnit,
    r1: &[u8],
    at: UnitAt<'_>,
    opt: &PreserveOptions,
    ext: bool,
    wide: bool,
) -> Result<Vec<u8>, PreserveError> {
    if opt.edited_lineseg != EditedLineSeg::Keep {
        return Err(PreserveError::Unsupported);
    }
    let conflict = |why: Why| PreserveError::InnerConflict { section: at.section, why };
    let b: &[u8] = &inner.r0;
    let (ot, bt, rt) = match (hwp_tree(o), hwp_tree(b), hwp_tree(r1)) {
        (Some(x), Some(y), Some(z)) => (x, y, z),
        _ => return Err(conflict(W_TREE)),
    };
    if !same_shape(&ot, &bt) {
        return Err(conflict(W_TREE));
    }
    let m = Merger { o, b, r: r1, at, layout: opt.layout, ext, wide };
    let (out, _) = m.para(&ot, &bt, &rt, Some(&inner.root), &[]).map_err(conflict)?;
    // 짜 맞춘 단위가 다시 나무로 서야 한다(레코드 level 열·문단 머리).
    if hwp_tree(&out).is_none() {
        return Err(conflict(W_TREE));
    }
    Ok(out)
}

/// 마디 하나의 병합 결과: 바이트와 "그 안 칸 목록의 문단 수나 짝지은 문단 줄 수가 바뀌었는가"(높이 규칙).
type Merged = Result<(Vec<u8>, bool), Why>;

struct Merger<'a> {
    o: &'a [u8],
    b: &'a [u8],
    r: &'a [u8],
    at: UnitAt<'a>,
    layout: LayoutPolicy,
    /// ③ 덧붙은 값 되심기.
    ext: bool,
    /// 본문 폭이 바뀐 구역.
    wide: bool,
}

/// 레코드 하나의 (태그, level, 줄 배치를 가린 몸).
type MaskedRec = (u16, u16, Vec<u8>);

/// 레코드 열을 줄 배치를 가려 읽는다: PARA_LINE_SEG는 빼고 PARA_HEADER 몸 16..18(줄 수)은 0으로 본다.
fn masked(b: &[u8]) -> Option<Vec<MaskedRec>> {
    let recs = parse_recs(b).ok()?;
    let mut out = Vec::with_capacity(recs.len());
    for x in recs.iter().filter(|x| x.tag != TAG_PARA_LINE_SEG) {
        let mut body = b.get(x.body..x.end)?.to_vec();
        if x.tag == TAG_PARA_HEADER {
            if let Some(lc) = body.get_mut(LINE_COUNT) {
                lc.fill(0);
            }
        }
        out.push((x.tag, x.level, body));
    }
    Some(out)
}

/// 마디가 덮는 바이트.
fn span<'b>(buf: &'b [u8], n: &Node) -> Result<&'b [u8], Why> {
    buf.get(n.span()).ok_or(W_TREE)
}

/// 마디의 자기 조각들(각각 레코드 하나 이상).
fn own_items<'b>(buf: &'b [u8], n: &Node) -> Result<Vec<&'b [u8]>, Why> {
    n.own().map(|r| buf.get(r.clone()).ok_or(W_TREE)).collect()
}

/// 문단 자기 조각들의 PARA_TEXT를 차례로 이은 글자들.
fn text_glyphs<'b>(items: &[&'b [u8]]) -> Result<Vec<Glyph<'b>>, Why> {
    let mut out = Vec::new();
    for it in items {
        for x in parse_recs(it).map_err(|_| W_TREE)?.iter().filter(|x| x.tag == TAG_PARA_TEXT) {
            out.extend(glyphs(it.get(x.body..x.end).ok_or(W_TREE)?).ok_or(W_EXT)?);
        }
    }
    Ok(out)
}

/// 탭의 덧붙은 값에서 너비 뒤의 것(채움, 종류, 나머지).
fn past_width(v: &[u8]) -> Option<&[u8]> {
    v.get(TAB_WIDTH..)
}

/// 너비가 빈 오른쪽 탭인가(모듈 주석 "비운 너비").
fn emptied(v: &[u8]) -> bool {
    v.get(..TAB_WIDTH).is_some_and(|w| w.iter().all(|b| *b == 0)) && v.get(TAB_KIND_AT) == Some(&RIGHT_TAB)
}

/// ③에서 R의 8단위 컨트롤 글자마다 저장본에 적을 덧붙은 값(모듈 주석 "새 탭", "비운 너비"). 받을 수 없으면 `None`.
fn refill<'b>(o: &[Glyph<'b>], r: &[Glyph<'b>]) -> Option<Vec<&'b [u8]>> {
    let codes = |v: &[Glyph]| v.iter().map(|g| g.0).collect::<Vec<_>>();
    let (oc, rc) = (codes(o), codes(r));
    let tabs: Vec<_> = o.iter().filter(|g| g.0 == TAB).filter_map(|g| g.1).collect();
    let mut fixed = o.iter().filter(|g| g.0 != TAB && g.1.is_some());
    let mut out = Vec::new();
    for (i, ((code, v), pair)) in r.iter().zip(settled(&oc, &rc)).enumerate() {
        let Some(v) = *v else { continue };
        let blank = v.iter().all(|b| *b == 0);
        let same = |t: &&[u8]| past_width(t) == past_width(v);
        out.push(if *code != TAB {
            fixed.next().filter(|g| g.0 == *code)?.1?
        } else if emptied(v) && tabs.iter().any(same) {
            o.get(i).filter(|_| oc == rc).and_then(|g| g.1).filter(same).unwrap_or(v)
        } else if !blank && tabs.contains(&v) {
            v
        } else {
            pair.and_then(|j| o.get(j)?.1).or(blank.then_some(v))?
        });
    }
    fixed.next().is_none().then_some(out)
}

/// 자기 조각들을 줄 배치를 가려 읽은 것.
fn own_masked(buf: &[u8], n: &Node) -> Result<Vec<MaskedRec>, Why> {
    let mut v = Vec::new();
    for it in own_items(buf, n)? {
        v.extend(masked(it).ok_or(W_TREE)?);
    }
    Ok(v)
}

/// 하위 나무째 줄 배치를 가려 같은가.
fn same_masked(x: &[u8], y: &[u8]) -> bool {
    matches!((masked(x), masked(y)), (Some(a), Some(b)) if a == b)
}

/// 자동 번호 레코드마다 몸의 범위(번호 값이 없는 짧은 몸은 뺀다. 그런 것은 가리지 않는다).
fn numbers(b: &[u8]) -> Option<Vec<Range<usize>>> {
    let recs = parse_recs(b).ok()?;
    let is = |r: Range<usize>| b.get(r).is_some_and(|x| x.starts_with(NUMBER_ID) && x.len() >= NUMBER.end);
    Some(recs.iter().filter(|r| r.tag == TAG_CTRL_HEADER).map(|r| r.body..r.end).filter(|r| is(r.clone())).collect())
}

/// 머리말·꼬리말 마디 R에 원본의 번호 값을 심은 것. O와 B가 줄 배치와 번호 값 말고 다르면 `None`.
///
/// rhwp가 고치는 동안 모형의 번호는 자기 값을 지키므로, R의 번호 레코드가 B의 것과 바이트까지 같으면 같은 번호다. 똑같이 생긴
/// 번호끼리 O의 값이 다르거나, R에 B보다 많으면 어느 것이 원본의 것인지 알 수 없으므로 `None`.
fn plant_numbers(o: &[u8], b: &[u8], r: &[u8]) -> Option<Vec<u8>> {
    let (on, bn) = (numbers(o)?, numbers(b)?);
    let blank = |u: &[u8], at: &[Range<usize>]| -> Option<Vec<u8>> {
        let mut v = u.to_vec();
        for x in at {
            v.get_mut(x.start + NUMBER.start..x.start + NUMBER.end)?.fill(0);
        }
        Some(v)
    };
    if on.len() != bn.len() || !same_masked(&blank(o, &on)?, &blank(b, &bn)?) {
        return None;
    }
    // B의 번호 레코드 몸 → (O의 값, 남은 수).
    let mut known: BTreeMap<&[u8], (&[u8], usize)> = BTreeMap::new();
    for (x, y) in on.iter().zip(&bn) {
        let value = o.get(x.start + NUMBER.start..x.start + NUMBER.end)?;
        let e = known.entry(b.get(y.clone())?).or_insert((value, 0));
        if e.0 != value {
            return None;
        }
        e.1 += 1;
    }
    let mut out = r.to_vec();
    for x in numbers(r)? {
        if let Some((value, left)) = known.get_mut(r.get(x.clone())?) {
            *left = left.checked_sub(1)?;
            out.get_mut(x.start + NUMBER.start..x.start + NUMBER.end)?.copy_from_slice(value);
        }
    }
    Some(out)
}

/// 머리말·꼬리말 마디 O와 B가 줄 배치와 번호 값 말고 같은가. 이때 그 글을 고친 것을 병합이 받는다(잠금 지도가 고치기 전에 묻는다).
pub(super) fn same_but_numbers(o: &[u8], b: &[u8]) -> bool {
    plant_numbers(o, b, b).is_some()
}

/// 두 자기 부분(가린 레코드 열)이 덧붙은 값까지 가려 같은가(③). PARA_TEXT를 못 풀면 거짓.
fn ext_eq(a: Vec<MaskedRec>, b: Vec<MaskedRec>) -> bool {
    let (mut a, mut b) = (a, b);
    mask_ext_payloads(&mut a).is_some() && mask_ext_payloads(&mut b).is_some() && a == b
}

/// 바로 아래 자식의 수·종류·라벨·캡션 표시가 같은가.
fn same_children(x: &Node, y: &Node) -> bool {
    x.children().count() == y.children().count()
        && x.children().zip(y.children()).all(|(p, q)| p.kind == q.kind && p.label == q.label && p.caption == q.caption)
}

/// 문단 마디의 줄 수(첫 자기 레코드인 PARA_HEADER 몸 16..18).
fn lines(buf: &[u8], p: &Node) -> Option<usize> {
    let first = p.own().next()?;
    let unit = buf.get(first.clone())?;
    let rec = *parse_recs(unit).ok()?.first()?;
    if rec.tag != TAG_PARA_HEADER {
        return None;
    }
    let lc = unit.get(rec.body + LINE_COUNT.start..rec.body + LINE_COUNT.end)?;
    Some(usize::from(u16::from_le_bytes([lc[0], lc[1]])))
}

/// 자기 부분을 어디서 가져오나.
enum Side {
    /// O 자기 조각 그대로.
    O,
    /// R 자기 조각(R 틀).
    R,
    /// O 틀에 조각마다 바꾼 바이트(줄 배치 이식, 허용 필드 변화량).
    Patched(Vec<Vec<u8>>),
    /// R 틀에 조각마다 바꾼 바이트(③ 덧붙은 값 되심기).
    RPatched(Vec<Vec<u8>>),
}

/// 허용 필드 하나: 레코드 태그, 몸 안 자리, 변화량을 더하는가(아니면 O 값을 둔다).
struct Field {
    tag: u16,
    at: Range<usize>,
    apply: bool,
}

impl Merger<'_> {
    /// 문단 마디. `lock`은 이 문단의 지도(컨트롤 마디의 모형 순번을 찾는다), `path`는 이 문단까지의 원본 칸 길.
    fn para(&self, o: &Node, b: &Node, r: &Node, lock: Option<&ParaLock>, path: &[CellStep]) -> Merged {
        let (os, bs, rs) = (span(self.o, o)?, span(self.b, b)?, span(self.r, r)?);
        // 규칙 1.
        if rs == bs {
            return Ok((os.to_vec(), false));
        }
        // 규칙 2: 나눈·합친 문단(자식 컨트롤 모양이 바뀜).
        if !same_children(b, r) {
            return if same_masked(os, bs) { Ok((rs.to_vec(), true)) } else { Err(W_SHAPE) };
        }
        // 규칙 5.
        if !same_children(o, b) {
            return Err(W_SHAPE);
        }
        let mut kids = Vec::new();
        let mut grew = false;
        for (t, ((oc, bc), rc)) in o.children().zip(b.children()).zip(r.children()).enumerate() {
            let table = lock.and_then(|l| {
                l.controls
                    .iter()
                    .enumerate()
                    .find_map(|(c, tl)| tl.as_ref().filter(|tl| tl.tree as usize == t).map(|tl| (c, tl)))
            });
            // 비운 누름틀(규칙 10).
            let slot = match table {
                None => slot_bit::hwp(span(self.o, oc)?, span(self.b, bc)?, span(self.r, rc)?, self.r, r, t),
                Some(_) => None,
            };
            let (bytes, g) = match slot {
                Some(bytes) => (bytes, false),
                None => self.ctrl(oc, bc, rc, table, path)?,
            };
            grew |= g;
            kids.push(bytes);
        }
        // 규칙 3(문단): (가) R = B 가림 → O(줄 배치 이식), (나) O = B 가림 → R, (라) 거절.
        let (om, bm, rm) = (own_masked(self.o, o)?, own_masked(self.b, b)?, own_masked(self.r, r)?);
        let side = if rm == bm {
            if own_items(self.r, r)? == own_items(self.b, b)? || self.layout != LayoutPolicy::Graft || om != bm {
                Side::O
            } else {
                self.graft(o, r)?.map_or(Side::O, Side::Patched)
            }
        } else if om == bm {
            Side::R
        } else if self.ext && ext_eq(om.clone(), bm) {
            // 되심은 것이 O와 줄 배치만 다르면 되돌린 문단이다: (가)처럼 O를 쓴다("비운 너비"의 탭만 R ≠ B인 때).
            let v = self.reinject(o, r)?;
            let back = v.iter().map(|it| masked(it)).collect::<Option<Vec<_>>>().ok_or(W_TREE)?.concat() == om;
            if back { Side::O } else { Side::RPatched(v) }
        } else {
            return Err(W_OWN);
        };
        Ok((self.assemble(o, r, side, kids, false)?, grew))
    }

    /// ③ R 자기 조각마다 PARA_TEXT의 덧붙은 값을 `refill`이 고른 것으로 바꾼 것.
    fn reinject(&self, o: &Node, r: &Node) -> Result<Vec<Vec<u8>>, Why> {
        let (oi, ri) = (own_items(self.o, o)?, own_items(self.r, r)?);
        let mut want = refill(&text_glyphs(&oi)?, &text_glyphs(&ri)?).ok_or(W_EXT)?.into_iter();
        let mut out = Vec::new();
        for it in ri {
            let mut v = it.to_vec();
            for x in parse_recs(it).map_err(|_| W_TREE)?.iter().filter(|x| x.tag == TAG_PARA_TEXT) {
                for (_, rg) in ext_payloads(it.get(x.body..x.end).ok_or(W_TREE)?).ok_or(W_EXT)? {
                    let w = want.next().filter(|w| w.len() == rg.len()).ok_or(W_EXT)?;
                    v.get_mut(x.body + rg.start..x.body + rg.end).ok_or(W_EXT)?.copy_from_slice(w);
                }
            }
            out.push(v);
        }
        Ok(out)
    }

    /// O 자기 조각마다 R 줄 배치를 이식한 것. 조각 수·레코드 배치가 다르면 `None`(O를 둔다).
    fn graft(&self, o: &Node, r: &Node) -> Result<Option<Vec<Vec<u8>>>, Why> {
        let (oi, ri) = (own_items(self.o, o)?, own_items(self.r, r)?);
        if oi.len() != ri.len() {
            return Ok(None);
        }
        Ok(oi.iter().zip(&ri).map(|(x, y)| graft_layout(x, y)).collect())
    }

    /// 짝지은 표가 아닌 컨트롤(규칙 7). R ≠ B일 때만 부른다.
    fn plain_ctrl(&self, o: &Node, b: &Node, r: &Node) -> Merged {
        let known = PLAIN_CTRLS.contains(&o.label.as_str()) && o.label == b.label && b.label == r.label;
        let (os, bs, rs) = (span(self.o, o)?, span(self.b, b)?, span(self.r, r)?);
        let planted = if known && o.label == "secd" { page_def::hwp_plant_node(os, bs, rs) } else { None };
        if let Some(p) = planted {
            Ok((p, false))
        } else if self.wide && known && o.label == "fn  " && same_masked(bs, rs) {
            Ok((os.to_vec(), false))
        } else if known && NUMBERED_CTRLS.contains(&o.label.as_str()) {
            Ok((self.keep(o, b, r, &plant_numbers(os, bs, rs).ok_or(W_MAP)?, r.span().start)?, false))
        } else if known && same_masked(os, bs) {
            Ok((self.keep(o, b, r, rs, r.span().start)?, false))
        } else {
            Err(W_MAP)
        }
    }

    /// 규칙 8. `new`는 R을 대신해 쓸 바이트(번호 값을 심은 것)이고 R의 `base`부터의 자리다.
    fn keep(&self, o: &Node, b: &Node, r: &Node, new: &[u8], base: usize) -> Result<Vec<u8>, Why> {
        let cut = |x: &Range<usize>| new.get(x.start.checked_sub(base)?..x.end.checked_sub(base)?).map(<[u8]>::to_vec);
        if span(self.r, r)? == span(self.b, b)? {
            return Ok(span(self.o, o)?.to_vec());
        }
        let list = r.kind == Kind::List;
        if !same_children(o, b) || (!list && !same_children(b, r)) {
            return cut(&r.span()).ok_or(W_TREE);
        }
        let (oc, bc, rc): (Vec<&Node>, Vec<&Node>, Vec<&Node>) = (o.children().collect(), b.children().collect(), r.children().collect());
        let same = |i: usize, j: usize| matches!((span(self.b, bc[i]), span(self.r, rc[j])), (Ok(x), Ok(y)) if x == y);
        let mut kids = Vec::with_capacity(rc.len());
        for (j, i) in pair_paras(bc.len(), rc.len(), same).into_iter().enumerate() {
            kids.push(match i {
                Some(i) => self.keep(oc[i], bc[i], rc[j], new, base)?,
                None => cut(&rc[j].span()).ok_or(W_TREE)?,
            });
        }
        let side = if own_items(self.r, r)? == own_items(self.b, b)? {
            Side::O
        } else {
            Side::RPatched(r.own().map(cut).collect::<Option<_>>().ok_or(W_TREE)?)
        };
        self.assemble(o, r, side, kids, list)
    }

    /// 컨트롤 마디. `table`은 짝지은 표나 그리기 개체(모형 컨트롤 순번, 지도). 짝이 없으면 규칙 1과 7만 받는다.
    fn ctrl(
        &self,
        o: &Node,
        b: &Node,
        r: &Node,
        table: Option<(usize, &TableLock)>,
        path: &[CellStep],
    ) -> Merged {
        let (os, bs, rs) = (span(self.o, o)?, span(self.b, b)?, span(self.r, r)?);
        if rs == bs {
            return Ok((os.to_vec(), false));
        }
        let Some((c, tl)) = table else { return self.plain_ctrl(o, b, r) };
        if !same_children(o, b) || !same_children(b, r) {
            return Err(W_SHAPE);
        }
        // 목록마다 먼저 문단들을 병합하고(표 높이 규칙에 쓸 변화를 모은다), 그 뒤 목록 머리를 짓는다.
        enum ListOut<'l> {
            Whole(Vec<u8>),
            Cell { node: (&'l Node, &'l Node, &'l Node), kids: Vec<Vec<u8>> },
        }
        let mut lists = Vec::new();
        let mut grew = false;
        for (li, ((ol, bl), rl)) in o.children().zip(b.children()).zip(r.children()).enumerate() {
            let (ols, bls, rls) = (span(self.o, ol)?, span(self.b, bl)?, span(self.r, rl)?);
            if rls == bls {
                lists.push(ListOut::Whole(ols.to_vec()));
                continue;
            }
            if ol.caption {
                return Err(W_CAPTION);
            }
            let (k, cl) = tl.cells.iter().enumerate().find(|(_, cl)| cl.tree as usize == li).ok_or(W_MAP)?;
            let key = ListKey {
                section: self.at.section,
                para: self.at.para,
                outer: path.to_vec(),
                control: u32::try_from(c).map_err(|_| W_MAP)?,
                cell: u32::try_from(k).map_err(|_| W_MAP)?,
            };
            let (kids, g) = self.list_paras(ol, bl, rl, &key, cl)?;
            grew |= g;
            lists.push(ListOut::Cell { node: (ol, bl, rl), kids });
        }
        let drawing = o.is_drawing();
        let mut kids = Vec::with_capacity(lists.len());
        for l in lists {
            match l {
                ListOut::Whole(v) => kids.push(v),
                ListOut::Cell { node: (ol, bl, rl), kids: paras } => {
                    let side = if drawing {
                        self.frame_side(ol, bl, rl, &[Field { tag: TAG_LIST_HEADER, at: LIST_COUNT, apply: true }])?
                    } else {
                        let fields = [
                            Field { tag: TAG_LIST_HEADER, at: LIST_COUNT, apply: true },
                            Field { tag: TAG_LIST_HEADER, at: HEIGHT, apply: grew },
                        ];
                        self.own_side(ol, bl, rl, &fields)?
                    };
                    kids.push(self.assemble(ol, rl, side, paras, true)?);
                }
            }
        }
        if drawing {
            let side = self.frame_side(o, b, r, &[])?;
            return Ok((self.assemble(o, r, side, kids, false)?, false));
        }
        let fields = [Field { tag: TAG_CTRL_HEADER, at: HEIGHT, apply: grew }];
        let side = self.own_side(o, b, r, &fields)?;
        Ok((self.assemble(o, r, side, kids, false)?, grew))
    }

    /// 칸 목록의 문단들(규칙 4). 돌려주는 것은 R 차례의 문단 바이트들과 높이 규칙의 변화.
    fn list_paras(
        &self,
        o: &Node,
        b: &Node,
        r: &Node,
        key: &ListKey,
        cell: &CellLock,
    ) -> Result<(Vec<Vec<u8>>, bool), Why> {
        let (oc, bc, rc): (Vec<&Node>, Vec<&Node>, Vec<&Node>) =
            (o.children().collect(), b.children().collect(), r.children().collect());
        if oc.len() != bc.len() {
            return Err(W_MAP);
        }
        let n0 = u32::try_from(bc.len()).map_err(|_| W_MAP)?;
        let n1 = u32::try_from(rc.len()).map_err(|_| W_MAP)?;
        let map = self.at.journal.list_map(key, n0, n1).ok_or(W_MAP)?;
        let mut grew = bc.len() != rc.len();
        let mut used = vec![false; bc.len()];
        let mut out = Vec::with_capacity(rc.len());
        for (i, m) in map.iter().enumerate() {
            let rp = rc.get(i).ok_or(W_MAP)?;
            match m {
                Some(oi) => {
                    let oi = *oi as usize;
                    let (op, bp) = (oc.get(oi).ok_or(W_MAP)?, bc.get(oi).ok_or(W_MAP)?);
                    *used.get_mut(oi).ok_or(W_MAP)? = true;
                    let mut p = key.outer.clone();
                    p.push(CellStep { control: key.control, cell: key.cell, para: oi as u32 });
                    let (bytes, g) = self.para(op, bp, rp, cell.paras.get(oi), &p)?;
                    let unlined = self.at.journal.unlined(self.at.section, self.at.para, &p);
                    grew |= g || lines(self.b, bp) != unlined.or_else(|| lines(self.r, rp));
                    out.push(bytes);
                }
                None => {
                    grew = true;
                    out.push(span(self.r, rp)?.to_vec());
                }
            }
        }
        // 지도에 없는 원본 문단(합치기·지우기로 사라짐)은 O = B 하위 나무째여야 한다.
        for (oi, u) in used.iter().enumerate() {
            if !u && !same_masked(span(self.o, oc[oi])?, span(self.b, bc[oi])?) {
                return Err(W_SPLIT);
            }
        }
        Ok((out, grew))
    }

    /// 그리기 개체나 그 글상자 목록 머리의 자기 부분(규칙 9): O에 허용 필드의 변화량만 더한 것. 다른 바이트가 R ≠ B면 거절.
    fn frame_side(&self, o: &Node, b: &Node, r: &Node, fields: &[Field]) -> Result<Side, Why> {
        let (oi, bi, ri) = (own_items(self.o, o)?, own_items(self.b, b)?, own_items(self.r, r)?);
        if ri == bi {
            return Ok(Side::O);
        }
        patch(&oi, &bi, &ri, fields).map(Side::Patched).ok_or(W_OWN)
    }

    /// 문단 아닌 마디의 자기 부분(규칙 3 가·다·나·라).
    fn own_side(&self, o: &Node, b: &Node, r: &Node, fields: &[Field]) -> Result<Side, Why> {
        let (oi, bi, ri) = (own_items(self.o, o)?, own_items(self.b, b)?, own_items(self.r, r)?);
        if ri == bi {
            return Ok(Side::O);
        }
        if let Some(p) = patch(&oi, &bi, &ri, fields) {
            return Ok(Side::Patched(p));
        }
        if own_masked(self.o, o)? == own_masked(self.b, b)? {
            return Ok(Side::R);
        }
        let bare = without_empty_note(&bi, &ri).ok_or(W_OWN)?;
        let ri: Vec<&[u8]> = bare.iter().map(Vec::as_slice).collect();
        patch(&oi, &bi, &ri, fields).map(Side::Patched).ok_or(W_OWN)
    }

    /// 규칙 6: 자기 부분을 R에서 가져오면 R 틀, 아니면 O 틀에 자식 결과를 끼운다.
    /// 목록(`list`)은 자기 조각(머리) 뒤에 자식(문단)을 모두 잇는다(R 문단 수가 O와 다를 수 있다).
    fn assemble(&self, o: &Node, r: &Node, side: Side, kids: Vec<Vec<u8>>, list: bool) -> Result<Vec<u8>, Why> {
        let (tmpl, buf) = match side {
            Side::R | Side::RPatched(_) => (r, self.r),
            _ => (o, self.o),
        };
        let patched = match side {
            Side::Patched(p) | Side::RPatched(p) => Some(p),
            _ => None,
        };
        let mut out = Vec::new();
        let mut own_i = 0usize;
        let mut kid = kids.into_iter();
        for item in &tmpl.items {
            match item {
                Item::Own(rg) => {
                    match &patched {
                        Some(p) => out.extend_from_slice(p.get(own_i).ok_or(W_TREE)?),
                        None => out.extend_from_slice(buf.get(rg.clone()).ok_or(W_TREE)?),
                    }
                    own_i += 1;
                }
                Item::Child(_) if !list => out.extend(kid.next().ok_or(W_SHAPE)?),
                Item::Child(_) => {}
            }
        }
        if list {
            for k in kid {
                out.extend(k);
            }
        } else if kid.next().is_some() {
            return Err(W_SHAPE);
        }
        Ok(out)
    }
}

/// 설명문이 없는 표 머리 레코드의 몸 길이(개체 공통 속성에서 설명문 앞까지).
const TABLE_HEAD: usize = 44;

/// "빈 설명" 규칙(모듈 주석): `r`의 표 머리에서 `b`보다 늘어난 끝 두 바이트(길이 0)를 뗀 조각들. 그런 머리가 없으면 `None`.
fn without_empty_note(b: &[&[u8]], r: &[&[u8]]) -> Option<Vec<Vec<u8>>> {
    let at = b.iter().zip(r).position(|(b, r)| {
        let one = |x: &[u8]| parse_recs(x).ok().filter(|v| v.len() == 1).and_then(|v| v.first().copied());
        let (Some(rb), Some(rr)) = (one(b), one(r)) else { return false };
        rb.tag == TAG_CTRL_HEADER
            && rr.tag == TAG_CTRL_HEADER
            && rb.end - rb.body == TABLE_HEAD
            && b.get(rb.body..rb.body + 4) == Some(b" lbt")
            && r.get(rr.body + TABLE_HEAD..rr.end) == Some(&[0, 0])
    })?;
    // 머리(태그, 층, 크기)는 B의 것과 같아진다.
    let mut out: Vec<Vec<u8>> = r.iter().map(|x| x.to_vec()).collect();
    let one = out.get_mut(at)?;
    let size = u32::from_le_bytes(one.get(..4)?.try_into().ok()?);
    one.get_mut(..4)?.copy_from_slice(&((size & 0x000f_ffff) | ((TABLE_HEAD as u32) << 20)).to_le_bytes());
    one.truncate(4 + TABLE_HEAD);
    Some(out)
}

/// 문단 아닌 마디의 자기 조각들에 허용 필드 변화량을 더한 것(규칙 3다). 조각·레코드 배치가 다르거나, R − B의 다른
/// 바이트가 허용 필드 밖에 있거나, 값이 넘치면 `None`. 필드의 `apply`가 거짓이면 그 필드는 O 값을 둔다.
fn patch(o: &[&[u8]], b: &[&[u8]], r: &[&[u8]], fields: &[Field]) -> Option<Vec<Vec<u8>>> {
    if o.len() != b.len() || b.len() != r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(o.len());
    for ((x, y), z) in o.iter().zip(b).zip(r) {
        let (rx, ry, rz) = (parse_recs(x).ok()?, parse_recs(y).ok()?, parse_recs(z).ok()?);
        if rx.len() != ry.len() || ry.len() != rz.len() {
            return None;
        }
        let mut v = x.to_vec();
        for ((a, c), d) in rx.iter().zip(&ry).zip(&rz) {
            if a.tag != c.tag || c.tag != d.tag || a.level != c.level || c.level != d.level {
                return None;
            }
            let (cb, db) = (y.get(c.body..c.end)?, z.get(d.body..d.end)?);
            // 머리(크기 포함)가 같아야 한다.
            if y.get(c.start..c.body)? != z.get(d.start..d.body)? || cb.len() != db.len() {
                return None;
            }
            let mine: Vec<&Field> = fields.iter().filter(|f| f.tag == c.tag).collect();
            let allowed = |i: usize| mine.iter().any(|f| f.at.contains(&i));
            if cb.iter().zip(db).enumerate().any(|(i, (p, q))| p != q && !allowed(i)) {
                return None;
            }
            for f in mine.iter().filter(|f| f.apply) {
                let (vb, vr) = (cb.get(f.at.clone())?, db.get(f.at.clone())?);
                if vb == vr {
                    continue;
                }
                let at = a.body + f.at.start..a.body + f.at.end;
                if at.end > a.end {
                    return None;
                }
                let vo = v.get(at.clone())?;
                let n = add_delta(vo, vb, vr)?;
                v.get_mut(at)?.copy_from_slice(&n);
            }
        }
        out.push(v);
    }
    Some(out)
}

/// 작은 끝 정수(2·4바이트) `o + (r − b)`. 넘치면 `None`.
fn add_delta(o: &[u8], b: &[u8], r: &[u8]) -> Option<Vec<u8>> {
    let val = |s: &[u8]| -> Option<i64> {
        Some(match s.len() {
            2 => i64::from(u16::from_le_bytes([s[0], s[1]])),
            4 => i64::from(u32::from_le_bytes([s[0], s[1], s[2], s[3]])),
            _ => return None,
        })
    };
    let n = val(o)? + val(r)? - val(b)?;
    match o.len() {
        2 => Some(u16::try_from(n).ok()?.to_le_bytes().to_vec()),
        _ => Some(u32::try_from(n).ok()?.to_le_bytes().to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 글: `[`와 `]`는 필드의 시작(코드 3)과 끝(4), `*`는 표(11), 숫자는 그 값이 든 탭, 나머지는 보통 글자. `kept`면 받은 파일의 것처럼
    /// 컨트롤의 예비 값이 7이고, 아니면 rhwp가 적은 것처럼 0이다. `R`, `Q`, `S`는 받은 오른쪽 탭(R과 Q는 너비만, S는 채움도 다르다),
    /// `r`와 `s`는 그 너비가 빈 것이다.
    fn of(text: &str, kept: bool) -> Vec<Glyph<'static>> {
        const V: [&[u8]; 10] = [&[0], &[1], &[2], &[3], &[4], &[5], &[6], &[7], &[8], &[9]];
        let ctrl = V[if kept { 7 } else { 0 }];
        text.chars()
            .map(|c| match c {
                '[' => (3, Some(ctrl)),
                ']' => (4, Some(ctrl)),
                '*' => (11, Some(ctrl)),
                '0'..='9' => (TAB, Some(V[c as usize - '0' as usize])),
                c => RIGHTS.iter().find(|t| t.0 == c).map_or((c as u16, None), |t| (TAB, Some(t.1))),
            })
            .collect()
    }

    const RIGHTS: [(char, &[u8]); 5] =
        [('R', &[1, 0, 0, 0, 3, 2]), ('Q', &[2, 0, 0, 0, 3, 2]), ('S', &[1, 0, 0, 0, 4, 2]), ('r', &[0, 0, 0, 0, 3, 2]), ('s', &[0, 0, 0, 0, 4, 2])];

    /// 저장본의 덧붙은 값들. 글자 하나가 값 하나다.
    fn run(o: &str, r: &str) -> Option<String> {
        let name = |b: &&[u8]| RIGHTS.iter().find(|t| t.1 == *b).map_or(char::from(b'0' + b[0]), |t| t.0);
        refill(&of(o, true), &of(r, false)).map(|v| v.iter().map(name).collect())
    }

    #[test]
    fn tabs_come_and_go_and_received_values_stay() {
        assert_eq!(run("a[b]c", "a[xb]c").as_deref(), Some("77"), "글만 고침");
        // 새 탭: 앞, 안, 뒤, 이미 있던 탭의 앞과 뒤.
        for (r, want) in [("0a[b]c", "077"), ("a[b0]c", "707"), ("a[b]c0", "770")] {
            assert_eq!(run("a[b]c", r).as_deref(), Some(want), "{r}");
        }
        assert_eq!(run("a[b5c]d", "a0[b5c]d").as_deref(), Some("0757"));
        assert_eq!(run("a[b5c]d", "a[b05c]d").as_deref(), Some("7057"));
        assert_eq!(run("a[b5c]d", "a[b50c]d").as_deref(), Some("7507"));
        // 받은 탭을 지움.
        assert_eq!(run("a[b5c]d", "a[bc]d").as_deref(), Some("77"));
        assert_eq!(run("a[55]d", "a[5]d").as_deref(), Some("757"));
        // 앞뒤 글로는 어느 것인지 모르는 탭은 rhwp가 들고 온 값을 따른다.
        assert_eq!(run("a[56]d", "a[6]d").as_deref(), Some("767"));
        assert_eq!(run("a[56]d", "a[506]d").as_deref(), Some("75067"));
        // 여러 곳을 고쳐 가운데로 몰린 탭도 그렇다.
        assert_eq!(run("a5b6c[d]", "xa5b6c[d]y").as_deref(), Some("5677"));
        // rhwp가 값을 잃었으면 앞뒤 글로 짝이 정해질 때 받은 값을 되심는다.
        assert_eq!(run("a5b[c]", "a0bx[c]").as_deref(), Some("577"));
        assert_eq!(run("a5b[c]", "a9bx[c]").as_deref(), Some("577"));
    }

    #[test]
    fn an_emptied_right_tab_is_the_received_one() {
        for (o, r, want, why) in [
            ("aRb[c]", "aRbx[c]", "R77", "너비가 남아 있으면 그대로"),
            ("aRb[c]", "arbx[c]", "r77", "글이 바뀌었으면 비워 둔다"),
            ("aRb[c]", "xarb[c]y", "r77", "앞뒤를 하나씩"),
            ("aR[c]", "a0r[c]", "0r77", "바로 앞에 새 탭"),
            ("aR[c]", "ar0[c]", "r077", "바로 뒤에 새 탭"),
            ("aRQ[c]", "ar[cx]", "r77", "나란한 둘 가운데 하나를 지움"),
            ("aRQb[c]", "arrb[c]", "RQ77", "되돌린 문단은 제자리의 값"),
            ("aRSb[c]", "arsb[c]", "RS77", "되돌린 문단은 제자리의 값(채움이 다른 둘)"),
            ("aRSb[c]", "as0b[c]", "sS77", "앞 탭을 지우고 뒤에 새 탭: 글은 같아도 앞의 것은 제자리의 탭이 아니다"),
        ] {
            assert_eq!(run(o, r).as_deref(), Some(want), "{why}");
        }
        // 채움이 받은 것과 다르면 받은 탭이 아니다.
        for (o, r) in [("aRb[c]", "xasb[c]y"), ("a[c]", "ar[c]"), ("a5b[c]", "xarb[c]y")] {
            assert_eq!(run(o, r), None, "{o} → {r}");
        }
    }

    #[test]
    fn nothing_but_tabs_may_come_or_go() {
        for (o, r, why) in [
            ("a[b]c", "a[bc", "필드의 끝이 없어짐"),
            ("a[b]c", "a[b]]c", "필드의 끝이 늘어남"),
            ("a[b]c", "a]b[c", "차례가 바뀜"),
            ("a[b*]c", "a[*b", "표 뒤의 끝이 없어짐"),
            ("a[b*]c", "a[b]*c", "표가 필드 밖으로"),
            ("a[b]c", "a[b*]c", "표가 늘어남"),
            ("a[b]c", "a[b*0c", "끝이 표로 바뀌고 새 탭"),
            ("a[b0]c", "a[b*]c", "탭이 표로 바뀜"),
            ("a[b]c", "a[b3]c", "받은 파일에 없던 값의 새 탭"),
        ] {
            assert_eq!(run(o, r), None, "{why}");
        }
    }

    fn rec(tag: u16, body: &[u8]) -> Vec<u8> {
        let head = u32::from(tag) | (1 << 10) | ((body.len() as u32) << 20);
        [&head.to_le_bytes()[..], body].concat()
    }

    /// 표 머리: 설명문 앞 44바이트(높이 `high`) 뒤에 `tail`.
    fn head(id: &[u8; 4], high: u32, tail: &[u8]) -> Vec<u8> {
        let mut b = [&id[..], &[7; 40][..], tail].concat();
        b[HEIGHT].copy_from_slice(&high.to_le_bytes());
        rec(TAG_CTRL_HEADER, &b)
    }

    /// 길이 0인 설명문만 뗀다. 뗀 것은 B와 같은 꼴이라 높이 규칙이 그대로 듣는다.
    #[test]
    fn only_an_empty_note_is_dropped() {
        let table = rec(77, &[1, 2, 3]);
        let cut = |b: &[u8], r: &[u8]| without_empty_note(&[b, &table], &[r, &table]);
        let b = head(b" lbt", 100, &[]);
        assert_eq!(cut(&b, &head(b" lbt", 250, &[0, 0])), Some(vec![head(b" lbt", 250, &[]), table.clone()]));
        for (what, b, r) in [
            ("설명문이 있음", &b, head(b" lbt", 250, &[1, 0, 65, 0])),
            ("길이가 0이 아님", &b, head(b" lbt", 250, &[1, 0])),
            ("더 늘어남", &b, head(b" lbt", 250, &[0, 0, 0, 0])),
            ("늘지 않음", &b, head(b" lbt", 250, &[])),
            ("표가 아님", &head(b" osg", 100, &[]), head(b" osg", 250, &[0, 0])),
            ("받은 머리가 짧음", &rec(TAG_CTRL_HEADER, b" lbt"), rec(TAG_CTRL_HEADER, b" lbt\0\0")),
            ("받은 머리에 이미 있음", &head(b" lbt", 100, &[0, 0]), head(b" lbt", 250, &[0, 0])),
        ] {
            assert_eq!(cut(b, &r), None, "{what}");
        }
        // 높이 말고 다른 바이트가 바뀌었으면 떼어도 허용 필드 밖이라 거절이다.
        let mut r = head(b" lbt", 250, &[0, 0]);
        r[4 + 30] = 9;
        let r = without_empty_note(&[&b], &[&r]).expect("빈 설명문");
        let fields = [Field { tag: TAG_CTRL_HEADER, at: HEIGHT, apply: true }];
        assert_eq!(patch(&[&b], &[&b], &[&r[0]], &fields), None);
    }
}
