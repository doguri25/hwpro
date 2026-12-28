//! hwpx 단위 안 세 갈래 병합(M3a T7).
//!
//! O 단위·R0' 단위(기준 `InnerUnit.r0`, O 꼴로 고친 것)·R1 단위(O 꼴로 고친 것)의 세 나무(`tree::hwpx_tree`)를
//! 마디마다 맞대어 고친 칸 문단만 R1 것으로 하고, 나머지는 O 원문 그대로 둔다(계획 "병합 마디 규칙"):
//! 1. R 하위 나무 = R0' 하위 나무(정규화 토큰열과 줄 배치 요소 글자가 모두 같음) → O 그대로.
//! 2. 문단 마디이고 O = R0'(하위 나무째, 줄 배치 가림)인데 R의 자식 모양이 R0'와 다르면 → R 통째. 다만 다른 것이 규칙 6의 컨트롤
//!    안(칸에 달린 각주의 문단 수)뿐이면 아래 규칙으로 내려가 그 문단의 자기 부분은 원본대로 둔다.
//! 3. 자기 부분(자식 자리는 표지로 바꾼 글): (가) R = R0'면 O 것(줄 배치만 다르면 O = R0'이고 요소 수가 같을 때
//!    R 줄 배치 이식), (다) 표 마디에서 다른 것이 허용 필드(`sz@height`, `cellSz@height`)뿐이면 O에 높이 규칙대로
//!    변화량을 더함, (나) O = R0'면 R 것, (라) 그 밖은 거절. 문단 아닌 마디는 (다)를 (나)보다 먼저 본다
//!    (rhwp가 줄 수가 그대로인데도 표 높이를 다시 재므로, 그것을 R 것으로 가져오지 않게).
//! 4. 목록 마디: 편집 지도의 칸 목록 지도로 R 문단 ↔ 원본 문단을 짓는다. 지도에 없는 원본 문단은 O = R0'여야 한다.
//!    캡션 목록은 1을 따라야 한다.
//! 5. 그 밖 마디: O·R0'·R 자식 수·종류·라벨이 같아야 하고 차례로 재귀. 짝 없는 컨트롤(표 아닌 개체, 짝 없는 표)은
//!    1과 6만 받는다.
//! 6. 짝지은 표나 그리기 개체가 아닌 컨트롤(두 번째 바퀴 N3): 정해 둔 종류(`secPr`, 안에 `PLAIN_CTRLS`만 든 `ctrl`: 단 정의, 머리말,
//!    꼬리말, 각주, 쪽 번호 위치, 감추기, 새 번호)이고 O = R0' 하위 나무째(정규화 토큰열, 줄 배치 가림)일 때만 R 하위
//!    나무째 받는다. 그 밖(그림, 짝 없는 표와 도형, 필드, 미주 등)은 거절. 구역 정의는 그보다 먼저 용지 값만 심기를 본다
//!    (`page_def`. O ≠ R0'여도 된다). 본문 폭이 바뀐 구역에서 줄 배치만 다른 각주는 O를 둔다(줄 배치는 단위를 다 짠 뒤
//!    `page_def`가 R1에 맞춘다).
//! 7. 규칙 6이 받은 하위 나무 안에서도(머리말 안의 표, 문단이 여럿인 각주) R이 R0'와 같은 마디(규칙 1의 견줌)는 O 원문을 둔다.
//!    자기 부분도 그렇다. 이미 O = R0'이므로 어느 쪽을 골라도 글은 같고, rhwp가 다시 매긴 문단 `id`와 줄 배치가 원본대로 남는다.
//!    문단 수가 달라진 목록은 앞과 뒤에서 같은 문단끼리만 짝짓는다(`tree::pair_paras`). 편집 지도에는 이 안이 없다.
//! 8. 그림 같은 개체 때문에만 O ≠ R0'인 머리말·꼬리말(rhwp는 `hp:pic`의 자식 차례를 바꿔 쓴다): 개체(`holed`가 도려내는 것)를 빈
//!    표지로 바꾼 셋에 규칙 6·7을 쓰고, 표지마다 O의 개체 원문을 차례대로 도로 넣는다. 개체의 수가 셋 다 같고 R의 것이 저마다
//!    R0'의 같은 차례 것과 같을 때(규칙 1의 견줌)만이다. 머리말 안의 개체를 고치거나 지우거나 차례를 바꾸는 명령이 없어 늘 그렇다.
//! 9. 짝지은 그리기 개체(글상자): 목록과 문단은 4를 따르되, 개체와 글상자 목록 머리의 자기 부분은 R = R0'(정규화 토큰열)여야 하고
//!    O 원문을 둔다. O = R0'라도 R 것을 받지 않으므로 글을 고쳐도 도형은 원본 글 그대로다. 높이 규칙은 도형 밖으로 넘기지 않는다.
//! 10. 미주의 글만(`keep_endnote`): 미주 하나만 든 `ctrl`이고, 그 안의 컨트롤(번호 필드, 수식, 그림, 표)을 모두 빈 표지로 바꾸면 O = R0'인
//!     것. 컨트롤의 수가 셋 다 같고 R의 것이 저마다 R0'의 같은 차례 것과 같아야 하며 자리마다 O 원문을 도로 넣는다. 미주와 그 글
//!     목록의 자기 부분(번호, 꾸미는 글자, 맞춤)도 R = R0'여야 하고 O 원문을 둔다. 문단은 앞과 뒤에서 글이 같은 것끼리 짝지어 O 원문을
//!     두고(자리만 밀린 줄 배치는 이식), 나머지만 R 것이다. 그 문단의 모양 번호는 그 미주에 이미 있던 것이어야 한다. rhwp는 한/글이 쓴
//!     수식을 늘 다르게 다시 써서, 수식이 든 문단은 이 규칙으로만 미주를 받는다.
//!
//! 높이 규칙: 표 안(모든 깊이)의 칸 목록 가운데 하나라도 문단 수가 바뀌었거나 짝지은 문단의 줄 수(`lineseg` 요소 수)가
//! 바뀌었을 때만 O + (R1 − R0'). 줄 배치 요소가 없는 문단(rhwp가 만든 문서 등)은 줄 수를 알 수 없으므로 자기 부분이
//! 달라졌으면 바뀐 것으로 본다(R1이 잰 변화량을 따른다).
//!
//! 바깥 바이트를 읽으므로 패닉하지 않는다(못 풀면 `InnerConflict{why: "나무"}`).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::hwpx::{attr_spans, local, norm_tokens, scan_tags, tok_eq, TagKind, Tok};
use super::locks::{CellLock, InnerUnit, ParaLock, TableLock, UnitAt};
use super::page_def;
use super::slot_bit;
use super::tree::{hwpx_tree, pair_paras, same_shape, Item, Kind, Node};
use super::{LayoutPolicy, PreserveError, PreserveOptions};
use crate::engine::journal::ListKey;
use crate::protocol::CellStep;

