//! 조합 칸(문서 안 임시 글). T2는 자리만 만들고 T6가 채운다.
//!
//! 이 파일의 `impl DocEngine` 메서드는 `DocEngine`의 공개 API다(시그니처는 계획서 그대로).
//! T6가 쓸 `DocEngine` 도구(engine/mod.rs): `ensure_editable()`, `ensure_base()`, `check_locks()`, `begin_batch()`,
//! `end_batch()`, `after_change()`, `edit_result(caret)`, 필드 `composition`.
//! 약속: `apply`·`undo`·`redo`는 시작할 때 `clear_composition()`을 부른다(이미 연결됨).
//! 임시 글은 되돌리기 기록·편집 지도에 넣지 않는다(`journal.touch`도 하지 않는다).

use rhwp::model::paragraph::CharShapeRef;
use rhwp::{DocumentCore, HwpError};

use super::band::Beside;
use super::cell_frames::CellFrames;
use super::edit::{self, Rest};
use super::erase::{self, Spread};
use super::error::EngineError;
use super::flow;
use super::host_row::{self, HostRow, Watch};
use super::journal::EditJournal;
use super::look::{self, Look};
use super::marks;
use super::note_make;
use super::slot;
use super::spill::{self, Crossed, Spilt};
use super::tall::Tall;
use super::zone;
use super::zone_edit::{self, ParasSave};
use super::{brush, format, DocEngine};
use crate::protocol::{EditCmd, EditResult, TextPos};

/// 문서에 들어가 있는 임시 글: `at`부터 `len`글자(스칼라). `text`는 실패했을 때 되돌려 넣으려고 들고 있다.
/// `after`가 있으면 `at`에 달린 그 각주 번호의 뒤에 넣은 것이다. `saved`는 머리말·꼬리말·각주일 때 넣기 전의 문단 목록이다(지우지 않고 이것을 되살려 줄 배치까지 처음으로 돌린다).
/// `row`는 표의 칸일 때 넣기 전의 표 높이와 줄이고, `beside`는 둘러싸기 그림 옆의 본문일 때 넣기 전의 줄들이다.
/// `cells`는 표의 칸일 때 넣기 전의 칸의 줄이다.
/// `runs`는 서식까지 붙인 바로 뒤라 붙이는 자리의 모양을 입혔을 때, 넣기 전 문단의 글자 모양 구간이다.
#[derive(Debug, Clone)]
pub(crate) struct Composition {
    pub at: TextPos,
    pub len: u32,
    pub text: String,
    pub after: Option<u32>,
    pub saved: Option<ParasSave>,
    /// 넣으면 잃는 문단 모양(`look::look_to_type`). 임시 글을 지울 때 되살린다.
    pub look: Option<Look>,
    pub row: Option<HostRow>,
    pub beside: Option<Beside>,
    pub cells: CellFrames,
    /// 글자처럼 놓인 표가 있는 본문 문단일 때 넣기 전의 줄이다.
    pub tall: Option<Tall>,
    pub runs: Option<Vec<CharShapeRef>>,
    /// 줄 배치 없이 받은 본문 문단이 가까이 있을 때 넣기 전의 줄이다.
    pub rest: Option<Rest>,
    /// 받은 여러 쪽 구역일 때 넣기 전의 줄마다의 자리다. 임시 글이 쪽을 넘기면 뒤 쪽의 되감김을 옮긴다(`flow.rs`).
    pub flow: Option<flow::Kept>,
    /// 넣기 전에 쪽을 넘어가 있던 개체 옆의 글과, 임시 글에 밀려 다시 접은 줄들의 넣기 전 모습(`spill.rs`).
    pub crossed: Crossed,
    pub spilt: Vec<Spilt>,
}

/// 임시 글을 넣기 전의 것(`Composition`의 `saved`와 `runs`).
type Kept = (Option<ParasSave>, Option<Vec<CharShapeRef>>);

type CellPath = Vec<(usize, usize, usize)>;

fn cell_path(pos: &TextPos) -> CellPath {
    pos.cell.iter().map(|s| (s.control as usize, s.cell as usize, s.para as usize)).collect()
}

fn rhwp_err(what: &'static str) -> impl Fn(HwpError) -> EngineError {
    move |e| EngineError::edit_failed(format!("{what}: {e}"))
}

