//! 문단 모양·스타일·글머리표·번호를 여러 문단에 한 명령으로 줄 때(줄 배치를 구역마다 한 번만 다시 잡는 길)
//! 결과가 "같은 고침을 문단 하나씩 차례로 준 문서"와 같은지 본다. 서식까지 붙인 글에 잇달아 입히는 모양들(`a_paste_equals_one_by_one_*`)도 그렇다.
//! `cargo test -p bitgeul-core --all-features --test format_batch`
//!
//! 하나씩 준 문서는 창을 끄고(`set_format_window_for_test`) 문단마다 rhwp가 구역 전체를 다시 짜는 본디 길로 만든다.
//! 견주는 것: (가) `format_walk` 줄, (나) `text_walk`, (다) 저장 병합 결과 바이트(병합이 거절되면 거절끼리), 쪽 수,
//! 모형 문단 값(줄 배치·세로 자리 포함, `state`).
//! 문서는 testkit 것만 쓴다: `format_fixture_with(hwpx, true)`(본문 문단 0~7, 문단 6 = 2×2 표, 글머리표·번호 모양
//! 하나씩)와 `hwp_fixture(3)`·`hwpx_fixture(3)`(쪽을 넘는 문단 무리).
//! 시간 재기(`batch_timing`)와 표본 견줌(`batch_equals_one_by_one_corpus`)은 무시 시험이다: `--release --ignored --nocapture`로 돌린다.
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::style::set_format_window_for_test;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{format_walk, merge, text_walk, PreserveOptions};
use bitgeul_core::protocol::{
    Align, CellStep, CharProps, EditCmd, HeadSet, LineSpacing, ParaProps, TextPos,
};
use bitgeul_core::session::WORKER_STACK_BYTES;
use bitgeul_core::testkit::{format_fixture_with, hwp_fixture, hwpx_fixture};

// ---- 도우미 ----

fn open(bytes: &[u8]) -> DocEngine {
    DocEngine::open(bytes).expect("열기")
}

fn body(para: u32) -> TextPos {
    TextPos { section: 0, para, offset: 0, cell: Vec::new() }
}

/// 표(문단 6) 칸 0의 칸 문단 `para`.
fn cell0(para: u32) -> TextPos {
    TextPos { section: 0, para: 6, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para }] }
}

/// 명령 하나를 만드는 틀: 범위 `[start, end]`에 같은 고침.
#[derive(Clone)]
enum Fix {
    Para(ParaProps),
    Style(u32),
}

impl Fix {
    fn cmd(&self, start: TextPos, end: TextPos) -> EditCmd {
        match self {
            Fix::Para(props) => EditCmd::FormatParas { start, end, props: props.clone() },
            Fix::Style(style) => EditCmd::ApplyStyle { start, end, style: *style },
        }
    }
}

fn pp(f: impl FnOnce(&mut ParaProps)) -> Fix {
    let mut p = ParaProps::default();
    f(&mut p);
    Fix::Para(p)
}

/// 문서 상태: (format_walk, text_walk, 쪽 수, 저장 병합 결과, 모형 문단 값).
/// 모형 문단 값은 문단(표 칸 문단 포함, `model_lines`)마다 rhwp `Paragraph`의 `Debug` 글이다(줄 배치·세로 자리·배치 표지까지 담는다.
/// 저장 병합은 손댄 단위의 줄 배치를 버리고 손대지 않은 단위는 받은 바이트를 쓰므로 화면에만 쓰이는 세로 자리는
/// 이것으로 본다).
type State = (Vec<String>, Vec<String>, u32, Result<Vec<u8>, String>, Vec<String>);

fn state(e: &mut DocEngine) -> State {
    let fmt = format_walk(e.core_for_test());
    let text = text_walk(e.core_for_test());
    let pages = e.core_for_test().page_count();
    let saved = e.export_for_save().map_err(|x| format!("내보내기 {:?}", x.code)).and_then(|snap| {
        merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default())
            .map(|(b, _)| b)
            .map_err(|x| format!("병합 {x:?}"))
    });
    let model = e
        .core_for_test()
        .document()
        .sections
        .iter()
        .flat_map(|sec| sec.paragraphs.iter())
        .fold(Vec::new(), |mut out, p| {
            model_lines(p, &mut out);
            out
        });
    (fmt, text, pages, saved, model)
}