/// O 단위·기준의 Inner·R1 단위(`Fixer::fix`로 O 꼴로 고친 것) → 병합한 단위 XML(O 꼴). 마디 규칙을 못 따르면
/// `InnerConflict`. `wide`: 이 구역의 본문 폭이 바뀌었다(`page_def`).
pub(crate) fn merge_unit(
    o: &str,
    inner: &InnerUnit,
    r1: &str,
    at: UnitAt<'_>,
    opt: &PreserveOptions,
    wide: bool,
) -> Result<String, PreserveError> {
    let tree = PreserveError::InnerConflict { section: at.section, why: "나무" };
    let b = std::str::from_utf8(&inner.r0).map_err(|_| tree.clone())?;
    let (Some(to), Some(tb), Some(tr)) = (hwpx_tree(o), hwpx_tree(b), hwpx_tree(r1)) else {
        return Err(tree);
    };
    let m = Merger { o, b, r: r1, at, opt, wide };
    Ok(m.para(&to, &tb, &tr, Some(&inner.root), &[])?.text)
}

/// 규칙 6이 하위 나무째 받는 `ctrl`의 바로 아래 요소(지역 이름).
const PLAIN_CTRLS: [&str; 7] = ["colPr", "header", "footer", "footNote", "pageNum", "pageHiding", "newNum"];

/// O·R0'·R 세 마디의 자기 부분 토큰열.
type Three = (Vec<Tok>, Vec<Tok>, Vec<Tok>);

/// 마디 하나를 병합한 결과.
struct Out {
    text: String,
    /// 이 마디 안(모든 깊이)의 칸 목록이 문단 수나 짝지은 문단의 줄 수가 바뀌었는가(높이 규칙).
    grew: bool,
}

/// 자기 부분을 어디서 가져오는가.
enum Side {
    O,
    /// O 자기 부분에 R 줄 배치 요소를 차례로 이식.
    Graft(Vec<String>),
    R,
    /// O 자기 부분의 (요소 지역 이름, 그 요소의 몇째 나타남, `height` 변화량).
    Patch(Vec<(String, usize, i64)>),
}

struct Merger<'a> {
    o: &'a str,
    b: &'a str,
    r: &'a str,
    at: UnitAt<'a>,
    opt: &'a PreserveOptions,
    /// 본문 폭이 바뀐 구역.
    wide: bool,
}

