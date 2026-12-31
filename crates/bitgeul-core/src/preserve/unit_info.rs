//! hwp 머리(`/DocInfo`)와 그림 묶음의 단위 검사. 병합(`hwp::merge_docinfo`, `bin_slots`)을 부르지 않고 O·R0'·R1·병합본의 풀린 레코드만 보고
//! 다시 판단한다.
//!
//! 번호(`Shift`): R1은 아무도 쓰지 않게 된 그림 묶음 기록을 빼고 뒤의 번호를 당긴다. 병합본은 받은 번호를 지킨다. R1의 기록마다 R0'에서 같은 기록을
//! 차례로 찾아 그 번호를, 찾지 못한 것(새 그림)은 마지막으로 찾은 것 뒤의 번호를 받은 번호로 본다. R1의 레코드가 적는 번호를 이것으로 바꾼 뒤에
//! 견준다. 병합본의 묶음 기록은 O의 앞에서부터 마지막으로 찾은 것까지와 R1의 새 기록이어야 한다.
//!
//! 병합본의 머리(`info_ok`)는 O의 차례로 따라간다:
//! - O의 레코드는 모두 그 차례로 바이트까지 그대로 있다. 다만 뒤의 묶음 기록은 위의 만큼 빠지고, ID_MAPPINGS의 수는 그 태그의 레코드가 늘거나 준
//!   만큼만 다르다(길이는 같다).
//! - O에 없는 레코드는 글꼴, 테두리·배경, 글자 모양, 탭, 문단 모양, 그림 묶음뿐이고 R1에 같은 바이트로 있다. 글꼴 말고는 O의 같은 태그가 모두
//!   지나간 뒤에 온다. 글꼴은 같은 언어의 O 글꼴이 모두 지나간 뒤다.
//!
//! 비운 그림(`emptied_ok`): O의 그림 스트림은 그것을 적은 기록이 모두 그림이고 O에서 저마다 쓰였으며 병합본에서는 아무도 쓰지 않을 때만 없어지거나
//! 빈 그림이 될 수 있다. 병합본에 그 스트림의 기록이 남아 있으면 빈 그림이고, 없으면 스트림도 없다. 쓰는 곳은 머리와 모든 구역의 레코드에서 센다. 동영상
//! 레코드나 문서 이력이 있거나, 그림 번호의 종류(0x8002)일 수 있는 두 바이트가 든 매개 변수 레코드가 그림을 가리키지 않는다고 할 수 없으면(`points_nowhere`) 비운
//! 그림을 받지 않는다.

use std::collections::HashSet;

use super::records::{inflate, parse_recs, Rec};

const COUNTS: u16 = 17;
const BIN: u16 = 18;
const FONT: u16 = 19;
const BORDER: u16 = 20;
const BULLET: u16 = 24;
const SHAPE: u16 = 76;
const OLE: u16 = 84;
const PICTURE: u16 = 85;
/// 늘 수 있는 태그.
const GROWS: [u16; 6] = [BIN, FONT, BORDER, 21, 22, 25];
/// ID_MAPPINGS의 칸마다 세는 태그(1~7은 언어마다의 글꼴).
const COUNTED: [u16; 15] = [BIN, FONT, FONT, FONT, FONT, FONT, FONT, FONT, BORDER, 21, 22, 23, BULLET, 25, 26];

struct Info<'a> {
    bytes: &'a [u8],
    recs: Vec<Rec>,
    /// 묶음 기록들(번호 차례).
    bins: Vec<&'a [u8]>,
}

impl<'a> Info<'a> {
    fn read(bytes: &'a [u8]) -> Option<Info<'a>> {
        let recs = parse_recs(bytes).ok()?;
        let bins = recs.iter().filter(|r| r.tag == BIN).map(|r| bytes.get(r.start..r.end)).collect::<Option<_>>()?;
        Some(Info { bytes, recs, bins })
    }

    fn rec(&self, i: usize) -> Option<&'a [u8]> {
        let r = self.recs.get(i)?;
        self.bytes.get(r.start..r.end)
    }

    /// ID_MAPPINGS의 수들.
    fn counts(&self) -> Option<Vec<i64>> {
        let r = self.recs.iter().find(|r| r.tag == COUNTS)?;
        Some(self.bytes.get(r.body..r.end)?.as_chunks::<4>().0.iter().map(|c| i64::from(u32::from_le_bytes(*c))).collect())
    }