/// 문단 하나와 그 안 표 칸 문단들의 `Debug` 글(컨트롤은 표 칸 문단만 따라 들어간다. 다른 컨트롤에는 차례가 정해지지
/// 않은 `HashMap`이 들 수 있어 `Debug` 글로 견줄 수 없다).
fn model_lines(p: &rhwp::model::paragraph::Paragraph, out: &mut Vec<String>) {
    let mut q = p.clone();
    q.controls.clear();
    out.push(format!("{q:?}"));
    for c in &p.controls {
        if let rhwp::model::control::Control::Table(t) = c {
            for cell in &t.cells {
                for cp in &cell.paragraphs {
                    model_lines(cp, out);
                }
            }
        }
    }
}

fn first_diff(a: &[String], b: &[String]) -> String {
    match a.iter().zip(b).position(|(x, y)| x != y) {
        Some(i) => format!("{i}번째 줄: 한 번 {:?} / 하나씩 {:?}", a[i], b[i]),
        None => format!("줄 수 {} / {}", a.len(), b.len()),
    }
}

/// `pre`를 먼저 주고, `paras`(문서 차례) 전체에 `fix`를 한 명령으로 준 문서와 하나씩 차례로 준 문서를 견준다.
fn same_as_one_by_one(o: &[u8], name: &str, pre: &[EditCmd], paras: &[TextPos], fix: &Fix) {
    let (first, last) = (paras.first().expect("문단").clone(), paras.last().expect("문단").clone());
    let mut tick = 1_000u64;
    let mut next = || {
        tick += 10_000;
        tick
    };
    let mut batch = open(o);
    let mut single = open(o);
    for c in pre {
        batch.apply(std::slice::from_ref(c), next()).unwrap_or_else(|x| panic!("{name}: 앞 명령 {x:?}"));
        single.apply(std::slice::from_ref(c), next()).unwrap_or_else(|x| panic!("{name}: 앞 명령 {x:?}"));
    }
    let r = batch.apply(&[fix.cmd(first, last)], next());
    assert!(r.is_ok(), "{name}: 한 번 {r:?}");
    // 하나씩 준 쪽은 창 없이(문단마다 rhwp가 구역 전체를 다시 짜는 본디 길) 부른다.
    set_format_window_for_test(Some(false));
    for p in paras {
        let r = single.apply(&[fix.cmd(p.clone(), p.clone())], next());
        assert!(r.is_ok(), "{name}: 하나씩 {r:?}");
    }
    set_format_window_for_test(None);
    let (a, b) = (state(&mut batch), state(&mut single));
    assert!(a.0 == b.0, "{name}: format_walk 다름 — {}", first_diff(&a.0, &b.0));
    assert!(a.1 == b.1, "{name}: text_walk 다름 — {}", first_diff(&a.1, &b.1));
    assert_eq!(a.2, b.2, "{name}: 쪽 수");
    assert!(a.4 == b.4, "{name}: 모형 문단 다름 — {}", first_diff(&a.4, &b.4));
    match (&a.3, &b.3) {
        (Ok(x), Ok(y)) => assert!(x == y, "{name}: 저장 바이트 다름({} / {})", x.len(), y.len()),
        (x, y) => assert_eq!(x.as_ref().err(), y.as_ref().err(), "{name}: 저장 결과"),
    }
}

/// 문단 모양 고침들(머리 없는 것).
fn para_fixes() -> Vec<(&'static str, Fix)> {
    vec![
        ("가운데", pp(|p| p.align = Some(Align::Center))),
        ("줄 간격", pp(|p| p.line_spacing = Some(LineSpacing::Percent(250)))),
        ("고정 줄 간격", pp(|p| p.line_spacing = Some(LineSpacing::Fixed(2400)))),
        ("들여쓰기", pp(|p| p.indent = Some(3000))),
        ("내어쓰기", pp(|p| p.indent = Some(-2000))),
        ("왼쪽 여백", pp(|p| p.margin_left = Some(4000))),
        ("문단 위·아래", pp(|p| {
            p.space_before = Some(1500);
            p.space_after = Some(800);
        })),
        ("가운데+줄 간격", pp(|p| {
            p.align = Some(Align::Center);
            p.line_spacing = Some(LineSpacing::Percent(180));
        })),
    ]
}

