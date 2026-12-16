//! 글자·문단 모양과 스타일 명령(M3d, 계획서 "모양 모형").
//!
//! - 범위 규칙은 `DeleteRange`와 같다(같은 그릇, `start ≤ end`). 걸친 문단은 가장 안쪽 문단 번호
//!   `start..=end`다(`paras_in_range`). 글자 명령은 첫 문단 `start.offset..끝`, 가운데 문단 전부, 끝 문단
//!   `0..end.offset`에 입히고 빈 구간은 건너뛴다(`targets`). 문단 명령은 걸친 문단 전부다.
//! - 실행(`exec_targets`)은 이어진 문단 무리 하나를 한 번에 한다: 문서를 보는 검사(글꼴) → 문단마다
//!   `ParaSave` 잡기 → 편집 지도 `touch` → rhwp 부르기(본문 `*_native`, 칸 `*_by_path`) → 잡아 둔 것과
//!   견주어 `Executed`. rhwp 호출이 중간에 실패하면 이미 바꾼 문단을 되살리고 오류로 답한다.
//! - 잠긴 문단은 `DocEngine`(engine/mod.rs `exec_format`)이 걸러 낸다. 걸러 낸 자리에서 무리가 끊기므로
//!   열린 무리마다 `Applied` 하나다. 무리의 `forward`는 그 무리만 덮는 명령이어서 다시 하기(앞 명령을
//!   다시 실행)도 잠긴 문단을 건드리지 않는다.
//! - 되돌리기(`Undo::Restyle`)는 거꾸로 차례로 문단마다 구간·문단 모양 id·스타일 id를 지금 값과 다를 때만
//!   되살린다(같은 값을 다시 입히면 rhwp가 줄 배치를 다시 재므로).
//! - `ApplyStyle`과 번호·글머리표·수준(`ParaProps.head`)은 `engine/style.rs`가 판단·실행한다(T3). 이 둘은
//!   문단마다 rhwp를 부르기 **전에** 지금 값과 견주어 같으면 그 문단을 건드리지 않는다(`plan_one`).

use rhwp::model::paragraph::Paragraph;
use rhwp::{DocumentCore, HwpError};
use serde_json::{json, Map, Value};

use super::caret::{cmp_pos, same_container};
use super::cell;
use super::edit::{self, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::style;
use crate::protocol::{
    Align, CharProps, EditCmd, ErrorCode, HeadSet, LineSpacing, ParaProps, TextPos, FIXED_FONTS,
    INDENT_MAX_HU, LEVEL_MAX, LINE_PCT_MAX, MARGIN_MAX_HU, RATIO_MAX, RATIO_MIN, SIZE_MAX_HU,
    SIZE_MIN_HU, SPACING_MAX, SPACING_MIN,
};

/// rhwp 글자 모양의 언어 칸 수(자간·장평은 칸마다 같은 값을 넣는다).
const LANGS: usize = 7;

/// 모양 명령 전에 잡아 두는 문단 하나의 값. `at`은 그 문단의 처음(offset 0), `runs`는 문단 전체의
/// 글자 모양 구간 JSON(`get_char_shape_runs*` 그대로).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParaSave {
    pub at: TextPos,
    pub runs: String,
    pub para_shape: u16,
    pub style: u8,
}

/// 모양 명령을 실행해 보니 문서가 바뀌었는가. `Unchanged`면 기록하지 않고 수정 번호도 올리지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Executed {
    Changed,
    Unchanged,
}

/// 모양을 입힐 문단 하나. `pos`는 문단 처음(offset 0), `span`은 글자 명령의 `[s, e)`(문단 명령은 `(0, 0)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub pos: TextPos,
    pub span: (u32, u32),
}

pub(crate) fn is_format_cmd(cmd: &EditCmd) -> bool {
    matches!(cmd, EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. } | EditCmd::ApplyStyle { .. })
}

fn bad_args(code: ErrorCode) -> EngineError {
    EngineError::new(code, "모양 값이 범위 밖이거나 비었음")
}

