//! M3a 단위 안 잠금: 단위 나무와 모형 순번 짝(T2), 기준의 단위 안 지도(T3).
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read};
use std::ops::Range;

use bitgeul_core::preserve::hwpx::{section_paths, section_prefix, top_units};
use bitgeul_core::preserve::records::{cfb_streams, compressed, plain, section_names, unit_slices};
use bitgeul_core::preserve::tree::{hwp_tree, hwpx_tree, pair, same_shape, Item, Kind, Node};
use bitgeul_core::preserve::{CtrlShape, ModelShape, ParaShape};
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, caption_table_fixture, cell_object_fixture, edit_fixture, edit_fixture_hwpx,
    hwp_fixture, hwpx_fixture, locked_hwp_fixture, locked_hwpx_fixture, object_fixture, refuse_fixture,
    EditFixture, ObjectKind,
};
use rhwp::DocumentCore;

// ---- 도우미 ----

/// hwp 구역마다 단위 바이트.
fn hwp_units(o: &[u8]) -> Vec<Vec<Vec<u8>>> {
    let s = cfb_streams(o).expect("CFB");
    let comp = compressed(&s).expect("압축 플래그");
    section_names(&s)
        .expect("구역 이름")
        .iter()
        .map(|n| {
            let b = plain(&s, n, comp).expect("구역 스트림");
            unit_slices(&b).expect("단위").into_iter().map(<[u8]>::to_vec).collect()
        })
        .collect()
}

/// hwpx 구역마다 최상위 문단 단위 XML.
fn hwpx_units(o: &[u8]) -> Vec<Vec<String>> {
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    section_paths(o)
        .expect("구역 경로")
        .iter()
        .map(|p| {
            let mut x = String::new();
            z.by_name(p.trim_start_matches('/')).expect("구역 항목").read_to_string(&mut x).expect("구역 읽기");
            let pfx = section_prefix(&x).expect("접두어");
            top_units(&x, &pfx).expect("단위").into_iter().map(|r| x[r].to_string()).collect()
        })
        .collect()
}

fn model(o: &[u8]) -> ModelShape {
    ModelShape::of(&DocumentCore::from_bytes(o).expect("열기"))
}

/// 나무의 자기 조각들을 차례로 모은다.
fn leaves(n: &Node, out: &mut Vec<Range<usize>>) {
    for it in &n.items {
        match it {
            Item::Own(r) => out.push(r.clone()),
            Item::Child(c) => leaves(c, out),
        }
    }
}

/// 자기 조각이 빈틈·겹침 없이 `0..len`을 덮고, 마디마다 `span`이 자기 조각들의 처음부터 끝이다.
fn assert_covers(n: &Node, len: usize, what: &str) {
    let mut l = Vec::new();
    leaves(n, &mut l);
    let mut at = 0usize;
    for r in &l {
        assert_eq!(r.start, at, "{what}: 조각 사이 빈틈이나 겹침");
        assert!(r.end >= r.start, "{what}: 거꾸로 된 조각");
        at = r.end;
    }
    assert_eq!(at, len, "{what}: 조각이 단위 끝까지 닿지 않음");
    fn spans(n: &Node, what: &str) {
        let mut l = Vec::new();
        leaves(n, &mut l);
        if let (Some(a), Some(b)) = (l.first(), l.last()) {
            assert_eq!(n.span(), a.start..b.end, "{what}: span");
        }
        for c in n.children() {
            spans(c, what);
        }
    }
    spans(n, what);
}

fn table_unit_hwp() -> Node {
    let u = &hwp_units(&edit_fixture(EditFixture::Table))[0][1];
    hwp_tree(u).expect("hwp 나무")
}

fn table_unit_hwpx() -> Node {
    let u = &hwpx_units(&edit_fixture_hwpx(EditFixture::Table))[0][1];
    hwpx_tree(u).expect("hwpx 나무")
}

