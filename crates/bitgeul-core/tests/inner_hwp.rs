//! M3a hwp 단위 안 세 갈래 병합(T6). `cargo test -p bitgeul-core --all-features --test inner_hwp`
//!
//! 시험 문서는 `inner_hwp_fixture`(문단·칸 번호는 `EditFixture::Table`과 같다): 표 단위(구역 0 문단 1)는 `Inner`.
//! 모든 칸 LIST_HEADER 속성 비트 25가 켜져 있어(rhwp는 다시 쓸 때 버린다) 표 머리만 O ≠ R0'이고, 칸 3 문단 0("칸4")만
//! 참으로 잠겼다. 칸 0은 문단 셋: "칸1", 안쪽 표를 품은 문단, 빈 문단. 단위 안 병합은 `set_capture_options_for_test`로 켠다.
//! 저장 길은 `export_for_save` → `merge` → `verify_units` → `verify`.
#![cfg(feature = "testkit")]

use std::io::{Cursor, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::records::{
    cfb_streams, compressed, deflate, ext_payloads, parse_recs, plain, units, TAG_CTRL_HEADER, TAG_LIST_HEADER,
    TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT,
};
use bitgeul_core::preserve::tree::{hwp_tree, Node};
use bitgeul_core::preserve::{
    merge, text_walk, verify, verify_units, CaptureOptions, LayoutPolicy, Need, PreserveError, PreserveOptions,
    UnitLock, VerifyFailure,
};
use bitgeul_core::protocol::{CellStep, CharProps, EditCmd, TextPos};
use bitgeul_core::testkit::{
    caption_table_fixture, ext_payload_fixture, inner_hwp_fixture, long_table_fixture, slot_fixture, SlotKind, LONG_TABLE_ROWS,
};
use rhwp::DocumentCore;

// ---- 도우미 ----

const INNER: CaptureOptions = CaptureOptions { inner: true, top_text: false, ext_payload: false };

/// 80자(칸 너비에서 줄이 여럿으로 늘어난다).
const LONG: &str = "가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타";

/// 단위 안 병합(①만)을 켜고 연다.
fn on(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.set_capture_options_for_test(INNER);
    e
}

fn step(cell: u32, para: u32) -> CellStep {
    CellStep { control: 0, cell, para }
}

/// 바깥 표 칸 `cell`의 문단 `para`, 글자 `offset`.
fn cp(cell: u32, para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(cell, para)] }
}

/// 칸 0 문단 1의 안쪽 표, 안쪽 칸 0의 문단 0, 글자 `offset`.
fn nested(offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(0, 1), step(0, 0)] }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

fn delete(from: TextPos, to: TextPos) -> EditCmd {
    EditCmd::DeleteRange { from, to }
}

fn split(at: TextPos) -> EditCmd {
    EditCmd::SplitParagraph { at }
}

fn join(at: TextPos) -> EditCmd {
    EditCmd::JoinWithPrevious { at }
}

fn replace(start: TextPos, end: TextPos, text: &str, expect: &str) -> EditCmd {
    EditCmd::ReplaceRange { start, end, text: text.to_string(), expect: expect.to_string() }
}

/// 저장 길 한 번(모두 성공해야 한다).
fn save(e: &mut DocEngine) -> (SaveSnapshot, Vec<u8>) {
    save_with(e, &PreserveOptions::default())
}

fn save_with(e: &mut DocEngine, opt: &PreserveOptions) -> (SaveSnapshot, Vec<u8>) {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, opt).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    (snap, out)
}

/// 파일의 풀린 구역 0 스트림.
fn section0(file: &[u8]) -> Vec<u8> {
    let s = cfb_streams(file).expect("CFB");
    let comp = compressed(&s).expect("압축 플래그");
    plain(&s, "/BodyText/Section0", comp).expect("구역 0")
}

/// 파일의 구역 0 스트림을 `sec`(풀린 레코드)로 바꾼 파일.
fn with_section0(file: &[u8], sec: &[u8]) -> Vec<u8> {
    let comp = compressed(&cfb_streams(file).expect("CFB")).expect("압축 플래그");
    let data = if comp { deflate(sec) } else { sec.to_vec() };
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec())).expect("CFB 열기");
    c.create_stream("/BodyText/Section0").expect("구역 0").write_all(&data).expect("쓰기");
    c.flush().expect("flush");
    c.into_inner().into_inner()
}

/// 단위 하나와 그 나무.
struct U {
    b: Vec<u8>,
    t: Node,
}

fn tree_of(b: Vec<u8>) -> U {
    let t = hwp_tree(&b).expect("나무");
    U { b, t }
}

/// 파일의 구역 0 단위 `k`.
fn unit(file: &[u8], k: usize) -> U {
    let s = section0(file);
    let u = units(&parse_recs(&s).expect("레코드"))[k];
    tree_of(s[u.start..u.end].to_vec())
}

/// 기준의 R0' 단위(구역 0 문단 `k`, `Inner`여야 한다).
fn r0_unit(snap: &SaveSnapshot, k: u32) -> U {
    let UnitLock::Inner(i) = snap.base.unit_lock(0, k) else { panic!("단위 {k}가 Inner가 아님") };
    tree_of(i.r0.to_vec())
}

fn own_bytes(u: &U, n: &Node) -> Vec<u8> {
    n.own().flat_map(|r| u.b[r.clone()].to_vec()).collect()
}

/// 바깥 표 컨트롤 마디.
fn outer(u: &U) -> &Node {
    u.t.children().find(|c| c.is_table()).expect("바깥 표")
}

/// 안쪽 표 컨트롤 마디(바깥 칸 0 문단 1의 표).
fn inner_table(u: &U) -> &Node {
    outer(u)
        .children()
        .next()
        .and_then(|l| l.children().nth(1))
        .and_then(|p| p.children().find(|c| c.is_table()))
        .expect("안쪽 표")
}

/// 바깥 표 컨트롤의 자기 레코드(CTRL_HEADER·TABLE 등).
fn ctrl_header(u: &U) -> Vec<u8> {
    own_bytes(u, outer(u))
}

/// 표 컨트롤 마디의 높이(CTRL_HEADER 몸 20..24).
fn height(u: &U, t: &Node) -> u32 {
    let own = own_bytes(u, t);
    let r = parse_recs(&own).expect("레코드")[0];
    assert_eq!(r.tag, TAG_CTRL_HEADER);
    u32::from_le_bytes(own[r.body + 20..r.body + 24].try_into().expect("4바이트"))
}

/// 표 컨트롤 자기 레코드에서 높이(CTRL_HEADER 몸 20..24)를 0으로 가린 것.
fn ctrl_without_height(u: &U, t: &Node) -> Vec<u8> {
    let mut own = own_bytes(u, t);
    let r = parse_recs(&own).expect("레코드")[0];
    own[r.body + 20..r.body + 24].fill(0);
    own
}