    /// 글꼴 레코드마다의 언어.
    fn langs(&self) -> Option<Vec<usize>> {
        let of = self.counts()?.get(1..8)?.iter().enumerate().flat_map(|(l, n)| std::iter::repeat_n(l, usize::try_from(*n).unwrap_or(0))).collect::<Vec<_>>();
        (of.len() == self.recs.iter().filter(|r| r.tag == FONT).count()).then_some(of)
    }
}

/// 레코드가 적는 그림 번호의 (몸 안 자리, 번호). 글머리표만 한 바이트고 나머지는 두 바이트다.
fn picture(tag: u16, body: &[u8]) -> Option<(usize, usize)> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(*body.get(at..)?.first_chunk::<4>()?));
    let fill = |from: usize| {
        let kind = u32_at(from)?;
        if kind & 2 == 0 {
            return None;
        }
        let mut at = from + 4;
        if kind & 1 != 0 {
            at += 12;
        }
        if kind & 4 != 0 {
            let n = usize::try_from(u32_at(at + 17)?).ok()?;
            at = at.checked_add(21)?.checked_add(n.checked_mul(4)?)?;
            if n > 2 {
                at = at.checked_add(n.checked_mul(4)?)?;
            }
        }
        at.checked_add(4)
    };
    let at = match tag {
        BULLET if u32_at(14)? as i32 > 0 => return body.get(21).filter(|n| **n != 0).map(|n| (21, usize::from(*n))),
        BORDER => fill(32)?,
        SHAPE => {
            // 종류가 두 번 적힌 맨 바깥 개체는 네 바이트 뒤로 밀린다. 변환 행렬은 8바이트 수 여섯씩이고, 하나 뒤에 둘씩 이어진다.
            let from = if u32_at(0)? == u32_at(4)? { 8 } else { 4 } + 42;
            let pairs = usize::from(u16::from_le_bytes([*body.get(from)?, *body.get(from + 1)?]));
            fill(from + 2 + (1 + 2 * pairs) * 48 + 13)?
        }
        OLE => 12,
        PICTURE => 71,
        _ => return None,
    };
    let n = body.get(at..)?.first_chunk::<2>().map(|n| usize::from(u16::from_le_bytes(*n)))?;
    (n != 0).then_some((at, n))
}

/// R1의 번호를 받은 번호로 바꾸는 표(모듈 주석 "번호").
pub(super) struct Shift {
    /// R1의 번호마다 받은 번호.
    to: Vec<usize>,
    /// 병합본에 남아야 하는 O의 기록 수.
    kept: usize,
    /// R1의 머리가 O의 것과 같아 바꿀 번호가 없다. 끝에 채움이 붙어 풀지 못하는 머리도 있다.
    still: bool,
}

impl Shift {
    pub(super) fn of(o: &[u8], r0: &[u8], r: &[u8]) -> Option<Shift> {
        if r == o {
            return Some(Shift { to: Vec::new(), kept: 0, still: true });
        }
        let (r0, r) = (Info::read(r0)?, Info::read(r)?);
        let (mut to, mut kept, mut new) = (Vec::new(), 0, 0);
        for b in &r.bins {
            match (kept..r0.bins.len()).find(|k| new == 0 && r0.bins[*k] == *b) {
                Some(k) => kept = k + 1,
                None => new += 1,
            }
            to.push(kept + new);
        }
        Some(Shift { to, kept, still: false })
    }

    /// `r`의 레코드가 적는 번호를 바꾼 것.
    pub(super) fn apply(&self, r: &[u8]) -> Option<Vec<u8>> {
        let mut out = r.to_vec();
        if self.still {
            return Some(out);
        }
        for rec in parse_recs(r).ok()? {
            let Some((at, n)) = picture(rec.tag, r.get(rec.body..rec.end)?) else { continue };
            let Some(to) = self.to.get(n - 1) else { continue };
            let [low, high, ..] = to.to_le_bytes();
            *out.get_mut(rec.body + at)? = low;
            if rec.tag != BULLET {
                *out.get_mut(rec.body + at + 1)? = high;
            }
        }
        Some(out)
    }
}

/// 병합본의 머리 `x`가 O의 것 `o`에서 위의 만큼만 달라졌는가. `r`은 번호를 바꾼 R1의 머리다.
pub(super) fn info_ok(o: &[u8], r: &[u8], x: &[u8], shift: &Shift) -> bool {
    o == x || !shift.still && judge(o, r, x, shift).unwrap_or(false)
}