/// 문서의 문단 스타일 가운데 0이 아닌 것 둘(본문류 하나, "개요"류가 있으면 그것 하나).
fn styles(o: &[u8]) -> Vec<(String, u32)> {
    let mut e = open(o);
    let cat = e.catalog().expect("목록");
    let mut out: Vec<(String, u32)> = Vec::new();
    if let Some(s) = cat.styles.iter().find(|s| s.id != 0 && !s.name.starts_with("개요")) {
        out.push((format!("스타일 {}", s.id), s.id));
    }
    if let Some(s) = cat.styles.iter().find(|s| s.name.starts_with("개요")) {
        out.push((format!("스타일 {}(개요)", s.id), s.id));
    }
    assert!(!out.is_empty(), "문단 스타일이 없다");
    out
}

fn number() -> EditCmd {
    EditCmd::FormatParas {
        start: body(1),
        end: body(4),
        props: ParaProps { head: Some(HeadSet::Number(1)), ..ParaProps::default() },
    }
}

/// 한 문서에 모든 고침을 본문 무리·표 칸 무리로 견준다.
fn check_doc(o: &[u8], tag: &str, body_paras: &[TextPos], cell_paras: &[TextPos], heads: bool) {
    let mut fixes: Vec<(String, Fix)> = para_fixes().into_iter().map(|(n, f)| (n.to_owned(), f)).collect();
    for (n, id) in styles(o) {
        fixes.push((n, Fix::Style(id)));
    }
    if heads {
        let head = |h: HeadSet| pp(move |p| p.head = Some(h));
        fixes.push(("글머리표".into(), head(HeadSet::Bullet(1))));
        fixes.push(("번호".into(), head(HeadSet::Number(1))));
    }
    for (name, fix) in &fixes {
        same_as_one_by_one(o, &format!("{tag} 본문 {name}"), &[], body_paras, fix);
        if !cell_paras.is_empty() {
            same_as_one_by_one(o, &format!("{tag} 칸 {name}"), &[], cell_paras, fix);
        }
    }
    if heads {
        // 머리가 있는 문단(번호 1~4)에 다시 주기: 스타일·수준·끄기·다른 머리·머리 없는 고침.
        let mut again: Vec<(String, Fix)> = styles(o).into_iter().map(|(n, id)| (n, Fix::Style(id))).collect();
        again.push(("수준 2".into(), pp(|p| p.head = Some(HeadSet::Level(1)))));
        again.push(("머리 끄기".into(), pp(|p| p.head = Some(HeadSet::Off))));
        again.push(("글머리표로".into(), pp(|p| p.head = Some(HeadSet::Bullet(1)))));
        again.push(("줄 간격".into(), pp(|p| p.line_spacing = Some(LineSpacing::Percent(200)))));
        again.push(("들여쓰기".into(), pp(|p| p.indent = Some(2000))));
        for (name, fix) in &again {
            same_as_one_by_one(o, &format!("{tag} 번호 뒤 {name}"), &[number()], body_paras, fix);
        }
        // 머리 있는 문단의 스타일은 문서에서 같은 스타일 문단을 찾아 수준을 정한다(rhwp
        // `find_reference_para_shape_for_style`). 그 문단(7, 번호 2수준)이 대상보다 뒤에 있게 한다.
        let (_, plain) = styles(o).into_iter().next().expect("스타일");
        let head7 = |h: HeadSet| EditCmd::FormatParas {
            start: body(7),
            end: body(7),
            props: ParaProps { head: Some(h), ..ParaProps::default() },
        };
        let pre = [
            number(),
            head7(HeadSet::Number(1)),
            head7(HeadSet::Level(1)),
            EditCmd::ApplyStyle { start: body(7), end: body(7), style: plain },
        ];
        let targets: Vec<TextPos> = (1..=4).map(body).collect();
        same_as_one_by_one(o, &format!("{tag} 뒤 참조 문단 스타일"), &pre, &targets, &Fix::Style(plain));
    }
}