/// `at`(`after`가 있으면 그 각주 번호 뒤)에 글을 넣는다(본문·칸·머리말·각주). 편집 지도·되돌리기에는 손대지 않는다.
/// 마크다운 문서면 친 글의 표시를 정하고(`marks.rs`), 덮어쓰는 자리면 지운 글이 있던 쪽에 둔다(`seam.rs`).
fn put(core: &mut DocumentCore, journal: &EditJournal, at: &TextPos, after: Option<u32>, text: &str) -> Result<(), EngineError> {
    let seam = journal.seam_for(core, at, after);
    let seam = seam.as_ref();
    if let Some(control) = after {
        return note_make::put_after(core, at, control, text, seam);
    }
    if zone_edit::is_in(core, at) {
        return zone_edit::insert_along(core, at, text, seam);
    }
    let (s, p, o) = (at.section as usize, at.para as usize, at.offset as usize);
    let mark = journal.marked().then(|| marks::typed_at(core, at));
    if at.cell.is_empty() {
        edit::with_below_at(core, at, |core| {
            slot::typed(core, at, text, seam, |core| core.insert_text_native(s, p, o, text).map(drop).map_err(rhwp_err("조합 넣기")))
        })?;
    } else {
        slot::typed(core, at, text, seam, |core| {
            core.insert_text_in_cell_by_path(s, p, &cell_path(at), o, text).map(drop).map_err(rhwp_err("조합 칸 넣기"))
        })?;
    }
    mark.map_or(Ok(()), |m| marks::settle(core, at, text.chars().count() as u32, m))
}

/// 임시 글을 지운다(같은 문단 안). 글만 지운다: 같은 자리의 표·그림·구역 정의는 남는다.
fn take(core: &mut DocumentCore, old: &Composition) -> Result<(), EngineError> {
    if let Some(saved) = &old.saved {
        return saved.put(core);
    }
    let (at, len) = (&old.at, old.len);
    let (s, p, o) = (at.section as usize, at.para as usize, at.offset as usize);
    erase::taking_back(core, at, len, |core| {
        if at.cell.is_empty() {
            erase::delete(core, at, len, Spread::Allow).map_err(rhwp_err("조합 지우기"))
        } else {
            core.delete_text_in_cell_by_path(s, p, &cell_path(at), o, len as usize).map(drop).map_err(rhwp_err("조합 칸 지우기"))
        }
    })?;
    if let Some(runs) = &old.runs {
        brush::para_mut(core, at)?.char_shapes.clone_from(runs);
    }
    if let Some(rest) = &old.rest {
        rest.put(core)?;
    }
    old.look.as_ref().map_or(Ok(()), |look| look::put_looks(core, at, std::slice::from_ref(look)))
}

fn pos_after(at: &TextPos, len: u32) -> TextPos {
    TextPos { offset: at.offset + len, ..at.clone() }
}

impl DocEngine {
    /// 조합 중 글을 문서에 임시로 넣는다(`""`이면 조합 취소). 위치는 임시 글이 없는 문서 기준.
    ///
    /// 한 배치 안에서 옛 임시 글을 옛 칸 자리에서 지우고 새 글을 `at`에 넣는다. 되돌리기 기록과
    /// 편집 지도는 건드리지 않는다. 실패하면 옛 임시 글을 되돌려 놓아 칸이 늘 문서와 맞는다.
    pub fn compose(&mut self, at: &TextPos, text: &str) -> Result<EditResult, EngineError> {
        self.compose_at(at, None, text)
    }

    /// `compose`와 같다. `after`가 있으면 `at`에 달린 그 각주 번호의 뒤에 넣는다(`Caret.after`).
    pub fn compose_at(&mut self, at: &TextPos, after: Option<u32>, text: &str) -> Result<EditResult, EngineError> {
        self.ensure_editable()?;
        let cmd = match after {
            Some(control) => EditCmd::InsertTextAfter { at: at.clone(), control, text: text.to_string() },
            None => EditCmd::InsertText { at: at.clone(), text: text.to_string() },
        };
        edit::precheck(&cmd)?;
        // 옛 임시 글이 있으면 아래 검사는 그 글을 지운 뒤에 한다. 자리의 종류는 임시 글과 상관없으므로 먼저 본다.
        zone::check(&self.core, &cmd)?;
        if self.composition.is_none() {
            edit::validate(&self.core, &cmd)?;
            if text.is_empty() {
                return Ok(self.edit_result_at(at.clone(), after));
            }
        }
        let base = self.ensure_base()?;
        self.check_locks(&base, &cmd)?;
        let stood = HostRow::before_batch(&self.core, &self.journal, &self.adopted, at);
        self.begin_batch()?;
        let result = self.swap_composition(&cmd, at, after, text, stood);
        if let Err(e) = self.end_batch() {
            eprintln!("빛글: 조합 배치 끝내기 실패: {}", e.detail);
        }
        let spilt = std::mem::take(&mut self.journal.spilt);
        if let Some(c) = &mut self.composition {
            c.spilt = spilt;
        }
        match result {
            Ok(changed) => {
                if changed {
                    self.after_change();
                    self.part_endnotes([&cmd]);
                }
                let len = self.composition.as_ref().map_or(0, |c| c.len);
                // 글이 남아 있으면 커서는 그 글 뒤라 번호와 상관없다.
                Ok(self.edit_result_at(pos_after(at, len), after.filter(|_| len == 0)))
            }
            Err((e, changed)) => {
                if changed {
                    self.after_change();
                }
                Err(e)
            }
        }
    }