/// 단위 안 모든 목록 머리(LIST_HEADER) 레코드, 나무 차례.
fn list_headers(u: &U) -> Vec<Vec<u8>> {
    fn walk(u: &U, n: &Node, out: &mut Vec<Vec<u8>>) {
        if n.kind == bitgeul_core::preserve::tree::Kind::List {
            out.push(own_bytes(u, n));
        }
        for c in n.children() {
            walk(u, c, out);
        }
    }
    let mut out = Vec::new();
    walk(u, &u.t, &mut out);
    out
}

/// LIST_HEADER 몸의 문단 수(0..2).
fn list_count(h: &[u8]) -> u16 {
    let r = parse_recs(h).expect("레코드")[0];
    assert_eq!(r.tag, TAG_LIST_HEADER);
    u16::from_le_bytes([h[r.body], h[r.body + 1]])
}

/// 레코드 열을 줄 배치를 가려 읽는다(PARA_LINE_SEG 빼고 PARA_HEADER 16..18을 0으로).
fn masked(b: &[u8]) -> Vec<(u16, u16, Vec<u8>)> {
    parse_recs(b)
        .expect("레코드")
        .iter()
        .filter(|r| r.tag != TAG_PARA_LINE_SEG)
        .map(|r| {
            let mut body = b[r.body..r.end].to_vec();
            if r.tag == TAG_PARA_HEADER && body.len() >= 18 {
                body[16..18].fill(0);
            }
            (r.tag, r.level, body)
        })
        .collect()
}

/// 바깥 표 칸 `k`(목록 마디)의 문단들(줄 배치 가림).
fn cell_own(u: &U, k: usize) -> Vec<(u16, u16, Vec<u8>)> {
    let l = outer(u).children().nth(k).expect("칸 목록");
    l.children().flat_map(|p| masked(&u.b[p.span()])).collect()
}

/// 바깥 표 칸 `k`의 문단들 바이트 그대로.
fn cell_raw(u: &U, k: usize) -> Vec<u8> {
    let l = outer(u).children().nth(k).expect("칸 목록");
    l.children().flat_map(|p| u.b[p.span()].to_vec()).collect()
}

fn cell_para_count(u: &U, k: usize) -> usize {
    outer(u).children().nth(k).expect("칸 목록").children().count()
}

/// 문단 마디의 줄 수(PARA_HEADER 몸 16..18).
fn line_count(u: &U, p: &Node) -> u16 {
    let own = own_bytes(u, p);
    let r = parse_recs(&own).expect("레코드")[0];
    assert_eq!(r.tag, TAG_PARA_HEADER);
    u16::from_le_bytes([own[r.body + 16], own[r.body + 17]])
}

/// 저장본을 다시 열어 읽은 글(`text_walk`).
fn reopen_text(out: &[u8]) -> Vec<String> {
    text_walk(&DocumentCore::from_bytes(out).expect("다시 열기"))
}

/// O + (R1 − R0')를 u32로.
fn delta(o: u32, b: u32, r: u32) -> u32 {
    u32::try_from(i64::from(o) + i64::from(r) - i64::from(b)).expect("범위")
}

// ---- 시험 ----

#[test]
fn short_insert_keeps_table_header() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot), "표 CTRL_HEADER는 O 그대로(줄 수가 그대로라 높이도)");
    assert_eq!(list_headers(&xt), list_headers(&ot), "칸 머리(비트 25 포함) O 그대로");
    assert_eq!(cell_own(&xt, 2), cell_own(&ot, 2), "다른 칸 문단은 O(줄 배치 이식만 허용)");
    assert_eq!(cell_own(&xt, 3), cell_own(&ot, 3), "잠긴 칸4는 O");
    assert!(reopen_text(&out).contains(&"칸2가나".to_string()));
    assert_eq!(merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap().1.inner, 1);
    // 다른 단위는 O 그대로.
    assert_eq!(unit(&out, 0).b, unit(&o, 0).b);
}

#[test]
fn long_insert_adds_height_delta() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), LONG)], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ot, bt, rt, xt) = (unit(&o, 1), r0_unit(&snap, 1), tree_of(unit_of(&snap.r1, 1)), unit(&out, 1));
    let para = |u: &U| -> u16 {
        let l = outer(u).children().nth(1).expect("칸 1");
        line_count(u, l.children().next().expect("칸 1 문단 0"))
    };
    assert!(para(&rt) > para(&bt), "칸 문단 줄 수가 늘어야 한다: R0' {} R1 {}", para(&bt), para(&rt));
    assert_ne!(height(&bt, outer(&bt)), height(&rt, outer(&rt)), "rhwp가 표 높이를 다시 계산했다");
    assert_table_header([&ot, &bt, &rt, &xt], outer, "바깥");
    for (x, (oh, (bh, rh))) in
        list_headers(&xt).iter().zip(list_headers(&ot).iter().zip(list_headers(&bt).iter().zip(list_headers(&rt).iter())))
    {
        // 칸 높이(20..24)는 높이 규칙, 그 밖은 O.
        let body = |h: &[u8]| parse_recs(h).expect("레코드")[0].body;
        let (xb, ob) = (body(x), body(oh));
        assert_eq!(x[..xb + 20], oh[..ob + 20], "칸 머리 앞부분 O");
        assert_eq!(x[xb + 24..], oh[ob + 24..], "칸 머리 뒷부분 O");
        let get = |h: &[u8]| u32::from_le_bytes(h[body(h) + 20..body(h) + 24].try_into().expect("4"));
        assert_eq!(get(x), delta(get(oh), get(bh), get(rh)), "칸 높이 = O + (R1 − R0')");
    }
    assert_eq!(cell_own(&xt, 2), cell_own(&ot, 2));
    assert!(reopen_text(&out).iter().any(|t| t.starts_with("칸2가나다")));
}

/// 표 컨트롤 자기 부분의 병합 결과: 높이 = O + (R1 − R0')(높이 규칙이 켜진 경우). 높이 밖은 R1이 R0'와 높이만
/// 다르면 O 그대로, 그 밖도 다르면(rhwp가 표 높이를 바꾸면 봉인이 깨져 CommonObjAttr를 모형에서 다시 짜 4바이트
/// 길어진다) 규칙 3(나)대로 O = R0'일 때 R1 것이다.
fn assert_table_header([ot, bt, rt, xt]: [&U; 4], f: fn(&U) -> &Node, name: &str) {
    let (ho, hb, hr) = (height(ot, f(ot)), height(bt, f(bt)), height(rt, f(rt)));
    assert_eq!(height(xt, f(xt)), delta(ho, hb, hr), "{name} 표 높이 = O + (R1 − R0')");
    let rest = |u: &U| ctrl_without_height(u, f(u));
    if rest(rt) == rest(bt) {
        assert_eq!(rest(xt), rest(ot), "{name} 표 높이 밖은 O");
    } else {
        assert_eq!(rest(ot), rest(bt), "{name} 표 머리 O = R0'");
        assert_eq!(rest(xt), rest(rt), "{name} 표 머리는 규칙 3(나)로 R1 것");
    }
}

