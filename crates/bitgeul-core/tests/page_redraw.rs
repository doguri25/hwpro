#![cfg(feature = "testkit")]
//! 같은 쪽은 몇 번을 그려도 같다(`redraw`).
//!
//! rhwp는 칸의 셈을 주소로 기억하고, 머리말의 표와 미주가 있는 구역의 표는 쪽마다 베껴서 그린다. 묵은 셈을 버리지 않으면 베낀 표가 앞서
//! 풀린 표의 주소를 받을 때만 칸 글이 위아래로 밀린다. 주소가 겹치는지는 할당기에 달려 있으므로(CI에서 드물게 한 번), 여기서는 겹치기
//! 쉬운 할당기로 돌린다.

use std::alloc::{GlobalAlloc, Layout, System};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{look_walk, PageLook};
use bitgeul_core::protocol::{EditCmd, FindRange, PageSetup, SelRect, TextPos};
use bitgeul_core::testkit::{zone_fixture, ZoneSpot};
use rhwp::model::table::Cell;

/// 표의 칸 묶음(`Vec<Cell>`)을 칸 수와 상관없이 한 크기로 잡는다. 칸 수가 다른 두 표도 풀린 자리를 서로 물려받는다.
struct OneSize;

const CELL: usize = std::mem::size_of::<Cell>();
const CELLS_MAX: usize = 64;

fn one_size(l: Layout) -> Layout {
    let cells = l.align() == std::mem::align_of::<Cell>() && l.size() > 0 && l.size().is_multiple_of(CELL) && l.size() <= CELL * CELLS_MAX;
    if cells { Layout::new::<[Cell; CELLS_MAX]>() } else { l }
}

// SAFETY: 크기만 늘려 `System`에 넘긴다. 잡을 때와 풀 때 같은 `Layout`에서 같은 크기를 셈한다. `realloc`은 기본 구현(새로 잡아 옮기기)을 쓴다.
unsafe impl GlobalAlloc for OneSize {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        System.alloc(one_size(l))
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, one_size(l))
    }
}

#[global_allocator]
static ALLOC: OneSize = OneSize;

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
