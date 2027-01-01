//! 화면부와 주고받는 규약 타입. 계획서 "명령 규약" 절의 Rust 타입을 그대로 옮긴다.
//! T1이 엔진 타입을, T5가 문서 관리자가 쓰는 타입(`DocSummary`, `DocStatus`, `CmdError::new`)을 넣었다.
//! T8이 명령 인자 타입(`DocArgs`, `PageArgs`, `OpenPathArgs`)과 결과 타입(`PagesInfo`, `PageSvg`)을 더했다.
//! M2 T1이 편집·저장 타입(M2 계획서 "명령 규약" 절)과 새 오류 코드·이유 문구를 더했다.
//! 이름이나 직렬화 모양을 바꾸려면 계획서와 `ui/src/lib/protocol.ts`를 함께 바꾼다.

use serde::{Deserialize, Serialize};

use crate::engine::{Brush, Cells, Rich};

/// 문서 형식. 열기 전이나 실패했을 때는 화면부에 `null`로 간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocFormat {
    Hwp,
    Hwpx,
    Hwp3,
    Hml,
    /// 마크다운(.md·.markdown, 첫 바퀴 C3). 확장자로 고르고 화면에는 `"md"`로 간다.
    #[serde(rename = "md")]
    Markdown,
    /// ODT(.odt, 첫 바퀴 F3). 확장자로 고르고 화면에는 `"odt"`로 간다.
    Odt,
}

/// 쪽 하나의 크기와 번호. 크기는 px@96dpi.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBox {
    /// 문서 처음부터 센 쪽 순번(0부터).
    pub index: u32,
    pub width: f32,
    pub height: f32,
    /// 문서가 매기는 쪽 번호("새 번호로 시작"을 반영). 순번+1과 다를 수 있다.
    pub page_number: u32,
    /// 아래 여백(꼬리말 자리)이 시작하는 y. 본문은 이 위에서 끝난다(N2). 모르면 `height`.
    pub footer_top: f32,
    /// 위 여백(머리말 자리)이 끝나는 y. 본문은 이 아래에서 시작한다(N5). 모르면 0.
    pub header_bottom: f32,
}

/// 오류 종류. 화면부에는 `"NOT_FOUND"`처럼 간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    // 열기
    NotFound,
    ReadFailed,
    TooLarge,
    EmptyFile,
    UnsupportedFormat,
    Encrypted,
    DrmProtected,
    Distribution,
    Corrupt,
    // 실행 중
    EnginePanic,
    RenderFailed,
    PageOutOfRange,
    UnknownDoc,
    NotReady,
    EngineGone,
    // 규약
    BadArgs,
    UnknownCommand,
    Forbidden,
    // 편집·저장(M2)
    NotEditable,
    BadPosition,
    EditFailed,
    NoOriginal,
    WriteFailed,
    /// 고치려는 문단이 잠김(rhwp가 원본 서식대로 다시 쓰지 못하는 단위). 문서의 다른 부분은 고칠 수 있다.
    PartLocked,
    // 그림 넣기(M3c)
    /// 그림 형식을 읽을 수 없거나 PNG·JPG·GIF·BMP가 아님(머리가 깨졌거나 크기가 0·30,000px 초과 포함).
    PictureFormat,
    /// 그림 파일이 20MB(`PICTURE_MAX_BYTES`)를 넘음.
    PictureTooLarge,
    /// 그림을 넣으면 쪽을 그릴 수 없어 넣기를 되돌렸음.
    PictureUnrenderable,
    // 글자·문단 모양과 스타일(M3d)
    /// 글꼴 이름이 문서에도 고정 목록(`FIXED_FONTS`)에도 없음.
    FontNotFound,
    /// 이 문서에는 새 글꼴을 넣을 수 없음(hwpx 머리 구성이 바뀔 문서).
    FontNotAllowed,
    /// 문서에 글머리표 모양이 없음.
    NoBullet,
    /// 문서에 번호 모양이 없음.
    NoNumbering,
    /// 그런 스타일이 없음.
    StyleNotFound,
    // 표 고치기(M3e)
    /// 고른 칸이 네모 모양이 아니거나 합친 칸을 반만 걸침(합치기).
    CellsNotRect,
    /// 표의 줄을 모두 지우려 함.
    LastRow,
    /// 표의 칸을 모두 지우려 함.
    LastCol,
    /// 새 표 크기가 1x1~200x20 밖.
    TableSize,
    /// 칸이 최소 너비보다 좁아지게 됨(나누기·금 옮기기).
    TableTooNarrow,
    /// 표 지우기·새 표가 잠긴 다른 문단까지 바꿔 되돌렸음.
    SideEffectLocked,
    /// 지난 모습의 바이트를 읽을 수 없음(묶음이 없거나 짧거나 바뀜, 미리 보기 엔진이 열지 못함).
    HistoryUnreadable,
    /// 저장할 수 없는 상태(자리 필요·문제·바깥에서 바뀜)라 돌아가지 않음.
    RestoreBlocked,
    // PDF·인쇄(첫 바퀴 P0이 미리 넣음)
    /// PDF를 만들지 못했음(파일을 만들지 않았음).
    PdfFailed,
    /// 쪽 범위 글을 읽을 수 없거나 문서에 없는 쪽을 가리킴.
    PageRange,
    /// 쓸 수 있는 프린터가 없음(인쇄 명령이 없음·실패·0대).
    NoPrinter,
    /// 인쇄 명령이 실패함.
    PrintFailed,
    // 마크다운(첫 바퀴 P0이 미리 넣음)
    /// 마크다운 파일이 UTF-8이 아님.
    NotUtf8,
    /// 마크다운 문서에 적을 수 없는 고침(모양 명령 등).
    MdEditUnsupported,
    // ODT(첫 바퀴 P0이 미리 넣음)
    /// ODT 묶음에 암호 정보가 있음.
    OdtEncrypted,
    /// ODT 문서에 적을 수 없는 고침(모양 명령 등).
    OdtEditUnsupported,
    // AI 도움(첫 바퀴 P0이 미리 넣음)
    /// AI 키가 없음(보내기 전에 거름).
    AiNoKey,
    /// AI 서버가 키를 받지 않음(401·403).
    AiKeyInvalid,
    /// AI 서버에 연결하지 못함.
    AiOffline,
    /// AI가 요청을 거절했거나 답이 잘림.
    AiRefused,
    /// AI 제안을 문서 자리에 맞추지 못함.
    AiNotFound,
    /// AI 응답 시간 초과.
    AiTimeout,
    /// 운영체제 보안 저장소를 쓸 수 없음.
    KeyStoreUnavailable,
    // 녹음·음성 모델(첫 바퀴 P0이 미리 넣음)
    /// 녹음 장치가 없거나 권한이 없음.
    NoMic,
    /// 이미 녹음 중.
    RecBusy,
    /// 음성 모델 파일이 없음.
    ModelMissing,
    /// 음성 모델 내려받기 실패.
    ModelDownloadFailed,
    /// 받은 음성 모델의 SHA-256이 맞지 않음.
    ModelHashMismatch,
    // 모두 제거(첫 바퀴 P0이 미리 넣음)
    /// 모두 제거를 지금 할 수 없음(열린 문서·저장 중 등).
    WipeBlocked,
    // AI 도움(첫 바퀴 D3)
    /// AI 요청 중 문서가 바뀌어 제안을 버림.
    AiStale,
    /// 사용자가 AI 요청을 그만둠(답이 와도 버림).
    AiCancelled,
    // 녹음·음성 모델(첫 바퀴 E2)
    /// 받을 음성 모델이 아직 정해지지 않음(주소·해시를 확인하기 전).
    ModelUnavailable,
    // 녹음 요약(첫 바퀴 E3)
    /// 요약할 전사가 없거나 비었음(보내지 않는다).
    NoTranscript,
    /// 앞서 보낸 요약 요청이 아직 돌고 있음(동시에 하나).
    AiBusy,
    // 다른 곳에 저장(첫 바퀴 S2)
    /// 고른 이름에 확장자를 붙였더니 그 자리에 이미 무엇이 있음(덮어쓸지 묻지 않은 이름이라 쓰지 않는다).
    NameTaken,
    // 머리말·꼬리말·각주의 글 자리(두 번째 바퀴 N5)
    /// 머리말·꼬리말·각주·미주(그 안의 표 포함) 안에서는 아직 되지 않는 일.
    ZoneUnsupported,
    // 자동 업데이트(U2)
    /// 새 버전을 확인하거나 받을 곳에 닿지 못함.
    UpdateOffline,
    /// 목록의 서명·꼴이나 받은 파일의 크기·SHA-256이 다름(받은 것은 지웠다).
    UpdateRejected,
    /// 사용자가 설치 암호 창을 닫음.
    UpdateCancelled,
    /// 맥: 응용 프로그램 폴더로 옮기지 않고 연 앱이라 바꿀 수 없음.
    UpdateMoveApp,
    /// 그 밖의 확인·받기·설치 실패.
    UpdateFailed,
    /// 녹음 중이라 지금은 깔지 않음.
    UpdateBusy,
    /// 시스템이 마이크를 막아 두었다(맥의 개인정보 보호 설정). 장치가 없는 것은 `NoMic`.
    MicDenied,
    // 마크다운 제목·목록(W2)
    /// 마크다운에서 제목·목록·본문으로 바꿀 수 없는 문단(겹친 목록, 밑줄로 그은 제목, 딸린 글이 있는 항목).
    MdBlockKind,
    // 자동 업데이트: 맥 앱을 응용 프로그램 폴더로 옮기기
    /// 응용 프로그램 폴더에 쓸 권한이 없음(관리자가 아님). 지금 앱도 이미 있던 앱도 그대로다.
    UpdateMoveDenied,
    // 글상자의 글(M5 16절)
    /// 줄 간격이 좁은 글상자라, 고치면 그 아래 글이 그려지지 않아 되돌렸음.
    BoxTooTight,
    // 사본으로 저장
    /// 병합·검증이 거절해 파일을 만들지 않았음(쓰기는 시작하지 않았다).
    SaveRefused,
    /// AI 사용 한도(요청이 많거나 월 한도)에 닿았거나 결제가 막힘(429·402).
    AiLimit,
    /// 한 번에 AI에 맡길 수 있는 양을 넘어 보내지 않았음.
    AiTooLong,
    // 인쇄의 시간 제한
    /// 프린터 서비스(`lpstat`)가 한도 안에 답하지 않아 목록을 읽지 못함.
    PrinterSilent,
    /// `lp`가 한도 안에 답하지 않음: 보냈는지 알 수 없다.
    PrintUnsure,
    /// 이 문서에서는 AI를 껐음. 아무것도 보내지 않았다.
    AiOff,
    /// AI를 끈 기록이 가득 차서 모든 문서를 막았음.
    AiOffFull,
    /// AI를 끈 기록이 깨졌거나 읽을 수 없어 모든 문서를 막았음.
    AiOffUnread,
    // 다른 형식으로 저장
    /// 다른 형식으로 바꾸지 못했거나 바꾼 파일이 다시 열리지 않음. 파일은 만들지 않았다.
    ConvertFailed,
    /// 살펴본 뒤 문서를 고쳐서, 알린 것과 다를 수 있음. 다시 살펴봐야 한다.
    ConvertStale,
    /// 이름을 정하지 않은 마크다운 문서에 그림을 넣으려 했다(그림 파일을 둘 문서 옆이 없다).
    MdPictureUnsaved,
    // 차례
    /// 차례에 담을 제목(개요 스타일이나 개요 번호가 붙은 문단)이 없음.
    NoHeadings,
    /// 새로 고칠 차례가 문서에 없음.
    NoToc,
    // 파일 창
    /// 맥이 여는 창이나 저장 창을 내주지 않음(`openPanel`이 비어 옴).
    NoFilePanel,
}

impl ErrorCode {
    /// 모든 오류 코드, 선언 순서. 계약 파일(`tests/contract/error_codes.json`)이 이 순서를 쓴다.
    pub const ALL: [ErrorCode; 92] = [
        ErrorCode::NotFound,
        ErrorCode::ReadFailed,
        ErrorCode::TooLarge,
        ErrorCode::EmptyFile,
        ErrorCode::UnsupportedFormat,
        ErrorCode::Encrypted,
        ErrorCode::DrmProtected,
        ErrorCode::Distribution,
        ErrorCode::Corrupt,
        ErrorCode::EnginePanic,
        ErrorCode::RenderFailed,
        ErrorCode::PageOutOfRange,
        ErrorCode::UnknownDoc,
        ErrorCode::NotReady,
        ErrorCode::EngineGone,
        ErrorCode::BadArgs,
        ErrorCode::UnknownCommand,
        ErrorCode::Forbidden,
        ErrorCode::NotEditable,
        ErrorCode::BadPosition,
        ErrorCode::EditFailed,
        ErrorCode::NoOriginal,
        ErrorCode::WriteFailed,
        ErrorCode::PartLocked,
        ErrorCode::PictureFormat,
        ErrorCode::PictureTooLarge,
        ErrorCode::PictureUnrenderable,
        ErrorCode::FontNotFound,
        ErrorCode::FontNotAllowed,
        ErrorCode::NoBullet,
        ErrorCode::NoNumbering,
        ErrorCode::StyleNotFound,
        ErrorCode::CellsNotRect,
        ErrorCode::LastRow,
        ErrorCode::LastCol,
        ErrorCode::TableSize,
        ErrorCode::TableTooNarrow,
        ErrorCode::SideEffectLocked,
        ErrorCode::HistoryUnreadable,
        ErrorCode::RestoreBlocked,
        ErrorCode::PdfFailed,
        ErrorCode::PageRange,
        ErrorCode::NoPrinter,
        ErrorCode::PrintFailed,
        ErrorCode::NotUtf8,
        ErrorCode::MdEditUnsupported,
        ErrorCode::OdtEncrypted,
        ErrorCode::OdtEditUnsupported,
        ErrorCode::AiNoKey,
        ErrorCode::AiKeyInvalid,
        ErrorCode::AiOffline,
        ErrorCode::AiRefused,
        ErrorCode::AiNotFound,
        ErrorCode::AiTimeout,
        ErrorCode::KeyStoreUnavailable,
        ErrorCode::NoMic,
        ErrorCode::RecBusy,
        ErrorCode::ModelMissing,
        ErrorCode::ModelDownloadFailed,
        ErrorCode::ModelHashMismatch,
        ErrorCode::WipeBlocked,
        ErrorCode::AiStale,
        ErrorCode::AiCancelled,
        ErrorCode::ModelUnavailable,
        ErrorCode::NoTranscript,
        ErrorCode::AiBusy,
        ErrorCode::NameTaken,
        ErrorCode::ZoneUnsupported,
        ErrorCode::UpdateOffline,
        ErrorCode::UpdateRejected,
        ErrorCode::UpdateCancelled,
        ErrorCode::UpdateMoveApp,
        ErrorCode::UpdateFailed,
        ErrorCode::UpdateBusy,
        ErrorCode::MicDenied,
        ErrorCode::MdBlockKind,
        ErrorCode::UpdateMoveDenied,
        ErrorCode::BoxTooTight,
        ErrorCode::SaveRefused,
        ErrorCode::AiLimit,
        ErrorCode::AiTooLong,
        ErrorCode::PrinterSilent,
        ErrorCode::PrintUnsure,
        ErrorCode::AiOff,
        ErrorCode::AiOffFull,
        ErrorCode::AiOffUnread,
        ErrorCode::ConvertFailed,
        ErrorCode::ConvertStale,
        ErrorCode::MdPictureUnsaved,
        ErrorCode::NoHeadings,
        ErrorCode::NoToc,
        ErrorCode::NoFilePanel,
    ];