/// `#rrggbb`(소문자).
fn color_ok(c: &str) -> bool {
    c.len() == 7
        && c.starts_with('#')
        && c[1..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 글자 값 검사(문서를 보지 않는다). 모두 None이거나 범위 밖이면 `BadArgs`.
pub(crate) fn check_char_props(p: &CharProps) -> Result<(), ErrorCode> {
    if *p == CharProps::default() {
        return Err(ErrorCode::BadArgs);
    }
    let ok = p.font.as_ref().is_none_or(|f| !f.trim().is_empty())
        && p.size.is_none_or(|s| (SIZE_MIN_HU..=SIZE_MAX_HU).contains(&s))
        && p.color.as_deref().is_none_or(color_ok)
        && p.spacing.is_none_or(|s| (SPACING_MIN..=SPACING_MAX).contains(&s))
        && p.ratio.is_none_or(|r| (RATIO_MIN..=RATIO_MAX).contains(&r));
    if ok {
        Ok(())
    } else {
        Err(ErrorCode::BadArgs)
    }
}

/// 문단 값 검사(문서를 보지 않는다). 모두 None이거나 범위 밖이면 `BadArgs`.
pub(crate) fn check_para_props(p: &ParaProps) -> Result<(), ErrorCode> {
    if *p == ParaProps::default() {
        return Err(ErrorCode::BadArgs);
    }
    let margin = |v: Option<i32>| v.is_none_or(|v| (0..=MARGIN_MAX_HU).contains(&v));
    let ok = p.line_spacing.is_none_or(|l| match l {
        LineSpacing::Percent(n) => n <= LINE_PCT_MAX,
        LineSpacing::Fixed(hu) => hu <= SIZE_MAX_HU,
    }) && p.indent.is_none_or(|v| (-INDENT_MAX_HU..=INDENT_MAX_HU).contains(&v))
        && margin(p.margin_left)
        && margin(p.margin_right)
        && margin(p.space_before)
        && margin(p.space_after)
        && p.head.is_none_or(|h| !matches!(h, HeadSet::Level(n) if n >= LEVEL_MAX));
    if ok {
        Ok(())
    } else {
        Err(ErrorCode::BadArgs)
    }
}

/// 모양 명령의 문서를 보지 않는 검사: 범위 규칙(같은 그릇, `start ≤ end`)은 `BAD_POSITION`, 값은 `BAD_ARGS`.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    let range = |start: &TextPos, end: &TextPos| {
        if same_container(start, end) && cmp_pos(start, end).is_le() {
            Ok(())
        } else {
            Err(EngineError::bad_position())
        }
    };
    match cmd {
        EditCmd::FormatChars { start, end, props } => {
            range(start, end)?;
            check_char_props(props).map_err(bad_args)
        }
        EditCmd::FormatParas { start, end, props } => {
            range(start, end)?;
            check_para_props(props).map_err(bad_args)
        }
        // 스타일 id가 문서에 있는지는 잠금 뒤에 본다(`check_doc`).
        EditCmd::ApplyStyle { start, end, .. } => range(start, end),
        _ => Ok(()),
    }
}

/// 가장 안쪽 문단 번호(본문이면 최상위 문단, 칸이면 마지막 칸 단계의 문단).
fn leaf(p: &TextPos) -> u32 {
    p.cell.last().map_or(p.para, |s| s.para)
}

/// 같은 그릇의 문단 `para`, 글자 `offset`.
fn with_leaf(p: &TextPos, para: u32, offset: u32) -> TextPos {
    let mut q = TextPos { offset, ..p.clone() };
    match q.cell.last_mut() {
        Some(s) => s.para = para,
        None => q.para = para,
    }
    q
}

/// 범위가 걸친 문단들의 처음 자리(offset 0), 문서 차례. 같은 그릇의 범위만 온다(`precheck`).
pub(crate) fn paras_in_range(_core: &DocumentCore, start: &TextPos, end: &TextPos) -> Vec<TextPos> {
    (leaf(start)..=leaf(end)).map(|p| with_leaf(start, p, 0)).collect()
}