/// `edit_fixture(Table)` 단위 1의 모양: 뿌리 → 표 하나 → 목록 4개(캡션 아님), 문단 수 [3,1,1,1],
/// 칸 0 문단 1 → 안쪽 표 → 목록 1 → 문단 1.
fn assert_table_shape(root: &Node, label: &str) {
    assert_eq!(root.kind, Kind::Para);
    let ctrls: Vec<&Node> = root.children().collect();
    assert_eq!(ctrls.len(), 1, "표 문단의 컨트롤 수");
    let t = ctrls[0];
    assert_eq!((t.kind, t.label.as_str()), (Kind::Ctrl, label));
    assert!(t.is_table());
    let lists: Vec<&Node> = t.children().collect();
    assert!(lists.iter().all(|l| l.kind == Kind::List && !l.caption));
    assert_eq!(lists.iter().map(|l| l.children().count()).collect::<Vec<_>>(), vec![3, 1, 1, 1]);
    let holder = lists[0].children().nth(1).expect("칸 0 문단 1");
    assert_eq!(holder.kind, Kind::Para);
    let inner: Vec<&Node> = holder.children().collect();
    assert_eq!(inner.len(), 1);
    assert_eq!(inner[0].label, label);
    let il: Vec<&Node> = inner[0].children().collect();
    assert_eq!(il.len(), 1);
    assert_eq!(il[0].children().count(), 1);
}

// ---- T2: 나무와 순번 짝 ----

#[test]
fn hwp_tree_of_table_unit() {
    let o = edit_fixture(EditFixture::Table);
    let units = &hwp_units(&o)[0];
    let root = hwp_tree(&units[1]).expect("hwp 나무");
    assert_table_shape(&root, "tbl ");
    for (i, u) in units.iter().enumerate() {
        let t = hwp_tree(u).unwrap_or_else(|| panic!("단위 {i} 나무"));
        assert_covers(&t, u.len(), &format!("단위 {i}"));
    }
}

#[test]
fn hwpx_tree_of_table_unit() {
    let o = edit_fixture_hwpx(EditFixture::Table);
    let units = &hwpx_units(&o)[0];
    let root = hwpx_tree(&units[1]).expect("hwpx 나무");
    assert_table_shape(&root, "tbl");
    for (i, u) in units.iter().enumerate() {
        let t = hwpx_tree(u).unwrap_or_else(|| panic!("단위 {i} 나무"));
        assert_covers(&t, u.len(), &format!("단위 {i}"));
    }
}

/// 캡션 표 시험 문서의 바깥 표 컨트롤: 목록 5개, 캡션은 첫째 하나.
fn assert_caption_lists(root: &Node) {
    let t = root.children().next().expect("바깥 표");
    assert!(t.is_table());
    let flags: Vec<bool> = t.children().map(|l| l.caption).collect();
    assert_eq!(flags, vec![true, false, false, false, false]);
    let cap = t.children().next().expect("캡션 목록");
    assert_eq!(cap.children().count(), 1, "캡션 문단 하나");
}

#[test]
fn caption_fixture_has_caption_list() {
    let hwp = &hwp_units(&caption_table_fixture(false))[0][1];
    let root = hwp_tree(hwp).expect("hwp 나무");
    assert_caption_lists(&root);
    assert_covers(&root, hwp.len(), "hwp 캡션 단위");

    let hwpx = &hwpx_units(&caption_table_fixture(true))[0][1];
    let root = hwpx_tree(hwpx).expect("hwpx 나무");
    assert_caption_lists(&root);
    assert_covers(&root, hwpx.len(), "hwpx 캡션 단위");
    let cap = root.children().next().and_then(|t| t.children().next()).expect("캡션 목록");
    assert!(hwpx[cap.span()].contains("표 제목"));
}

#[test]
fn pair_matches_model() {
    for (tree, o) in [
        (table_unit_hwp(), edit_fixture(EditFixture::Table)),
        (table_unit_hwpx(), edit_fixture_hwpx(EditFixture::Table)),
    ] {
        let p = pair(&tree, &model(&o).sections[0][1]);
        assert_eq!(p.controls.len(), 1);
        let t = p.controls[0].as_ref().expect("바깥 표 짝");
        assert_eq!((t.tree, t.cells.iter().map(|c| c.tree).collect::<Vec<_>>()), (0, vec![0, 1, 2, 3]));
        assert_eq!(t.cells.iter().map(|c| c.paras.len()).collect::<Vec<_>>(), vec![3, 1, 1, 1]);
        let inner = t.cells[0].paras[1].controls[0].as_ref().expect("안쪽 표");
        assert_eq!((inner.tree, inner.cells.len(), inner.cells[0].paras.len()), (0, 1, 1));
    }
}

#[test]
fn pair_skips_caption() {
    for hwpx in [false, true] {
        let o = caption_table_fixture(hwpx);
        let tree = if hwpx { hwpx_tree(&hwpx_units(&o)[0][1]) } else { hwp_tree(&hwp_units(&o)[0][1]) };
        let tree = tree.expect("나무");
        let p = pair(&tree, &model(&o).sections[0][1]);
        let t = p.controls[0].as_ref().expect("바깥 표 짝");
        assert_eq!(t.cells.iter().map(|c| c.tree).collect::<Vec<_>>(), vec![1, 2, 3, 4], "hwpx={hwpx}");
        assert!(t.cells[0].paras[1].controls[0].is_some(), "안쪽 표");
    }
}