impl Merger<'_> {
    fn no(&self, why: &'static str) -> PreserveError {
        PreserveError::InnerConflict { section: self.at.section, why }
    }

    fn span<'x>(&self, n: &Node, x: &'x str) -> Result<&'x str, PreserveError> {
        x.get(n.span()).ok_or_else(|| self.no("나무"))
    }

    /// 문단 마디. `lock`은 이 문단의 원본 지도(짝지은 표의 나무 순번을 찾는다), `outer`는 이 문단까지의 원본 칸 길.
    fn para(
        &self,
        o: &Node,
        b: &Node,
        r: &Node,
        lock: Option<&ParaLock>,
        outer: &[CellStep],
    ) -> Result<Out, PreserveError> {
        // 규칙 1.
        if full_eq(b, self.b, r, self.r) {
            return Ok(Out { text: self.span(o, self.o)?.to_string(), grew: false });
        }
        // 규칙 2: 나눈·합친(자식 모양이 바뀐) 문단은 O = R0'일 때만 R 통째.
        let inside = || {
            check_children(o, b, r) && b.children().zip(r.children()).all(|(x, y)| same_shape(x, y) || is_plain(y, self.r))
        };
        if !same_shape(b, r) && !inside() && full_eq(o, self.o, b, self.b) {
            return Ok(Out { text: self.span(r, self.r)?.to_string(), grew: true });
        }
        let side = self.own_side(o, b, r)?;
        check_children(o, b, r).then_some(()).ok_or_else(|| self.no("자식 모양"))?;
        let mut kids = Vec::new();
        let mut grew = false;
        for (t, ((oc, bc), rc)) in o.children().zip(b.children()).zip(r.children()).enumerate() {
            let table = lock.and_then(|l| {
                l.controls.iter().enumerate().find_map(|(c, tl)| {
                    tl.as_ref().filter(|tl| tl.tree as usize == t).map(|tl| (c as u32, tl))
                })
            });
            let out = match table {
                Some((c, tl)) => self.ctrl(oc, bc, rc, c, tl, outer)?,
                // 짝 없는 컨트롤은 규칙 1과 6만 받는다.
                None if full_eq(bc, self.b, rc, self.r) => {
                    Out { text: self.span(oc, self.o)?.to_string(), grew: false }
                }
                None => {
                    // 비우거나 채운 누름틀(`slot_bit`)이거나 규칙 6·8.
                    let slot = slot_bit::hwpx(self.span(oc, self.o)?, self.span(bc, self.b)?, self.span(rc, self.r)?, self.r, r, t);
                    Out { text: slot.map_or_else(|| self.other_ctrl(oc, bc, rc), Ok)?, grew: false }
                }
            };
            grew |= out.grew;
            kids.push(out.text);
        }
        Ok(Out { text: self.assemble(o, r, side, kids)?, grew })
    }

    /// 짝 없는 컨트롤이고 R ≠ R0'일 때(규칙 6).
    fn other_ctrl(&self, o: &Node, b: &Node, r: &Node) -> Result<String, PreserveError> {
        let (os, bs, rs) = (self.span(o, self.o)?, self.span(b, self.b)?, self.span(r, self.r)?);
        let all = |label: &str| [o, b, r].iter().all(|n| n.label == label);
        if let Some(p) = all("secPr").then(|| page_def::hwpx_plant_node(os, bs, rs)).flatten() {
            return Ok(p);
        }
        let notes = page_def::is_footnote(o, self.o) && page_def::is_footnote(b, self.b) && page_def::is_footnote(r, self.r);
        if self.wide && notes && masked_eq(bs, rs) {
            return Ok(os.to_string());
        }
        if self.plain_ctrl(o, b, r) {
            return self.keep(o, b, r);
        }
        if is_endnote(o, self.o) && is_endnote(b, self.b) && is_endnote(r, self.r) {
            return self.keep_endnote(o, b, r);
        }
        self.keep_objects(o, b, r)
    }

    /// 규칙 8.
    fn keep_objects(&self, o: &Node, b: &Node, r: &Node) -> Result<String, PreserveError> {
        let no = || self.no("목록 지도");
        if [(o, self.o), (b, self.b), (r, self.r)].iter().any(|(n, x)| head_kinds(n, x).is_empty()) {
            return Err(no());
        }
        let [ho, hb, hr] = self.holed(o, b, r, false).ok_or_else(no)?;
        let (Some(to), Some(nb), Some(nr)) = (ho.node(), hb.node(), hr.node()) else { return Err(no()) };
        let m = Merger { o: &ho.text, b: &hb.text, r: &hr.text, at: self.at, opt: self.opt, wide: self.wide };
        if !m.plain_ctrl(&to, &nb, &nr) {
            return Err(no());
        }
        self.refill(&m.keep(&to, &nb, &nr)?, &ho).ok_or_else(no)
    }

    /// 셋에서 개체(`every`면 모든 컨트롤)를 도려낸 것. 수가 셋 다 같고 R의 것이 저마다 R0'의 같은 차례 것과 같을 때만.
    fn holed<'n>(&self, o: &'n Node, b: &'n Node, r: &'n Node, every: bool) -> Option<[Holed<'n>; 3]> {
        let all = [Holed::of(o, self.o, every)?, Holed::of(b, self.b, every)?, Holed::of(r, self.r, every)?];
        let [ho, hb, hr] = &all;
        let kept = hb.objects.len() == hr.objects.len() && hb.objects.iter().zip(&hr.objects).all(|(x, y)| full_eq(x, self.b, y, self.r));
        (kept && ho.objects.len() == hb.objects.len()).then_some(all)
    }

    /// 표지마다 O의 개체 원문을 차례대로 도로 넣는다.
    fn refill(&self, merged: &str, ho: &Holed<'_>) -> Option<String> {
        let mut parts = merged.split(Holed::MARK);
        let mut out = parts.next().unwrap_or_default().to_string();
        let mut left = ho.objects.iter();
        for p in parts {
            out.push_str(self.o.get(left.next()?.span())?);
            out.push_str(p);
        }
        left.next().is_none().then_some(out)
    }

    /// 규칙 10. 미주의 글 문단만 받는다.
    fn keep_endnote(&self, o: &Node, b: &Node, r: &Node) -> Result<String, PreserveError> {
        let no = || self.no("미주");
        let [ho, hb, hr] = self.holed(o, b, r, true).ok_or_else(no)?;
        let (Some(to), Some(nb), Some(nr)) = (ho.node(), hb.node(), hr.node()) else { return Err(no()) };
        let m = Merger { o: &ho.text, b: &hb.text, r: &hr.text, at: self.at, opt: self.opt, wide: self.wide };
        let (Some(ol), Some(bl), Some(rl)) = (note_list(&to), note_list(&nb), note_list(&nr)) else { return Err(no()) };
        // 틀(번호와 모양)은 R = R0'. 문단과 틀 모두 O = R0'.
        let framed = |x: &Node, y: &Node| matches!((own_toks(x, m.b), own_toks(y, m.r)), (Some(p), Some(q)) if toks_eq(&p, &q));
        let known = matches!((shapes(bl, m.b), shapes(rl, m.r)), (Some(p), Some(q)) if q.is_subset(&p));
        if !masked_eq(m.o, m.b) || !framed(&nb, &nr) || !framed(bl, rl) || !known {
            return Err(no());
        }
        let (op, bp, rp): (Vec<&Node>, Vec<&Node>, Vec<&Node>) = (ol.children().collect(), bl.children().collect(), rl.children().collect());
        if op.len() != bp.len() {
            return Err(no());
        }
        let same = |i: usize, j: usize| matches!((m.span(bp[i], m.b), m.span(rp[j], m.r)), (Ok(x), Ok(y)) if masked_eq(x, y));
        let segs = |n: &Node, x: &str| own_segs(n, x).ok_or_else(|| self.no("나무"));
        let mut paras = Vec::with_capacity(rp.len());
        for (j, i) in pair_paras(bp.len(), rp.len(), same).into_iter().enumerate() {
            paras.push(match i.filter(|&i| same(i, j)) {
                Some(i) => {
                    let side = m.own_side(op[i], bp[i], rp[j])?;
                    let (os, bs, rs) = (segs(op[i], m.o)?, segs(bp[i], m.b)?, segs(rp[j], m.r)?);
                    if matches!(side, Side::O) && rs != bs && !os.is_empty() && self.opt.layout == LayoutPolicy::Graft {
                        // 줄이 밀렸는데 이식할 수 없다: O의 줄은 맞지 않으므로 문단을 통째로 받는다.
                        m.span(rp[j], m.r)?.to_string()
                    } else {
                        m.assemble(op[i], rp[j], side, vec![Holed::MARK.into(); op[i].children().count()])?
                    }
                }
                None => m.span(rp[j], m.r)?.to_string(),
            });
        }
        let list = m.assemble(ol, rl, Side::O, paras)?;
        self.refill(&m.assemble(&to, &nr, Side::O, vec![list])?, &ho).ok_or_else(no)
    }

    /// 규칙 7.
    fn keep(&self, o: &Node, b: &Node, r: &Node) -> Result<String, PreserveError> {
        if full_eq(b, self.b, r, self.r) {
            return Ok(self.span(o, self.o)?.to_string());
        }
        let (oc, bc, rc): (Vec<&Node>, Vec<&Node>, Vec<&Node>) = (o.children().collect(), b.children().collect(), r.children().collect());
        let list = r.kind == Kind::List && oc.len() == bc.len() && !oc.is_empty() && !rc.is_empty();
        if !list && !check_children(o, b, r) {
            return Ok(self.span(r, self.r)?.to_string());
        }
        let same = |i: usize, j: usize| full_eq(bc[i], self.b, rc[j], self.r);
        let mut kids = Vec::with_capacity(rc.len());
        for (j, i) in pair_paras(bc.len(), rc.len(), same).into_iter().enumerate() {
            kids.push(match i {
                Some(i) => self.keep(oc[i], bc[i], rc[j])?,
                None => self.span(rc[j], self.r)?.to_string(),
            });
        }
        let (_, bt, rt) = self.own_toks(o, b, r)?;
        if toks_eq(&rt, &bt) && own_segs(b, self.b) == own_segs(r, self.r) {
            // 목록의 문단 사이에 빈칸 아닌 것이 있으면 문단 수가 다른 O 틀에 끼울 수 없다. 그때는 R 틀이다.
            if let Ok(s) = self.assemble(o, r, Side::O, kids.clone()) {
                return Ok(s);
            }
        }
        self.assemble(o, r, Side::R, kids)
    }

    /// 규칙 6: 정해 둔 종류이고 O = R0' 하위 나무째(줄 배치 가림)인가.
    fn plain_ctrl(&self, o: &Node, b: &Node, r: &Node) -> bool {
        is_plain(r, self.r) && takes_whole(o, self.o, b, self.b)
    }

    /// 짝지은 표나 그리기 개체 마디. `c`는 모형 컨트롤 순번.
    fn ctrl(
        &self,
        o: &Node,
        b: &Node,
        r: &Node,
        c: u32,
        table: &TableLock,
        outer: &[CellStep],
    ) -> Result<Out, PreserveError> {
        if full_eq(b, self.b, r, self.r) {
            return Ok(Out { text: self.span(o, self.o)?.to_string(), grew: false });
        }
        check_children(o, b, r).then_some(()).ok_or_else(|| self.no("자식 모양"))?;
        let mut kids = Vec::new();
        let mut grew = false;
        for (li, ((ol, bl), rl)) in o.children().zip(b.children()).zip(r.children()).enumerate() {
            let cell = table.cells.iter().enumerate().find(|(_, cl)| cl.tree as usize == li);
            let out = if bl.caption {
                if !full_eq(bl, self.b, rl, self.r) {
                    return Err(self.no("캡션"));
                }
                Out { text: self.span(ol, self.o)?.to_string(), grew: false }
            } else if let Some((k, cl)) = cell {
                let key = ListKey {
                    section: self.at.section,
                    para: self.at.para,
                    outer: outer.to_vec(),
                    control: c,
                    cell: k as u32,
                };
                self.list(ol, bl, rl, &key, cl, o.is_drawing())?
            } else if full_eq(bl, self.b, rl, self.r) {
                Out { text: self.span(ol, self.o)?.to_string(), grew: false }
            } else {
                return Err(self.no("목록 지도"));
            };
            grew |= out.grew;
            kids.push(out.text);
        }
        let (ot, bt, rt) = self.own_toks(o, b, r)?;
        if o.is_drawing() {
            toks_eq(&rt, &bt).then_some(()).ok_or_else(|| self.no("자기 부분"))?;
            return Ok(Out { text: self.assemble(o, r, Side::O, kids)?, grew: false });
        }
        let side = if toks_eq(&rt, &bt) {
            Side::O
        } else if let Some(d) = (o.label == "tbl").then(|| field_deltas(&ot, &bt, &rt)).flatten() {
            // 허용 필드(높이)만 다르다: 높이 규칙.
            if grew {
                Side::Patch(d)
            } else {
                Side::O
            }
        } else if toks_eq(&ot, &bt) {
            Side::R
        } else {
            return Err(self.no("자기 부분"));
        };
        Ok(Out { text: self.assemble(o, r, side, kids)?, grew })
    }

    /// 짝지은 칸 목록 마디. `kept`(글상자)면 목록 머리의 자기 부분은 O만 쓴다(규칙 9).
    fn list(&self, o: &Node, b: &Node, r: &Node, key: &ListKey, cell: &CellLock, kept: bool) -> Result<Out, PreserveError> {
        if full_eq(b, self.b, r, self.r) {
            return Ok(Out { text: self.span(o, self.o)?.to_string(), grew: false });
        }
        let (ot, bt, rt) = self.own_toks(o, b, r)?;
        let side = if toks_eq(&rt, &bt) {
            Side::O
        } else if !kept && toks_eq(&ot, &bt) {
            Side::R
        } else {
            return Err(self.no("자기 부분"));
        };
        let (oc, bc, rc): (Vec<&Node>, Vec<&Node>, Vec<&Node>) =
            (o.children().collect(), b.children().collect(), r.children().collect());
        if oc.len() != bc.len() || oc.iter().chain(&bc).chain(&rc).any(|p| p.kind != Kind::Para) {
            return Err(self.no("자식 모양"));
        }
        let len = |n: usize| u32::try_from(n).map_err(|_| self.no("목록 지도"));
        let map = self.at.journal.list_map(key, len(bc.len())?, len(rc.len())?).ok_or_else(|| self.no("목록 지도"))?;
        let mut used = vec![false; bc.len()];
        let mut grew = rc.len() != bc.len();
        let mut kids = Vec::with_capacity(rc.len());
        for (i, m) in map.iter().enumerate() {
            let rp = rc.get(i).ok_or_else(|| self.no("목록 지도"))?;
            match m {
                Some(j) => {
                    let j = *j as usize;
                    let (op, bp) = match (oc.get(j), bc.get(j), used.get_mut(j)) {
                        (Some(op), Some(bp), Some(u)) => {
                            *u = true;
                            (op, bp)
                        }
                        _ => return Err(self.no("목록 지도")),
                    };
                    let mut path = key.outer.clone();
                    path.push(CellStep { control: key.control, cell: key.cell, para: j as u32 });
                    let out = self.para(op, bp, rp, cell.paras.get(j), &path)?;
                    let unlined = self.at.journal.unlined(self.at.section, self.at.para, &path);
                    grew |= out.grew || lines_changed(bp, self.b, rp, self.r, unlined);
                    kids.push(out.text);
                }
                None => {
                    grew = true;
                    kids.push(self.span(rp, self.r)?.to_string());
                }
            }
        }
        // 합치기·지우기로 사라진 원본 문단은 O = R0'여야 한다.
        for (j, u) in used.iter().enumerate() {
            if !u && !full_eq(oc[j], self.o, bc[j], self.b) {
                return Err(self.no("나눔·합침 자리"));
            }
        }
        Ok(Out { text: self.assemble(o, r, side, kids)?, grew })
    }

    /// 문단 마디의 자기 부분(규칙 3 가·나·라).
    fn own_side(&self, o: &Node, b: &Node, r: &Node) -> Result<Side, PreserveError> {
        let (ot, bt, rt) = self.own_toks(o, b, r)?;
        let segs = |n: &Node, x: &str| own_segs(n, x).ok_or_else(|| self.no("나무"));
        let (os, bs, rs) = (segs(o, self.o)?, segs(b, self.b)?, segs(r, self.r)?);
        if toks_eq(&rt, &bt) {
            let graft = rs != bs
                && self.opt.layout == LayoutPolicy::Graft
                && !os.is_empty()
                && os.len() == rs.len()
                && toks_eq(&ot, &bt);
            return Ok(if graft { Side::Graft(rs) } else { Side::O });
        }
        if toks_eq(&ot, &bt) {
            return Ok(Side::R);
        }
        Err(self.no("자기 부분"))
    }

    fn own_toks(&self, o: &Node, b: &Node, r: &Node) -> Result<Three, PreserveError> {
        match (own_toks(o, self.o), own_toks(b, self.b), own_toks(r, self.r)) {
            (Some(x), Some(y), Some(z)) => Ok((x, y, z)),
            _ => Err(self.no("나무")),
        }
    }

    /// 틀(자기 부분을 R에서 가져오면 R, 아니면 O)에 자식 결과를 끼운다.
    fn assemble(&self, o: &Node, r: &Node, side: Side, kids: Vec<String>) -> Result<String, PreserveError> {
        let (tmpl, x) = match side {
            Side::R => (r, self.r),
            _ => (o, self.o),
        };
        let mut pieces: Vec<String> = Vec::new();
        for rg in tmpl.own() {
            pieces.push(x.get(rg.clone()).ok_or_else(|| self.no("나무"))?.to_string());
        }
        match side {
            Side::Graft(segs) => graft(&mut pieces, &segs).ok_or_else(|| self.no("자기 부분"))?,
            Side::Patch(d) => {
                for (el, k, delta) in d {
                    patch_height(&mut pieces, &el, k, delta).ok_or_else(|| self.no("자기 부분"))?;
                }
            }
            Side::O | Side::R => {}
        }
        let mut out = String::new();
        if tmpl.kind == Kind::List {
            // 목록 틀: 첫 조각(여는 태그), 문단 사이 조각들, 끝 조각(닫는 태그). 문단 수가 틀과 다르면 사이 조각은
            // 빈칸일 때만 그 첫 것을 쓴다.
            let n = tmpl.children().count();
            if n == 0 || pieces.len() != n + 1 {
                return Err(self.no("나무"));
            }
            let between = &pieces[1..n];
            let sep = |i: usize| -> Result<&str, PreserveError> {
                if kids.len() == n {
                    return Ok(between.get(i).map(String::as_str).unwrap_or(""));
                }
                if between.iter().all(|s| s.trim().is_empty()) {
                    Ok(between.first().map(String::as_str).unwrap_or(""))
                } else {
                    Err(self.no("나무"))
                }
            };
            out.push_str(&pieces[0]);
            for (i, k) in kids.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep(i - 1)?);
                }
                out.push_str(k);
            }
            out.push_str(&pieces[n]);
        } else {
            let mut pi = pieces.into_iter();
            let mut ki = kids.into_iter();
            for it in &tmpl.items {
                let s = match it {
                    Item::Own(_) => pi.next(),
                    Item::Child(_) => ki.next(),
                };
                out.push_str(&s.ok_or_else(|| self.no("자식 모양"))?);
            }
            if pi.next().is_some() || ki.next().is_some() {
                return Err(self.no("자식 모양"));
            }
        }
        Ok(out)
    }
}