/// 모양 명령이 입힐 문단들(문서 차례). 글자 명령은 빈 구간 문단을 뺀다. 위치 검사를 마친 명령만 온다.
pub(crate) fn targets(core: &DocumentCore, cmd: &EditCmd) -> Result<Vec<Target>, EngineError> {
    match cmd {
        EditCmd::FormatChars { start, end, .. } => {
            let (first, last) = (leaf(start), leaf(end));
            let mut out = Vec::new();
            for pos in paras_in_range(core, start, end) {
                let p = leaf(&pos);
                let len = edit::container_len(core, &pos)?.1;
                let s = if p == first { start.offset } else { 0 };
                let e = if p == last { end.offset } else { len };
                if s < e {
                    out.push(Target { pos, span: (s, e) });
                }
            }
            Ok(out)
        }
        EditCmd::FormatParas { start, end, .. } | EditCmd::ApplyStyle { start, end, .. } => {
            Ok(paras_in_range(core, start, end).into_iter().map(|pos| Target { pos, span: (0, 0) }).collect())
        }
        _ => Ok(Vec::new()),
    }
}

/// 이 문서에서 글꼴을 바꿔도 되는가. `base`는 그 문서의 `PreserveBase.font_addable`(hwp는 늘 참)이다.
/// 시험은 `set_font_addable_for_test`로 이 스레드에서만 바꿔 끼울 수 있고, 끼워 두었으면 그 값이 앞선다.
pub(crate) fn base_font_addable(base: bool) -> bool {
    #[cfg(feature = "testkit")]
    if let Some(v) = FONT_ADDABLE_FOR_TEST.with(std::cell::Cell::get) {
        return v;
    }
    base
}

#[cfg(feature = "testkit")]
thread_local! {
    static FONT_ADDABLE_FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// 시험용: 이 스레드의 `base_font_addable()` 값을 바꿔 끼운다(None이면 자리 함수 그대로).
#[cfg(feature = "testkit")]
#[doc(hidden)]
pub fn set_font_addable_for_test(v: Option<bool>) {
    FONT_ADDABLE_FOR_TEST.with(|c| c.set(v));
}

/// 글꼴 후보인가: 문서 한글 칸(`font_faces[0]`)에 있거나 고정 목록(`FIXED_FONTS`)에 있다.
pub(crate) fn font_known(core: &DocumentCore, name: &str) -> bool {
    FIXED_FONTS.contains(&name)
        || core.document().doc_info.font_faces.first().is_some_and(|l| l.iter().any(|f| f.name == name))
}

/// 문서를 보는 검사(바꾸기 전). 글꼴을 바꿀 수 없는 문서(`font_addable`이 거짓)면 글꼴 바꾸기 전부가
/// `FONT_NOT_ALLOWED`다(문서에 있는 이름이어도: hwpx fontface의 빈 언어 칸에 rhwp가 같은 이름을 새로 넣어
/// 머리 병합이 거절된다, T6 확인). 바꿀 수 있으면 글꼴 후보에 없을 때 `FONT_NOT_FOUND`.
/// 스타일은 문서의 문단 스타일이어야 하고(`STYLE_NOT_FOUND`), 글머리표·번호는 문서에 그 모양이 있어야 한다
/// (`NO_BULLET`·`NO_NUMBERING`, `style.rs`).
fn check_doc(core: &DocumentCore, cmd: &EditCmd, font_addable: bool) -> Result<(), EngineError> {
    match cmd {
        EditCmd::ApplyStyle { style, .. } => return style::check_style(core, *style),
        EditCmd::FormatParas { props: ParaProps { head: Some(h), .. }, .. } => return style::check_head(core, *h),
        _ => {}
    }
    if let EditCmd::FormatChars { props: CharProps { font: Some(name), .. }, .. } = cmd {
        if !base_font_addable(font_addable) {
            return Err(EngineError::new(ErrorCode::FontNotAllowed, format!("글꼴을 바꿀 수 없는 문서: {name}")));
        }
        if !font_known(core, name) {
            return Err(EngineError::new(ErrorCode::FontNotFound, format!("모르는 글꼴: {name}")));
        }
    }
    Ok(())
}

fn align_name(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "justify",
        Align::Distribute => "distribute",
        Align::Split => "split",
    }
}

