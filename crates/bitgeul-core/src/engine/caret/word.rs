//! 낱말의 경계(`Motion::WordLeft`·`WordRight`).
//!
//! 갈래는 셋이다: 빈칸, 글자(한글·한자·영문·숫자), 그 밖의 부호. 여러 부호가 한 글자인 것(이모지, 첫가끝 한글)은 첫 부호의 갈래로
//! 통째로 센다. 글 사이에 놓인 개체는 글자가 아니라 갈래가 없으므로 그 자리에서 멈춘다. 떠 있는 그림도 그렇다: 화면에서는 글
//! 사이에 보이지 않아도, 그 자리를 넘어 지우면 그림이 함께 지워진다. 쪽 번호 같은 필드는 글로는 빈칸 한 글자라도 빈칸이 아니다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use unicode_segmentation::UnicodeSegmentation;

use super::char_len;
use super::glyphs::fields_of;
use crate::engine::edit::{is_split_movable, positions_of};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    Letter,
    Sign,
    /// 글자 자리를 차지하는 필드(쪽 번호, 그림 번호 따위). 이웃한 것과 묶지 않는다.
    Field,
}

/// 문단의 글자 묶음마다 (처음, 끝, 갈래).
fn units(p: &Paragraph) -> Vec<(u32, u32, Kind)> {
    let fields = fields_of(p, &p.text.chars().collect::<Vec<_>>());
    let mut at = 0;
    let unit = |g: &str| {
        let from = at;
        at += char_len(g);
        let kind = match g.chars().next() {
            _ if fields.contains(&(from as usize)) => Kind::Field,
            Some(c) if c.is_whitespace() => Kind::Blank,
            Some(c) if c.is_alphanumeric() => Kind::Letter,
            _ => Kind::Sign,
        };
        (from, at, kind)
    };
    p.text.graphemes(true).map(unit).collect()
}

/// 글자로 세지 않는 개체가 놓인 글 자리들.
fn objects(p: &Paragraph) -> Vec<u32> {
    let stands = |c: &Control| is_split_movable(c) && !matches!(c, Control::AutoNumber(_));
    p.controls.iter().zip(positions_of(p)).filter(|(c, _)| stands(c)).map(|(_, at)| at as u32).collect()
}

/// `offset`에서 오른쪽 낱말 경계: 한 갈래를 지난 뒤 빈칸을 건너뛴다. 문단 끝이면 None.
pub(super) fn right(p: &Paragraph, offset: u32) -> Option<u32> {
    let objects = objects(p);
    let mut last: Option<(u32, Kind)> = None;
    for (from, to, kind) in units(p).into_iter().filter(|u| u.1 > offset) {
        let on = |(_, k): (u32, Kind)| !objects.contains(&from) && kind != Kind::Field && (kind == Kind::Blank || kind == k);
        if !last.is_none_or(on) {
            break;
        }
        last = Some((to, kind));
    }
    last.map(|l| l.0)
}

/// `offset`에서 왼쪽 낱말 경계: 빈칸을 건너뛴 뒤 한 갈래를 지난다. 문단 처음이면 None.
pub(super) fn left(p: &Paragraph, offset: u32) -> Option<u32> {
    let objects = objects(p);
    let mut last: Option<(u32, Kind)> = None;
    for (from, to, kind) in units(p).into_iter().rev().filter(|u| u.0 < offset) {
        let on = |(_, k): (u32, Kind)| !objects.contains(&to) && kind != Kind::Field && (k == Kind::Blank || kind == k);
        if !last.is_none_or(on) {
            break;
        }
        last = Some((from, kind));
    }
    last.map(|l| l.0)
}