    /// 선언 순번. 코드를 더하면 이 `match`가 컴파일되지 않아 `ALL`을 함께 고치게 된다.
    const fn ordinal(self) -> usize {
        match self {
            ErrorCode::NotFound => 0,
            ErrorCode::ReadFailed => 1,
            ErrorCode::TooLarge => 2,
            ErrorCode::EmptyFile => 3,
            ErrorCode::UnsupportedFormat => 4,
            ErrorCode::Encrypted => 5,
            ErrorCode::DrmProtected => 6,
            ErrorCode::Distribution => 7,
            ErrorCode::Corrupt => 8,
            ErrorCode::EnginePanic => 9,
            ErrorCode::RenderFailed => 10,
            ErrorCode::PageOutOfRange => 11,
            ErrorCode::UnknownDoc => 12,
            ErrorCode::NotReady => 13,
            ErrorCode::EngineGone => 14,
            ErrorCode::BadArgs => 15,
            ErrorCode::UnknownCommand => 16,
            ErrorCode::Forbidden => 17,
            ErrorCode::NotEditable => 18,
            ErrorCode::BadPosition => 19,
            ErrorCode::EditFailed => 20,
            ErrorCode::NoOriginal => 21,
            ErrorCode::WriteFailed => 22,
            ErrorCode::PartLocked => 23,
            ErrorCode::PictureFormat => 24,
            ErrorCode::PictureTooLarge => 25,
            ErrorCode::PictureUnrenderable => 26,
            ErrorCode::FontNotFound => 27,
            ErrorCode::FontNotAllowed => 28,
            ErrorCode::NoBullet => 29,
            ErrorCode::NoNumbering => 30,
            ErrorCode::StyleNotFound => 31,
            ErrorCode::CellsNotRect => 32,
            ErrorCode::LastRow => 33,
            ErrorCode::LastCol => 34,
            ErrorCode::TableSize => 35,
            ErrorCode::TableTooNarrow => 36,
            ErrorCode::SideEffectLocked => 37,
            ErrorCode::HistoryUnreadable => 38,
            ErrorCode::RestoreBlocked => 39,
            ErrorCode::PdfFailed => 40,
            ErrorCode::PageRange => 41,
            ErrorCode::NoPrinter => 42,
            ErrorCode::PrintFailed => 43,
            ErrorCode::NotUtf8 => 44,
            ErrorCode::MdEditUnsupported => 45,
            ErrorCode::OdtEncrypted => 46,
            ErrorCode::OdtEditUnsupported => 47,
            ErrorCode::AiNoKey => 48,
            ErrorCode::AiKeyInvalid => 49,
            ErrorCode::AiOffline => 50,
            ErrorCode::AiRefused => 51,
            ErrorCode::AiNotFound => 52,
            ErrorCode::AiTimeout => 53,
            ErrorCode::KeyStoreUnavailable => 54,
            ErrorCode::NoMic => 55,
            ErrorCode::RecBusy => 56,
            ErrorCode::ModelMissing => 57,
            ErrorCode::ModelDownloadFailed => 58,
            ErrorCode::ModelHashMismatch => 59,
            ErrorCode::WipeBlocked => 60,
            ErrorCode::AiStale => 61,
            ErrorCode::AiCancelled => 62,
            ErrorCode::ModelUnavailable => 63,
            ErrorCode::NoTranscript => 64,
            ErrorCode::AiBusy => 65,
            ErrorCode::NameTaken => 66,
            ErrorCode::ZoneUnsupported => 67,
            ErrorCode::UpdateOffline => 68,
            ErrorCode::UpdateRejected => 69,
            ErrorCode::UpdateCancelled => 70,
            ErrorCode::UpdateMoveApp => 71,
            ErrorCode::UpdateFailed => 72,
            ErrorCode::UpdateBusy => 73,
            ErrorCode::MicDenied => 74,
            ErrorCode::MdBlockKind => 75,
            ErrorCode::UpdateMoveDenied => 76,
            ErrorCode::BoxTooTight => 77,
            ErrorCode::SaveRefused => 78,
            ErrorCode::AiLimit => 79,
            ErrorCode::AiTooLong => 80,
            ErrorCode::PrinterSilent => 81,
            ErrorCode::PrintUnsure => 82,
            ErrorCode::AiOff => 83,
            ErrorCode::AiOffFull => 84,
            ErrorCode::AiOffUnread => 85,
            ErrorCode::ConvertFailed => 86,
            ErrorCode::ConvertStale => 87,
            ErrorCode::MdPictureUnsaved => 88,
            ErrorCode::NoHeadings => 89,
            ErrorCode::NoToc => 90,
            ErrorCode::NoFilePanel => 91,
        }
    }
}

// `ALL`이 선언 순서 그대로이고 빠짐·겹침이 없는지 컴파일 때 본다.
const _: () = {
    let mut i = 0;
    while i < ErrorCode::ALL.len() {
        assert!(ErrorCode::ALL[i].ordinal() == i);
        i += 1;
    }
};

/// 문서 번호. "d1", "d2", … 실행마다 1부터, 닫은 번호는 다시 쓰지 않는다.
pub type DocId = String;

/// 문서 하나의 요약. 경로는 담지 않는다(화면부로 보내지 않는다).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSummary {
    pub doc_id: DocId,
    /// 파일 이름만.
    pub name: String,
    /// 열기 전·실패 시 `None`.
    pub format: Option<DocFormat>,
    pub status: DocStatus,
    /// 이미 열린 같은 파일이라 새로 만들지 않았으면 true.
    pub existing: bool,
    /// 이 앱에서 만든 문서면 Some. 받은 문서는 None.
    pub new_doc: Option<NewDocInfo>,
}

/// 이 앱에서 만든 새 문서의 표시(M3f).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDocInfo {
    /// 아직 이름을 정하지 않았다(자리 = 이름 없는 폴더).
    pub untitled: bool,
    /// 만든 뒤 손대지 않았다(고쳤다가 모두 되돌린 것 포함). 되살린 문서는 false.
    pub blank: bool,
}

/// `doc_new`의 인자. `format`이 없으면 hwpx.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocNewArgs {
    pub format: Option<DocFormat>,
}

/// `doc_discard`의 인자.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocDiscardArgs {
    pub doc_id: DocId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum DocStatus {
    #[serde(rename_all = "camelCase")]
    Opening { elapsed_ms: u64, stage: OpenStage },
    #[serde(rename_all = "camelCase")]
    Ready {
        page_count: u32,
        /// 수정 번호. 열 때 0, 문서가 바뀔 때마다 +1(`page_svg`의 `rev`와 같은 수).
        revision: u64,
        editable: Editability,
        save: SaveState,
        /// 이 문서의 받은 원본이 보관함에 있으면 true.
        original_kept: bool,
        /// 기록 부채에 놓일 모습 수(받은 원본 포함). 없으면 0.
        history_count: u32,
        /// 마지막 저장에서 지난 모습을 남기지 못했다(다음 성공에 false).
        history_failed: bool,
        /// 이 문서의 AI를 껐다고 적지 못한 것이 있다: 앱을 다시 켜면 풀릴 수 있다(다음에 적으면 false).
        ai_off_lost: bool,
    },
    Failed { error: CmdError },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenStage {
    /// 열기 자리(동시 열기 제한)를 기다린다.
    Queued,
    /// 파일을 읽는다.
    Reading,
    /// rhwp가 읽고 조판한다(취소 수단이 없다).
    Layout,
}

/// 화면부로 가는 오류. `message`는 아래 표의 사용자 문구뿐이다(rhwp 원문은 넣지 않는다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CmdError {
    pub code: ErrorCode,
    pub message: String,
}

impl CmdError {
    /// 계획서 "오류 문구" 표에서 문구를 고른다.
    pub fn new(code: ErrorCode) -> Self {
        let message = match code {
            ErrorCode::NotFound => "파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.",
            ErrorCode::ReadFailed => "파일을 읽을 수 없습니다. 읽기 권한을 확인해 주세요.",
            ErrorCode::TooLarge => "파일이 너무 커서 열 수 없습니다(256MB 초과).",
            ErrorCode::EmptyFile => "빈 파일입니다. 내용이 없어 열 수 없습니다.",
            ErrorCode::UnsupportedFormat => {
                "빛글이 아직 열 수 없는 형식입니다. 지금은 hwp, hwpx, odt, 마크다운 문서를 엽니다."
            }
            ErrorCode::Encrypted => {
                "암호가 걸린 문서입니다. 암호를 넣어 여는 기능은 다음 판에 들어갑니다."
            }
            ErrorCode::DrmProtected => {
                "보안 프로그램(DRM)으로 잠긴 문서라 열 수 없습니다. 보낸 곳에 잠금을 푼 파일을 부탁해 주세요."
            }
            ErrorCode::Distribution => {
                "배포용으로 저장된 문서라 열 수 없습니다. 보낸 곳에 일반 문서로 다시 부탁해 주세요."
            }
            ErrorCode::Corrupt => "문서가 손상되어 열 수 없습니다.",
            ErrorCode::EnginePanic => {
                "이 문서를 처리하다 문제가 생겼습니다. 다른 문서는 영향이 없습니다."
            }
            ErrorCode::RenderFailed => "이 쪽을 그리지 못했습니다.",
            ErrorCode::PageOutOfRange => "없는 쪽입니다.",
            ErrorCode::UnknownDoc => "이미 닫힌 문서입니다.",
            ErrorCode::NotReady => "문서를 아직 여는 중입니다.",
            ErrorCode::EngineGone => {
                "문서 처리기가 멈췄습니다. 문서를 닫았다가 다시 열어 주세요."
            }
            ErrorCode::NotEditable => "이 문서는 아직 고칠 수 없습니다.",
            ErrorCode::BadPosition => "커서 위치가 맞지 않습니다. 문서를 다시 눌러 주세요.",
            ErrorCode::EditFailed => {
                "이 고침을 적용하지 못했습니다. 문서는 고치기 전 그대로입니다."
            }
            ErrorCode::NoOriginal => "받은 원본을 보관함에서 찾을 수 없습니다.",
            ErrorCode::WriteFailed => {
                "파일을 쓰지 못했습니다. 디스크 공간과 권한을 확인해 주세요."
            }
            ErrorCode::PartLocked => {
                "이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다."
            }
            ErrorCode::PictureFormat => {
                "이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다."
            }
            ErrorCode::PictureTooLarge => "그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.",
            ErrorCode::PictureUnrenderable => "이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다.",
            ErrorCode::FontNotFound => "그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.",
            ErrorCode::FontNotAllowed => {
                "이 문서에서는 글꼴을 바꿀 수 없습니다. 글꼴을 바꾸면 원본 서식대로 저장할 수 없기 때문입니다."
            }
            ErrorCode::NoBullet => "이 문서에는 글머리표 모양이 없습니다.",
            ErrorCode::NoNumbering => "이 문서에는 번호 모양이 없습니다.",
            ErrorCode::StyleNotFound => "그런 스타일이 없습니다. 목록에서 골라 주세요.",
            ErrorCode::CellsNotRect => "네모 모양으로 고른 칸만 합칠 수 있습니다.",
            ErrorCode::LastRow => "표의 줄을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.",
            ErrorCode::LastCol => "표의 칸을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.",
            ErrorCode::TableSize => "표는 1x1부터 200x20까지 만들 수 있습니다.",
            ErrorCode::TableTooNarrow => "칸이 너무 좁아져서 할 수 없습니다.",
            ErrorCode::SideEffectLocked => "고칠 수 없는 다른 곳이 함께 바뀌어 그대로 두었습니다.",
            ErrorCode::HistoryUnreadable => "이 모습은 읽을 수 없습니다.",
            ErrorCode::RestoreBlocked => {
                "저장할 수 없는 상태라 돌아가지 않았습니다. 저장 상태를 먼저 확인해 주세요."
            }
            ErrorCode::PdfFailed => "PDF를 만들지 못했습니다. 파일은 그대로입니다.",
            ErrorCode::PageRange => "쪽 범위를 확인해 주세요. 예: 1-3, 5",
            ErrorCode::NoPrinter => "프린터가 없습니다. PDF로 저장해 보세요.",
            ErrorCode::PrintFailed => "인쇄하지 못했습니다. 프린터 상태를 확인해 주세요.",
            ErrorCode::NotUtf8 => "UTF-8이 아닌 글자가 있어 열 수 없습니다. UTF-8로 저장한 마크다운만 엽니다.",
            ErrorCode::MdEditUnsupported => "마크다운으로 적을 수 없는 서식입니다.",
            ErrorCode::OdtEncrypted => "암호가 걸린 ODT 문서라 열 수 없습니다.",
            ErrorCode::OdtEditUnsupported => "ODT 원본 서식대로 적을 수 없는 고침입니다. 문서는 고치기 전 그대로입니다.",
            ErrorCode::AiNoKey => "설정에서 API 키를 넣으세요.",
            ErrorCode::AiKeyInvalid => "API 키를 확인하세요.",
            ErrorCode::AiOffline => "연결할 수 없습니다. 문서는 그대로입니다.",
            ErrorCode::AiRefused => "이 요청은 처리하지 못했습니다. 문서는 그대로입니다.",
            ErrorCode::AiNotFound => "고칠 곳을 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요.",
            ErrorCode::AiTimeout => "응답이 너무 늦어 그만두었습니다. 문서는 그대로입니다.",
            ErrorCode::KeyStoreUnavailable => "운영체제 보안 저장소를 쓸 수 없어 키를 저장하지 못했습니다.",
            ErrorCode::NoMic => "마이크를 찾을 수 없습니다. 마이크 연결과 권한을 확인해 주세요.",
            ErrorCode::RecBusy => "이미 녹음 중입니다.",
            ErrorCode::ModelMissing => "음성 모델이 없습니다. /음성모델로 받을 수 있습니다.",
            ErrorCode::ModelDownloadFailed => "음성 모델을 받지 못했습니다. 연결을 확인하고 다시 해 주세요.",
            ErrorCode::ModelHashMismatch => "받은 음성 모델이 올바르지 않아 쓰지 않았습니다. 다시 받아 주세요.",
            ErrorCode::WipeBlocked => "지금은 지울 수 없습니다. 열린 문서를 모두 닫고 다시 해 주세요.",
            ErrorCode::AiStale => "문서가 바뀌어 제안을 버렸습니다.",
            ErrorCode::AiCancelled => "그만두었습니다.",
            ErrorCode::ModelUnavailable => "음성 모델 받기는 아직 준비 중입니다.",
            ErrorCode::NoTranscript => "받아 적은 글이 없어 요약할 수 없습니다. 음성 모델을 받은 뒤 다시 녹음해 주세요.",
            ErrorCode::AiBusy => "앞서 보낸 요약이 아직 끝나지 않았습니다. 잠시 뒤 다시 해 주세요.",
            ErrorCode::NameTaken => {
                "그 이름의 파일이 이미 있습니다. 다른 이름을 적거나, 덮어쓰려면 확장자까지 적어 주세요."
            }
            ErrorCode::ZoneUnsupported => "머리말·꼬리말·각주·미주 안에서는 아직 할 수 없는 일입니다. 문서는 그대로입니다.",
            ErrorCode::UpdateOffline => "새 버전을 확인하지 못했습니다. 인터넷 연결을 확인해 주세요.",
            ErrorCode::UpdateRejected => "받은 새 버전이 올바르지 않아 지웠습니다. 지금 버전은 그대로입니다.",
            ErrorCode::UpdateCancelled => "그만두었습니다. 지금 버전은 그대로입니다.",
            ErrorCode::UpdateMoveApp => "빛글을 응용 프로그램 폴더로 옮긴 뒤 다시 해 주세요.",
            ErrorCode::UpdateFailed => "새 버전을 깔지 못했습니다. 지금 버전은 그대로입니다.",
            ErrorCode::UpdateBusy => "녹음 중에는 새 버전을 깔 수 없습니다. 녹음을 멈춘 뒤 다시 해 주세요.",
            ErrorCode::MicDenied => "마이크가 막혀 있습니다. 시스템 설정에서 빛글이 마이크를 쓰도록 허락해 주세요.",
            ErrorCode::MdBlockKind => "이 문단은 종류를 바꿀 수 없습니다. 겹친 목록이거나, 밑줄로 그은 제목이거나, 딸린 글이 있는 목록 항목입니다.",
            ErrorCode::UpdateMoveDenied => "응용 프로그램 폴더에 넣을 권한이 없습니다. 이 맥의 관리자에게 옮겨 달라고 해 주세요.",
            ErrorCode::BoxTooTight => "줄 간격이 좁은 글상자라, 이렇게 바꾸면 그 아래 글이 보이지 않게 됩니다. 그대로 두었습니다.",
            ErrorCode::SaveRefused => "원본을 지키며 저장할 수 없는 고침이 있어 파일을 만들지 않았습니다. 받은 파일은 그대로입니다.",
            ErrorCode::AiLimit => {
                "AI 사용 한도에 닿았습니다. 잠시 뒤 다시 해 주세요. 계속되면 Claude 콘솔에서 한도와 잔액을 확인해 주세요."
            }
            ErrorCode::AiTooLong => "한 번에 AI에 맡길 수 있는 양을 넘었습니다. 나눠서 다시 해 주세요.",
            ErrorCode::PrinterSilent => "프린터 목록을 읽지 못했습니다. 잠시 뒤 다시 열어 주세요.",
            ErrorCode::PrintUnsure => "프린터가 답하지 않아 보냈는지 알 수 없습니다. 인쇄 대기열을 확인해 주세요.",
            ErrorCode::AiOff => "이 문서에서는 AI를 껐습니다. 켜려면 /ai 켜기",
            ErrorCode::AiOffFull => {
                "AI를 끈 기록이 가득 차서 모든 문서에서 막았습니다. 이 문서만 켜려면 /ai 켜기, 모두 풀려면 /ai 끈 기록 비우기"
            }
            ErrorCode::AiOffUnread => {
                "AI를 끈 기록을 읽을 수 없어 모든 문서에서 막았습니다. 이 문서만 켜려면 /ai 켜기, 모두 풀려면 /ai 끈 기록 비우기"
            }
            ErrorCode::ConvertFailed => "다른 형식으로 바꾸지 못해 파일을 만들지 않았습니다. 이 문서는 그대로입니다.",
            ErrorCode::ConvertStale => "그사이 문서를 고쳐서 달라지는 것을 다시 살펴봐야 합니다.",
            ErrorCode::MdPictureUnsaved => "마크다운에서는 그림을 문서 옆 폴더에 둡니다. 문서를 먼저 저장한 뒤 넣어 주세요.",
            ErrorCode::NoHeadings => {
                "차례에 담을 제목이 없습니다. 제목 문단에 '개요 1' 같은 개요 스타일을 먼저 입혀 주세요."
            }
            ErrorCode::NoToc => "새로 고칠 차례가 없습니다. 차례를 넣을 자리에서 /차례를 입력해 주세요.",
            ErrorCode::NoFilePanel => {
                "맥이 파일 창을 띄우지 못했습니다. 잠시 뒤 다시 해 보고, 그래도 안 되면 빛글을 껐다 켜 주세요. 문서는 이 창에 끌어다 놓아도 열립니다."
            }
            ErrorCode::BadArgs | ErrorCode::UnknownCommand | ErrorCode::Forbidden => {
                let name = serde_json::to_value(code)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                return CmdError { code, message: format!("내부 오류입니다(코드: {name}).") };
            }
        };
        CmdError { code, message: message.to_string() }
    }
}

