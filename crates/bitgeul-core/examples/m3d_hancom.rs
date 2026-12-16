//! 한컴 한글 확인 꾸러미(M3d 글자·문단 모양): testkit 문서만으로 형식마다 스무 파일 안팎과 `읽어보세요.md`를 만든다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m3d_hancom -- <out_dir>`
//!
//! 입력 인자는 없고 출력 폴더 하나뿐이다. 제3자 문서는 쓰지 않는다. 파일은 제품 길
//! (`DocEngine::apply` → `export_for_save` → `merge` → `verify_units` → `verify`)로 만든다. 저장이 거절되는 고침은
//! 파일을 쓰지 않고 `읽어보세요.md`에 거절 이유를 적는다(오류가 아니다).
//!
//! 자체 검사: 파일마다 쓰기 전에 저장한 바이트를 다시 열어 `format_walk`·`text_walk`(문단마다 한 줄)가 "원본에서 뜻한 문단·
//! 뜻한 글자 범위만 뜻한 값으로 바꾼 것"과 한 줄도 어긋나지 않는지 본다. 하나라도 어긋나면 그 파일을 쓰지 않고
//! 0이 아닌 코드로 끝난다(조용히 건너뛰지 않는다).
//!
//! 파일 이름은 `hwp_`·`hwpx_` 앞붙이, 가운데는 항목 글자(A~T)와 짧은 영어 이름이다.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{format_walk, merge, text_walk, verify, verify_units, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, ErrorCode, HeadSet, LineSpacing, NotEditableReason, ParaProps, TextPos,
};
use bitgeul_core::testkit::{format_fixture, format_fixture_with, locked_format_fixture};
use rhwp::DocumentCore;

/// 한컴 단축키 표의 원본(`ui/src/lib/format/shortcuts.ts`). 아래 `shortcut_rows`가 같은 표를 만드는지 글자로 견준다.
const SHORTCUTS_TS: &str = include_str!("../../../ui/src/lib/format/shortcuts.ts");

// ---- 문서 모형(format_walk 줄을 구조로 푼 것) ----

const C_FONT: usize = 0;
const C_SIZE: usize = 1;
const C_BOLD: usize = 2;
const C_ITALIC: usize = 3;
const C_UNDER: usize = 4;
const C_COLOR: usize = 5;

const P_ALIGN: usize = 0;
const P_LINE: usize = 1;
const P_INDENT: usize = 2;
const P_LEFT: usize = 3;
const P_BEFORE: usize = 5;
const P_AFTER: usize = 6;
const P_HEAD: usize = 7;

/// 글자 모양 구간 하나: `[s,e)`와 여덟 칸 값(글꼴|크기|굵게|기울임|밑줄|색|자간|장평).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    s: usize,
    e: usize,
    v: Vec<String>,
}

/// `format_walk`의 한 줄: `[s,e)값;…/문단값/스타일 이름`. 글자가 없는 문단은 `∅값;`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    runs: Vec<Run>,
    empty: Option<Vec<String>>,
    para: Vec<String>,
    style: String,
}

fn fields(s: &str) -> Result<Vec<String>, String> {
    let v: Vec<String> = s.split('|').map(str::to_string).collect();
    if v.len() == 8 {
        Ok(v)
    } else {
        Err(format!("값 칸이 여덟이 아님: {s}"))
    }
}

impl Line {
    fn parse(line: &str) -> Result<Line, String> {
        let mut it = line.rsplitn(3, '/');
        let style = it.next().ok_or("줄 모양")?.to_string();
        let para = fields(it.next().ok_or("줄 모양")?)?;
        let runs_part = it.next().ok_or("줄 모양")?;
        let mut runs = Vec::new();
        let mut empty = None;
        for piece in runs_part.split(';').filter(|p| !p.is_empty()) {
            if let Some(rest) = piece.strip_prefix('∅') {
                empty = Some(fields(rest)?);
            } else {
                let body = piece.strip_prefix('[').ok_or_else(|| format!("구간 모양: {piece}"))?;
                let (range, rest) = body.split_once(')').ok_or_else(|| format!("구간 모양: {piece}"))?;
                let (s, e) = range.split_once(',').ok_or_else(|| format!("구간 모양: {piece}"))?;
                runs.push(Run {
                    s: s.parse().map_err(|_| format!("구간 시작: {piece}"))?,
                    e: e.parse().map_err(|_| format!("구간 끝: {piece}"))?,
                    v: fields(rest)?,
                });
            }
        }
        Ok(Line { runs, empty, para, style })
    }

    fn render(&self) -> String {
        let mut out = String::new();
        for r in &self.runs {
            let _ = write!(out, "[{},{}){};", r.s, r.e, r.v.join("|"));
        }
        if let Some(v) = &self.empty {
            let _ = write!(out, "∅{};", v.join("|"));
        }
        format!("{out}/{}/{}", self.para.join("|"), self.style)
    }

    /// 글자 `[s,e)`의 값 칸을 바꾼다(구간을 쪼개고, 값이 같은 이웃은 합친다).
    fn set_chars(&mut self, s: usize, e: usize, set: &[(usize, &str)]) -> Result<(), String> {
        if self.runs.last().is_none_or(|r| r.e < e) {
            return Err(format!("글자 범위 [{s},{e})가 문단 길이를 넘음"));
        }
        let mut out: Vec<Run> = Vec::new();
        for r in &self.runs {
            let mut cuts = vec![r.s];
            for c in [s, e] {
                if c > r.s && c < r.e {
                    cuts.push(c);
                }
            }
            cuts.push(r.e);
            for w in cuts.windows(2) {
                let mut piece = Run { s: w[0], e: w[1], v: r.v.clone() };
                if piece.s >= s && piece.e <= e {
                    for (i, val) in set {
                        piece.v[*i] = (*val).to_string();
                    }
                }
                match out.last_mut() {
                    Some(last) if last.e == piece.s && last.v == piece.v => last.e = piece.e,
                    _ => out.push(piece),
                }
            }
        }
        self.runs = out;
        Ok(())
    }

    /// 글자 `n`개가 `at`에 들어간 것(앞 구간이 늘어난다. `at == 0`이면 첫 구간).
    fn insert(&mut self, at: usize, n: usize) -> Result<(), String> {
        let k = self.runs.iter().position(|r| r.s <= at && at <= r.e).ok_or("넣을 자리가 구간 밖")?;
        self.runs[k].e += n;
        for r in &mut self.runs[k + 1..] {
            r.s += n;
            r.e += n;
        }
        Ok(())
    }

    fn set_para(&mut self, set: &[(usize, &str)]) {
        for (i, val) in set {
            self.para[*i] = (*val).to_string();
        }
    }
}

/// 문서 전체: 문단마다 한 줄(글 차례, 표 칸 안 문단 포함)과 글.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Model {
    lines: Vec<Line>,
    texts: Vec<String>,
}

impl Model {
    fn from_core(core: &DocumentCore) -> Result<Model, String> {
        let lines = format_walk(core).iter().map(|l| Line::parse(l)).collect::<Result<Vec<_>, _>>()?;
        let texts = text_walk(core);
        if lines.len() != texts.len() {
            return Err(format!("모양 줄 {}개와 글 {}개의 문단 수가 다름", lines.len(), texts.len()));
        }
        Ok(Model { lines, texts })
    }

