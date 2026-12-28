//! 각주·미주 번호 심기(두 번째 바퀴 N6 ②, docs/dev/M5-글자리-넓히기.md 12절과 19절).
//!
//! 각주를 넣거나 지우면 뒤 각주의 번호가 하나씩 밀린다. 번호는 파일에 값으로 적혀 있어(한/글은 다시 세지만 다른 읽개는 그 값을
//! 보인다) 손대지 않은 문단의 번호도 새로 적어야 한다. 규칙은 하나다: **손대지 않은 원본 단위에서 각주의 번호 칸만 R1의 값으로
//! 심는다. 나머지 바이트는 O 그대로다.**
//!
//! **번호 칸.** 각주 하나에 머리 칸 하나와, 각주 글 안의 각주 번호 필드마다 칸 하나다. hwp는 CTRL_HEADER `fn  ` 몸 4..8(u32)과
//! 그 안 CTRL_HEADER `atno`(속성 아래 네 비트 = 1) 몸 8..10(u16), hwpx는 `footNote@number`와 그 안
//! `autoNum[numType="FOOTNOTE"]@num`이다. 미주의 번호는 각주의 칸이 아니다.
//!
//! **미주.** 각주와 따로 세므로 칸도 판정도 따로다(`NoteGates`). 칸은 CTRL_HEADER `en  `와 `atno`(속성 아래 네 비트 = 2),
//! `endNote@number`와 `autoNum[numType="ENDNOTE"]@num`이다. 다시 매긴 종류의 칸만 되돌리고 심는다.
//!
//! **받는 조건.** 편집 지도가 번호를 다시 매겼다고 적은 구역(`EditJournal::renoted`)에서만, 그 단위의 R1 칸 수 = R0' 칸 수일 때 한다.
//! 병합은 R1의 칸을 R0' 값으로 되돌린 것(`back`)을 예전 규칙에 넣어 조각을 고르고(그러므로 "번호를 비우면 R0' = R1"이 아닌
//! 단위는 예전처럼 열렸으면 R1, 잠겼으면 거절), 고른 조각의 칸에 R1의 값을 적는다(`set`). 줄 배치도 예전 규칙을 따른다: 9가 10이
//! 되어 번호의 폭이 늘어도 rhwp가 그 문단의 줄을 다시 재지 않으면 원본의 줄이 남는다.
//!
//! **기준의 판정(`NoteGate::ok`).** O의 칸이 R0'의 칸과 짝이 맞고, 머리 칸의 값이 같고(rhwp가 원본의 값을 읽었다), 안의 칸의 값이
//! 머리 칸과 같다. 엔진은 여기에 "번호가 우리가 세는 값과 같다"(`note_make::counts`)를 더한다. 어긋난 구역에서는 각주를 넣지도
//! 지우지도 않는다(`engine::note_make`). 안의 칸은 R0'와 견주지 않는다: rhwp는 hwp를 열며 그 값을 제 셈으로 덮어쓴다.
//!
//! 바깥 바이트를 읽으므로 패닉하지 않는다(색인 대신 `get`).

use std::borrow::Borrow;
use std::ops::Range;

use super::hwpx::{attr_spans, local, scan_tags, TagKind};
use super::records::{parse_recs, TAG_CTRL_HEADER};
use crate::engine::journal::{EditJournal, NoteKind};

/// 번호 칸 하나: 각주(미주)의 머리 칸인가, 값의 자리, 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Slot {
    head: bool,
    at: Range<usize>,
    value: u32,
}

/// 구역 하나의 각주(미주) 번호 판정(기준을 만들 때 정한다).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteGate {
    /// 번호를 다시 매겨도 저장이 받는다.
    pub ok: bool,
    /// R0' 단위마다 번호 칸의 값.
    pub(super) was: Vec<Vec<u32>>,
}

impl NoteGate {
    /// 원본 단위 `para`의 번호 칸 수.
    pub(crate) fn slots(&self, para: u32) -> usize {
        self.was.get(para as usize).map_or(0, Vec::len)
    }
}

/// 구역 하나의 각주 판정과 미주 판정.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteGates {
    foot: NoteGate,
    end: NoteGate,
}