/// 긴 번호 문단 열넷(번호 문자열 "1."~"14."의 폭이 줄 나눔에 든다)에 머리 없는 고침과 스타일·머리 고침.
fn check_numbered_long(hwpx: bool) {
    let o = format_fixture_with(hwpx, true);
    let chunk = "번호 폭이 줄 나눔을 바꾸는지 보려고 길게 쓴 문단입니다. ".repeat(3);
    let len = chunk.chars().count() as u32;
    let mut pre = vec![EditCmd::InsertText { at: body(5), text: chunk.repeat(14) }];
    for j in 0..13 {
        pre.push(EditCmd::SplitParagraph { at: TextPos { offset: len, ..body(5 + j) } });
    }
    pre.push(EditCmd::FormatParas {
        start: body(0),
        end: body(18),
        props: ParaProps { head: Some(HeadSet::Number(1)), ..ParaProps::default() },
    });
    let tag = if hwpx { "hwpx 긴 번호" } else { "hwp 긴 번호" };
    let targets: Vec<TextPos> = (3..=18).map(body).collect();
    let mut fixes: Vec<(String, Fix)> = vec![
        ("줄 간격".into(), pp(|p| p.line_spacing = Some(LineSpacing::Percent(220)))),
        ("들여쓰기".into(), pp(|p| p.indent = Some(1500))),
        ("왼쪽 여백".into(), pp(|p| p.margin_left = Some(3000))),
        ("수준 2".into(), pp(|p| p.head = Some(HeadSet::Level(1)))),
        ("글머리표로".into(), pp(|p| p.head = Some(HeadSet::Bullet(1)))),
    ];
    for (n, id) in styles(&o) {
        fixes.push((n, Fix::Style(id)));
    }
    for (name, fix) in &fixes {
        same_as_one_by_one(&o, &format!("{tag} {name}"), &pre, &targets, fix);
    }
    // 머리 없는 문단 무리를 번호로(앞 문단들의 번호를 이어 센다).
    let mut pre2 = pre.clone();
    pre2.push(EditCmd::FormatParas {
        start: body(8),
        end: body(12),
        props: ParaProps { head: Some(HeadSet::Off), ..ParaProps::default() },
    });
    let num = pp(|p| p.head = Some(HeadSet::Number(1)));
    same_as_one_by_one(&o, &format!("{tag} 가운데 무리 번호"), &pre2, &(8..=12).map(body).collect::<Vec<_>>(), &num);
}

fn run_big_stack(f: impl FnOnce() + Send + 'static) {
    let h = std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(f).expect("스레드");
    if let Err(p) = h.join() {
        std::panic::resume_unwind(p);
    }
}

// ---- 같음 시험 ----

#[test]
fn batch_equals_one_by_one_format_fixture_hwp() {
    run_big_stack(|| {
        let o = format_fixture_with(false, true);
        let body_paras: Vec<TextPos> = (0..=7).map(body).collect();
        let cell_paras: Vec<TextPos> = (0..=2).map(cell0).collect();
        check_doc(&o, "hwp", &body_paras, &cell_paras, true);
    });
}

#[test]
fn batch_equals_one_by_one_format_fixture_hwpx() {
    run_big_stack(|| {
        let o = format_fixture_with(true, true);
        let body_paras: Vec<TextPos> = (0..=7).map(body).collect();
        let cell_paras: Vec<TextPos> = (0..=2).map(cell0).collect();
        check_doc(&o, "hwpx", &body_paras, &cell_paras, true);
    });
}

#[test]
fn batch_equals_one_by_one_numbered_long() {
    run_big_stack(|| {
        check_numbered_long(false);
        check_numbered_long(true);
    });
}

/// 쪽을 넘는 문단 무리(3쪽 문서의 문단 3~24, 처음·끝 문단 포함 무리도).
#[test]
fn batch_equals_one_by_one_pages() {
    run_big_stack(|| {
        for hwpx in [false, true] {
            let o = if hwpx { hwpx_fixture(3) } else { hwp_fixture(3) };
            let n = open(&o).core_for_test().document().sections[0].paragraphs.len() as u32;
            assert!(n >= 25, "{n}");
            let tag = if hwpx { "hwpx 3쪽" } else { "hwp 3쪽" };
            check_doc(&o, tag, &(3..=24).map(body).collect::<Vec<_>>(), &[], false);
            let all: Vec<TextPos> = (0..n).map(body).collect();
            for (name, fix) in [
                ("전체 줄 간격", pp(|p| p.line_spacing = Some(LineSpacing::Percent(300)))),
                ("전체 문단 위", pp(|p| p.space_before = Some(2000))),
            ] {
                same_as_one_by_one(&o, &format!("{tag} {name}"), &[], &all, &fix);
            }
        }
    });
}

// ---- 서식까지 붙이기 ----

