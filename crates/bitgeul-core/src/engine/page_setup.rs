//! 용지와 여백(`EditCmd::SetPage`, `doc_page_setup`, 두 번째 바퀴 N4).
//!
//! - 구역 하나의 폭·높이·방향·여백 일곱을 모두 받아 rhwp `set_page_def_native`로 바꾼다. 제본 방식(한쪽·맞쪽·위로)은 그대로
//!   둔다. 본문 폭이 바뀌면 rhwp가 그 구역의 본문 문단과 각주를 새 폭으로 다시 접는다(표 칸·머리말·꼬리말은 그대로).
//! - 값 검사(`BAD_ARGS`): 음수, 5m를 넘는 용지, 본문 폭이나 높이가 30mm보다 작아지는 값.
//! - 잠금: 문단이 아니라 구역의 용지 값을 묻는다(`PreserveBase::page_open`). 첫 문단이 통째로 잠겨도 값만 원본에 심을 수 있으면
//!   바꾼다. 심을 수 없으면 `PART_LOCKED`(구역, 첫 문단).
//! - 지금과 같은 값이면 할 일이 없다: 기록·수정 번호를 남기지 않는다.
//! - 바꾼 뒤에는 화면을 저장본과 같게 맞추고, 저장을 파일 없이 해 봐서 거절이면 되돌리고 `NOT_EDITABLE`로 답한다(`page_fit`).
//! - 되돌리기는 늘 명령 전 문서 사본(`Undo::Snapshot`)이다. 옛 값을 다시 넣으면 줄 배치가 원본과 달라진다.

use std::panic::{catch_unwind, AssertUnwindSafe};

use rhwp::model::control::Control;
use rhwp::model::page::PageDef;
use rhwp::DocumentCore;

use super::edit::{touch, Applied, Undo};
use super::error::EngineError;
use super::journal::EditJournal;
use super::{pages, DocEngine, Step};
use crate::preserve::PreserveBase;
use crate::protocol::{EditCmd, ErrorCode, PageMargins, PageSetup, TextPos, BODY_MIN_HU, HU_PER_PX, PAGE_MAX_HU};

/// 본문보다 이만큼(0.5mm) 넘게 넓어야 넓은 표로 센다: 값을 mm로 고를 때의 반올림과 쪽 정보의 자릿수(0.1px)에 흔들리지 않는다.
const WIDE_SLACK_HU: i64 = 142;

/// 구역의 처음(이 명령의 자리: 되돌린 뒤 커서, 오류의 자리).
pub(crate) fn section_start(section: u32) -> TextPos {
    TextPos { section, para: 0, offset: 0, cell: Vec::new() }
}

/// 명령이 주는 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Vals {
    width: i32,
    height: i32,
    landscape: bool,
    margins: PageMargins,
}

impl Vals {
    fn of(cmd: &EditCmd) -> Result<(u32, Vals), EngineError> {
        match cmd {
            EditCmd::SetPage { section, width, height, landscape, margins } => {
                Ok((*section, Vals { width: *width, height: *height, landscape: *landscape, margins: *margins }))
            }
            _ => Err(EngineError::bad_position()),
        }
    }

    /// 문서의 지금 값. i32에 들지 않는 값은 그 끝으로 본다(그런 값은 바꾸지 않아도 `BAD_ARGS`가 된다).
    fn now(d: &PageDef) -> Vals {
        let n = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
        Vals {
            width: n(d.width),
            height: n(d.height),
            landscape: d.landscape,
            margins: PageMargins {
                left: n(d.margin_left),
                right: n(d.margin_right),
                top: n(d.margin_top),
                bottom: n(d.margin_bottom),
                header: n(d.margin_header),
                footer: n(d.margin_footer),
                gutter: n(d.margin_gutter),
            },
        }
    }

    /// 본문의 (폭, 높이). 가로면 용지의 폭과 높이를 바꿔 쓴다.
    fn body(&self) -> (i64, i64) {
        let (w, h) = if self.landscape { (self.height, self.width) } else { (self.width, self.height) };
        let m = &self.margins;
        let sum = |v: &[i32]| v.iter().map(|x| i64::from(*x)).sum::<i64>();
        (i64::from(w) - sum(&[m.left, m.right, m.gutter]), i64::from(h) - sum(&[m.top, m.bottom, m.header, m.footer]))
    }

    fn ok(&self) -> bool {
        let m = &self.margins;
        let margins = [m.left, m.right, m.top, m.bottom, m.header, m.footer, m.gutter];
        let (w, h) = self.body();
        margins.iter().all(|v| *v >= 0)
            && [self.width, self.height].iter().all(|v| (0..=PAGE_MAX_HU).contains(v))
            && w.min(h) >= i64::from(BODY_MIN_HU)
    }

    fn json(&self) -> String {
        let m = &self.margins;
        serde_json::json!({
            "width": self.width, "height": self.height, "landscape": self.landscape,
            "marginLeft": m.left, "marginRight": m.right, "marginTop": m.top, "marginBottom": m.bottom,
            "marginHeader": m.header, "marginFooter": m.footer, "marginGutter": m.gutter,
        })
        .to_string()
    }
}