/// R1 파일의 구역 0 단위 `k` 바이트.
fn unit_of(file: &[u8], k: usize) -> Vec<u8> {
    unit(file, k).b
}

#[test]
fn short_insert_with_rhwp_height_change_keeps_o_height() {
    // 조사 물음 4의 끝: R1 높이 ≠ R0' 높이인데 줄 수가 그대로면 O 높이. testkit에서는 rhwp가 짧은 넣기로 높이를 바꾸지
    // 않으므로 R1을 손으로 높이만 바꿔 merge에 준다.
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let mut sec = section0(&snap.r1);
    let u = units(&parse_recs(&sec).unwrap())[1];
    let t = hwp_tree(&sec[u.start..u.end]).unwrap();
    let ctrl = t.children().find(|c| c.is_table()).unwrap();
    let at = u.start + ctrl.own().next().unwrap().start;
    let r = parse_recs(&sec[at..u.end]).unwrap()[0];
    let hat = at + r.body + 20;
    let h = u32::from_le_bytes(sec[hat..hat + 4].try_into().unwrap());
    sec[hat..hat + 4].copy_from_slice(&(h + 1000).to_le_bytes());
    let r1 = with_section0(&snap.r1, &sec);
    let (out, report) = merge(&snap.base, &r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    assert_eq!(report.inner, 1);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    assert_eq!(height(&xt, outer(&xt)), height(&ot, outer(&ot)), "줄 수가 그대로면 O 높이");
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot));
}

#[test]
fn split_and_join_patch_list_count() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[split(cp(0, 0, 1))], 0).expect("칸1 나누기");
    let (snap, out) = save(&mut e);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    let (bt, rt) = (r0_unit(&snap, 1), tree_of(unit_of(&snap.r1, 1)));
    let (oh, xh) = (list_headers(&ot), list_headers(&xt));
    assert_eq!(list_count(&xh[0]), list_count(&oh[0]) + 1, "칸 0 문단 수 = O + 1");
    let body = parse_recs(&oh[0]).unwrap()[0].body;
    assert_eq!(xh[0][..body], oh[0][..body]);
    assert_eq!(xh[0][body + 2..], oh[0][body + 2..], "문단 수 밖은 O(비트 25 포함)");
    assert_eq!(xh[1..], oh[1..], "다른 칸 머리 O");
    // 칸 문단 수가 바뀌어 표 높이는 높이 규칙대로.
    assert_table_header([&ot, &bt, &rt, &xt], outer, "바깥");
    assert_eq!(cell_para_count(&xt, 0), cell_para_count(&ot, 0) + 1);
    assert_eq!(cell_own(&xt, 1), cell_own(&ot, 1));
    let text = reopen_text(&out);
    assert!(text.contains(&"칸".to_string()) && text.contains(&"1".to_string()), "{text:?}");

    e.apply(&[join(cp(0, 1, 0))], 10_000).expect("칸1 합치기");
    let (_, out) = save(&mut e);
    let xt = unit(&out, 1);
    // 다시 합치면 목록 머리·표 머리·다른 칸 문단은 O(줄 배치 이식만). 합친 칸 문단 자체는 rhwp가 글자 모양 조각을
    // 둘로 남겨 R1 것이다(`split_then_join_restores_original_unit`, 무시).
    assert_eq!(list_headers(&xt), list_headers(&ot), "합친 뒤 칸 머리 = O");
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot), "합친 뒤 표 머리 = O");
    assert_eq!(cell_para_count(&xt, 0), cell_para_count(&ot, 0));
    let rest = |u: &U| -> Vec<Vec<u8>> {
        outer(u).children().next().unwrap().children().skip(1).map(|p| masked(&u.b[p.span()]).concat_bytes()).collect()
    };
    assert_eq!(rest(&xt), rest(&ot), "칸 0 문단 1·2 = O");
    for k in 1..4 {
        assert_eq!(cell_own(&xt, k), cell_own(&ot, k), "칸 {k} = O");
    }
    assert!(reopen_text(&out).contains(&"칸1".to_string()));
}

#[test]
#[ignore = "rhwp 0.9.2는 나눈 칸 문단을 다시 합치면 글자 모양 조각을 둘로 남긴다(PARA_HEADER 몸 12..14 = 2, \
            PARA_CHAR_SHAPE 16바이트). 그래서 합친 칸 문단은 R0'와 달라 R1 것이 된다(병합 규칙대로)"]
fn split_then_join_restores_original_unit() {
    // 계획 T6 `split_and_join_patch_list_count`의 "다시 합치면 단위 = O(줄 배치 이식만)".
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[split(cp(0, 0, 1))], 0).expect("칸1 나누기");
    e.apply(&[join(cp(0, 1, 0))], 10_000).expect("칸1 합치기");
    let (_, out) = save(&mut e);
    assert_eq!(masked(&unit(&out, 1).b), masked(&unit(&o, 1).b), "다시 합치면 단위 = O(줄 배치 이식만)");
}

#[test]
fn split_undo_redo_then_save() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[split(cp(0, 0, 1))], 0).expect("나누기");
    e.undo(10_000).unwrap().expect("되돌리기");
    e.redo(20_000).unwrap().expect("다시 하기");
    e.apply(&[insert(cp(0, 1, 1), "가")], 30_000).expect("새 문단에 넣기");
    let (_, out) = save(&mut e);
    let xt = unit(&out, 1);
    let doc = e.core_for_test().document();
    let rhwp::model::control::Control::Table(t) = &doc.sections[0].paragraphs[1].controls[0] else { panic!("표") };
    assert_eq!(cell_para_count(&xt, 0), t.cells[0].paragraphs.len(), "칸 문단 수 = 모형");
    assert_eq!(list_count(&list_headers(&xt)[0]) as usize, t.cells[0].paragraphs.len());
    let text = reopen_text(&out);
    assert!(text.contains(&"칸".to_string()) && text.contains(&"1가".to_string()), "{text:?}");
}

#[test]
fn delete_and_replace_in_cell() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[delete(cp(0, 0, 0), cp(0, 0, 1))], 0).expect("칸1 지우기");
    e.apply(&[replace(cp(1, 0, 0), cp(1, 0, 1), "셀", "칸")], 10_000).expect("칸2 바꾸기");
    let (_, out) = save(&mut e);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    let text = reopen_text(&out);
    assert!(text.contains(&"1".to_string()) && text.contains(&"셀2".to_string()), "{text:?}");
    assert_eq!(cell_own(&xt, 2), cell_own(&ot, 2));
    assert_eq!(cell_own(&xt, 3), cell_own(&ot, 3));
    assert_eq!(list_headers(&xt), list_headers(&ot));
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot));
}