/// `doc_pages`의 결과. 쪽 상자는 문서를 연 뒤 한 번 받아 두는 사본이다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagesInfo {
    pub doc_id: DocId,
    pub page_count: u32,
    pub pages: Vec<PageBox>,
}

/// `page_svg`의 결과. `rev`는 문서가 바뀔 때마다 오르는 값이다(M1은 편집이 없어 늘 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSvg {
    pub doc_id: DocId,
    pub page: u32,
    pub rev: u64,
    pub svg: String,
}

/// 사본 저장의 답. `copy`는 `doc_open_copy`에 줄 번호(경로는 핵심부에만 있다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCopy {
    pub copy: u32,
    pub name: String,
    /// 문서 폴더의 그림 가운데 새 폴더에 함께 두지 못한 것의 수(마크다운).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pictures_left: u32,
}

/// 다른 곳에 저장의 답: 문서의 새 요약에, 새 폴더에 함께 두지 못한 그림의 수를 덧붙인다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAs {
    #[serde(flatten)]
    pub summary: DocSummary,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pictures_left: u32,
}

/// `doc_convert`의 답: 다른 형식으로 바꿔 두었고, 저장하면 이렇게 달라진다. 파일은 아직 쓰지 않았다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertReport {
    /// 저장할 때 줄 번호. 그 뒤 문서를 고쳤으면 `CONVERT_STALE`이다.
    pub ticket: u32,
    pub to: DocFormat,
    /// 권하는 파일 이름(확장자까지).
    pub name: String,
    /// 비어 있으면 달라지는 것을 찾지 못했다.
    pub notes: Vec<ConvertNote>,
}

/// 다른 형식으로 저장하면 달라지는 것 하나. 큰 것부터 온다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConvertNote {
    /// 글이 달라지는 문단 수.
    Text { count: u32 },
    /// 빠지는 것의 수.
    Lost { what: ConvertThing, count: u32 },
    /// 파일에 딸린 것이 통째로 빠진다(수를 세지 않는다).
    Dropped { what: ConvertThing },
    /// 수는 같은데 자리나 내용이 달라지는 것.
    Moved { what: ConvertThing, count: u32 },
    /// 글자나 문단의 모양이 달라지는 문단 수.
    Looks { count: u32 },
    /// 쪽 수가 달라진다.
    Pages { from: u32, to: u32 },
    /// 글이나 그림의 자리가 눈에 띄게 달라지는 쪽(0부터).
    Drawn { pages: Vec<u32> },
    /// 하던 일은 하지 않고 글로만 남는 것의 수.
    Flat { what: ConvertThing, count: u32 },
    /// 나뉘는 합친 칸의 수.
    Unmerged { count: u32 },
    /// 문서 옆 폴더에 따로 두는 그림의 수.
    Beside { count: u32 },
    /// 잘라 낸 부분까지 그대로 들어가는 자른 그림의 수.
    Uncut { count: u32 },
    /// 문서 폴더 밖에서 읽어 와 문서 안에 들어가는 그림의 수.
    Outside { count: u32 },
}

/// `ConvertNote`가 말하는 것의 종류. `Tracked`부터 `Columns`까지는 `Dropped`에만 온다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConvertThing {
    Table,
    Picture,
    Box,
    Shape,
    Equation,
    Chart,
    Ole,
    Form,
    HeadFoot,
    MasterPage,
    Note,
    Memo,
    Slot,
    Link,
    Bookmark,
    Field,
    Number,
    Ruby,
    Other,
    /// 변경 내용 추적 기록.
    Tracked,
    /// 스크립트(매크로).
    Script,
    /// 문서 이력.
    History,
    /// 전자 서명.
    Signature,
    /// 글꼴과 글자 크기, 색, 밑줄, 정렬.
    Font,
    /// 쪽 크기와 여백, 쪽 나눔.
    Page,
    /// 다단.
    Columns,
    /// 문단 앞의 번호와 글머리표.
    Listing,
    /// 위첨자와 아래첨자. 이어진 것을 한 곳으로 센다.
    Raised,
    /// 구역 가운데에서 머리말, 꼬리말, 쪽 번호를 감춘 쪽과 번호를 새로 시작하는 쪽.
    PageMark,
}

/// `doc_outside`의 답: 다른 프로그램이 열어 둔 파일을 바꿨는가. 보지 못한 것을 `Same`이라 하지 않는다.
/// `mark`는 바깥 내용에서 만든 번호(같은 것을 두 번 알리지 않게).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "camelCase")]
pub enum OutsideReport {
    /// 파일을 읽어 견주어 같다. 파일이 없는 이름 없는 새 문서도 바뀔 것이 없어 이것이다.
    Same,
    /// 바뀌었고, 저장하지 않은 고침은 없다.
    Changed { mark: u32 },
    /// 바뀌었고, 저장하지 않은 고침도 있다.
    Edited { mark: u32 },
    /// 저장이 도는 중이라 보지 못했다.
    Busy,
    /// 파일을 읽지 못했다(없음·권한·답이 없는 드라이브).
    Unread { error: CmdError },
}

/// `session_remember`의 탭 하나. `page`는 보던 쪽(0부터).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabRef {
    pub doc_id: String,
    pub page: u32,
}

/// 되살린 탭 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoredTab {
    pub doc: DocSummary,
    pub page: u32,
}

/// `session_restore`의 답. `active`는 보고 있던 문서(그 파일이 없어졌으면 `null`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRestore {
    pub tabs: Vec<RestoredTab>,
    pub active: Option<String>,
    /// 지금 찾을 수 없어 열지 않고 다음에 다시 해 보는 문서 수.
    pub waiting: u32,
}

/// 최근 문서 한 줄. `openedAt`은 유닉스 밀리초.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentDoc {
    pub id: u32,
    pub name: String,
    pub opened_at: u64,
}

/// `recent_*`의 답.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentList {
    pub enabled: bool,
    pub items: Vec<RecentDoc>,
    /// 적혀 있지만 지금 찾을 수 없어 `items`에서 뺀 수.
    pub hidden: u32,
}

/// `doc_status`·`doc_pages`·`doc_close`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocArgs {
    pub doc_id: DocId,
}

/// `page_svg`의 인자. `page`는 0부터.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageArgs {
    pub doc_id: DocId,
    pub page: u32,
}

/// `doc_open_path`의 인자. 개발 서버의 `BITGEUL_FIXTURE_DIR` 기준 상대 경로.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPathArgs {
    pub path: String,
}

// ---- M2 편집·저장 ----

/// 표 칸 안으로 한 단계 들어가는 길: 그 문단의 `control`번째 컨트롤(표)의 `cell`번째 칸의 `para`번째 문단.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellStep {
    pub control: u32,
    pub cell: u32,
    pub para: u32,
}

/// 글 위치. `para`는 최상위 문단, `offset`은 컨트롤을 뺀 문단 글의 유니코드 스칼라 순번.
/// 칸 안이면 `cell`이 바깥부터의 길이고, 이때 `offset`은 가장 안쪽 칸 문단의 순번이다.
/// 화면부는 이 값을 해석하지 않고 그대로 돌려보낸다.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextPos {
    pub section: u32,
    pub para: u32,
    pub offset: u32,
    pub cell: Vec<CellStep>,
}

