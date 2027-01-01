//! HWP·HWPX 원본 보존 병합과 저장본 검증. T7(HWP)·T10(HWPX).
//!
//! 저장 설계 3(계획서): 구역마다 R1 단위 i의 원본 o = journal[i]. o가 있고 R1[i]의 해시 = R0'[o].full → O[o];
//! masked 해시가 같으면 O[o]에 R1의 줄 배치만 이식(편집 지도가 손대지 않은 구역은 이식하지 않고 O[o], `untouched_layout`);
//! 아니면 R1[i]. o가 None → R1[i].
//! 확신이 서지 않으면(새 구역 스트림, 단위 수 불일치, 레코드 파싱 실패, 머리 정보 변화) 추측하지 않고 거절한다.
//! rhwp 자체 저장(R1)으로 물러서는 길은 없다. `merge`·`verify`는 파일을 쓰지 않는다(바이트만 돌려준다).

mod bin_items;
mod bin_slots;
pub mod hwp;
pub mod hwpx;
pub mod hwpx_header;
mod inner_hwp;
mod inner_hwpx;
pub mod locks;
mod memo_tail;
mod new_memo;
pub mod note_num;
pub mod page_def;
pub(crate) mod preview;
mod preview_check;
mod preview_draw;
pub mod records;
pub mod shape_use;
pub(crate) mod slot_bit;
#[doc(hidden)]
pub mod tree;
mod unit_check;
mod uncross;
mod unit_header;
mod unit_info;
mod unit_pack;
mod unguide;
pub(crate) mod unpen;
pub mod verify;

use std::fmt;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::engine::journal::{EditJournal, NoteKind};
use crate::protocol::CellStep;
use note_num::NoteGates;
pub(crate) use new_memo::Highest;
use page_def::PageGate;
use shape_use::OCounts;

pub use locks::{
    CaptureOptions, CellLock, CtrlShape, InnerUnit, ModelShape, Need, ParaLock, ParaShape, TableLock, UnitLock,
};
pub(crate) use locks::UnitAt;
pub use preview::FirstPage;
pub use preview_check::verify_preview;
pub use verify::{format_bad_refs, format_expect, format_walk, FormatExpect, picture_walk, project_rows, table_walk, text_walk, verify, CellMap, Side, TableMap, PictureHash, verify_bare_units, verify_units, VerifyFailure, VerifyReport, VERIFY_SLOT};
pub(crate) use uncross::export_hwpx;
pub(crate) use unit_check::received_sections;
pub(crate) use verify::{looks_alike, split_row, verify_with};
pub use verify::{box_walk, break_walk, field_walk, layout_expect, look_pages, look_walk, memo_walk, note_bad_refs, note_format_walk, note_walk, open_core, page_walk, para_breaks, slot_walk, table_look_walk, CellLook, TableLook, LayoutExpect, PageLook, BREAK_COLUMN, BREAK_PAGE};

/// 보존 병합의 원본 형식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseFormat {
    Hwp,
    Hwpx,
}

/// 보존 단위 하나의 해시.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitHash {
    /// 단위 바이트 전체(hwpx는 rhwp가 다시 매기는 문단 `id` 값만 뺀다).
    pub full: [u8; 32],
    /// 줄 배치(PARA_LINE_SEG, PARA_HEADER 16..18 / `<hp:linesegarray>`)를 뺀 해시.
    pub masked: [u8; 32],
}