/// 구역의 최상위 문단에 든 표 가운데 본문 폭(`body`, HU)보다 넓은 것의 수. 표의 폭은 조판이 쓰는 값이다.
fn wide_tables(core: &DocumentCore, section: u32, body: i64) -> u32 {
    let paras = core.document().sections.get(section as usize).map_or(&[][..], |s| s.paragraphs.as_slice());
    let tables = paras.iter().flat_map(|p| &p.controls).filter_map(|c| match c {
        Control::Table(t) => Some(i64::from(t.flow_width_hu())),
        _ => None,
    });
    tables.filter(|w| *w > body + WIDE_SLACK_HU).count() as u32
}

fn page_def(core: &DocumentCore, section: u32) -> Result<&PageDef, EngineError> {
    let s = core.document().sections.get(section as usize).ok_or_else(EngineError::bad_position)?;
    Ok(&s.section_def.page_def)
}

/// 문서를 보지 않는 검사: 값의 범위.
pub(crate) fn precheck(cmd: &EditCmd) -> Result<(), EngineError> {
    if Vals::of(cmd)?.1.ok() {
        Ok(())
    } else {
        Err(EngineError::new(ErrorCode::BadArgs, "용지나 여백 값이 범위 밖"))
    }
}

/// 명령을 실행한다. 할 일이 없었으면 `None`(문서·지도 그대로). 실패하면 사본으로 되돌리고 그 오류로 답한다.
pub(crate) fn exec(
    core: &mut DocumentCore,
    journal: &mut EditJournal,
    cmd: &EditCmd,
) -> Result<Option<Applied>, EngineError> {
    let (section, new) = Vals::of(cmd)?;
    let old = Vals::now(page_def(core, section)?);
    if old == new {
        return Ok(None);
    }
    let before = journal.snapshot(&[section]);
    let id = core.save_snapshot_native();
    let run = |core: &mut DocumentCore, journal: &mut EditJournal| {
        touch(core, journal, section)?;
        if old.body().0 != new.body().0 {
            journal.mark_refolded(section);
        }
        // rhwp는 드문 문서에서 새 폭으로 다시 접다가 패닉한다(표본에서 한 번 봄). 사본이 있으므로 되살리고 오류로 답한다.
        match catch_unwind(AssertUnwindSafe(|| core.set_page_def_native(section as usize, &new.json()))) {
            Ok(r) => r.map_err(|e| EngineError::edit_failed(format!("용지 바꾸기: {e}"))),
            Err(_) => Err(EngineError::edit_failed("용지 바꾸기 중 패닉")),
        }
    };
    match run(core, journal) {
        Ok(_) => Ok(Some(Applied {
            forward: cmd.clone(),
            undo: Undo::Snapshot { id, journal: before },
            caret: section_start(section),
        })),
        Err(e) => {
            if let Err(r) = core.restore_snapshot_native(id) {
                eprintln!("빛글: 실패한 용지 바꾸기 되살리기 실패: {r}");
            }
            core.discard_snapshot_native(id);
            journal.restore(&before);
            Err(e)
        }
    }
}

impl DocEngine {
    /// 용지 바꾸기 하나. 할 일이 없으면 잠금도 묻지 않고 기록하지 않는다.
    pub(super) fn exec_page_setup(
        &mut self,
        index: usize,
        cmd: &EditCmd,
        base: &PreserveBase,
    ) -> Result<Step, EngineError> {
        let (section, new) = Vals::of(cmd)?;
        let old = Vals::now(page_def(&self.core, section)?);
        if old != new && self.page_locked(base, section, old.body().0 != new.body().0) {
            return Err(EngineError::part_locked(section, 0));
        }
        self.injected_failure(index)?;
        let done = exec(&mut self.core, &mut self.journal, cmd)?;
        Ok(Step { applied: done.into_iter().collect(), caret: section_start(section), skipped: 0, shut: None, cells: None })
    }

    /// 그 구역의 용지를 바꾸면 저장이 거절하는가. `width`: 본문 폭도 바뀌는가.
    fn page_locked(&self, base: &PreserveBase, section: u32, width: bool) -> bool {
        #[cfg(feature = "testkit")]
        if self.skip_locks {
            return false;
        }
        !base.page_open(section, width)
    }

    /// `page`쪽(0부터)이 든 구역의 지금 용지와 여백, 그 쪽에서 본문이 놓인 자리. 없는 쪽이면 `PAGE_OUT_OF_RANGE`. 보기 전용
    /// 문서도 답한다(`locked`가 참). 고칠 수 있는 문서는 병합 기준을 먼저 만들어 묻는다(`format_state`와 같다). 결과의 `doc_id`는
    /// 비워 둔다.
    pub fn page_setup(&mut self, page: u32) -> Result<PageSetup, EngineError> {
        let info = self.page_info(page)?;
        let section = pages::section_of(&info)?;
        let (body, mirrored) = pages::body_of(&info)?;
        let v = Vals::now(page_def(&self.core, section)?);
        let locked = !self.editability.editable
            || match self.ensure_base() {
                Ok(base) => self.page_locked(&base, section, true),
                Err(_) => true,
            };
        Ok(PageSetup {
            doc_id: String::new(),
            revision: self.revision,
            section,
            sections: self.core.document().sections.len() as u32,
            width: v.width,
            height: v.height,
            landscape: v.landscape,
            margins: v.margins,
            body,
            mirrored,
            wide: wide_tables(&self.core, section, (f64::from(body.width) * f64::from(HU_PER_PX)).round() as i64),
            locked,
        })
    }
}