/// O·R0'·R 자식 수·종류·라벨·캡션 표시가 같은가(규칙 5, 한 단계).
fn check_children(o: &Node, b: &Node, r: &Node) -> bool {
    let same = |x: &Node, y: &Node| {
        x.children().count() == y.children().count()
            && x.children().zip(y.children()).all(|(p, q)| p.kind == q.kind && p.label == q.label && p.caption == q.caption)
    };
    same(o, b) && same(b, r)
}

/// 규칙 6이 받는 종류의 컨트롤 마디인가: `secPr`이거나, 바로 아래 요소가 하나 이상이고 모두 `PLAIN_CTRLS`인 `ctrl`.
fn is_plain(n: &Node, x: &str) -> bool {
    n.label == "secPr" || kinds(n, x).is_some_and(|k| !k.is_empty() && k.iter().all(|k| PLAIN_CTRLS.contains(k)))
}

/// 머리말·꼬리말을 고칠 수 있는가: 하위 나무째 같거나(규칙 6), 개체를 빈 표지로 바꾸면 그렇다(규칙 8).
pub(super) fn opens_head(o: &Node, os: &str, b: &Node, bs: &str) -> bool {
    let holed = || -> Option<bool> {
        let (x, y) = (Holed::of(o, os, false)?, Holed::of(b, bs, false)?);
        let same = x.objects.len() == y.objects.len() && x.objects.iter().zip(&y.objects).all(|(p, q)| p.label == q.label);
        Some(same && takes_whole(&x.node()?, &x.text, &y.node()?, &y.text))
    };
    takes_whole(o, os, b, bs) || holed() == Some(true)
}