    /// 글이 `text`인 문단의 순번(글 차례). 하나여야 한다.
    fn idx(&self, text: &str) -> Result<usize, String> {
        let hits: Vec<usize> = self.texts.iter().enumerate().filter(|(_, t)| t.as_str() == text).map(|(i, _)| i).collect();
        match hits.as_slice() {
            [i] => Ok(*i),
            _ => Err(format!("글 \"{text}\"인 문단이 {}개", hits.len())),
        }
    }

    fn diff(&self, other: &Model) -> Option<String> {
        if self.texts.len() != other.texts.len() {
            return Some(format!("문단 수 {} / {}", self.texts.len(), other.texts.len()));
        }
        for i in 0..self.texts.len() {
            if self.texts[i] != other.texts[i] {
                return Some(format!("문단 {i} 글: 기대 \"{}\" / 실제 \"{}\"", self.texts[i], other.texts[i]));
            }
            if self.lines[i] != other.lines[i] {
                return Some(format!(
                    "문단 {i}(\"{}\") 모양 줄\n    기대 {}\n    실제 {}",
                    self.texts[i],
                    self.lines[i].render(),
                    other.lines[i].render()
                ));
            }
        }
        None
    }
}

// ---- 위치와 명령 ----

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

/// 문단 6(표)의 칸 `cell`의 문단 `para`.
fn cell(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset, cell: vec![CellStep { control: 0, cell, para }] }
}

fn chars(start: TextPos, end: TextPos, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start, end, props }
}

fn paras(start: TextPos, end: TextPos, props: ParaProps) -> EditCmd {
    EditCmd::FormatParas { start, end, props }
}

fn bold() -> CharProps {
    CharProps { bold: Some(true), ..CharProps::default() }
}

fn align(a: Align) -> ParaProps {
    ParaProps { align: Some(a), ..ParaProps::default() }
}

/// `text`의 글자(스칼라) `[s,e)`.
fn sub(text: &str, s: usize, e: usize) -> String {
    text.chars().skip(s).take(e - s).collect()
}

// ---- 시험 문서의 글(testkit `format_fixture`) ----

const P1: &str = "하나둘셋넷다섯";
const P2: &str = "둘째 문단 글";
const P3: &str = "셋째 문단 글";
const P5: &str = "다섯째 문단";
const CELL0: &str = "칸 첫째";

// ---- 항목 ----

/// 기대 모형을 만드는 함수: (원본에서 시작한 기대, 제품 엔진이 편집 직후 말하는 모형) → 기대를 고친다.
type ExpectFn = Box<dyn Fn(&mut Model, &Model) -> Result<(), String>>;

struct Item {
    /// `A_bold` 같은 이름(앞붙이·확장자 제외).
    name: &'static str,
    /// 무엇을 고쳤나(어느 문단 어느 글자).
    what: String,
    /// 한컴에서 볼 것.
    look: String,
    orig: Vec<u8>,
    /// 한 줄이 `apply` 한 번(한 명령 묶음).
    steps: Vec<Vec<EditCmd>>,
    /// 고친 뒤 되돌리기를 몇 번 하고 저장하나.
    undos: usize,
    /// 잠겨서 건너뛴 문단 수(마지막 `apply`의 `skipped`)가 이래야 한다.
    skipped: Option<u32>,
    expect: ExpectFn,
    /// 글꼴 항목: 글꼴 바꾸기가 막힌 문서면 건너뛴다.
    font: bool,
}

fn item(name: &'static str, what: String, look: &str, orig: Vec<u8>, steps: Vec<Vec<EditCmd>>, expect: ExpectFn) -> Item {
    Item { name, what, look: look.to_string(), orig, steps, undos: 0, skipped: None, expect, font: false }
}

enum Outcome {
    /// 만들었다. 바이트와 한 줄 결과.
    Made { bytes: Vec<u8>, result: String, grafted: u32, restyled: u32 },
    /// 저장이 거절됐다(오류 아님).
    Refused(String),
    /// 이 형식에서는 건너뛴다.
    Skipped(String),
}

struct Row {
    file: String,
    what: String,
    look: String,
    out: Outcome,
}

fn open(bytes: &[u8]) -> Result<DocEngine, String> {
    let mut e = DocEngine::open(bytes).map_err(|e| format!("열기: {:?} {}", e.code, e.detail))?;
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    Ok(e)
}

fn reopen_model(bytes: &[u8]) -> Result<Model, String> {
    let core = DocumentCore::from_bytes(bytes).map_err(|e| format!("다시 열기: {e:?}"))?;
    Model::from_core(&core)
}

