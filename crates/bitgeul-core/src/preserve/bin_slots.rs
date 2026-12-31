//! hwp에서 지운 그림의 자리.
//!
//! rhwp는 저장 사본에서 아무도 쓰지 않게 된 그림 묶음 기록(BIN_DATA)을 빼고 뒤 묶음의 번호를 당긴다. 그대로 받으면 손대지 않은 문단의 그림
//! 번호까지 달라져, 통째로 다시 쓸 수 없는 문단이 든 문서는 저장할 수 없다. 그래서 병합은 R1의 번호를 받은 번호로 되돌린 뒤 시작한다
//! (`Slots`): 뒤에 쓰는 묶음이 있는 빈자리에는 받은 기록을 남기고, 뒤에 아무것도 없는 빈자리는 기록도 뺀다. 새 그림은 그 뒤에 온다.

use super::records::{parse_recs, Rec};
use super::PreserveError;

const TAG_ID_MAPPINGS: u16 = 17;
const TAG_BIN_DATA: u16 = 18;
const TAG_BORDER_FILL: u16 = 20;
const TAG_BULLET: u16 = 24;
const TAG_SHAPE_COMPONENT: u16 = 76;
const TAG_OLE: u16 = 84;
const TAG_PICTURE: u16 = 85;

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