/// 미주의 글을 고칠 수 있는가: 그 안의 컨트롤을 모두 빈 표지로 바꾸면 하위 나무째 같다(규칙 10).
pub(super) fn opens_endnote(o: &Node, os: &str, b: &Node, bs: &str) -> bool {
    let same = || -> Option<bool> {
        let (x, y) = (Holed::of(o, os, true)?, Holed::of(b, bs, true)?);
        let labels = x.objects.len() == y.objects.len() && x.objects.iter().zip(&y.objects).all(|(p, q)| p.label == q.label);
        Some(labels && masked_eq(&x.text, &y.text) && note_list(&x.node()?).is_some() && note_list(&y.node()?).is_some())
    };
    is_endnote(o, os) && is_endnote(b, bs) && same() == Some(true)
}

/// 미주 하나만 든 `ctrl` 마디인가.
pub(super) fn is_endnote(n: &Node, x: &str) -> bool {
    kinds(n, x).is_some_and(|k| k == ["endNote"])
}

/// 컨트롤을 도려낸 미주의 글 목록: 하나뿐이고 문단만 들었다.
fn note_list(n: &Node) -> Option<&Node> {
    let mut lists = n.children();
    let list = lists.next().filter(|l| l.kind == Kind::List && l.children().all(|p| p.kind == Kind::Para))?;
    lists.next().is_none().then_some(list)
}

