//! 화면부와의 계약. 대표 값을 JSON으로 만들어 `tests/contract/*.json`과 비교한다.
//! `ui/src/lib/protocol.test.ts`가 같은 파일들을 읽어 타입 가드로 통과시킨다.
//! 규약을 바꾸려면 `UPDATE_CONTRACT=1 cargo test -p bitgeul-core --test contract`로 파일을 다시 쓴다.

use std::path::PathBuf;

use bitgeul_core::ai::ready::{AiPart, AiPrepared, AiRest, AskKind, MissWhy, PartRole};
use bitgeul_core::form::{BlankKind, FormBlank, FormFill, FormFilled, FormSheet};
use bitgeul_core::ai::digest::{Ask, Digested, DocBrief, Quote};
use bitgeul_core::ai::ParaRef;
use bitgeul_core::check::Rule;
use bitgeul_core::protocol::{
    CellsCopy, Dropped, RichCopy, SavedCopy, ConvertNote, ConvertReport, ConvertThing, TablePlacement, CheckFinding, CheckResult, DocDue, DocDues, DocFont, DocSource, SourceLine, BookmarkItem, DocBookmarks, DocMemos, LeftOut, LinkAt, Memo, MemoFixed, not_editable_message, save_reason_message, Align, BlockKind, Caret, CaretRect, CaretZone, CatalogArgs, CellStep, ControlShift, RecentDoc, RecentList, RestoredTab, SessionRestore, OutsideReport,
    CharMix, CharProps, CharVals, CmdError, DocCatalog, DocFormat, DocStatus, DocSummary, EditCmd, EqualAxis,
    EditArgs, EditResult, Editability, EndnoteShut, ErrorCode, FileReport, FindArgs, FindMatch, FindOptions, FindRange, FindRects,
    FindRectsArgs, FindResult, FindZone, UndoArgs, CAPTION_STEP, FormatArgs, FormatState, HeadKind, HeadSet, LineSpacing,
    LineSpacingVal, Moved, NewDocInfo, ParaMix, ParaProps, ParaVals, StyleItem,
    NotEditableReason, BodyBox, OpenStage, PageArgs, PageBox, PageMargins, PageNumberState, PagePics, PagePictures, PageSetup, PageSvg, PagesInfo, PicFormat,
    PicInfo, PicItem, PicPutArgs, PicRef, PickedFile, PickedPictures, PicturesArgs, Placement,
    SaveReason, SaveState, SelRect, Selection, SlotArgs, SlotAt, TextPos,
    BorderKind, BorderLine, BoxEdge, BoxFill, BoxLook, CaptionInfo, CaptionSet, CaptionSide, PicCrop, PicFlip, PicShape, CellAlign, CellAt, CellPad, CellRange, CellSel, DocTables, PageTables, LineStyle, TableCellBox, TableItem, TableRef, TablesArgs,
    DiffKind, DiffMark, HistoryArgs, HistoryCount, HistoryDiff, HistoryEntry, HistoryList, HistoryPageArgs, HistoryRestored,
    HistorySource, HistorySvg,
    ApplyPages, CaretAt, FirstHidden, MarginKind, NoEndnote, NoMemo, NoNote, ZoneField, ZoneInfo,
};
use bitgeul_core::rec::audio::AudioChunk;
use bitgeul_core::rec::{LineEdit, RecEdited, RecLine, WordFix};
use bitgeul_core::AppInfo;
use serde::Serialize;
use serde_json::Value;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/contract")
}

fn summary(name: &str, format: Option<DocFormat>, status: DocStatus, existing: bool) -> DocSummary {
    DocSummary {
        doc_id: "d1".into(),
        name: name.into(),
        format,
        status,
        existing,
        new_doc: None,
    }
}

fn opening() -> DocSummary {
    summary(
        "공문.hwpx",
        None,
        DocStatus::Opening {
            elapsed_ms: 1500,
            stage: OpenStage::Layout,
        },
        false,
    )
}
/// 준비된 문서 상태. M2에서 수정 번호·고칠 수 있는지·저장 상태·원본 보관 여부가 더해졌다.
fn ready_status() -> DocStatus {
    DocStatus::Ready {
        page_count: 4,
        revision: 3,
        editable: Editability { editable: false, reason: Some(NotEditableReason::HwpxNotReady) },
        save: SaveState::Saved,
        original_kept: false,
        history_count: 0,
        history_failed: false,
        ai_off_lost: false,
    }
}
fn ready() -> DocSummary {
    summary("공문.hwpx", Some(DocFormat::Hwpx), ready_status(), false)
}
fn failed() -> DocSummary {
    summary(
        "비밀.hwpx",
        None,
        DocStatus::Failed {
            error: CmdError::new(ErrorCode::Encrypted),
        },
        false,
    )
}
/// 이 앱에서 만든 이름 없는 새 문서(M3f). 받은 문서는 `newDoc: null`.
fn new_untitled() -> DocSummary {
    DocSummary {
        new_doc: Some(NewDocInfo { untitled: true, blank: true }),
        ..summary("새 문서 1", Some(DocFormat::Hwpx), ready_status(), false)
    }
}
fn existing() -> DocSummary {
    summary("공문.hwpx", Some(DocFormat::Hwpx), ready_status(), true)
}

/// 달라지는 것의 종류마다 한 줄, `ConvertThing`은 모두 한 번씩.
fn convert_report() -> ConvertReport {
    use ConvertThing::*;
    let mut notes = vec![ConvertNote::Text { count: 1 }];
    notes.extend([Table, Picture, Box, Shape, Equation, Chart, Ole, Form, HeadFoot, MasterPage, Note, Bookmark, Field, Number, Ruby, Other].map(|what| ConvertNote::Lost { what, count: 2 }));
    notes.extend([Tracked, Script, History, Signature, Font, Page, Columns].map(|what| ConvertNote::Dropped { what }));
    notes.extend([Memo, Slot, Link].map(|what| ConvertNote::Moved { what, count: 1 }));
    notes.extend([ConvertNote::Looks { count: 3 }, ConvertNote::Pages { from: 8, to: 9 }, ConvertNote::Drawn { pages: vec![0, 4] }]);
    notes.extend([ConvertNote::Flat { what: Listing, count: 4 }, ConvertNote::Flat { what: Raised, count: 2 }, ConvertNote::Lost { what: PageMark, count: 1 }, ConvertNote::Uncut { count: 1 }, ConvertNote::Outside { count: 2 }, ConvertNote::Unmerged { count: 2 }, ConvertNote::Beside { count: 3 }]);
    ConvertReport { ticket: 1, to: DocFormat::Hwpx, name: "보고.hwpx".into(), notes }
}