/// rhwp `apply_char_format*`에 줄 JSON(document_core/helpers.rs `parse_char_shape_mods`의 키).
fn char_json(p: &CharProps) -> String {
    let mut m = Map::new();
    if let Some(v) = &p.font {
        m.insert("fontName".into(), json!(v));
    }
    if let Some(v) = p.size {
        m.insert("fontSize".into(), json!(v));
    }
    if let Some(v) = p.bold {
        m.insert("bold".into(), json!(v));
    }
    if let Some(v) = p.italic {
        m.insert("italic".into(), json!(v));
    }
    if let Some(v) = p.underline {
        m.insert("underline".into(), json!(v));
    }
    if let Some(v) = &p.color {
        m.insert("textColor".into(), json!(v));
    }
    if let Some(v) = p.spacing {
        m.insert("spacings".into(), json!(vec![v; LANGS]));
    }
    if let Some(v) = p.ratio {
        m.insert("ratios".into(), json!(vec![v; LANGS]));
    }
    Value::Object(m).to_string()
}

/// rhwp `apply_para_format*`에 줄 키(helpers.rs `parse_para_shape_mods`). `head`는 문단마다 다르므로
/// 빼고(`plan_one`이 `style::head_json`으로 더한다).
fn para_keys(p: &ParaProps) -> Map<String, Value> {
    let mut m = Map::new();
    if let Some(a) = p.align {
        m.insert("alignment".into(), json!(align_name(a)));
    }
    if let Some(l) = p.line_spacing {
        let (v, kind) = match l {
            LineSpacing::Percent(n) => (n, "Percent"),
            LineSpacing::Fixed(hu) => (hu, "Fixed"),
        };
        m.insert("lineSpacing".into(), json!(v));
        m.insert("lineSpacingType".into(), json!(kind));
    }
    for (key, v) in [
        ("indent", p.indent),
        ("marginLeft", p.margin_left),
        ("marginRight", p.margin_right),
        ("spacingBefore", p.space_before),
        ("spacingAfter", p.space_after),
    ] {
        if let Some(v) = v {
            m.insert(key.into(), json!(v));
        }
    }
    m
}

fn rhwp_err(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// rhwp 칸 길 `(control, cell, para)`.
fn path_of(pos: &TextPos) -> Vec<(usize, usize, usize)> {
    pos.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect()
}

/// `pos`가 가리키는 문단(본문 또는 칸 길 끝). 없으면 `BAD_POSITION`.
pub(crate) fn paragraph<'a>(core: &'a DocumentCore, pos: &TextPos) -> Result<&'a Paragraph, EngineError> {
    if !pos.cell.is_empty() {
        return cell::cell_paragraph(core, pos);
    }
    core.document()
        .sections
        .get(pos.section as usize)
        .and_then(|s| s.paragraphs.get(pos.para as usize))
        .ok_or_else(EngineError::bad_position)
}

/// 문단 하나의 지금 값.
fn capture(core: &mut DocumentCore, at: &TextPos) -> Result<ParaSave, EngineError> {
    let p = paragraph(core, at)?;
    let (len, para_shape, style) = (p.char_offsets.len(), p.para_shape_id, p.style_id);
    let (sec, parent) = (at.section as usize, at.para as usize);
    let runs = if at.cell.is_empty() {
        core.get_char_shape_runs_native(sec, parent, 0, len)
    } else {
        core.get_char_shape_runs_in_cell_by_path_native(sec, parent, &path_of(at), 0, len)
    }
    .map_err(rhwp_err("모양 구간 잡기"))?;
    Ok(ParaSave { at: at.clone(), runs, para_shape, style })
}