/// 첫 고침(또는 고치지 않고 한 첫 저장) 때 O와 R0' 바이트로 만들고 문서가 닫힐 때까지 들고 있는 병합 기준
/// (R0' 바이트는 버린다).
#[derive(Clone)]
pub struct PreserveBase {
    pub format: BaseFormat,
    /// 받은 원본 O.
    pub orig: Arc<[u8]>,
    pub orig_sha256: [u8; 32],
    /// 구역마다 R0' 단위 해시(구역 번호 순).
    pub sections: Vec<Vec<UnitHash>>,
    /// R0'의 머리 정보: hwp는 풀린 DocInfo 레코드 스트림(레코드 맞추기에 쓴다),
    /// hwpx는 `Contents/header.xml` 바이트(R1의 것과 다르면 덧붙기만 받는다, `hwpx_header`).
    pub docinfo_r0: Vec<u8>,
    /// 구역마다 O 단위마다 잠금(rhwp가 그 단위를 충실히 다시 쓰지 못하거나, 저장이 거절할 참조를 가지면 `Locked`).
    /// `Locked` 단위는 고칠 수 없고, 병합이 그 단위를 R1 단위로 바꾸거나 빼려 하면 `Locked`로 거절한다.
    /// `Inner` 단위는 머리를 원본 그대로 두고 지도가 연 칸 문단만 고친다(M3a).
    pub locks: Vec<Vec<UnitLock>>,
    /// 이 기준을 만든 선택지.
    pub options: CaptureOptions,
    /// 구역마다 문단 단위 수(hwp: 앞쪽 PARA_HEADER 단위, hwpx: 모든 단위). 문단 번호 `i < paras[k]`가 단위 `i`다.
    pub paras: Vec<usize>,
    /// 새 글꼴을 넣어도 저장이 받는가(hwp는 늘 참, hwpx는 `hwpx_header::font_addable`). 거짓이면 모양 명령이 거절한다.
    pub font_addable: bool,
    /// 기준(R0', 고치기 전 모형)의 글자 모양·문단 모양·글꼴 수(M3d). 저장 내보내기가 이보다 뒤에 덧붙은 꼬리 가운데
    /// 쓰이지 않는 것을 잠시 뗀다(`shape_use::TrimGuard`). hwp만, R0' DocInfo에서 셀 수 없으면 `None`(떼지 않는다).
    pub o_counts: Option<OCounts>,
    /// 구역마다 R0'의 용지 값과, 용지를 바꿔도 저장이 받는지(두 번째 바퀴 N3, `page_def`).
    pub pages: Vec<PageGate>,
    /// 구역마다 R0'의 각주·미주 번호와, 번호를 다시 매겨도 저장이 받는지(두 번째 바퀴 N6 ②, `note_num`).
    pub notes: Vec<NoteGates>,
    /// 받은 파일의 가장 큰 필드 번호와 메모 번호.
    pub(crate) highest: Highest,
    /// 구역마다 구역 끝 목록(hwp만, `memo_tail`).
    pub(crate) tails: Vec<Tail>,
}

