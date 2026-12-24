//! 답 검증: 모델의 답 글(JSON)을 [`SuggestChange`] 목록으로 바꾼다. 문서는 건드리지 않는다.
//!
//! - 답이 제안 형식(JSON 스키마)에 안 맞으면 `AI_REFUSED`.
//! - 변경마다: 자리표를 되돌리고(보낸 적 없는 자리표면 버림) → 번호표가 보낸 **고칠 문단(target)**을 가리키고 →
//!   `find`가 그 문단 원래 글에 **정확히 한 번**(겹쳐 세기) 나오고 → 그 범위가 고른 범위 안이고 → `replace`에
//!   줄바꿈이 없고 → `find`가 글자 묶음을 가르지 않고 → 앞서 받은 변경과 겹치지 않으면 받는다. 하나라도 어긋나면 **그 변경만** 버린다.
//! - 버린 수를 센다. 모두 버렸으면 `AI_NOT_FOUND`, 처음부터 비었으면(고칠 것이 없다는 답) `note`만 준다.
//! - 한도: 변경은 앞에서부터 [`MAX_CHANGES`]개까지만 보고, `find`·`replace`가 [`MAX_TEXT`]자를 넘으면 버린다.
//!   `reason`·`note`는 [`MAX_NOTE`]자에서 자른다.

use serde::Deserialize;

use super::context::Context;
use super::mask::{self, Mapping};
use super::SuggestChange;
use crate::protocol::ErrorCode;

pub const MAX_CHANGES: usize = 50;
pub const MAX_TEXT: usize = 4000;
pub const MAX_NOTE: usize = 1000;

/// 제안 형식(구조화 출력 스키마). 요청의 `output_config.format.schema`로 보낸다.
pub fn schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "changes": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "paragraph": { "type": "string" },
                        "find": { "type": "string" },
                        "replace": { "type": "string" },
                        "reason": { "type": "string" }
                    },
                    "required": ["paragraph", "find", "replace", "reason"],
                    "additionalProperties": false
                }
            },
            "note": { "type": "string" }
        },
        "required": ["changes", "note"],
        "additionalProperties": false
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    changes: Vec<RawChange>,
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChange {
    paragraph: String,
    find: String,
    replace: String,
    reason: String,
}

/// 검증한 답.
pub struct Checked {
    /// 받은 변경(문서 차례).
    pub changes: Vec<SuggestChange>,
    pub note: String,
    /// 버린 변경의 수([`MAX_CHANGES`]를 넘어 보지 않은 것도 센다).
    pub dropped: u32,
}

/// 답 글을 검증한다.
pub fn check(answer: &str, ctx: &Context, mapping: &Mapping) -> Result<Checked, ErrorCode> {
    let reply: Reply = serde_json::from_str(answer.trim()).map_err(|_| ErrorCode::AiRefused)?;
    let total = reply.changes.len();
    // 받은 변경: (보낸 문단 차례, 시작, 끝, 변경).
    let mut kept: Vec<(usize, u32, u32, SuggestChange)> = Vec::new();
    for raw in reply.changes.into_iter().take(MAX_CHANGES) {
        if let Some(c) = one(raw, ctx, mapping) {
            let overlaps = kept.iter().any(|(k, a, b, _)| *k == c.0 && c.1 < *b && *a < c.2);
            if !overlaps {
                kept.push(c);
            }
        }
    }
    if kept.is_empty() && total > 0 {
        return Err(ErrorCode::AiNotFound);
    }
    kept.sort_by_key(|(k, a, _, _)| (*k, *a));
    let note = mask::unmask(mapping, &reply.note).unwrap_or_default();
    Ok(Checked {
        dropped: u32::try_from(total - kept.len()).unwrap_or(u32::MAX),
        changes: kept.into_iter().map(|(_, _, _, c)| c).collect(),
        note: cut(&note, MAX_NOTE),
    })
}

fn one(raw: RawChange, ctx: &Context, mapping: &Mapping) -> Option<(usize, u32, u32, SuggestChange)> {
    if raw.find.chars().count() > MAX_TEXT || raw.replace.chars().count() > MAX_TEXT {
        return None;
    }
    let find = mask::unmask(mapping, &raw.find).ok()?;
    let replace = mask::unmask(mapping, &raw.replace).ok()?;
    let reason = mask::unmask(mapping, &raw.reason).unwrap_or_default();
    if find.is_empty() || find == replace || replace.contains(['\n', '\r']) {
        return None;
    }
    let k = ctx.sent.iter().position(|s| s.label == raw.paragraph)?;
    let sent = &ctx.sent[k];
    if !sent.target {
        return None;
    }
    let byte = exactly_once(&sent.text, &find)?;
    let start = sent.text[..byte].chars().count() as u32;
    let end = start + find.chars().count() as u32;
    let (a, b) = sent.sel?;
    if start < a || end > b {
        return None;
    }
    let edits = super::edits::edits(&sent.at, &sent.text, start, end, &replace)?;
    let change = SuggestChange {
        start: sent.at.pos(start),
        end: sent.at.pos(end),
        find,
        replace,
        reason: cut(&reason, MAX_NOTE),
        edits,
    };
    Some((k, start, end, change))
}

/// `needle`이 `hay`에 (겹쳐 세어) 정확히 한 번 나오면 그 바이트 자리.
fn exactly_once(hay: &str, needle: &str) -> Option<usize> {
    let mut found = None;
    let mut from = 0;
    while let Some(i) = hay[from..].find(needle) {
        let at = from + i;
        if found.is_some() {
            return None;
        }
        found = Some(at);
        // 다음 글자부터 다시 찾는다(겹치는 출현도 센다).
        from = at + hay[at..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_occurrences_count_twice() {
        assert_eq!(exactly_once("가가가", "가가"), None);
        assert_eq!(exactly_once("가나다", "나"), Some(3));
        assert_eq!(exactly_once("가나다", "라"), None);
    }
}
