//! hwp에서 지운 그림의 자리.
//!
//! rhwp는 저장 사본에서 아무도 쓰지 않게 된 그림 묶음 기록(BIN_DATA)을 빼고 뒤 묶음의 번호를 당긴다. 그대로 받으면 손대지 않은 문단의 그림
//! 번호까지 달라져, 통째로 다시 쓸 수 없는 문단이 든 문서는 저장할 수 없다. 그래서 병합은 R1의 번호를 받은 번호로 되돌린 뒤 시작한다
//! (`Slots`): 뒤에 쓰는 묶음이 있는 빈자리에는 받은 기록을 남기고, 뒤에 아무것도 없는 빈자리는 기록도 뺀다. 새 그림은 그 뒤에 온다.
//!
//! 지운 그림의 바이트는 저장본에 남기지 않는다(`vacated`): 받은 파일에서 그림으로 쓰였고 저장본에서는 아무도 쓰지 않는 스트림만이다. 기록이 남는
//! 자리의 스트림은 빈 그림(`BLANK`)으로 갈고, 기록을 뺀 것은 스트림도 없앤다. 받을 때부터 아무도 쓰지 않던 것, 같은 스트림을 쓰는 다른 기록이
//! 있는 것, OLE 개체는 그대로 둔다. 쓰임은 문서 정보와 모든 구역의 레코드를 훑어 센다(바탕쪽과 메모의 글도 구역 안에 있다). 하나라도 풀지
//! 못하거나, 여기서 세지 않는 곳(동영상, 매개 변수, 문서 이력)에 그림 번호가 있을 수 있으면 아무것도 빼지 않는다.

use std::collections::BTreeSet;

use super::records::{parse_recs, Rec};
use super::PreserveError;

const TAG_ID_MAPPINGS: u16 = 17;
const TAG_BIN_DATA: u16 = 18;
const TAG_BORDER_FILL: u16 = 20;
const TAG_BULLET: u16 = 24;
const TAG_SHAPE_COMPONENT: u16 = 76;
const TAG_OLE: u16 = 84;
const TAG_PICTURE: u16 = 85;
const TAG_VIDEO: u16 = 98;
/// 매개 변수 묶음을 담는 레코드(문서와 컨트롤의 임의 자료).
const TAG_PARAMS: [u16; 2] = [27, 87];
/// 매개 변수에서 그림 번호인 값의 종류.
const PARAM_BIN: u16 = 0x8002;

/// 빈자리에 두는 1×1 투명 PNG.
pub(super) const BLANK: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\x0bIDATx\xdac`\x00\x02\x00\x00\x05\x00\x01\xe9\xfa\xdc\xd8\x00\x00\x00\x00IEND\xaeB`\x82";

fn word(body: &[u8], at: usize) -> Option<u32> {
    body.get(at..)?.first_chunk::<4>().map(|c| u32::from_le_bytes(*c))
}

/// 채우기가 `at`에서 시작할 때 그림 번호의 자리. 채우기는 종류 4 뒤에 단색, 그러데이션, 그림 차례로 있다.
fn filled(body: &[u8], at: usize) -> Option<usize> {
    let kind = word(body, at)?;
    let mut at = at + 4 + if kind & 1 != 0 { 12 } else { 0 };
    if kind & 4 != 0 {
        let colors = word(body, at + 17)? as usize;
        at = colors.checked_mul(if colors > 2 { 8 } else { 4 })?.checked_add(at + 21)?;
    }
    // 놓는 법, 밝기, 대비, 효과 뒤.
    (kind & 2 != 0).then_some(at + 4)
}