impl fmt::Debug for PreserveBase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreserveBase")
            .field("format", &self.format)
            .field("orig_len", &self.orig.len())
            .field("sections", &self.sections.iter().map(Vec::len).collect::<Vec<_>>())
            .field("docinfo_r0_len", &self.docinfo_r0.len())
            .field(
                "locked",
                &self.locks.iter().map(|v| v.iter().filter(|l| matches!(l, UnitLock::Locked)).count()).collect::<Vec<_>>(),
            )
            .field(
                "inner",
                &self.locks.iter().map(|v| v.iter().filter(|l| matches!(l, UnitLock::Inner(_))).count()).collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// 모르는 번호가 돌려받는 잠금.
static LOCKED: UnitLock = UnitLock::Locked;

impl PreserveBase {
    /// M2와 같다: `capture_with(format, orig, r0, None, CaptureOptions::OFF)`.
    pub fn capture(format: BaseFormat, orig: Arc<[u8]>, r0: &[u8]) -> Result<PreserveBase, PreserveError> {
        Self::capture_with(format, orig, r0, None, CaptureOptions::OFF)
    }

    /// O와 R0' 바이트(`engine::base::capture_r0`)로 기준을 만든다: R0' 단위 해시와, O 단위마다 잠금.
    /// O와 R0'의 구역 수나 어느 구역의 단위 수가 다르면 오류(짝을 지을 수 없다). 패닉하지 않는다.
    /// `model`(R0'를 만든 모형의 모양)이 None이면 순번 짝을 못 지으므로 `Inner`가 생기지 않는다.
    pub fn capture_with(
        format: BaseFormat,
        orig: Arc<[u8]>,
        r0: &[u8],
        model: Option<&ModelShape>,
        opt: CaptureOptions,
    ) -> Result<PreserveBase, PreserveError> {
        let orig_sha256: [u8; 32] = Sha256::digest(&orig[..]).into();
        let o = orig.clone();
        let captured = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match format {
            BaseFormat::Hwp => hwp::capture(&o, r0, model, opt).map(|c| (c, true)),
            BaseFormat::Hwpx => hwpx::capture(&o, r0, model, opt).map(|c| (c, hwpx_header::font_addable(&o, r0))),
        }))
        .unwrap_or_else(|_| Err(PreserveError::Parse("기준 만들기 중 패닉".into())))?;
        let (Captured { sections, docinfo_r0, locks, paras, pages, notes, highest, tails }, font_addable) = captured;
        // hwpx는 떼지 않는다(`shape_use` 모듈 주석).
        let o_counts = match format {
            BaseFormat::Hwp => OCounts::from_hwp_docinfo(&docinfo_r0),
            BaseFormat::Hwpx => None,
        };
        Ok(PreserveBase {
            format,
            orig,
            orig_sha256,
            sections,
            docinfo_r0,
            locks,
            options: opt,
            paras,
            font_addable,
            o_counts,
            pages,
            notes,
            highest,
            tails,
        })
    }

    /// 구역 `section`의 용지를 바꿔도 저장이 받는가. `width`는 본문 폭도 바뀌는가. 구역 첫 문단이 통째로 열렸으면 용지 값을
    /// 심지 못해도 R1 단위를 쓴다. 모르는 구역은 거짓.
    pub fn page_open(&self, section: u32, width: bool) -> bool {
        self.pages
            .get(section as usize)
            .is_some_and(|g| g.vals.is_some() && (g.plant || self.unit_open(section, 0)) && (!width || g.relayout))
    }

    /// 구역 `section`의 각주(미주) 번호를 다시 매겨도 저장이 받는가(`note_num`). 모르는 구역은 거짓.
    pub fn notes_open(&self, section: u32, kind: NoteKind) -> bool {
        self.notes.get(section as usize).is_some_and(|g| g.of(kind).ok)
    }

    /// 메모의 글이 늘거나 없어지거나 바뀌어도 저장이 받는가. hwpx는 메모의 글이 걸린 문단 안에 있어 늘 참이고, hwp는 마지막 구역의 끝
    /// 목록(`memo_tail`)이 원본 그대로 다시 쓰여야 한다.
    pub fn memos_open(&self) -> bool {
        self.tails.last().is_none_or(|t| t.kept)
    }

    /// 구역 `section`의 저장본에 rhwp가 스스로 잰 줄 배치가 남는가(`page_def` "hwp의 표지"). hwpx와 한/글이 쓴 구역은 거짓이다.
    pub fn keeps_made_lines(&self, section: u32) -> bool {
        self.pages.get(section as usize).is_some_and(|g| g.made)
    }

    /// 구역 `section`의 받은 줄 배치를 rhwp가 버리고 새로 재는가. 이런 구역에 자리가 있는 줄을 하나라도 적으면 다시 열 때 버리지 않아 모두 한 자리에 겹친다.
    pub fn drops_lines(&self, section: u32) -> bool {
        self.pages.get(section as usize).is_some_and(|g| g.flat)
    }

    /// 구역 `section`의 원본 문단 `para`의 잠금. 모르는 번호(구역·문단 밖)는 `&UnitLock::Locked`.
    pub fn unit_lock(&self, section: u32, para: u32) -> &UnitLock {
        let (s, p) = (section as usize, para as usize);
        match (self.locks.get(s), self.paras.get(s)) {
            (Some(l), Some(n)) if p < *n => l.get(p).unwrap_or(&LOCKED),
            _ => &LOCKED,
        }
    }

    /// 단위가 통째로 열려 있는가(M3c: 이 문단에 새 컨트롤을 넣어도 되는가).
    pub fn unit_open(&self, section: u32, para: u32) -> bool {
        matches!(self.unit_lock(section, para), UnitLock::Open)
    }

    /// 원본 자리 하나가 잠겼는가. `para`·`cell`은 원본 번호. Open → false, Locked·모르는 번호 → true,
    /// Inner → 지도를 따라 내려가 `text`/`whole`의 반대(길 중간 `None`이나 범위 밖은 true).
    pub fn lock_at(&self, section: u32, para: u32, cell: &[CellStep], need: Need) -> bool {
        self.unit_lock(section, para).locked_at(cell, need)
    }

    /// 고칠 수 있는 곳이 하나도 없다(Open 단위 없음, Inner의 `text`도 모두 거짓. 문단이 없어도 참).
    pub fn all_locked(&self) -> bool {
        self.locks.iter().zip(&self.paras).all(|(l, n)| l.iter().take(*n).all(|x| !x.editable()))
    }

    /// `Inner` 단위가 들고 있는 R0' 바이트 합(측정).
    pub fn inner_r0_bytes(&self) -> usize {
        self.locks
            .iter()
            .flatten()
            .map(|l| match l {
                UnitLock::Inner(u) => u.r0.len(),
                _ => 0,
            })
            .sum()
    }
}