/// 본문 위치.
fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}
/// 표 칸 안 위치: 본문 문단 1의 표(컨트롤 0) 칸 0 안 표(컨트롤 0) 칸 0의 문단 0, 글자 2.
fn cell_pos() -> TextPos {
    TextPos {
        section: 0,
        para: 1,
        offset: 2,
        cell: vec![
            CellStep { control: 0, cell: 0, para: 1 },
            CellStep { control: 0, cell: 0, para: 0 },
        ],
    }
}
fn edit_cmds() -> Vec<EditCmd> {
    vec![
        EditCmd::InsertText { at: body(1, 2), text: "가😀\t".into() },
        EditCmd::DeleteRange { from: body(1, 3), to: body(3, 2) },
        EditCmd::SplitParagraph { at: cell_pos() },
        EditCmd::JoinWithPrevious { at: body(2, 0) },
        EditCmd::ReplaceRange {
            start: body(4, 3),
            end: body(4, 5),
            text: "검사".into(),
            expect: "시험".into(),
        },
        EditCmd::InsertPicture {
            at: body(3, 2),
            name: "ab".repeat(32),
            width: None,
            height: None,
            placement: Placement::Inline,
        },
        EditCmd::SetPicture {
            target: pic_ref(),
            width: Some(9000),
            height: Some(6750),
            natural: false,
            dx: 750,
            dy: -1500,
            placement: None,
        },
        EditCmd::DeletePicture { target: pic_ref() },
        EditCmd::FormatChars {
            start: body(2, 1),
            end: body(2, 5),
            props: CharProps { bold: Some(true), ..CharProps::default() },
        },
        EditCmd::FormatParas {
            start: body(2, 0),
            end: body(4, 3),
            props: ParaProps {
                align: Some(Align::Center),
                line_spacing: Some(LineSpacing::Fixed(2000)),
                head: Some(HeadSet::Bullet(1)),
                ..ParaProps::default()
            },
        },
        EditCmd::ApplyStyle { start: body(2, 0), end: body(2, 0), style: 2 },
        EditCmd::TableInsertRow { table: tbl_ref(), row: 1, below: true },
        EditCmd::TableInsertCol { table: tbl_ref(), col: 0, right: false },
        EditCmd::TableDeleteRows { table: tbl_ref(), top: 1, bottom: 2 },
        EditCmd::TableDeleteCols { table: tbl_ref(), left: 0, right: 0 },
        EditCmd::TableMerge { table: tbl_ref(), range: tbl_range() },
        EditCmd::TableSplit { table: tbl_ref(), at: CellAt { row: 0, col: 1 }, into: None },
        EditCmd::TableSplit { table: tbl_ref(), at: CellAt { row: 0, col: 1 }, into: Some([2, 1]) },
        EditCmd::TableMoveLine { table: tbl_ref(), line: 2, delta: -750 },
        EditCmd::TableFill { table: tbl_ref(), range: tbl_range(), color: Some("#fff2cc".into()) },
        EditCmd::TableFill { table: tbl_ref(), range: tbl_range(), color: None },
        EditCmd::TableBorder { table: tbl_ref(), range: tbl_range(), kind: BorderKind::Outside, line: None },
        EditCmd::TableCreate { at: body(5, 0), rows: 3, cols: 4 },
        EditCmd::TableDelete { table: tbl_ref() },
        EditCmd::PageBreak { at: body(2, 3), on: true },
        EditCmd::SetPageNumber { section: 0, pos: 5, style: 0, dash: true, para: None },
        EditCmd::SetPage { section: 0, width: 59528, height: 84188, landscape: true, margins: page_margins() },
        EditCmd::MakeZone { page: 1, which: MarginKind::Header, spot: None },
        EditCmd::DropZone { at: footer_pos(0) },
        EditCmd::SplitOddEven { at: footer_pos(0), on: true },
        EditCmd::HideOnFirst { section: 0, which: MarginKind::Footer, on: true, para: None },
        EditCmd::InsertZoneField { at: footer_pos(3), kind: ZoneField::Page },
        EditCmd::InsertZoneField { at: footer_pos(3), kind: ZoneField::Pages },
        EditCmd::SetBlockKind { start: body(1, 0), end: body(3, 2), block: BlockKind::Heading(2) },
        EditCmd::SetBlockKind { start: body(1, 0), end: body(1, 0), block: BlockKind::Bullet },
        EditCmd::MakeNote { at: body(1, 4), after: None },
        EditCmd::MakeNote { at: body(1, 4), after: Some(2) },
        EditCmd::DropNote { at: note_pos(0), control: None },
        EditCmd::DropNote { at: body(1, 4), control: Some(2) },
        EditCmd::InsertTextAfter { at: body(1, 4), control: 2, text: "글".into() },
        EditCmd::TableAlign { table: tbl_ref(), range: tbl_range(), align: CellAlign::Middle },
        EditCmd::TablePad { table: tbl_ref(), range: tbl_range(), pad: CellPad { left: Some(850), top: Some(0), ..CellPad::default() } },
        EditCmd::TableTitle { table: tbl_ref(), rows: 1 },
        EditCmd::TableBorder {
            table: tbl_ref(),
            range: tbl_range(),
            kind: BorderKind::All,
            line: Some(BorderLine { style: Some(LineStyle::DashDot), width: Some(7), color: None }),
        },
        EditCmd::TableRowHeight { table: tbl_ref(), top: 1, bottom: 1, height: 2835 },
        EditCmd::TableEqualize { table: tbl_ref(), range: tbl_range(), axis: EqualAxis::Width },
        EditCmd::TablePaste { table: tbl_ref(), range: tbl_range(), clip: 3, cells: None },
        EditCmd::TablePasteNew { at: body(2, 0), clip: 3, cells: None },
        EditCmd::TableSet { table: tbl_ref(), width: Some(30_000), height: None, dx: -750, dy: 0, placement: Some(TablePlacement::Block) },
        EditCmd::TableMove { table: tbl_ref(), para: 4, after: true },
        EditCmd::PasteFormat { start: body(1, 0), end: body(3, 2), brush: None },
        EditCmd::PasteRich { at: body(1, 0), after: None, clip: 3, rich: None },
        EditCmd::PasteRich { at: body(1, 2), after: Some(1), clip: 3, rich: None },
        EditCmd::FormatChars {
            start: body(2, 1),
            end: body(2, 5),
            props: CharProps { strike: Some(true), shade: Some("none".into()), ..CharProps::default() },
        },
        EditCmd::MakeEndnote { at: body(1, 4), after: None },
        EditCmd::MakeEndnote { at: body(1, 4), after: Some(2) },
        EditCmd::DropEndnote { at: note_pos(0), control: None },
        EditCmd::DropEndnote { at: body(1, 4), control: Some(2) },
        EditCmd::AddMemo { start: body(1, 2), end: body(1, 5), text: "근거 확인\n둘째 줄".into(), author: "검토".into(), time: None },
        EditCmd::SetMemo { at: body(1, 2), number: 3, text: "고친 글".into() },
        EditCmd::DropMemo { at: body(1, 2), number: 3 },
        EditCmd::InsertBox { at: body(1, 2), width: 17008, height: 7087, placement: Placement::Inline },
        EditCmd::SetBox {
            target: pic_ref(),
            edge: Some(BoxEdge { line: Some(BorderLine { style: Some(LineStyle::Dash), width: Some(6), color: None }) }),
            fill: Some(BoxFill { color: Some("#fff2cc".into()) }),
        },
        EditCmd::SetBox { target: pic_ref(), edge: Some(BoxEdge { line: None }), fill: None },
        EditCmd::SetBox { target: pic_ref(), edge: None, fill: Some(BoxFill { color: None }) },
        EditCmd::ShapePicture { target: pic_ref(), crop: Some(PicCrop { left: 2_500, top: 0, right: 0, bottom: 1_000 }), angle: None, flip: None },
        EditCmd::ShapePicture { target: pic_ref(), crop: None, angle: Some(90), flip: None },
        EditCmd::ShapePicture { target: pic_ref(), crop: None, angle: None, flip: Some(PicFlip { horz: true, vert: false }) },
        EditCmd::PictureCaption { target: pic_ref(), caption: Some(CaptionSet { text: Some("학교 전경".into()), side: None }) },
        EditCmd::PictureCaption { target: pic_ref(), caption: None },
        EditCmd::TableCaption { table: pic_ref(), caption: Some(CaptionSet { text: None, side: Some(CaptionSide::Bottom) }) },
        EditCmd::SetLink { start: body(1, 2), end: body(1, 5), address: Some("https://example.com/".into()) },
        EditCmd::SetLink { start: body(1, 2), end: body(1, 2), address: None },
        EditCmd::AddBookmark { at: body(1, 2), name: "둘째 장".into() },
        EditCmd::DropBookmark { at: body(1, 2), name: "둘째 장".into() },
        EditCmd::MakeToc { at: body(2, 3), depth: Some(2), refresh: false },
        EditCmd::MakeToc { at: body(2, 3), depth: None, refresh: true },
    ]
}
fn page_number_state() -> PageNumberState {
    PageNumberState { doc_id: "d1".into(), revision: 4, section: 0, pos: 5, style: 0, dash: true, locked: false }
}
fn page_margins() -> PageMargins {
    PageMargins { left: 7087, right: 7087, top: 5668, bottom: 4252, header: 4252, footer: 4252, gutter: 0 }
}
fn page_setup() -> PageSetup {
    PageSetup {
        doc_id: "d1".into(),
        revision: 4,
        section: 1,
        sections: 2,
        width: 59528,
        height: 84188,
        landscape: false,
        margins: page_margins(),
        body: BodyBox { x: 94.5, y: 132.25, width: 604.75, height: 877.0 },
        mirrored: false,
        wide: 1,
        locked: false,
    }
}
fn tbl_ref() -> TableRef {
    PicRef { section: 0, para: 3, cell: vec![], control: 0 }
}
fn tbl_range() -> CellRange {
    CellRange { top: 0, left: 1, bottom: 1, right: 2 }
}
fn doc_tables() -> DocTables {
    DocTables {
        doc_id: "d1".into(),
        revision: 4,
        pages: vec![
            PageTables {
                page: 0,
                tables: vec![TableItem {
                    at: tbl_ref(),
                    anchor: body(3, 0),
                    page: 0,
                    x: 100.0,
                    y: 200.0,
                    w: 400.0,
                    h: 80.5,
                    rows: 1,
                    cols: 2,
                    depth: 0,
                    in_box: false,
                    place_w: 600.0,
                    locked: false,
                    title_rows: 1,
                    splits: true,
                    placement: TablePlacement::Block,
                    caption: Some(CaptionInfo { text: String::new(), side: CaptionSide::Top, fixed: true }),
                    cells: vec![TableCellBox {
                        row: 0,
                        col: 0,
                        row_span: 1,
                        col_span: 1,
                        x: 100.0,
                        y: 200.0,
                        w: 200.0,
                        h: 80.5,
                        min_w: 13.5,
                        align: CellAlign::Middle,
                        start: cell_pos(),
                        end: cell_pos(),
                    }],
                    over: vec![[120.0, 210.0, 90.0, 40.5]],
                }],
            },
            PageTables { page: 1, tables: vec![] },
        ],
    }
}
fn char_vals(bold: bool) -> CharVals {
    CharVals {
        font: "함초롬바탕".into(),
        size: 1000,
        bold,
        italic: false,
        underline: false,
        color: "#000000".into(),
        spacing: 0,
        ratio: 100,
        strike: false,
        shade: "#ffff00".into(),
    }
}
fn para_vals() -> ParaVals {
    ParaVals {
        align: Align::Justify,
        line_spacing: LineSpacingVal::Percent(160),
        indent: 0,
        margin_left: 0,
        margin_right: 0,
        space_before: 0,
        space_after: 0,
        head: HeadKind::None,
        level: 0,
    }
}
fn format_state() -> FormatState {
    let c = char_vals(true);
    let p = para_vals();
    FormatState {
        doc_id: "d1".into(),
        revision: 7,
        chars: CharMix {
            font: Some(c.font.clone()),
            size: Some(c.size),
            bold: None,
            italic: Some(c.italic),
            underline: Some(c.underline),
            color: Some(c.color.clone()),
            spacing: Some(c.spacing),
            ratio: Some(c.ratio),
            strike: Some(c.strike),
            shade: None,
        },
        chars_first: c,
        paras: ParaMix {
            align: Some(p.align),
            line_spacing: Some(p.line_spacing),
            indent: Some(p.indent),
            margin_left: Some(p.margin_left),
            margin_right: Some(p.margin_right),
            space_before: Some(p.space_before),
            space_after: Some(p.space_after),
            head: Some(p.head),
            level: Some(p.level),
        },
        paras_first: p,
        style: Some(0),
        locked: false,
        page_break: false,
        block: Some(BlockKind::Heading(2)),
        strike: None,
        code: None,
        no_note: None,
        no_endnote: None,
        no_memo: None,
        shade_run: None,
        pen_mark: false,
        no_style: false,
        link: None,
    }
}
fn doc_catalog() -> DocCatalog {
    DocCatalog {
        doc_id: "d1".into(),
        revision: 7,
        styles: vec![StyleItem { id: 0, name: "바탕글".into() }, StyleItem { id: 2, name: "본문".into() }],
        fonts: vec!["함초롬바탕".into(), "신명 중명조".into(), "맑은 고딕".into()],
        doc_fonts: [("함초롬바탕", "함초롬바탕"), ("신명 중명조", "HY신명조")]
            .map(|(name, drawn)| DocFont { name: name.into(), drawn: drawn.into() })
            .into(),
        colors: vec!["#c00000".into()],
        bullet: None,
        numbering: Some(1),
        font_addable: true,
    }
}
/// 본문 문단 3의 첫 컨트롤.
fn pic_ref() -> PicRef {
    PicRef { section: 0, para: 3, cell: vec![], control: 0 }
}
fn pic_info() -> PicInfo {
    PicInfo { name: "ab".repeat(32), format: PicFormat::Png, width_px: 640, height_px: 480, bytes: 1234 }
}
fn page_pictures() -> PagePictures {
    PagePictures {
        doc_id: "d1".into(),
        revision: 4,
        pages: vec![PagePics {
            page: 0,
            pictures: vec![PicItem {
                at: pic_ref(),
                anchor: body(3, 2),
                page: 0,
                x: 100.0,
                y: 200.0,
                width: 160.0,
                height: 120.0,
                placement: Placement::Wrap,
                z: 1,
                natural: Some([640, 480]),
                locked: false,
                boxed: false,
                in_box: false,
                look: None,
                shape: Some(PicShape { crop: Some(PicCrop { left: 2_500, top: 0, right: 0, bottom: 1_000 }), angle: 90, flip: PicFlip { horz: true, vert: false } }),
                caption: Some(CaptionInfo { text: "학교 전경".into(), side: CaptionSide::Bottom, fixed: false }),
                over: vec![[120.0, 210.0, 90.0, 40.5]],
            }],
        }, PagePics {
            page: 1,
            pictures: vec![PicItem {
                at: PicRef { section: 0, para: 9, cell: vec![], control: 0 },
                anchor: body(9, 0),
                page: 1,
                x: 100.0,
                y: 200.0,
                width: 226.75,
                height: 94.5,
                placement: Placement::Inline,
                z: 2,
                natural: None,
                locked: false,
                boxed: true,
                in_box: false,
                look: Some(BoxLook {
                    line: Some(BorderLine { style: Some(LineStyle::Solid), width: Some(1), color: Some("#000000".into()) }),
                    fill: Some("#ffffff".into()),
                    fancy: false,
                }),
                shape: None,
                caption: None,
                over: vec![],
            }],
        }],
    }
}
fn picked_pictures() -> PickedPictures {
    PickedPictures { pick: 7, files: vec![PickedFile { name: "그림.webp".into(), bytes: 1_234_567 }] }
}
fn find_result() -> FindResult {
    FindResult {
        doc_id: "d1".into(),
        revision: 3,
        total: 2501,
        truncated: true,
        matches: vec![FindMatch {
            start: body(4, 3),
            end: body(4, 5),
            text: "시험".into(),
            page: Some(0),
            last_page: Some(0),
            locked: false,
            zone: None,
            hidden: false,
        }],
    }
}
/// 보낼 것 짜기의 답: 표의 이름표와 값, 추리지 못한 까닭 둘.
fn ai_prepared() -> Vec<AiPrepared> {
    let at = |cell| ParaRef { section: 0, para: 1, cell: vec![CellStep { control: 0, cell, para: 0 }] };
    vec![
        AiPrepared::Ready {
            prep_id: "prep-7".into(),
            revision: 3,
            kind: AskKind::Word,
            parts: vec![
                AiPart { at: at(0), role: PartRole::Label, chars: 2, text: "문의".into(), labels: vec![], faint: false },
                AiPart { at: at(1), role: PartRole::Target, chars: 13, text: "〔전화1〕".into(), labels: vec![0], faint: true },
            ],
            selection: String::new(),
            request: "문의를 〔전화2〕로 바꿔 줘".into(),
            chars: 7,
            masked: 2,
            locked: 1,
            confirm: false,
            outside: 0,
            rest: None,
        },
        AiPrepared::Ready {
            prep_id: "prep-8".into(),
            revision: 3,
            kind: AskKind::Brief,
            parts: vec![AiPart { at: at(0), role: PartRole::Target, chars: 5, text: "제출 기한".into(), labels: vec![], faint: false }],
            selection: String::new(),
            request: "위 문서에서 할 일과 기한을 정리해 주세요.".into(),
            chars: 5,
            masked: 0,
            locked: 0,
            confirm: true,
            outside: 2,
            rest: None,
        },
        AiPrepared::Ready {
            prep_id: "prep-9".into(),
            revision: 3,
            kind: AskKind::Review,
            parts: vec![AiPart { at: at(1), role: PartRole::Target, chars: 9, text: "몇일 뒤에 오면".into(), labels: vec![], faint: false }],
            selection: String::new(),
            request: "맞춤법, 띄어쓰기, 어색한 문장을 찾아 고쳐 주세요.".into(),
            chars: 9,
            masked: 0,
            locked: 0,
            confirm: false,
            outside: 0,
            rest: Some(AiRest { count: 12, at: body(80, 0) }),
        },
        AiPrepared::Ready {
            prep_id: "prep-10".into(),
            revision: 3,
            kind: AskKind::Fill,
            parts: vec![AiPart { at: at(1), role: PartRole::Label, chars: 0, text: "1교시 / 월".into(), labels: vec![], faint: false }],
            selection: String::new(),
            request: "월요일 첫 시간은 국어, 연락은 〔전화1〕".into(),
            chars: 30,
            masked: 1,
            locked: 0,
            confirm: true,
            outside: 0,
            rest: None,
        },
        AiPrepared::Miss { why: MissWhy::Many, word: Some("기한".into()), count: Some(37) },
        AiPrepared::Miss { why: MissWhy::NoTarget, word: None, count: None },
        AiPrepared::Miss { why: MissWhy::Masked, word: None, count: None },
        AiPrepared::Miss { why: MissWhy::Blank, word: Some("제출 기한".into()), count: None },
    ]
}
/// 양식의 빈칸 세 가지와 규칙이 찾은 값.
fn form_sheet() -> FormSheet {
    let blank = |at, kind, names: &[&str], pad| FormBlank { at, kind, names: names.iter().map(|s| (*s).into()).collect(), pad };
    let cell = |k| TextPos { cell: vec![CellStep { control: 0, cell: k, para: 0 }], ..body(1, 0) };
    FormSheet {
        doc_id: "d1".into(),
        revision: 3,
        blanks: vec![
            blank(cell(1), BlankKind::Cell, &["성명"], false),
            blank(cell(5), BlankKind::Cell, &["1교시", "월"], false),
            blank(body(2, 4), BlankKind::Slot, &["기간"], false),
            blank(body(4, 4), BlankKind::Tail, &["신청일"], true),
        ],
        locked: 2,
        fills: vec![FormFill { blank: 0, value: "홍길동".into(), sure: true }],
        unclear: vec!["이름".into()],
        spare: vec!["취미".into()],
        over: 1,
    }
}