impl NoteGates {
    pub fn of(&self, kind: NoteKind) -> &NoteGate {
        match kind {
            NoteKind::Foot => &self.foot,
            NoteKind::End => &self.end,
        }
    }

    pub(crate) fn of_mut(&mut self, kind: NoteKind) -> &mut NoteGate {
        match kind {
            NoteKind::Foot => &mut self.foot,
            NoteKind::End => &mut self.end,
        }
    }
}

/// 형식과 종류마다 번호 칸을 찾고 적는 법.
pub(super) trait Numbers {
    type Buf: ?Sized;
    type Own;
    /// 단위의 번호 칸(문서 차례). 읽지 못하면 `None`.
    fn slots(u: &Self::Buf) -> Option<Vec<Slot>>;
    /// 칸마다 값을 적은 것. `slots`가 찾은 칸과 `v`의 수가 다르면 `None`.
    fn set(u: &Self::Buf, v: &[u32]) -> Option<Self::Own>;
}

/// 구역 하나의 판정. `units`는 (O 단위, R0' 단위).
pub(super) fn gate<'a, N: Numbers>(units: impl Iterator<Item = (&'a N::Buf, &'a N::Buf)>) -> NoteGate
where
    N::Buf: 'a,
{
    let (mut ok, mut was) = (true, Vec::new());
    for (o, b) in units {
        let (o, b) = (N::slots(o), N::slots(b));
        ok &= matches!((&o, &b), (Some(o), Some(b)) if o.len() == b.len() && agree(o)
            && o.iter().zip(b).all(|(x, y)| x.head == y.head && (!x.head || x.value == y.value)));
        was.push(b.unwrap_or_default().into_iter().map(|s| s.value).collect());
    }
    NoteGate { ok, was }
}

/// 안의 칸이 모두 그 각주의 머리 칸과 같은가.
fn agree(slots: &[Slot]) -> bool {
    let mut now = None;
    slots.iter().all(|s| {
        if s.head {
            now = Some(s.value);
        }
        now == Some(s.value)
    })
}

/// R1 단위의 번호 칸을 R0' 값 `was`로 되돌린 것과, R1의 값들. 번호가 없는 단위이거나 칸 수가 다르면 `None`(예전 규칙 그대로).
pub(super) fn back<N: Numbers>(r: &N::Buf, was: Option<&Vec<u32>>) -> Option<(N::Own, Vec<u32>)> {
    let was = was.filter(|w| !w.is_empty())?;
    let own = N::set(r, was)?;
    Some((own, N::slots(r)?.into_iter().map(|s| s.value).collect()))
}

/// 형식 하나의 각주와 미주.
pub(super) trait Format {
    type Foot: Numbers;
    type End: Numbers<Buf = Buf<Self>, Own = Own<Self>>;
}

type Buf<F> = <<F as Format>::Foot as Numbers>::Buf;
type Own<F> = <<F as Format>::Foot as Numbers>::Own;

/// 단위 하나에서 종류마다 심을 R1의 번호들.
pub(super) type Planted = Vec<(NoteKind, Vec<u32>)>;

/// 구역 하나의 두 판정(`gate`).
pub(super) fn gates<'a, F: Format>(units: impl Iterator<Item = (&'a Buf<F>, &'a Buf<F>)> + Clone) -> NoteGates
where
    Buf<F>: 'a,
{
    NoteGates { foot: gate::<F::Foot>(units.clone()), end: gate::<F::End>(units) }
}

/// 구역에서 번호를 다시 매긴 종류들. 그 가운데 저장이 받지 않는 것이 있으면 그 이름이 `Err`다.
pub(super) fn renoted(journal: &EditJournal, section: u32, gates: Option<&NoteGates>) -> Result<Vec<NoteKind>, &'static str> {
    let kinds: Vec<_> = [NoteKind::Foot, NoteKind::End].into_iter().filter(|k| journal.renoted(section, *k)).collect();
    match kinds.iter().find(|k| !gates.is_some_and(|g| g.of(**k).ok)) {
        Some(k) => Err(misfit(*k)),
        None => Ok(kinds),
    }
}