/// 편집 명령. 화면부에는 `{"kind":"InsertText",…}`처럼 간다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum EditCmd {
    /// `text`가 `"\n"` 하나면 문단 안 줄 나눔(Shift+Enter, 한글 문서와 마크다운). 다른 글에 섞인 `\n`과 `\r`는 넣을 수 없다(`\t`는 된다).
    #[serde(rename_all = "camelCase")]
    InsertText { at: TextPos, text: String },
    /// 같은 컨테이너 안, `from` ≤ `to`.
    #[serde(rename_all = "camelCase")]
    DeleteRange { from: TextPos, to: TextPos },
    #[serde(rename_all = "camelCase")]
    SplitParagraph { at: TextPos },
    /// `at.offset`은 0이어야 한다. 컨테이너 첫 문단이면 아무것도 하지 않는다.
    #[serde(rename_all = "camelCase")]
    JoinWithPrevious { at: TextPos },
    /// 한 문단 안 `[start, end)`를 `text`로 바꾼다. `expect`는 그 범위의 지금 글(어긋나면 BAD_POSITION).
    #[serde(rename_all = "camelCase")]
    ReplaceRange { start: TextPos, end: TextPos, text: String, expect: String },
    /// `at` 글 자리에 그림 표의 `name`을 넣는다. 크기(HU)가 None이면 기본 크기. 그림 명령은 `cmds`에 혼자 온다.
    #[serde(rename_all = "camelCase")]
    InsertPicture {
        at: TextPos,
        name: PicName,
        width: Option<u32>,
        height: Option<u32>,
        placement: Placement,
    },
    /// 크기(`width`·`height` 둘 다 또는 `natural`), 옮기기(`dx`·`dy` HU, 떠 있는 그림만), 배치를 한 번에.
    #[serde(rename_all = "camelCase")]
    SetPicture {
        target: PicRef,
        width: Option<u32>,
        height: Option<u32>,
        natural: bool,
        dx: i32,
        dy: i32,
        placement: Option<Placement>,
    },
    /// `SetPicture`와 `DeletePicture`의 `target`은 글상자여도 된다(`natural`은 그림만).
    #[serde(rename_all = "camelCase")]
    DeletePicture { target: PicRef },
    /// 본문이나 표 칸의 `at` 글 자리에 빈 글상자를 넣는다. 크기는 HU이고 칸보다 넓으면 칸에 맞춘다. 커서는 그 안에 선다. `cmds`에 혼자 온다.
    #[serde(rename_all = "camelCase")]
    InsertBox { at: TextPos, width: u32, height: u32, placement: Placement },
    /// 글상자의 선과 배경을 바꾼다. 없는 것은 그대로 둔다. `cmds`에 혼자 온다.
    #[serde(rename_all = "camelCase")]
    SetBox {
        target: PicRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge: Option<BoxEdge>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<BoxFill>,
    },
    /// 그림을 자르거나(`crop`) 돌리거나(`angle`, 시계 방향 0~359도) 뒤집는다(`flip`, 돌리기 전의 그림에서). 없는 것은 그대로 둔다. 자르면 보이던 배율 그대로 그림이 작아지고, 글자처럼
    /// 놓이지 않았으면 남은 부분이 있던 자리에 남는다. 돌리면 가운데가 그 자리다. `cmds`에 혼자 온다.
    #[serde(rename_all = "camelCase")]
    ShapePicture {
        target: PicRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crop: Option<PicCrop>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flip: Option<PicFlip>,
    },
    /// 그림의 캡션을 달거나 고친다(`caption`의 준 것만). 없으면(null) 캡션을 없앤다. 처음 달 때는 `그림 `과 번호로 시작하고 아래에 놓인다.
    #[serde(rename_all = "camelCase")]
    PictureCaption { target: PicRef, caption: Option<CaptionSet> },
    /// `start..end`(`DeleteRange`와 같은 범위 규칙)의 글에 글자 모양을 입힌다(M3d).
    #[serde(rename_all = "camelCase")]
    FormatChars { start: TextPos, end: TextPos, props: CharProps },
    /// `start..end`가 걸친 문단 전부에 문단 모양을 입힌다(M3d).
    #[serde(rename_all = "camelCase")]
    FormatParas { start: TextPos, end: TextPos, props: ParaProps },
    /// `start..end`가 걸친 문단 전부에 문서에 있는 문단 스타일을 입힌다(M3d).
    #[serde(rename_all = "camelCase")]
    ApplyStyle { start: TextPos, end: TextPos, style: u32 },
    /// `doc_copy_format`이 기억한 글자 모양과 문단 모양을 `start..end`에 그대로 입힌다. 글이 없는 문단에는 이어 칠 글의 모양을
    /// 입힌다. 스타일은 바꾸지 않는다. 기억한 것이 없거나 마크다운·odt면 `BAD_ARGS`. 잠긴 문단은 건너뛰고 `skipped`에 센다. 칸
    /// 여럿은 칸마다 하나씩 한 묶음으로 보낸다: 통째로 잠긴 칸이 섞여도 되고, 모두 잠겼을 때만 `PART_LOCKED`다. 다른 문서에서 떠 온
    /// 것 가운데 이 문서에 없어 뺀 것은 `EditResult.left_out`에 있다.
    #[serde(rename_all = "camelCase")]
    PasteFormat {
        start: TextPos,
        end: TextPos,
        /// 기억한 모양. 문서 관리자가 채운다. 화면은 보내지도 받지도 않는다.
        #[serde(skip)]
        brush: Option<Brush>,
    },
    /// `doc_copy_rich`가 기억한 글을 `at`(`after`가 있으면 그 각주 번호의 뒤, `Caret.after`)에 글자·문단 모양까지 넣는다. 문단 모양은
    /// 붙인 글뿐인 문단에만 입힌다: 앞이나 뒤에 원래 글이 남은 문단과, 한 문단의 일부를 복사한 것은 붙이는 자리의 것을 따른다. 바로 뒤에
    /// 이어 치는 글도 붙이는 자리의 모양이다. 기록에는 글과 모양 명령으로 풀려 남고, 앞뒤에 친 글과 한 묶음이 되지 않는다. `clip`이
    /// 마지막에 기억한 것이 아니거나 마크다운·odt면 `BAD_ARGS`. 이 문서에 없어 뺀 것은 `EditResult.left_out`에 있다.
    #[serde(rename_all = "camelCase")]
    PasteRich {
        at: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u32>,
        clip: u32,
        /// 기억한 글. 문서 관리자가 채운다. 화면은 보내지도 받지도 않는다.
        #[serde(skip)]
        rich: Option<Rich>,
    },
    /// `start..end`가 걸친 문단 전부의 종류를 정한다(W2, 마크다운과 ODT만. ODT는 제목으로 바꾸지 않는다. 다른 형식은 거절). 결과 커서는 `end`다.
    /// 태그가 `kind`라서 종류의 JSON 열쇠는 `block`이다.
    #[serde(rename_all = "camelCase")]
    SetBlockKind { start: TextPos, end: TextPos, block: BlockKind },
    // ---- M3e 표 고치기 (표 명령은 `cmds`에 혼자 온다) ----
    #[serde(rename_all = "camelCase")]
    TableInsertRow { table: TableRef, row: u16, below: bool },
    #[serde(rename_all = "camelCase")]
    TableInsertCol { table: TableRef, col: u16, right: bool },
    #[serde(rename_all = "camelCase")]
    TableDeleteRows { table: TableRef, top: u16, bottom: u16 },
    #[serde(rename_all = "camelCase")]
    TableDeleteCols { table: TableRef, left: u16, right: u16 },
    #[serde(rename_all = "camelCase")]
    TableMerge { table: TableRef, range: CellRange },
    /// `into` None = 합침 풀기, Some([줄, 칸]) = 그만큼 나누기.
    #[serde(rename_all = "camelCase")]
    TableSplit { table: TableRef, at: CellAt, into: Option<[u16; 2]> },
    /// `line`: 세로 금 순번(1..=cols), `delta`: HU(+ 오른쪽).
    #[serde(rename_all = "camelCase")]
    TableMoveLine { table: TableRef, line: u16, delta: i32 },
    /// `color`: "#rrggbb" 또는 None(배경 없애기).
    #[serde(rename_all = "camelCase")]
    TableFill { table: TableRef, range: CellRange, color: Option<String> },
    /// 태그가 `kind`라서 이 필드의 JSON 열쇠는 `border`다(같으면 serde가 거절한다).
    #[serde(rename_all = "camelCase")]
    TableBorder {
        table: TableRef,
        range: CellRange,
        #[serde(rename = "border")]
        kind: BorderKind,
        /// 그을 선. 없으면 그 표에서 가장 많이 쓰인 선.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<BorderLine>,
    },
    /// 칸 글을 칸 높이의 위·가운데·아래에 놓는다. 이미 그런 칸은 그대로다.
    #[serde(rename_all = "camelCase")]
    TableAlign { table: TableRef, range: CellRange, align: CellAlign },
    /// 칸의 안 여백. 정하지 않은 변은 지금 보이는 값 그대로다. 칸이 좁아 글 자리가 없으면 `TABLE_TOO_NARROW`.
    #[serde(rename_all = "camelCase")]
    TablePad { table: TableRef, range: CellRange, pad: CellPad },
    /// 표가 쪽을 넘을 때 쪽마다 되풀이할 맨 위 줄 수(0 = 없애기). 합친 칸이 걸치면 그 끝 줄까지 늘린다. 그렇게 센 줄이
    /// `TITLE_ROWS_MAX`를 넘거나 표 전체면 `BAD_ARGS`.
    TableTitle { table: TableRef, rows: u16 },
    /// 줄 `top..=bottom`의 높이(HU, 안 여백까지). 글이 더 높으면 화면은 글에 맞춘다.
    #[serde(rename_all = "camelCase")]
    TableRowHeight { table: TableRef, top: u16, bottom: u16, height: u32 },
    /// 범위의 칸 너비(그 세로줄 전체)나 줄 높이를 같게 나눈다. 차지하던 자리의 합은 그대로이되, 글이 더 높은 줄이 있으면
    /// 고른 줄이 모두 그 줄만큼 높아진다.
    #[serde(rename_all = "camelCase")]
    TableEqualize { table: TableRef, range: CellRange, axis: EqualAxis },
    #[serde(rename_all = "camelCase")]
    TableCreate { at: TextPos, rows: u16, cols: u16 },
    #[serde(rename_all = "camelCase")]
    TableDelete { table: TableRef },
    /// `doc_copy_cells`가 뜬 칸들을 표의 `range`에 모양째 붙인다. 뜬 것이 한 칸이면 고른 칸마다, 고른 줄·칸이 뜬 것의 몇 배면 되풀이해서,
    /// 아니면 고른 왼쪽 위부터 한 번 넣는다. 칸의 자리와 너비, 합친 모양은 붙는 표의 것이고, 그 칸에 있던 것은 없어진다. `clip`이 마지막에 뜬 것이
    /// 아니면 `BAD_ARGS`. 결과의 `cells`는 붙은 범위이고, 다른 문서에서 떠 온 것 가운데 이 문서에 없어 뺀 것은 `EditResult.left_out`에 있다.
    #[serde(rename_all = "camelCase")]
    TablePaste {
        table: TableRef,
        range: CellRange,
        clip: u32,
        /// 뜬 칸. 문서 관리자가 채운다. 화면은 보내지도 받지도 않는다.
        #[serde(skip)]
        cells: Option<Cells>,
    },
    /// 뜬 칸들만 한 새 표를 `at`에 만든다. 합친 칸과 너비 비율은 뜬 그대로이고, 놓일 자리보다 넓으면 줄인다.
    #[serde(rename_all = "camelCase")]
    TablePasteNew {
        at: TextPos,
        clip: u32,
        #[serde(skip)]
        cells: Option<Cells>,
    },
    /// 표를 옮기거나 크기를 바꾼다. 준 것만 바뀐다. `width`와 `height`는 표 전체의 새 크기(HU)이고 칸을 같은 비율로 늘이거나 줄인다. 글이 다 들어가지
    /// 않는 줄은 글에 맞춘 높이보다 낮아지지 않는다. `dx`·`dy`는 지금 자리에서 옮길 거리(HU)로, 글자처럼 놓인 표에는 뜻이 없다.
    #[serde(rename_all = "camelCase")]
    TableSet {
        table: TableRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placement: Option<TablePlacement>,
    },
    /// 본문 표의 캡션을 달거나 고친다(`PictureCaption`과 같다). 처음 달 때는 `표 `와 번호로 시작하고 위에 놓인다. 칸 안의 표는 `BAD_ARGS`.
    #[serde(rename_all = "camelCase")]
    TableCaption { table: TableRef, caption: Option<CaptionSet> },
    /// 본문의 표를 문단 `para`의 앞(`after`면 뒤)으로 옮긴다. 글자처럼 놓였거나 자리를 차지하는 표를 끌어 옮길 때 쓴다. 표만 든 문단이면 문단째 가고,
    /// 다른 글이 있으면 표만 새 문단으로 간다. `para`가 쪽 나눔으로 시작하면 앞에 넣은 표가 새 쪽의 처음이 된다.
    #[serde(rename_all = "camelCase")]
    TableMove { table: TableRef, para: u32, after: bool },
    /// 쪽 나누기(N1, 본문만. 표 칸 안이면 `NOT_EDITABLE`). `on`: 문단 맨 앞이면 그 문단에 쪽 나눔만 켜고, 가운데·끝이면
    /// 그 자리에서 문단을 나눠 뒤 문단을 새 쪽에서 시작한다. `on: false`: 그 문단의 쪽 나눔을 끈다(`offset`은 보지 않는다).
    /// 이미 그런 상태면 아무것도 하지 않는다.
    #[serde(rename_all = "camelCase")]
    PageBreak { at: TextPos, on: bool },
    /// 차례(본문만, 혼자 온다). 개요 스타일이나 개요 번호가 붙은 문단을 수준 `depth`(1~7, 없으면 3)까지 모아 `at` 문단의 앞(글
    /// 가운데면 나눈 자리)에 `제목 탭 쪽`을 한 줄씩 넣는다. `at`이 이미 만든 차례 안이면 그 차례를 새로 고친다. `refresh`면 넣지 않고
    /// `at`이 든 차례, 없으면 문서의 첫 차례를 새로 고친다: 제목이 그대로면 쪽 번호만 바꾼다. 답의 커서는 넣은 차례의 바로 뒤이고, 새로
    /// 고쳤으면 `at`이 있던 자리다. 담을 제목이 없으면 `NO_HEADINGS`, 고칠 차례가 없으면 `NO_TOC`.
    #[serde(rename_all = "camelCase")]
    MakeToc {
        at: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<u8>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        refresh: bool,
    },
    /// 쪽 번호(N2, 혼자 온다). `pos`: 0 없애기, 1~3 위(왼쪽·가운데·오른쪽), 4~6 아래, 7~10 바깥·안쪽. `style`: 번호
    /// 모양(HWP 표 134, 0 = 1·2·3), `dash`: 양옆 줄표. 구역에 있으면 그 자리에서 고치고 없으면 구역 첫 쪽에 넣는다.
    /// 앞뒤 글자와 사용자 기호는 지킨다. 이미 그런 상태면 아무것도 하지 않는다.
    #[serde(rename_all = "camelCase")]
    SetPageNumber {
        section: u32,
        pos: u8,
        style: u8,
        dash: bool,
        /// 새로 놓은 문단. 엔진이 고르고 기록(다시 하기)에만 쓴다. 화면은 보내지도 받지도 않는다.
        #[serde(skip)]
        para: Option<u32>,
    },
    /// 용지와 여백(N4). 구역 하나의 값을 모두 준다(바꾸지 않을 값은 `doc_page_setup`이 준 것 그대로). `width`·`height`는 세로로
    /// 놓았을 때의 크기이고 가로(`landscape`)면 서로 바꿔 쓴다. 음수, 5m를 넘는 용지, 본문 폭이나 높이가 30mm보다 작아지는
    /// 값은 `BAD_ARGS`. 원본에 심을 수 없는 구역이면 `PART_LOCKED`. 바꾼 모습 그대로 저장할 수 없는 문서면
    /// `NOT_EDITABLE`이고 문서는 명령 전 그대로다(다른 편집은 된다). 지금과 같은 값이면 아무것도 하지 않는다.
    #[serde(rename_all = "camelCase")]
    SetPage { section: u32, width: i32, height: i32, landscape: bool, margins: PageMargins },
    // ---- 머리말·꼬리말(N5 ④, 저마다 혼자 온다. `InsertZoneField`는 글 명령과 섞어도 된다) ----
    /// `page`쪽(0부터)이 든 구역에 빈 머리말(꼬리말)을 하나 만든다. 답의 커서는 그 처음이다(`zone` 붙음). 바로 이어 친 글은 시간과
    /// 상관없이 이것과 한 묶음이라 되돌리기 한 번에 함께 사라진다. 적용 쪽은 양쪽이고, 다른 홀짝 쪽에만 이미 있으면 이 쪽의
    /// 홀짝이다. 이미 있으면(감춘 것, 앞 구역에서 이어받은 것도) `BAD_ARGS`, 놓을 열린 문단이 없으면 `PART_LOCKED`, 만들어도 이
    /// 쪽에 보이지 않으면 `ZONE_UNSUPPORTED`. 실패하면 문서는 그대로다.
    #[serde(rename_all = "camelCase")]
    MakeZone {
        page: u32,
        which: MarginKind,
        /// 놓을 곳. 엔진이 고르고 기록(다시 하기)에만 쓴다. 화면은 보내지도 받지도 않는다.
        #[serde(skip)]
        spot: Option<ZoneSlot>,
    },
    /// `at`이 가리키는 머리말(꼬리말) 하나를 통째로 지운다(안의 표·그림까지).
    #[serde(rename_all = "camelCase")]
    DropZone { at: TextPos },
    /// 켜면 `at`의 것을 홀수 쪽용과 짝수 쪽용 둘로 나누고(글은 같다), 끄면 `at`의 것을 양쪽용으로 바꾸고 나머지 하나를 지운다.
    /// 이미 그런 상태면 아무것도 하지 않는다. 안에 표·그림 따위가 있으면 나누지 않는다(`ZONE_UNSUPPORTED`).
    #[serde(rename_all = "camelCase")]
    SplitOddEven { at: TextPos, on: bool },
    /// 구역 첫 쪽에서 머리말(꼬리말)을 감춘다(`on`)·보인다. 감추기의 다른 값은 그대로다. 구역 정의의 감추기로 꺼진 것이면
    /// `ZONE_UNSUPPORTED`. 이미 그런 상태면 아무것도 하지 않는다.
    #[serde(rename_all = "camelCase")]
    HideOnFirst {
        section: u32,
        which: MarginKind,
        on: bool,
        /// 감추기를 새로 놓을 문단(`MakeZone.spot`과 같은 뜻).
        #[serde(skip)]
        para: Option<u32>,
    },
    /// 머리말·꼬리말 안 `at`에 쪽 번호 필드를 넣는다. 글자 하나로 센다.
    #[serde(rename_all = "camelCase")]
    InsertZoneField {
        at: TextPos,
        /// 태그가 `kind`라서 JSON 열쇠는 `field`다(`TableBorder`와 같다).
        #[serde(rename = "field")]
        kind: ZoneField,
    },
    // ---- 각주(N6 ②, 본문과 본문 표의 칸) ----
    /// `at`(본문이나 칸)의 커서 자리에 각주를 하나 넣는다. 혼자 온다. 답의 커서는 그 각주의 번호 바로 뒤다(`zone` 붙음). `after`는 `Caret.after`와
    /// 같다. 같은 구역의 뒤 번호와, 이어 세는 뒤 구역의 번호가 함께 바뀐다. 넣을 수 없는 까닭은 `FormatState.no_note`가 먼저 말한다.
    #[serde(rename_all = "camelCase")]
    MakeNote {
        at: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u32>,
    },
    /// 각주 하나를 통째로 지운다. 혼자 온다. `at`이 각주 안이면 그 각주이고, 본문이나 칸이면 `at`에 달린 각주 `control`(그 문단의 컨트롤
    /// 순번)이다. 답의 커서는 번호가 있던 자리다.
    #[serde(rename_all = "camelCase")]
    DropNote {
        at: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        control: Option<u32>,
    },
    /// `at`(본문이나 칸)에 달린 각주(본문이면 미주도) `control`의 번호 바로 뒤에 글을 넣는다. 번호는 `offset`에 들지 않아 `InsertText`는 늘 번호 앞에 넣는다.
    #[serde(rename_all = "camelCase")]
    InsertTextAfter { at: TextPos, control: u32, text: String },
    // ---- 미주(본문 문단에 바로) ----
    /// `at`(본문)의 커서 자리에 미주를 하나 넣는다. 나머지는 `MakeNote`와 같다. 넣을 수 없는 까닭은 `FormatState.no_endnote`가 먼저 말한다.
    #[serde(rename_all = "camelCase")]
    MakeEndnote {
        at: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u32>,
    },
    /// 미주 하나를 통째로 지운다. 나머지는 `DropNote`와 같다.
    #[serde(rename_all = "camelCase")]
    DropEndnote {
        at: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        control: Option<u32>,
    },
    /// 한 문단 안 `[start, end)`의 글에 메모를 단다(hwp와 hwpx의 본문이나 본문 최상위 표의 칸). 혼자 온다. `text`는 앞뒤의 빈 줄을 떼고 1~4,000자,
    /// 줄은 `\n`으로 나눈다. `author`는 비어도 된다. 달 수 없는 까닭은 `FormatState.no_memo`가 먼저 말한다.
    #[serde(rename_all = "camelCase")]
    AddMemo {
        start: TextPos,
        end: TextPos,
        text: String,
        #[serde(default)]
        author: String,
        /// 단 시각(유닉스 ms). 처음 실행할 때 엔진이 적어 다시 하기가 같은 메모를 만든다.
        #[serde(skip)]
        time: Option<u64>,
    },
    /// 단 메모의 글을 바꾼다. `at`과 `number`는 `doc_memos`가 준 메모의 `start`와 `number`다. 혼자 온다. `text`의 규칙은 `AddMemo`와 같다. 쓴
    /// 사람과 단 때는 그대로다. 바꿀 수 없는 메모는 `Memo.no_edit`이 먼저 말한다.
    #[serde(rename_all = "camelCase")]
    SetMemo { at: TextPos, number: u32, text: String },
    /// 메모 하나를 지운다. 걸린 글은 남는다. 가리키는 법은 `SetMemo`와 같고 혼자 온다. 지울 수 없는 메모는 `Memo.no_drop`이 먼저 말한다.
    #[serde(rename_all = "camelCase")]
    DropMemo { at: TextPos, number: u32 },
    /// 한 문단 안 `[start, end)`의 글에 링크를 걸고 링크답게 꾸민다(파란 글자와 밑줄). 자리는 `AddMemo`와 같고 혼자 온다. `address`는 웹이나 메일
    /// 주소(`link::openable`이 여는 것), 또는 문서에 있는 책갈피를 가리키는 `#이름`이다. 범위(커서도 된다)가 링크 하나의 안이면 그 링크의 주소를
    /// 바꾸고, 링크를 통째로 품으면 새 링크로 바꾸며, 반만 걸치면 받지 않는다. `address`가 없으면 범위에 닿은 링크를 떼고 글은 남긴다.
    /// 마크다운에서는 꾸미지 않고, `#이름`은 문서의 제목이다.
    #[serde(rename_all = "camelCase")]
    SetLink {
        start: TextPos,
        end: TextPos,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
    },
    /// 글 자리에 책갈피를 단다. 자리는 `AddMemo`와 같고 혼자 온다. 이름은 앞뒤 빈칸을 떼고 1~`BOOKMARK_NAME_MAX`자이며 문서에 하나뿐이어야 한다.
    #[serde(rename_all = "camelCase")]
    AddBookmark { at: TextPos, name: String },
    /// 책갈피 하나를 지운다. `at`과 `name`은 `doc_bookmarks`가 준 것이다. 혼자 온다. 글과, 그 책갈피로 가는 링크는 남는다.
    #[serde(rename_all = "camelCase")]
    DropBookmark { at: TextPos, name: String },
}

/// 책갈피 이름의 길이(글자).
pub const BOOKMARK_NAME_MAX: usize = 100;