/// AI가 찾은 값 둘: 자료에 적힌 그대로인 것과 고쳐 적은 것.
fn form_filled() -> FormFilled {
    let fills = vec![FormFill { blank: 1, value: "국어".into(), sure: true }, FormFill { blank: 2, value: "사흘 동안".into(), sure: false }];
    FormFilled { doc_id: "d1".into(), revision: 3, fills, note: "신청일이 더 필요합니다.".into(), dropped: 1 }
}

/// 공문 정리의 답 둘: 모든 칸이 찬 것과 거의 빈 것.
fn doc_briefs() -> Vec<DocBrief> {
    let quote = |para, end: u32, text: &str| Quote { start: body(para, 0), end: body(para, end), text: text.into() };
    let due = |sure| DocDue { start: body(2, 3), end: body(2, 11), text: "12. 5.(금)".into(), label: String::new(), span: false, sure };
    let ask = |what: &str| Ask { what: what.into(), quote: None, who: None, due: None, place: None, ruled: false, grounded: false };
    let full = Ask {
        quote: Some(quote(2, 17, "12. 5.(금)까지 공문으로 제출")),
        who: Some(quote(3, 3, "교무부")),
        due: Some(due(true)),
        place: Some(quote(2, 4, "공문으로")),
        ruled: true,
        grounded: true,
        ..ask("자료 내기")
    };
    let found = Digested {
        from: Some(quote(0, 7, "빛글교육지원청")),
        title: Some(quote(1, 8, "자료 제출 안내")),
        gist: "자료를 내라는 문서입니다.".into(),
        asks: vec![full, ask("명단 내기")],
        others: vec![due(true)],
        more: 2,
    };
    let bare = Digested { from: None, title: None, gist: String::new(), asks: vec![], others: vec![], more: 0 };
    vec![
        DocBrief { doc_id: "d1".into(), revision: 3, found, outside: 1 },
        DocBrief { doc_id: "d1".into(), revision: 4, found: bare, outside: 0 },
    ]
}

fn doc_dues() -> DocDues {
    DocDues {
        doc_id: "d1".into(),
        revision: 3,
        total: 3,
        sure_total: 2,
        dues: vec![
            DocDue { start: body(2, 3), end: body(2, 15), text: "12. 5.(금)".into(), label: "12. 5.(금)까지 제출".into(), span: false, sure: true },
            DocDue { start: body(4, 0), end: body(4, 14), text: "12. 1. ~ 12. 5.".into(), label: "접수 기간".into(), span: true, sure: true },
            DocDue { start: body(6, 0), end: body(6, 6), text: "12. 9.".into(), label: "12. 9.까지 전시".into(), span: false, sure: false },
        ],
        outside: 1,
    }
}

fn doc_source() -> DocSource {
    DocSource {
        doc_id: "d1".into(),
        revision: 3,
        lines: vec![
            SourceLine { text: "# 제목".into(), para: Some(0), changed: false },
            SourceLine { text: String::new(), para: None, changed: false },
            SourceLine { text: "고친 **글**".into(), para: Some(1), changed: true },
        ],
        more: 0,
    }
}

fn doc_memos() -> DocMemos {
    DocMemos {
        doc_id: "d1".into(),
        revision: 3,
        total: 2,
        memos: vec![
            Memo {
                author: "홍길동".into(),
                text: "첫 줄\n둘째 줄".into(),
                quote: "걸린 글".into(),
                start: Some(body(4, 3)),
                end: Some(body(4, 7)),
                page: Some(0),
                number: 2,
                no_edit: None,
                no_drop: Some(MemoFixed::Reply),
            },
            Memo {
                author: String::new(),
                text: "갈 수 없는 자리".into(),
                quote: String::new(),
                start: None,
                end: None,
                page: None,
                number: 5,
                no_edit: Some(MemoFixed::Place),
                no_drop: Some(MemoFixed::Place),
            },
        ],
    }
}
/// 갈 수 있는 것, 머리말의 것(고칠 수 없다), 갈 수 없는 것.
fn doc_bookmarks() -> DocBookmarks {
    DocBookmarks {
        doc_id: "d1".into(),
        revision: 3,
        total: 3,
        bookmarks: vec![
            BookmarkItem { name: "둘째 장".into(), at: Some(body(4, 3)), page: Some(1), fixed: false },
            BookmarkItem { name: "머리".into(), at: Some(body(0, 0)), page: Some(0), fixed: true },
            BookmarkItem { name: "먼 자리".into(), at: None, page: None, fixed: true },
        ],
    }
}
/// 다음 빈 곳, 더 갈 곳이 없어 지금 있는 곳(값이 들었다).
fn slot_stops() -> Vec<SlotAt> {
    let cell = |offset| TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 3, para: 0 }] };
    vec![
        SlotAt { start: body(4, 3), end: body(4, 3), moved: true, guide: "이름을 적으세요".into(), filled: false, index: 1, total: 2, left: 1, ready: 1, skips: true, after: Some(1) },
        SlotAt { start: cell(0), end: cell(3), moved: false, guide: String::new(), filled: true, index: 2, total: 2, left: 1, ready: 0, skips: false, after: None },
    ]
}
fn links() -> Vec<LinkAt> {
    vec![
        LinkAt {
            address: "https://예시.한국/길".into(),
            url: Some("https://%EC%98%88%EC%8B%9C.%ED%95%9C%EA%B5%AD/%EA%B8%B8".into()),
            host: Some("예시.한국".into()),
            odd: false,
            to: None,
        },
        LinkAt { address: "mailto:a@example.com".into(), url: Some("mailto:a@example.com".into()), host: None, odd: false, to: None },
        LinkAt { address: "file:///home/a.hwp".into(), url: None, host: None, odd: false, to: None },
        LinkAt { address: "https://example.com⁄a.example.net/".into(), url: None, host: None, odd: true, to: None },
        LinkAt { address: "#없는 자리".into(), url: None, host: None, odd: false, to: None },
        LinkAt { address: "#둘째 장".into(), url: None, host: None, odd: false, to: Some(body(4, 3)) },
    ]
}
/// 본문 밖에서 찾은 곳: 종류마다 하나. 어느 쪽에도 안 보이는 머리말만 `hidden` 키가 있고, 캡션은 자리의 `cell`이 `CAPTION_STEP`이다.
fn find_zones() -> Vec<FindMatch> {
    [
        (FindZone::Header, 0, false),
        (FindZone::Footer, 0, false),
        (FindZone::Footnote, 0, false),
        (FindZone::Endnote, 0, false),
        (FindZone::TextBox, 1, false),
        (FindZone::Caption, CAPTION_STEP, true),
    ]
    .into_iter()
    .zip(2..)
    .map(|((zone, cell, locked), control)| {
        let at = |offset| TextPos { section: 0, para: 0, offset, cell: vec![CellStep { control, cell, para: 0 }] };
        let hidden = zone == FindZone::Header;
        let page = (!hidden).then_some(1);
        FindMatch { start: at(3), end: at(5), text: "시험".into(), page, last_page: page, locked, zone: Some(zone), hidden }
    })
    .collect()
}
fn check_result() -> CheckResult {
    CheckResult {
        doc_id: "d1".into(),
        revision: 3,
        total: 2,
        findings: vec![
            CheckFinding {
                id: 0,
                rule: Rule::Date,
                start: body(4, 3),
                end: body(4, 12),
                text: "2026.12.1".into(),
                message: "날짜는 일 뒤에도 온점을 찍습니다.".into(),
                fix: Some("2026. 12. 1.".into()),
                sure: true,
                page: Some(0),
                last_page: Some(0),
                locked: false,
            },
            CheckFinding {
                id: 1,
                rule: Rule::Item,
                start: body(6, 0),
                end: body(6, 1),
                text: "4".into(),
                message: "3. 항목이 빠졌는지 살펴보세요.".into(),
                fix: None,
                sure: false,
                page: None,
                last_page: None,
                locked: true,
            },
        ],
    }
}
fn find_rects() -> FindRects {
    FindRects {
        doc_id: "d1".into(),
        revision: 3,
        rects: vec![
            // 한 문단이 쪽 경계를 넘는 찾은 곳: 두 쪽에 네모가 나온다.
            vec![
                SelRect { page: 0, x: 75.5, y: 980.0, width: 60.0, height: 18.5 },
                SelRect { page: 1, x: 75.5, y: 96.0, width: 24.25, height: 18.5 },
            ],
            // 맞지 않는 범위.
            vec![],
        ],
    }
}
fn caret_rect() -> CaretRect {
    CaretRect { page: 1, x: 96.5, y: 120.25, height: 18.5 }
}
fn edit_result() -> EditResult {
    EditResult {
        doc_id: "d1".into(),
        revision: 7,
        caret: Caret { pos: cell_pos(), rect: Some(caret_rect()), zone: None, after: None, shut: None },
        page_count: 2,
        picture: None,
        skipped: 0,
        cells: None,
        keep_caret: false,
        left_out: vec![LeftOut::Font("신명조".into()), LeftOut::Head, LeftOut::Tabs, LeftOut::Border],
        shifts: vec![
            ControlShift { at: PicRef { section: 0, para: 0, cell: vec![], control: 3 }, delta: -1 },
            ControlShift { at: PicRef { section: 0, para: 0, cell: vec![], control: 2 }, delta: 1 },
        ],
        held_caret: false,
        forgot: 0,
        joined: 0,
        ran: vec![],
    }
}
/// 칸의 누름틀에 '가\n나\n'을 붙인 답: 줄 하나를 빈칸으로 이었고, 글 끝의 줄바꿈은 아무것도 넣지 않는 것으로 바뀌었다.
fn edit_result_joined() -> EditResult {
    let put = |offset: u32, text: &str| EditCmd::InsertText { at: TextPos { offset, ..cell_pos() }, text: text.into() };
    EditResult {
        left_out: vec![],
        shifts: vec![],
        joined: 1,
        ran: vec![put(2, "가"), put(3, " "), put(4, "나"), put(5, "")],
        ..edit_result()
    }
}
/// 머리말·꼬리말·각주·미주 안의 커서(N5)와 글상자 안의 커서. 글 자리는 그 컨트롤을 가리키는 `cell` 한 걸음이고 종류는 `zone`에 적힌다.
/// 본문과 표 칸의 커서(`edit_result.json`)에는 `zone`이 아예 없다. 끝의 넷은 고칠 수 없는 미주를 누른 답이다: 들어가지 못한 둘은 본문의
/// 번호 자리이고 네모가 없다.
fn caret_zones() -> Vec<Caret> {
    let inside = [CaretZone::Header, CaretZone::Footer, CaretZone::Footnote, CaretZone::Endnote, CaretZone::TextBox]
        .into_iter()
        .zip(2..)
        .map(|(zone, control)| Caret {
            pos: TextPos { section: 0, para: 0, offset: 3, cell: vec![CellStep { control, cell: 0, para: 0 }] },
            rect: Some(caret_rect()),
            zone: Some(zone),
            after: None,
            shut: None,
        });
    let inside: Vec<Caret> = inside.collect();
    let stands = [EndnoteShut::Object, EndnoteShut::Locked].map(|s| Caret { shut: Some(s), ..inside[3].clone() });
    let outside = [EndnoteShut::Place, EndnoteShut::Layout].map(|s| Caret { pos: body(1, 4), rect: None, zone: None, after: None, shut: Some(s) });
    [inside, stands.to_vec(), outside.to_vec()].concat()
}
fn selection() -> Selection {
    Selection {
        anchor: body(1, 0),
        focus: body(2, 4),
        rects: vec![
            SelRect { page: 0, x: 75.5, y: 100.0, width: 600.25, height: 18.5 },
            SelRect { page: 0, x: 75.5, y: 118.5, width: 40.0, height: 18.5 },
        ],
        zone: None,
    }
}
/// 꼬리말 안의 자리.
fn footer_pos(offset: u32) -> TextPos {
    TextPos { section: 0, para: 0, offset, cell: vec![CellStep { control: 3, cell: 0, para: 0 }] }
}
/// 본문 문단 1의 각주(컨트롤 2) 안의 자리.
fn note_pos(offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 2, cell: 0, para: 0 }] }
}
/// 칠한 글 안에 선 커서, 한컴에서 칠한 형광펜, 스타일을 입힐 수 없는 자리, 링크에 닿은 범위. 아니면 키가 아예 없다(`format_state.json`).
fn format_state_pen() -> FormatState {
    FormatState { shade_run: Some((2, 5)), pen_mark: true, no_style: true, link: Some("#둘째 장".into()), ..format_state() }
}