/// 번호를 심을 수 없을 때의 까닭(`InnerConflict::why`).
fn misfit(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Foot => "각주 번호",
        NoteKind::End => "미주 번호",
    }
}

/// 원본 단위 `oi`와 짝인 R1 단위에서 `kinds`의 번호를 R0' 것으로 되돌린 것(`back`)과 심을 번호들. 되돌릴 것이 없으면 `None`이다.
pub(super) fn all_back<F: Format>(r: &Buf<F>, gates: Option<&NoteGates>, kinds: &[NoteKind], oi: u32) -> Option<(Own<F>, Planted)>
where
    Own<F>: Borrow<Buf<F>>,
{
    let mut done: Option<(Own<F>, Planted)> = None;
    for &kind in kinds {
        let was = gates.and_then(|g| g.of(kind).was.get(oi as usize));
        let now = done.as_ref().map_or(r, |(u, _)| u.borrow());
        let next = match kind {
            NoteKind::Foot => back::<F::Foot>(now, was),
            NoteKind::End => back::<F::End>(now, was),
        };
        if let Some((u, v)) = next {
            let mut planted = done.map_or(Vec::new(), |(_, v)| v);
            planted.push((kind, v));
            done = Some((u, planted));
        }
    }
    done
}

/// 고른 조각에 `all_back`이 빼 둔 번호를 심는다. 칸이 맞지 않으면 그 종류의 이름이 `Err`다.
pub(super) fn plant<F: Format>(mut u: Own<F>, numbers: &Planted) -> Result<Own<F>, &'static str>
where
    Own<F>: Borrow<Buf<F>>,
{
    for (kind, v) in numbers {
        let set = match kind {
            NoteKind::Foot => F::Foot::set(u.borrow(), v),
            NoteKind::End => F::End::set(u.borrow(), v),
        };
        u = set.ok_or(misfit(*kind))?;
    }
    Ok(u)
}

// ---- hwp ----

const FIELD_ID: &[u8] = b"onta";

/// hwp의 각주(`END`면 미주) 번호.
pub(super) struct HwpNums<const END: bool>;
pub(super) type Hwp = HwpNums<false>;

pub(super) struct HwpNotes;

impl Format for HwpNotes {
    type Foot = Hwp;
    type End = HwpNums<true>;
}

impl<const END: bool> HwpNums<END> {
    const NOTE_ID: &[u8] = if END { b"  ne" } else { b"  nf" };
    /// 번호 필드의 종류(속성의 아래 네 비트).
    const FIELD_NOTE: u8 = if END { 2 } else { 1 };
}

impl<const END: bool> Numbers for HwpNums<END> {
    type Buf = [u8];
    type Own = Vec<u8>;

    fn slots(u: &[u8]) -> Option<Vec<Slot>> {
        let mut out = Vec::new();
        // 지금 들어 있는 각주(미주)의 수준.
        let mut note: Option<u16> = None;
        for r in parse_recs(u).ok()? {
            if note.is_some_and(|n| r.level <= n) {
                note = None;
            }
            if r.tag != TAG_CTRL_HEADER {
                continue;
            }
            let body = u.get(r.body..r.end)?;
            if body.starts_with(Self::NOTE_ID) {
                let v = body.get(4..8)?;
                note = Some(r.level);
                out.push(Slot { head: true, at: r.body + 4..r.body + 8, value: u32::from_le_bytes([v[0], v[1], v[2], v[3]]) });
            } else if note.is_some() && body.starts_with(FIELD_ID) && body.get(4)? & 0xF == Self::FIELD_NOTE {
                let v = body.get(8..10)?;
                out.push(Slot { head: false, at: r.body + 8..r.body + 10, value: u32::from(u16::from_le_bytes([v[0], v[1]])) });
            }
        }
        Some(out)
    }

    fn set(u: &[u8], v: &[u32]) -> Option<Vec<u8>> {
        let slots = Self::slots(u)?;
        let mut out = u.to_vec();
        for (s, v) in slots.iter().zip(v) {
            out.get_mut(s.at.clone())?.copy_from_slice(v.to_le_bytes().get(..s.at.len())?);
        }
        (slots.len() == v.len()).then_some(out)
    }
}