/// 고른 글에 메모를 달 수 없는 까닭(`FormatState.no_memo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoMemo {
    /// 칸 안의 표, 글상자, 각주·미주, 머리말·꼬리말 안이다.
    Place,
    /// 그 문단이 통째로 열려 있지 않거나(보기만 하는 문서도) 메모를 끼울 자리를 알 수 없다.
    Locked,
    /// 문단 둘 이상을 골랐다.
    Many,
    /// 고른 글에 이미 메모가 있다.
    Taken,
    /// 고른 글이 링크나 누름틀, 책갈피에 반만 걸쳤다(hwp만).
    Crossed,
    /// 아직 메모를 달지 못하는 형식이다.
    Format,
}

/// 각주를 넣거나(본문이나 칸) 지울(각주 안) 수 없는 까닭(`FormatState.no_note`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoNote {
    /// 칸 안의 표, 다단이 있는 구역의 칸, 머리말·꼬리말 안이다.
    Place,
    /// 그 문단이 통째로 열려 있지 않다(보기만 하는 문서도).
    Locked,
    /// 지금 번호가 우리가 세는 번호와 달라, 넣으면 다른 번호까지 달라진다.
    Numbers,
}

/// 미주를 넣거나(본문) 지울(미주 안) 수 없는 까닭(`FormatState.no_endnote`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoEndnote {
    /// 본문 문단이 아니다(표 칸, 글상자, 머리말·꼬리말, 각주 안).
    Place,
    /// 구역이 여럿이거나 미주가 놓이는 단들의 너비가 서로 다른 문서다(`EndnoteShut::Layout`과 같다).
    Layout,
    /// 그 문단이 통째로 열려 있지 않다(보기만 하는 문서도).
    Locked,
    /// 지금 번호가 우리가 세는 번호와 달라, 넣으면 다른 번호까지 달라진다.
    Numbers,
}

/// 머리말·꼬리말에 넣는 필드.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZoneField {
    /// 지금 쪽 번호.
    Page,
    /// 모두 몇 쪽.
    Pages,
}

/// 새 머리말·꼬리말을 놓을 곳(`EditCmd::MakeZone`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ZoneSlot {
    pub section: u32,
    pub para: u32,
    pub apply: ApplyPages,
}

/// 용지 여백(HWPUNIT).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageMargins {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    pub header: i32,
    pub footer: i32,
    /// 제본 여백.
    pub gutter: i32,
}

/// 쪽 하나의 본문 상자. `PageBox`와 같은 단위(px@96dpi, 쪽 왼쪽 위가 0,0).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 물은 쪽이 든 구역의 지금 용지와 여백(`doc_page_setup`의 결과). 값의 뜻은 `EditCmd::SetPage`와 같다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSetup {
    pub doc_id: DocId,
    pub revision: u64,
    pub section: u32,
    /// 문서의 구역 수.
    pub sections: u32,
    pub width: i32,
    pub height: i32,
    pub landscape: bool,
    pub margins: PageMargins,
    /// 물은 쪽에서 본문이 실제로 놓인 자리(가로·맞쪽·제본 여백까지 조판이 정한 그대로).
    pub body: BodyBox,
    /// 맞쪽 제본의 짝수 쪽이라 왼쪽 여백이 오른쪽에, 오른쪽 여백이 왼쪽에 놓였다.
    pub mirrored: bool,
    /// 이 구역 본문에서 본문 폭보다 넓은 표의 수(표 안의 표는 세지 않는다).
    pub wide: u32,
    /// 바꿀 수 없다(보기만 하는 문서이거나, 원본에 용지 값을 심거나 본문 줄을 새 폭에 맞출 수 없는 구역).
    pub locked: bool,
}

/// 용지 폭·높이의 최대(5m)와 본문 폭·높이의 최소(30mm). HWPUNIT.
pub const PAGE_MAX_HU: i32 = 1_417_323;
pub const BODY_MIN_HU: i32 = 8504;

// ---- M3d 글자·문단 모양과 스타일 ----

/// 크기(HWPUNIT, 1pt = 100) 범위.
pub const SIZE_MIN_HU: u32 = 100;
pub const SIZE_MAX_HU: u32 = 409_600;
/// 자간(%) 범위.
pub const SPACING_MIN: i32 = -50;
pub const SPACING_MAX: i32 = 50;
/// 장평(%) 범위.
pub const RATIO_MIN: u32 = 50;
pub const RATIO_MAX: u32 = 200;
/// 줄 간격(%) 최대.
pub const LINE_PCT_MAX: u32 = 500;
/// 들여쓰기(HU) 절댓값 최대. 음수는 내어쓰기.
pub const INDENT_MAX_HU: i32 = 20_000;
/// 왼·오른 여백, 문단 위·아래 간격(HU) 최대.
pub const MARGIN_MAX_HU: i32 = 20_000;
/// 수준 최대(rhwp `paraLevel`은 0~6).
pub const LEVEL_MAX: u8 = 7;
/// `DocCatalog.colors`의 최대 개수.
pub const USED_COLORS_MAX: usize = 4;
/// 문서에 없어도 고를 수 있는 고정 글꼴 목록. 궁서부터 Pretendard까지와 바탕·돋움·굴림은 앱에 실려 있어(`docfonts`) 어느
/// 컴퓨터에서나 제 모양으로 보인다. 나머지는 그 글꼴이 깔린 컴퓨터에서만 제 모양이다.
pub const FIXED_FONTS: [&str; 15] = [
    "함초롬바탕",
    "함초롬돋움",
    "맑은 고딕",
    "바탕",
    "돋움",
    "굴림",
    "궁서",
    "나눔고딕",
    "나눔명조",
    "고운바탕",
    "고운돋움",
    "Pretendard",
    "휴먼명조",
    "HY헤드라인M",
    "HY견고딕",
];

/// 바꿀 값만 Some. 모두 None이면 BAD_ARGS.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharProps {
    pub font: Option<String>,
    pub size: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub color: Option<String>,
    pub spacing: Option<i32>,
    pub ratio: Option<u32>,
    /// 취소선. 마크다운에서는 표시(`~~`), 한글 문서에서는 글자 모양이다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// 형광펜(글자의 음영 색, 한글 문서만): `#rrggbb` 또는 지우기 `none`. 검정과 흰색은 BAD_ARGS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shade: Option<String>,
    /// 줄 안 코드(W3, 마크다운만).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<bool>,
    /// 마크다운의 링크 번호(0이면 뗀다). `EditCmd::SetLink`를 풀며 핵심부가 넣는다. 화면은 보내지도 받지도 않는다.
    #[serde(skip)]
    pub link: Option<u16>,
    /// 통째로 입힐 모양(`EditCmd::PasteFormat`). 엔진이 넣고 기록(다시 하기)에만 쓴다. 있으면 다른 값은 비었다.
    #[serde(skip)]
    pub brush: Option<Brush>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
    Distribute,
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum LineSpacing {
    Percent(u32),
    Fixed(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum HeadSet {
    Off,
    Bullet(u16),
    Number(u16),
    Level(u8),
}

/// 마크다운 문단의 종류(W2). 제목 수준은 1~6(밖이면 BAD_ARGS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum BlockKind {
    Body,
    Heading(u8),
    Bullet,
    Number,
    /// 겹 깊이(0부터)를 정한 글머리표. 핵심부만 쓰고(차례, `session/md_toc.rs`) JSON에는 나오지 않는다.
    #[serde(skip)]
    Nested(u8),
    /// 본문 문단 `para`와 같은 종류, 같은 목록. 핵심부가 ODT의 문단을 합칠 때 끼워 넣는 것이고 화면은 보내지 않는다.
    #[serde(skip)]
    Same(u32),
}

/// 바꿀 값만 Some. 모두 None이면 BAD_ARGS.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParaProps {
    pub align: Option<Align>,
    pub line_spacing: Option<LineSpacing>,
    pub indent: Option<i32>,
    pub margin_left: Option<i32>,
    pub margin_right: Option<i32>,
    pub space_before: Option<i32>,
    pub space_after: Option<i32>,
    pub head: Option<HeadSet>,
    /// `CharProps.brush`와 같다.
    #[serde(skip)]
    pub brush: Option<Brush>,
}

/// 형광펜이 없음(`CharProps.shade`·`CharVals.shade`). null은 "여러 값"이므로 글로 적는다.
pub const NO_SHADE: &str = "none";

/// 범위의 글자 값. 섞이면 None(JSON null).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharMix {
    pub font: Option<String>,
    pub size: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub color: Option<String>,
    pub spacing: Option<i32>,
    pub ratio: Option<u32>,
    pub strike: Option<bool>,
    pub shade: Option<String>,
}

/// 범위 첫 글자의 온전한 글자 값.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharVals {
    pub font: String,
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: String,
    pub spacing: i32,
    pub ratio: u32,
    pub strike: bool,
    /// 형광펜(음영) 색. 없으면 `none`. 화면에 보이지 않는 검정과 흰색도 `none`이다.
    pub shade: String,
}

/// 읽을 때의 줄 간격. `Minimum`·`SpaceOnly`는 `Other`(값 없음)이고 명령으로는 만들지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum LineSpacingVal {
    Percent(u32),
    Fixed(u32),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HeadKind {
    None,
    Bullet,
    Number,
    Outline,
}

/// 범위의 문단 값. 섞이면 None(JSON null).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParaMix {
    pub align: Option<Align>,
    pub line_spacing: Option<LineSpacingVal>,
    pub indent: Option<i32>,
    pub margin_left: Option<i32>,
    pub margin_right: Option<i32>,
    pub space_before: Option<i32>,
    pub space_after: Option<i32>,
    pub head: Option<HeadKind>,
    pub level: Option<u8>,
}

/// 범위 첫 문단의 온전한 문단 값(`ParaMix`와 같은 이름, Option 없음).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParaVals {
    pub align: Align,
    pub line_spacing: LineSpacingVal,
    pub indent: i32,
    pub margin_left: i32,
    pub margin_right: i32,
    pub space_before: i32,
    pub space_after: i32,
    pub head: HeadKind,
    pub level: u8,
}

/// `doc_format`의 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatState {
    pub doc_id: DocId,
    pub revision: u64,
    pub chars: CharMix,
    pub chars_first: CharVals,
    pub paras: ParaMix,
    pub paras_first: ParaVals,
    pub style: Option<u32>,
    /// 범위의 문단이 모두 잠김(또는 보기 전용).
    pub locked: bool,
    /// 범위의 첫 문단이 쪽 나누기로 새 쪽에서 시작하는가(N1). 표 칸 안이면 늘 거짓.
    pub page_break: bool,
    /// 마크다운과 ODT에서 범위의 문단의 종류(W2). 다른 형식이거나, 바꿀 수 없거나, 여러 종류가 섞였으면 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<BlockKind>,
    /// 마크다운에서 범위(커서면 앞 글자)의 글이 모두 취소선인가(W3). 다른 형식이면 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// `strike`와 같은 물음을 줄 안 코드에.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<bool>,
    /// 범위의 첫 자리에 각주를 넣을(각주 안이면 그 각주를 지울) 수 없는 까닭(N6 ②). 할 수 있으면 json에 키가 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_note: Option<NoNote>,
    /// `no_note`와 같은 물음을 미주에.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_endnote: Option<NoEndnote>,
    /// 범위의 글에 메모를 달 수 없는 까닭. 달 수 있으면 json에 키가 없다. 커서뿐이면 그 자리만 보고 답한다(메모는 고른 글에 단다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_memo: Option<NoMemo>,
    /// 커서가 형광펜(글자의 음영)을 칠한 글의 안(가장자리는 아니다)에 있으면 그 문단에서 같은 색으로 이어진 글자 `[처음, 끝)`. 없으면
    /// json에 키가 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shade_run: Option<(u32, u32)>,
    /// 범위(커서면 그 앞뒤 글자)에 한컴에서 칠한 형광펜이 있는가. 글자 모양이 아니라 글 사이의 표지라 우리는 지키기만 한다. 거짓이면
    /// json에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pen_mark: bool,
    /// 스타일을 입힐 수 있는 문단이 범위에 하나도 없는가(`ApplyStyle`이 거절한다): 글만 고칠 수 있는 표의 칸, 표 안의 표, 머리말·꼬리말·
    /// 각주·글상자, 그리고 `locked`일 때. 거짓이면 json에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_style: bool,
    /// 범위(커서면 그 자리)에 닿은 링크가 하나뿐이면 그 주소(책갈피면 `#이름`). `SetLink`가 바꾸거나 떼는 것이다. 없으면 json에 키가 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// `doc_page_number`의 결과: 물은 쪽이 든 구역의 쪽 번호(N2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageNumberState {
    pub doc_id: DocId,
    pub revision: u64,
    pub section: u32,
    /// 자리. 0이면 쪽 번호가 없다(`style`·`dash`는 뜻이 없다).
    pub pos: u8,
    pub style: u8,
    pub dash: bool,
    /// 바꿀 수 없음(보기 전용이거나, 고칠 문단이 지켜야 할 내용이라 놓을 곳이 없음).
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleItem {
    pub id: u32,
    pub name: String,
}

/// `doc_catalog`의 결과. 수정 번호마다 한 번 계산한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocCatalog {
    pub doc_id: DocId,
    pub revision: u64,
    pub styles: Vec<StyleItem>,
    /// 고를 수 있는 글꼴: 문서의 한글 글꼴 표와 고정 후보(`FIXED_FONTS`).
    pub fonts: Vec<String>,
    /// 문서의 한글 글꼴 표 가운데 글에 쓰인 것만.
    pub doc_fonts: Vec<DocFont>,
    pub colors: Vec<String>,
    pub bullet: Option<u16>,
    pub numbering: Option<u16>,
    pub font_addable: bool,
}

/// 문서 글꼴 표의 이름과 그 글꼴로 그릴 때 쪽 그림(SVG)에 적히는 첫 이름. rhwp는 화면에 없을 글꼴을 비슷한 것으로 바꿔 적는다
/// (신명 중명조 → HY신명조). 그대로면 둘이 같다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocFont {
    pub name: String,
    pub drawn: String,
}

/// `doc_format`·`doc_copy_format`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatArgs {
    pub doc_id: DocId,
    pub start: TextPos,
    pub end: TextPos,
}

/// `doc_copy_rich`의 인자. `revision`은 화면이 `from..to`를 고른 문서의 수정 번호다.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyRichArgs {
    pub doc_id: DocId,
    pub revision: u64,
    pub from: TextPos,
    pub to: TextPos,
}

/// 서식까지 기억하는 글의 최대 길이(UTF-16 단위. 화면이 복사해 두는 글의 한도와 같다).
pub const RICH_TEXT_MAX: usize = 1 << 20;

/// `doc_copy_rich`의 결과. 기억하지 않았으면(고친 뒤의 낡은 자리, 빈 글, 너무 긴 글, 마크다운·odt) null이 온다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichCopy {
    /// `EditCmd::PasteRich.clip`. 앱 전체에서 마지막 하나만 기억한다.
    pub clip: u32,
    /// `doc_text`와 같은 글. 클립보드의 글이 이것과 같을 때만 붙인다.
    pub text: String,
    pub dropped: Dropped,
}

/// 고른 범위에 있지만 옮기지 않는 것의 수. `fields`(링크·메모·누름틀 따위)는 보이는 글만 옮긴다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dropped {
    pub tables: u32,
    pub pictures: u32,
    pub notes: u32,
    pub fields: u32,
    /// 도형, 글상자, 수식 따위.
    pub others: u32,
}

/// `doc_copy_cells`의 인자. `revision`은 화면이 칸을 고른 문서의 수정 번호다.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyCellsArgs {
    pub doc_id: DocId,
    pub revision: u64,
    pub table: TableRef,
    pub range: CellRange,
}

/// `doc_copy_cells`의 결과. 뜨지 않았으면(고친 뒤의 낡은 자리, 마크다운·odt) null이 온다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellsCopy {
    /// `EditCmd::TablePaste.clip`. 앱 전체에서 마지막 하나만 기억한다.
    pub clip: u32,
    pub rows: u16,
    pub cols: u16,
    /// 칸 안에 표나 그림, 도형이 들었다.
    pub objects: bool,
    pub dropped: Dropped,
}

/// 표를 글과 어울리는 방식.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TablePlacement {
    /// 글자처럼.
    Inline,
    /// 글 사이에(자리 차지).
    Block,
    /// 글이 옆으로 흐르게(둘러싸기).
    Wrap,
}

/// `doc_catalog`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogArgs {
    pub doc_id: DocId,
}

// ---- M3c 그림 넣기 ----