/// 레코드가 적는 그림 묶음 번호의 (몸 안 자리, 바이트 수). 없으면 `None`.
fn number_at(tag: u16, body: &[u8]) -> Option<(usize, usize)> {
    let (at, len) = match tag {
        // 속성 2, 네 변과 대각선 6씩.
        TAG_BORDER_FILL => (filled(body, 32)?, 2),
        // 문단 머리 12, 글자 2, 그림 여부 4, 그림 값 4의 마지막 바이트.
        TAG_BULLET => (word(body, 14).filter(|k| k.cast_signed() > 0).map(|_| 21)?, 1),
        // 개체 종류 4(맨 바깥은 두 번), 속성 42, 변환 행렬(수 2, 옮김 48, 쌍마다 96), 선 13.
        TAG_SHAPE_COMPONENT => {
            let head = if body.get(..4)? == body.get(4..8)? { 50 } else { 46 };
            let pairs = usize::from(u16::from_le_bytes(*body.get(head..)?.first_chunk::<2>()?));
            (filled(body, head + 2 + 48 + pairs * 96 + 13)?, 2)
        }
        TAG_OLE => (12, 2),
        // 선 12, 꼭짓점 32, 자르기 16, 여백 8, 밝기, 대비, 효과.
        TAG_PICTURE => (71, 2),
        _ => return None,
    };
    let v = number(body.get(at..at + len)?);
    (v != 0).then_some((at, len))
}

fn number(b: &[u8]) -> usize {
    b.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b))
}

fn bins<'a>(b: &'a [u8], recs: &[Rec]) -> Vec<&'a [u8]> {
    recs.iter().filter(|r| r.tag == TAG_BIN_DATA).map(|r| &b[r.start..r.end]).collect()
}

/// R1의 번호를 되돌리는 표.
pub(super) struct Slots {
    /// R1의 번호(1부터)마다 저장본의 번호.
    to: Vec<usize>,
    /// 저장본에 남는 R0'의 묶음 수. 새 묶음은 그 뒤에 온다.
    kept: usize,
}

impl Slots {
    /// 문서 정보 R0'와 R1을 견준다. 번호가 그대로면 `None`.
    pub(super) fn of(r0: &[u8], r1: &[u8]) -> Result<Option<Slots>, PreserveError> {
        let (r0r, r1r) = (parse_recs(r0)?, parse_recs(r1)?);
        let (was, now) = (bins(r0, &r0r), bins(r1, &r1r));
        let mut to = Vec::with_capacity(now.len());
        let mut kept = 0;
        for b in &now {
            let Some(k) = was[kept..].iter().position(|x| x == b) else { break };
            kept += k + 1;
            to.push(kept);
        }
        let new = now.len() - to.len();
        to.extend((1..=new).map(|n| kept + n));
        Ok((!to.iter().copied().eq(1..=now.len())).then_some(Slots { to, kept }))
    }

    /// 레코드 하나의 번호를 되돌린다.
    fn put_back(&self, rec: &mut [u8], tag: u16, body: usize) {
        let Some((at, len)) = number_at(tag, &rec[body..]) else { return };
        let at = &mut rec[body + at..body + at + len];
        if let Some(n) = self.to.get(number(at) - 1) {
            at.copy_from_slice(&n.to_le_bytes()[..len]);
        }
    }

    /// 구역의 레코드들.
    pub(super) fn body(&self, r1: &[u8]) -> Result<Vec<u8>, PreserveError> {
        let mut out = r1.to_vec();
        for r in parse_recs(r1)? {
            self.put_back(&mut out[r.start..r.end], r.tag, r.body - r.start);
        }
        Ok(out)
    }

    /// 문서 정보 R1: 빈자리의 기록을 R0'에서 도로 넣고 번호를 되돌린다. rhwp는 번호를 옮긴 테두리와 글머리표를 모형으로 다시 쓰므로(그림과 함께 든
    /// 다른 채우기를 잃는다), 번호만 옮긴 것이면 R0'의 레코드를 그대로 쓴다.
    pub(super) fn info(&self, r0: &[u8], r1: &[u8]) -> Result<Vec<u8>, PreserveError> {
        let (r0r, r1r) = (parse_recs(r0)?, parse_recs(r1)?);
        let was = bins(r0, &r0r);
        let mut out = Vec::with_capacity(r0.len().max(r1.len()));
        let mut first = true;
        for (i, r) in r1r.iter().enumerate() {
            let mut rec = r1[r.start..r.end].to_vec();
            let head = r.body - r.start;
            match r.tag {
                TAG_BIN_DATA => {
                    if std::mem::take(&mut first) {
                        was[..self.kept].iter().for_each(|b| out.extend_from_slice(b));
                    }
                    let nth = r1r[..i].iter().filter(|x| x.tag == TAG_BIN_DATA).count();
                    if self.to[nth] <= self.kept {
                        continue;
                    }
                }
                TAG_ID_MAPPINGS => {
                    let n = self.to.last().copied().unwrap_or(0);
                    if let Some(count) = rec.get_mut(head..head + 4) {
                        count.copy_from_slice(&u32::try_from(n).map_err(|_| PreserveError::HeaderChanged)?.to_le_bytes());
                    }
                }
                TAG_BORDER_FILL | TAG_BULLET => {
                    self.put_back(&mut rec, r.tag, head);
                    let nth = r1r[..i].iter().filter(|x| x.tag == r.tag).count();
                    if let Some(old) = r0r.iter().filter(|x| x.tag == r.tag).nth(nth).filter(|_| rec != r1[r.start..r.end]) {
                        // 앞의 것(테두리의 선, 글머리표의 문단 머리와 글자)과 번호가 같다.
                        let seen = |body: &[u8]| {
                            let (at, len) = number_at(r.tag, body)?;
                            Some((body[..if r.tag == TAG_BULLET { at } else { 32 }].to_vec(), number(&body[at..at + len])))
                        };
                        if seen(&r0[old.body..old.end]) == seen(&rec[head..]) {
                            rec = r0[old.start..old.end].to_vec();
                        }
                    }
                }
                _ => {}
            }
            out.extend_from_slice(&rec);
        }
        Ok(out)
    }
}