/// 형식별 `capture`가 돌려주는 것.
pub(crate) struct Captured {
    pub sections: Vec<Vec<UnitHash>>,
    pub docinfo_r0: Vec<u8>,
    pub locks: Vec<Vec<UnitLock>>,
    pub paras: Vec<usize>,
    pub pages: Vec<PageGate>,
    pub notes: Vec<NoteGates>,
    pub highest: Highest,
    pub tails: Vec<Tail>,
}

/// hwp 구역 끝 목록의 기준.
#[derive(Clone, Copy)]
pub(crate) struct Tail {
    /// R0' 목록의 해시. R1의 것도 이것이면 원본의 목록을 둔다.
    pub r0: [u8; 32],
    /// 원본과 R0'의 목록이 같은가. 다르면 바뀐 목록을 합치지 못한다.
    pub kept: bool,
}

/// 손대지 않은 문단인데 줄 배치만 달라졌을 때.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutPolicy {
    /// R1의 줄 배치를 O 단위에 이식한다(기본, 조사 2.3 채택안).
    #[default]
    Graft,
    /// O 단위를 그대로 둔다(한컴 꾸러미 E).
    KeepOriginal,
}

/// 구역 하나의 "줄 배치만 다른 단위" 규칙. 편집 지도가 손대지 않은 구역(`EditJournal::section_untouched`)은
/// `KeepOriginal`이고, 그 밖은 `opt.layout`이다.
///
/// 까닭: 이식은 고친 문단 뒤의 손대지 않은 문단이 밀려 줄 위치가 바뀐 것을 받아 주려는 것이다. 구역은 새 쪽에서
/// 시작하므로 손대지 않은 구역의 줄 배치는 바뀔 까닭이 없다. 그런데 rhwp는 고친 뒤 다시 잰 줄 배치를 되돌린 뒤에도
/// 모형에 남겨 두어(글은 되살아나도), 넣고 되돌린 구역의 R1 줄 배치가 R0'(열 때 줄 배치)와 달라진다. 그것을 이식하면
/// 고친 것이 없는데 받은 바이트와 달라졌다. 줄 배치 말고도 다른 단위는 이 규칙과 상관없이 예전 갈래(잠김 거절·R1)를 탄다.
pub(crate) fn untouched_layout(section: u32, journal: &EditJournal, opt: &PreserveOptions) -> LayoutPolicy {
    if journal.section_untouched(section) {
        LayoutPolicy::KeepOriginal
    } else {
        opt.layout
    }
}

/// R1에서 가져오는(고친) 단위의 줄 배치.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditedLineSeg {
    /// rhwp 계산값 그대로(기본).
    #[default]
    Keep,
    /// 최상위 문단 PARA_LINE_SEG를 빼고 줄 수 0(한컴 꾸러미 C 전용).
    Strip,
    /// 최상위 문단 줄 배치 tag의 bit 31을 지움(한컴 꾸러미 D 전용).
    ClearBit31,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreserveOptions {
    pub layout: LayoutPolicy,
    pub edited_lineseg: EditedLineSeg,
    /// hwp: 문단 스타일이 바뀐 열린 단위(`hwp::restyled`)의 줄 배치(M3d, 기본 `Strip`). rhwp 스타일 적용은 첫 줄 vpos를
    /// 0으로 되돌리고 bit 31을 켜서 그대로 두면 쪽 수가 달라진다(조사 C3). 그래서 본문 문단에 bit 31이 켜진 줄이 있을 때만
    /// 쓴다. `Keep`이면 `edited_lineseg` 규칙을 따른다.
    /// hwpx는 보지 않는다.
    pub restyled_lineseg: EditedLineSeg,
    /// hwp: 받은 파일에 줄 배치가 없던 문단에 생긴, rhwp가 스스로 잰 줄을 뺀다(`hwp.rs`의 "없던 줄"). 기본은 두는 것이다.
    pub drop_new_lines: bool,
}