/// 그림 하나의 최대 바이트(20MB).
pub const PICTURE_MAX_BYTES: usize = 20 * 1024 * 1024;
/// 앱이 화면에 읽어 줄 그림 파일의 최대 바이트(100MB). 화면이 PNG·JPEG로 바꾸면 작아질 수 있는 형식(TIFF, HEIC 등) 때문에 넣는
/// 한도(`PICTURE_MAX_BYTES`)보다 크다.
pub const PICTURE_SOURCE_MAX_BYTES: u64 = 100 * 1024 * 1024;
/// 그림 한 변의 최대 픽셀.
pub const PICTURE_MAX_SIDE_PX: u32 = 30_000;
/// 그림 표가 되돌리기 기록 밖에서 남겨 두는 가장 최근 올린 그림 수.
pub const PICTURE_STORE_SPARE: usize = 8;
/// `doc_pictures` 한 번에 물을 수 있는 쪽 수.
pub const PICTURES_PAGES_MAX: usize = 8;
/// 1px(96dpi) = 75 HWPUNIT(1/7200인치).
pub const HU_PER_PX: u32 = 75;
/// 가장 작은 그림 한 변(8px).
pub const PICTURE_MIN_HU: u32 = 600;
/// 자르기의 몫 전체(만분율).
pub const PICTURE_CROP_FULL: u32 = 10_000;

/// 그림 표의 이름(바이트 SHA-256 16진 64글자).
pub type PicName = String;

/// 그림 형식. 확장자가 아니라 내용으로 가린다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PicFormat {
    Png,
    Jpeg,
    Gif,
    Bmp,
}

/// 올린 그림의 정보.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicInfo {
    pub name: PicName,
    pub format: PicFormat,
    pub width_px: u32,
    pub height_px: u32,
    pub bytes: u64,
}

/// 그림 배치. `Inline` 글자처럼, `Wrap` 둘러싸기, `Front` 글 위에.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Placement {
    Inline,
    Wrap,
    Front,
}

/// 그림 하나의 자리: 최상위 문단(`para`), 칸 길(`cell`, 본문이면 빈 것), 가장 안쪽 문단의 컨트롤 순번.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicRef {
    pub section: u32,
    pub para: u32,
    pub cell: Vec<CellStep>,
    pub control: u32,
}

/// `pic_put`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicPutArgs {
    pub doc_id: DocId,
    pub data_b64: String,
}

/// `doc_pictures`의 인자. `pages`는 0~8개.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicturesArgs {
    pub doc_id: DocId,
    pub pages: Vec<u32>,
}

/// 쪽 위 그림 하나. 쪽 px@96dpi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicItem {
    pub at: PicRef,
    /// 그림 컨트롤의 글 자리(Esc 뒤 커서).
    pub anchor: TextPos,
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub placement: Placement,
    pub z: i32,
    /// 원래 픽셀 크기(못 읽으면 None).
    pub natural: Option<[u32; 2]>,
    /// 고칠 수 없음(보기 전용 문서, 또는 그림이 사는 단위가 잠김).
    pub locked: bool,
    /// 그림이 아니라 글상자다. 테두리를 눌러야 골라지고, 안을 누르면 글을 고친다.
    #[serde(rename = "box", default, skip_serializing_if = "std::ops::Not::not")]
    pub boxed: bool,
    /// 글상자 안에 놓인 그림이다. 늘 글자처럼 놓이고 캡션을 달 수 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_box: bool,
    /// 글상자의 선과 배경.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<BoxLook>,
    /// 그림이 잘리고 돌아간 모양(글상자에는 없다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<PicShape>,
    /// 그림의 캡션(글상자에는 싣지 않는다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<CaptionInfo>,
    /// 이 그림 위에 그려진 글상자들의 네모 `[x, y, width, height]`. 그 안을 누르면 그림이 아니라 글상자의 글을 누른 것이다.
    pub over: Vec<[f32; 4]>,
}

/// 원래 그림의 네 변에서 잘라 낸 몫(`PICTURE_CROP_FULL`분율). 변은 그림을 바로 세웠을 때 보이는 대로다(뒤집힌 그림은 뒤집힌 대로).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicCrop {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// 캡션의 글자 수 상한.
pub const CAPTION_MAX_CHARS: usize = 500;

/// 캡션이 놓이는 쪽.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptionSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// 캡션에서 바꿀 것. `text`는 번호 뒤의 글이다(한 줄).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionSet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<CaptionSide>,
}

/// 지금 캡션. `text`는 번호 뒤의 글이다. `fixed`면 다른 것이 섞여 글과 자리를 고칠 수 없고 없애기만 된다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionInfo {
    pub text: String,
    pub side: CaptionSide,
    pub fixed: bool,
}

/// 그림이 뒤집힌 모양. 먼저 뒤집고 그다음 돌린다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicFlip {
    /// 왼쪽과 오른쪽.
    pub horz: bool,
    /// 위와 아래.
    pub vert: bool,
}

/// 그림이 잘리고 돌아가고 뒤집힌 모양.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PicShape {
    /// 어디까지가 원래 그림인지 알 수 없으면 None이고, 그런 그림은 자를 수 없다.
    pub crop: Option<PicCrop>,
    /// 시계 방향으로 돌아간 각도(0~359).
    pub angle: u32,
    pub flip: PicFlip,
}

/// 글상자에 줄 선. `line`이 없으면 선을 없앤다. 정하지 않은 값은 지금 선의 것이고, 선이 없던 글상자면 실선 0.12mm 검정이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxEdge {
    pub line: Option<BorderLine>,
}

/// 글상자에 줄 배경. `color`(`#rrggbb`)가 없으면 배경을 없앤다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxFill {
    pub color: Option<String>,
}

/// 글상자의 지금 선과 배경.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxLook {
    /// 선이 없으면 None. 화면이 고를 수 없는 종류의 선이면 `style`이 없고, 굵기는 가장 가까운 것이다.
    pub line: Option<BorderLine>,
    /// 한 가지 색으로 칠한 배경(`#rrggbb`).
    pub fill: Option<String>,
    /// 그러데이션이나 그림, 무늬로 칠했다.
    pub fancy: bool,
}

/// 한 쪽의 그림 목록.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePics {
    pub page: u32,
    pub pictures: Vec<PicItem>,
}

/// `doc_pictures`의 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePictures {
    pub doc_id: DocId,
    pub revision: u64,
    pub pages: Vec<PagePics>,
}

// ---- M3e 표 고치기 ----

pub const TABLE_MAX_ROWS: u16 = 200;
pub const TABLE_MAX_COLS: u16 = 20;
pub const SPLIT_MAX: u16 = 10;
pub const CELL_MIN_TEXT_HU: u32 = 1_000;
/// 칸 안 여백 한 변의 상한(20mm).
pub const CELL_PAD_MAX_HU: u16 = 5_669;
/// 제목 줄 수의 상한. 제목 줄이 쪽 하나를 채우면 쪽마다 한 줄씩만 나아가 쪽 수가 줄 수만큼 는다.
pub const TITLE_ROWS_MAX: u16 = 10;
pub const NEW_TABLE_SIDE_GAP_HU: u32 = 566;
pub const TABLES_PAGES_MAX: usize = 8;

/// 표 자리. M3c `PicRef`와 같은 꼴(section, para, cell, control).
pub type TableRef = PicRef;

/// 표 안 칸 하나의 격자 좌표.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellAt {
    pub row: u16,
    pub col: u16,
}

/// 양끝 포함. top ≤ bottom, left ≤ right가 아니면 BAD_ARGS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellRange {
    pub top: u16,
    pub left: u16,
    pub bottom: u16,
    pub right: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BorderKind {
    All,
    Outside,
    None,
}

/// 테두리 선. 없는 값은 그 표에서 가장 많이 쓰인 선의 것이다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderLine {
    pub style: Option<LineStyle>,
    /// `BORDER_WIDTHS`의 순번.
    pub width: Option<u8>,
    /// `#rrggbb`.
    pub color: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineStyle {
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
    LongDash,
    Double,
    Triple,
}

/// 한글이 쓰는 테두리 굵기의 수: 0.1, 0.12, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.7, 1, 1.5, 2, 3, 4, 5mm.
pub const BORDER_WIDTHS: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EqualAxis {
    Width,
    Height,
}

/// 줄 높이로 정할 수 있는 값(HU). 아래는 rhwp가 받는 가장 낮은 값, 위는 200mm.
pub const ROW_HEIGHT_HU: std::ops::RangeInclusive<u32> = 200..=56_693;

/// 칸 글이 칸 높이의 어디에 놓이는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CellAlign {
    Top,
    Middle,
    Bottom,
}

/// 칸의 안 여백(HU, 0~`CELL_PAD_MAX_HU`). 없는 변은 그대로 둔다. 하나는 있어야 한다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellPad {
    pub left: Option<u16>,
    pub right: Option<u16>,
    pub top: Option<u16>,
    pub bottom: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellSel {
    pub table: TableRef,
    pub range: CellRange,
}

/// `doc_tables`의 인자. `pages`는 0~8개.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TablesArgs {
    pub doc_id: DocId,
    pub pages: Vec<u32>,
}

/// 쪽 위 칸 하나. 쪽 px@96dpi(이 쪽에 보이는 부분).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCellBox {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 최소 칸 너비 px.
    pub min_w: f32,
    pub align: CellAlign,
    /// 칸 첫 글 자리.
    pub start: TextPos,
    /// 칸 마지막 문단 끝.
    pub end: TextPos,
}

/// 쪽 위 표 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableItem {
    pub at: TableRef,
    /// 표 컨트롤의 글 자리.
    pub anchor: TextPos,
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rows: u16,
    pub cols: u16,
    /// 0 = 본문 표, 1 = 칸 안 표, …
    pub depth: u8,
    /// 글상자 안의 표다(그 표의 칸에 든 표도). 표의 자리와 크기, 제목 줄, 캡션은 바꿀 수 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_box: bool,
    /// 놓일 자리 너비 px(오른쪽 끝 금 끌기 상한).
    pub place_w: f32,
    pub locked: bool,
    /// 쪽을 넘으면 되풀이할 맨 위 줄 수.
    pub title_rows: u16,
    /// 쪽을 넘으면 나뉘는가. 거짓이면 제목 줄이 있어도 되풀이될 일이 없다.
    pub splits: bool,
    pub placement: TablePlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<CaptionInfo>,
    pub cells: Vec<TableCellBox>,
    /// 이 표 위에 그려진 글상자의 네모 `[x, y, width, height]`(쪽 px). 이 안을 누르면 글상자다.
    pub over: Vec<[f32; 4]>,
}

/// 한 쪽의 표 목록. 바깥 표가 먼저.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTables {
    pub page: u32,
    pub tables: Vec<TableItem>,
}

/// `doc_tables`의 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocTables {
    pub doc_id: DocId,
    pub revision: u64,
    pub pages: Vec<PageTables>,
}

/// 앱의 파일 고르기·끌어 놓기로 받은 그림 묶음(`picture_dialog`, `pictures_from_drop`). 경로는 앱이 들고 있고 화면은 묶음 번호와
/// 순번으로 바이트를 하나씩 받는다(`picture_read`). 비었으면 `pick`은 0이다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedPictures {
    pub pick: u64,
    pub files: Vec<PickedFile>,
}

/// 묶음의 파일 하나. `name`은 파일 이름(경로 아님), `bytes`는 받을 때의 크기.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedFile {
    pub name: String,
    pub bytes: u64,
}

/// 찾은 곳 목록의 상한. 넘으면 `truncated`이고 `total`은 실제 수.
pub const FIND_MAX_MATCHES: usize = 2000;
/// `doc_find_rects` 한 번에 물을 수 있는 범위 수.
pub const FIND_RECTS_MAX: usize = 64;
/// 찾을 말 길이 상한(스칼라 수).
pub const FIND_QUERY_MAX_CHARS: usize = 256;

/// `doc_find`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindArgs {
    pub doc_id: DocId,
    pub query: String,
    /// 없으면 모두 끈 것.
    #[serde(default)]
    pub options: FindOptions,
    /// 앞에서부터 이만큼은 세기만 하고 그 뒤의 것을 준다(받은 것이 전부가 아닐 때 이어 받는다). 수정 번호가 같아야 이어진다.
    #[serde(default)]
    pub skip: u32,
}

/// 찾는 법. 묶음 빈칸과 고정폭 빈칸은 늘 보통 빈칸과 같게 본다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindOptions {
    /// 빈칸을 빼고 견준다. 찾은 자리는 맞은 첫 글자부터 끝 글자까지다(사이의 빈칸은 든다).
    pub ignore_space: bool,
    /// 대소문자를 가린다.
    pub match_case: bool,
    /// 끝이 숫자나 로마자면 거기 이어진 숫자·로마자가 없어야 한다("3"은 "13"에서 맞지 않는다). 한글에는 뜻이 없다.
    pub whole_word: bool,
}

/// 찾은 곳이 든 그릇. 본문과 본문 표의 칸이면 없다. 머리말 안의 것은 무엇이든 머리말이고, 각주에 든 글상자는 각주다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindZone {
    Header,
    Footer,
    Footnote,
    Endnote,
    TextBox,
    /// 표·그림·도형의 캡션. 글을 고칠 수 없다(늘 잠긴 곳). 걸음의 `cell`은 `CAPTION_STEP`이다.
    Caption,
}

/// 캡션에서 찾은 곳의 걸음(`CellStep.cell`). 글 자리가 아니라 다른 물음에는 `BAD_POSITION`이다.
pub const CAPTION_STEP: u32 = u32::MAX;

/// 찾은 곳 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindMatch {
    pub start: TextPos,
    pub end: TextPos,
    /// 찾은 자리의 지금 글(찾을 말과 대소문자가 다를 수 있다). `ReplaceRange.expect`로 그대로 돌려보낸다.
    pub text: String,
    /// 그려진 쪽의 길잡이(찾은 것이 든 최상위 문단의 처음과 끝). 머리말·꼬리말이면 그것이 처음(끝으로) 보이는 쪽이고, 모르면 없다.
    pub page: Option<u32>,
    pub last_page: Option<u32>,
    pub locked: bool,
    /// 본문과 표 칸이면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<FindZone>,
    /// 어느 쪽에도 그려지지 않는 머리말·꼬리말이다(홀짝이 맞는 쪽이 없거나 다른 것에 가렸다). 거짓이면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// `doc_find`의 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindResult {
    pub doc_id: DocId,
    pub revision: u64,
    pub total: u32,
    pub truncated: bool,
    pub matches: Vec<FindMatch>,
}

/// 네모를 물을 범위.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindRange {
    pub start: TextPos,
    pub end: TextPos,
}

/// `doc_find_rects`의 인자. `ranges`는 0~64개.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindRectsArgs {
    pub doc_id: DocId,
    pub ranges: Vec<FindRange>,
    /// 보고 있는 쪽(처음과 끝, 0부터). 머리말·꼬리말은 쪽마다 그려지므로 이 쪽들의 네모를 모두 준다. 없으면 한 쪽의 것만.
    #[serde(default)]
    pub pages: Option<(u32, u32)>,
}

/// `doc_find_rects`의 결과. 범위마다 네모 열(맞지 않거나 글 자리가 아니라 네모를 모르는 범위는 `[]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindRects {
    pub doc_id: DocId,
    pub revision: u64,
    pub rects: Vec<Vec<SelRect>>,
}

/// 공문 표기 검사 결과의 상한. 넘으면 앞의 것만 주고 `total`은 실제 수.
pub const CHECK_MAX_FINDINGS: usize = 2000;

/// 표기 검사에서 찾은 곳 하나(K1). `fix`가 있고 `locked`가 아니면 `ReplaceRange { start, end, text: fix, expect: text }`로 고친다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckFinding {
    pub id: u32,
    pub rule: crate::check::Rule,
    pub start: TextPos,
    pub end: TextPos,
    /// 그 자리의 지금 글.
    pub text: String,
    pub message: String,
    /// 고친 글. 없으면 알리기만 한다.
    pub fix: Option<String>,
    /// "모두 고치기"에 들어가는가.
    pub sure: bool,
    pub page: Option<u32>,
    pub last_page: Option<u32>,
    pub locked: bool,
}

/// `doc_check`의 결과. 문서 차례.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub doc_id: DocId,
    pub revision: u64,
    pub total: u32,
    pub findings: Vec<CheckFinding>,
}

/// 메모를 고치거나 지울 수 없는 까닭(`Memo.no_edit`·`no_drop`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MemoFixed {
    /// 본문이나 본문 최상위 표의 칸이 아니거나, 여러 문단에 걸친 메모다.
    Place,
    /// 걸린 문단이 통째로 열려 있지 않다(보기만 하는 문서도).
    Locked,
    /// 글 말고 다른 것(표, 그림, 링크)이나 여러 모양이 들었거나, 목록이 다 보여 주지 못하는 긴 메모다(고치기만).
    Rich,
    /// 댓글로 이어진 메모다(지우기만).
    Reply,
}