/// 목록 안에서 쓰는 모양 번호들: (요소, 속성, 값). 속성은 `…IDRef`다.
fn shapes(n: &Node, x: &str) -> Option<BTreeSet<(String, String, String)>> {
    let toks = norm_tokens(x.get(n.span())?).ok()?;
    let refs = |t: Tok| match t {
        Tok::Open(el, attrs) => attrs.into_iter().filter(|(k, _)| k.ends_with("IDRef")).map(|(k, v)| (el.clone(), k, v)).collect(),
        _ => Vec::new(),
    };
    Some(toks.into_iter().flat_map(refs).collect())
}

/// 컨트롤 마디 하나에서 고치는 명령이 없는 개체(그림, 도형, 수식 따위: 표와 `ctrl`이 아닌 컨트롤 마디)나 모든 컨트롤을 도려낸 것.
/// 나무를 세울 수 있게 `p`로 감싼다.
struct Holed<'n> {
    text: String,
    objects: Vec<&'n Node>,
}

impl<'n> Holed<'n> {
    const MARK: &'static str = "<_obj/>";

    fn of(n: &'n Node, x: &str, every: bool) -> Option<Holed<'n>> {
        fn walk<'n>(n: &'n Node, x: &str, every: bool, out: &mut Holed<'n>) -> Option<()> {
            for it in &n.items {
                match it {
                    Item::Own(r) => out.text.push_str(x.get(r.clone())?),
                    Item::Child(c) if c.kind == Kind::Ctrl && (every || (!c.is_table() && c.label != "ctrl")) => {
                        out.text.push_str(Holed::MARK);
                        out.objects.push(c);
                    }
                    Item::Child(c) => walk(c, x, every, out)?,
                }
            }
            Some(())
        }
        let mut out = Holed { text: "<p>".into(), objects: Vec::new() };
        walk(n, x, every, &mut out)?;
        out.text.push_str("</p>");
        // 원문에 같은 글이 있으면 어느 것이 표지인지 모른다.
        (out.text.matches(Holed::MARK).count() == out.objects.len()).then_some(out)
    }

    /// 도려낸 컨트롤 마디(`text` 안의 자리).
    fn node(&self) -> Option<Node> {
        hwpx_tree(&self.text)?.children().next().cloned()
    }
}

/// 규칙 6: O와 B 마디가 정해 둔 종류이고 하위 나무째(줄 배치 가림) 같은가.
pub(super) fn takes_whole(o: &Node, os: &str, b: &Node, bs: &str) -> bool {
    is_plain(o, os)
        && is_plain(b, bs)
        && matches!((os.get(o.span()), bs.get(b.span())), (Some(x), Some(y)) if masked_eq(x, y))
}

/// `ctrl` 마디에 든 머리말(참)·꼬리말(거짓)을 차례대로.
pub(super) fn head_kinds(n: &Node, x: &str) -> Vec<bool> {
    let kinds = kinds(n, x).unwrap_or_default();
    kinds.into_iter().filter(|k| matches!(*k, "header" | "footer")).map(|k| k == "header").collect()
}

/// `ctrl` 마디에 든 각주의 수.
pub(super) fn note_count(n: &Node, x: &str) -> usize {
    kinds(n, x).unwrap_or_default().into_iter().filter(|k| *k == "footNote").count()
}