// ---- hwpx ----

/// hwpx의 각주(`END`면 미주) 번호.
pub(super) struct HwpxNums<const END: bool>;
pub(super) type Hwpx = HwpxNums<false>;

pub(super) struct HwpxNotes;

impl Format for HwpxNotes {
    type Foot = Hwpx;
    type End = HwpxNums<true>;
}

impl<const END: bool> HwpxNums<END> {
    const NOTE: &str = if END { "endNote" } else { "footNote" };
    const FIELD_NOTE: &str = if END { "ENDNOTE" } else { "FOOTNOTE" };
}

impl<const END: bool> Numbers for HwpxNums<END> {
    type Buf = str;
    type Own = String;

    fn slots(u: &str) -> Option<Vec<Slot>> {
        let mut out = Vec::new();
        let mut inside = false;
        for t in scan_tags(u).ok()? {
            let name = local(t.name(u));
            let (head, attr) = match name {
                _ if name == Self::NOTE => {
                    inside = t.kind == TagKind::Open;
                    (true, "number")
                }
                "autoNum" if inside => (false, "num"),
                _ => continue,
            };
            if t.kind == TagKind::Close {
                continue;
            }
            let attrs = attr_spans(u, &t);
            let find = |k: &str| attrs.iter().find(|(n, _)| u.get(n.clone()) == Some(k)).map(|(_, v)| v.clone());
            if !head && find("numType").and_then(|v| u.get(v)) != Some(Self::FIELD_NOTE) {
                continue;
            }
            let at = find(attr)?;
            let text = u.get(at.clone())?;
            let value: u32 = text.parse().ok()?;
            // 앞의 0이나 부호가 붙은 글자는 다루지 않는다(되돌려 적으면 달라진다).
            if value.to_string() != text {
                return None;
            }
            out.push(Slot { head, at, value });
        }
        Some(out)
    }