    /// 배치 안에서 옛 임시 글을 새 글로 바꾼다. 성공하면 문서가 바뀌었는지, 실패하면 오류와
    /// (되돌리지 못해) 문서가 바뀐 채인지를 돌려준다. `stood`는 배치를 시작하기 전의 그 자리의 표다.
    fn swap_composition(
        &mut self,
        cmd: &EditCmd,
        at: &TextPos,
        after: Option<u32>,
        text: &str,
        mut stood: Option<HostRow>,
    ) -> Result<bool, (EngineError, bool)> {
        let old = self.composition.clone();
        if let Some(old) = &old {
            take(&mut self.core, old).map_err(|e| (e, true))?;
            self.composition = None;
        }
        let cells = match old.as_ref().map(|o| &o.cells) {
            Some(held) if !text.is_empty() && held.holds(at) => held.clone(),
            held => {
                held.map_or(Ok(()), |held| held.put(&mut self.core)).map_err(|e| (e, true))?;
                CellFrames::of(&self.core, &self.journal.snapshot(&[at.section]), [cmd])
            }
        };
        // 조합을 이어 가는 동안에는 처음 넣기 전의 표 높이를 들고만 있는다. 놓으면 구역을 다시 조판하게 되어 rhwp가 새 글에 맞춰 높이를
        // 고치지 못한다(`left_marks::carrying`).
        let row = match old.as_ref().and_then(|o| o.row.clone()) {
            Some(row) if !text.is_empty() && row.holds(at) => Some(row),
            held => {
                if let Some(row) = held {
                    row.put(&mut self.core).map_err(|e| (e, true))?;
                    // 새 글이 다른 칸에 들어간다. rhwp가 견줄 높이를 옛 글이 없는 것으로 새로 잰다.
                    let again = host_row::finish(&mut self.core, &mut self.journal);
                    again.and_then(|()| self.core.begin_batch_native().map(drop).map_err(rhwp_err("조합 배치"))).map_err(|e| (e, true))?;
                    stood = Some(row).filter(|row| row.holds(at)).or(stood);
                }
                HostRow::in_batch(&self.core, stood.as_ref(), at)
            }
        };
        // 조합을 이어 가면 옆의 줄은 늘 처음 넣기 전의 것에서 새로 맞춘다.
        let beside = match old.as_ref().and_then(|o| o.beside.clone()) {
            Some(held) => {
                held.put(&mut self.core).map_err(|e| (e, true))?;
                Some(held).filter(|h| h.holds(at)).or_else(|| Beside::at(&self.core, at))
            }
            None => Beside::at(&self.core, at),
        };
        let tall = match old.as_ref().and_then(|o| o.tall.clone()) {
            Some(held) => {
                held.put(&mut self.core).map_err(|e| (e, true))?;
                Tall::at(&self.core, at)
            }
            None => Tall::at(&self.core, at),
        };
        spill::put(&mut self.core, old.as_ref().map_or(&[], |o| &o.spilt)).map_err(|e| (e, true))?;
        // 쪽을 잇지 않는 구역의 줄은 버릴 때만 놓는다. 여기서 구역을 다시 짜면 rhwp가 칸이 자란 만큼 뒤 줄을 옮기지 못한다.
        let held = old.as_ref().and_then(|o| Some((o.flow.as_ref()?, o.at == *at)));
        if let Some((held, _)) = held.filter(|(held, _)| held.flows()) {
            held.put(&mut self.core).map_err(|e| (e, true))?;
        }
        let first = held.filter(|(held, same)| *same && !held.flows()).map(|(held, _)| held.clone());
        let flow = first.or_else(|| flow::Kept::of(&self.core, &self.journal, at.section, [cmd]));
        // 배치 안에서는 쪽이 옛 임시 글이 있던 때의 것이다. 같은 자리면 처음 넣기 전의 것을 쓴다.
        let crossed = old.as_ref().filter(|o| o.at == *at).map(|o| o.crossed.clone());
        let crossed = crossed.unwrap_or_else(|| Crossed::of(&self.core, &self.journal, at.section, at.para as usize));
        let now = HostRow::in_batch(&self.core, stood.as_ref(), at).map(|now| (now, row.clone()));
        self.journal.watch = Watch::at(&self.core, at, now, beside.as_ref(), tall.as_ref(), flow.as_ref(), crossed.clone());
        self.journal.watch.see(&self.core, cmd);
        let look = look::look_to_type(&self.core, at);
        let rest = Rest::of(&self.core, at);
        let inserted = self.insert_new(cmd, at, after, text);
        match inserted {
            Ok((saved, runs)) => {
                if !text.is_empty() {
                    let len = text.chars().count() as u32;
                    self.composition = Some(Composition { at: at.clone(), len, text: text.to_string(), after, saved, look, row, beside, cells, tall, runs, rest, flow, crossed, spilt: Vec::new() });
                }
                Ok(true)
            }
            Err(e) => {
                let Some(old) = old else { return Err((e, false)) };
                // 옛 임시 글을 되돌려 놓는다. 되돌리면 문서·칸이 처음과 같다. 누름틀에 넣으면 구역을 통째로 다시 조판할 수 있어 표를 다시 맞춘다.
                self.journal.watch.lose();
                match put(&mut self.core, &self.journal, &old.at, old.after, &old.text) {
                    Ok(()) => {
                        self.composition = Some(old);
                        Err((e, false))
                    }
                    Err(back) => {
                        eprintln!("빛글: 조합 되돌려 넣기 실패: {}", back.detail);
                        Err((e, true))
                    }
                }
            }
        }
    }