fn build(it: &Item, hwpx: bool) -> Result<Row, String> {
    let ext = if hwpx { "hwpx" } else { "hwp" };
    let file = format!("{ext}_{}.{ext}", it.name);
    let row = |out: Outcome| Row { file: file.clone(), what: it.what.clone(), look: it.look.clone(), out };

    let mut e = open(&it.orig).map_err(|m| format!("{file}: {m}"))?;
    let orig_model = Model::from_core(e.core_for_test()).map_err(|m| format!("{file}: 원본 읽기: {m}"))?;
    let orig_pages = e.page_count();

    let mut last_skipped = 0;
    for step in &it.steps {
        match e.apply(step, 0) {
            Ok(r) => last_skipped = r.skipped,
            Err(err) if it.font && err.code == ErrorCode::FontNotAllowed => {
                return Ok(row(Outcome::Skipped(format!(
                    "이 형식의 시험 문서는 글꼴 바꾸기를 막는 문서입니다(오류 {:?}: {}). 바꾸면 머리의 글꼴 구성이 달라져 저장이 거절될 문서라 편집 때 먼저 막습니다.",
                    err.code, err.detail
                ))));
            }
            Err(err) => return Err(format!("{file}: 고치기 {:?} {}", err.code, err.detail)),
        }
    }
    if let Some(want) = it.skipped {
        if last_skipped != want {
            return Err(format!("{file}: 건너뛴 문단 수 {last_skipped}, 기대 {want}"));
        }
    }
    for _ in 0..it.undos {
        e.undo(0).map_err(|err| format!("{file}: 되돌리기 {:?}", err.code))?.ok_or_else(|| format!("{file}: 되돌릴 것이 없음"))?;
    }
    let edited_pages = e.page_count();

    // 기대 모형: 원본에서 뜻한 곳만 고친다. 편집 직후의 엔진 모형이 이것과 같아야 한다.
    let engine_model = Model::from_core(e.core_for_test()).map_err(|m| format!("{file}: 편집 직후 읽기: {m}"))?;
    let mut expected = orig_model.clone();
    (it.expect)(&mut expected, &engine_model).map_err(|m| format!("{file}: 기대 만들기: {m}"))?;
    if let Some(d) = expected.diff(&engine_model) {
        return Err(format!("{file}: 편집 직후 문서가 뜻한 것과 다름: {d}"));
    }

    let snap = e.export_for_save().map_err(|err| format!("{file}: 내보내기 {:?} {}", err.code, err.detail))?;
    let (out, report) = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok(v) => v,
        Err(err) => return Ok(row(Outcome::Refused(format!("병합 거절: {err}")))),
    };
    if let Err(f) = verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        return Ok(row(Outcome::Refused(format!("단위 검사 거절: {f:?}"))));
    }
    let v = match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(v) => v,
        Err(VerifyFailure::PageCount { preserved, r1 }) => {
            return Ok(row(Outcome::Refused(format!("쪽 수 다름(보존본 {preserved}쪽, rhwp 저장본 {r1}쪽)"))));
        }
        Err(f) => return Ok(row(Outcome::Refused(format!("검증 거절: {f:?}")))),
    };

    // 자체 검사: 저장한 바이트를 다시 열어 뜻한 문단·뜻한 글자 범위의 뜻한 값인지, 고치지 않은 문단은 원본과 같은지.
    let back = reopen_model(&out).map_err(|m| format!("{file}: {m}"))?;
    if let Some(d) = expected.diff(&back) {
        return Err(format!("{file}: 저장본이 뜻한 것과 다름(파일을 쓰지 않음): {d}"));
    }
    let saved_pages = DocEngine::open(&out).ok().map(|d| d.page_count());
    let mut result = format!(
        "검증 통과(보존본 {}쪽, rhwp 저장본 {}쪽). 자체 검사 통과({}문단 모양·글 대조). 쪽 수: 원본 {orig_pages}, 편집 직후 {edited_pages}",
        v.page_count,
        v.r1_page_count,
        back.lines.len()
    );
    if let Some(p) = saved_pages {
        let _ = write!(result, ", 저장본 {p}");
    }
    if it.skipped.is_some() {
        let _ = write!(result, ". 잠겨서 건너뛴 문단 {last_skipped}개");
    }
    let _ = write!(
        result,
        ". 병합: 원본 그대로 {}·줄 배치 이식 {}·새로 쓴 문단 단위 {}",
        report.kept, report.grafted, report.rewritten
    );
    if !hwpx {
        let _ = write!(result, "·스타일이 바뀌어 줄 배치를 따로 다룬 단위 {}", report.restyled);
    }
    if !report.header_appended.is_empty() {
        let added: Vec<String> = report.header_appended.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let _ = write!(result, ". 머리에 덧붙임: {}", added.join(", "));
    }
    if it.undos > 0 || it.name.starts_with('Q') {
        let _ = write!(
            result,
            ". 받은 파일과 바이트가 {}",
            if out == it.orig { "같음" } else { "다름" }
        );
    }
    Ok(row(Outcome::Made { bytes: out, result, grafted: report.grafted, restyled: report.restyled }))
}

/// 시험 문서에서 `format_walk`로 문단 `i`의 현재 글꼴(첫 구간)을 읽는다.
fn first_font(m: &Model, i: usize) -> Option<String> {
    m.lines.get(i).and_then(|l| l.runs.first()).map(|r| r.v[C_FONT].clone())
}