#[test]
fn replace_all_across_cells_saves() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    let cmds: Vec<EditCmd> = (0..3).map(|k| replace(cp(k, 0, 0), cp(k, 0, 1), "셀", "칸")).collect();
    e.apply(&cmds, 0).expect("세 칸 바꾸기");
    let (snap, out) = save(&mut e);
    let report = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap().1;
    assert_eq!(report.inner, 1);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    for k in 0..3 {
        assert_ne!(cell_own(&xt, k), cell_own(&ot, k), "칸 {k}는 R1 것");
    }
    assert_eq!(cell_own(&xt, 3), cell_own(&ot, 3), "칸4는 O");
    assert_eq!(list_headers(&xt), list_headers(&ot));
    let text = reopen_text(&out);
    for t in ["셀1", "셀2", "셀3", "칸4"] {
        assert!(text.contains(&t.to_string()), "{t}: {text:?}");
    }
}

#[test]
fn nested_cell_edit_saves() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(nested(2), "가")], 0).expect("안칸 넣기");
    let (_, out) = save(&mut e);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    assert_eq!(own_bytes(&xt, inner_table(&xt)), own_bytes(&ot, inner_table(&ot)), "안쪽 표 머리 O");
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot), "바깥 표 머리 O");
    assert_eq!(list_headers(&xt), list_headers(&ot));
    assert!(reopen_text(&out).contains(&"안칸가".to_string()));
}

#[test]
fn nested_long_insert_grows_both_heights() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(nested(2), LONG)], 0).expect("안칸 길게 넣기");
    let (snap, out) = save(&mut e);
    let (ot, bt, rt, xt) = (unit(&o, 1), r0_unit(&snap, 1), tree_of(unit_of(&snap.r1, 1)), unit(&out, 1));
    // rhwp는 안쪽 표 높이만 다시 계산하고 바깥 표 높이는 그대로 쓴다(R1 = R0'). 바깥은 높이 규칙상 변화량을 더할
    // 자리지만 변화량이 0이라 O 값이다.
    assert_ne!(height(&bt, inner_table(&bt)), height(&rt, inner_table(&rt)), "안쪽 표 높이를 rhwp가 다시 계산했다");
    assert_table_header([&ot, &bt, &rt, &xt], outer, "바깥");
    assert_table_header([&ot, &bt, &rt, &xt], inner_table, "안쪽");
    assert!(reopen_text(&out).iter().any(|t| t.starts_with("안칸가나다")));
}

#[test]
fn empty_cell_paragraphs_split_and_save() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[split(cp(0, 2, 0))], 0).expect("빈 문단 나누기");
    e.apply(&[split(cp(0, 2, 0))], 10_000).expect("빈 문단 다시 나누기");
    e.apply(&[insert(cp(0, 4, 0), "끝")], 20_000).expect("마지막 빈 문단에 넣기");
    let (_, out) = save(&mut e);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    assert_eq!(cell_para_count(&xt, 0), cell_para_count(&ot, 0) + 2);
    assert_eq!(list_count(&list_headers(&xt)[0]), list_count(&list_headers(&ot)[0]) + 2);
    // 칸 0 문단 0·1(안쪽 표 포함)은 O 그대로.
    let l = |u: &U| -> Vec<Vec<u8>> {
        outer(u).children().next().unwrap().children().take(2).map(|p| masked(&u.b[p.span()]).concat_bytes()).collect()
    };
    assert_eq!(l(&xt), l(&ot));
    let text = reopen_text(&out);
    assert!(text.contains(&"끝".to_string()), "{text:?}");
}

trait ConcatBytes {
    fn concat_bytes(&self) -> Vec<u8>;
}

impl ConcatBytes for Vec<(u16, u16, Vec<u8>)> {
    fn concat_bytes(&self) -> Vec<u8> {
        self.iter().flat_map(|(t, l, b)| t.to_le_bytes().into_iter().chain(l.to_le_bytes()).chain(b.iter().copied())).collect()
    }
}

#[test]
fn page_spanning_table_long_insert() {
    // 쪽을 넘는 표(60행)의 마지막 칸에 80자. 병합·단위 검사는 통과하고, 쪽 수 검사는 통과거나 PageCount.
    let o = long_table_fixture(false);
    let mut e = on(&o);
    let last = u32::from(LONG_TABLE_ROWS) * 2 - 2;
    e.apply(&[insert(cp(last, 0, 0), LONG)], 0).expect("마지막 쪽 칸 넣기");
    let snap = e.export_for_save().unwrap();
    let (out, report) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    assert_eq!(report.inner, 1);
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(_) | Err(VerifyFailure::PageCount { .. }) => {}
        Err(other) => panic!("검증: {other:?}"),
    }
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    for k in 0..last as usize {
        assert_eq!(cell_own(&xt, k), cell_own(&ot, k), "고치지 않은 칸 {k}");
    }
}

#[test]
fn keep_original_layout_policy() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), LONG)], 0).unwrap();
    let opt = PreserveOptions { layout: LayoutPolicy::KeepOriginal, ..Default::default() };
    let (_, out) = save_with(&mut e, &opt);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    for k in [0, 2, 3] {
        assert_eq!(cell_raw(&xt, k), cell_raw(&ot, k), "고치지 않은 칸 {k}의 문단은 바이트까지 O(줄 배치 포함)");
    }
}

#[test]
fn edit_then_undo_saves_original() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
    e.undo(10_000).unwrap().expect("되돌리기");
    let (_, out) = save(&mut e);
    assert_eq!(section0(&out), section0(&o), "구역 0 = O");
    assert_eq!(out, o, "파일 = O");
}

#[test]
fn locked_cell_change_is_refused() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.force_skip_locks_for_test();
    e.apply(&[insert(cp(3, 0, 0), "가")], 0).expect("잠김 검사 건너뛰고 칸4 넣기");
    let snap = e.export_for_save().unwrap();
    let err = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap_err();
    assert_eq!(err, PreserveError::InnerConflict { section: 0, why: "자기 부분" });
}

#[test]
fn edited_lineseg_other_than_keep_is_unsupported() {
    let o = inner_hwp_fixture();
    let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가")], 0).unwrap();
    let snap = e.export_for_save().unwrap();
    let opt = PreserveOptions { edited_lineseg: bitgeul_core::preserve::EditedLineSeg::Strip, ..Default::default() };
    assert_eq!(merge(&snap.base, &snap.r1, &snap.journal, &opt).unwrap_err(), PreserveError::Unsupported);
}