    /// 새 임시 글을 넣는다. 돌려주는 것은 `Composition`의 `saved`와 `runs`.
    fn insert_new(&mut self, cmd: &EditCmd, at: &TextPos, after: Option<u32>, text: &str) -> Result<Kept, EngineError> {
        if text.is_empty() {
            return Ok((None, None));
        }
        edit::validate(&self.core, cmd)?;
        #[cfg(feature = "testkit")]
        if self.fail_after.take().is_some() {
            return Err(EngineError::edit_failed("시험 고리: 실패 흉내"));
        }
        let saved = zone_edit::is_in(&self.core, at).then(|| ParasSave::of(&self.core, at)).transpose()?;
        let look = self.history.next_look(at).and_then(|n| n.follow(&self.core, cmd));
        let runs = look.as_ref().map(|_| format::paragraph(&self.core, at).map(|p| p.char_shapes.clone())).transpose()?;
        put(&mut self.core, &self.journal, at, after, text)?;
        look.iter().for_each(|look| self.journal.watch.see(&self.core, look));
        if let Some(Err(e)) = look.map(|look| brush::dress(&mut self.core, &look)) {
            // 임시 글은 들어갔다: 모양만 앞 글자의 것으로 보인다.
            eprintln!("빛글: 조합 글 모양 입히기 실패: {}", e.detail);
        }
        Ok((saved, runs))
    }

    /// 임시 글이 있으면 지운다(배치 하나, `after_change`). 지웠으면 true.
    pub fn clear_composition(&mut self) -> Result<bool, EngineError> {
        let Some(old) = self.composition.clone() else { return Ok(false) };
        self.begin_batch()?;
        let result = take(&mut self.core, &old)
            .and_then(|()| old.cells.put(&mut self.core))
            .and_then(|()| old.row.as_ref().map_or(Ok(()), |row| row.put(&mut self.core)))
            .and_then(|()| old.tall.as_ref().map_or(Ok(()), |t| t.put(&mut self.core)))
            .and_then(|()| old.beside.as_ref().map_or(Ok(()), |b| b.put(&mut self.core)))
            .and_then(|()| spill::put(&mut self.core, &old.spilt))
            .and_then(|()| old.flow.as_ref().map_or(Ok(()), |f| f.put(&mut self.core)));
        if let Err(e) = self.end_batch() {
            eprintln!("빛글: 조합 비우기 배치 끝내기 실패: {}", e.detail);
        }
        match result {
            Ok(()) => {
                self.composition = None;
                self.after_change();
                Ok(true)
            }
            Err(e) => {
                // 문서가 어떤 상태인지 모른다. 칸은 비우고 화면이 다시 그리게 한다.
                self.composition = None;
                self.after_change();
                Err(e)
            }
        }
    }

    pub fn is_composing(&self) -> bool {
        self.composition.is_some()
    }

    /// 조합 중 임시 글의 자리와 길이(스칼라). 원문 형식 갈래(`session::source`, ODT)가 편집 자리 기준인
    /// "임시 글이 없는 문단 글"을 셀 때 쓴다.
    pub(crate) fn composition_span(&self) -> Option<(&TextPos, u32)> {
        self.composition.as_ref().map(|c| (&c.at, c.len))
    }
}