/// 모양이 번갈아 나오게 꾸민 글을 복사해 붙인 것이, 모양을 하나씩 본디 길로 입힌 것과 같다. 되돌리기와 다시 하기, 실패도 같다.
fn same_paste_as_one_by_one(o: &[u8], name: &str, dress: &[EditCmd], (from, to): (TextPos, TextPos), at: TextPos) {
    let mut now = 1_000u64;
    let mut open_dressed = || {
        let mut e = open(o);
        for c in dress {
            now += 10_000;
            e.apply(std::slice::from_ref(c), now).unwrap_or_else(|x| panic!("{name}: 꾸미기 {x:?}"));
        }
        e
    };
    let (mut once, mut single) = (open_dressed(), open_dressed());
    // 두 문서가 같으므로 한쪽에서 뜬 것을 함께 쓴다.
    let (rich, ..) = once.copy_rich(&from, &to).expect("뜨기").expect("뜬 것");
    let cmd = EditCmd::PasteRich { at, after: None, clip: 0, rich: Some(rich) };
    let was = state(&mut once);
    // 넣었다 뺀 글은 저장본에 들지 않는 줄 배치 표지를 남기므로 모형 문단 값은 보지 않는다.
    let as_was = |e: &mut DocEngine| {
        let s = state(e);
        (s.0, s.1, s.2, s.3) == (was.0.clone(), was.1.clone(), was.2, was.3.clone())
    };
    let same = |once: &mut DocEngine, single: &mut DocEngine, what: &str| {
        let (a, b) = (state(once), state(single));
        assert!(a.4 == b.4, "{name} {what}: 모형 문단 다름 — {}", first_diff(&a.4, &b.4));
        assert!(a.0 == b.0, "{name} {what}: format_walk 다름 — {}", first_diff(&a.0, &b.0));
        assert_eq!((&a.1, a.2), (&b.1, b.2), "{name} {what}: 글과 쪽 수");
        assert!(a.3 == b.3, "{name} {what}: 저장 결과");
    };
    let one_by_one = |f: &mut dyn FnMut()| {
        set_format_window_for_test(Some(false));
        f();
        set_format_window_for_test(None);
    };
    let steps = |e: &DocEngine| e.last_applied_for_test().to_vec();
    once.apply(std::slice::from_ref(&cmd), 900_000).unwrap_or_else(|x| panic!("{name}: 한 번 {x:?}"));
    one_by_one(&mut || drop(single.apply(std::slice::from_ref(&cmd), 900_000).unwrap_or_else(|x| panic!("{name}: 하나씩 {x:?}"))));
    assert!(steps(&once) == steps(&single), "{name}: 기록\n{:?}\n{:?}", steps(&once), steps(&single));
    same(&mut once, &mut single, "붙이기");
    for e in [&mut once, &mut single] {
        e.undo(910_000).expect("되돌리기").expect("되돌릴 것");
    }
    same(&mut once, &mut single, "되돌리기");
    assert!(as_was(&mut once), "{name}: 되돌린 문서");
    once.redo(910_000).expect("다시 하기").expect("다시 할 것");
    one_by_one(&mut || drop(single.redo(910_000).expect("다시 하기").expect("다시 할 것")));
    same(&mut once, &mut single, "다시 하기");
    // 모양을 입히는 가운데 실패하면 문서가 그대로다.
    let texts = steps(&once).iter().take_while(|a| !matches!(a.forward, EditCmd::FormatChars { .. } | EditCmd::FormatParas { .. })).count();
    once.undo(920_000).expect("되돌리기").expect("되돌릴 것");
    for k in [1, 5] {
        once.fail_after_for_test(texts + k);
        let r = once.apply(std::slice::from_ref(&cmd), 930_000);
        once.fail_after_for_test(usize::MAX);
        if r.is_ok() {
            // 모양 명령이 그만큼 없다.
            once.undo(930_000).expect("되돌리기").expect("되돌릴 것");
        }
        assert!(as_was(&mut once), "{name}: 모양 {k}개 뒤 실패 {r:?}");
    }
}

/// `at` 문단 앞 글자 `n`개에 글자 모양.
fn letters(at: TextPos, n: u32, f: impl FnOnce(&mut CharProps)) -> EditCmd {
    let mut props = CharProps::default();
    f(&mut props);
    EditCmd::FormatChars { end: TextPos { offset: n, ..at.clone() }, start: at, props }
}