/// 편집 지도를 처음이면 항등으로 만든다(본문은 구역, 칸은 구역과 그 칸 목록).
fn touch(core: &DocumentCore, journal: &mut EditJournal, at: &TextPos) -> Result<(), EngineError> {
    if at.cell.is_empty() {
        edit::touch(core, journal, at.section)
    } else {
        cell::touch(core, journal, at)
    }
}

/// 문단 하나에 할 일: rhwp에 줄 JSON(스타일은 빈 글), 지금 값과 같아 할 일이 없으면 None.
/// 글자 명령과 머리 없는 문단 명령은 늘 부르고(T2: 부른 뒤 견준다), 스타일과 머리는 부르기 전에 견준다.
fn plan_one(core: &DocumentCore, cmd: &EditCmd, t: &Target, shared: &str) -> Result<Option<String>, EngineError> {
    match cmd {
        EditCmd::ApplyStyle { style, .. } => {
            Ok((!style::style_same(paragraph(core, &t.pos)?, *style)).then(String::new))
        }
        EditCmd::FormatParas { props: props @ ParaProps { head: Some(h), .. }, .. } => {
            let mut m = para_keys(props);
            m.extend(style::head_json(core, paragraph(core, &t.pos)?, *h));
            Ok((!m.is_empty()).then(|| Value::Object(m).to_string()))
        }
        _ => Ok(Some(shared.to_owned())),
    }
}

/// 문단 하나에 명령을 입힌다.
fn apply_one(core: &mut DocumentCore, cmd: &EditCmd, t: &Target, json: &str) -> Result<(), EngineError> {
    if let EditCmd::ApplyStyle { style: id, .. } = cmd {
        return style::apply_style(core, t, *id);
    }
    let (sec, parent, path) = (t.pos.section as usize, t.pos.para as usize, path_of(&t.pos));
    let (s, e) = (t.span.0 as usize, t.span.1 as usize);
    let body = path.is_empty();
    match cmd {
        EditCmd::FormatChars { .. } if body => core.apply_char_format_native(sec, parent, s, e, json),
        EditCmd::FormatChars { .. } => core.apply_char_format_in_cell_by_path(sec, parent, &path, s, e, json),
        EditCmd::FormatParas { .. } if body => core.apply_para_format_native(sec, parent, json),
        EditCmd::FormatParas { .. } => core.apply_para_format_in_cell_by_path(sec, parent, &path, json),
        _ => return Err(EngineError::bad_position()),
    }
    .map(drop)
    .map_err(rhwp_err("모양 입히기"))
}

/// 이어진 문단 무리(`targets`, 비지 않음)만 덮는 명령. 글자 명령은 첫 문단 `span.0`부터 끝 문단 `span.1`까지.
fn forward_of(cmd: &EditCmd, targets: &[Target]) -> EditCmd {
    let (Some(first), Some(last)) = (targets.first(), targets.last()) else {
        return cmd.clone();
    };
    let start = TextPos { offset: first.span.0, ..first.pos.clone() };
    let end = TextPos { offset: last.span.1, ..last.pos.clone() };
    match cmd {
        EditCmd::FormatChars { props, .. } => EditCmd::FormatChars { start, end, props: props.clone() },
        EditCmd::FormatParas { props, .. } => EditCmd::FormatParas { start, end, props: props.clone() },
        EditCmd::ApplyStyle { style, .. } => EditCmd::ApplyStyle { start, end, style: *style },
        other => other.clone(),
    }
}

/// 명령의 결과 커서: 범위 끝.
fn caret_of(cmd: &EditCmd) -> TextPos {
    match cmd {
        EditCmd::FormatChars { end, .. } | EditCmd::FormatParas { end, .. } | EditCmd::ApplyStyle { end, .. } => {
            end.clone()
        }
        other => edit::start_pos(other),
    }
}