/// `caption_table_fixture(false)`의 표 단위(구역 0 단위 1) 모든 목록 머리(캡션 포함) 속성 비트 25를 켠다
/// (`inner_hwp_fixture`와 같은 손잡이: rhwp는 다시 쓸 때 버린다).
fn caption_inner_fixture() -> Vec<u8> {
    let o = caption_table_fixture(false);
    let mut sec = section0(&o);
    let recs = parse_recs(&sec).unwrap();
    let u = units(&recs)[1];
    for r in recs.iter().filter(|r| r.start >= u.start && r.end <= u.end && r.tag == TAG_LIST_HEADER) {
        let a = r.body + 2..r.body + 6;
        let v = u32::from_le_bytes(sec[a.clone()].try_into().unwrap()) | (1 << 25);
        sec[a].copy_from_slice(&v.to_le_bytes());
    }
    with_section0(&o, &sec)
}

#[test]
fn caption_cells_edit_saves() {
    let o = caption_inner_fixture();
    let mut e = on(&o);
    let base = e.ensure_base_for_test().expect("기준");
    assert!(matches!(base.unit_lock(0, 1), UnitLock::Inner(_)), "캡션 표 단위가 Inner");
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).expect("칸2 넣기");
    let (_, out) = save(&mut e);
    let (ot, xt) = (unit(&o, 1), unit(&out, 1));
    let cap = |u: &U| -> Vec<u8> {
        let l = outer(u).children().find(|l| l.caption).expect("캡션 목록");
        u.b[l.span()].to_vec()
    };
    assert_eq!(cap(&xt), cap(&ot), "캡션 목록 = O");
    assert_eq!(list_headers(&xt), list_headers(&ot));
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot));
    let text = reopen_text(&out);
    assert!(text.contains(&"칸2가나".to_string()), "{text:?}");
}

// ---- ③ hwp 확장 컨트롤 덧붙은 값(T10) ----
//
// `ext_payload_fixture`: `inner_hwp_fixture`에서 칸 0 문단 1(안쪽 표를 품음)의 표 컨트롤 글자(코드 11) 예약 단위가
// 0이 아니다(rhwp는 0으로 다시 쓴다). 그 칸 문단은 덧붙은 값만 O ≠ R0'다.

const EXT: CaptureOptions = CaptureOptions { inner: true, top_text: false, ext_payload: true };

/// 칸 0 문단 1(안쪽 표를 품은 칸 문단).
const EXT_AT: [CellStep; 1] = [CellStep { control: 0, cell: 0, para: 1 }];

fn on_ext(o: &[u8]) -> DocEngine {
    let mut e = DocEngine::open(o).expect("열기");
    e.set_capture_options_for_test(EXT);
    e
}

/// 칸 0 문단 1 마디.
fn ext_para(u: &U) -> &Node {
    outer(u).children().next().and_then(|l| l.children().nth(1)).expect("칸 0 문단 1")
}

/// 문단 마디의 PARA_TEXT 레코드 (단위 안 몸 범위).
fn para_text_body(u: &U, p: &Node) -> std::ops::Range<usize> {
    p.own()
        .find_map(|r| {
            let x = *parse_recs(&u.b[r.clone()]).ok()?.first()?;
            (x.tag == TAG_PARA_TEXT).then(|| r.start + x.body..r.start + x.end)
        })
        .expect("PARA_TEXT")
}

/// 문단의 덧붙은 값들 (코드, 바이트).
fn payloads(u: &U, p: &Node) -> Vec<(u16, Vec<u8>)> {
    let body = &u.b[para_text_body(u, p)];
    ext_payloads(body).expect("덧붙은 값").into_iter().map(|(c, r)| (c, body[r].to_vec())).collect()
}

/// 문단 PARA_TEXT 몸에서 덧붙은 값을 0으로 가린 것.
fn text_without_payloads(u: &U, p: &Node) -> Vec<u8> {
    let mut body = u.b[para_text_body(u, p)].to_vec();
    for (_, r) in ext_payloads(&body).expect("덧붙은 값") {
        body[r].fill(0);
    }
    body
}

#[test]
fn ext_payloads_parses_and_rejects_cut() {
    let units_of = |v: &[u16]| -> Vec<u8> { v.iter().flat_map(|u| u.to_le_bytes()).collect() };
    let mut v = vec![0xAC00u16];
    v.extend([4, 1, 2, 3, 4, 5, 6, 4]);
    v.extend([9, 7, 7, 7, 7, 7, 7, 9]);
    v.extend([0x41, 13]);
    let body = units_of(&v);
    assert_eq!(ext_payloads(&body), Some(vec![(4, 4..16), (9, 20..32)]));
    assert_eq!(ext_payloads(&units_of(&[0x41, 10, 13, 24, 0])), Some(vec![]), "한 단위 컨트롤·보통 글자");
    assert_eq!(ext_payloads(&body[..30]), None, "8단위가 잘림");
    assert_eq!(ext_payloads(&body[..body.len() - 1]), None, "홀수 길이");
}

#[test]
fn ext_payload_paragraph_opens_only_with_option() {
    // 손잡이가 없으면 그 칸 문단은 ①만으로 열린다(잠김의 까닭은 덧붙은 값뿐).
    let mut plain = on(&inner_hwp_fixture());
    assert!(!plain.ensure_base_for_test().unwrap().lock_at(0, 1, &EXT_AT, Need::Text));

    let o = ext_payload_fixture();
    let base = on(&o).ensure_base_for_test().expect("기준");
    assert!(base.lock_at(0, 1, &EXT_AT, Need::Text), "inner만이면 잠김");
    assert!(!base.lock_at(0, 1, &[step(1, 0)], Need::Text), "다른 칸은 열림");
    let base = on_ext(&o).ensure_base_for_test().expect("기준");
    assert!(!base.lock_at(0, 1, &EXT_AT, Need::Text), "ext_payload면 글이 열림");
    assert!(base.lock_at(0, 1, &EXT_AT, Need::Whole), "통째는 덧붙은 값을 가리지 않는다");
    assert!(base.lock_at(0, 1, &[step(3, 0)], Need::Text), "칸4는 그대로 잠김");
}

#[test]
fn ext_payload_is_reinjected_on_save() {
    let o = ext_payload_fixture();
    let mut e = on_ext(&o);
    e.apply(&[insert(cp(0, 1, 0), "가")], 0).expect("덧붙은 값 문단에 넣기");
    let (snap, out) = save(&mut e);
    let (ot, rt, xt) = (unit(&o, 1), tree_of(unit_of(&snap.r1, 1)), unit(&out, 1));
    let (op, rp, xp) = (ext_para(&ot), ext_para(&rt), ext_para(&xt));
    let want = payloads(&ot, op);
    assert!(want.iter().any(|(c, v)| *c == 11 && v.iter().any(|b| *b != 0)), "O 덧붙은 값은 0이 아님");
    assert_ne!(payloads(&rt, rp), want, "R1 덧붙은 값은 rhwp가 0으로 쓴 것");
    assert_eq!(payloads(&xt, xp), want, "병합본 덧붙은 값 = O");
    assert_eq!(text_without_payloads(&xt, xp), text_without_payloads(&rt, rp), "병합본 글 = R1");
    assert_ne!(text_without_payloads(&xt, xp), text_without_payloads(&ot, op));
    // 글을 넣은 칸 문단의 줄 배치가 바뀌어 바깥 표 머리는 높이 규칙대로(`assert_table_header`).
    assert_table_header([&ot, &r0_unit(&snap, 1), &rt, &xt], outer, "바깥");
    assert_eq!(own_bytes(&xt, inner_table(&xt)), own_bytes(&ot, inner_table(&ot)), "안쪽 표 머리 O");
    for k in 1..4 {
        assert_eq!(cell_own(&xt, k), cell_own(&ot, k), "칸 {k} = O");
    }
    assert_eq!(merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap().1.inner, 1);
}