/// 문서의 메모 하나. 커서가 갈 수 없는 자리의 메모면 `start`·`end`·`page`가 없다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memo {
    /// 단 사람. 적히지 않았으면 빈 글.
    pub author: String,
    pub text: String,
    /// 메모가 걸린 글(길면 앞부분).
    pub quote: String,
    pub start: Option<TextPos>,
    pub end: Option<TextPos>,
    pub page: Option<u32>,
    /// 메모 번호. `SetMemo`와 `DropMemo`가 이것과 `start`로 메모를 가리킨다.
    pub number: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_edit: Option<MemoFixed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_drop: Option<MemoFixed>,
}

/// `doc_memos`의 결과. 문서 차례. 너무 많으면 앞의 것만 주고 `total`은 실제 수.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocMemos {
    pub doc_id: DocId,
    pub revision: u64,
    pub total: u32,
    pub memos: Vec<Memo>,
}

/// 책갈피 하나. 커서를 둘 수 없는 자리(칸에 달린 미주 따위)면 `at`이 없고, 재지 못하면 `page`(0부터)가 없다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub name: String,
    pub at: Option<TextPos>,
    pub page: Option<u32>,
    /// `DropBookmark`가 받지 않는가(잠긴 문단, 머리말이나 글상자의 것). 거짓이면 json에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
}

/// `doc_bookmarks`의 결과. 문서 차례. 너무 많으면 앞의 것만 주고 `total`은 실제 수.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocBookmarks {
    pub doc_id: DocId,
    pub revision: u64,
    pub total: u32,
    pub bookmarks: Vec<BookmarkItem>,
}

/// 마크다운 원문 보기(`doc_source`, `/원문`): 지금 저장하면 파일에 적힐 글. 읽기만 한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSource {
    pub doc_id: DocId,
    pub revision: u64,
    pub lines: Vec<SourceLine>,
    /// 너무 길어 싣지 않은 줄 수.
    pub more: u32,
}

/// 원문 한 줄. `para`는 그 줄이 든 화면 문단(구역 0의 최상위 문단)이고, 빈 줄처럼 문단에 들지 않으면 없다. `changed`는 연 때의 파일과 달라진 문단의 줄인가(저장해도 남는다).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceLine {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub para: Option<u32>,
    pub changed: bool,
}

/// `doc_dues`(`/공문`)의 기한 하나. `text`는 적힌 날짜 글 그대로, `label`은 둘레의 글(칸이면 이름표 칸의 글), `span`이면 기간.
/// 문서 글이므로 로그에 남기지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocDue {
    pub start: TextPos,
    pub end: TextPos,
    pub text: String,
    pub label: String,
    pub span: bool,
    /// 거짓이면 기한인지 살펴볼 날짜.
    pub sure: bool,
}

/// `doc_dues`의 결과. 문서 차례. 너무 많으면 살펴볼 날짜부터 덜고 `total`은 실제 수, `sure_total`은 그 가운데 기한의 수. `outside`는 살피지 않은 글(글상자·머리말·각주 따위)의 문단 수.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocDues {
    pub doc_id: DocId,
    pub revision: u64,
    pub total: u32,
    pub sure_total: u32,
    pub dues: Vec<DocDue>,
    pub outside: u32,
}

/// `doc_slot`의 결과: 채울 곳(누름틀) 하나. `start`와 `end`가 같으면 비었고, 다르면 그 사이가 값이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotAt {
    pub start: TextPos,
    pub end: TextPos,
    /// 물은 자리에서 옮겨 갈 곳인가. 그쪽으로 더 갈 곳이 없어 지금 있는 채울 곳을 답했으면 거짓이다.
    pub moved: bool,
    /// 안내문. 적히지 않았으면 빈 글.
    pub guide: String,
    pub filled: bool,
    /// 문서 차례로 몇째인가(1부터)와 모두 몇 군데인가.
    pub index: u32,
    pub total: u32,
    /// 빈 곳의 수.
    pub left: u32,
    /// 빈 곳 가운데 지금 칠 수 있는 것의 수. 이번에 채운 틀에 빈 틀이 맞붙어 있으면 그 자리의 글은 앞 틀에 든다. 그런 빈 곳은 저장하고 다시
    /// 연 뒤에 칠 수 있어 여기서 빠진다.
    pub ready: u32,
    /// 여러 칸짜리 표의 칸에서 물었는데 이곳이 칸의 차례를 어기는가: 그 표에 다음 칸이 있는데 표 밖이거나, 물은 쪽에 없어 처음부터 다시 찾은
    /// 빈 곳이다.
    pub skips: bool,
    /// 채울 곳이 각주나 미주 번호의 바로 뒤에서 시작하면 그 번호(`Caret.after`). 거기에 커서를 둘 때 함께 말해야 친 글이 틀 안에 든다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
}

/// `doc_link_at`의 결과: 누른 자리의 링크.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkAt {
    /// 문서에 적힌 주소(보이는 것).
    pub address: String,
    /// 브라우저(메일 프로그램)에 넘길 주소. 열지 않을 주소면 없다(`link::openable`).
    pub url: Option<String>,
    /// 웹 주소면 여는 곳: 호스트와, 적혀 있으면 포트. 열 때만 있다.
    pub host: Option<String>,
    /// 웹·메일 주소이지만 잘못 적혔거나 가는 곳을 헷갈리게 하는 글자가 있어 열지 않는다.
    pub odd: bool,
    /// 책갈피로 가는 링크(`#이름`)면 그 책갈피의 자리. 문서에 없으면 json에 키가 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<TextPos>,
}

/// 커서 사각형. 쪽 px@96dpi.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaretRect {
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Caret {
    pub pos: TextPos,
    pub rect: Option<CaretRect>,
    /// 커서가 머리말·꼬리말·각주·미주·글상자 안이면 그 종류(N5). 본문과 표 칸이면 없고 json에도 적지 않는다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<CaretZone>,
    /// 커서가 이 자리에 달린 각주나 미주 번호의 뒤에 섰으면 그것(문단의 컨트롤 순번, N6 ②). 번호는 글자로 세지 않아 `pos`만으로는 번호의
    /// 앞뒤를 가릴 수 없다. 번호 앞이거나 번호가 없으면 json에 적지 않는다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
    /// 누른 미주의 글을 고칠 수 없는 까닭(`doc_hit`의 답에만). `zone`이 함께 있으면 커서는 그 미주에 섰고(고르고 복사할 수 있다), 없으면
    /// 들어가지 못해 `pos`는 본문의 그 번호 자리다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shut: Option<EndnoteShut>,
}

/// 미주의 글을 고칠 수 없는 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndnoteShut {
    /// 표 칸이나 글상자에 달렸다.
    Place,
    /// 구역이 여럿이거나 단 너비가 서로 다른 문서다.
    Layout,
    /// 그림·표 같은 개체가 든 문단이다(같은 미주의 다른 문단은 고칠 수 있다).
    Object,
    /// 원본 서식을 지키려고 잠겼다.
    Locked,
}

/// 본문도 표 칸도 아닌 글 자리의 종류(N5). 글 자리는 `TextPos.cell`의 첫 걸음 `{control: 그 컨트롤, cell: 0, para: 안쪽 문단}`이다.
/// 글상자는 걸음의 `cell`이 그 도형 안 글상자의 순번이고(묶음이 아니면 0), 그 안 표의 칸(걸음이 둘 이상)도 `TextBox`다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaretZone {
    Header,
    Footer,
    Footnote,
    Endnote,
    TextBox,
}

/// `doc_caret`의 결과: 네모에 자리의 종류를 붙인 것. 본문과 표 칸이면 `CaretRect`와 json이 같다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaretAt {
    #[serde(flatten)]
    pub rect: CaretRect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<CaretZone>,
    /// 여기에 치면 누름틀 안에 드는가. 거짓이면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slot: bool,
    /// 물은 `after`의 번호가 미주의 것인가(각주면 거짓). 그 번호를 지우는 명령이 둘로 나뉘어 있어 화면이 가린다. 거짓이면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub endnote: bool,
}

/// 쪽의 위 여백(머리말)인가 아래 여백(꼬리말)인가.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarginKind {
    Header,
    Footer,
}

/// 머리말·꼬리말이 적용되는 쪽.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApplyPages {
    Both,
    Odd,
    Even,
}

/// `doc_zone`의 인자. `x`·`y`(쪽 px)는 함께 있거나 함께 없다. 하나만 있으면 `BAD_ARGS`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneArgs {
    pub doc_id: DocId,
    pub page: u32,
    pub which: MarginKind,
    pub x: Option<f32>,
    pub y: Option<f32>,
}

/// `doc_zone`의 결과: 그 쪽의 머리말(꼬리말)과 들어갈 자리(N5). 있으면 엔진은 이 쪽을 "들어온 쪽"으로 기억해, 같은 머리말
/// 자리를 다시 물으면 이 쪽의 네모를 준다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneInfo {
    pub doc_id: DocId,
    pub revision: u64,
    pub page: u32,
    pub which: MarginKind,
    /// 이 쪽에 걸린 것이 있다(감춘 것도 있음이다).
    pub exists: bool,
    /// 누른 글자 자리, 누른 곳이 없거나 감춘 쪽이면 처음 자리. 감춘 쪽이면 네모는 그것이 보이는 가장 가까운 쪽의 것이고, 보이는
    /// 쪽이 없으면 null이다. `exists`인데 null이면 표 칸 안에 놓인 것이라 들어갈 수 없다.
    pub caret: Option<Caret>,
    /// 이 쪽의 머리말(꼬리말) 상자. 꼬리말 상자는 본문 아래부터 아래 여백 끝까지다.
    pub rect: BodyBox,
    /// 적용 쪽. `caret`이 없으면 null.
    pub apply: Option<ApplyPages>,
    /// 그것이 놓인 구역. 없으면 이 쪽의 구역.
    pub section: u32,
    /// 앞 구역의 것을 이어받았다.
    pub inherited: bool,
    /// 이 쪽에서 감춰졌다(감추기, 구역의 첫 쪽 감추기).
    pub hidden: bool,
    /// 글을 고칠 수 없다. `exists`가 거짓이면 보기만 하는 문서인지만 말한다.
    pub locked: bool,
    /// 잠긴 까닭: 그 구역에 종류와 적용 쪽이 같은 것이 앞에 또 있어 아직 앞엣것만 고친다(`locked`도 참이다).
    pub later: bool,
    /// 없는 쪽에 새로 만들 수 있어 보인다(`MakeZone`). 어림이다: 만들어 보이는지는 명령이 확인한다. 있으면 거짓.
    pub can_make: bool,
    /// `section`의 이 종류가 홀수 쪽용이나 짝수 쪽용으로 나뉘었다.
    pub odd_even: bool,
    /// `section`의 첫 쪽에서 감추는가.
    pub first_hidden: FirstHidden,
    /// 지우기·홀짝·첫 쪽 감추기(`DropZone`·`SplitOddEven`·`HideOnFirst`)를 할 만큼 열려 있다. 없거나 `caret`이 null이면 거짓.
    pub can_arrange: bool,
}

/// 구역 첫 쪽의 머리말(꼬리말) 감추기.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FirstHidden {
    On,
    Off,
    /// 구역 정의가 감춰 우리가 바꾸지 못한다.
    Fixed,
}

/// `doc_edit`·`doc_undo`·`doc_redo`·`doc_compose`의 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditResult {
    pub doc_id: DocId,
    pub revision: u64,
    pub caret: Caret,
    pub page_count: u32,
    /// 그림 명령이면 그 그림, 지우기·글 명령이면 None. JSON에는 늘 키가 있고 null일 수 있다.
    pub picture: Option<PicRef>,
    /// 잠겨서 건너뛴 문단 수(모양 명령). 쪽 나누기는 잠긴 문단 앞이라 앞 문단 끝에서 나눴으면 1이다(새 쪽 맨 위에 빈
    /// 문단이 생긴다). JSON에는 늘 키가 있다.
    pub skipped: u32,
    /// 표 명령이 정한 칸 선택(합치기 뒤 합친 칸 등), 그 밖에는 None. JSON에는 늘 키가 있고 null일 수 있다.
    pub cells: Option<CellSel>,
    /// 보던 자리를 지키는 답(용지, 표의 금·줄 높이·같게·제목 줄, 그리고 이것들과 쪽 번호의 되돌리기·다시 하기)이면 참: 화면은
    /// 커서·선택의 글 자리를 그대로 두고 `caret`을 쓰지 않는다. 같은 글 자리의 네모는 달라지므로 화면이 다시 묻는다. 거짓이면
    /// JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_caret: bool,
    /// `PasteFormat`·`PasteRich`가 이 문서에 없어 빼고 입힌 것들. 없으면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
    /// 쪽 번호·머리말·꼬리말·첫 쪽 감추기를 넣고 빼는 명령, 메모가 걸린 글을 빈 글로 바꾸는 명령과 그 되돌리기·다시 하기가 민 컨트롤 순번.
    /// 차례대로 하나씩 맞춘다(뒤엣것의 자리는 앞엣것까지 맞춘 뒤의 자리다). `caret`은 이미 맞춘 자리다. 그림 넣기·지우기는 `picture`와
    /// 명령으로 안다. 없으면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shifts: Vec<ControlShift>,
    /// 커서를 지키는 묶음(`EditArgs.caret`)의 답, 또는 그 묶음의 되돌리기·다시 하기면 참: `caret`은 화면이 보낸 커서가 있던 글
    /// 자리다. 화면은 선택을 풀고 거기 두되 보던 곳을 옮기지 않는다. 거짓이면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held_caret: bool,
    /// 이번에 되돌리기 기록에서 사라진 앞의 고침 수(되돌리기 몇 번인가). 문서 사본이 메모리 한도를 넘으면 오래된 것부터 버린다. 0이면
    /// JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub forgot: u32,
    /// 여러 줄을 넣다가 누름틀 안이라 나누지 않고 빈칸으로 이은 줄 수(틀의 값은 한 문단이다). 0이면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub joined: u32,
    /// 정말 한 명령들. 보낸 묶음의 명령마다 하나씩이다. 누름틀 안이라 나누지 않은 줄이 있어 보낸 것과 다를 때만 채운다(글 끝의 줄바꿈
    /// 하나뿐이면 `joined`는 0이어도 이것은 있다): 화면은 쥐고 있는 글 자리를 이것으로 옮긴다. 비면 JSON에 키가 없다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ran: Vec<EditCmd>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// `at`에 컨트롤이 끼었거나(`delta` 1. 그 순번부터 뒤가 하나씩 밀린다) `at`의 것이 빠졌다(-1. 그 뒤가 하나씩 당겨진다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlShift {
    pub at: PicRef,
    pub delta: i8,
}

/// 다른 문서로 서식을 옮길 때 그 문서에 같은 것이 없어 뺀 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "name", rename_all = "camelCase")]
pub enum LeftOut {
    Font(String),
    /// 글머리표·번호·개요.
    Head,
    Tabs,
    Border,
    /// 차트나 OLE 개체.
    Object,
}

/// 선택 사각형 하나. 쪽 px@96dpi.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelRect {
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// `doc_select`의 결과. `focus`는 `anchor`의 컨테이너 안으로 잘린 값이다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub anchor: TextPos,
    pub focus: TextPos,
    pub rects: Vec<SelRect>,
    /// `Caret.zone`과 같다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<CaretZone>,
}

/// 커서 이동 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
    /// 낱말 하나. 빈칸 / 글자(한글·한자·영문·숫자) / 그 밖의 부호가 바뀌는 곳이 경계다. 왼쪽은 빈칸을 건너뛴 뒤 한 갈래를,
    /// 오른쪽은 한 갈래를 지난 뒤 빈칸을 건너뛴다. 글 사이에 놓인 개체 앞에서 멈추고, 문단 끝에서는 `Left`·`Right`와 같다.
    WordLeft,
    WordRight,
}

/// `doc_move`의 결과. `preferred_x`는 Up/Down일 때만 `Some`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    pub pos: TextPos,
    pub rect: Option<CaretRect>,
    pub preferred_x: Option<f32>,
    /// `Caret.zone`과 같다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<CaretZone>,
    /// `Caret.after`와 같다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
}

/// 고칠 수 있는 문서인가. 고칠 수 없으면 이유가 붙는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Editability {
    pub editable: bool,
    pub reason: Option<NotEditableReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NotEditableReason {
    Distribution,
    OldFormat,
    HwpxNotReady,
    /// 열 때 검사(`preserve::precheck`)에서 원본 보존 저장의 입력이 될 수 없다고 본 문서.
    NotPreservable,
}

