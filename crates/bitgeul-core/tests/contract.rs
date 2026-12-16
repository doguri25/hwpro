//! 화면부와의 계약. 대표 값을 JSON으로 만들어 `tests/contract/*.json`과 비교한다.
//! `ui/src/lib/protocol.test.ts`가 같은 파일들을 읽어 타입 가드로 통과시킨다.
//! 규약을 바꾸려면 `UPDATE_CONTRACT=1 cargo test -p bitgeul-core --test contract`로 파일을 다시 쓴다.

use std::path::PathBuf;

use bitgeul_core::protocol::{
    not_editable_message, save_reason_message, Caret, CaretRect, CellStep, CmdError, DocFormat,
    DocStatus, DocSummary, EditCmd, EditResult, Editability, ErrorCode, FileReport, FindArgs,
    FindMatch, FindRange, FindRects, FindRectsArgs, FindResult, Moved,
    NotEditableReason, OpenStage, PageBox, PagePics, PagePictures, PageSvg, PagesInfo, PicFormat,
    PicInfo, PicItem, PicPutArgs, PicPutFailure, PicPutResult, PicRef, PicturesArgs, Placement,
    SaveReason, SaveState, SelRect, Selection, TextPos,
};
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
fn existing() -> DocSummary {
    summary("공문.hwpx", Some(DocFormat::Hwpx), ready_status(), true)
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
    ]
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
            }],
        }],
    }
}
fn pic_put_result() -> PicPutResult {
    PicPutResult {
        put: vec![pic_info()],
        failed: vec![PicPutFailure { name: "그림.webp".into(), code: ErrorCode::PictureFormat }],
    }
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
        }],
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
        caret: Caret { pos: cell_pos(), rect: Some(caret_rect()) },
        page_count: 2,
        picture: None,
    }
}
fn selection() -> Selection {
    Selection {
        anchor: body(1, 0),
        focus: body(2, 4),
        rects: vec![
            SelRect { page: 0, x: 75.5, y: 100.0, width: 600.25, height: 18.5 },
            SelRect { page: 0, x: 75.5, y: 118.5, width: 40.0, height: 18.5 },
        ],
    }
}
fn moved_list() -> Vec<Moved> {
    vec![
        Moved { pos: body(2, 5), rect: Some(caret_rect()), preferred_x: Some(96.5) },
        Moved { pos: body(0, 0), rect: None, preferred_x: None },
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

fn cases() -> Vec<(&'static str, String)> {
    let j = |v: &dyn ErasedSer| v.json();
    vec![
        ("doc_summary_opening.json", j(&opening())),
        ("doc_summary_ready.json", j(&ready())),
        ("doc_summary_failed.json", j(&failed())),
        ("doc_summary_existing.json", j(&existing())),
        (
            "pages_info.json",
            j(&PagesInfo {
                doc_id: "d1".into(),
                page_count: 2,
                pages: vec![
                    PageBox { index: 0, width: 793.7, height: 1122.5, page_number: 1 },
                    PageBox { index: 1, width: 793.7, height: 1122.5, page_number: 2 },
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
        ("edit_cmds.json", j(&edit_cmds())),
        ("find_result.json", j(&find_result())),
        ("find_rects.json", j(&find_rects())),
        ("text_pos_cell.json", j(&cell_pos())),
        ("edit_result.json", j(&edit_result())),
        ("pic_info.json", j(&pic_info())),
        ("page_pictures.json", j(&page_pictures())),
        ("pic_put_result.json", j(&pic_put_result())),
        ("selection.json", j(&selection())),
        ("moved.json", j(&moved_list())),
        ("save_states.json", j(&save_states())),
        ("file_report.json", j(&file_report())),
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
            "DeletePicture"
        ]
    );
    assert!(file[4].as_object().unwrap().contains_key("expect"));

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
    assert_eq!(keys, ["editable", "originalKept", "pageCount", "revision", "save", "state"]);
    let back: DocSummary = serde_json::from_value(v).unwrap();
    assert_eq!(back, ready());
    // 옛 모양(pageCount만)은 더 읽히지 않는다.
    assert!(serde_json::from_str::<DocStatus>(r#"{"state":"ready","pageCount":4}"#).is_err());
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
        (NotEditableReason::OldFormat, "OLD_FORMAT", "이 형식(hwp 3.0·hml)은 아직 고칠 수 없습니다. 보기만 됩니다."),
        (NotEditableReason::HwpxNotReady, "HWPX_NOT_READY", "hwpx 문서 고치기는 다음 판에 들어갑니다. 지금은 보기만 됩니다."),
        (NotEditableReason::NotPreservable, "NOT_PRESERVABLE", "이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다."),
    ];
    for (r, name, text) in not_editable {
        assert_eq!(serde_json::to_value(r).unwrap(), name);
        assert_eq!(not_editable_message(r), text);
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
    // M2 새 코드 5개는 옛 코드 뒤에, T10b의 `PART_LOCKED`는 그 뒤, M3c 그림 코드 셋은 맨 끝에 붙는다.
    assert_eq!(
        &codes[codes.len() - 9..],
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
    assert_eq!(f.query, "시험");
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
    let r: PicPutResult = serde_json::from_value(stored("pic_put_result.json")).unwrap();
    assert_eq!(r, pic_put_result());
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
    assert_eq!(ErrorCode::ALL.len(), 27);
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
