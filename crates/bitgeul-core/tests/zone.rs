//! 두 번째 바퀴 N5: 머리말·꼬리말·각주·미주의 글 자리에서 아직 열지 않은 명령은 모두 거절한다.
//! `cargo test -p bitgeul-core --all-features --test zone`
//!
//! 모든 편집 명령을 새 자리마다 하나씩 보내 거절되는지, 문서가 그대로인지 본다(머리말·꼬리말에서 연 글 명령은
//! `tests/zone_edit.rs`, 글자·문단 모양은 `tests/zone_format.rs`, 쪽 번호·지우기·홀짝은 `tests/zone_make.rs`, 각주의 글 명령은
//! `tests/zone_note.rs`, 모양은 `tests/note_format.rs`, 머리말 안 표의 칸은 `tests/zone_cell.rs`,
//! 미주의 글 명령과 들어갈 수 없는 미주는 `tests/zone_endnote.rs`). 본문과 표 칸 커서의 json은 전과 같다.
#![cfg(feature = "testkit")]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::{Brush, Cells, DocEngine, Rich};
use bitgeul_core::preserve::{note_walk, text_walk};
use bitgeul_core::protocol::{
    BlockKind, BorderKind, BoxEdge, CellAlign, CellPad, CellAt, CellRange, CellStep, CaptionSet, CharProps, DocStatus, EditCmd, EqualAxis, ErrorCode, MarginKind, Motion, ParaProps, PicRef, Placement, TableRef,
    TextPos, ZoneField,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{
    edit_fixture, edit_fixture_hwpx, md_sample, odt_sample, png_bytes, zone_fixture, EditFixture, ZoneSpot,
};

const NEW: [ZoneSpot; 6] = [
    ZoneSpot::Header,
    ZoneSpot::Footer,
    ZoneSpot::Footnote,
    ZoneSpot::Endnote,
    ZoneSpot::TableInHeader,
    ZoneSpot::NoteInCell,
];

/// `spot`에서 여는 명령의 `number`. 머리말·꼬리말은 쪽 번호 필드·지우기·홀짝도 연다.
fn opened(spot: ZoneSpot, n: usize) -> bool {
    // 링크와 책갈피는 미주만 빼고 어디서나 단다(`zone_link.rs`).
    if (49..=51).contains(&n) {
        return spot != ZoneSpot::Endnote;
    }
    match spot {
        ZoneSpot::Header | ZoneSpot::Footer => n <= 4 || (8..=9).contains(&n) || (23..=25).contains(&n) || (35..=36).contains(&n),
        // 각주는 글과 모양(N6 ③), 통째로 지우기(N6 ②). 표 칸의 각주(15절)도 같다.
        ZoneSpot::Footnote | ZoneSpot::NoteInCell => n <= 4 || (8..=9).contains(&n) || n == 28 || (35..=36).contains(&n),
        // 머리말 안 표의 칸은 글과 모양, 쪽 번호 필드(14절). 표 구조와 머리말을 통째로 가리키는 명령은 닫혀 있다.
        ZoneSpot::TableInHeader => n <= 4 || (8..=9).contains(&n) || n == 23 || (35..=36).contains(&n),
        // 미주는 글(18절)과 통째로 지우기(19절).
        ZoneSpot::Endnote => n <= 4 || n == 38,
        _ => false,
    }
}

fn open(hwpx: bool) -> DocEngine {
    DocEngine::open(&zone_fixture(hwpx)).expect("열기")
}

/// `at` 자리로 보내는 모든 명령. 자리를 받지 않는 명령(쪽 번호·용지·만들기·첫 쪽 감추기)만 없다. `pic`은 올려 둔 그림 이름.
fn commands(at: &TextPos, pic: &str, brush: &Brush, rich: &Rich, cells: &Cells) -> Vec<EditCmd> {
    let (at, end) = (at.clone(), TextPos { offset: at.offset + 1, ..at.clone() });
    // 그 자리의 문단에 든 표·그림을 가리키는 꼴(칸 길이 새 자리를 지난다).
    let target = PicRef { section: at.section, para: at.para, cell: at.cell.clone(), control: 0 };
    let range = CellRange { top: 0, left: 0, bottom: 0, right: 0 };
    let bold = CharProps { bold: Some(true), ..CharProps::default() };
    let para = ParaProps { indent: Some(100), ..ParaProps::default() };
    let t = || target.clone();
    let caption = CaptionSet { text: Some("글".into()), side: None };
    vec![
        EditCmd::InsertText { at: at.clone(), text: "가".into() },
        EditCmd::DeleteRange { from: at.clone(), to: end.clone() },
        EditCmd::SplitParagraph { at: at.clone() },
        EditCmd::JoinWithPrevious { at: at.clone() },
        EditCmd::ReplaceRange { start: at.clone(), end: end.clone(), text: "나".into(), expect: "머".into() },
        EditCmd::InsertPicture { at: at.clone(), name: pic.into(), width: None, height: None, placement: Placement::Inline },
        EditCmd::SetPicture { target: t(), width: None, height: None, natural: true, dx: 0, dy: 0, placement: None },
        EditCmd::DeletePicture { target: t() },
        EditCmd::FormatChars { start: at.clone(), end: end.clone(), props: bold },
        EditCmd::FormatParas { start: at.clone(), end: end.clone(), props: para },
        EditCmd::ApplyStyle { start: at.clone(), end: end.clone(), style: 0 },
        EditCmd::TableInsertRow { table: t(), row: 0, below: true },
        EditCmd::TableInsertCol { table: t(), col: 0, right: true },
        EditCmd::TableDeleteRows { table: t(), top: 0, bottom: 0 },
        EditCmd::TableDeleteCols { table: t(), left: 0, right: 0 },
        EditCmd::TableMerge { table: t(), range },
        EditCmd::TableSplit { table: t(), at: CellAt { row: 0, col: 0 }, into: Some([2, 1]) },
        EditCmd::TableMoveLine { table: t(), line: 1, delta: 100 },
        EditCmd::TableFill { table: t(), range, color: None },
        EditCmd::TableBorder { table: t(), range, kind: BorderKind::All, line: None },
        EditCmd::TableCreate { at: at.clone(), rows: 1, cols: 1 },
        EditCmd::TableDelete { table: t() },
        EditCmd::PageBreak { at: at.clone(), on: true },
        EditCmd::MakeToc { at: at.clone(), depth: None, refresh: false },
        EditCmd::InsertZoneField { at: at.clone(), kind: ZoneField::Page },
        EditCmd::DropZone { at: at.clone() },
        EditCmd::SplitOddEven { at: at.clone(), on: true },
        EditCmd::SetBlockKind { start: at.clone(), end: at.clone(), block: BlockKind::Bullet },
        EditCmd::MakeNote { at: at.clone(), after: None },
        EditCmd::DropNote { at: at.clone(), control: None },
        EditCmd::MakeEndnote { at: at.clone(), after: None },
        EditCmd::DropEndnote { at: at.clone(), control: None },
        EditCmd::InsertTextAfter { at: at.clone(), control: 0, text: "가".into() },
        EditCmd::TableAlign { table: t(), range, align: CellAlign::Top },
        EditCmd::TablePad { table: t(), range, pad: CellPad { left: Some(1), ..CellPad::default() } },
        EditCmd::TableTitle { table: t(), rows: 1 },
        EditCmd::TableRowHeight { table: t(), top: 0, bottom: 0, height: 3000 },
        EditCmd::TableEqualize { table: t(), range: CellRange { bottom: 1, ..range }, axis: EqualAxis::Height },
        EditCmd::PasteFormat { start: at.clone(), end: TextPos { offset: at.offset + 1, ..at.clone() }, brush: Some(brush.clone()) },
        EditCmd::PasteRich { at: at.clone(), after: None, clip: 1, rich: Some(rich.clone()) },
        EditCmd::AddMemo { end: TextPos { offset: at.offset + 1, ..at.clone() }, start: at.clone(), text: "글".into(), author: String::new(), time: None },
        EditCmd::SetMemo { at: at.clone(), number: 1, text: "글".into() },
        EditCmd::InsertBox { at: at.clone(), width: 6000, height: 6000, placement: Placement::Inline },
        EditCmd::TablePaste { table: t(), range, clip: 1, cells: Some(cells.clone()) },
        EditCmd::TablePasteNew { at: at.clone(), clip: 1, cells: Some(cells.clone()) },
        EditCmd::TableSet { table: t(), width: Some(9000), height: None, dx: 0, dy: 0, placement: None },
        EditCmd::TableMove { table: t(), para: 0, after: false },
        EditCmd::SetBox { target: t(), edge: Some(BoxEdge { line: None }), fill: None },
        EditCmd::ShapePicture { target: t(), crop: None, angle: Some(90), flip: None },
        EditCmd::PictureCaption { target: t(), caption: Some(caption.clone()) },
        EditCmd::TableCaption { table: t(), caption: Some(caption) },
        EditCmd::SetLink { start: at.clone(), end, address: Some("https://example.com".into()) },
        EditCmd::AddBookmark { at: at.clone(), name: "자리".into() },
        EditCmd::DropBookmark { at: at.clone(), name: "자리".into() },
        EditCmd::DropMemo { at, number: 1 },
    ]
}

/// 명령의 번호. 새 명령이 생기면 컴파일되지 않아 `commands`에도 더하게 된다.
fn number(cmd: &EditCmd) -> usize {
    match cmd {
        EditCmd::InsertText { .. } => 0,
        EditCmd::DeleteRange { .. } => 1,
        EditCmd::SplitParagraph { .. } => 2,
        EditCmd::JoinWithPrevious { .. } => 3,
        EditCmd::ReplaceRange { .. } => 4,
        EditCmd::InsertPicture { .. } => 5,
        EditCmd::SetPicture { .. } => 6,
        EditCmd::DeletePicture { .. } => 7,
        EditCmd::FormatChars { .. } => 8,
        EditCmd::FormatParas { .. } => 9,
        EditCmd::ApplyStyle { .. } => 10,
        EditCmd::TableInsertRow { .. } => 11,
        EditCmd::TableInsertCol { .. } => 12,
        EditCmd::TableDeleteRows { .. } => 13,
        EditCmd::TableDeleteCols { .. } => 14,
        EditCmd::TableMerge { .. } => 15,
        EditCmd::TableSplit { .. } => 16,
        EditCmd::TableMoveLine { .. } => 17,
        EditCmd::TableFill { .. } => 18,
        EditCmd::TableBorder { .. } => 19,
        EditCmd::TableCreate { .. } => 20,
        EditCmd::TableDelete { .. } => 21,
        EditCmd::PageBreak { .. } => 22,
        EditCmd::InsertZoneField { .. } => 23,
        EditCmd::DropZone { .. } => 24,
        EditCmd::SplitOddEven { .. } => 25,
        EditCmd::SetBlockKind { .. } => 26,
        EditCmd::MakeNote { .. } => 27,
        EditCmd::DropNote { .. } => 28,
        EditCmd::InsertTextAfter { .. } => 29,
        EditCmd::TableAlign { .. } => 30,
        EditCmd::TablePad { .. } => 31,
        EditCmd::TableTitle { .. } => 32,
        EditCmd::TableRowHeight { .. } => 33,
        EditCmd::TableEqualize { .. } => 34,
        EditCmd::PasteFormat { .. } => 35,
        EditCmd::PasteRich { .. } => 36,
        EditCmd::MakeEndnote { .. } => 37,
        EditCmd::DropEndnote { .. } => 38,
        EditCmd::AddMemo { .. } => 39,
        EditCmd::SetMemo { .. } => 40,
        EditCmd::DropMemo { .. } => 41,
        EditCmd::InsertBox { .. } => 42,
        EditCmd::TablePaste { .. } => 43,
        EditCmd::TablePasteNew { .. } => 44,
        EditCmd::TableSet { .. } => 45,
        EditCmd::TableMove { .. } => 46,
        EditCmd::SetBox { .. } => 47,
        EditCmd::ShapePicture { .. } => 48,
        EditCmd::SetLink { .. } => 49,
        EditCmd::AddBookmark { .. } => 50,
        EditCmd::DropBookmark { .. } => 51,
        EditCmd::PictureCaption { .. } => 52,
        EditCmd::TableCaption { .. } => 53,
        EditCmd::MakeToc { .. } => 54,
        // 자리를 받지 않는다(구역이나 쪽 번호뿐).
        EditCmd::SetPageNumber { .. } | EditCmd::SetPage { .. } | EditCmd::MakeZone { .. } | EditCmd::HideOnFirst { .. } => usize::MAX,
    }
}

/// 본문·칸 글과 머리말·각주의 글.
fn all_text(e: &DocEngine) -> (Vec<String>, Vec<String>) {
    (text_walk(e.core_for_test()), note_walk(e.core_for_test()))
}

/// 되돌릴 것이 없다(거절된 명령은 기록에 남지 않는다).
fn no_undo(e: &mut DocEngine) -> bool {
    e.undo(0).expect("되돌리기").is_none()
}

#[test]
fn every_command_is_refused_in_every_new_place() {
    for hwpx in [false, true] {
        let mut e = open(hwpx);
        let pic = e.put_picture(png_bytes(4, 4)).expect("그림 올리기").name;
        let body = ZoneSpot::Body.find(e.core_for_test());
        let brush = e.copy_format(&body, &body).expect("서식 뜨기");
        let (rich, ..) = e.copy_rich(&body, &TextPos { offset: body.offset + 1, ..body.clone() }).expect("뜨기").expect("뜬 것");
        let table = TableRef { section: 0, para: 1, cell: Vec::new(), control: 0 };
        let one = CellRange { top: 0, left: 0, bottom: 0, right: 0 };
        let (cells, _) = DocEngine::open(&edit_fixture(EditFixture::Table)).expect("열기").copy_cells(&table, &one).expect("뜨기").expect("뜬 칸");
        let (text, bytes) = (all_text(&e), e.export_for_save().expect("내보내기").r1);
        for spot in NEW {
            let at = spot.find(e.core_for_test());
            let cmds = commands(&at, &pic, &brush, &rich, &cells);
            assert_eq!(cmds.iter().map(number).collect::<BTreeSet<_>>(), (0..=54).collect(), "빠진 명령");
            for cmd in cmds {
                if opened(spot, number(&cmd)) {
                    continue;
                }
                let what = format!("{spot:?} hwpx={hwpx} {cmd:?}");
                // 쪽 나누기와 마크다운 문단 종류만 문서를 보기 전의 "칸 안" 검사가 먼저 막는다.
                let want = match cmd {
                    EditCmd::PageBreak { .. } | EditCmd::MakeToc { .. } => ErrorCode::NotEditable,
                    EditCmd::SetBlockKind { .. } => ErrorCode::BadPosition,
                    // 칸 안의 표는 어디서나 문단 사이로 옮기지 않는다.
                    EditCmd::TableMove { .. } | EditCmd::TableCaption { .. } => ErrorCode::BadArgs,
                    _ => ErrorCode::ZoneUnsupported,
                };
                assert_eq!(e.apply(std::slice::from_ref(&cmd), 0).expect_err(&what).code, want, "{what}");
                assert_eq!((e.revision(), no_undo(&mut e)), (0, true), "{what}");
                assert_eq!(all_text(&e), text, "{what}");
            }
        }
        assert_eq!(e.export_for_save().expect("내보내기").r1, bytes, "hwpx={hwpx}: 내보낸 바이트");

        // 묶음의 둘째 명령이면 앞 명령도 되돌린다.
        for spot in NEW {
            let at = spot.find(e.core_for_test());
            let end = TextPos { offset: 1, ..at.clone() };
            let two = [
                EditCmd::InsertText { at: body.clone(), text: "앞".into() },
                EditCmd::ApplyStyle { start: at, end, style: 0 },
            ];
            assert_eq!(e.apply(&two, 0).expect_err("막음").code, ErrorCode::ZoneUnsupported, "{spot:?} hwpx={hwpx}");
            assert_eq!((all_text(&e), no_undo(&mut e)), (text.clone(), true), "{spot:?} hwpx={hwpx}");
        }
    }
}

/// 머리말·꼬리말(그 안 표의 칸까지)과 각주, 미주는 커서·선택·이동·글·모양 물음을 받는다(자세한 것은 `zone_caret.rs`·`zone_format.rs`·
/// `zone_cell.rs`, 각주는 `zone_note.rs`·`note_format.rs`, 표 칸의 각주는 `cell_note.rs`, 미주는 `zone_endnote.rs`).
#[test]
fn asking_about_a_new_place_is_answered() {
    let mut e = open(false);
    let body = ZoneSpot::Body.find(e.core_for_test());
    for spot in NEW {
        let at = spot.find(e.core_for_test());
        let end = TextPos { offset: 1, ..at.clone() };
        let codes = [
            e.caret_rect(&at).map(drop),
            e.select(&at, &end).map(drop),
            e.move_caret(&at, Motion::Right, None).map(drop),
            e.text(&at, &end).map(drop),
            e.format_state(&at, &end).map(drop),
        ]
        .map(|r| r.err().map(|e| e.code));
        assert_eq!(codes, [None; 5], "{spot:?}");
        // 본문에서 시작한 선택은 본문 안에서 멈춘다.
        assert!(e.select(&body, &at).expect("선택").focus.cell.is_empty(), "{spot:?}");
    }
}

/// 본문과 표 칸의 커서에는 `zone`이 없다(지금 json과 바이트까지 같다).
#[test]
fn body_and_cell_carets_look_as_before() {
    // `zone_fixture`의 머리말에는 본문 첫 줄을 덮는 표가 있어 누르기를 볼 수 없다.
    for (hwpx, bytes) in [(false, edit_fixture(EditFixture::Table)), (true, edit_fixture_hwpx(EditFixture::Table))] {
        let mut e = DocEngine::open(&bytes).expect("열기");
        for spot in [ZoneSpot::Body, ZoneSpot::Cell] {
            let at = spot.find(e.core_for_test());
            let r = e.apply(&[EditCmd::InsertText { at, text: "가".into() }], 0).expect("넣기");
            let rect = r.caret.rect.expect("커서 네모");
            let want = format!(
                r#"{{"pos":{},"rect":{}}}"#,
                serde_json::to_string(&r.caret.pos).unwrap(),
                serde_json::to_string(&rect).unwrap()
            );
            assert_eq!(serde_json::to_string(&r.caret).unwrap(), want, "{spot:?} hwpx={hwpx}");
            let hit = e.hit(rect.page, rect.x, rect.y + rect.height / 2.0).expect("누르기").expect("글 자리");
            assert_eq!((&hit.pos, hit.zone), (&r.caret.pos, None), "{spot:?} hwpx={hwpx}");
        }
    }
}

/// 위 여백은 본문 위에서 끝난다.
#[test]
fn header_bottom_is_above_the_body() {
    for hwpx in [false, true] {
        let mut e = open(hwpx);
        let b = e.pages()[0];
        let body = ZoneSpot::Body.find(e.core_for_test());
        let first = e.caret_rect(&body).expect("커서").expect("네모");
        assert!(b.header_bottom > 0.0 && b.header_bottom <= first.y + 0.5, "hwpx={hwpx}: {b:?} {first:?}");
        assert!(b.header_bottom < b.footer_top, "hwpx={hwpx}: {b:?}");
    }
}

/// 마크다운·ODT에는 이 자리가 없다. 같은 꼴의 자리를 보내면 전처럼 잠김이다.
#[test]
fn md_and_odt_answer_locked() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));
    for (name, bytes) in [("a.md", md_sample()), ("a.odt", odt_sample())] {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let s = m.open_path(&path);
        let s = m.wait_settled(&s.doc_id, Duration::from_secs(60)).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{name}: {s:?}");
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] };
        let r = m.edit(&s.doc_id, vec![EditCmd::InsertText { at: at.clone(), text: "가".into() }]);
        assert_eq!(r.map(drop), Err(ErrorCode::PartLocked), "{name}");
        assert_eq!(m.compose(&s.doc_id, at, "ㄱ".into()).map(drop), Err(ErrorCode::PartLocked), "{name}");
        for which in [MarginKind::Header, MarginKind::Footer] {
            let z = m.zone_info(&s.doc_id, 0, which, None).unwrap();
            assert_eq!((z.exists, z.caret, z.can_make, z.can_arrange), (false, None, false, false), "{name} {which:?}");
        }
        let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] };
        let refused = if name == "a.md" { ErrorCode::MdEditUnsupported } else { ErrorCode::OdtEditUnsupported };
        for cmd in [
            EditCmd::MakeZone { page: 0, which: MarginKind::Header, spot: None },
            EditCmd::HideOnFirst { section: 0, which: MarginKind::Header, on: true, para: None },
            EditCmd::DropZone { at: at.clone() },
            EditCmd::SplitOddEven { at: at.clone(), on: true },
            EditCmd::InsertZoneField { at: at.clone(), kind: ZoneField::Page },
            EditCmd::MakeNote { at: TextPos { cell: vec![], ..at.clone() }, after: None },
            EditCmd::DropNote { at: at.clone(), control: None },
            EditCmd::MakeEndnote { at: TextPos { cell: vec![], ..at.clone() }, after: None },
            EditCmd::DropEndnote { at, control: None },
        ] {
            assert_eq!(m.edit(&s.doc_id, vec![cmd.clone()]).map(drop), Err(refused), "{name} {cmd:?}");
        }
    }
}