#[test]
fn ext_payload_outside_o_is_caught() {
    // 병합본의 그 문단 덧붙은 값을 R1 것(0)으로 되돌리면 단위 검사가 `Outside`로 막는다.
    let o = ext_payload_fixture();
    let mut e = on_ext(&o);
    e.apply(&[insert(cp(0, 1, 0), "가")], 0).expect("넣기");
    let (snap, out) = save(&mut e);
    let mut sec = section0(&out);
    let u = units(&parse_recs(&sec).unwrap())[1];
    let xt = tree_of(sec[u.start..u.end].to_vec());
    let body = para_text_body(&xt, ext_para(&xt));
    for (_, r) in ext_payloads(&xt.b[body.clone()]).unwrap() {
        let at = u.start + body.start;
        sec[at + r.start + 4..at + r.end].fill(0);
    }
    let bad = with_section0(&out, &sec);
    assert_eq!(
        verify_units(&snap.base, &bad, &snap.r1, &snap.journal),
        Err(VerifyFailure::Outside { section: 0, unit: 1 })
    );
}

#[test]
fn ext_payload_off_refuses_payload_paragraph() {
    // ③이 꺼져 있으면(잠김 검사를 건너뛰어도) 병합은 그 문단을 받지 않는다(M3a ① 그대로).
    let o = ext_payload_fixture();
    let mut e = on(&o);
    e.force_skip_locks_for_test();
    e.apply(&[insert(cp(0, 1, 0), "가")], 0).expect("잠김 검사 건너뛰고 넣기");
    let snap = e.export_for_save().unwrap();
    let err = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap_err();
    assert_eq!(err, PreserveError::InnerConflict { section: 0, why: "자기 부분" });
}

#[test]
fn ext_payload_whole_paragraph_ops_stay_locked() {
    let o = ext_payload_fixture();
    let mut e = on_ext(&o);
    let err = e.apply(&[split(cp(0, 1, 0))], 0).unwrap_err();
    assert_eq!(err.code, bitgeul_core::protocol::ErrorCode::PartLocked, "나누기는 통째가 필요");
}

#[test]
fn ext_payload_code_order_mismatch_is_refused() {
    // R1 그 문단의 표 컨트롤 글자 코드(11)를 손으로 12로 바꾼다(앞뒤 두 자리) → 코드 열이 O와 달라 거절.
    let o = ext_payload_fixture();
    let mut e = on_ext(&o);
    e.apply(&[insert(cp(0, 1, 0), "가")], 0).expect("넣기");
    let snap = e.export_for_save().unwrap();
    let mut sec = section0(&snap.r1);
    let u = units(&parse_recs(&sec).unwrap())[1];
    let rt = tree_of(sec[u.start..u.end].to_vec());
    let body = para_text_body(&rt, ext_para(&rt));
    let pl = ext_payloads(&rt.b[body.clone()]).unwrap();
    let (_, r) = pl.iter().find(|(c, _)| *c == 11).expect("코드 11");
    let at = u.start + body.start;
    sec[at + r.start - 2..at + r.start].copy_from_slice(&12u16.to_le_bytes());
    sec[at + r.end..at + r.end + 2].copy_from_slice(&12u16.to_le_bytes());
    let r1 = with_section0(&snap.r1, &sec);
    let err = merge(&snap.base, &r1, &snap.journal, &PreserveOptions::default()).unwrap_err();
    assert_eq!(err, PreserveError::InnerConflict { section: 0, why: "덧붙은 값" });
}

// ---- ③ 새 탭 ----

/// 필드 끝 표지의 예비 값(한/글이 쓴 것처럼 0이 아니다)과 받은 탭의 값(너비, 채움 종류 따위).
const MARK: [u8; 8] = [0, 0, 0, 0, 7, 1, 0, 0];
const TABBED: [u8; 12] = [0x10, 0x27, 0, 0, 3, 1, 0, 0, 0, 0, 0, 0];
/// 받은 오른쪽 탭(종류 2)의 값 둘(너비만 다르다)과, 글을 넣은 문단에서 rhwp가 그 너비를 지운 것.
const RIGHT: [u8; 12] = [0x10, 0x27, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0];
const WIDER: [u8; 12] = [0x20, 0x4e, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0];
const EMPTIED: [u8; 12] = [0, 0, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0];
const BLANK: [u8; 12] = [0; 12];

fn marked_fields() -> Vec<u8> {
    marked_with(&[TABBED])
}

/// 글이 "앞말뒷<탭>말끝말"이고 "뒷<탭>말"이 누름틀인 본문 문단 2와 표(문단 1) 칸 1. 끝 표지와 탭들(`tabs`)의 덧붙은 값은 한/글이 쓴 것 같다.
fn marked_with(tabs: &[[u8; 12]]) -> Vec<u8> {
    let mut e = DocEngine::open(&slot_fixture(false, SlotKind::ClickHere)).expect("열기");
    let text = "\t".repeat(tabs.len());
    e.apply(&[insert(body(3), &text), insert(cp(1, 0, 3), &text)], 0).expect("탭");
    let o = e.export_for_save().expect("내보내기").r1.to_vec();
    let mut sec = section0(&o);
    let mut n = [0; 2];
    for r in parse_recs(&sec).expect("레코드").iter().filter(|r| r.tag == TAG_PARA_TEXT) {
        for (c, at) in ext_payloads(&sec[r.body..r.end]).expect("덧붙은 값") {
            match c {
                4 => sec[r.body + at.start + 4..r.body + at.end].copy_from_slice(&MARK),
                9 => sec[r.body + at.start..r.body + at.end].copy_from_slice(&tabs[n[1] % tabs.len()]),
                _ => continue,
            }
            n[usize::from(c == 9)] += 1;
        }
    }
    assert_eq!(n, [2, 2 * tabs.len()], "시험 준비");
    with_section0(&o, &sec)
}

fn body(offset: u32) -> TextPos {
    TextPos { section: 0, para: 2, offset, cell: vec![] }
}

/// 구역 0의 덧붙은 값들: 탭 것과, 나머지 컨트롤 글자의 (코드, 값).
type Marks = (Vec<Vec<u8>>, Vec<(u16, Vec<u8>)>);