fn items(hwpx: bool) -> Result<Vec<Item>, String> {
    let base = format_fixture(hwpx);
    let heads = format_fixture_with(hwpx, true);
    let locked = locked_format_fixture(hwpx);
    let mut v: Vec<Item> = Vec::new();

    // 받은 원본 그대로(견줄 기준).
    v.push(item(
        "Z0_orig",
        "받은 원본 그대로(빛글 모양 시험 문서)".into(),
        "열리는가. 문단 8개: \"첫 문단 글\" 등 글 문단 6개, 2×2 표(칸 안에 겹친 표 하나), \"표 뒤 문단\". 아래 모든 파일은 이 파일과 견줍니다",
        base.clone(),
        vec![],
        Box::new(|_, _| Ok(())),
    ));
    v.push(item(
        "Z1_orig_heads",
        "받은 원본 그대로(글머리표 모양 하나와 번호 모양 하나를 더한 시험 문서). M·N의 기준".into(),
        "열리는가. Z0과 글·모양이 같아 보이는가(문서 정보에 쓰이지 않는 글머리표·번호 모양이 하나씩 더 있을 뿐)",
        heads.clone(),
        vec![],
        Box::new(|_, _| Ok(())),
    ));
    v.push(item(
        "Z2_orig_locked",
        "받은 원본 그대로(홀수 번째 문단이 잠긴 시험 문서). T의 기준".into(),
        "열리는가. 글 문단 10개가 한 쪽에 있는가",
        locked.clone(),
        vec![],
        Box::new(|_, _| Ok(())),
    ));

    // A 굵게: 둘째 문단 "하나둘셋넷다섯"의 3~4번째 글자.
    v.push(item(
        "A_bold",
        format!("둘째 문단 \"{P1}\"의 3~4번째 글자(\"{}\")만 굵게", sub(P1, 2, 4)),
        "\"둘셋\"만 굵은가(앞 \"하나\"와 뒤 \"넷다섯\"은 보통). 줄 나눔·쪽 나눔이 Z0과 같은가",
        base.clone(),
        vec![vec![chars(body(1, 2), body(1, 4), bold())]],
        Box::new(|m, _| {
            let i = m.idx(P1)?;
            m.lines[i].set_chars(2, 4, &[(C_BOLD, "true")])
        }),
    ));
    // B 기울임+밑줄: 셋째 문단 "둘째 문단 글"의 4~5번째 글자.
    v.push(item(
        "B_italic_underline",
        format!("셋째 문단 \"{P2}\"의 4~5번째 글자(\"{}\")에 기울임과 밑줄을 함께", sub(P2, 3, 5)),
        "\"문단\"만 기울어지고 밑줄이 그어졌는가(한 파일에 둘 다). 나머지 글은 보통인가",
        base.clone(),
        vec![vec![chars(body(2, 3), body(2, 5), CharProps { italic: Some(true), underline: Some(true), ..CharProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P2)?;
            m.lines[i].set_chars(3, 5, &[(C_ITALIC, "true"), (C_UNDER, "true")])
        }),
    ));
    // C 크기 키우기: 넷째 문단 "셋째 문단 글"의 1~3번째 글자를 18pt로.
    v.push(item(
        "C_size",
        format!("넷째 문단 \"{P3}\"의 1~3번째 글자(\"{}\")를 18pt로 키움", sub(P3, 0, 3)),
        "\"셋째 \"만 커졌는가(글자 크기 18). 커진 글 때문에 그 줄의 높이·줄 나눔이 자연스러운가. 한컴이 줄을 다시 나누는가(따로 물을 것 ①)",
        base.clone(),
        vec![vec![chars(body(3, 0), body(3, 3), CharProps { size: Some(1800), ..CharProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P3)?;
            m.lines[i].set_chars(0, 3, &[(C_SIZE, "1800")])
        }),
    ));
    // D 글자 색: 여섯째 문단 "다섯째 문단"의 1~3번째 글자를 #c00000(진한 빨강).
    v.push(item(
        "D_color",
        format!("여섯째 문단 \"{P5}\"의 1~3번째 글자(\"{}\")를 진한 빨강(#c00000)으로", sub(P5, 0, 3)),
        "\"다섯째\"만 진한 빨강(R 192, G 0, B 0)인가. 파랑이나 다른 색으로 보이지 않는가(빨강·파랑 자리가 바뀌면 안 됨)",
        base.clone(),
        vec![vec![chars(body(5, 0), body(5, 3), CharProps { color: Some("#c00000".into()), ..CharProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P5)?;
            // format_walk는 저장된 색값(한컴 값 순서: 0x00BBGGRR)을 그대로 적는다. #c00000(R=c0) → 0000c0.
            m.lines[i].set_chars(0, 3, &[(C_COLOR, "#0000c0")])
        }),
    ));
    // E·F 글꼴: 문서에 이미 있는 글꼴 / 문서에 없던 글꼴.
    {
        let probe = open(&base)?;
        let m0 = Model::from_core(probe.core_for_test())?;
        let i1 = m0.idx(P1)?;
        let cur = first_font(&m0, i1).ok_or("글꼴 읽기")?;
        let in_doc: Vec<String> = probe
            .core_for_test()
            .document()
            .doc_info
            .font_faces
            .first()
            .map(|l| l.iter().map(|f| f.name.clone()).collect())
            .unwrap_or_default();
        let other = in_doc.iter().find(|n| **n != cur).cloned();
        let fresh = bitgeul_core::protocol::FIXED_FONTS.iter().find(|n| !in_doc.iter().any(|d| d == **n)).map(|s| (*s).to_string());
        {
            if let Some(name) = other {
                let n2 = name.clone();
                let mut it = item(
                    "E_font_in_doc",
                    format!("글꼴 바꾸기(문서에 이미 있는 글꼴): 둘째 문단 \"{P1}\"의 1~4번째 글자(\"{}\") → \"{name}\"(지금은 \"{cur}\")", sub(P1, 0, 4)),
                    &format!("\"하나둘셋\"만 \"{name}\" 글꼴로 보이는가(글꼴 이름 줄에서도 확인). 나머지 글은 \"{cur}\"인가. 글꼴 목록에 같은 이름이 둘 생기지 않았는가"),
                    base.clone(),
                    vec![vec![chars(body(1, 0), body(1, 4), CharProps { font: Some(name), ..CharProps::default() })]],
                    Box::new(move |m, _| {
                        let i = m.idx(P1)?;
                        m.lines[i].set_chars(0, 4, &[(C_FONT, n2.as_str())])
                    }),
                );
                it.font = true;
                v.push(it);
            }
        }
        if let Some(name) = fresh {
            let n2 = name.clone();
            let mut it = item(
                "F_font_new",
                format!("글꼴 바꾸기(문서에 없던 글꼴): 셋째 문단 \"{P2}\"의 1~3번째 글자(\"{}\") → \"{name}\"", sub(P2, 0, 3)),
                &format!("\"둘째 \"만 \"{name}\" 글꼴로 보이는가. 문서 글꼴 목록에 \"{name}\"이 새로 생겼어도 열릴 때 오류가 없는가(언어 칸마다 새 글꼴 이름이 일곱 개 더해진다)"),
                base.clone(),
                vec![vec![chars(body(2, 0), body(2, 3), CharProps { font: Some(name), ..CharProps::default() })]],
                Box::new(move |m, _| {
                    let i = m.idx(P2)?;
                    m.lines[i].set_chars(0, 3, &[(C_FONT, n2.as_str())])
                }),
            );
            it.font = true;
            v.push(it);
        }
    }

    // G 가운데 정렬.
    v.push(item(
        "G_center",
        format!("둘째 문단 \"{P1}\" 전체를 가운데 정렬"),
        "그 문단만 줄 가운데에 오는가. 위아래 문단은 그대로(양쪽 정렬)인가",
        base.clone(),
        vec![vec![paras(body(1, 0), body(1, 0), align(Align::Center))]],
        Box::new(|m, _| {
            let i = m.idx(P1)?;
            m.lines[i].set_para(&[(P_ALIGN, "center")]);
            Ok(())
        }),
    ));
    // H 배분·나눔 정렬.
    v.push(item(
        "H1_distribute",
        format!("셋째 문단 \"{P2}\" 전체를 배분 정렬"),
        "그 문단 글자가 줄 너비에 고르게 퍼지는가(글자 사이가 벌어짐). 나머지 문단은 그대로인가",
        base.clone(),
        vec![vec![paras(body(2, 0), body(2, 0), align(Align::Distribute))]],
        Box::new(|m, _| {
            let i = m.idx(P2)?;
            m.lines[i].set_para(&[(P_ALIGN, "distribute")]);
            Ok(())
        }),
    ));
    v.push(item(
        "H2_split",
        format!("넷째 문단 \"{P3}\" 전체를 나눔 정렬"),
        "그 문단이 나눔 정렬로 보이는가(한컴의 \"나눔\"). 나머지 문단은 그대로인가",
        base.clone(),
        vec![vec![paras(body(3, 0), body(3, 0), align(Align::Split))]],
        Box::new(|m, _| {
            let i = m.idx(P3)?;
            m.lines[i].set_para(&[(P_ALIGN, "split")]);
            Ok(())
        }),
    ));
    // I 줄 간격.
    v.push(item(
        "I1_linespace_pct",
        format!("둘째 문단 \"{P1}\"의 줄 간격을 글자 크기의 200%로"),
        "그 문단의 줄 높이가 커졌는가(\"줄 간격 200%\"). 한컴이 줄을 다시 나누는가(따로 물을 것 ①)",
        base.clone(),
        vec![vec![paras(body(1, 0), body(1, 0), ParaProps { line_spacing: Some(LineSpacing::Percent(200)), ..ParaProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P1)?;
            m.lines[i].set_para(&[(P_LINE, "percent:200")]);
            Ok(())
        }),
    ));
    v.push(item(
        "I2_linespace_fixed",
        format!("셋째 문단 \"{P2}\"의 줄 간격을 고정 20pt로"),
        "줄 간격이 \"고정값 20pt\"로 보이는가. 글자가 잘리거나 겹치지 않는가",
        base.clone(),
        vec![vec![paras(body(2, 0), body(2, 0), ParaProps { line_spacing: Some(LineSpacing::Fixed(2000)), ..ParaProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P2)?;
            m.lines[i].set_para(&[(P_LINE, "fixed:2000")]);
            Ok(())
        }),
    ));
    // J 들여쓰기·왼쪽 여백.
    v.push(item(
        "J1_indent",
        format!("둘째 문단 \"{P1}\"의 첫 줄 들여쓰기 10pt"),
        "그 문단 첫 줄이 10pt 들어가 시작하는가(문단 모양의 \"첫 줄 들여쓰기\"). 나머지 문단은 그대로인가",
        base.clone(),
        vec![vec![paras(body(1, 0), body(1, 0), ParaProps { indent: Some(1000), ..ParaProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P1)?;
            m.lines[i].set_para(&[(P_INDENT, "1000")]);
            Ok(())
        }),
    ));
    v.push(item(
        "J2_margin_left",
        format!("셋째 문단 \"{P2}\"의 왼쪽 여백 20pt"),
        "그 문단이 왼쪽에서 20pt 들어가 있는가(문단 모양의 \"왼쪽 여백\"). 나머지 문단은 그대로인가",
        base.clone(),
        vec![vec![paras(body(2, 0), body(2, 0), ParaProps { margin_left: Some(2000), ..ParaProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P2)?;
            m.lines[i].set_para(&[(P_LEFT, "2000")]);
            Ok(())
        }),
    ));
    // K 문단 위아래 간격.
    v.push(item(
        "K_space",
        format!("둘째 문단 \"{P1}\"의 문단 위 간격 10pt와 문단 아래 간격 10pt(한 번에)"),
        "그 문단 위와 아래가 10pt씩 벌어졌는가(앞뒤 문단과의 사이). 쪽 나눔이 Z0과 같은가",
        base.clone(),
        vec![vec![paras(body(1, 0), body(1, 0), ParaProps { space_before: Some(1000), space_after: Some(1000), ..ParaProps::default() })]],
        Box::new(|m, _| {
            let i = m.idx(P1)?;
            m.lines[i].set_para(&[(P_BEFORE, "1000"), (P_AFTER, "1000")]);
            Ok(())
        }),
    ));

    // L 스타일 적용: 문서의 문단 스타일 하나(바탕글이 아닌 것)를 셋째 문단에.
    {
        let mut probe = open(&base)?;
        let cat = probe.catalog().map_err(|e| format!("목록 읽기 {:?}", e.code))?;
        let m0 = Model::from_core(probe.core_for_test())?;
        let i2 = m0.idx(P2)?;
        let cur = m0.lines[i2].style.clone();
        {
            if let Some(st) = cat.styles.iter().find(|s| s.name != cur) {
                let (id, name) = (st.id, st.name.clone());
                let n2 = name.clone();
                v.push(item(
                    "L_style",
                    format!("셋째 문단 \"{P2}\"에 문서의 스타일 \"{name}\"(번호 {id}, 지금은 \"{cur}\") 적용"),
                    &format!("그 문단의 스타일 이름 칸이 \"{name}\"인가. 그 문단의 글자·문단 모양이 스타일 정의대로 바뀌었는가. 줄 나눔을 한컴이 다시 하는가(따로 물을 것 ①). 다른 문단은 그대로인가"),
                    base.clone(),
                    vec![vec![EditCmd::ApplyStyle { start: body(2, 0), end: body(2, 0), style: id }]],
                    Box::new(move |m, eng| {
                        // 스타일이 어떤 글자·문단 모양을 끌고 오는지는 문서 정의에 달렸으므로 그 문단의 줄은 엔진 값을 쓰되,
                        // 스타일 이름과 글이 뜻한 대로인지, 다른 문단이 그대로인지(바깥 diff)는 단언한다.
                        let i = m.idx(P2)?;
                        if eng.lines[i].style != n2 {
                            return Err(format!("스타일 이름 \"{}\", 기대 \"{n2}\"", eng.lines[i].style));
                        }
                        m.lines[i] = eng.lines[i].clone();
                        Ok(())
                    }),
                ));
            }
        }
    }

    // M 글머리표, N 번호.
    {
        let mut probe = open(&heads)?;
        let cat = probe.catalog().map_err(|e| format!("목록 읽기 {:?}", e.code))?;
        let hd = |want: &'static str| -> ExpectFn {
            Box::new(move |m, eng| {
                let i = m.idx(P2)?;
                if !eng.lines[i].para[P_HEAD].starts_with(want) {
                    return Err(format!("머리 칸 \"{}\", 기대 \"{want}…\"", eng.lines[i].para[P_HEAD]));
                }
                m.lines[i] = eng.lines[i].clone();
                Ok(())
            })
        };
        if let Some(b) = cat.bullet {
            v.push(item(
                "M_bullet",
                format!("셋째 문단 \"{P2}\"에 글머리표(문서의 글머리표 모양 {b}번, '●') 켜기"),
                "그 문단 앞에 글머리표가 보이는가. 글 위치(들여쓰기)가 자연스러운가. 다른 문단은 그대로인가",
                heads.clone(),
                vec![vec![paras(body(2, 0), body(2, 0), ParaProps { head: Some(HeadSet::Bullet(b)), ..ParaProps::default() })]],
                hd("bullet"),
            ));
        }
        if let Some(n) = cat.numbering {
            v.push(item(
                "N1_number",
                format!("셋째 문단 \"{P2}\"에 번호(문서의 번호 모양 {n}번, \"1.\" 꼴) 켜기"),
                "그 문단 앞에 \"1.\"처럼 번호가 보이는가. 다른 문단은 그대로인가",
                heads.clone(),
                vec![vec![paras(body(2, 0), body(2, 0), ParaProps { head: Some(HeadSet::Number(n)), ..ParaProps::default() })]],
                hd("number"),
            ));
            v.push(item(
                "N2_number_level",
                format!("셋째 문단 \"{P2}\"에 번호를 켜고(첫 명령), 같은 문단의 수준을 한 단계 안쪽(수준 값 1, 0이 맨 바깥)으로(둘째 명령)"),
                "번호가 한 단계 안쪽 수준(둘째 수준)으로 보이는가(들여쓰기·번호 모양이 1수준과 다른가). 다른 문단은 그대로인가",
                heads.clone(),
                vec![
                    vec![paras(body(2, 0), body(2, 0), ParaProps { head: Some(HeadSet::Number(n)), ..ParaProps::default() })],
                    vec![paras(body(2, 0), body(2, 0), ParaProps { head: Some(HeadSet::Level(1)), ..ParaProps::default() })],
                ],
                Box::new(move |m, eng| {
                    let i = m.idx(P2)?;
                    let head = &eng.lines[i].para[P_HEAD];
                    if head != "number:1" {
                        return Err(format!("머리 칸 \"{head}\", 기대 \"number:1\""));
                    }
                    m.lines[i] = eng.lines[i].clone();
                    Ok(())
                }),
            ));
        }
    }

    // O 표 칸 안 문단에 굵게 + 가운데.
    v.push(item(
        "O_cell",
        format!("표 첫 칸의 첫 문단 \"{CELL0}\"의 3~4번째 글자(\"{}\")를 굵게, 그 문단 전체를 가운데 정렬(한 번에)", sub(CELL0, 2, 4)),
        "표 첫 칸의 \"칸 첫째\" 문단이 가운데에 오고 \"첫째\"만 굵은가. 같은 칸의 다음 두 문단과 다른 칸·표 테두리·표 크기는 그대로인가",
        base.clone(),
        vec![vec![chars(cell(0, 0, 2), cell(0, 0, 4), bold()), paras(cell(0, 0, 0), cell(0, 0, 0), align(Align::Center))]],
        Box::new(|m, _| {
            let i = m.idx(CELL0)?;
            m.lines[i].set_chars(2, 4, &[(C_BOLD, "true")])?;
            m.lines[i].set_para(&[(P_ALIGN, "center")]);
            Ok(())
        }),
    ));
    // P 문단 셋에 걸친 굵게.
    v.push(item(
        "P_bold_3paras",
        format!(
            "문단 셋에 걸쳐 굵게: 둘째 문단 \"{P1}\"의 4번째 글자부터 끝(\"{}\"), 셋째 문단 \"{P2}\" 전체, 넷째 문단 \"{P3}\"의 처음부터 4번째 글자(\"{}\")",
            sub(P1, 3, 7),
            sub(P3, 0, 4)
        ),
        "굵은 곳이 \"셋넷다섯\"(둘째 문단 뒤쪽), \"둘째 문단 글\" 전체, \"셋째 문\"(넷째 문단 앞쪽)뿐인가. 되돌리기 한 번에 모두 풀리는지는 앱에서 볼 것(여기서는 파일만 봄)",
        base.clone(),
        vec![vec![chars(body(1, 3), body(3, 4), bold())]],
        Box::new(|m, _| {
            let (a, b, c) = (m.idx(P1)?, m.idx(P2)?, m.idx(P3)?);
            m.lines[a].set_chars(3, 7, &[(C_BOLD, "true")])?;
            m.lines[b].set_chars(0, 7, &[(C_BOLD, "true")])?;
            m.lines[c].set_chars(0, 4, &[(C_BOLD, "true")])
        }),
    ));

    // Q 크기를 바꿨다가 되돌린 뒤 저장.
    let size_chars = |size| chars(body(1, 0), body(1, 4), CharProps { size: Some(size), ..CharProps::default() });
    let mut q1 = item(
        "Q1_size_undo",
        format!("둘째 문단 \"{P1}\"의 1~4번째 글자를 18pt로 키웠다가 되돌리기(Ctrl+Z)로 되돌린 뒤 저장"),
        "받은 파일(Z0)과 똑같이 보이는가(글 크기 변화 없음). 같음/다름은 \"결과\" 칸에 적힌 바이트 비교를 볼 것",
        base.clone(),
        vec![vec![size_chars(1800)]],
        Box::new(|_, _| Ok(())),
    );
    q1.undos = 1;
    v.push(q1);
    v.push(item(
        "Q2_size_back",
        format!("둘째 문단 \"{P1}\"의 1~4번째 글자를 18pt로 키웠다가 다시 원래 크기(10pt)로 바꾼 뒤 저장(되돌리기가 아니라 명령으로)"),
        "받은 파일(Z0)과 똑같이 보이는가. 글자 크기 값이 원래와 같은가",
        base.clone(),
        vec![vec![size_chars(1800)], vec![size_chars(1000)]],
        Box::new(|_, _| Ok(())),
    ));

    // R 선택 없이 굵게를 켜고 친 글.
    v.push(item(
        "R_caret_bold_type",
        format!("둘째 문단 \"{P1}\" 끝에서 굵게를 켜고 \"새글\"을 침(명령 묶음: 글 넣기 + 새 글만 굵게)"),
        "\"새글\"만 굵고 앞 글(\"하나둘셋넷다섯\")은 보통인가",
        base.clone(),
        vec![vec![
            EditCmd::InsertText { at: body(1, 7), text: "새글".to_string() },
            chars(body(1, 7), body(1, 9), bold()),
        ]],
        Box::new(|m, _| {
            let i = m.idx(P1)?;
            m.lines[i].insert(7, 2)?;
            m.lines[i].set_chars(7, 9, &[(C_BOLD, "true")])?;
            m.texts[i] = format!("{P1}새글");
            Ok(())
        }),
    ));

    // S 글 고침 + 모양 고침.
    v.push(item(
        "S_text_and_format",
        format!(
            "한 문서에: 둘째 문단 \"{P1}\" 맨 앞에 \"앞\" 넣기, 넷째 문단 \"{P3}\"의 1~3번째 글자 굵게, 여섯째 문단 \"{P5}\" 가운데 정렬(세 번 따로 고침)"
        ),
        "둘째 문단이 \"앞하나둘셋넷다섯\"이고, 넷째 문단 \"셋째 \"만 굵고, 여섯째 문단이 가운데인가. 글이 들어가 줄이 바뀐 곳 말고는 Z0과 같은가",
        base.clone(),
        vec![
            vec![EditCmd::InsertText { at: body(1, 0), text: "앞".to_string() }],
            vec![chars(body(3, 0), body(3, 3), bold())],
            vec![paras(body(5, 0), body(5, 0), align(Align::Center))],
        ],
        Box::new(|m, _| {
            let (a, c, e) = (m.idx(P1)?, m.idx(P3)?, m.idx(P5)?);
            m.lines[a].insert(0, 1)?;
            m.texts[a] = format!("앞{P1}");
            m.lines[c].set_chars(0, 3, &[(C_BOLD, "true")])?;
            m.lines[e].set_para(&[(P_ALIGN, "center")]);
            Ok(())
        }),
    ));

    // T 잠긴 문단이 섞인 문서에서 여러 문단 모양.
    {
        let probe = open(&locked)?;
        let n = Model::from_core(probe.core_for_test())?.texts.len();
        let last = u32::try_from(n).map_err(|_| "문단 수")? - 1;
        let mut t = item(
            "T_locked_center",
            format!("잠긴 문단이 섞인 문서(홀수 번째 문단 잠김, 문단 {n}개)의 처음부터 끝 문단까지 가운데 정렬 한 번"),
            "열린 문단(앞에서 세어 1·3·5·7·9번째)만 가운데이고, 잠겨 있던 문단(2·4·6·8·10번째)은 그대로(양쪽 정렬)인가",
            locked.clone(),
            vec![vec![paras(body(0, 0), body(last, 0), align(Align::Center))]],
            Box::new(move |m, eng| {
                // 열린 문단(0·2·4·6·8번째, 0부터)만 가운데로 바뀌고 잠긴 문단은 원본 그대로여야 한다.
                for i in 0..m.lines.len() {
                    if i % 2 == 0 {
                        m.lines[i].set_para(&[(P_ALIGN, "center")]);
                    }
                }
                let _ = eng;
                Ok(())
            }),
        );
        t.skipped = Some(u32::try_from(n / 2).map_err(|_| "문단 수")?);
        v.push(t);
    }

    Ok(v)
}

// ---- 단축키 표 ----

struct KeyRow {
    action: String,
    win: String,
    mac: String,
}

/// `shortcuts.ts`의 `build()`가 만드는 표와 같은 21줄. 글자 규칙이 달라지면 `check_shortcuts`가 알린다.
fn shortcut_rows() -> Vec<KeyRow> {
    let mut v = Vec::new();
    let mut add = |action: String, win: String, mac: String| v.push(KeyRow { action, win, mac });
    for (name, l) in [("굵게 켜고 끄기", 'B'), ("기울임 켜고 끄기", 'I'), ("밑줄 켜고 끄기", 'U')] {
        add(name.into(), format!("Ctrl+{l}"), format!("Cmd+{l}"));
        add(name.into(), format!("Alt+Shift+{l}"), format!("Option+Shift+{l}"));
    }
    for (name_up, up, name_down, down) in [
        ("글자 크기 1pt 키우기", 'E', "글자 크기 1pt 줄이기", 'R'),
        ("자간 1%p 넓히기", 'W', "자간 1%p 좁히기", 'N'),
        ("장평 1%p 넓히기", 'K', "장평 1%p 좁히기", 'J'),
        ("줄 간격 10%p 늘리기(고정이면 1pt)", 'Z', "줄 간격 10%p 줄이기(고정이면 1pt)", 'A'),
    ] {
        add(name_up.into(), format!("Alt+Shift+{up}"), format!("Option+Shift+{up}"));
        add(name_down.into(), format!("Alt+Shift+{down}"), format!("Option+Shift+{down}"));
    }
    for (name, l) in [("왼쪽 정렬", 'L'), ("가운데 정렬", 'C'), ("오른쪽 정렬", 'R'), ("양쪽 정렬", 'M')] {
        add(name.into(), format!("Ctrl+Shift+{l}"), format!("Cmd+Shift+{l}"));
    }
    add("글자 도구 열기".into(), "Alt+L".into(), "Option+L".into());
    add("문단 명령 목록(입력 막대에 \"/\")".into(), "Alt+T".into(), "Option+T".into());
    add("스타일 목록(입력 막대에 \"/스타일 \")".into(), "F6".into(), "F6".into());
    v
}

/// `shortcut_rows`가 `shortcuts.ts`와 어긋나지 않는지 글자로 견준다.
fn check_shortcuts() -> Result<(), String> {
    for needle in [
        "['bold', 'B']",
        "['italic', 'I']",
        "['underline', 'U']",
        "['size', 'E', 100, 'R']",
        "['spacing', 'W', 1, 'N']",
        "['ratio', 'K', 1, 'J']",
        "['line', 'Z', 1, 'A']",
        "['left', 'L']",
        "['center', 'C']",
        "['right', 'R']",
        "['justify', 'M']",
        "'Alt+L'",
        "'Alt+T'",
        "'F6'",
        "'/스타일 '",
        "`Alt+Shift+${L}`",
        "`Ctrl+Shift+${L}`",
    ] {
        if !SHORTCUTS_TS.contains(needle) {
            return Err(format!("shortcuts.ts가 이 프로그램의 단축키 표와 어긋남(\"{needle}\"이 없음). 프로그램의 shortcut_rows를 고칠 것"));
        }
    }
    Ok(())
}

// ---- 안내문 ----

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn readme(rows: &[Row], font_note: &[String]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# 빛글 글자·문단 모양(M3d) 한컴 한글 확인 꾸러미\n\n\
         빛글이 글자 모양(굵게·기울임·밑줄·크기·색·글꼴)과 문단 모양(정렬·줄 간격·들여쓰기·여백·문단 간격·글머리표·번호·스타일)을 \
         바꿔 저장한 파일입니다. **한컴 한글에서 열어 보고, 아래 표의 \"한컴에서 볼 것\"과 맨 아래 물음에 답해 주세요.**\n\n\
         모든 파일은 빛글 시험 문서(testkit)로 만들었습니다. 고친 파일은 빛글이 저장하는 길 그대로\
         (편집 명령 → 원본 보존 병합 → 단위 검사 → 검증) 만든 것이고, 고치지 않은 부분은 원본 바이트 그대로입니다. \
         파일을 쓰기 전에 프로그램이 저장본을 다시 열어 \"뜻한 문단의 뜻한 글자만 뜻한 값으로 바뀌었고 나머지 문단은 \
         원본과 같은지\" 한 줄씩 견줬습니다(어긋나면 파일을 만들지 않고 프로그램이 멈춥니다).\n\n\
         문단 번호는 문서 처음부터 센 번호(1번째 문단 = 첫 문단)입니다. 글자 번호는 문단 안에서 1번째 글자부터 셉니다.\n\n\
         `Z0`~`Z2`는 **받은 원본 그대로**입니다. 먼저 이 셋이 열리는지 보고, 나머지를 같은 모양의 Z와 견주세요\
         (A~L·O~S는 Z0, M·N은 Z1, T는 Z2). 파일 이름 앞의 `hwp_`·`hwpx_`가 형식입니다.\n"
    );

    let _ = writeln!(s, "## 파일\n");
    let _ = writeln!(s, "| 파일 | 무엇을 고쳤나 | 한컴에서 볼 것 |\n|---|---|---|");
    for r in rows {
        if let Outcome::Made { .. } = r.out {
            let _ = writeln!(s, "| `{}` | {} | {} |", r.file, md_cell(&r.what), md_cell(&r.look));
        }
    }

    let _ = writeln!(s, "\n## 만들어지지 않은 것\n");
    let mut any = false;
    for r in rows {
        match &r.out {
            Outcome::Refused(why) => {
                any = true;
                let _ = writeln!(s, "- `{}`: **거절됨** — {}. 빛글이 저장을 거절하는 고침이라 파일을 만들지 않았습니다(받은 파일은 그대로 남습니다). 고침: {}", r.file, md_cell(why), md_cell(&r.what));
            }
            Outcome::Skipped(why) => {
                any = true;
                let _ = writeln!(s, "- `{}`: **건너뜀** — {}", r.file, md_cell(why));
            }
            Outcome::Made { .. } => {}
        }
    }
    for n in font_note {
        any = true;
        let _ = writeln!(s, "- {n}");
    }
    if !any {
        let _ = writeln!(s, "- 없음(모든 항목이 두 형식으로 만들어졌습니다).");
    }

    let _ = writeln!(s, "\n## 저장 결과(프로그램이 적은 것)\n");
    let _ = writeln!(s, "| 파일 | 결과 |\n|---|---|");
    for r in rows {
        if let Outcome::Made { result, .. } = &r.out {
            let _ = writeln!(s, "| `{}` | {} |", r.file, md_cell(result));
        }
    }
    let _ = writeln!(
        s,
        "\n\"받은 파일과 바이트가 같음/다름\"은 Q 파일만의 물음입니다. 크기를 바꿨다가 되돌린 뒤 저장한 파일이 받은 파일과 똑같은 바이트인지 \
         적었습니다. **다름이어도 오류가 아닙니다.** hwp는 모양을 바꾸면 문서 정보에 새 모양이 하나 남아 같지 않을 수 있다고 알려져 있습니다. \
         한컴에서는 겉모습이 같은지만 봐 주세요."
    );

    let _ = writeln!(
        s,
        "\n## 파일마다 공통으로 볼 것\n\n\
         1. 오류·손상·\"복구\" 알림 없이 열리는가.\n\
         2. 고친 곳이 위 표의 \"무엇을 고쳤나\"대로 보이는가.\n\
         3. 고치지 않은 곳(다른 문단, 표, 쪽 나눔, 쪽 수)이 같은 모양의 Z 파일과 같은가.\n\
         4. 한컴에서 \"다른 이름으로 저장\"이 되는가(저장 뒤 다시 열어도 같은가).\n"
    );

    let named = |pick: &dyn Fn(u32, u32) -> bool| -> String {
        let v: Vec<String> = rows
            .iter()
            .filter(|r| r.file.ends_with(".hwp"))
            .filter_map(|r| match &r.out {
                Outcome::Made { grafted, restyled, .. } if pick(*grafted, *restyled) => Some(format!("`{}`", r.file)),
                _ => None,
            })
            .collect();
        if v.is_empty() { "(없음)".to_string() } else { v.join(", ") }
    };
    let lineseg_files = format!(
        "  - 줄 배치를 비운 파일(이 꾸러미 기준): {}\n  - 고치지 않은 문단에 rhwp가 다시 계산한 줄 배치가 들어간 파일: {}\n",
        named(&|_, r| r > 0),
        named(&|g, _| g > 0)
    );
    let _ = writeln!(
        s,
        "## 따로 물을 것\n\n\
         ### ① 줄 배치(hwp)\n\n\
         hwp 파일에는 문단마다 \"줄 배치 정보\"(각 줄이 글의 어디서 시작하고 어느 높이에 있는지 적은 값)가 들어 있습니다. \
         빛글은 모양을 바꾼 문단의 줄 배치를 rhwp가 다시 계산한 값으로 쓰고, 고치지 않은 문단 가운데 줄이 다시 나뉜 문단에도 \
         그 값을 옮겨 적습니다. **스타일을 적용한 문단(L)만은 줄 배치를 비우고**(한컴이 열 때 다시 나누도록) 저장합니다. \
         \n{lineseg_files}\n\
         - 이런 파일을 열 때 한컴이 줄을 **제대로 나누는가**(글이 줄 끝에서 잘리거나 겹치지 않는가, 줄 높이가 맞는가). \
           특히 줄 배치를 비운 L 파일에서 한컴이 줄을 다시 나누는가.\n\
         - 열자마자 \"문서가 변경되었습니다\" 같은 알림이 **뜨는가**. 뜬다면 어떤 파일에서 뜨는지.\n\
         - 고치지 않은 문단의 줄 나눔이 원본(Z)과 달라 보이는 파일이 있는가.\n\n\
         ### ② 단축키\n\n\
         빛글의 모양 단축키입니다(`ui/src/lib/format/shortcuts.ts`의 표 그대로). **\"한컴 한글에서 같은 일을 하는 단축키\" 칸을 \
         채워 주세요**(없으면 \"없음\", 같으면 \"같음\"). 빛글 쪽은 한컴을 기억에 기대 맞춘 것이라 틀린 곳이 있을 수 있습니다.\n"
    );
    let _ = writeln!(s, "| 동작 | Windows·Linux | 맥 | 한컴 한글의 단축키(적어 주세요) |\n|---|---|---|---|");
    for k in shortcut_rows() {
        let _ = writeln!(s, "| {} | {} | {} |  |", md_cell(&k.action), k.win, k.mac);
    }
    let _ = writeln!(
        s,
        "\n(Ctrl+1~9·Ctrl+0은 빛글이 탭 바꾸기·확대 기본으로 이미 쓰고 있어서 한컴의 \"스타일 바로 적용\"에 쓰이면 어느 쪽을 바꿀지 \
         정해야 합니다. 한컴의 Ctrl+숫자가 스타일 적용인지도 적어 주세요.)\n\n\
         ### ③ 선택 없이 굵게를 켠 뒤\n\n\
         글을 고르지 않고 굵게(Ctrl+B)를 켠 다음 글을 쓰면 새 글이 굵게 들어갑니다(파일 R이 그 결과입니다). 그 상태에서 \
         **Enter(문단 나누기)나 Backspace(지우기)를 누르면 한컴은 그 \"다음 글 모양(굵게)\"을 유지하는가**를 적어 주세요. \
         빛글은 지금 Enter·Backspace에서 풉니다(굵게가 풀립니다).\n\n\
         ### ④ 조사에서 \"한컴에서 꼭 볼 것\"으로 남은 것\n\n\
         - 새 글꼴(F)을 입힌 파일의 글꼴 이름 목록에 새 이름이 일곱 언어 칸마다 하나씩 더해졌는데, 한컴이 거부하거나 다른 글꼴로 바꾸지 않는가.\n\
         - hwpx 파일에서 글자 모양 정의의 음영 색(`shadeColor`)이 원본과 달라 보이지 않는가(글자 뒤에 흰 칠이 생기지 않는가).\n\
         - 굵게 뒤에 줄 나눔이 원본과 달라지는 곳이 없는가.\n\
         - 크기를 바꿨다 되돌린 뒤 저장한 Q 파일에 \"쓰이지 않는 모양\"이 남았어도 한컴이 열고 문제없이 저장하는가.\n"
    );

    let _ = writeln!(
        s,
        "## 알려진 한계(빛글 쪽, 이 꾸러미가 다루지 않는 것)\n\n\
         - 머리말·꼬리말·각주·글상자 안 글의 모양은 아직 바꾸지 못합니다.\n\
         - 새 스타일, 새 글머리표 모양, 새 번호 모양은 만들지 못합니다(문서에 있는 것만 씁니다). 글자 스타일은 목록에 넣지 않았습니다.\n\
         - 취소선·위첨자·탭·문단 테두리·배경·쪽 나눔 같은 다른 속성은 아직 없습니다.\n\
         - 글꼴은 문서에 있거나 정해 둔 열 개(함초롬바탕 등)에서만 고릅니다. 글꼴을 바꾸면 저장이 거절될 hwpx 문서에서는 편집 때 먼저 막습니다.\n\
         - 표 칸 안에서 두 단계 이상 겹친 칸의 스타일 적용은 건너뜁니다.\n\
         - 한글을 조합하는 도중인 글은 모양 없이 보입니다.\n"
    );
    s
}

fn run(out_dir: &Path) -> Result<(), String> {
    check_shortcuts()?;
    std::fs::create_dir_all(out_dir).map_err(|e| format!("폴더 만들기: {e}"))?;
    let mut rows: Vec<Row> = Vec::new();
    let mut font_note: Vec<String> = Vec::new();
    for hwpx in [false, true] {
        let list = items(hwpx)?;
        let kind = if hwpx { "hwpx" } else { "hwp" };
        for tag in ["E_font_in_doc", "F_font_new", "L_style", "M_bullet", "N1_number"] {
            if !list.iter().any(|i| i.name == tag) {
                font_note.push(format!("`{kind}_{tag}`: 이 형식의 시험 문서에는 만들 조건이 없어 항목이 없습니다."));
            }
        }
        for it in &list {
            rows.push(build(it, hwpx)?);
        }
    }
    for r in &rows {
        match &r.out {
            Outcome::Made { bytes, result, .. } => {
                std::fs::write(out_dir.join(&r.file), bytes).map_err(|e| format!("{} 쓰기: {e}", r.file))?;
                println!("{:<34} {} / {}", r.file, r.what, result);
            }
            Outcome::Refused(why) => println!("{:<34} 거절됨: {why} / {}", r.file, r.what),
            Outcome::Skipped(why) => println!("{:<34} 건너뜀: {why}", r.file),
        }
    }
    std::fs::write(out_dir.join("읽어보세요.md"), readme(&rows, &font_note)).map_err(|e| format!("읽어보세요 쓰기: {e}"))?;
    println!("{}에 파일과 읽어보세요.md를 썼습니다.", out_dir.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        eprintln!("사용법: m3d_hancom <out_dir>");
        return ExitCode::from(2);
    }
    match run(Path::new(&args[1])) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("꾸러미를 만들지 못했습니다: {e}");
            ExitCode::FAILURE
        }
    }
}