/// 각주 번호 뒤에 선 커서와 이동(N6 ②), 각주를 넣거나 지울 수 없는 까닭. 번호 앞이면 `after`가, 할 수 있으면 `noNote`가 아예 없다
/// (`edit_result.json`·`moved.json`·`format_state.json`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteSides {
    caret: Caret,
    moved: Moved,
    states: Vec<FormatState>,
}
fn note_sides() -> NoteSides {
    let after = Some(2);
    NoteSides {
        caret: Caret { pos: body(1, 4), rect: Some(caret_rect()), zone: None, after, shut: None },
        moved: Moved { pos: body(1, 4), rect: Some(caret_rect()), preferred_x: None, zone: None, after },
        states: [NoNote::Place, NoNote::Locked, NoNote::Numbers]
            .into_iter()
            .map(|n| FormatState { no_note: Some(n), ..format_state() })
            .collect(),
    }
}
/// 미주를 넣거나 지울 수 없는 까닭(M5 19절). 할 수 있으면 `noEndnote`가 아예 없다(`format_state.json`).
fn endnote_states() -> Vec<FormatState> {
    let whys = [NoEndnote::Place, NoEndnote::Layout, NoEndnote::Locked, NoEndnote::Numbers];
    whys.map(|n| FormatState { no_endnote: Some(n), ..format_state() }).into()
}

/// 고른 글에 메모를 달 수 없는 까닭. 달 수 있으면 `noMemo`가 아예 없다(`format_state.json`).
fn memo_states() -> Vec<FormatState> {
    [NoMemo::Place, NoMemo::Locked, NoMemo::Many, NoMemo::Taken, NoMemo::Crossed, NoMemo::Format]
        .into_iter()
        .map(|n| FormatState { no_memo: Some(n), ..format_state() })
        .collect()
}
/// 꼬리말 안의 선택(N5 ③). 본문의 선택(`selection.json`)에는 `zone`이 없다.
fn selection_zone() -> Selection {
    Selection {
        anchor: footer_pos(1),
        focus: footer_pos(4),
        rects: vec![SelRect { page: 1, x: 96.5, y: 1020.0, width: 40.0, height: 18.5 }],
        zone: Some(CaretZone::Footer),
    }
}
/// `doc_caret`의 답. 본문과 표 칸이면 네모뿐이고, 머리말·꼬리말이면 `zone`이, 누름틀의 자리면 `slot`이, 물은 번호가 미주의 것이면 `endnote`가 붙는다.
fn caret_ats() -> Vec<CaretAt> {
    vec![
        CaretAt { rect: caret_rect(), zone: None, slot: false, endnote: false },
        CaretAt { rect: caret_rect(), zone: Some(CaretZone::Footer), slot: false, endnote: false },
        CaretAt { rect: caret_rect(), zone: None, slot: true, endnote: false },
        CaretAt { rect: caret_rect(), zone: None, slot: false, endnote: true },
    ]
}
/// `doc_zone`의 답: 들어간 꼬리말, 앞 구역에서 이어받았지만 이 쪽에서 감춘 머리말, 표 칸 안에 놓여 못 들어가는 머리말, 없음,
/// 앞에 같은 것이 또 있어 못 고치는 머리말.
fn zone_infos() -> Vec<ZoneInfo> {
    let footer = ZoneInfo {
        doc_id: "d1".into(),
        revision: 4,
        page: 1,
        which: MarginKind::Footer,
        exists: true,
        caret: Some(Caret { pos: footer_pos(3), rect: Some(caret_rect()), zone: Some(CaretZone::Footer), after: None, shut: None }),
        rect: BodyBox { x: 94.5, y: 1009.0, width: 604.75, height: 113.5 },
        apply: Some(ApplyPages::Both),
        section: 0,
        inherited: false,
        hidden: false,
        locked: false,
        later: false,
        can_make: false,
        odd_even: false,
        first_hidden: FirstHidden::Off,
        can_arrange: true,
    };
    let header = ZoneInfo { which: MarginKind::Header, rect: BodyBox { x: 94.5, y: 75.5, width: 604.75, height: 56.75 }, ..footer.clone() };
    let pos = TextPos { section: 0, para: 0, offset: 0, cell: vec![CellStep { control: 2, cell: 0, para: 0 }] };
    let hidden = ZoneInfo {
        caret: Some(Caret { pos, rect: None, zone: Some(CaretZone::Header), after: None, shut: None }),
        apply: Some(ApplyPages::Odd),
        inherited: true,
        hidden: true,
        odd_even: true,
        first_hidden: FirstHidden::On,
        ..header.clone()
    };
    let in_cell =
        ZoneInfo { caret: None, apply: None, locked: true, first_hidden: FirstHidden::Fixed, can_arrange: false, ..header.clone() };
    let none = ZoneInfo { exists: false, section: 1, locked: false, can_make: true, first_hidden: FirstHidden::Off, ..in_cell.clone() };
    let later = ZoneInfo { locked: true, later: true, ..header.clone() };
    vec![footer, hidden, in_cell, none, later]
}
fn moved_list() -> Vec<Moved> {
    vec![
        Moved { pos: body(2, 5), rect: Some(caret_rect()), preferred_x: Some(96.5), zone: None, after: None },
        Moved { pos: body(0, 0), rect: None, preferred_x: None, zone: None, after: None },
        Moved { pos: footer_pos(2), rect: Some(caret_rect()), preferred_x: None, zone: Some(CaretZone::Footer), after: None },
    ]
}
/// 다섯 상태, 이유가 있는 상태는 이유 하나씩.
fn save_states() -> Vec<SaveState> {
    vec![
        SaveState::Saved,
        SaveState::Pending,
        SaveState::Saving,
        SaveState::NeedsLocation { reason: SaveReason::ReadOnly },
        SaveState::Problem { reason: SaveReason::VerifyFailed },
    ]
}
fn file_report() -> FileReport {
    FileReport {
        size: 12288,
        sha256: "ab".repeat(32),
        page_count: 2,
        paragraphs: vec!["표 앞 문단".into(), "칸1".into(), "".into()],
    }
}

/// M3g 지난 모습 목록: 3번(직접 고침+찾아 바꾸기, 지금 문서와 같음)과 받은 원본(0번).
fn history_list() -> HistoryList {
    HistoryList {
        doc_id: "d1".into(),
        entries: vec![
            HistoryEntry {
                version: 3,
                at_ms: 1_765_843_200_000,
                size: 123_456,
                sources: vec![HistorySource::Typed, HistorySource::Replace],
                original: false,
                readable: true,
                current: true,
            },
            HistoryEntry {
                version: 0,
                at_ms: 1_765_000_000_000,
                size: 98_304,
                sources: vec![],
                original: true,
                readable: true,
                current: false,
            },
        ],
    }
}
/// `rec_audio`의 답 한 건(H1). 소리 네 표본(0, 1000, -1000, 32767)을 담은 16kHz 한 채널 16비트 WAV.
fn rec_audio() -> AudioChunk {
    AudioChunk {
        wav: "UklGRiwAAABXQVZFZm10IBAAAAABAAEAgD4AAAB9AAACABAAZGF0YQgAAAAAAOgDGPz/fw==".into(),
        from_ms: 1500,
        ms: 0,
        total_ms: 9000,
    }
}

/// `rec_edit`의 답 한 건(R3b). 첫 줄을 손수 고쳤고 둘째 줄이 함께 바뀌었다.
fn rec_edited() -> RecEdited {
    let line = |start_ms: u64, text: &str| RecLine { start_ms, end_ms: start_ms + 2000, text: text.into() };
    RecEdited {
        rec_id: "1734500000000-0".into(),
        lines: vec![line(0, "행정실에서 받았습니다."), line(2000, "행정실은 어디죠?")],
        word: Some(WordFix { from: "행전실".into(), to: "행정실".into(), count: 2 }),
        undo: vec![LineEdit { line: 1, was: "행정실은 어디죠?".into(), text: "행전실은 어디죠?".into() }],
    }
}

fn history_svg() -> HistorySvg {
    HistorySvg {
        doc_id: "d1".into(),
        version: 3,
        page: 0,
        page_count: 2,
        svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"793.7\" height=\"1122.5\"><text x=\"1\" y=\"2\">빛</text></svg>".into(),
    }
}
/// 저장 알약의 "글 바뀐 곳".
fn history_count() -> HistoryCount {
    HistoryCount { doc_id: "d1".into(), revision: 5, same: false, count: Some(3) }
}

fn history_diff() -> HistoryDiff {
    HistoryDiff {
        doc_id: "d1".into(),
        version: 3,
        revision: 5,
        too_many: false,
        added: 0,
        changed: 1,
        removed: 0,
        marks: vec![DiffMark {
            kind: DiffKind::Changed,
            at: body(2, 0),
            page: 0,
            y: 120.5,
            height: 16.0,
        }],
    }
}
fn history_restored() -> HistoryRestored {
    HistoryRestored { summary: ready(), before: 4, target_at_ms: 1_765_843_200_000 }
}

fn cases() -> Vec<(&'static str, String)> {
    let j = |v: &dyn ErasedSer| v.json();
    vec![
        ("doc_summary_opening.json", j(&opening())),
        ("doc_summary_ready.json", j(&ready())),
        ("doc_summary_failed.json", j(&failed())),
        ("doc_summary_existing.json", j(&existing())),
        ("doc_summary_new_untitled.json", j(&new_untitled())),
        (
            "pages_info.json",
            j(&PagesInfo {
                doc_id: "d1".into(),
                page_count: 2,
                pages: vec![
                    PageBox { index: 0, width: 793.7, height: 1122.5, page_number: 1, footer_top: 1009.1, header_bottom: 113.4 },
                    PageBox { index: 1, width: 793.7, height: 1122.5, page_number: 2, footer_top: 1009.1, header_bottom: 113.4 },
                ],
            }),
        ),
        (
            "page_svg.json",
            j(&PageSvg {
                doc_id: "d1".into(),
                page: 0,
                rev: 0,
                svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"793.7\" height=\"1122.5\"><text x=\"1\" y=\"2\">빛</text></svg>".into(),
            }),
        ),
        ("cmd_error.json", j(&CmdError::new(ErrorCode::NotReady))),
        ("app_info.json", j(&AppInfo { name: "빛글".into(), version: "0.1.0".into() })),
        ("doc_list.json", j(&vec![ready(), opening(), failed()])),
        ("recent_list.json", j(&RecentList { enabled: true, items: vec![RecentDoc { id: 3, name: "보고.hwpx".into(), opened_at: 1_700_000_000_000 }], hidden: 1 })),
        ("session_restore.json", j(&SessionRestore { tabs: vec![RestoredTab { doc: ready(), page: 2 }], active: Some("d1".into()), waiting: 1 })),
        ("outside.json", j(&[OutsideReport::Same, OutsideReport::Changed { mark: 7 }, OutsideReport::Edited { mark: 7 }, OutsideReport::Busy, OutsideReport::Unread { error: CmdError::new(ErrorCode::NotFound) }])),
        ("data_opened.json", j(&bitgeul_core::desktop::DataOpened { opened: true })),
        (
            "defaults_status.json",
            j(&bitgeul_core::defaults::DefaultsStatus { supported: true, is_default: false, can_undo: true, ask: true, opens: vec!["hwpx"], manual: vec!["hwpx"] }),
        ),
        ("saved_copy_left.json", j(&SavedCopy { copy: 2, name: "보고 (사본).md".into(), pictures_left: 3 })),
        ("saved_copy.json", j(&SavedCopy { copy: 1, name: "보고 (사본).hwpx".into(), pictures_left: 0 })),
        ("convert_report.json", j(&convert_report())),
        ("edit_cmds.json", j(&edit_cmds())),
        ("find_result.json", j(&find_result())),
        ("find_zones.json", j(&find_zones())),
        ("find_rects.json", j(&find_rects())),
        ("check_result.json", j(&check_result())),
        ("ai_prepared.json", j(&ai_prepared())),
        ("doc_memos.json", j(&doc_memos())),
        ("doc_bookmarks.json", j(&doc_bookmarks())),
        ("doc_dues.json", j(&doc_dues())),
        ("doc_source.json", j(&doc_source())),
        ("doc_brief.json", j(&doc_briefs())),
        ("form_sheet.json", j(&form_sheet())),
        ("form_filled.json", j(&form_filled())),
        ("doc_slot.json", j(&slot_stops())),
        ("links.json", j(&links())),
        ("cells_copy.json", j(&CellsCopy { clip: 3, rows: 2, cols: 3, objects: true, dropped: Dropped { notes: 1, ..Dropped::default() } })),
        ("rich_copy.json", j(&RichCopy { clip: 3, text: "하나\n둘".into(), dropped: Dropped { tables: 1, pictures: 2, ..Dropped::default() } })),
        ("text_pos_cell.json", j(&cell_pos())),
        ("edit_result.json", j(&edit_result())),
        ("edit_result_joined.json", j(&edit_result_joined())),
        ("caret_zones.json", j(&caret_zones())),
        ("note_sides.json", j(&note_sides())),
        ("endnote_states.json", j(&endnote_states())),
        ("memo_states.json", j(&memo_states())),
        ("format_state.json", j(&format_state())),
        ("format_state_pen.json", j(&format_state_pen())),
        ("page_number_state.json", j(&page_number_state())),
        ("page_setup.json", j(&page_setup())),
        ("doc_catalog.json", j(&doc_catalog())),
        ("pic_info.json", j(&pic_info())),
        ("page_pictures.json", j(&page_pictures())),
        ("picked_pictures.json", j(&picked_pictures())),
        ("doc_tables.json", j(&doc_tables())),
        ("selection.json", j(&selection())),
        ("selection_zone.json", j(&selection_zone())),
        ("caret_at.json", j(&caret_ats())),
        ("zone_info.json", j(&zone_infos())),
        ("moved.json", j(&moved_list())),
        ("save_states.json", j(&save_states())),
        ("history_list.json", j(&history_list())),
        ("history_svg.json", j(&history_svg())),
        ("history_diff.json", j(&history_diff())),
        ("history_count.json", j(&history_count())),
        ("history_restored.json", j(&history_restored())),
        ("file_report.json", j(&file_report())),
        ("rec_audio.json", j(&rec_audio())),
        ("rec_edited.json", j(&rec_edited())),
        // 모든 오류 코드와 사용자 문구(선언 순서). 코드를 더하거나 문구를 바꾸면 이 파일도 바뀌어야 한다.
        (
            "error_codes.json",
            j(&ErrorCode::ALL.iter().map(|c| CmdError::new(*c)).collect::<Vec<_>>()),
        ),
    ]
}