fn judge(o: &[u8], r: &[u8], x: &[u8], shift: &Shift) -> Option<bool> {
    let (o, r, x) = (Info::read(o)?, Info::read(r)?, Info::read(x)?);
    let new = shift.to.iter().zip(&r.bins).filter(|(n, _)| **n > shift.kept).map(|(_, b)| b);
    if !o.bins.get(..shift.kept)?.iter().chain(new).eq(&x.bins) {
        return Some(false);
    }
    // 레코드마다의 무리: 태그와, 글꼴이면 언어.
    let groups = |v: &Info<'_>| {
        let mut langs = v.langs()?.into_iter();
        Some(v.recs.iter().map(|r| (r.tag, if r.tag == FONT { langs.next() } else { None })).collect::<Vec<_>>())
    };
    let (group_o, group_x) = (groups(&o)?, groups(&x)?);
    // O의 레코드 `i`가 빠진 묶음 기록인가.
    let gone = |i: usize| o.recs[i].tag == BIN && o.recs[..i].iter().filter(|r| r.tag == BIN).count() >= shift.kept;
    let count = |v: &Info<'_>, tag: u16| i64::try_from(v.recs.iter().filter(|r| r.tag == tag).count()).unwrap_or(i64::MAX);
    let mut k = 0;
    for i in (0..o.recs.len()).filter(|i| !gone(*i)) {
        // O의 다음 레코드가 나올 때까지 늘어난 것을 지난다.
        while !(k < x.recs.len() && follows((&o, i), (&x, k))?) {
            let left = (i..o.recs.len()).any(|j| Some(&group_o[j]) == group_x.get(k) && !gone(j));
            if left || !grown(&x, k, &r)? {
                return Some(false);
            }
            k += 1;
        }
        k += 1;
    }
    while k < x.recs.len() {
        if !grown(&x, k, &r)? {
            return Some(false);
        }
        k += 1;
    }
    // 수: 늘거나 준 레코드만큼. 글꼴은 언어마다 줄지 않고 더한 것이 늘어난 레코드와 같다.
    let (was, now) = (o.counts()?, x.counts()?);
    let moved = |tag: u16| count(&x, tag) - count(&o, tag);
    let fonts: i64 = was.iter().zip(&now).skip(1).take(7).map(|(a, b)| b - a).sum();
    let each = was.iter().zip(&now).enumerate().all(|(i, (a, b))| match COUNTED.get(i) {
        Some(&FONT) => b >= a,
        Some(tag) => b - a == moved(*tag),
        None => a == b,
    });
    Some(was.len() == now.len() && each && fonts == moved(FONT))
}

/// 병합본의 레코드 `k`가 O의 레코드 `i`인가(수는 모듈 주석대로).
fn follows((o, i): (&Info<'_>, usize), (x, k): (&Info<'_>, usize)) -> Option<bool> {
    let (a, b) = (o.recs.get(i)?, x.recs.get(k)?);
    if a.tag == COUNTS && b.tag == COUNTS {
        return Some(a.level == b.level && a.end - a.start == b.end - b.start);
    }
    Some(o.rec(i)? == x.rec(k)?)
}

/// 병합본의 레코드 `k`가 R1에서 온, 늘 수 있는 것인가.
fn grown(x: &Info<'_>, k: usize, r: &Info<'_>) -> Option<bool> {
    let Some(rec) = x.recs.get(k) else { return Some(false) };
    let new = x.rec(k)?;
    Some(GROWS.contains(&rec.tag) && (0..r.recs.len()).any(|j| r.recs[j].tag == rec.tag && r.rec(j) == Some(new)))
}