/// 문단들을 꾸미는 여러 꼴. `head`면 글머리표와 번호가 있는 문서다.
fn dresses(paras: &[TextPos], head: bool) -> Vec<(&'static str, Vec<EditCmd>)> {
    let each = |f: &dyn Fn(usize, TextPos) -> Vec<EditCmd>| paras.iter().cloned().enumerate().flat_map(|(k, p)| f(k, p)).collect::<Vec<_>>();
    let para = |p: &TextPos, f: Fix| f.cmd(p.clone(), p.clone());
    let align = |k: usize| pp(|p| p.align = Some(if k.is_multiple_of(2) { Align::Center } else { Align::Right }));
    let mut out = vec![
        ("앞 글자만 굵게", each(&|_, p| vec![letters(p, 1, |c| c.bold = Some(true))])),
        ("크기 섞기", each(&|k, p| vec![letters(p, 1, |c| c.size = Some(900 + 700 * (k as u32 % 3)))])),
        ("문단 모양 번갈아", each(&|k, p| vec![para(&p, align(k)), para(&p, pp(|q| q.indent = Some(500 * (k as i32 % 3))))])),
        ("모두 섞기", each(&|k, p| {
            let spacing = LineSpacing::Percent(130 + 40 * (k as u32 % 3));
            vec![
                para(&p, pp(|q| (q.line_spacing, q.space_before) = (Some(spacing), Some(300)))),
                letters(p.clone(), 1, |c| c.italic = Some(k % 2 == 0)),
                letters(TextPos { offset: 0, ..p }, 1, |c| c.size = Some(1000 + 500 * (k as u32 % 2))),
            ]
        })),
    ];
    if head {
        let heads = |k: usize| [HeadSet::Number(1), HeadSet::Bullet(1), HeadSet::Off][k % 3];
        out.push(("머리 번갈아", each(&|k, p| vec![para(&p, pp(|q| q.head = Some(heads(k)))), letters(p, 1, |c| c.bold = Some(k % 2 == 0))])));
        out.push(("모두 번호", each(&|k, p| vec![para(&p, pp(|q| q.head = Some(HeadSet::Number(1)))), para(&p, align(k))])));
    }
    out
}

fn check_paste(hwpx: bool) {
    let o = format_fixture_with(hwpx, true);
    let tag = if hwpx { "hwpx" } else { "hwp" };
    let n = |at: &TextPos| open(&o).core_for_test().document().sections[0].paragraphs[at.para as usize].text.chars().count() as u32;
    let end = |at: TextPos| TextPos { offset: n(&at), ..at };
    let paras: Vec<TextPos> = (0..=5).map(body).collect();
    // 꼴마다 자리 둘(본문 하나, 다른 문단이나 칸 하나)을 돌아가며 본다.
    let places = [end(body(5)), TextPos { offset: 1, ..body(2) }, body(3), body(7), cell0(0), cell0(1)];
    for (k, (name, dress)) in dresses(&paras, true).into_iter().enumerate() {
        for at in [places[k % 3].clone(), places[3 + k % 3].clone()] {
            same_paste_as_one_by_one(&o, &format!("{tag} {name} {at:?}"), &dress, (body(0), end(body(5))), at);
        }
    }
    let cells: Vec<TextPos> = (0..=2).map(cell0).collect();
    for (k, (name, dress)) in dresses(&cells, true).into_iter().enumerate() {
        let (to, at) = (TextPos { offset: 1, ..cell0(2) }, if k % 2 == 0 { cell0(1) } else { end(body(4)) });
        same_paste_as_one_by_one(&o, &format!("{tag} 칸에서 {name} {at:?}"), &dress, (cell0(0), to), at);
    }
}

#[test]
fn a_paste_equals_one_by_one_hwp() {
    run_big_stack(|| check_paste(false));
}

#[test]
fn a_paste_equals_one_by_one_hwpx() {
    run_big_stack(|| check_paste(true));
}

/// 쪽을 넘는 글.
#[test]
fn a_paste_equals_one_by_one_pages() {
    run_big_stack(|| {
        for hwpx in [false, true] {
            let o = if hwpx { hwpx_fixture(3) } else { hwp_fixture(3) };
            let paras: Vec<TextPos> = (2..=20).map(body).collect();
            for (name, dress) in dresses(&paras, false) {
                let to = TextPos { offset: 2, ..body(20) };
                same_paste_as_one_by_one(&o, &format!("hwpx={hwpx} 3쪽 {name}"), &dress, (body(2), to), TextPos { offset: 1, ..body(10) });
            }
        }
    });
}

// ---- 표본 ----

