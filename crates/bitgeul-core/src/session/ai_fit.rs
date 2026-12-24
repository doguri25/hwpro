//! AI에 보낼 글을 읽고(`read`, `Job::AiContext`), 받은 제안 가운데 이 문서가 받을 수 있는 것만 남긴다(`fit`, `Job::AiFit`).
//! 문서를 바꾸지 않는다.
//!
//! 고침 묶음은 하나라도 거절되면 통째로 되돌아가므로, 넣기 전에 제안마다 넣을 때와 같은 물음을 한다: 지금 글과 컨트롤과 제어
//! 글자와 잠긴 자리(`DocEngine::check_one`), 마크다운·ODT 원문에 적을 수 있는지(`source::check_edit`).
//! 마크다운과 ODT는 한 문단의 고침을 모두 합친 글로 판정하므로, 하나씩은 되어도 함께는 안 되는 것이 있다. 그래서 남은 묶음을
//! 한 번 더 묻고, 안 되면 문서 차례로 하나씩 더해 보며 걸리는 것만 뺀다.

use super::source::{check_compose, check_edit, SourceKind};
use super::AiContext;
use crate::ai::context::MAX_PARAS;
use crate::ai::SuggestChange;
use crate::engine::{DocEngine, EngineError};
use crate::preserve::Need;
use crate::protocol::{EditCmd, ErrorCode, TextPos};

/// 고른 범위와 앞뒤 문단의 글. 차례는 찾기와 같다: 치다 만 글자를 치우고 → 원본을 지킬 기준을 만들고 → 읽는다. 기준을 만들 수
/// 없는 문서는 이때 보기만으로 바뀌므로 부르는 쪽이 문서 상태를 다시 알려야 한다(`NOT_EDITABLE`).
pub(crate) fn read(kind: &SourceKind, engine: &mut DocEngine, from: &TextPos, to: &TextPos) -> Result<AiContext, EngineError> {
    engine.ensure_editable()?;
    engine.clear_composition()?;
    let base = engine.ensure_base()?;
    let (mut paras, from, to) = engine.ai_paras(from, to)?;
    // 한도를 넘으면 어차피 보내지 않는다(`context::check_size`).
    if paras.len() <= MAX_PARAS {
        for p in &mut paras {
            let at = p.at.pos(0);
            // 마크다운과 ODT의 잠긴 조각은 기준이 모른다.
            p.locked = engine.pos_locked(&base, &at, Need::Text)
                || check_compose(kind, engine, &at, "가").is_err_and(|e| e.code == ErrorCode::PartLocked);
        }
    }
    Ok(AiContext { paras, from, to, revision: engine.revision() })
}

/// 받을 수 있는 제안(차례 그대로)과 뺀 수. 읽은 뒤 문서가 바뀌었거나 한글을 조합하는 중이면(치던 글자가 든 글이라 제안의 자리와
/// 어긋난다) 엔진을 건드리지 않고 `AI_STALE`.
pub(crate) fn fit(
    kind: &SourceKind,
    engine: &mut DocEngine,
    revision: u64,
    changes: Vec<SuggestChange>,
) -> Result<(Vec<SuggestChange>, u32), EngineError> {
    if engine.revision() != revision || engine.is_composing() {
        return Err(EngineError::new(ErrorCode::AiStale, "제안을 기다리는 동안 문서가 바뀜"));
    }
    engine.ensure_editable()?;
    let base = engine.ensure_base()?;
    let total = changes.len();
    let kept: Vec<(SuggestChange, Vec<EditCmd>)> = changes
        .into_iter()
        .map(|c| {
            let cmds = commands(&c);
            (c, cmds)
        })
        .filter(|(_, cmds)| {
            !cmds.is_empty()
                && cmds.iter().all(|c| engine.check_one(&base, c).is_ok())
                && check_edit(kind, engine, cmds.clone()).is_ok()
        })
        .collect();
    // 화면처럼 문서 뒤쪽부터 넣는 묶음으로 묻는다.
    let picks = together(kept.len(), |picks| {
        let cmds = picks.iter().rev().flat_map(|i| kept[*i].1.clone()).collect();
        check_edit(kind, engine, cmds).is_ok()
    });
    let mut picks = picks.into_iter().peekable();
    let kept: Vec<_> = kept.into_iter().enumerate().filter(|(i, _)| picks.next_if_eq(i).is_some()).map(|(_, (c, _))| c).collect();
    let left_out = (total - kept.len()) as u32;
    Ok((kept, left_out))
}

/// 제안 하나를 문서에 넣는 명령들. 앞 자리가 밀리지 않게 뒤에서부터.
fn commands(c: &SuggestChange) -> Vec<EditCmd> {
    let one = |e: &crate::ai::SuggestEdit| EditCmd::ReplaceRange {
        start: e.start.clone(),
        end: e.end.clone(),
        text: e.text.clone(),
        expect: e.expect.clone(),
    };
    c.edits.iter().rev().map(one).collect()
}

/// `0..n` 가운데 함께 받을 수 있는 것들. 모두 되면 모두, 아니면 차례로 하나씩 더해 보며 걸리는 것만 뺀다.
fn together(n: usize, ok: impl Fn(&[usize]) -> bool) -> Vec<usize> {
    let all: Vec<usize> = (0..n).collect();
    if n < 2 || ok(&all) {
        return all;
    }
    let mut picks = Vec::with_capacity(n);
    for i in all {
        picks.push(i);
        if picks.len() > 1 && !ok(&picks) {
            picks.pop();
        }
    }
    picks
}

#[cfg(test)]
mod tests {
    use super::together;

    #[test]
    fn only_the_ones_that_clash_are_left_out() {
        assert_eq!(together(3, |_| true), [0, 1, 2]);
        assert!(together(0, |_| panic!("물을 것이 없다")).is_empty());
        // 1과 2는 함께 갈 수 없다: 앞의 것이 남는다.
        assert_eq!(together(4, |p| !(p.contains(&1) && p.contains(&2))), [0, 1, 3]);
        // 하나만 남는 것은 이미 따로 물었다.
        assert_eq!(together(3, |p| p.len() < 2), [0]);
    }
}