trait ErasedSer {
    fn json(&self) -> String;
}
impl<T: Serialize> ErasedSer for T {
    /// 문자열로 직렬화한다(f32가 가장 짧은 표기로 나간다: 793.7).
    fn json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap() + "\n"
    }
}

#[test]
fn contract_files_match() {
    let update = std::env::var_os("UPDATE_CONTRACT").is_some();
    for (name, fresh) in cases() {
        let path = dir().join(name);
        if update {
            std::fs::create_dir_all(dir()).unwrap();
            std::fs::write(&path, &fresh).unwrap();
            continue;
        }
        let stored = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("{name}을 읽지 못했습니다({e}). UPDATE_CONTRACT=1로 만들 수 있습니다.")
        });
        let a: Value = serde_json::from_str(&stored).unwrap();
        let b: Value = serde_json::from_str(&fresh).unwrap();
        assert_eq!(
            a, b,
            "{name}이 Rust 직렬화와 다릅니다. 규약을 바꾸려면 계획서의 명령 규약 절과 \
             ui/src/lib/protocol.ts를 함께 바꾸세요(그리고 UPDATE_CONTRACT=1로 파일을 다시 쓰세요)."
        );
    }
}

#[test]
fn no_stray_contract_files() {
    // 이 시험이 아는 파일만 있어야 한다(옛 파일이 화면 시험을 속이지 않게).
    let known: Vec<&str> = cases().iter().map(|(n, _)| *n).collect();
    for entry in std::fs::read_dir(dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(known.contains(&name.as_str()), "모르는 계약 파일: {name}");
    }
}

fn stored(name: &str) -> Value {
    let text = std::fs::read_to_string(dir().join(name))
        .unwrap_or_else(|e| panic!("{name}을 읽지 못했습니다({e})."));
    serde_json::from_str(&text).unwrap()
}

