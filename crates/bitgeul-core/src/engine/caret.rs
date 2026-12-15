//! 커서·선택·이동·글 꺼내기. T2는 자리만 만들고 T4가 몸통을 채운다.
//!
//! 이 파일의 `impl DocEngine` 메서드는 `DocEngine`의 공개 API다(시그니처는 계획서 그대로).
//! 질의는 조합 중 임시 글이 있는 지금 문서를 본다. 위치 검사·컨테이너 비교는 `edit.rs`도 쓴다.

use std::cmp::Ordering;

use rhwp::DocumentCore;

use super::error::EngineError;
use super::DocEngine;
use crate::protocol::{Caret, CaretRect, Motion, Moved, Selection, TextPos};

/// 물러선 선택 사각형 계산이 보는 최대 글자 수.
pub const SELECTION_FALLBACK_MAX: u32 = 4096;

/// 두 위치가 같은 컨테이너(본문 구역 하나, 또는 칸 하나)에 있는가.
/// 칸이면 최상위 문단과 칸 길이 마지막 `para`만 빼고 모두 같아야 한다.
pub(crate) fn same_container(a: &TextPos, b: &TextPos) -> bool {
    if a.section != b.section || a.cell.len() != b.cell.len() {
        return false;
    }
    let Some((a_last, a_outer)) = a.cell.split_last() else {
        return true; // 둘 다 본문, 같은 구역
    };
    let (b_last, b_outer) = b.cell.split_last().expect("길이가 같다");
    a.para == b.para
        && a_outer == b_outer
        && a_last.control == b_last.control
        && a_last.cell == b_last.cell
}

/// 같은 컨테이너 안 문서 순서. 다른 컨테이너면 뜻이 없다(구역·문단 순으로 비교만 한다).
pub(crate) fn cmp_pos(a: &TextPos, b: &TextPos) -> Ordering {
    let para = |p: &TextPos| p.cell.last().map_or(p.para, |s| s.para);
    (a.section, para(a), a.offset).cmp(&(b.section, para(b), b.offset))
}

/// `focus`를 `anchor`의 컨테이너 안으로 자른다(T4).
#[allow(dead_code)] // T4가 select·text에서 쓴다.
pub(crate) fn clamp_to_container(
    core: &DocumentCore,
    anchor: &TextPos,
    focus: &TextPos,
) -> Result<TextPos, EngineError> {
    let _ = (core, anchor, focus);
    Err(EngineError::unsupported())
}

impl DocEngine {
    /// 쪽 좌표(px@96dpi)를 글 위치로. 머리말·꼬리말·각주·글상자·빈 곳이면 `None`(T4).
    pub fn hit(&mut self, page: u32, x: f32, y: f32) -> Result<Option<Caret>, EngineError> {
        let _ = (page, x, y);
        Ok(None)
    }

    /// 위치의 커서 사각형. 못 구하면 `None`(T4). `apply` 등이 결과 커서에 쓴다.
    pub fn caret_rect(&mut self, pos: &TextPos) -> Result<Option<CaretRect>, EngineError> {
        let _ = pos;
        Ok(None)
    }

    /// 선택 사각형. `focus`는 `anchor`의 컨테이너 안으로 잘린다(T4).
    pub fn select(&mut self, anchor: &TextPos, focus: &TextPos) -> Result<Selection, EngineError> {
        let _ = (anchor, focus);
        Err(EngineError::unsupported())
    }

    /// 커서 이동(T4).
    pub fn move_caret(
        &mut self,
        pos: &TextPos,
        motion: Motion,
        preferred_x: Option<f32>,
    ) -> Result<Moved, EngineError> {
        let _ = (pos, motion, preferred_x);
        Err(EngineError::unsupported())
    }

    /// 같은 컨테이너 안 글(문단 사이 `\n`, 탭 `\t`)(T4).
    pub fn text(&mut self, from: &TextPos, to: &TextPos) -> Result<String, EngineError> {
        let _ = (from, to);
        Err(EngineError::unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::CellStep;

    fn body(section: u32, para: u32, offset: u32) -> TextPos {
        TextPos { section, para, offset, cell: Vec::new() }
    }

    fn cell(para: u32, steps: &[(u32, u32, u32)], offset: u32) -> TextPos {
        TextPos {
            section: 0,
            para,
            offset,
            cell: steps.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect(),
        }
    }

    #[test]
    fn containers() {
        assert!(same_container(&body(0, 1, 0), &body(0, 9, 3)));
        assert!(!same_container(&body(0, 1, 0), &body(1, 1, 0)));
        assert!(!same_container(&body(0, 1, 0), &cell(1, &[(0, 0, 0)], 0)));
        assert!(same_container(&cell(1, &[(0, 0, 0)], 0), &cell(1, &[(0, 0, 2)], 1)));
        assert!(!same_container(&cell(1, &[(0, 0, 0)], 0), &cell(1, &[(0, 1, 0)], 0)));
        assert!(!same_container(&cell(1, &[(0, 0, 0)], 0), &cell(2, &[(0, 0, 0)], 0)));
        assert!(same_container(&cell(1, &[(0, 0, 1), (0, 0, 0)], 0), &cell(1, &[(0, 0, 1), (0, 0, 3)], 0)));
        assert!(!same_container(&cell(1, &[(0, 0, 1), (0, 0, 0)], 0), &cell(1, &[(0, 0, 2), (0, 0, 0)], 0)));
    }

    #[test]
    fn order() {
        assert_eq!(cmp_pos(&body(0, 1, 5), &body(0, 2, 0)), Ordering::Less);
        assert_eq!(cmp_pos(&body(0, 2, 3), &body(0, 2, 3)), Ordering::Equal);
        assert_eq!(cmp_pos(&cell(1, &[(0, 0, 2)], 0), &cell(1, &[(0, 0, 1)], 9)), Ordering::Greater);
    }
}