impl Default for PreserveOptions {
    fn default() -> Self {
        PreserveOptions {
            layout: LayoutPolicy::default(),
            edited_lineseg: EditedLineSeg::default(),
            restyled_lineseg: EditedLineSeg::Strip,
            drop_new_lines: false,
        }
    }
}

/// 병합 결과 셈. 단위 수는 다시 짠 구역(R1이 O와 다른 구역)만 센다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// O 단위를 그대로 쓴 수.
    pub kept: u32,
    /// O 단위에 R1 줄 배치를 이식한 수.
    pub grafted: u32,
    /// R1 단위를 쓴 수(고친 문단·새 문단).
    pub rewritten: u32,
    /// 출력 DocInfo가 O와 바이트까지 같은가.
    pub docinfo_original: bool,
    /// R1에만 있어 뺀 스트림(`/RhwpLineSegTags` 등).
    pub dropped_streams: Vec<String>,
    /// 단위 안 병합(`Inner`)으로 쓴 단위 수.
    pub inner: u32,
    /// R1에만 있어 출력에 더한 묶음 항목(hwpx: 새 그림 바이트의 출력 zip 경로, hwp: `/BinData/*` 스트림 이름).
    /// 이것은 `dropped_streams`에 넣지 않는다.
    pub added_items: Vec<String>,
    /// 머리에 덧붙인 요소: (표, 개수). hwpx는 `charPr`·`paraPr`·`font#{언어}`(`hwpx_header`), hwp는 DocInfo에 덧붙인
    /// CHAR_SHAPE·PARA_SHAPE·FACE_NAME을 같은 이름으로 센다(BIN_DATA는 세지 않는다).
    pub header_appended: Vec<(String, u32)>,
    /// hwp: 스타일이 바뀌어 `restyled_lineseg`로 줄 배치를 다룬 단위 수(M3d).
    pub restyled: u32,
    /// 용지 값만 원본에 심은 단위 수(`page_def`). `kept`·`grafted`에 세지 않는다.
    pub planted: u32,
    /// 본문 폭이 바뀐 구역에서 줄 배치를 R1에 맞춘(뺀 것 포함) 원본 단위 수(`page_def`).
    pub relaid: u32,
    /// 각주·미주 번호만 원본에 심은 단위 수(`note_num`). 위의 셈과 겹쳐 센다.
    pub renumbered: u32,
    /// hwp: 받은 파일에 줄 배치가 없던 문단에 rhwp가 스스로 잰 줄이 생긴 수(`PreserveOptions::drop_new_lines`면 뺀 수).
    pub new_lines: u32,
}