#[test]
fn edit_cmds_roundtrip() {
    // 다섯 변형 하나씩 + 칸 위치. 파일과 같고, 다시 읽으면 같은 값이다.
    let cmds = edit_cmds();
    let file = stored("edit_cmds.json");
    assert_eq!(serde_json::to_value(&cmds).unwrap(), file);
    let back: Vec<EditCmd> = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(back, cmds);
    let kinds: Vec<&str> = file.as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "InsertText",
            "DeleteRange",
            "SplitParagraph",
            "JoinWithPrevious",
            "ReplaceRange",
            "InsertPicture",
            "SetPicture",
            "DeletePicture",
            "FormatChars",
            "FormatParas",
            "ApplyStyle",
            "TableInsertRow",
            "TableInsertCol",
            "TableDeleteRows",
            "TableDeleteCols",
            "TableMerge",
            "TableSplit",
            "TableSplit",
            "TableMoveLine",
            "TableFill",
            "TableFill",
            "TableBorder",
            "TableCreate",
            "TableDelete",
            "PageBreak",
            "SetPageNumber",
            "SetPage",
            "MakeZone",
            "DropZone",
            "SplitOddEven",
            "HideOnFirst",
            "InsertZoneField",
            "InsertZoneField",
            "SetBlockKind",
            "SetBlockKind",
            "MakeNote",
            "MakeNote",
            "DropNote",
            "DropNote",
            "InsertTextAfter",
            "TableAlign",
            "TablePad",
            "TableTitle",
            "TableBorder",
            "TableRowHeight",
            "TableEqualize",
            "TablePaste",
            "TablePasteNew",
            "TableSet",
            "TableMove",
            "PasteFormat",
            "PasteRich",
            "PasteRich",
            "FormatChars",
            "MakeEndnote",
            "MakeEndnote",
            "DropEndnote",
            "DropEndnote",
            "AddMemo",
            "SetMemo",
            "DropMemo",
            "InsertBox",
            "SetBox",
            "SetBox",
            "SetBox",
            "ShapePicture",
            "ShapePicture",
            "ShapePicture",
            "PictureCaption",
            "PictureCaption",
            "TableCaption",
            "SetLink",
            "SetLink",
            "AddBookmark",
            "DropBookmark",
            "MakeToc",
            "MakeToc"
        ]
    );
    assert!(file[4].as_object().unwrap().contains_key("expect"));
    // 놓을 문단은 엔진만 고른다: 화면으로 나가지 않고, 화면이 보내도 읽지 않는다.
    assert!(file[25].as_object().unwrap().get("para").is_none());
    let sent = serde_json::json!({"kind": "SetPageNumber", "section": 0, "pos": 5, "style": 0, "dash": true, "para": 3});
    let got = serde_json::from_value::<EditCmd>(sent).unwrap();
    assert_eq!(got, EditCmd::SetPageNumber { section: 0, pos: 5, style: 0, dash: true, para: None });
    let slot = serde_json::json!({"section": 0, "para": 3, "apply": "both"});
    let sent = serde_json::json!({"kind": "MakeZone", "page": 1, "which": "header", "spot": slot});
    let got = serde_json::from_value::<EditCmd>(sent).unwrap();
    assert_eq!(got, EditCmd::MakeZone { page: 1, which: MarginKind::Header, spot: None });
    let sent = serde_json::json!({"kind": "HideOnFirst", "section": 0, "which": "footer", "on": true, "para": 3});
    let got = serde_json::from_value::<EditCmd>(sent).unwrap();
    assert_eq!(got, EditCmd::HideOnFirst { section: 0, which: MarginKind::Footer, on: true, para: None });
    // 단 시각도 엔진만 적는다. 쓴 이는 빼고 보내도 된다.
    assert!(file[50].as_object().unwrap().get("time").is_none());
    let sent = serde_json::json!({"kind": "AddMemo", "start": body(1, 2), "end": body(1, 5), "text": "글", "time": 3});
    let got = serde_json::from_value::<EditCmd>(sent).unwrap();
    assert_eq!(got, EditCmd::AddMemo { start: body(1, 2), end: body(1, 5), text: "글".into(), author: String::new(), time: None });

    let cell_file = stored("text_pos_cell.json");
    assert_eq!(serde_json::to_value(cell_pos()).unwrap(), cell_file);
    let back: TextPos = serde_json::from_value(cell_file).unwrap();
    assert_eq!(back, cell_pos());
    assert_eq!(back.cell.len(), 2);

    // 결과 값도 다시 읽힌다.
    let r: EditResult = serde_json::from_value(stored("edit_result.json")).unwrap();
    assert_eq!(r, edit_result());
    let s: Selection = serde_json::from_value(stored("selection.json")).unwrap();
    assert_eq!(s, selection());
    let s: Selection = serde_json::from_value(stored("selection_zone.json")).unwrap();
    assert_eq!(s, selection_zone());
    let c: Vec<CaretAt> = serde_json::from_value(stored("caret_at.json")).unwrap();
    assert_eq!(c, caret_ats());
    let z: Vec<ZoneInfo> = serde_json::from_value(stored("zone_info.json")).unwrap();
    assert_eq!(z, zone_infos());
    // 본문의 답은 전과 같다: `zone` 키가 없고, `doc_caret`은 네모 그대로다.
    assert!(!stored("selection.json").as_object().unwrap().contains_key("zone"));
    assert!(!stored("moved.json")[0].as_object().unwrap().contains_key("zone"));
    assert_eq!(stored("caret_at.json")[0], serde_json::to_value(caret_rect()).unwrap());
    let c: Vec<Caret> = serde_json::from_value(stored("caret_zones.json")).unwrap();
    assert_eq!(c, caret_zones());
    let m: Vec<Moved> = serde_json::from_value(stored("moved.json")).unwrap();
    assert_eq!(m, moved_list());
    let f: FileReport = serde_json::from_value(stored("file_report.json")).unwrap();
    assert_eq!(f, file_report());

    // 넣을 글이 빠지거나 모르는 종류면 읽지 않는다.
    assert!(serde_json::from_str::<EditCmd>(r#"{"kind":"InsertText","at":{"section":0,"para":0,"offset":0,"cell":[]}}"#).is_err());
    assert!(serde_json::from_str::<EditCmd>(r#"{"kind":"Replace"}"#).is_err());
}

#[test]
fn ready_summary_has_edit_fields() {
    let v = stored("doc_summary_ready.json");
    let status = &v["status"];
    assert_eq!(status["state"], "ready");
    assert_eq!(status["pageCount"], 4);
    assert_eq!(status["revision"], 3);
    assert_eq!(status["editable"], serde_json::json!({"editable": false, "reason": "HWPX_NOT_READY"}));
    assert_eq!(status["save"], serde_json::json!({"state": "saved"}));
    assert_eq!(status["originalKept"], false);
    let mut keys: Vec<&str> = status.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["aiOffLost", "editable", "historyCount", "historyFailed", "originalKept", "pageCount", "revision", "save", "state"]
    );
    let back: DocSummary = serde_json::from_value(v).unwrap();
    assert_eq!(back, ready());
    // 옛 모양(pageCount만)은 더 읽히지 않는다.
    assert!(serde_json::from_str::<DocStatus>(r#"{"state":"ready","pageCount":4}"#).is_err());
}

#[test]
fn doc_summary_new_untitled_matches_contract() {
    let v = stored("doc_summary_new_untitled.json");
    assert_eq!(v["newDoc"], serde_json::json!({"untitled": true, "blank": true}));
    let back: DocSummary = serde_json::from_value(v).unwrap();
    assert_eq!(back, new_untitled());
}

#[test]
fn doc_summary_received_has_null_new_doc() {
    for f in ["doc_summary_opening.json", "doc_summary_ready.json", "doc_summary_failed.json", "doc_summary_existing.json"] {
        let v = stored(f);
        assert_eq!(v.get("newDoc"), Some(&Value::Null), "{f}");
    }
    for item in stored("doc_list.json").as_array().unwrap() {
        assert_eq!(item.get("newDoc"), Some(&Value::Null));
    }
}

#[test]
fn save_states_match_json() {
    let file = stored("save_states.json");
    assert_eq!(
        file,
        serde_json::json!([
            {"state": "saved"},
            {"state": "pending"},
            {"state": "saving"},
            {"state": "needsLocation", "reason": "READ_ONLY"},
            {"state": "problem", "reason": "VERIFY_FAILED"},
        ])
    );
    let back: Vec<SaveState> = serde_json::from_value(file).unwrap();
    assert_eq!(back, save_states());

    // 이유 이름과 문구(계획서 "이유 문구" 표).
    let reasons = [
        (SaveReason::ReadOnly, "READ_ONLY", "읽기 전용이라 그 자리에 저장할 수 없습니다. 다른 곳에 저장해 주세요."),
        (SaveReason::ChangedOnDisk, "CHANGED_ON_DISK", "다른 프로그램이 이 파일을 바꿨습니다. 덮어쓰지 않았습니다. 다른 곳에 저장해 주세요."),
        (SaveReason::TempFolder, "TEMP_FOLDER", "메일 첨부 같은 임시 폴더의 파일입니다. 남겨 둘 곳에 저장해 주세요."),
        (SaveReason::Missing, "MISSING", "파일이 옮겨졌거나 지워졌습니다. 다른 곳에 저장해 주세요."),
        (SaveReason::NoLocation, "NO_LOCATION", "저장할 곳이 정해지지 않은 문서입니다. 다른 곳에 저장해 주세요."),
        (SaveReason::VerifyFailed, "VERIFY_FAILED", "저장본을 확인하다 차이를 찾아 저장하지 않았습니다. 받은 파일은 그대로입니다."),
        (SaveReason::MergeFailed, "MERGE_FAILED", "원본을 보존하며 저장할 수 없는 변경입니다. 받은 파일은 그대로입니다."),
        (SaveReason::WriteFailed, "WRITE_FAILED", "파일을 쓰지 못했습니다. 받은 파일은 그대로입니다."),
        (SaveReason::ArchiveFailed, "ARCHIVE_FAILED", "받은 원본을 보관하지 못해 저장하지 않았습니다."),
    ];
    for (r, name, text) in reasons {
        assert_eq!(serde_json::to_value(r).unwrap(), name);
        assert_eq!(save_reason_message(r), text);
    }
    let not_editable = [
        (NotEditableReason::Distribution, "DISTRIBUTION", "배포용 문서라 고칠 수 없습니다."),
        (NotEditableReason::OldFormat, "OLD_FORMAT", "옛 형식(hwp 3.0·hml)은 보기만 됩니다. /hwpx로 저장하면 고칠 수 있는 파일이 생깁니다."),
        (NotEditableReason::HwpxNotReady, "HWPX_NOT_READY", "hwpx 문서 고치기는 다음 판에 들어갑니다. 지금은 보기만 됩니다."),
        (NotEditableReason::NotPreservable, "NOT_PRESERVABLE", "이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다."),
    ];
    for (r, name, text) in not_editable {
        assert_eq!(serde_json::to_value(r).unwrap(), name);
        assert_eq!(not_editable_message(r), text);
    }
}

/// 모든 오류 코드가 한국어 문구를 갖고(규약 오류 셋 밖은 "내부 오류"가 아니다), 계약 파일의 목록과 같다.
/// 화면 쪽은 `protocol.test.ts`의 같은 이름 시험이 같은 계약 파일을 `ERROR_CODES`와 견준다.
#[test]
fn error_codes_all_have_korean_message() {
    let hangul = |s: &str| s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    for code in ErrorCode::ALL {
        let m = CmdError::new(code).message;
        assert!(hangul(&m), "{code:?}: {m}");
        let internal = matches!(code, ErrorCode::BadArgs | ErrorCode::UnknownCommand | ErrorCode::Forbidden);
        assert_eq!(m.starts_with("내부 오류"), internal, "{code:?}: {m}");
    }
    let file = stored("error_codes.json");
    let stored: Vec<(String, String)> = file
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["code"].as_str().unwrap().to_owned(), e["message"].as_str().unwrap().to_owned()))
        .collect();
    let fresh: Vec<(String, String)> = ErrorCode::ALL
        .iter()
        .map(|c| (serde_json::to_value(c).unwrap().as_str().unwrap().to_owned(), CmdError::new(*c).message))
        .collect();
    assert_eq!(stored, fresh);
    // 첫 바퀴 P0 코드(스물하나)와 D3 코드(둘), 계획이 정한 문구.
    assert_eq!(
        &stored[40..].iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(),
        &[
            "PDF_FAILED", "PAGE_RANGE", "NO_PRINTER", "PRINT_FAILED", "NOT_UTF8", "MD_EDIT_UNSUPPORTED",
            "ODT_ENCRYPTED", "ODT_EDIT_UNSUPPORTED", "AI_NO_KEY", "AI_KEY_INVALID", "AI_OFFLINE", "AI_REFUSED",
            "AI_NOT_FOUND", "AI_TIMEOUT", "KEY_STORE_UNAVAILABLE", "NO_MIC", "REC_BUSY", "MODEL_MISSING",
            "MODEL_DOWNLOAD_FAILED", "MODEL_HASH_MISMATCH", "WIPE_BLOCKED",
            // 첫 바퀴 D3
            "AI_STALE", "AI_CANCELLED",
            // 첫 바퀴 E2
            "MODEL_UNAVAILABLE",
            // 첫 바퀴 E3
            "NO_TRANSCRIPT", "AI_BUSY",
            // 첫 바퀴 S2
            "NAME_TAKEN",
            // 두 번째 바퀴 N5
            "ZONE_UNSUPPORTED",
            // U2 자동 업데이트
            "UPDATE_OFFLINE", "UPDATE_REJECTED", "UPDATE_CANCELLED", "UPDATE_MOVE_APP", "UPDATE_FAILED", "UPDATE_BUSY",
            // 녹음 둘째 판
            "MIC_DENIED",
            // 마크다운 제목·목록(W2)
            "MD_BLOCK_KIND",
            // 맥 앱 옮기기
            "UPDATE_MOVE_DENIED",
            "BOX_TOO_TIGHT",
            "SAVE_REFUSED",
            // AI 고치기 다듬기
            "AI_LIMIT",
            "AI_TOO_LONG",
            // 인쇄의 시간 제한
            "PRINTER_SILENT", "PRINT_UNSURE",
            "AI_OFF",
            "AI_OFF_FULL",
            "AI_OFF_UNREAD",
            "CONVERT_FAILED",
            "CONVERT_STALE",
            "MD_PICTURE_UNSAVED",
            "NO_HEADINGS",
            "NO_TOC",
            "NO_FILE_PANEL",
        ]
    );
    for (code, text) in [
        (ErrorCode::PdfFailed, "PDF를 만들지 못했습니다. 파일은 그대로입니다."),
        (ErrorCode::NoPrinter, "프린터가 없습니다. PDF로 저장해 보세요."),
        (ErrorCode::MdEditUnsupported, "마크다운으로 적을 수 없는 서식입니다."),
        (ErrorCode::AiNoKey, "설정에서 API 키를 넣으세요."),
        (ErrorCode::AiKeyInvalid, "API 키를 확인하세요."),
        (ErrorCode::AiOffline, "연결할 수 없습니다. 문서는 그대로입니다."),
        (ErrorCode::AiRefused, "이 요청은 처리하지 못했습니다. 문서는 그대로입니다."),
        (ErrorCode::AiNotFound, "고칠 곳을 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요."),
        (ErrorCode::AiStale, "문서가 바뀌어 제안을 버렸습니다."),
        (ErrorCode::AiCancelled, "그만두었습니다."),
        (ErrorCode::ModelUnavailable, "음성 모델 받기는 아직 준비 중입니다."),
        (ErrorCode::NoTranscript, "받아 적은 글이 없어 요약할 수 없습니다. 음성 모델을 받은 뒤 다시 녹음해 주세요."),
        (ErrorCode::AiBusy, "앞서 보낸 요약이 아직 끝나지 않았습니다. 잠시 뒤 다시 해 주세요."),
        (
            ErrorCode::NameTaken,
            "그 이름의 파일이 이미 있습니다. 다른 이름을 적거나, 덮어쓰려면 확장자까지 적어 주세요.",
        ),
        (ErrorCode::ZoneUnsupported, "머리말·꼬리말·각주·미주 안에서는 아직 할 수 없는 일입니다. 문서는 그대로입니다."),
        (ErrorCode::BoxTooTight, "줄 간격이 좁은 글상자라, 이렇게 바꾸면 그 아래 글이 보이지 않게 됩니다. 그대로 두었습니다."),
        (ErrorCode::ConvertFailed, "다른 형식으로 바꾸지 못해 파일을 만들지 않았습니다. 이 문서는 그대로입니다."),
        (ErrorCode::ConvertStale, "그사이 문서를 고쳐서 달라지는 것을 다시 살펴봐야 합니다."),
        (ErrorCode::SaveRefused, "원본을 지키며 저장할 수 없는 고침이 있어 파일을 만들지 않았습니다. 받은 파일은 그대로입니다."),
        (
            ErrorCode::AiLimit,
            "AI 사용 한도에 닿았습니다. 잠시 뒤 다시 해 주세요. 계속되면 Claude 콘솔에서 한도와 잔액을 확인해 주세요.",
        ),
        (ErrorCode::AiTooLong, "한 번에 AI에 맡길 수 있는 양을 넘었습니다. 나눠서 다시 해 주세요."),
        (
            ErrorCode::NoFilePanel,
            "맥이 파일 창을 띄우지 못했습니다. 잠시 뒤 다시 해 보고, 그래도 안 되면 빛글을 껐다 켜 주세요. 문서는 이 창에 끌어다 놓아도 열립니다.",
        ),
        (ErrorCode::AiOff, "이 문서에서는 AI를 껐습니다. 켜려면 /ai 켜기"),
        (
            ErrorCode::AiOffFull,
            "AI를 끈 기록이 가득 차서 모든 문서에서 막았습니다. 이 문서만 켜려면 /ai 켜기, 모두 풀려면 /ai 끈 기록 비우기",
        ),
        (
            ErrorCode::AiOffUnread,
            "AI를 끈 기록을 읽을 수 없어 모든 문서에서 막았습니다. 이 문서만 켜려면 /ai 켜기, 모두 풀려면 /ai 끈 기록 비우기",
        ),
    ] {
        assert_eq!(CmdError::new(code).message, text);
    }
}

#[test]
fn error_codes_json_lists_all() {
    let file = stored("error_codes.json");
    let codes: Vec<String> = file
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["code"].as_str().unwrap().to_owned())
        .collect();
    let all: Vec<String> = ErrorCode::ALL
        .iter()
        .map(|c| serde_json::to_value(c).unwrap().as_str().unwrap().to_owned())
        .collect();
    assert_eq!(codes, all, "순서 = ErrorCode::ALL");
    // M2 새 코드 5개는 옛 코드 뒤에, T10b의 `PART_LOCKED`는 그 뒤, M3c 그림 코드 셋, M3d 코드 다섯, M3e 코드 여섯, M3g 코드 둘,
    // 그 뒤에 첫 바퀴 P0 코드 스물하나, D3 코드 둘, E2 코드 하나, E3 코드 둘, S2 코드 하나, N5 코드 하나, U2 코드 여섯, 녹음 둘째 판 코드 하나, W2 코드 하나, 맥 앱 옮기기 코드 하나, 글상자 코드 하나, 사본 저장 코드 하나, AI 한도 코드 하나, 맨 끝에 AI 보낼 양 코드 하나가 붙는다.
    // 그림 코드 셋이 끝나는 자리는 27이다(뒤에 붙는 코드 수와 무관).
    let end = 27;
    assert_eq!(
        &codes[end - 9..end],
        [
            "NOT_EDITABLE",
            "BAD_POSITION",
            "EDIT_FAILED",
            "NO_ORIGINAL",
            "WRITE_FAILED",
            "PART_LOCKED",
            "PICTURE_FORMAT",
            "PICTURE_TOO_LARGE",
            "PICTURE_UNRENDERABLE"
        ]
    );
    assert_eq!(codes[17], "FORBIDDEN", "옛 코드 순서는 그대로");
    let messages = [
        (ErrorCode::NotEditable, "이 문서는 아직 고칠 수 없습니다."),
        (ErrorCode::BadPosition, "커서 위치가 맞지 않습니다. 문서를 다시 눌러 주세요."),
        (ErrorCode::EditFailed, "이 고침을 적용하지 못했습니다. 문서는 고치기 전 그대로입니다."),
        (ErrorCode::NoOriginal, "받은 원본을 보관함에서 찾을 수 없습니다."),
        (ErrorCode::WriteFailed, "파일을 쓰지 못했습니다. 디스크 공간과 권한을 확인해 주세요."),
        (
            ErrorCode::PartLocked,
            "이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.",
        ),
    ];
    for (code, text) in messages {
        assert_eq!(CmdError::new(code).message, text);
    }
}

#[test]
fn find_result_matches_json() {
    let file = stored("find_result.json");
    let v: FindResult = serde_json::from_value(file.clone()).unwrap();
    assert_eq!((v.total, v.truncated, v.matches.len()), (2501, true, 1));
    assert_eq!(v.matches[0].last_page, Some(0));
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    assert_eq!(v, find_result());
}

#[test]
fn slots_match_json() {
    let file = stored("doc_slot.json");
    let v: Vec<SlotAt> = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, slot_stops());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    let a: SlotArgs = serde_json::from_str(r#"{"docId":"d1","from":null,"dir":-1,"empty":true,"enter":false}"#).unwrap();
    assert_eq!(a, SlotArgs { doc_id: "d1".into(), from: None, start: None, dir: -1, empty: true, enter: false });
    let p = r#"{"section":0,"para":3,"offset":4,"cell":[]}"#;
    let a: SlotArgs = serde_json::from_str(&format!(r#"{{"docId":"d1","from":{p},"start":{p},"dir":1,"empty":false,"enter":true}}"#)).unwrap();
    assert_eq!(a.start, a.from);
    assert_eq!(a.start.unwrap().offset, 4);
    assert!(serde_json::from_str::<SlotArgs>(r#"{"docId":"d1","from":null,"empty":true,"enter":true}"#).is_err());
    assert!(serde_json::from_str::<SlotArgs>(r#"{"docId":"d1","from":null,"dir":1,"empty":true}"#).is_err());
}

#[test]
fn source_matches_json() {
    let file = stored("doc_source.json");
    let v: DocSource = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, doc_source());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
}

#[test]
fn dues_match_json() {
    let file = stored("doc_dues.json");
    let v: DocDues = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, doc_dues());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
}

#[test]
fn forms_match_json() {
    let file = stored("form_sheet.json");
    let v: FormSheet = serde_json::from_value(file.clone()).unwrap();
    assert_eq!((&v, serde_json::to_value(&v).unwrap()), (&form_sheet(), file));
    let file = stored("form_filled.json");
    let v: FormFilled = serde_json::from_value(file.clone()).unwrap();
    assert_eq!((&v, serde_json::to_value(&v).unwrap()), (&form_filled(), file));
}

#[test]
fn briefs_match_json() {
    let file = stored("doc_brief.json");
    let v: Vec<DocBrief> = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, doc_briefs());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
}

#[test]
fn memos_and_links_match_json() {
    let file = stored("doc_memos.json");
    let v: DocMemos = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, doc_memos());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    // 갈 수 없는 자리여도 키는 있다.
    assert!(file["memos"][1]["start"].is_null() && file["memos"][1].get("page").is_some());
    let file = stored("doc_bookmarks.json");
    let v: DocBookmarks = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, doc_bookmarks());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    // 고칠 수 있으면 `fixed`가 아예 없고, 갈 수 없어도 자리의 키는 있다.
    assert!(file["bookmarks"][0].get("fixed").is_none() && file["bookmarks"][2]["at"].is_null());
    let file = stored("links.json");
    let v: Vec<LinkAt> = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, links());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    for l in links() {
        // 책갈피의 자리는 문서를 보고 붙인다.
        assert_eq!(LinkAt { to: l.to.clone(), ..bitgeul_core::link::describe(l.address.clone()) }, l);
    }
}

#[test]
fn check_result_matches_json() {
    let file = stored("check_result.json");
    let v: CheckResult = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, check_result());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    // 고칠 글이 없어도 키는 있다. 규칙 이름은 화면의 글귀표가 쓴다.
    assert!(file["findings"][1]["fix"].is_null());
    let names: Vec<_> = [Rule::Date, Rule::Weekday, Rule::Time, Rule::Item, Rule::Attach, Rule::End]
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    assert_eq!(names, ["date", "weekday", "time", "item", "attach", "end"]);
}