/// 모형 문단 1의 바깥 표 칸들.
fn outer_cells(m: &ParaShape) -> Vec<Vec<ParaShape>> {
    match &m.controls[0] {
        CtrlShape::Table { cells } => cells.clone(),
        CtrlShape::Other => panic!("표가 아님"),
    }
}

#[test]
fn pair_mismatch_is_none() {
    for (tree, o) in [
        (table_unit_hwp(), edit_fixture(EditFixture::Table)),
        (table_unit_hwpx(), edit_fixture_hwpx(EditFixture::Table)),
    ] {
        let m = model(&o).sections[0][1].clone();

        // 표가 하나 더 있는 모형 → 그 문단의 모든 컨트롤 짝 없음.
        let mut more = m.clone();
        more.controls.push(CtrlShape::Table { cells: vec![vec![ParaShape::default()]] });
        let p = pair(&tree, &more);
        assert_eq!(p.controls.len(), 2);
        assert!(p.controls.iter().all(Option::is_none));

        // 칸 수가 하나 적은 표 → 그 표 짝 없음.
        let mut fewer = m.clone();
        let mut cells = outer_cells(&m);
        cells.pop();
        fewer.controls[0] = CtrlShape::Table { cells };
        let p = pair(&tree, &fewer);
        assert_eq!(p.controls.len(), 1);
        assert!(p.controls[0].is_none());

        // 칸 문단 수가 다른 표 → 그 표 짝 없음.
        let mut paras = m.clone();
        let mut cells = outer_cells(&m);
        cells[1].push(ParaShape::default());
        paras.controls[0] = CtrlShape::Table { cells };
        assert!(pair(&tree, &paras).controls[0].is_none());

        // 안쪽 표만 어긋나면 바깥 표는 짝짓고 안쪽 표만 짝 없음.
        let mut inner = m.clone();
        let mut cells = outer_cells(&m);
        cells[0][1].controls[0] = CtrlShape::Other;
        inner.controls[0] = CtrlShape::Table { cells };
        let p = pair(&tree, &inner);
        let t = p.controls[0].as_ref().expect("바깥 표 짝");
        assert_eq!(t.cells[0].paras[1].controls.len(), 1);
        assert!(t.cells[0].paras[1].controls[0].is_none());
    }
}

/// 칸 1에 문단을 하나 더 넣은 `edit_fixture(Table)`.
fn split_cell_core() -> DocumentCore {
    let mut core = DocumentCore::from_bytes(&edit_fixture(EditFixture::Table)).expect("열기");
    core.split_paragraph_in_cell_by_path(0, 1, &[(0, 1, 0)], 1, None).expect("칸 나누기");
    core
}

#[test]
fn same_shape_detects_child_count() {
    let a = table_unit_hwp();
    assert!(same_shape(&a, &table_unit_hwp()));
    let b = hwp_tree(&hwp_units(&split_cell_core().export_hwp_native().expect("hwp"))[0][1]).expect("나무");
    assert!(!same_shape(&a, &b));
    assert!(!same_shape(&b, &a));

    let x = table_unit_hwpx();
    assert!(same_shape(&x, &table_unit_hwpx()));
    let y = hwpx_tree(&hwpx_units(&split_cell_core().export_hwpx_native().expect("hwpx"))[0][1]).expect("나무");
    assert!(!same_shape(&x, &y));
    // 형식이 달라 라벨이 다르면 다른 모양.
    assert!(!same_shape(&a, &x));
}

