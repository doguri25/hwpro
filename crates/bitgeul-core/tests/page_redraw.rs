#![cfg(feature = "testkit")]
//! 같은 쪽은 몇 번을 그려도 같다(`redraw`).
//!
//! rhwp는 칸의 셈을 주소로 기억하고, 머리말의 표와 미주가 있는 구역의 표는 쪽마다 베껴서 그린다. 묵은 셈을 버리지 않으면 베낀 표가 앞서
//! 풀린 표의 주소를 받을 때만 칸 글이 위아래로 밀린다. 주소가 겹치는지는 할당기에 달려 있으므로(CI에서 드물게 한 번), 여기서는 늘 겹치는
//! 할당기로 돌린다.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{look_walk, PageLook};
use bitgeul_core::protocol::{CellStep, EditCmd, FindRange, Motion, PageSetup, SelRect, TextPos};
use bitgeul_core::testkit::{hwp_fixture, put_slot, zone_fixture, ZoneSpot};
use rhwp::model::control::Control;
use rhwp::model::table::Cell;
use rhwp::DocumentCore;

/// 표의 칸 묶음(`Vec<Cell>`)을 칸 수와 상관없이 한 크기로 잡고, 마지막에 풀린 자리부터 다시 준다. 칸 수가 다른 두 표도 풀린 자리를 서로
/// 물려받는다.
struct OneSize;

const CELL: usize = std::mem::size_of::<Cell>();
const CELLS_MAX: usize = 64;
const BLOCK: Layout = Layout::new::<[Cell; CELLS_MAX]>();

thread_local! {
    /// 이 스레드에서 풀린 자리들. 자리의 첫 낱말이 그 앞에 풀린 자리를 가리킨다.
    static FREED: std::cell::Cell<*mut u8> = const { std::cell::Cell::new(null_mut()) };
}

fn is_cells(l: Layout) -> bool {
    l.align() == std::mem::align_of::<Cell>() && l.size() > 0 && l.size().is_multiple_of(CELL) && l.size() <= BLOCK.size()
}

// SAFETY: 칸 묶음은 늘 `BLOCK`으로 잡아 `System`에 돌려주지 않고 다시 준다. 한 자리는 풀린 뒤에만 `FREED`에 들고, 줄 때 뺀다. 잡을 때와 풀 때
// 같은 `Layout`이라 `is_cells`의 답이 같다. 나머지는 `System` 그대로다. `realloc`은 기본 구현(새로 잡아 옮기기)을 쓴다.
unsafe impl GlobalAlloc for OneSize {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !is_cells(l) {
            return System.alloc(l);
        }
        let top = FREED.get();
        if top.is_null() {
            return System.alloc(BLOCK);
        }
        FREED.set(top.cast::<*mut u8>().read());
        top
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if !is_cells(l) {
            return System.dealloc(p, l);
        }
        p.cast::<*mut u8>().write(FREED.get());
        FREED.set(p);
    }
}

#[global_allocator]
static ALLOC: OneSize = OneSize;

/// 남은 나무를 믿을지는 프로세스 전체의 쪽 짓기 수로 정한다. 다른 시험이 함께 돌면 늘 버리게 되어 볼 것이 없으므로 차례로 돈다.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

fn look(e: &mut DocEngine) -> Vec<PageLook> {
    look_walk(e.core_mut_for_test(), &[0])
}

/// 머리말 표의 안쪽 표가 든 칸과 본문 표의 칸.
fn cells(e: &DocEngine) -> Vec<TextPos> {
    let mut inner = ZoneSpot::TableInHeader.find(e.core_for_test());
    let all = (0..4).map(|k| {
        inner.cell[1].cell = k;
        inner.clone()
    });
    all.chain([ZoneSpot::Cell.find(e.core_for_test())]).collect()
}