#[test]
fn find_rects_matches_json() {
    let file = stored("find_rects.json");
    let v: FindRects = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v.rects[0].len(), 2);
    assert!(v.rects[1].is_empty());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    let r = FindRange { start: body(1, 0), end: body(1, 2) };
    let back: FindRange = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
    assert_eq!(back, r);
}

#[test]
fn find_args_shapes() {
    let a: FindRectsArgs = serde_json::from_str(r#"{"docId":"d1","ranges":[]}"#).unwrap();
    assert!(a.ranges.is_empty());
    assert!(serde_json::from_str::<FindArgs>(r#"{"docId":"d1"}"#).is_err());
    let f: FindArgs = serde_json::from_str(r#"{"docId":"d1","query":"시험"}"#).unwrap();
    assert_eq!((f.query.as_str(), f.options, f.skip), ("시험", FindOptions::default(), 0));
    let f: FindArgs = serde_json::from_str(r#"{"docId":"d1","query":"시험","skip":2000}"#).unwrap();
    assert_eq!(f.skip, 2000);
    // 켠 것만 보낸다.
    let f: FindArgs = serde_json::from_str(r#"{"docId":"d1","query":"시험","options":{"ignoreSpace":true,"wholeWord":true}}"#).unwrap();
    assert_eq!(f.options, FindOptions { ignore_space: true, match_case: false, whole_word: true });
    assert_eq!(a.pages, None);
    let a: FindRectsArgs = serde_json::from_str(r#"{"docId":"d1","ranges":[],"pages":[3,6]}"#).unwrap();
    assert_eq!(a.pages, Some((3, 6)));
}

#[test]
fn find_zones_match_json() {
    let file = stored("find_zones.json");
    let v: Vec<FindMatch> = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, find_zones());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    let names: Vec<_> = v.iter().map(|m| serde_json::to_value(m.zone).unwrap()).collect();
    assert_eq!(names, ["header", "footer", "footnote", "endnote", "textBox", "caption"]);
    assert_eq!((file[0]["hidden"].clone(), file[1].get("hidden")), (true.into(), None));
}

/// 커서를 지키는 묶음은 커서를 함께 보내고(`doc_edit`·`doc_undo`·`doc_redo`), 답에 `heldCaret`이 있다.
#[test]
fn held_caret_shapes() {
    let spot = r#"{"pos":{"section":0,"para":4,"offset":3,"cell":[]},"after":1}"#;
    let a: EditArgs = serde_json::from_str(&format!(r#"{{"docId":"d1","cmds":[],"caret":{spot}}}"#)).unwrap();
    let u: UndoArgs = serde_json::from_str(&format!(r#"{{"docId":"d1","caret":{spot}}}"#)).unwrap();
    assert_eq!(a.caret, u.caret);
    assert_eq!(a.caret.map(|c| (c.pos, c.after)), Some((body(4, 3), Some(1))));
    assert_eq!(serde_json::from_str::<UndoArgs>(r#"{"docId":"d1"}"#).unwrap().caret, None);
    let held = serde_json::to_value(EditResult { held_caret: true, ..edit_result() }).unwrap();
    assert_eq!(held["heldCaret"], true);
    assert!(stored("edit_result.json").get("heldCaret").is_none());
}

/// 누름틀 안에 이어 넣은 줄이 있을 때만 `joined`와 `ran`이 있다.
#[test]
fn joined_lines_are_told() {
    let r = stored("edit_result_joined.json");
    assert_eq!((&r["joined"], r["ran"].as_array().map(Vec::len)), (&Value::from(1), Some(4)));
    assert_eq!(serde_json::from_value::<EditResult>(r).unwrap(), edit_result_joined());
    let plain = stored("edit_result.json");
    assert!(plain.get("joined").is_none() && plain.get("ran").is_none());
}

/// 되돌리기 기록에서 사라진 것이 있을 때만 `forgot`이 있다.
#[test]
fn forgotten_undos_are_told() {
    let r = serde_json::to_value(EditResult { forgot: 3, ..edit_result() }).unwrap();
    assert_eq!(r["forgot"], 3);
    assert!(stored("edit_result.json").get("forgot").is_none());
}

#[test]
fn picture_cmds_roundtrip() {
    let cmds: Vec<EditCmd> = serde_json::from_value(stored("edit_cmds.json")).unwrap();
    assert!(cmds
        .iter()
        .any(|c| matches!(c, EditCmd::InsertPicture { width: None, placement: Placement::Inline, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::SetPicture { dx: 750, dy: -1500, natural: false, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::DeletePicture { .. })));
    assert_eq!(serde_json::to_value(&cmds).unwrap(), stored("edit_cmds.json"));
    // placement가 없는 SetPicture는 읽지 않는다(null은 되고 키가 없으면 안 된다는 뜻은 아니다: Option은 없어도 읽힌다).
    let none: EditCmd = serde_json::from_str(
        r#"{"kind":"SetPicture","target":{"section":0,"para":0,"cell":[],"control":0},"width":null,"height":null,"natural":true,"dx":0,"dy":0}"#,
    )
    .unwrap();
    assert!(matches!(none, EditCmd::SetPicture { placement: None, natural: true, .. }));
}

#[test]
fn page_pictures_matches_json() {
    let file = stored("page_pictures.json");
    let v: PagePictures = serde_json::from_value(file.clone()).unwrap();
    let it = &v.pages[0].pictures[0];
    assert_eq!(it.placement, Placement::Wrap);
    assert_eq!(it.natural, Some([640, 480]));
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    assert_eq!(v, page_pictures());
    let i: PicInfo = serde_json::from_value(stored("pic_info.json")).unwrap();
    assert_eq!(i, pic_info());
    let r: PickedPictures = serde_json::from_value(stored("picked_pictures.json")).unwrap();
    assert_eq!(r, picked_pictures());
}

#[test]
fn edit_result_has_picture_key() {
    let file = stored("edit_result.json");
    assert!(file.as_object().unwrap().contains_key("picture"), "picture 키는 늘 있다");
    assert!(file["picture"].is_null());
    let mut with = edit_result();
    with.picture = Some(pic_ref());
    let v = serde_json::to_value(&with).unwrap();
    assert_eq!(v["picture"], serde_json::json!({"section":0,"para":3,"cell":[],"control":0}));
    let back: EditResult = serde_json::from_value(v).unwrap();
    assert_eq!(back, with);
}

#[test]
fn error_codes_include_pictures() {
    // 그림 코드 셋은 M3d 코드 다섯이 뒤에 붙은 뒤에도 같은 자리(24~26)에 있다.
    assert_eq!(&ErrorCode::ALL[24..27], [ErrorCode::PictureFormat, ErrorCode::PictureTooLarge, ErrorCode::PictureUnrenderable]);
    assert_eq!(
        CmdError::new(ErrorCode::PictureFormat).message,
        "이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다."
    );
    assert_eq!(CmdError::new(ErrorCode::PictureTooLarge).message, "그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.");
    assert_eq!(
        CmdError::new(ErrorCode::PictureUnrenderable).message,
        "이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다."
    );
    assert_eq!(serde_json::to_value(ErrorCode::PictureFormat).unwrap(), "PICTURE_FORMAT");
    assert_eq!(serde_json::to_value(ErrorCode::PictureTooLarge).unwrap(), "PICTURE_TOO_LARGE");
    assert_eq!(serde_json::to_value(ErrorCode::PictureUnrenderable).unwrap(), "PICTURE_UNRENDERABLE");
}

#[test]
fn pic_put_args_shape() {
    assert!(serde_json::from_str::<PicPutArgs>(r#"{"docId":"d1"}"#).is_err());
    let a: PicPutArgs = serde_json::from_str(r#"{"docId":"d1","dataB64":"iVA="}"#).unwrap();
    assert_eq!((a.doc_id.as_str(), a.data_b64.as_str()), ("d1", "iVA="));
    let p: PicturesArgs = serde_json::from_str(r#"{"docId":"d1","pages":[0,1]}"#).unwrap();
    assert_eq!(p.pages, [0, 1]);
    assert!(serde_json::from_str::<PicturesArgs>(r#"{"docId":"d1"}"#).is_err());
}

#[test]
fn format_cmds_roundtrip() {
    let cmds: Vec<EditCmd> = serde_json::from_value(stored("edit_cmds.json")).unwrap();
    assert!(cmds.iter().any(|c| matches!(
        c,
        EditCmd::FormatChars { props: CharProps { bold: Some(true), size: None, .. }, .. }
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        EditCmd::FormatParas {
            props: ParaProps { line_spacing: Some(LineSpacing::Fixed(2000)), head: Some(HeadSet::Bullet(1)), .. },
            ..
        }
    )));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::ApplyStyle { style: 2, .. })));
    assert_eq!(serde_json::to_value(&cmds).unwrap(), stored("edit_cmds.json"));
    // 규약의 값 모양: 태그 kind·value, 낱말은 camelCase.
    let file = stored("edit_cmds.json");
    let paras = &file[9];
    assert_eq!(paras["props"]["align"], "center");
    assert_eq!(paras["props"]["lineSpacing"], serde_json::json!({"kind":"fixed","value":2000}));
    assert_eq!(paras["props"]["head"], serde_json::json!({"kind":"bullet","value":1}));
    assert_eq!(serde_json::to_value(HeadSet::Off).unwrap(), serde_json::json!({"kind":"off"}));
    assert_eq!(serde_json::to_value(LineSpacingVal::Other).unwrap(), serde_json::json!({"kind":"other"}));
    // 스타일 번호가 빠지면 읽지 않는다.
    assert!(serde_json::from_str::<EditCmd>(
        r#"{"kind":"ApplyStyle","start":{"section":0,"para":0,"offset":0,"cell":[]},"end":{"section":0,"para":0,"offset":0,"cell":[]}}"#
    )
    .is_err());
}

#[test]
fn page_setup_matches_json() {
    let file = stored("page_setup.json");
    assert_eq!(serde_json::to_value(page_setup()).unwrap(), file);
    let v: PageSetup = serde_json::from_value(file).unwrap();
    assert_eq!(v, page_setup());
    // 인자는 구역이 아니라 쪽이다(`doc_page_number`와 같다).
    let a: PageArgs = serde_json::from_str(r#"{"docId":"d1","page":1}"#).unwrap();
    assert_eq!(a, PageArgs { doc_id: "d1".into(), page: 1 });
    assert!(serde_json::from_str::<PageArgs>(r#"{"docId":"d1","section":1}"#).is_err());
    // 여백이 하나라도 빠지면 읽지 않는다. 음수는 읽고 나서 `BAD_ARGS`로 거절한다.
    let set = edit_cmds().into_iter().find(|c| matches!(c, EditCmd::SetPage { .. })).unwrap();
    let mut cmd = serde_json::to_value(set).unwrap();
    cmd["margins"]["gutter"] = serde_json::json!(-1);
    assert!(serde_json::from_value::<EditCmd>(cmd.clone()).is_ok());
    cmd["margins"].as_object_mut().unwrap().remove("gutter");
    assert!(serde_json::from_value::<EditCmd>(cmd).is_err());
}

#[test]
fn format_state_pen_matches_json() {
    let file = stored("format_state_pen.json");
    let yes = serde_json::json!(true);
    assert_eq!((&file["shadeRun"], &file["penMark"], &file["noStyle"]), (&serde_json::json!([2, 5]), &yes, &yes));
    assert_eq!(serde_json::from_value::<FormatState>(file).unwrap(), format_state_pen());
}

#[test]
fn format_state_matches_json() {
    let file = stored("format_state.json");
    let v: FormatState = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v.chars.bold, None);
    assert!(v.chars_first.bold);
    assert_eq!(v.paras.line_spacing, Some(LineSpacingVal::Percent(160)));
    assert_eq!(v, format_state());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    // 섞인 값은 null로 가고 키는 늘 있다.
    assert!(file["chars"].as_object().unwrap().contains_key("bold"));
    assert!(file["chars"]["bold"].is_null());
}

#[test]
fn doc_catalog_matches_json() {
    let file = stored("doc_catalog.json");
    let v: DocCatalog = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(v, doc_catalog());
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    assert!(file.as_object().unwrap().contains_key("fontAddable"));
    assert!(file["bullet"].is_null());
    assert_eq!(file["numbering"], 1);
}

#[test]
fn edit_result_has_skipped_key() {
    let file = stored("edit_result.json");
    assert!(file.as_object().unwrap().contains_key("skipped"), "skipped 키는 늘 있다");
    assert_eq!(file["skipped"], 0);
    let mut no_key = file.clone();
    no_key.as_object_mut().unwrap().remove("skipped");
    assert!(serde_json::from_value::<EditResult>(no_key).is_err(), "skipped 없으면 풀기 실패");
    let mut with = edit_result();
    with.skipped = 3;
    let back: EditResult = serde_json::from_value(serde_json::to_value(&with).unwrap()).unwrap();
    assert_eq!(back.skipped, 3);
}

#[test]
fn edit_result_leaves_out_the_keys_of_empty_lists() {
    let none = EditResult { left_out: vec![], shifts: vec![], ..edit_result() };
    let json = serde_json::to_value(&none).unwrap();
    assert!(!json.as_object().unwrap().contains_key("leftOut"));
    assert!(!json.as_object().unwrap().contains_key("shifts"));
    assert_eq!(serde_json::from_value::<EditResult>(json).unwrap(), none);
}

#[test]
fn error_codes_include_format() {
    assert_eq!(ErrorCode::ALL.len(), 92);
    assert_eq!(CmdError::new(ErrorCode::StyleNotFound).message, "그런 스타일이 없습니다. 목록에서 골라 주세요.");
    assert_eq!(CmdError::new(ErrorCode::FontNotFound).message, "그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.");
    assert_eq!(
        CmdError::new(ErrorCode::FontNotAllowed).message,
        "이 문서에서는 글꼴을 바꿀 수 없습니다. 글꼴을 바꾸면 원본 서식대로 저장할 수 없기 때문입니다."
    );
    assert_eq!(CmdError::new(ErrorCode::NoBullet).message, "이 문서에는 글머리표 모양이 없습니다.");
    assert_eq!(CmdError::new(ErrorCode::NoNumbering).message, "이 문서에는 번호 모양이 없습니다.");
    for (code, name) in [
        (ErrorCode::FontNotFound, "FONT_NOT_FOUND"),
        (ErrorCode::FontNotAllowed, "FONT_NOT_ALLOWED"),
        (ErrorCode::NoBullet, "NO_BULLET"),
        (ErrorCode::NoNumbering, "NO_NUMBERING"),
        (ErrorCode::StyleNotFound, "STYLE_NOT_FOUND"),
    ] {
        assert_eq!(serde_json::to_value(code).unwrap(), name);
    }
}

#[test]
fn format_args_shapes() {
    let a: FormatArgs = serde_json::from_str(
        r#"{"docId":"d1","start":{"section":0,"para":1,"offset":0,"cell":[]},"end":{"section":0,"para":1,"offset":2,"cell":[]}}"#,
    )
    .unwrap();
    assert_eq!((a.doc_id.as_str(), a.end.offset), ("d1", 2));
    assert!(serde_json::from_str::<FormatArgs>(r#"{"docId":"d1"}"#).is_err());
    let c: CatalogArgs = serde_json::from_str(r#"{"docId":"d2"}"#).unwrap();
    assert_eq!(c.doc_id, "d2");
    assert!(serde_json::from_str::<CatalogArgs>(r#"{}"#).is_err());
}

#[test]
fn doc_tables_matches_json() {
    let file = stored("doc_tables.json");
    let v: DocTables = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(serde_json::to_value(&v).unwrap(), file);
    assert_eq!(v, doc_tables());
    let c = &v.pages[0].tables[0].cells[0];
    assert_eq!((c.row_span, c.col_span), (1, 1));
    assert!(file["pages"][0]["tables"][0].as_object().unwrap().contains_key("placeW"));
    assert!(file["pages"][0]["tables"][0]["cells"][0].as_object().unwrap().contains_key("minW"));
    let a: TablesArgs = serde_json::from_str(r#"{"docId":"d1","pages":[0,2]}"#).unwrap();
    assert_eq!((a.doc_id.as_str(), a.pages.as_slice()), ("d1", [0u32, 2].as_slice()));
    assert!(serde_json::from_str::<TablesArgs>(r#"{"docId":"d1"}"#).is_err());
}

#[test]
fn table_cmds_in_contract_file() {
    let cmds: Vec<EditCmd> = serde_json::from_value(stored("edit_cmds.json")).unwrap();
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::TableSplit { into: None, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::TableSplit { into: Some([2, 1]), .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::TableFill { color: None, .. })));
    let file = stored("edit_cmds.json");
    let split = file.as_array().unwrap().iter().find(|c| c["kind"] == "TableSplit").unwrap();
    assert!(split["into"].is_null(), "into None은 null로 나간다");
    let border = file.as_array().unwrap().iter().find(|c| c["kind"] == "TableBorder").unwrap();
    assert_eq!(border["border"], "outside");
    assert_eq!(serde_json::to_value(BorderKind::All).unwrap(), "all");
    assert_eq!(serde_json::to_value(BorderKind::None).unwrap(), "none");
}

#[test]
fn edit_result_has_cells_key() {
    let file = stored("edit_result.json");
    assert!(file.as_object().unwrap().contains_key("cells"), "cells 키는 늘 있다");
    assert!(file["cells"].is_null());
    let mut with = edit_result();
    with.cells = Some(CellSel { table: tbl_ref(), range: tbl_range() });
    let v = serde_json::to_value(&with).unwrap();
    assert_eq!(
        v["cells"],
        serde_json::json!({"table":{"section":0,"para":3,"cell":[],"control":0},"range":{"top":0,"left":1,"bottom":1,"right":2}})
    );
    let back: EditResult = serde_json::from_value(v).unwrap();
    assert_eq!(back, with);
}

#[test]
fn error_codes_include_tables() {
    assert_eq!(ErrorCode::ALL.len(), 92);
    for (code, name, msg) in [
        (ErrorCode::CellsNotRect, "CELLS_NOT_RECT", "네모 모양으로 고른 칸만 합칠 수 있습니다."),
        (ErrorCode::LastRow, "LAST_ROW", "표의 줄을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요."),
        (ErrorCode::LastCol, "LAST_COL", "표의 칸을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요."),
        (ErrorCode::TableSize, "TABLE_SIZE", "표는 1x1부터 200x20까지 만들 수 있습니다."),
        (ErrorCode::TableTooNarrow, "TABLE_TOO_NARROW", "칸이 너무 좁아져서 할 수 없습니다."),
        (ErrorCode::SideEffectLocked, "SIDE_EFFECT_LOCKED", "고칠 수 없는 다른 곳이 함께 바뀌어 그대로 두었습니다."),
    ] {
        assert_eq!(serde_json::to_value(code).unwrap(), name);
        assert_eq!(CmdError::new(code).message, msg);
    }
}

#[test]
fn ready_status_has_history_fields() {
    let v = stored("doc_summary_ready.json");
    assert_eq!(v["status"]["historyCount"], 0);
    assert_eq!(v["status"]["historyFailed"], false);
    for f in ["doc_summary_existing.json", "doc_summary_new_untitled.json"] {
        let v = stored(f);
        assert_eq!(v["status"]["historyCount"], 0, "{f}");
        assert_eq!(v["status"]["historyFailed"], false, "{f}");
    }
    for item in stored("doc_list.json").as_array().unwrap() {
        if item["status"]["state"] == "ready" {
            assert_eq!(item["status"]["historyCount"], 0);
            assert_eq!(item["status"]["historyFailed"], false);
        }
    }
    // 두 칸 중 하나라도 빠진 옛 모양은 더 읽히지 않는다.
    let old = r#"{"state":"ready","pageCount":4,"revision":0,"editable":{"editable":true,"reason":null},"save":{"state":"saved"},"originalKept":false}"#;
    assert!(serde_json::from_str::<DocStatus>(old).is_err());
}

#[test]
fn history_list_matches_contract() {
    let v = stored("history_list.json");
    assert_eq!(
        v,
        serde_json::json!({
            "docId": "d1",
            "entries": [
                {"version": 3, "atMs": 1_765_843_200_000u64, "size": 123_456, "sources": ["typed", "replace"],
                 "original": false, "readable": true, "current": true},
                {"version": 0, "atMs": 1_765_000_000_000u64, "size": 98_304, "sources": [],
                 "original": true, "readable": true, "current": false},
            ]
        })
    );
    let back: HistoryList = serde_json::from_value(v).unwrap();
    assert_eq!(back, history_list());
}

#[test]
fn rec_audio_matches_contract() {
    let v = stored("rec_audio.json");
    assert_eq!(v["fromMs"], 1500);
    assert_eq!(v["totalMs"], 9000);
    let back: AudioChunk = serde_json::from_value(v).unwrap();
    assert_eq!(back, rec_audio());
}

#[test]
fn rec_edited_matches_contract() {
    let v = stored("rec_edited.json");
    assert_eq!(v["word"]["count"], 2);
    assert_eq!(v["undo"][0]["was"], v["lines"][1]["text"]);
    let back: RecEdited = serde_json::from_value(v).unwrap();
    assert_eq!(back, rec_edited());
}

#[test]
fn history_svg_matches_contract() {
    let v = stored("history_svg.json");
    assert_eq!(v["pageCount"], 2);
    assert_eq!(v["version"], 3);
    let back: HistorySvg = serde_json::from_value(v).unwrap();
    assert_eq!(back, history_svg());
}

#[test]
fn history_count_matches_contract() {
    let v = stored("history_count.json");
    assert_eq!(v["count"], 3);
    let back: HistoryCount = serde_json::from_value(v).unwrap();
    assert_eq!(back, history_count());
    // 셀 수 없으면 칸이 빠지지 않고 null이다.
    let none = HistoryCount { count: None, ..history_count() };
    assert_eq!(serde_json::to_value(&none).unwrap()["count"], serde_json::Value::Null);
}

#[test]
fn history_diff_matches_contract() {
    let v = stored("history_diff.json");
    assert_eq!(v["tooMany"], false);
    assert_eq!(v["marks"].as_array().unwrap().len(), 1);
    assert_eq!(v["marks"][0]["kind"], "changed");
    assert_eq!(v["marks"][0]["at"], serde_json::json!({"section":0,"para":2,"offset":0,"cell":[]}));
    let back: HistoryDiff = serde_json::from_value(v).unwrap();
    assert_eq!(back, history_diff());
}

#[test]
fn history_restored_matches_contract() {
    let v = stored("history_restored.json");
    assert_eq!(v["before"], 4);
    assert_eq!(v["targetAtMs"], 1_765_843_200_000u64);
    assert_eq!(v["summary"]["docId"], "d1");
    let back: HistoryRestored = serde_json::from_value(v).unwrap();
    assert_eq!(back, history_restored());
}

#[test]
fn error_codes_has_40_in_order() {
    assert_eq!(ErrorCode::ALL.len(), 92);
    assert_eq!(ErrorCode::ALL[37], ErrorCode::SideEffectLocked);
    assert_eq!(ErrorCode::ALL[38], ErrorCode::HistoryUnreadable);
    assert_eq!(ErrorCode::ALL[39], ErrorCode::RestoreBlocked);
    for (code, name, msg) in [
        (ErrorCode::HistoryUnreadable, "HISTORY_UNREADABLE", "이 모습은 읽을 수 없습니다."),
        (
            ErrorCode::RestoreBlocked,
            "RESTORE_BLOCKED",
            "저장할 수 없는 상태라 돌아가지 않았습니다. 저장 상태를 먼저 확인해 주세요.",
        ),
    ] {
        assert_eq!(serde_json::to_value(code).unwrap(), name);
        assert_eq!(CmdError::new(code).message, msg);
    }
}

#[test]
fn history_source_serializes_lowercase() {
    assert_eq!(serde_json::to_string(&HistorySource::Replace).unwrap(), "\"replace\"");
    for (s, name) in [
        (HistorySource::Typed, "typed"),
        (HistorySource::Replace, "replace"),
        (HistorySource::Restore, "restore"),
        (HistorySource::Revert, "revert"),
        (HistorySource::Ai, "ai"),
        (HistorySource::Check, "check"),
    ] {
        assert_eq!(serde_json::to_value(s).unwrap(), name);
    }
    assert!(serde_json::from_str::<HistorySource>("\"x\"").is_err());
}

#[test]
fn history_args_shapes() {
    let a: HistoryArgs = serde_json::from_str(r#"{"docId":"d1","version":3}"#).unwrap();
    assert_eq!((a.doc_id.as_str(), a.version), ("d1", 3));
    let p: HistoryPageArgs = serde_json::from_str(r#"{"docId":"d1","version":0,"page":2}"#).unwrap();
    assert_eq!((p.doc_id.as_str(), p.version, p.page), ("d1", 0, 2));
    assert!(serde_json::from_str::<HistoryArgs>(r#"{"docId":"d1"}"#).is_err());
}