/// 이어진 문단 무리 하나에 모양 명령을 입힌다(잠금은 부르는 쪽이 이미 걸렀다). 무리가 비면 할 일이 없다.
/// `font_addable`은 그 문서의 `PreserveBase.font_addable`이다. 결과 `Applied.forward`는 이 무리만 덮는 명령, 역연산은 `Undo::Restyle`.
pub(crate) fn exec_targets(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
    targets: &[Target],
    font_addable: bool,
) -> Result<(Applied, Executed), EngineError> {
    let forward = forward_of(cmd, targets);
    let caret = caret_of(&forward);
    let Some(first) = targets.first() else {
        let undo = Undo::Restyle { saves: Vec::new() };
        return Ok((Applied { forward, undo, caret }, Executed::Unchanged));
    };
    check_doc(core, cmd, font_addable)?;
    let shared = match cmd {
        EditCmd::FormatChars { props, .. } => char_json(props),
        EditCmd::FormatParas { props, .. } => Value::Object(para_keys(props)).to_string(),
        EditCmd::ApplyStyle { .. } => String::new(),
        _ => return Err(EngineError::bad_position()),
    };
    let jobs = targets.iter().map(|t| plan_one(core, cmd, t, &shared)).collect::<Result<Vec<_>, _>>()?;
    if jobs.iter().all(Option::is_none) {
        // 모두 이미 그 값이다. 모형도 편집 지도도 건드리지 않는다.
        let undo = Undo::Restyle { saves: Vec::new() };
        return Ok((Applied { forward, undo, caret }, Executed::Unchanged));
    }
    let saves = targets.iter().map(|t| capture(core, &t.pos)).collect::<Result<Vec<_>, _>>()?;
    touch(core, journal, &first.pos)?;
    for (k, (t, job)) in targets.iter().zip(&jobs).enumerate() {
        let Some(json) = job else { continue };
        if let Err(e) = apply_one(core, cmd, t, json) {
            // 이미 바꾼 문단(0..=k, k는 일부 바뀌었을 수 있다)을 되살린다.
            if let Err(re) = restore(core, &saves[..=k]) {
                eprintln!("빛글: 실패한 모양 입히기 되살리기 실패: {}", re.detail);
            }
            return Err(e);
        }
    }
    let mut executed = Executed::Unchanged;
    for s in &saves {
        if capture(core, &s.at)? != *s {
            executed = Executed::Changed;
            break;
        }
    }
    Ok((Applied { forward, undo: Undo::Restyle { saves }, caret }, executed))
}