fn marks(file: &[u8]) -> Marks {
    let sec = section0(file);
    let recs = parse_recs(&sec).expect("레코드");
    let texts = recs.iter().filter(|r| r.tag == TAG_PARA_TEXT).map(|r| &sec[r.body..r.end]);
    let all = texts.flat_map(|b| ext_payloads(b).expect("덧붙은 값").into_iter().map(|(c, at)| (c, b[at].to_vec())));
    let (tabs, rest): (Vec<_>, Vec<_>) = all.partition(|m| m.0 == 9);
    (tabs.into_iter().map(|m| m.1).collect(), rest)
}

/// 필드의 끝 표지에 받은 값이 든 문단에 탭을 넣고(틀 앞, 안, 뒤) 저장한다. 탭 아닌 것과 받은 탭의 값은 받은 파일의 것 그대로고, 새 탭만
/// rhwp가 적은 빈 값이다. 되돌리면 받은 파일이다.
#[test]
fn a_new_tab_beside_a_field_end_saves() {
    let o = marked_fields();
    let had = marks(&o);
    assert_eq!(had.0, [TABBED; 2], "시험 준비");
    for (k, spots) in [(1, [0, 2, 3, 4, 7].map(body)), (0, [0, 2, 3, 4, 7].map(|n| cp(1, 0, n)))] {
        for at in spots {
            let mut e = DocEngine::open(&o).expect("열기");
            e.apply(&[insert(at.clone(), "가\t나")], 0).expect("넣기");
            let (snap, x) = save(&mut e);
            let (tabs, rest) = marks(&x);
            let mut want = vec![TABBED.to_vec(); 2];
            want.insert(k + usize::from(at.offset > 3), vec![0; 12]);
            assert_eq!((&tabs, &rest), (&want, &had.1), "{at:?}");
            // 단위 검사는 병합을 믿지 않는다: 끝 표지, 받은 탭, 새 탭 가운데 하나라도 값이 다르면 막는다.
            for (code, nth) in [(4, k), (9, 0), (9, 1), (9, 2)] {
                let mut sec = section0(&x);
                let recs = parse_recs(&sec).expect("레코드");
                let mut all = recs.iter().filter(|r| r.tag == TAG_PARA_TEXT).flat_map(|r| {
                    let v = ext_payloads(&sec[r.body..r.end]).expect("덧붙은 값");
                    v.into_iter().filter(|p| p.0 == code).map(|p| r.body + p.1.start + 8)
                });
                let i = all.nth(nth).expect("덧붙은 값");
                drop(all);
                sec[i] ^= 1;
                let got = verify_units(&snap.base, &with_section0(&x, &sec), &snap.r1, &snap.journal);
                assert!(matches!(got, Err(VerifyFailure::Outside { .. })), "{at:?} {code} {nth}: {got:?}");
            }
            e.undo(1_000).expect("되돌리기");
            assert!(save(&mut e).1 == o, "{at:?}: 되돌린 저장본");
        }
    }
}

/// 받은 탭을 지운 문단도 저장된다. 지운 자리에 새 탭을 넣으면 앞뒤 글로 짝이 정해지므로 받은 탭의 값이 남는다.
#[test]
fn a_received_tab_beside_a_field_end_goes() {
    let o = marked_fields();
    let had = marks(&o);
    for (from, to) in [(body(3), body(4)), (cp(1, 0, 3), cp(1, 0, 4))] {
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[delete(from.clone(), to)], 0).expect("지우기");
        assert_eq!(marks(&save(&mut e).1), (vec![TABBED.to_vec()], had.1.clone()), "{from:?}");
        e.apply(&[insert(from.clone(), "\t")], 1_000).expect("다시 넣기");
        assert!(marks(&save(&mut e).1) == had, "{from:?}");
    }
}

/// 명령을 하나씩 하고 저장본을 준다. 모두 되돌린 저장본은 받은 파일이어야 한다.
fn typed(o: &[u8], cmds: &[EditCmd]) -> (SaveSnapshot, Vec<u8>) {
    let mut e = DocEngine::open(o).expect("열기");
    for (i, c) in cmds.iter().enumerate() {
        e.apply(std::slice::from_ref(c), i as u64 * 10_000).expect("고침");
    }
    let saved = save(&mut e);
    for i in 0..cmds.len() {
        e.undo(100_000 + i as u64).expect("되돌리기");
    }
    assert!(save(&mut e).1 == o, "{cmds:?}: 되돌린 저장본");
    saved
}

/// rhwp는 글을 넣은 문단에서 오른쪽 탭의 너비를 지운다(다음에 탭 자리로 다시 잰다). 그 탭의 앞과 뒤를 하나씩 고치거나 바로 곁에 새 탭을
/// 넣어 앞뒤 글로 짝을 정할 수 없어도 저장된다. 너비는 다시 재도록 빈 채로 두고, 채움과 종류는 받은 것이다.
#[test]
fn a_received_right_tab_is_kept_when_its_paragraph_is_typed_in() {
    let o = marked_with(&[RIGHT]);
    let had = marks(&o);
    let cell = |n| cp(1, 0, n);
    for (k, at) in [(1, &body as &dyn Fn(u32) -> TextPos), (0, &cell)] {
        for (cmds, want) in [
            (vec![insert(at(7), "나"), insert(at(0), "가")], vec![EMPTIED]),
            (vec![insert(at(3), "가")], vec![EMPTIED]),
            (vec![insert(at(3), "\t")], vec![BLANK, EMPTIED]),
            (vec![insert(at(4), "\t")], vec![EMPTIED, BLANK]),
            (vec![insert(at(7), "나"), insert(at(4), "\t"), insert(at(0), "가")], vec![EMPTIED, BLANK]),
        ] {
            let (snap, x) = typed(&o, &cmds);
            let mut all = vec![vec![RIGHT.to_vec()]; 2];
            all[k] = want.iter().map(|v| v.to_vec()).collect();
            assert_eq!(marks(&x), (all.concat(), had.1.clone()), "{cmds:?}");
            // 단위 검사도 따로 본다: 너비가 받은 것도 빈 것도 아니거나, 채움이나 종류가 다르면 막는다.
            let nth = k + want.iter().position(|v| *v == EMPTIED).expect("받은 탭");
            for byte in [0, 4, 5] {
                let got = verify_units(&snap.base, &with_tab(&x, nth, byte), &snap.r1, &snap.journal);
                assert!(matches!(got, Err(VerifyFailure::Outside { .. })), "{cmds:?} {byte}: {got:?}");
            }
        }
    }
}