/// 같은 고침을 창으로 한 번에 준 문서와 창 없이 하나씩 준 문서가 같은가. 다르면 다른 곳의 이름, 받지 않는 고침이면 `None`.
fn corpus_pair(o: &[u8], from: u32, to: u32, fix: &Fix) -> Option<Result<(), &'static str>> {
    let mut batch = DocEngine::open(o).ok()?;
    let mut single = DocEngine::open(o).ok()?;
    batch.apply(&[fix.cmd(body(from), body(to))], 1_000).ok()?;
    set_format_window_for_test(Some(false));
    let each = (from..=to).try_for_each(|p| single.apply(&[fix.cmd(body(p), body(p))], 20_000 + u64::from(p) * 10_000).map(drop));
    set_format_window_for_test(None);
    // 잠긴 문단은 무리로 주면 건너뛰고 하나로 주면 거절한다.
    each.ok()?;
    let (a, b) = (state(&mut batch), state(&mut single));
    Some(match () {
        () if a.0 != b.0 => Err("모양"),
        () if a.1 != b.1 => Err("글"),
        () if a.2 != b.2 => Err("쪽 수"),
        () if a.4 != b.4 => Err("모형 문단(줄 배치·세로 자리)"),
        () if a.3 != b.3 => Err("저장"),
        () => Ok(()),
    })
}