/// 저장 상태. `Saved` 저장됨(고친 것 없음 포함), `Pending` 고치는 중(저장 대기), `Saving` 저장 중,
/// `NeedsLocation` 저장할 곳 필요, `Problem` 문제.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SaveState {
    Saved,
    Pending,
    Saving,
    #[serde(rename_all = "camelCase")]
    NeedsLocation { reason: SaveReason },
    #[serde(rename_all = "camelCase")]
    Problem { reason: SaveReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SaveReason {
    ReadOnly,
    ChangedOnDisk,
    TempFolder,
    Missing,
    NoLocation,
    VerifyFailed,
    MergeFailed,
    WriteFailed,
    ArchiveFailed,
}

/// 고칠 수 없는 이유의 사용자 문구(계획서 "이유 문구" 표).
pub fn not_editable_message(r: NotEditableReason) -> &'static str {
    match r {
        NotEditableReason::Distribution => "배포용 문서라 고칠 수 없습니다.",
        NotEditableReason::OldFormat => {
            "옛 형식(hwp 3.0·hml)은 보기만 됩니다. /hwpx로 저장하면 고칠 수 있는 파일이 생깁니다."
        }
        NotEditableReason::HwpxNotReady => {
            "hwpx 문서 고치기는 다음 판에 들어갑니다. 지금은 보기만 됩니다."
        }
        NotEditableReason::NotPreservable => {
            "이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다."
        }
    }
}

/// 저장 이유의 사용자 문구(계획서 "이유 문구" 표).
pub fn save_reason_message(r: SaveReason) -> &'static str {
    match r {
        SaveReason::ReadOnly => {
            "읽기 전용이라 그 자리에 저장할 수 없습니다. 다른 곳에 저장해 주세요."
        }
        SaveReason::ChangedOnDisk => {
            "다른 프로그램이 이 파일을 바꿨습니다. 덮어쓰지 않았습니다. 다른 곳에 저장해 주세요."
        }
        SaveReason::TempFolder => {
            "메일 첨부 같은 임시 폴더의 파일입니다. 남겨 둘 곳에 저장해 주세요."
        }
        SaveReason::Missing => "파일이 옮겨졌거나 지워졌습니다. 다른 곳에 저장해 주세요.",
        SaveReason::NoLocation => {
            "저장할 곳이 정해지지 않은 문서입니다. 다른 곳에 저장해 주세요."
        }
        SaveReason::VerifyFailed => {
            "저장본을 확인하다 차이를 찾아 저장하지 않았습니다. 받은 파일은 그대로입니다."
        }
        SaveReason::MergeFailed => {
            "원본을 보존하며 저장할 수 없는 변경입니다. 받은 파일은 그대로입니다."
        }
        SaveReason::WriteFailed => "파일을 쓰지 못했습니다. 받은 파일은 그대로입니다.",
        SaveReason::ArchiveFailed => "받은 원본을 보관하지 못해 저장하지 않았습니다.",
    }
}

/// `dev_inspect_file`의 결과(개발 전용). `paragraphs`는 최상위 문단 글과 칸 글을 문서 순서로.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    pub size: u64,
    pub sha256: String,
    pub page_count: u32,
    pub paragraphs: Vec<String>,
}

/// `dev_untitled_files`의 항목(개발 전용). 이름 없는 폴더의 파일 이름과 그 내용 보고. 경로는 담지 않는다.
#[cfg(feature = "testkit")]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UntitledFileReport {
    pub file_name: String,
    pub file: FileReport,
}

/// `doc_edit`의 인자. `cmds`는 1개 이상.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditArgs {
    pub doc_id: DocId,
    pub cmds: Vec<EditCmd>,
    /// 있으면 커서를 지키는 묶음이다(모두 바꾸기): 결과 커서가 고친 자리가 아니라 여기다(`EditResult.held_caret`).
    #[serde(default)]
    pub caret: Option<CaretSpot>,
}

/// 화면의 커서가 선 글 자리(`Caret`에서 네모를 뺀 것).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaretSpot {
    pub pos: TextPos,
    /// `Caret.after`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
}

/// `doc_undo`·`doc_redo`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoArgs {
    pub doc_id: DocId,
    /// 지금 커서. 커서를 지키는 묶음(`EditArgs.caret`)을 되돌리거나 다시 할 때만 쓴다.
    #[serde(default)]
    pub caret: Option<CaretSpot>,
}

/// `doc_compose`의 인자. `text`가 `""`이면 조합 취소.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeArgs {
    pub doc_id: DocId,
    pub at: TextPos,
    pub text: String,
    /// `at`에 달린 각주 번호 뒤에 넣으면 그 각주(`Caret.after`).
    pub after: Option<u32>,
}

/// `doc_hit`의 인자. 쪽 px@96dpi.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HitArgs {
    pub doc_id: DocId,
    pub page: u32,
    pub x: f32,
    pub y: f32,
}

/// `doc_caret`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosArgs {
    pub doc_id: DocId,
    pub pos: TextPos,
    /// `Caret.after`.
    pub after: Option<u32>,
}

/// `doc_select`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectArgs {
    pub doc_id: DocId,
    pub anchor: TextPos,
    pub focus: TextPos,
}

/// `doc_move`의 인자.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveArgs {
    pub doc_id: DocId,
    pub pos: TextPos,
    pub motion: Motion,
    pub preferred_x: Option<f32>,
    /// `Caret.after`.
    pub after: Option<u32>,
    /// 선택을 넓히는 이동이면 참(`DocEngine::extend_from`). 없으면 거짓이다.
    #[serde(default)]
    pub extend: bool,
}

/// `doc_slot`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotArgs {
    pub doc_id: DocId,
    /// 여기에서부터. 없으면 문서의 처음(앞으로 가면 끝)에서부터.
    pub from: Option<TextPos>,
    /// 고른 글이 있으면 그 시작. `from`은 그 끝이다. 값을 통째로 골랐으면 그 채울 곳에서부터 찾는다.
    pub start: Option<TextPos>,
    /// 1이면 뒤, -1이면 앞.
    pub dir: i8,
    /// 빈 곳만 찾는다(끝까지 없으면 처음부터 다시). 아니면 `from`이 채울 곳 안일 때만 답한다.
    pub empty: bool,
    /// 답한 곳으로 커서를 옮긴다. 묻기만 하면(남은 수 세기) 앞서 덮어쓰던 글의 자리를 그대로 둔다.
    pub enter: bool,
}

/// `doc_text`의 인자.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeArgs {
    pub doc_id: DocId,
    pub from: TextPos,
    pub to: TextPos,
}

/// `dev_copy_fixture`의 인자(픽스처 폴더 기준 경로).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevCopyArgs {
    pub src: String,
    pub dst: String,
}

/// `dev_inspect_file`의 인자(픽스처 폴더 기준 경로).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevPathArgs {
    pub path: String,
}

/// `dev_alter_file`의 동작.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlterOp {
    MakeReadOnly,
    AppendByte,
    Remove,
}

/// `dev_alter_file`의 인자(픽스처 폴더 기준 경로).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevAlterArgs {
    pub path: String,
    pub op: AlterOp,
}

/// `dev_save_as`의 인자(픽스처 폴더 기준 경로, `work/` 아래).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevSaveAsArgs {
    pub doc_id: DocId,
    pub path: String,
}

// ---- M3g 지난 모습과 기록 부채 ----

/// 지난 모습이 생긴 까닭. `Ai`·`Check`는 값만 정의하고 아직 쓰지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistorySource {
    Typed,
    Replace,
    Restore,
    Revert,
    Ai,
    Check,
}

/// 지난 모습 하나. 모습 번호 `0` = 받은 원본, `1..` = 기록 줄의 번호.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub version: u32,
    /// 0번은 처음 보관한 때(original 파일의 수정 시각, 못 읽으면 0).
    pub at_ms: u64,
    pub size: u64,
    /// 정렬·중복 없음. 0번은 빈 열.
    pub sources: Vec<HistorySource>,
    /// `version == 0`.
    pub original: bool,
    /// 모습이 기대는 묶음이 모두 있고 길이가 넉넉하다(해시 확인은 읽을 때).
    pub readable: bool,
    /// 지금 문서 파일과 같은 해시(맨 위 하나만).
    pub current: bool,
}

/// 새것부터, 맨 끝이 0번.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryList {
    pub doc_id: DocId,
    pub entries: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySvg {
    pub doc_id: DocId,
    pub version: u32,
    pub page: u32,
    pub page_count: u32,
    pub svg: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    Added,
    Changed,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffMark {
    pub kind: DiffKind,
    pub at: TextPos,
    pub page: u32,
    pub y: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDiff {
    pub doc_id: DocId,
    pub version: u32,
    /// 견준 때 지금 문서의 수정 번호.
    pub revision: u64,
    /// 한도를 넘어 줄여 답함(`marks`는 빈 열, 수는 0).
    pub too_many: bool,
    pub added: u32,
    pub changed: u32,
    pub removed: u32,
    /// 문서 차례, 최대 `DIFF_MAX_MARKS`.
    pub marks: Vec<DiffMark>,
}

/// 저장 알약의 "글 바뀐 곳" 수(`history_count`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCount {
    pub doc_id: DocId,
    /// 센 때 지금 문서의 수정 번호.
    pub revision: u64,
    /// 파일이 받은 원본과 바이트까지 같다.
    pub same: bool,
    /// `/바뀐 곳`의 더함·바뀜·지움의 합. 셀 수 없으면(원본 보관 없음·열 수 없음·한도 초과) `null`.
    pub count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRestored {
    /// 같은 `docId`, 보통 여는 중.
    pub summary: DocSummary,
    /// 돌아가기 직전의 모습 번호(되돌리기 단추가 이 번호로 돌아간다).
    pub before: u32,
    /// 돌아간 모습의 시각(알림 글).
    pub target_at_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryArgs {
    pub doc_id: DocId,
    pub version: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPageArgs {
    pub doc_id: DocId,
    pub version: u32,
    pub page: u32,
}

/// 시험·개발 서버용: 기록 폴더의 수만 알린다(경로·번호는 담지 않는다). `lines` = 목록에 나오는 줄 수.
#[cfg(feature = "testkit")]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryFilesReport {
    pub lines: u32,
    pub packs: u32,
    pub pack_bytes: u64,
    pub has_original: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_summary_shape() {
        let s = DocSummary {
            doc_id: "d1".into(),
            name: "가.hwpx".into(),
            format: None,
            status: DocStatus::Opening { elapsed_ms: 12, stage: OpenStage::Layout },
            existing: false,
            new_doc: None,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["docId"], "d1");
        assert_eq!(v["newDoc"], serde_json::Value::Null);
        assert_eq!(v["format"], serde_json::Value::Null);
        assert_eq!(v["status"]["state"], "opening");
        assert_eq!(v["status"]["elapsedMs"], 12);
        assert_eq!(v["status"]["stage"], "layout");
        let r = serde_json::to_value(DocStatus::Ready {
            page_count: 4,
            revision: 0,
            editable: Editability { editable: true, reason: None },
            save: SaveState::Pending,
            original_kept: true,
            history_count: 2,
            history_failed: false,
            ai_off_lost: false,
        })
        .unwrap();
        assert_eq!(
            r,
            serde_json::json!({
                "state": "ready",
                "pageCount": 4,
                "revision": 0,
                "editable": {"editable": true, "reason": null},
                "save": {"state": "pending"},
                "originalKept": true,
                "historyCount": 2,
                "historyFailed": false,
                "aiOffLost": false,
            })
        );
        let f = serde_json::to_value(DocStatus::Failed { error: CmdError::new(ErrorCode::Encrypted) })
            .unwrap();
        assert_eq!(f["state"], "failed");
        assert_eq!(f["error"]["code"], "ENCRYPTED");
        let back: DocSummary = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn cmd_error_messages() {
        assert_eq!(CmdError::new(ErrorCode::Corrupt).message, "문서가 손상되어 열 수 없습니다.");
        assert_eq!(CmdError::new(ErrorCode::BadArgs).message, "내부 오류입니다(코드: BAD_ARGS).");
        assert_eq!(
            CmdError::new(ErrorCode::UnknownCommand).message,
            "내부 오류입니다(코드: UNKNOWN_COMMAND)."
        );
    }

    #[test]
    fn args_shapes() {
        let a: DocArgs = serde_json::from_str(r#"{"docId":"d3"}"#).unwrap();
        assert_eq!(a.doc_id, "d3");
        let p: PageArgs = serde_json::from_str(r#"{"docId":"d3","page":2}"#).unwrap();
        assert_eq!((p.doc_id.as_str(), p.page), ("d3", 2));
        assert!(serde_json::from_str::<PageArgs>(r#"{"docId":"d3","page":-1}"#).is_err());
        assert!(serde_json::from_str::<DocArgs>(r#"{"doc_id":"d3"}"#).is_err());
        let o: OpenPathArgs = serde_json::from_str(r#"{"path":"a/b.hwp"}"#).unwrap();
        assert_eq!(o.path, "a/b.hwp");

        let pos = r#"{"section":0,"para":1,"offset":2,"cell":[]}"#;
        let m: MoveArgs = serde_json::from_str(&format!(
            r#"{{"docId":"d1","pos":{pos},"motion":"lineStart","preferredX":null}}"#
        ))
        .unwrap();
        assert_eq!((m.motion, m.preferred_x), (Motion::LineStart, None));
        let h: HitArgs =
            serde_json::from_str(r#"{"docId":"d1","page":0,"x":1.5,"y":2}"#).unwrap();
        assert_eq!((h.page, h.x, h.y), (0, 1.5, 2.0));
        let a: DevAlterArgs =
            serde_json::from_str(r#"{"path":"work/a.hwp","op":"makeReadOnly"}"#).unwrap();
        assert_eq!(a.op, AlterOp::MakeReadOnly);
        let e: EditArgs = serde_json::from_str(&format!(
            r#"{{"docId":"d1","cmds":[{{"kind":"SplitParagraph","at":{pos}}}]}}"#
        ))
        .unwrap();
        assert_eq!(e.cmds.len(), 1);
        let c: ComposeArgs =
            serde_json::from_str(&format!(r#"{{"docId":"d1","at":{pos},"text":""}}"#)).unwrap();
        assert_eq!(c.text, "");
        let r: RangeArgs =
            serde_json::from_str(&format!(r#"{{"docId":"d1","from":{pos},"to":{pos}}}"#)).unwrap();
        assert_eq!(r.from, r.to);
        let s: SelectArgs =
            serde_json::from_str(&format!(r#"{{"docId":"d1","anchor":{pos},"focus":{pos}}}"#))
                .unwrap();
        assert_eq!(s.anchor.para, 1);
        let p: PosArgs = serde_json::from_str(&format!(r#"{{"docId":"d1","pos":{pos}}}"#)).unwrap();
        assert_eq!(p.pos.offset, 2);
        let _: DevCopyArgs = serde_json::from_str(r#"{"src":"a.hwp","dst":"work/a.hwp"}"#).unwrap();
        let _: DevPathArgs = serde_json::from_str(r#"{"path":"work/a.hwp"}"#).unwrap();
        let _: DevSaveAsArgs = serde_json::from_str(r#"{"docId":"d1","path":"work/b.hwp"}"#).unwrap();
    }

    #[test]
    fn serde_shapes() {
        assert_eq!(serde_json::to_value(DocFormat::Hwpx).unwrap(), "hwpx");
        assert_eq!(serde_json::to_value(DocFormat::Hwp3).unwrap(), "hwp3");
        assert_eq!(serde_json::to_value(ErrorCode::NotFound).unwrap(), "NOT_FOUND");
        assert_eq!(serde_json::to_value(ErrorCode::DrmProtected).unwrap(), "DRM_PROTECTED");
        assert_eq!(serde_json::to_value(ErrorCode::PageOutOfRange).unwrap(), "PAGE_OUT_OF_RANGE");
        assert_eq!(serde_json::to_value(ErrorCode::NotEditable).unwrap(), "NOT_EDITABLE");
        assert_eq!(serde_json::to_value(Motion::DocEnd).unwrap(), "docEnd");
        assert_eq!(serde_json::to_value(Motion::WordLeft).unwrap(), "wordLeft");
        assert_eq!(serde_json::to_value(AlterOp::AppendByte).unwrap(), "appendByte");
        assert_eq!(
            serde_json::to_value(NotEditableReason::HwpxNotReady).unwrap(),
            "HWPX_NOT_READY"
        );
        assert_eq!(
            serde_json::to_value(SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk })
                .unwrap(),
            serde_json::json!({"state": "needsLocation", "reason": "CHANGED_ON_DISK"})
        );
        let b = PageBox { index: 2, width: 793.7, height: 1122.5, page_number: 3, footer_top: 1009.1, header_bottom: 113.4 };
        let v = serde_json::to_value(b).unwrap();
        assert_eq!(v["index"], 2);
        assert_eq!(v["pageNumber"], 3);
        assert_eq!(v["footerTop"], serde_json::json!(1009.1_f32));
        assert_eq!(v["headerBottom"], serde_json::json!(113.4_f32));
        assert!(v.get("page_number").is_none());
    }
}