/// 오른쪽 탭의 문단에 글을 넣고 그은 취소선과 형광펜을 한 번에 되돌리면 탭의 너비까지 받은 값이다.
#[test]
fn a_right_tab_comes_back_with_the_looks() {
    let o = marked_with(&[RIGHT]);
    for at in [&body as &dyn Fn(u32) -> TextPos, &|n| cp(1, 0, n)] {
        let paint = |a, b, props| EditCmd::FormatChars { start: at(a), end: at(b), props };
        let strike = || CharProps { strike: Some(true), ..CharProps::default() };
        let shade = || CharProps { shade: Some("#ffff00".into()), ..CharProps::default() };
        let mut e = DocEngine::open(&o).expect("열기");
        // 넣기와 모양이 섞인 묶음, 모양만의 묶음.
        e.apply(&[insert(at(3), "가나"), paint(3, 5, strike()), paint(0, 9, shade())], 0).expect("넣기와 모양");
        e.apply(&[paint(0, 2, strike()), paint(6, 9, strike())], 10_000).expect("모양");
        let edited = save(&mut e).1;
        for _ in 0..2 {
            e.undo(20_000).expect("되돌리기").expect("되돌릴 것");
        }
        assert!(save(&mut e).1 == o, "되돌린 저장본");
        for _ in 0..2 {
            e.redo(20_000).expect("다시 하기").expect("다시 할 것");
        }
        assert!(save(&mut e).1 == edited, "다시 한 저장본");
    }
}

/// 오른쪽 탭 앞의 글을 늘려 저장하고 다시 열어도, 탭 뒤 글은 고치던 화면의 자리에 있다. 옛 너비를 심으면 130픽셀 밀린다. 저장본의 줄은
/// 받은 줄로 읽혀(줄 배치 표지가 없다) rhwp가 가장 좁은 탭을 3픽셀 다르게 재는 것은 필드가 없는 문단도 같다.
#[test]
fn the_text_after_a_right_tab_stays_where_it_was_typed() {
    let mut e = DocEngine::open(&marked_with(&[RIGHT])).expect("열기");
    e.apply(&[insert(body(3), "가나다라마"), insert(cp(1, 0, 3), "가나다라마")], 0).expect("넣기");
    let mut again = DocEngine::open(&save(&mut e).1).expect("다시 열기");
    for at in [body(9), cp(1, 0, 9)] {
        let x = |e: &mut DocEngine| e.caret_rect(&at).expect("커서").expect("자리").x;
        let (now, then) = (x(&mut e), x(&mut again));
        assert!((now - then).abs() < 5.0, "{at:?}: {now} → {then}");
    }
}

/// 구역 0의 `nth`번 탭 값에서 `byte`번 바이트를 바꾼 파일.
fn with_tab(file: &[u8], nth: usize, byte: usize) -> Vec<u8> {
    let mut sec = section0(file);
    let recs = parse_recs(&sec).expect("레코드");
    let mut tabs = recs.iter().filter(|r| r.tag == TAG_PARA_TEXT).flat_map(|r| {
        let v = ext_payloads(&sec[r.body..r.end]).expect("덧붙은 값");
        v.into_iter().filter(|p| p.0 == 9).map(|p| r.body + p.1.start)
    });
    let at = tabs.nth(nth).expect("탭") + byte;
    drop(tabs);
    sec[at] ^= 1;
    with_section0(file, &sec)
}

/// 나란한 받은 오른쪽 탭 둘 가운데 하나를, 글을 넣어 너비가 지워진 뒤에 지워도 저장된다. 글을 넣지 않은 본문에서 지우면 남은 탭의 너비도 남는다.
#[test]
fn one_of_two_received_right_tabs_goes() {
    let o = marked_with(&[RIGHT, WIDER]);
    let had = marks(&o);
    let both = [RIGHT.to_vec(), WIDER.to_vec()];
    for from in [3, 4] {
        let gone = [insert(body(8), "나"), delete(body(from), body(from + 1))];
        assert_eq!(marks(&typed(&o, &gone).1), ([&both[..], &[EMPTIED.to_vec()]].concat(), had.1.clone()), "본문 {from}");
        let gone = [insert(cp(1, 0, 8), "나"), delete(cp(1, 0, from), cp(1, 0, from + 1))];
        assert_eq!(marks(&typed(&o, &gone).1), ([&[EMPTIED.to_vec()], &both[..]].concat(), had.1.clone()), "칸 {from}");
        let left = both[usize::from(from == 3)].clone();
        let gone = [delete(body(from), body(from + 1))];
        assert_eq!(marks(&typed(&o, &gone).1), ([&both[..], &[left]].concat(), had.1.clone()), "지우기만 {from}");
    }
}

/// 너비가 빈 오른쪽 탭이라도 채움이나 종류가 받은 탭의 것이 아니면, 어느 탭인지 모를 때 거절한다.
#[test]
fn an_emptied_right_tab_must_be_a_received_one() {
    let o = marked_with(&[RIGHT]);
    let mut e = DocEngine::open(&o).expect("열기");
    e.apply(&[insert(cp(1, 0, 7), "나"), insert(cp(1, 0, 0), "가")], 0).expect("넣기");
    let snap = e.export_for_save().expect("내보내기");
    let go = |r1: &[u8]| merge(&snap.base, r1, &snap.journal, &PreserveOptions::default()).map(drop);
    assert_eq!(go(&snap.r1), Ok(()));
    for byte in [0, 4, 5] {
        assert_eq!(go(&with_tab(&snap.r1, 0, byte)), Err(PreserveError::InnerConflict { section: 0, why: "덧붙은 값" }), "{byte}");
    }
}

/// 탭만 늘거나 줄 수 있다: R1의 그 문단에서 새 탭을 다른 컨트롤 글자로 바꾸면(하나 늘어남), 끝 표지를 탭으로 바꾸면(하나 줄어듦) 거절한다.
#[test]
fn only_tabs_may_come_or_go_beside_a_field_end() {
    let o = marked_fields();
    for (was, now) in [(9, 4), (4, 9)] {
        let mut e = DocEngine::open(&o).expect("열기");
        e.apply(&[insert(cp(1, 0, 7), "\t")], 0).expect("넣기");
        let snap = e.export_for_save().expect("내보내기");
        let mut sec = section0(&snap.r1);
        let recs = parse_recs(&sec).expect("레코드");
        let (r, v) = recs
            .iter()
            .filter(|r| r.tag == TAG_PARA_TEXT)
            .map(|r| (*r, ext_payloads(&sec[r.body..r.end]).expect("덧붙은 값")))
            .find(|(_, v)| v.iter().filter(|p| p.0 == 9).count() == 2)
            .expect("새 탭이 든 칸 문단");
        let at = &v.iter().rfind(|p| p.0 == was).expect("바꿀 글자").1;
        for i in [at.start - 2, at.end] {
            sec[r.body + i..r.body + i + 2].copy_from_slice(&u16::to_le_bytes(now));
        }
        let got = merge(&snap.base, &with_section0(&snap.r1, &sec), &snap.journal, &PreserveOptions::default());
        assert_eq!(got.unwrap_err(), PreserveError::InnerConflict { section: 0, why: "덧붙은 값" }, "{was} → {now}");
    }
}