/// 표본 문서(`BITGEUL_CORPUS_DIR`)의 첫 구역 앞·가운데·뒤 네 문단씩에 창과 창 없는 길을 견준다. 확장자마다 정렬한 순번이
/// `BITGEUL_FORMAT_STRIDE`(기본 5)의 배수인 것 가운데 60쪽까지만. `BITGEUL_CORPUS_SHARD=k/n`으로 나눈다. 순번과 숫자만 찍는다.
#[test]
#[ignore = "표본: BITGEUL_CORPUS_DIR, --release --ignored --nocapture"]
fn batch_equals_one_by_one_corpus() {
    fn collect(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
        for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                collect(&p, ext, out);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return };
    let stride: usize = std::env::var("BITGEUL_FORMAT_STRIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok();
    let (k, n) = shard.as_deref().and_then(|v| v.split_once('/')).map_or((0, 1), |(k, n)| (k.parse().unwrap(), n.parse().unwrap()));
    let mut bad = Vec::new();
    for ext in ["hwp", "hwpx"] {
        let mut files = Vec::new();
        collect(std::path::Path::new(&dir), ext, &mut files);
        files.sort();
        let (mut docs, mut same, mut refused) = (0, 0, 0);
        for (i, p) in files.iter().enumerate().filter(|(i, _)| i % stride == 0 && i / stride % n == k) {
            let Ok(o) = std::fs::read(p) else { continue };
            let run = std::thread::Builder::new().stack_size(WORKER_STACK_BYTES).spawn(move || {
                let mut e = DocEngine::open(&o).ok().filter(|e| e.editability().editable && e.core_for_test().page_count() <= 60)?;
                let count = e.core_for_test().document().sections.first()?.paragraphs.len() as u32;
                let style = e.catalog().ok()?.styles.iter().map(|s| s.id).find(|id| *id != 0);
                let mut fixes = vec![
                    pp(|p| p.align = Some(Align::Center)),
                    pp(|p| p.line_spacing = Some(LineSpacing::Percent(250))),
                    pp(|p| p.indent = Some(3000)),
                ];
                fixes.extend(style.map(Fix::Style));
                let mut starts = vec![0, count / 2, count.saturating_sub(4)];
                starts.dedup();
                let pairs = starts.iter().flat_map(|&a| fixes.iter().map(move |f| (a, (a + 3).min(count - 1), f)));
                Some(pairs.map(|(a, b, f)| corpus_pair(&o, a, b, f)).collect::<Vec<_>>())
            });
            match run.expect("스레드").join() {
                Ok(None) => {}
                Ok(Some(got)) => {
                    docs += 1;
                    refused += got.iter().filter(|r| r.is_none()).count();
                    same += got.iter().filter(|r| matches!(r, Some(Ok(())))).count();
                    bad.extend(got.into_iter().enumerate().filter_map(|(j, r)| Some((ext, i, j, r?.err()?))));
                }
                Err(_) => bad.push((ext, i, 0, "패닉")),
            }
        }
        eprintln!("{ext}: 문서 {docs}, 같음 {same}, 받지 않음 {refused}");
    }
    assert!(bad.is_empty(), "다름(형식, 순번, 고침, 곳) {}개: {bad:?}", bad.len());
}

// ---- 시간 재기 ----

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// testkit 120쪽 문서에서 200문단에 문단 모양·스타일·글머리표·번호를 한 명령으로 줄 때 시간(릴리스로 돌린다).
/// 글머리표·번호 모양은 rhwp 빈 문서에 없어 모형에 하나씩 덧붙인다(시간만 본다).
#[test]
#[ignore = "시간 재기: --release --ignored --nocapture로 돌린다"]
fn batch_timing() {
    run_big_stack(|| {
        for hwpx in [false, true] {
            let o = if hwpx { hwpx_fixture(120) } else { hwp_fixture(120) };
            let mut e = open(&o);
            {
                use rhwp::model::style::{Bullet, Numbering};
                let info = &mut e.core_mut_for_test().document_mut().doc_info;
                info.bullets.push(Bullet { bullet_char: '●', check_bullet_char: '☑', ..Bullet::default() });
                let mut n = Numbering { start_number: 1, level_start_numbers: [1; 10], ..Numbering::default() };
                n.level_formats[0] = "^1.".into();
                info.numberings.push(n);
            }
            let style = e.catalog().expect("목록").styles.iter().map(|s| s.id).find(|id| *id != 0).expect("스타일");
            let len199 = e.core_for_test().document().sections[0].paragraphs[199].text.chars().count() as u32;
            let (start, end) = (body(0), TextPos { offset: len199, ..body(199) });
            let rows: Vec<(&str, EditCmd)> = vec![
                (
                    "200문단 굵게",
                    EditCmd::FormatChars {
                        start: start.clone(),
                        end: end.clone(),
                        props: CharProps { bold: Some(true), ..CharProps::default() },
                    },
                ),
                ("200문단 가운데", Fix::Para(ParaProps { align: Some(Align::Center), ..ParaProps::default() }).cmd(start.clone(), end.clone())),
                (
                    "200문단 줄 간격",
                    Fix::Para(ParaProps { line_spacing: Some(LineSpacing::Percent(200)), ..ParaProps::default() })
                        .cmd(start.clone(), end.clone()),
                ),
                ("200문단 들여쓰기", Fix::Para(ParaProps { indent: Some(2000), ..ParaProps::default() }).cmd(start.clone(), end.clone())),
                ("200문단 스타일", Fix::Style(style).cmd(start.clone(), end.clone())),
                ("200문단 글머리표", Fix::Para(ParaProps { head: Some(HeadSet::Bullet(1)), ..ParaProps::default() }).cmd(start.clone(), end.clone())),
                ("200문단 번호", Fix::Para(ParaProps { head: Some(HeadSet::Number(1)), ..ParaProps::default() }).cmd(start.clone(), end.clone())),
            ];
            let mut tick = 0u64;
            for (name, cmd) in rows {
                tick += 10_000;
                let t = Instant::now();
                let r = e.apply(std::slice::from_ref(&cmd), tick);
                let a = ms(t);
                assert!(r.is_ok(), "{name}: {r:?}");
                tick += 10_000;
                let t = Instant::now();
                let u = e.undo(tick);
                let b = ms(t);
                assert!(matches!(u, Ok(Some(_))), "{name} 되돌리기");
                eprintln!("TIME\thwpx={hwpx}\t{name}\t입히기 {a:.1}ms\t되돌리기 {b:.1}ms");
            }
            // 문서 전체 줄 간격(전체 선택 → 줄 간격).
            let secs = e.core_for_test().document().sections.len();
            let last = e.core_for_test().document().sections[secs - 1].paragraphs.len() - 1;
            let all_end = TextPos { section: (secs - 1) as u32, para: last as u32, offset: 0, cell: Vec::new() };
            let spacing = Fix::Para(ParaProps { line_spacing: Some(LineSpacing::Percent(200)), ..ParaProps::default() });
            tick += 10_000;
            let t = Instant::now();
            e.apply(&[spacing.cmd(start.clone(), all_end)], tick).expect("전체 줄 간격");
            eprintln!("TIME\thwpx={hwpx}\t전체({}문단) 줄 간격\t입히기 {:.1}ms", last + 1, ms(t));
            tick += 10_000;
            e.undo(tick).expect("되돌리기").expect("기록");
            // 이미 머리(번호)가 있는 문단에 스타일: 창을 쓰지 않는 길(문단마다 구역 그대로).
            let num = Fix::Para(ParaProps { head: Some(HeadSet::Number(1)), ..ParaProps::default() });
            tick += 10_000;
            e.apply(&[num.cmd(start.clone(), end.clone())], tick).expect("번호");
            tick += 10_000;
            let t = Instant::now();
            e.apply(&[Fix::Style(style).cmd(start.clone(), end.clone())], tick).expect("번호 뒤 스타일");
            eprintln!("TIME\thwpx={hwpx}\t200문단 번호 뒤 스타일\t입히기 {:.1}ms", ms(t));
        }
    });
}