/// 쪽 그림, 쪽마다의 글자 자리, 커서가 언제 물어도 갓 연 문서에서 처음 그린 것과 같다.
#[test]
fn a_page_is_drawn_the_same_every_time() {
    let _one = alone();
    for hwpx in [true, false] {
        let o = zone_fixture(hwpx);
        let pages = open(&o).page_count();
        let svgs: Vec<_> = (0..pages).map(|p| open(&o).render_svg(p).expect("첫 그림")).collect();
        let looks: Vec<PageLook> = (0..pages).map(|p| look(&mut open(&o)).swap_remove(p as usize)).collect();
        let spots = cells(&open(&o));
        let carets: Vec<_> = spots.iter().map(|at| open(&o).caret_rect(at).expect("커서")).collect();
        let mut wrong = Vec::new();
        for k in 0..6 {
            let mut e = open(&o);
            for p in (0..pages).rev() {
                if e.render_svg(p).expect("그림") != svgs[p as usize] {
                    wrong.push(format!("{k}: {p}쪽 그림"));
                }
            }
            for _ in 0..2 {
                if look(&mut e) != looks {
                    wrong.push(format!("{k}: 글자 자리"));
                }
                for (at, was) in spots.iter().zip(&carets) {
                    if e.caret_rect(at).expect("커서") != *was {
                        wrong.push(format!("{k}: 커서 {:?}", at.cell));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "hwpx {hwpx}: {} 곳 {:?}", wrong.len(), &wrong[..wrong.len().min(6)]);
    }
}

/// 머리말은 한 번에 여러 쪽의 네모를 묻는다. 쪽마다의 네모는 갓 연 문서에서 그 쪽만 물은 것과 같다.
#[test]
fn boxes_of_many_pages_are_those_of_each_page() {
    let _one = alone();
    for hwpx in [true, false] {
        let o = zone_fixture(hwpx);
        let last = open(&o).page_count() - 1;
        let ranges: Vec<FindRange> = cells(&open(&o)).into_iter().map(|start| FindRange { end: TextPos { offset: 1, ..start.clone() }, start }).collect();
        let ask = |e: &mut DocEngine, pages| e.find_rects_on(&ranges, Some(pages)).expect("네모").rects;
        let on = |rects: &[Vec<SelRect>], page| rects.iter().map(|r| r.iter().filter(|r| r.page == page).copied().collect::<Vec<_>>()).collect::<Vec<_>>();
        let alone: Vec<_> = (0..=last).map(|p| on(&ask(&mut open(&o), (p, p)), p)).collect();
        assert!(alone.iter().flatten().filter(|r| !r.is_empty()).count() > 4, "여러 쪽에 보이는 머리말 표");
        let mut wrong = Vec::new();
        for k in 0..6 {
            let mut e = open(&o);
            for _ in 0..2 {
                let all = ask(&mut e, (0, last));
                wrong.extend((0..=last).filter(|&p| on(&all, p) != alone[p as usize]).map(|p| format!("{k}: {p}쪽")));
            }
        }
        assert!(wrong.is_empty(), "hwpx {hwpx}: {wrong:?}");
    }
}

/// 멀쩡한 문서의 용지를 바꾸면 늘 받아들이고, 저장본을 다시 연 모습이 화면과 같다.
#[test]
fn a_sound_page_change_is_always_saved_as_shown() {
    let _one = alone();
    let o = zone_fixture(true);
    for k in 0..4 {
        let mut e = open(&o);
        let PageSetup { width, height, landscape, mut margins, .. } = e.page_setup(0).expect("용지");
        margins.left -= 1417;
        margins.right -= 1417;
        let change = EditCmd::SetPage { section: 0, width, height, landscape, margins };
        e.apply(&[change], 0).unwrap_or_else(|x| panic!("{k}: {x:?}"));
        let snap = e.export_for_save().expect("내보내기");
        let out = snap.merged().expect("병합");
        snap.check(&out).unwrap_or_else(|x| panic!("{k}: {x:?}"));
        assert_eq!(look(&mut e), look(&mut open(&out)), "{k}");
    }
}

/// 미주가 있어 본문의 표를 모두 베끼는 세 쪽 문서. `bare`가 아닌 두 쪽에 안쪽 표가 든 칸이 하나씩 있고 그 높이가 다르다. `OneSize`는 나중에 풀린
/// 자리부터 주므로 두 표는 늘 서로의 자리를 받는다. 0쪽의 마지막 문단은 1쪽까지 이어지고, 2쪽은 표로 시작한다(쪽마다의 첫 문단만 보면 그 표가
/// 1쪽에서 이어졌을 수도 있다). 0쪽의 안쪽 표 뒤에는 빈칸 위에 안내문이 놓인 글상자가 있다. 표를 품은 문단들도 함께 준다.
fn three_pages(bare: u32) -> (Vec<u8>, Vec<u32>) {
    let mut d = DocumentCore::from_bytes(&hwp_fixture(2)).expect("열기");
    let len = d.document().sections[0].paragraphs[9].text.chars().count();
    d.insert_text_native(0, 9, len, &"가나다라 마바사 ".repeat(260)).expect("긴 글");
    // 문단 `para`를 `offset`에서 나눠 생긴 빈 문단 `at`에 표를 놓는다. `rows`는 안쪽 표의 줄 수. 뒤에서부터 놓아 앞의 번호가 밀리지 않는다.
    for (page, para, offset, at, rows) in [(2, 10, 0, 10, 4), (1, 9, len + 259 * 9, 10, 3), (0, 2, 0, 2, 2)] {
        if page == bare {
            continue;
        }
        d.split_paragraph_native(0, para, offset, None).expect("빈 문단");
        d.create_table_native(0, at, 0, 2, 2).expect("표");
        for c in 0..4 {
            d.insert_text_in_cell_by_path(0, at, &[(0, c, 0)], 0, &format!("칸{c}")).expect("칸 글");
        }
        d.create_table_in_cell_by_path_native(0, at, &[(0, 0, 0)], 2, rows, 1, None, None, false).expect("안쪽 표");
        for c in 0..usize::from(rows) {
            d.insert_text_in_cell_by_path(0, at, &[(0, 0, 1), (0, c, 0)], 0, "안칸").expect("안쪽 글");
        }
        // rhwp가 표 아래에 만드는 빈 문단은 치운다.
        d.document_mut().sections[0].paragraphs.remove(at + 1);
    }
    d.insert_endnote_native(0, 1, 2).expect("미주");
    d.create_shape_control_native(0, 0, 0, 15000, 7000, 22500, 14400, false, "BehindText", "textbox", false, false, &[]).expect("글상자");
    let at = boxed_slot(&d);
    let path = [(at.cell[0].control as usize, 0, 0)];
    d.insert_text_in_cell_by_path(0, 0, &path, 0, "성:          인").expect("글상자 글");
    put_slot(&mut d, &at, "이름", "이름");
    let paras = d.document().sections[0].paragraphs.iter().enumerate();
    let tables = paras.filter(|(_, p)| p.controls.iter().any(|c| matches!(c, Control::Table(_)))).map(|(k, _)| k as u32).collect();
    (d.export_hwp_native().expect("저장"), tables)
}

/// `three_pages`의 글상자에 있는 누름틀의 자리.
fn boxed_slot(core: &DocumentCore) -> TextPos {
    let control = core.document().sections[0].paragraphs[0].controls.iter().position(|c| matches!(c, Control::Shape(_))).expect("글상자") as u32;
    TextPos { section: 0, para: 0, offset: 3, cell: vec![CellStep { control, cell: 0, para: 0 }] }
}

/// 물음 하나. 답은 글로 적어 견준다.
#[derive(Debug, Clone)]
enum Ask {
    Svg(u32),
    Tables(u32),
    Pictures(u32),
    Caret(TextPos),
    Move(TextPos, Motion),
    Hit(u32, f32, f32),
    Select(TextPos, TextPos),
}

fn ask(e: &mut DocEngine, a: &Ask) -> String {
    match a {
        Ask::Svg(p) => e.render_svg(*p).expect("그림").to_string(),
        Ask::Tables(p) => format!("{:?}", e.tables(&[*p]).expect("표 목록").pages),
        Ask::Pictures(p) => format!("{:?}", e.pictures(&[*p]).expect("그림 목록").pages),
        Ask::Caret(at) => format!("{:?}", e.caret_rect(at)),
        Ask::Move(at, m) => format!("{:?}", e.move_from(at, None, *m, None)),
        Ask::Hit(p, x, y) => format!("{:?}", e.hit(*p, *x, *y)),
        Ask::Select(a, b) => format!("{:?}", e.select(a, b)),
    }
}

/// 물을 것과, 기억한 것을 모두 버리고 맨 처음 물은 답. 쪽마다의 그림과 목록, 안쪽 칸의 커서·이동·누르기·선택, 표와 이웃한 문단에서 표로 들어가기,
/// 쪽에 걸친 문단. 앞의 셋은 이 차례로 물을 때 헷갈리기 쉽다: 0쪽을 거쳐 1쪽을 지은 커서, 그 1쪽의 그림, 1쪽에서 이어졌을 수 있는 2쪽 표의 커서.
fn first_answers(e: &mut DocEngine, tables: &[u32]) -> Vec<(Ask, String)> {
    let at = |para, offset, path: &[(u32, u32, u32)]| {
        let cell = path.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect();
        TextPos { section: 0, para, offset, cell }
    };
    let inner = |para, offset| at(para, offset, &[(0, 0, 1), (0, 0, 0)]);
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    let long = paras.iter().position(|p| p.text.len() > 1000).expect("긴 문단") as u32;
    let mut asks = vec![Ask::Caret(at(long, 2300, &[])), Ask::Svg(1), Ask::Caret(inner(tables[1], 1))];
    asks.extend([Ask::Svg(0), Ask::Svg(2), Ask::Caret(at(long, 3, &[])), Ask::Select(at(0, 1, &[]), at(1, 2, &[]))]);
    asks.extend((0..e.page_count()).flat_map(|p| [Ask::Tables(p), Ask::Pictures(p)]));
    for &para in tables {
        let r = e.caret_rect(&inner(para, 1)).expect("커서").expect("네모");
        asks.extend([Ask::Hit(r.page, r.x + 1.0, r.y + r.height / 2.0), Ask::Caret(inner(para, 1)), Ask::Select(inner(para, 0), inner(para, 1))]);
        asks.extend([Motion::Down, Motion::LineEnd].map(|m| Ask::Move(inner(para, 1), m)));
        asks.extend([Ask::Move(at(para - 1, 0, &[]), Motion::Down), Ask::Move(at(para + 1, 0, &[]), Motion::Up)]);
    }
    // 글상자의 안내문을 누르면 그림을 두 가지 나무로 읽는다.
    let slot = boxed_slot(e.core_for_test());
    let r = e.caret_rect(&slot).expect("커서").expect("네모");
    let press = (r.page, r.x + 12.0, r.y + r.height / 2.0);
    assert_eq!(e.hit(press.0, press.1, press.2).expect("누르기").expect("자리").pos, slot);
    asks.extend([Ask::Hit(press.0, press.1, press.2), Ask::Caret(slot)]);
    let first = |a: Ask| {
        e.trim_caches();
        e.core_mut_for_test();
        let answer = ask(e, &a);
        (a, answer)
    };
    asks.into_iter().map(first).collect()
}

/// 버리지 않고 남겨 둔 쪽의 나무와 목록(`redraw::Kept`)은 물들거나 묵지 않는다: 쪽을 옮겨 다니다 돌아와도, 고치거나 거절되거나 되돌린 뒤에도 답이
/// 맨 처음 물은 것과 같다.
#[test]
fn what_is_kept_is_never_stale() {
    let _one = alone();
    let mut seed = 7u64;
    let mut check = |when: &str, e: &mut DocEngine, want: &[(Ask, String)]| {
        // 앞의 셋은 차례대로, 그 뒤에 모두를 차례를 섞어 두 번씩.
        let mut order: Vec<&(Ask, String)> = want.iter().chain(want).collect();
        for i in (1..order.len()).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            order.swap(i, (seed >> 33) as usize % (i + 1));
        }
        order.splice(0..0, &want[..3]);
        order.retain(|(a, answer)| ask(e, a) != *answer);
        let wrong: Vec<&Ask> = order.iter().map(|(a, _)| a).collect();
        assert!(wrong.is_empty(), "{when}: {} 곳 {:?}", wrong.len(), &wrong[..wrong.len().min(6)]);
    };
    for bare in 0..3 {
        let (o, tables) = three_pages(bare);
        let (mut e, mut twin) = (open(&o), open(&o));
        assert_eq!((e.page_count(), tables.len()), (3, 2));
        let before = first_answers(&mut twin, &tables);
        check(&format!("{bare}쪽만 표가 없을 때"), &mut e, &before);
        if bare != 1 {
            continue;
        }
        // 0쪽 표의 안쪽 칸을 두 줄로 나누면 그 아래가 모두 밀린다.
        let inner = [(0, 0, 1), (0, 0, 0)].map(|(control, cell, para)| CellStep { control, cell, para });
        let at = TextPos { section: 0, para: tables[0], offset: 1, cell: inner.to_vec() };
        let split = EditCmd::SplitParagraph { at: at.clone() };
        let beyond = EditCmd::InsertText { at: TextPos { offset: 99, ..at }, text: "가".into() };
        e.apply(&[split.clone(), beyond], 0).expect_err("없는 자리");
        check("거절한 뒤", &mut e, &before);
        for doc in [&mut e, &mut twin] {
            doc.apply(std::slice::from_ref(&split), 0).expect("칸 문단 나누기");
        }
        check("고친 뒤", &mut e, &first_answers(&mut twin, &tables));
        e.undo(0).expect("되돌리기").expect("되돌릴 것");
        check("되돌린 뒤", &mut e, &before);
    }
}