/// `ctrl` 마디 바로 아래 요소들의 지역 이름. `ctrl`이 아니거나 못 읽으면 `None`.
fn kinds<'x>(n: &Node, x: &'x str) -> Option<Vec<&'x str>> {
    let s = x.get(n.span()).filter(|_| n.label == "ctrl")?;
    let (mut depth, mut out) = (0usize, Vec::new());
    for t in &scan_tags(s).ok()? {
        if t.kind != TagKind::Close && depth == 1 {
            out.push(local(t.name(s)));
        }
        match t.kind {
            TagKind::Open => depth += 1,
            TagKind::Close => depth = depth.saturating_sub(1),
            TagKind::Empty => {}
        }
    }
    Some(out)
}

/// 글 둘의 정규화 토큰열(줄 배치·접두어·문단 `id`·같은 묶음 경계를 보지 않음)이 같은가. 못 풀면 다르다.
pub(super) fn masked_eq(a: &str, b: &str) -> bool {
    let toks = |s: &str| norm_tokens(s).ok().map(drop_run_seams);
    matches!((toks(a), toks(b)), (Some(x), Some(y)) if toks_eq(&x, &y))
}

fn toks_eq(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tok_eq(x, y))
}

/// 같은 시작 태그로 이어진 두 `run`의 경계(`</run><run …>`)를 뺀다. rhwp는 나눈 문단을 다시 합쳐도 묶음을 둘로 둔다
/// (`hwpx::unit_hash`도 이 경계를 보지 않는다).
pub(super) fn drop_run_seams(t: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(t.len());
    let mut open: Vec<Option<Vec<(String, String)>>> = Vec::new();
    let mut it = t.into_iter().peekable();
    while let Some(x) = it.next() {
        match &x {
            Tok::Open(n, a) if n == "run" => open.push(Some(a.clone())),
            Tok::Open(..) => open.push(None),
            Tok::Close(n) if n == "run" => {
                let prev = open.pop().flatten();
                if let (Some(Tok::Open(m, b)), Some(p)) = (it.peek(), &prev) {
                    if m == "run" && b == p {
                        // 경계: 닫는 태그와 다음 여는 태그를 함께 뺀다(같은 묶음이 이어진다).
                        open.push(prev.clone());
                        it.next();
                        continue;
                    }
                }
            }
            Tok::Close(_) => {
                open.pop();
            }
            Tok::Text(_) => {}
        }
        // 경계를 뺀 뒤 이어진 글 토큰은 하나로 잇는다.
        match (out.last_mut(), &x) {
            (Some(Tok::Text(a)), Tok::Text(b)) => a.push_str(b),
            _ => out.push(x),
        }
    }
    out
}

/// 마디 자기 부분의 정규화 토큰열. 문단·컨트롤은 자식 자리를 빈 표지 요소로 두고, 목록은 자식 자리를 뺀다
/// (문단 수가 달라도 목록 머리끼리 견준다).
pub(super) fn own_toks(n: &Node, x: &str) -> Option<Vec<Tok>> {
    let mut s = String::new();
    for it in &n.items {
        match it {
            Item::Own(r) => s.push_str(x.get(r.clone())?),
            Item::Child(_) if n.kind == Kind::List => {}
            Item::Child(_) => s.push_str("<_hole/>"),
        }
    }
    norm_tokens(&s).ok().map(drop_run_seams)
}

/// 글 `s` 안 줄 배치 요소(`linesegarray`)들의 범위. 짝이 맞지 않으면 `None`.
fn seg_ranges(s: &str) -> Option<Vec<Range<usize>>> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for t in scan_tags(s).ok()?.iter().filter(|t| local(t.name(s)) == "linesegarray") {
        match (t.kind, open) {
            (TagKind::Empty, None) => out.push(t.start..t.end),
            (TagKind::Open, None) => open = Some(t.start),
            (TagKind::Close, Some(a)) => {
                out.push(a..t.end);
                open = None;
            }
            _ => return None,
        }
    }
    open.is_none().then_some(out)
}

/// 마디 자기 조각들의 줄 배치 요소 글(차례대로).
fn own_segs(n: &Node, x: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for r in n.own() {
        let p = x.get(r.clone())?;
        for s in seg_ranges(p)? {
            out.push(p.get(s)?.to_string());
        }
    }
    Some(out)
}

/// 하위 나무째 같은가: 정규화 토큰열(문단 `id`·접두어·줄 배치를 보지 않음, 같은 묶음 경계를 보지 않음)과
/// 줄 배치 요소 글이 모두 같다. 못 풀면 다르다.
fn full_eq(a: &Node, ax: &str, b: &Node, bx: &str) -> bool {
    let (Some(p), Some(q)) = (ax.get(a.span()), bx.get(b.span())) else { return false };
    let segs = |s: &str| -> Option<Vec<String>> {
        seg_ranges(s)?.into_iter().map(|r| s.get(r).map(str::to_string)).collect()
    };
    masked_eq(p, q) && matches!((segs(p), segs(q)), (Some(x), Some(y)) if x == y)
}

/// 짝지은 문단의 줄 수(자기 부분의 `lineseg` 요소 수)가 바뀌었는가. 자기 부분이 그대로면 아니다.
/// 줄 배치 요소가 없는 쪽이 있으면 줄 수를 알 수 없으므로 자기 부분이 달라졌으면 바뀐 것으로 본다. `unlined`는 줄 배치를 빼고 내보낸
/// 문단의 화면 줄 수다(`EditJournal::unlined`).
fn lines_changed(b: &Node, bx: &str, r: &Node, rx: &str, unlined: Option<usize>) -> bool {
    let (Some(bt), Some(rt)) = (own_toks(b, bx), own_toks(r, rx)) else { return true };
    let count = |n: &Node, x: &str| -> Option<usize> {
        let segs = own_segs(n, x)?;
        if segs.is_empty() {
            return None;
        }
        let mut k = 0usize;
        for s in &segs {
            k += scan_tags(s).ok()?.iter().filter(|t| t.kind != TagKind::Close && local(t.name(s)) == "lineseg").count();
        }
        Some(k)
    };
    match (count(b, bx), unlined.or_else(|| count(r, rx))) {
        (Some(x), Some(y)) => x != y,
        _ => !toks_eq(&bt, &rt) || own_segs(b, bx) != own_segs(r, rx),
    }
}