/// 매개 변수의 글을 앞에서부터 읽는다. 묶음은 번호, 항목 수, 빈 값 뒤에 항목(번호, 종류, 값)이 온다.
struct Params<'a>(&'a [u8]);

impl Params<'_> {
    /// 끝까지 꼭 맞게 읽었고 그림을 가리키는 값(0이 아닌 그림 번호)이 없는가.
    fn no_picture(b: &[u8]) -> bool {
        let mut p = Params(b);
        p.set(8).is_some() && p.0.is_empty()
    }

    fn half(&mut self) -> Option<u16> {
        let (v, rest) = self.0.split_first_chunk::<2>()?;
        self.0 = rest;
        Some(u16::from_le_bytes(*v))
    }

    fn set(&mut self, depth: u8) -> Option<()> {
        let (_, count, _) = (self.half()?, self.half()?, self.half()?);
        (0..count).try_for_each(|_| self.half().and_then(|_| self.value(depth)))
    }

    fn value(&mut self, depth: u8) -> Option<()> {
        let skip = match self.half()? {
            0x8000 => return self.set(depth.checked_sub(1)?),
            0x8001 => {
                let (count, _) = (self.half()?, self.half()?);
                let depth = depth.checked_sub(1)?;
                return (0..count).try_for_each(|_| self.value(depth));
            }
            PARAM_BIN if self.0.starts_with(&[0, 0]) => 2,
            1 => 2 * usize::from(self.half()?),
            2..=9 => 4,
            _ => return None,
        };
        self.0 = self.0.get(skip..)?;
        Some(())
    }
}

/// 문서 정보와 구역들이 쓰는 그림 번호. 모두 알 수 없으면 `None`.
fn used<'a>(streams: impl Iterator<Item = &'a [u8]>) -> Option<BTreeSet<usize>> {
    let mut out = BTreeSet::new();
    for b in streams {
        for r in parse_recs(b).ok()? {
            let body = &b[r.body..r.end];
            let may_point = TAG_PARAMS.contains(&r.tag) && body.as_chunks::<2>().0.contains(&PARAM_BIN.to_le_bytes());
            if r.tag == TAG_VIDEO || may_point && !Params::no_picture(body) {
                return None;
            }
            out.extend(number_at(r.tag, body).map(|(at, len)| number(&body[at..at + len])));
        }
    }
    Some(out)
}

/// 묶음 기록이 가리키는 스트림의 이름(대문자)과 그림인가. 바깥 파일을 잇는 기록이면 `None`.
fn stream_of(rec: &[u8]) -> Option<(String, bool)> {
    let body = &rec[parse_recs(rec).ok()?.first()?.body..];
    let units: Vec<u16> = body.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let [attr, id, len, ext @ ..] = &units[..] else { return None };
    let name = format!("/BinData/BIN{id:04X}.{}", String::from_utf16_lossy(ext.get(..usize::from(*len))?)).to_uppercase();
    matches!(attr & 0xf, 1 | 2).then_some((name, attr & 0xf == 1))
}