    fn set(u: &str, v: &[u32]) -> Option<String> {
        let slots = Self::slots(u)?;
        let (mut out, mut at) = (String::with_capacity(u.len() + v.len()), 0);
        for (s, v) in slots.iter().zip(v) {
            out.push_str(u.get(at..s.at.start)?);
            out.push_str(&v.to_string());
            at = s.at.end;
        }
        out.push_str(u.get(at..)?);
        (slots.len() == v.len()).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(tag: u16, level: u32, body: &[u8]) -> Vec<u8> {
        let head = u32::from(tag) | level << 10 | (body.len() as u32) << 20;
        [&head.to_le_bytes()[..], body].concat()
    }

    fn ctrl(level: u32, id: &[u8], rest: &[u8]) -> Vec<u8> {
        rec(TAG_CTRL_HEADER, level, &[id, rest].concat())
    }

    /// 각주(안의 번호 필드, 다른 종류의 필드) 뒤에 각주 밖의 필드와 미주가 온다.
    fn hwp(n: u8, field: u8, end: u8) -> Vec<u8> {
        let auto = |level, kind: u8, n: u8| ctrl(level, b"onta", &[kind, 0, 0, 0, n, 0, 0, 0, 0, 0, 0, 0]);
        [
            ctrl(1, b"  nf", &[n, 0, 0, 0, 7, 7, 7, 7]),
            rec(66, 2, &[0; 24]),
            auto(3, 1, field),
            auto(3, 0, 5),
            auto(1, 1, 9),
            ctrl(1, b"  ne", &[end, 0, 0, 0]),
            auto(3, 2, end),
        ]
        .concat()
    }

    #[test]
    fn only_footnote_numbers_are_slots() {
        let u = hwp(3, 3, 8);
        let values = |u: &[u8]| Hwp::slots(u).unwrap().iter().map(|s| (s.head, s.value)).collect::<Vec<_>>();
        assert_eq!(values(&u), [(true, 3), (false, 3)]);
        assert_eq!(Hwp::set(&u, &[4, 4]).unwrap(), hwp(4, 4, 8));
        assert_eq!(Hwp::set(&u, &[4]), None);

        let x = |n: u32, f: u32| {
            format!(
                r#"<hp:p><hp:ctrl><hp:footNote number="{n}" suffixChar="41"><hp:autoNum num="{f}" numType="FOOTNOTE"/><hp:autoNum num="7" numType="PAGE"/></hp:footNote></hp:ctrl><hp:autoNum num="9" numType="FOOTNOTE"/><hp:endNote number="8"><hp:autoNum num="8" numType="ENDNOTE"/></hp:endNote></hp:p>"#
            )
        };
        let u = x(9, 9);
        assert_eq!(Hwpx::slots(&u).unwrap().iter().map(|s| (s.head, s.value)).collect::<Vec<_>>(), [(true, 9), (false, 9)]);
        assert_eq!(Hwpx::set(&u, &[10, 10]).unwrap(), x(10, 10));
        assert_eq!(Hwpx::set(&u, &[10, 10, 1]), None);
        assert_eq!(Hwpx::slots(&u.replace(r#"number="9""#, r#"number="09""#)), None);
    }

    /// 두 종류의 번호를 함께 바꾼 단위는 저마다 자기 칸만 되돌리고 심는다.
    #[test]
    fn each_kind_moves_its_own_numbers() {
        type End = HwpNums<true>;
        let u = hwp(3, 3, 8);
        assert_eq!(End::slots(&u).unwrap().iter().map(|s| (s.head, s.value)).collect::<Vec<_>>(), [(true, 8), (false, 8)]);
        assert_eq!(End::set(&u, &[9, 9]).unwrap(), hwp(3, 3, 9));
        let gates = gates::<HwpNotes>([(&u[..], &u[..])].into_iter());
        assert!(gates.of(NoteKind::Foot).ok && gates.of(NoteKind::End).ok);
        // 미주만 어긋난 원본: 각주의 판정은 그대로다.
        let odd = hwp(3, 3, 9);
        let apart = super::gates::<HwpNotes>([(&u[..], &odd[..])].into_iter());
        assert!(apart.of(NoteKind::Foot).ok && !apart.of(NoteKind::End).ok);

        let (both, r) = ([NoteKind::Foot, NoteKind::End], hwp(4, 4, 9));
        let (back, v) = all_back::<HwpNotes>(&r, Some(&gates), &both, 0).unwrap();
        assert_eq!(back, u);
        assert_eq!(plant::<HwpNotes>(back, &v).unwrap(), r);
        let (back, v) = all_back::<HwpNotes>(&r, Some(&gates), &[NoteKind::End], 0).unwrap();
        assert_eq!(back, hwp(4, 4, 8), "다시 매기지 않은 각주의 번호는 되돌리지 않는다");
        assert_eq!(v, [(NoteKind::End, vec![9, 9])]);
        assert_eq!(all_back::<HwpNotes>(&r, Some(&gates), &both, 1), None);
        assert_eq!(plant::<HwpNotes>(rec(66, 0, &[0; 24]), &v), Err("미주 번호"));

        let x = r#"<hp:p><hp:endNote number="8"><hp:autoNum num="8" numType="ENDNOTE"/><hp:autoNum num="3" numType="FOOTNOTE"/></hp:endNote><hp:footNote number="3"/></hp:p>"#;
        assert_eq!(HwpxNums::<true>::set(x, &[10, 10]).unwrap(), x.replace("\"8\"", "\"10\""));
        assert_eq!(Hwpx::set(x, &[4]).unwrap(), x.replace("footNote number=\"3\"", "footNote number=\"4\""));
    }

    #[test]
    fn the_gate_wants_one_number_per_note() {
        let ok = |o: &[u8], b: &[u8]| gate::<Hwp>([(o, b)].into_iter()).ok;
        let u = hwp(3, 3, 8);
        assert!(ok(&u, &u));
        // rhwp가 안의 번호를 제 셈으로 덮어써도 된다.
        assert!(ok(&u, &hwp(3, 1, 8)));
        assert!(!ok(&u, &hwp(4, 3, 8)), "머리 번호를 다르게 읽었다");
        assert!(!ok(&hwp(3, 2, 8), &u), "원본의 안과 머리가 다르다");
        assert!(!ok(&u, &rec(66, 0, &[0; 24])), "칸 수가 다르다");
    }
}