/// 잠금을 보지 않고 명령 전체를 실행한다(다시 하기·실패 뒤 다시 맞추기, `edit::exec`·`cell::exec`가 부른다).
/// 다시 하는 명령은 이미 열린 무리만 덮는다(`exec_targets`의 `forward`).
pub(crate) fn exec_plain(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Applied, EngineError> {
    precheck(cmd)?;
    let all = targets(core, cmd)?;
    // 다시 하기·되맞추기: 이미 받은 명령이므로 글꼴 검사는 `true`로 지나간다.
    exec_targets(core, journal, cmd, &all, true).map(|(a, _)| a)
}

/// 잡아 둔 값으로 되살린다(거꾸로 차례, 지금 값과 다른 것만).
fn restore(core: &mut DocumentCore, saves: &[ParaSave]) -> Result<(), EngineError> {
    for s in saves.iter().rev() {
        let now = capture(core, &s.at)?;
        if now == *s {
            continue;
        }
        let (sec, parent, path) = (s.at.section as usize, s.at.para as usize, path_of(&s.at));
        let body = path.is_empty();
        if now.runs != s.runs {
            let len = paragraph(core, &s.at)?.char_offsets.len();
            if body {
                core.set_char_shape_runs_native(sec, parent, 0, len, &s.runs)
            } else {
                core.set_char_shape_runs_in_cell_by_path_native(sec, parent, &path, 0, len, &s.runs)
            }
            .map_err(rhwp_err("되돌리기: 글자 모양 구간"))?;
        }
        let style_changed = now.style != s.style;
        if style_changed {
            // 스타일 id는 rhwp에 되살리는 길이 없어 모형을 직접 고친다. 화면은 아래 문단 모양 되살리기가 다시 짠다.
            set_style_id(core, &s.at, s.style)?;
        }
        if now.para_shape != s.para_shape || style_changed {
            if body {
                core.set_para_shape_id_native(sec, parent, s.para_shape)
            } else {
                core.set_cell_para_shape_id_by_path(sec, parent, &path, s.para_shape)
            }
            .map_err(rhwp_err("되돌리기: 문단 모양"))?;
        }
    }
    Ok(())
}

/// 문단 스타일 id를 모형에서 직접 바꾼다.
fn set_style_id(core: &mut DocumentCore, at: &TextPos, style: u8) -> Result<(), EngineError> {
    use rhwp::model::control::Control;
    let doc = core.document_mut();
    let section = doc.sections.get_mut(at.section as usize).ok_or_else(EngineError::bad_position)?;
    let mut p = section.paragraphs.get_mut(at.para as usize).ok_or_else(EngineError::bad_position)?;
    for step in &at.cell {
        let Some(Control::Table(t)) = p.controls.get_mut(step.control as usize) else {
            return Err(EngineError::bad_position());
        };
        p = t
            .cells
            .get_mut(step.cell as usize)
            .and_then(|c| c.paragraphs.get_mut(step.para as usize))
            .ok_or_else(EngineError::bad_position)?;
    }
    p.style_id = style;
    section.raw_stream = None;
    Ok(())
}

/// `Undo::Restyle` 실행: 문단마다 잡아 둔 구간·문단 모양 id·스타일 id로 되살린다. 커서는 첫 문단 처음.
pub(crate) fn undo_restyle(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    saves: &[ParaSave],
) -> Result<TextPos, EngineError> {
    let Some(first) = saves.first() else {
        return Err(EngineError::edit_failed("되돌리기: 빈 모양 기록"));
    };
    touch(core, journal, &first.at)?;
    restore(core, saves)?;
    Ok(first.at.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_props_ranges() {
        assert_eq!(check_char_props(&CharProps::default()), Err(ErrorCode::BadArgs));
        let ok = CharProps { size: Some(SIZE_MIN_HU), ratio: Some(RATIO_MAX), color: Some("#0a0b0c".into()), ..Default::default() };
        assert_eq!(check_char_props(&ok), Ok(()));
        for bad in ["#0A0B0C", "0a0b0c0", "#0a0b0", "#0a0b0g"] {
            let p = CharProps { color: Some(bad.into()), ..Default::default() };
            assert_eq!(check_char_props(&p), Err(ErrorCode::BadArgs), "{bad}");
        }
    }

    #[test]
    fn para_props_ranges() {
        assert_eq!(check_para_props(&ParaProps::default()), Err(ErrorCode::BadArgs));
        let lvl = |n| ParaProps { head: Some(HeadSet::Level(n)), ..Default::default() };
        assert_eq!(check_para_props(&lvl(LEVEL_MAX - 1)), Ok(()));
        assert_eq!(check_para_props(&lvl(LEVEL_MAX)), Err(ErrorCode::BadArgs));
        let fixed = ParaProps { line_spacing: Some(LineSpacing::Fixed(SIZE_MAX_HU)), ..Default::default() };
        assert_eq!(check_para_props(&fixed), Ok(()));
    }

    #[test]
    fn json_keys_follow_rhwp() {
        let c = char_json(&CharProps { bold: Some(true), spacing: Some(-3), size: Some(1200), ..Default::default() });
        let v: Value = serde_json::from_str(&c).unwrap();
        assert_eq!(v["bold"], true);
        assert_eq!(v["fontSize"], 1200);
        assert_eq!(v["spacings"], json!([-3, -3, -3, -3, -3, -3, -3]));
        let v = Value::Object(para_keys(&ParaProps { align: Some(Align::Split), line_spacing: Some(LineSpacing::Fixed(2000)), ..Default::default() }));
        assert_eq!(v["alignment"], "split");
        assert_eq!(v["lineSpacing"], 2000);
        assert_eq!(v["lineSpacingType"], "Fixed");
    }
}