/// 저장본에서 비울 스트림.
#[derive(Debug, PartialEq)]
pub(super) struct Vacated {
    /// 이름(대문자).
    pub name: String,
    /// 기록이 남아 빈 그림으로 갈 것이면, 그 기록이 내용을 압축하는 법(0이면 문서를 따르고 1이면 늘, 2면 하지 않는다).
    pub slot: Option<u8>,
}

/// 받은 파일(문서 정보, 구역들)과 저장본에서 비울 스트림들을 고른다.
pub(super) fn vacated(o: (&[u8], &[Vec<u8>]), x: (&[u8], &[Vec<u8>])) -> Vec<Vacated> {
    let of = |(info, body): (&[u8], &[Vec<u8>])| used(std::iter::once(info).chain(body.iter().map(Vec::as_slice)).collect::<Vec<_>>().into_iter());
    let (Some(was), Some(now), Ok(or), Ok(xr)) = (of(o), of(x), parse_recs(o.0), parse_recs(x.0)) else { return Vec::new() };
    let (had, has) = (bins(o.0, &or), bins(x.0, &xr));
    // 저장본의 같은 번호는 새 그림의 기록일 수 있다.
    let gone = |i: usize| was.contains(&(i + 1)) && !(has.get(i) == had.get(i) && now.contains(&(i + 1)));
    let mut out: Vec<Vacated> = Vec::new();
    for (i, rec) in had.iter().enumerate().filter(|(i, _)| gone(*i)) {
        let Some((stream, true)) = stream_of(rec) else { continue };
        let same = |b: &&[u8]| stream_of(b).is_some_and(|s| s.0 == stream);
        let shared = had.iter().enumerate().any(|(k, b)| same(b) && !gone(k)) || has.iter().enumerate().any(|(k, b)| same(b) && now.contains(&(k + 1)));
        if !shared && !had[..i].iter().any(same) {
            let slot = has.iter().find(|b| same(b)).and_then(|b| b.get(parse_recs(b).ok()?.first()?.body)).map(|attr| attr >> 4 & 3);
            out.push(Vacated { name: stream, slot });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::unit_info::{emptied_ok, Uses};
    use super::*;

    fn rec(tag: u16, body: &[u8]) -> Vec<u8> {
        let head = u32::from(tag) | u32::try_from(body.len()).unwrap() << 20;
        [&head.to_le_bytes(), body].concat()
    }

    /// 그림을 채운 채우기: 그러데이션의 색 수(0이면 없음), 단색인가.
    fn fill(n: u16, colors: usize, plain: bool) -> Vec<u8> {
        let kind = 2 | u32::from(plain) | if colors > 0 { 4 } else { 0 };
        let mut b = kind.to_le_bytes().to_vec();
        b.extend(vec![9; if plain { 12 } else { 0 }]);
        if colors > 0 {
            b.extend([9; 17]);
            b.extend(u32::try_from(colors).unwrap().to_le_bytes());
            b.extend(vec![9; colors * if colors > 2 { 8 } else { 4 }]);
        }
        b.extend([5, 0, 0, 0]);
        b.extend(n.to_le_bytes());
        b
    }

    fn shape(n: u16, pairs: u16, outer: bool, colors: usize) -> Vec<u8> {
        let mut b = b"cer$".repeat(if outer { 2 } else { 1 });
        b.extend([7; 42]);
        b.extend(pairs.to_le_bytes());
        b.extend(vec![7; 48 + 96 * usize::from(pairs) + 13]);
        b.extend(fill(n, colors, true));
        b
    }

    fn bullet(n: u8) -> Vec<u8> {
        [&[7; 14][..], &1u32.to_le_bytes(), &[0, 0, 0, n], &[0; 2]].concat()
    }

    fn picture(n: u16) -> Vec<u8> {
        [&[7; 71][..], &n.to_le_bytes(), &[0; 5]].concat()
    }

    /// 그림 번호는 테두리·배경, 글머리표, 개체의 채우기(그러데이션이 함께 있어도), 그림, OLE에서 읽는다. 병합과 검사가 따로 읽어도 같다.
    #[test]
    fn every_place_that_uses_a_picture_is_read() {
        let border = |n, colors, plain| [&[7; 32][..], &fill(n, colors, plain)].concat();
        let all = [
            (TAG_BORDER_FILL, border(3, 0, false), 3),
            (TAG_BORDER_FILL, border(300, 2, true), 300),
            (TAG_BORDER_FILL, border(4, 5, false), 4),
            (TAG_BULLET, bullet(7), 7),
            (TAG_SHAPE_COMPONENT, shape(5, 1, true, 0), 5),
            (TAG_SHAPE_COMPONENT, shape(6, 3, false, 3), 6),
            (TAG_PICTURE, picture(8), 8),
            (TAG_OLE, [&[7; 12][..], &[9, 0], &[0; 8]].concat(), 9),
        ];
        for (tag, body, n) in all {
            let b = rec(tag, &body);
            assert_eq!(used([&b[..]].into_iter()), Some(BTreeSet::from([n])), "{tag}");
            let info = rec(TAG_BIN_DATA, &[1, 0, 1, 0]);
            assert_eq!(Uses::read(&info, &[b], false).unwrap().used_for_test(), Some(vec![n]), "{tag}");
        }
        // 그림이 아닌 채우기와 글머리표.
        let none = [rec(TAG_BORDER_FILL, &[&[7; 32][..], &1u32.to_le_bytes(), &[9; 12]].concat()), rec(TAG_BULLET, &[0; 25])].concat();
        assert_eq!(used([&none[..]].into_iter()), Some(BTreeSet::new()));
        assert_eq!(Uses::read(&[], &[none], false).unwrap().used_for_test(), Some(vec![]));
    }

    /// 읽지 않는 곳에 그림 번호가 있을 수 있으면 아무것도 비우지 않고, 비운 것을 받지도 않는다.
    #[test]
    fn an_unread_place_keeps_every_picture() {
        let name: Vec<u8> = [1u16, 1, 3, b'p'.into(), b'n'.into(), b'g'.into()].iter().flat_map(|v| v.to_le_bytes()).collect();
        let info = rec(TAG_BIN_DATA, &name);
        let last = || vec![Vacated { name: "/BINDATA/BIN0001.PNG".into(), slot: None }];
        let try_with = |more: Vec<u8>, past: bool| {
            let (was, now) = (vec![[rec(TAG_PICTURE, &picture(1)), more.clone()].concat()], vec![more]);
            let got = vacated((&info, &was), (&[], &now));
            let (o, x) = (Uses::read(&info, &was, past).unwrap(), Uses::read(&[], &now, past).unwrap());
            (got, emptied_ok(1, None, &o, &x, true))
        };
        assert_eq!(try_with(Vec::new(), false), (last(), true));
        assert_eq!(try_with(rec(TAG_VIDEO, &[0; 8]), false), (Vec::new(), false));
        assert!(!try_with(Vec::new(), true).1, "문서 이력");
        // 매개 변수 묶음(번호, 수, 빈 값)의 항목(번호, 종류, 값): 글, 수, 목록, 안쪽 묶음 뒤의 그림 번호 `n`.
        let params = |n: u16| {
            let inner = [0x266, 3, 0, 1, 1, 2, 0x8002, 0x8002, 2, 5, 9, 0, 3, 0x8002, n];
            let all = [&[0x21b, 2, 0, 1, 0x8001, 2, 0, 5, 7, 0, 5, 8, 0, 2, 0x8000][..], &inner].concat();
            all.iter().flat_map(|v: &u16| v.to_le_bytes()).collect::<Vec<_>>()
        };
        for tag in TAG_PARAMS {
            let keep = || (Vec::new(), false);
            assert_eq!(try_with(rec(tag, &params(0)), false), (last(), true), "{tag}: 그림 없음");
            assert_eq!(try_with(rec(tag, &params(2)), false), keep(), "{tag}: 다른 그림");
            assert_eq!(try_with(rec(tag, &params(1)), false), keep(), "{tag}: 이 그림");
            assert_eq!(try_with(rec(tag, &[params(0), vec![0, 0]].concat()), false), keep(), "{tag}: 끝이 맞지 않음");
            assert_eq!(try_with(rec(tag, &params(0)[..params(0).len() - 2]), false), keep(), "{tag}: 모자람");
            assert_eq!(try_with(rec(tag, &[1, 0, 2, 0]), false), (last(), true), "{tag}: 그림 번호가 없는 것");
        }
    }
}