/// hwpx 머리(header.xml)에서 끝에 덧붙기를 받는 표(M3d). M3e가 `borderFill`을 더한다.
pub const HEADER_APPEND_M3D: &[&str] = &["charPr", "paraPr", "font"];
/// hwpx 머리에서 끝에 덧붙기를 받는 표(M3e): M3d 것에 표 칸 배경·테두리(`borderFill`)를 더한다.
pub const HEADER_APPEND_M3E: &[&str] = &["charPr", "paraPr", "font", "borderFill"];
/// 저장이 쓰는 표: M3e 것에 차례의 오른쪽 탭(`tabPr`)을 더한다.
pub const HEADER_APPEND: &[&str] = &["charPr", "paraPr", "font", "borderFill", "tabPr"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreserveError {
    /// 레코드·CFB·압축을 풀지 못함, 지도가 이상함.
    Parse(String),
    /// R1에 O에 없던 구역 스트림이 생김.
    NewSection,
    /// 편집 지도 길이·원본 번호가 R1·O 단위 수와 맞지 않음.
    UnitCount { section: u32 },
    /// 머리 정보(DocInfo 레코드 구성)가 맞출 수 없게 바뀜.
    HeaderChanged,
    /// 보존 병합을 할 수 없는 문서(암호·배포용·본문이 `/ViewText`에 있음, 아직 안 되는 형식).
    Unsupported,
    /// 잠긴 O 단위(`PreserveBase::locked`)를 R1 단위로 바꾸거나 빼야 하는 병합(이중 안전, 고칠 때 이미 막는다).
    Locked { section: u32 },
    /// 단위 안 병합의 마디 규칙이 받지 않음(저장은 MergeFailed). `why`는 고정 글: "자기 부분", "자식 모양",
    /// "나눔·합침 자리", "목록 지도", "캡션", "덧붙은 값", "조각 고치기", "나무", "미주"(글 말고 다른 것이 바뀜), "줄 배치"(본문
    /// 폭이 바뀐 구역에서 원본 단위의 줄 배치를 R1에 맞추지 못함), "각주 번호"(각주·미주의 번호를 심을 칸이 원본에 맞지 않음).
    InnerConflict { section: u32, why: &'static str },
}

impl fmt::Display for PreserveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PreserveError::Parse(s) => write!(f, "보존 병합: 해석 실패({s})"),
            PreserveError::NewSection => write!(f, "보존 병합: 새 구역 스트림이 생김"),
            PreserveError::UnitCount { section } => write!(f, "보존 병합: 구역 {section}의 단위 수가 맞지 않음"),
            PreserveError::HeaderChanged => write!(f, "보존 병합: 문서 정보가 맞출 수 없게 바뀜"),
            PreserveError::Unsupported => write!(f, "보존 병합: 지원하지 않는 문서"),
            PreserveError::Locked { section } => write!(f, "보존 병합: 구역 {section}의 잠긴 단위를 바꾸려 함"),
            PreserveError::InnerConflict { section, why } => {
                write!(f, "보존 병합: 구역 {section}의 단위 안 병합을 받지 않음({why})")
            }
        }
    }
}

impl std::error::Error for PreserveError {}

/// O·R0'(기준)·R1을 편집 지도로 병합한 파일 바이트. 파일을 쓰지 않는다. 패닉하지 않는다(안에서 난 패닉도 `Parse`).
pub fn merge(
    base: &PreserveBase,
    r1: &[u8],
    journal: &EditJournal,
    opt: &PreserveOptions,
) -> Result<(Vec<u8>, MergeReport), PreserveError> {
    // cfb·flate2·zip·XML 훑기가 이상한 입력에 패닉하더라도 저장 스레드를 죽이지 않는다.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match base.format {
        BaseFormat::Hwp => hwp::merge(base, r1, journal, opt),
        BaseFormat::Hwpx => hwpx::merge(base, r1, journal, opt),
    }))
    .unwrap_or_else(|_| Err(PreserveError::Parse("병합 중 패닉".into())))
}

/// 열 때 검사: 원본 O만 보고 이 문서가 보존 병합의 입력이 될 수 있는지 답한다(싸게: 구역을 풀거나 해시를 재지 않는다).
/// - hwp: cfb로 열린다, FileHeader를 읽는다, 암호·배포용 비트 없음, `/ViewText` 없음(이 셋은 `Unsupported`),
///   `/DocInfo`와 `/BodyText/Section0`이 있다.
/// - hwpx: zip이 열린다, content.hpf에 구역이 있다, `Contents/header.xml`과 구역 XML 항목이 있다,
///   구역 XML 뿌리에 문단 이름공간 접두어가 있다.
///
/// `merge`는 같은 조건을 다시 본다(이중 안전). 패닉하지 않는다.
pub fn precheck(format: BaseFormat, orig: &[u8]) -> Result<(), PreserveError> {
    std::panic::catch_unwind(|| match format {
        BaseFormat::Hwp => hwp::precheck(orig),
        BaseFormat::Hwpx => hwpx::precheck(orig),
    })
    .unwrap_or_else(|_| Err(PreserveError::Parse("열 때 검사 중 패닉".into())))
}