#[test]
fn bad_units_have_no_tree() {
    // hwp: 레코드가 잘림, 첫 레코드가 문단 머리가 아님, level이 튐.
    let u = &hwp_units(&edit_fixture(EditFixture::Table))[0][1];
    assert!(hwp_tree(&u[..u.len() - 1]).is_none());
    assert!(hwp_tree(&[]).is_none());
    let mut jump = u.clone();
    // 둘째 레코드(level 1)의 level을 3으로.
    let first_len = 4 + (u32::from_le_bytes([u[0], u[1], u[2], u[3]]) >> 20) as usize;
    let h = u32::from_le_bytes([u[first_len], u[first_len + 1], u[first_len + 2], u[first_len + 3]]);
    let h = (h & !(0x3ff << 10)) | (3 << 10);
    jump[first_len..first_len + 4].copy_from_slice(&h.to_le_bytes());
    assert!(hwp_tree(&jump).is_none());
    assert!(hwp_tree(&u[first_len..]).is_none(), "문단 머리로 시작하지 않음");

    // hwpx: 짝이 안 맞음, 목록 밖 문단, 문단이 아님.
    let x = &hwpx_units(&edit_fixture_hwpx(EditFixture::Table))[0][1];
    assert!(hwpx_tree(&x[..x.len() - 3]).is_none());
    let close = x.rfind("</").expect("닫는 태그");
    let pfx = &x[1..x.find(':').expect("접두어")];
    let mut stray = x.clone();
    stray.insert_str(close, &format!("<{pfx}:p></{pfx}:p>"));
    assert!(hwpx_tree(&stray).is_none(), "목록 밖 문단");
    assert!(hwpx_tree("<a></a>").is_none());
    assert!(hwpx_tree(&format!(" {x}")).is_none(), "문단 앞 글");
}

/// testkit의 모든 시험 문서 단위: 나무가 서고, 자기 조각을 이어 붙이면 단위 바이트 그대로다.
#[test]
fn every_fixture_unit_tree_covers_bytes() {
    let mut hwp: Vec<(String, Vec<u8>)> = vec![
        ("hwp_fixture(1)".into(), hwp_fixture(1)),
        ("hwp_fixture(3)".into(), hwp_fixture(3)),
        ("object_fixture(Table)".into(), object_fixture(ObjectKind::Table)),
        ("object_fixture(Picture)".into(), object_fixture(ObjectKind::Picture)),
        ("cell_object_fixture".into(), cell_object_fixture()),
        ("locked_hwp_fixture".into(), locked_hwp_fixture()),
        ("refuse_fixture".into(), refuse_fixture()),
        ("caption_table_fixture(hwp)".into(), caption_table_fixture(false)),
    ];
    let mut hwpx: Vec<(String, Vec<u8>)> = vec![
        ("hwpx_fixture(1)".into(), hwpx_fixture(1)),
        ("hwpx_fixture(3)".into(), hwpx_fixture(3)),
        ("locked_hwpx_fixture".into(), locked_hwpx_fixture()),
        ("all_locked_hwpx_fixture".into(), all_locked_hwpx_fixture()),
        ("caption_table_fixture(hwpx)".into(), caption_table_fixture(true)),
    ];
    for k in [
        EditFixture::Plain { pages: 2 },
        EditFixture::LongParagraph,
        EditFixture::Table,
        EditFixture::Footnote,
        EditFixture::HeaderFooter,
        EditFixture::TwoSections,
    ] {
        hwp.push((format!("edit_fixture({k:?})"), edit_fixture(k)));
        hwpx.push((format!("edit_fixture_hwpx({k:?})"), edit_fixture_hwpx(k)));
    }
    // 그림·표 개체는 hwpx로도 본다.
    for k in [ObjectKind::Table, ObjectKind::Picture] {
        let core = DocumentCore::from_bytes(&object_fixture(k)).expect("열기");
        hwpx.push((format!("object_fixture({k:?}) hwpx"), core.export_hwpx_native().expect("hwpx")));
    }
    let core = DocumentCore::from_bytes(&cell_object_fixture()).expect("열기");
    hwpx.push(("cell_object_fixture hwpx".into(), core.export_hwpx_native().expect("hwpx")));

    let mut count = 0usize;
    for (name, o) in &hwp {
        for (s, units) in hwp_units(o).iter().enumerate() {
            for (i, u) in units.iter().enumerate() {
                let t = hwp_tree(u).unwrap_or_else(|| panic!("{name} 구역 {s} 단위 {i}: 나무 없음"));
                assert_covers(&t, u.len(), &format!("{name} 구역 {s} 단위 {i}"));
                assert!(same_shape(&t, &t));
                count += 1;
            }
        }
    }
    for (name, o) in &hwpx {
        for (s, units) in hwpx_units(o).iter().enumerate() {
            for (i, u) in units.iter().enumerate() {
                let t = hwpx_tree(u).unwrap_or_else(|| panic!("{name} 구역 {s} 단위 {i}: 나무 없음"));
                assert_covers(&t, u.len(), &format!("{name} 구역 {s} 단위 {i}"));
                count += 1;
            }
        }
    }
    assert!(count > 50, "본 단위 수 {count}");
}