/// 매개 변수 레코드를 끝까지 읽어 그림 번호가 모두 0(그림 없음)이면 `Some`. 두 바이트씩 센다. 묶음의 머리는 셋(번호, 수, 빈 값), 목록의 머리는
/// 둘(수, 빈 값)이고, 묶음의 항목만 값 앞에 번호가 있다. 모르는 종류가 있거나 끝이 맞지 않으면 `None`.
fn points_nowhere(b: &[u8]) -> Option<()> {
    let (v, []) = b.as_chunks::<2>() else { return None };
    let get = |at: usize| v.get(at).map(|c| u16::from_le_bytes(*c));
    // 아직 읽을 항목 수와, 그 항목에 번호가 있는가.
    let mut left = vec![(get(1)?, true)];
    let mut at = 3;
    while let Some((n, named)) = left.last_mut() {
        if *n == 0 {
            left.pop();
            continue;
        }
        *n -= 1;
        at += if *named { 2 } else { 1 };
        match get(at - 1)? {
            0x8000 => {
                left.push((get(at + 1)?, true));
                at += 3;
            }
            0x8001 => {
                left.push((get(at)?, false));
                at += 2;
            }
            0x8002 if get(at)? == 0 => at += 1,
            1 => at += 1 + usize::from(get(at)?),
            2..=9 => at += 2,
            _ => return None,
        }
    }
    (at == v.len()).then_some(())
}

/// 파일 하나의 묶음 기록과 그것을 쓰는 번호들.
pub(super) struct Uses {
    /// 기록마다 (속성, 스트림 번호).
    bins: Vec<(u16, u32)>,
    /// 모두 알 수 없으면 `None`.
    used: Option<HashSet<usize>>,
}

impl Uses {
    /// 풀린 머리와 구역들에서 읽는다. `past`는 문서 이력이 있는가다.
    pub(super) fn read(info: &[u8], sections: &[Vec<u8>], past: bool) -> Option<Uses> {
        let recs = parse_recs(info).ok()?;
        let bins = recs.iter().filter(|r| r.tag == BIN).map(|r| {
            let [a, b, id @ ..] = info.get(r.body..r.end)? else { return None };
            Some((u16::from_le_bytes([*a, *b]), id.first_chunk::<2>().map_or(0, |v| u32::from(u16::from_le_bytes(*v)))))
        });
        let mut used = HashSet::new();
        let mut read = |b: &[u8]| {
            for r in parse_recs(b).ok()? {
                let body = b.get(r.body..r.end)?;
                if r.tag == 98 {
                    return None;
                }
                if matches!(r.tag, 27 | 87) && body.chunks(2).any(|v| v == [0x02, 0x80]) {
                    points_nowhere(body)?;
                }
                used.extend(picture(r.tag, body).map(|p| p.1));
            }
            Some(())
        };
        let all = std::iter::once(info).chain(sections.iter().map(Vec::as_slice)).try_for_each(&mut read);
        Some(Uses { bins: bins.collect::<Option<_>>()?, used: all.filter(|()| !past).map(|()| used) })
    }

    #[cfg(test)]
    pub(super) fn used_for_test(&self) -> Option<Vec<usize>> {
        let mut out: Vec<usize> = self.used.as_ref()?.iter().copied().collect();
        out.sort_unstable();
        Some(out)
    }

    /// 스트림 `id`를 적은 기록들의 (순번, 속성). 바깥 파일을 잇는 기록(종류 0)에는 스트림이 없다.
    fn of(&self, id: u32) -> Vec<(usize, u16)> {
        self.bins.iter().enumerate().filter(|(_, b)| b.0 & 0xf != 0 && b.1 == id).map(|(i, b)| (i + 1, b.0)).collect()
    }

    /// 스트림 `id`를 적은 기록이 있는가.
    pub(super) fn names(&self, id: u32) -> bool {
        !self.of(id).is_empty()
    }
}

/// O의 그림 스트림 `id`가 병합본에서 `now`가 된 것이 비운 그림인가(모듈 주석 "비운 그림"). `packed`는 문서가 스트림을 압축하는가다.
pub(super) fn emptied_ok(id: u32, now: Option<&[u8]>, o: &Uses, x: &Uses, packed: bool) -> bool {
    let (Some(was), Some(is)) = (&o.used, &x.used) else { return false };
    let (had, has) = (o.of(id), x.of(id));
    let free = !had.is_empty() && had.iter().all(|(n, attr)| attr & 0xf == 1 && was.contains(n)) && has.iter().all(|(n, _)| !is.contains(n));
    free && match (has.first(), now) {
        (None, None) => true,
        (Some((_, attr)), Some(b)) => {
            let blank = super::bin_slots::BLANK;
            match attr >> 4 & 3 {
                0 if !packed => b == blank,
                0 | 1 => inflate(b).is_ok_and(|b| b == blank),
                _ => b == blank,
            }
        }
        _ => false,
    }
}