/// 표 자기 부분에서 R0'와 R이 허용 필드(`sz@height`, `cellSz@height`)만 다를 때 그 (요소, 나타남 순번, 변화량).
/// 그 밖이 다르거나, O의 그 요소 나타남 수가 R0'와 다르면 `None`.
fn field_deltas(ot: &[Tok], bt: &[Tok], rt: &[Tok]) -> Option<Vec<(String, usize, i64)>> {
    if bt.len() != rt.len() {
        return None;
    }
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for (x, y) in bt.iter().zip(rt) {
        let k = match x {
            Tok::Open(n, _) => {
                let c = seen.entry(n.as_str()).or_default();
                *c += 1;
                *c - 1
            }
            _ => 0,
        };
        if tok_eq(x, y) {
            continue;
        }
        let (Tok::Open(n, a), Tok::Open(m, c)) = (x, y) else { return None };
        if n != m || !(n == "sz" || n == "cellSz") || a.len() != c.len() {
            return None;
        }
        let mut delta = None;
        for ((ka, va), (kc, vc)) in a.iter().zip(c) {
            if ka != kc {
                return None;
            }
            if va == vc {
                continue;
            }
            if ka != "height" {
                return None;
            }
            let (p, q) = (va.trim().parse::<i64>().ok()?, vc.trim().parse::<i64>().ok()?);
            delta = Some(q.checked_sub(p)?);
        }
        out.push((n.clone(), k, delta?));
    }
    let count = |t: &[Tok], el: &str| t.iter().filter(|x| matches!(x, Tok::Open(n, _) if n == el)).count();
    if out.is_empty() || out.iter().any(|(el, _, _)| count(ot, el) != count(bt, el)) {
        return None;
    }
    Some(out)
}

/// 조각들에서 요소 `el`(지역 이름)의 `k`째 나타남의 `height` 값에 `delta`를 더한다.
fn patch_height(pieces: &mut [String], el: &str, k: usize, delta: i64) -> Option<()> {
    let mut seen = 0usize;
    for p in pieces.iter_mut() {
        let tags = scan_tags(p).ok()?;
        for t in tags.iter().filter(|t| t.kind != TagKind::Close && local(t.name(p)) == el) {
            if seen < k {
                seen += 1;
                continue;
            }
            let (_, vr) = attr_spans(p, t).into_iter().find(|(nr, _)| p.get(nr.clone()).map(local) == Some("height"))?;
            let old = p.get(vr.clone())?.trim().parse::<i64>().ok()?;
            p.replace_range(vr, &old.checked_add(delta)?.to_string());
            return Some(());
        }
    }
    None
}

/// 조각들의 줄 배치 요소를 `segs`로 차례로 바꾼다. 수가 다르면 `None`.
fn graft(pieces: &mut [String], segs: &[String]) -> Option<()> {
    let mut k = 0usize;
    for p in pieces.iter_mut() {
        let ranges = seg_ranges(p)?;
        if ranges.is_empty() {
            continue;
        }
        let mut s = String::with_capacity(p.len());
        let mut at = 0usize;
        for r in ranges {
            s.push_str(p.get(at..r.start)?);
            s.push_str(segs.get(k)?);
            k += 1;
            at = r.end;
        }
        s.push_str(p.get(at..)?);
        *p = s;
    }
    (k == segs.len()).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<Tok> {
        drop_run_seams(norm_tokens(s).unwrap())
    }

    #[test]
    fn run_seams_are_ignored() {
        let a = toks(r#"<p><run c="0"><t>가</t></run><run c="0"><t>나</t></run></p>"#);
        let b = toks(r#"<p><run c="0"><t>가나</t></run></p>"#);
        assert!(toks_eq(&a, &b));
        let c = toks(r#"<p><run c="0"><t>가</t></run><run c="1"><t>나</t></run></p>"#);
        assert!(!toks_eq(&c, &b));
    }

    #[test]
    fn height_only_differences_are_fields() {
        let o = toks(r#"<tbl><sz width="1" height="10"/><tc><_hole/><cellSz height="3"/></tc></tbl>"#);
        let b = toks(r#"<tbl><sz width="1" height="20"/><tc><_hole/><cellSz height="3"/></tc></tbl>"#);
        let r = toks(r#"<tbl><sz width="1" height="25"/><tc><_hole/><cellSz height="3"/></tc></tbl>"#);
        assert_eq!(field_deltas(&o, &b, &r), Some(vec![("sz".to_string(), 0, 5)]));
        let w = toks(r#"<tbl><sz width="2" height="25"/><tc><_hole/><cellSz height="3"/></tc></tbl>"#);
        assert_eq!(field_deltas(&o, &b, &w), None, "너비는 허용 필드가 아니다");
        let mut pieces = vec![r#"<hp:tbl><hp:sz width="1" height="10"/><hp:tc>"#.to_string()];
        patch_height(&mut pieces, "sz", 0, 5).unwrap();
        assert_eq!(pieces[0], r#"<hp:tbl><hp:sz width="1" height="15"/><hp:tc>"#);
    }

    #[test]
    fn graft_replaces_segs_in_order() {
        let mut p = vec!["<p><run/>".to_string(), "<linesegarray><lineseg a=\"1\"/></linesegarray></p>".to_string()];
        graft(&mut p, &["<linesegarray/>".to_string()]).unwrap();
        assert_eq!(p[1], "<linesegarray/></p>");
        assert!(graft(&mut p, &[]).is_none());
    }
}
