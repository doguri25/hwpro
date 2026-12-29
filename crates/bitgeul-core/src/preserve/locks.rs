//! 단위 잠금 지도(M3a). 잠금 지도의 타입과 그 지도를 따라 내려가는 `lock_at`, rhwp 모형의 모양(`ModelShape`).
//!
//! 단위 하나(최상위 문단)는 `Open`(M2 규칙으로 통째 고칠 수 있음), `Locked`(고칠 수 없음), `Inner`(단위 머리는
//! 원본 바이트로 두고, 칸 문단 지도가 가리키는 문단만 고칠 수 있음) 가운데 하나다.
//! 칸 문단 지도는 rhwp 모형 순번(`TextPos.cell`의 `CellStep`)으로 찾는다.

use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::tree::{pair, same_shape, Node, PairPara, PairTable};
use crate::engine::journal::EditJournal;
use crate::protocol::CellStep;

/// 기준 만들기 선택지. `OFF`면 M2와 같다(rhwp가 다르게 쓰는 단위는 통째로 잠김).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureOptions {
    /// 단위 안 병합(M3a ①). 끄면 `Inner`를 만들지 않는다.
    pub inner: bool,
    /// ② 개체를 품은 최상위 문단 자기 글을 연다(`inner`일 때만).
    pub top_text: bool,
    /// ③ hwp 확장 컨트롤 글자의 덧붙은 값만 다른 문단 글을 연다(`inner`일 때만, hwpx는 무시).
    pub ext_payload: bool,
}

impl CaptureOptions {
    pub const OFF: CaptureOptions = CaptureOptions { inner: false, top_text: false, ext_payload: false };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitLock {
    Open,
    Locked,
    Inner(Box<InnerUnit>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerUnit {
    /// R0' 단위. hwp: 풀린 구역 스트림의 그 단위 레코드 바이트. hwpx: 그 단위 XML을 `Fixer::fix`로 O 꼴로 고친 UTF-8.
    pub r0: Box<[u8]>,
    /// 최상위 문단(단위 뿌리)의 지도.
    pub root: ParaLock,
    /// 글을 고칠 수 있는 머리말·꼬리말의 모형 컨트롤 순번(`open_heads`). 병합이 하위 나무째 받는 것들이다.
    pub heads: Vec<u32>,
    /// 글을 고칠 수 있는 미주의 모형 컨트롤 순번(`open_ends`, hwpx만). 병합이 글 문단만 받는 것들이다(`inner_hwpx` 규칙 10).
    pub ends: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaLock {
    /// 자기 글을 고칠 수 있다(자기 부분 O = R0', 줄 배치 가림. ③이면 덧붙은 값도 가림). 뿌리는 `top_text`일 때만.
    pub text: bool,
    /// 통째로 바꿀 수 있다(하위 나무 전체 O = R0', 줄 배치 가림). 뿌리는 늘 false.
    pub whole: bool,
    /// 모형 `Paragraph::controls` 순번마다: 짝지은 표나 글상자가 든 그리기 개체면 `Some`, 아니면 `None`(그 안은 잠김).
    pub controls: Vec<Option<TableLock>>,
    /// 글을 고칠 수 있는 각주의 모형 컨트롤 순번(표 칸 문단에서만 짓는다). 병합이 하위 나무째 받는 것들이다.
    pub notes: Vec<u32>,
}

/// 짝지은 표, 또는 글상자가 든 그리기 개체(글상자 하나가 칸 하나다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableLock {
    /// 나무에서 이 문단 마디의 몇째 컨트롤 마디인가.
    pub tree: u32,
    /// 모형 `Table::cells` 순번(글상자는 rhwp의 글상자 순번)마다.
    pub cells: Vec<CellLock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellLock {
    /// 그 컨트롤 마디의 몇째 목록 마디인가(캡션 목록도 센 순번).
    pub tree: u32,
    /// 원본 칸 문단 순번마다.
    pub paras: Vec<ParaLock>,
}

/// 잠금 검사가 묻는 열림.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Text,
    Whole,
}

/// R0'를 만든 rhwp 모형의 모양(순번 짝에 쓴다).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelShape {
    pub sections: Vec<Vec<ParaShape>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaShape {
    pub controls: Vec<CtrlShape>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CtrlShape {
    /// 표. `cells[칸][칸 문단]`.
    Table { cells: Vec<Vec<ParaShape>> },
    /// 머리말(참)이나 꼬리말(거짓).
    HeadFoot { header: bool },
    Footnote,
    Endnote,
    /// 최상위 문단이나 표 칸의 문단에 붙은 그리기 개체(그림도). `boxes[글상자][글상자 문단]`이고 글상자는 rhwp의 순번 차례다(묶음이면
    /// 자식의 깊이 우선). 글상자가 없으면 비어 있다(나무의 그리기 마디와 수를 맞추는 데 쓴다).
    Drawing { boxes: Vec<Vec<ParaShape>> },
    Other,
}

impl ModelShape {
    /// 구역 → 최상위 문단 → 컨트롤(표면 칸마다, 그리기 개체면 글상자마다 그 문단들의 `ParaShape`, 재귀).
    pub fn of(core: &DocumentCore) -> ModelShape {
        ModelShape {
            sections: core
                .document()
                .sections
                .iter()
                .map(|s| s.paragraphs.iter().map(|p| para_shape(p, true)).collect())
                .collect(),
        }
    }
}

/// 문단 하나의 모양. `open`이 아니면(글상자 안) 그리기 개체는 `Other`다: 글상자 안의 글상자는 열지 않는다.
fn para_shape(p: &Paragraph, open: bool) -> ParaShape {
    let list = |paras: &[Paragraph], open| paras.iter().map(|q| para_shape(q, open)).collect();
    ParaShape {
        controls: p
            .controls
            .iter()
            .map(|c| match c {
                Control::Table(t) => CtrlShape::Table { cells: t.cells.iter().map(|cell| list(&cell.paragraphs, open)).collect() },
                Control::Shape(s) if open => {
                    let boxes = (0..s.textbox_shape_count()).filter_map(|i| s.textbox_shape_at(i)?.drawing()?.text_box.as_ref());
                    CtrlShape::Drawing { boxes: boxes.map(|b| list(&b.paragraphs, false)).collect() }
                }
                Control::Picture(_) if open => CtrlShape::Drawing { boxes: Vec::new() },
                Control::Header(_) => CtrlShape::HeadFoot { header: true },
                Control::Footer(_) => CtrlShape::HeadFoot { header: false },
                Control::Footnote(_) => CtrlShape::Footnote,
                Control::Endnote(_) => CtrlShape::Endnote,
                _ => CtrlShape::Other,
            })
            .collect(),
    }
}

/// 병합·검사가 단위 하나를 다룰 때의 자리.
#[derive(Clone, Copy)]
pub(crate) struct UnitAt<'a> {
    pub section: u32,
    /// 원본 최상위 문단.
    pub para: u32,
    pub journal: &'a EditJournal,
}

impl ParaLock {
    /// 칸 길 `cell`을 따라 내려가 그 문단의 지도. 길 중간이 `None`이거나 범위 밖이면 `None`.
    pub(crate) fn descend(&self, cell: &[CellStep]) -> Option<&ParaLock> {
        let mut cur = self;
        for s in cell {
            cur = cur
                .controls
                .get(s.control as usize)?
                .as_ref()?
                .cells
                .get(s.cell as usize)?
                .paras
                .get(s.para as usize)?;
        }
        Some(cur)
    }

    /// 이 문단이나 그 아래 칸 문단 가운데 글을 고칠 수 있는 곳이 있는가.
    pub(crate) fn any_text(&self) -> bool {
        self.text
            || self
                .controls
                .iter()
                .flatten()
                .any(|t| t.cells.iter().any(|c| c.paras.iter().any(ParaLock::any_text)))
    }

    /// 이 문단이 `need`를 만족하게 열려 있는가.
    pub(crate) fn opens(&self, need: Need) -> bool {
        match need {
            Need::Text => self.text,
            Need::Whole => self.whole,
        }
    }
}

impl UnitLock {
    /// 이 단위 안 자리 하나가 잠겼는가(`cell`은 원본 칸 길). 머리말·꼬리말의 글(그 안의 표 칸도)은 컨트롤만 보고 안쪽 문단은
    /// 보지 않는다: 병합이 그 컨트롤을 하위 나무째 받는다. 표 칸의 각주 글도 그렇다. 본문 미주는 병합이 글 문단만 받는다(hwpx).
    /// 본문 각주는 단위가 통째로 열려야 한다.
    pub(crate) fn locked_at(&self, cell: &[CellStep], need: Need) -> bool {
        match self {
            UnitLock::Open => false,
            UnitLock::Locked => true,
            UnitLock::Inner(u) => match cell {
                [step, ..] if need == Need::Text && u.heads.contains(&step.control) => false,
                [step] if need == Need::Text && u.ends.contains(&step.control) => false,
                [host @ .., note]
                    if need == Need::Text
                        && !host.is_empty()
                        && u.root.descend(host).is_some_and(|p| p.notes.contains(&note.control)) =>
                {
                    false
                }
                _ => !u.root.descend(cell).is_some_and(|p| p.opens(need)),
            },
        }
    }

    /// 고칠 수 있는 곳이 있는가(Open이거나 Inner의 어느 문단 글이 열림).
    pub(crate) fn editable(&self) -> bool {
        match self {
            UnitLock::Open => true,
            UnitLock::Locked => false,
            UnitLock::Inner(u) => u.root.any_text(),
        }
    }
}

// ---- 지도 만들기(T3) ----

/// 같은 모양인 O·R0' 문단 마디와 짝으로 지도를 만든다. `eq(o, b)` = (자기 부분 같음, 하위 나무째 같음).
/// 짝지은 표 안은 칸 문단마다 재귀한다. 나무에서 짝의 순번을 찾지 못하면 그 표는 `None`(잠김).
pub(crate) fn para_lock(
    o: &Node,
    b: &Node,
    pair: &PairPara,
    eq: &mut dyn FnMut(&Node, &Node) -> (bool, bool),
) -> ParaLock {
    let (text, whole) = eq(o, b);
    let controls = pair.controls.iter().map(|t| t.as_ref().and_then(|t| table_lock(o, b, t, eq))).collect();
    ParaLock { text, whole: whole && text, controls, notes: Vec::new() }
}

fn table_lock(
    o: &Node,
    b: &Node,
    t: &PairTable,
    eq: &mut dyn FnMut(&Node, &Node) -> (bool, bool),
) -> Option<TableLock> {
    let oc = o.children().nth(t.tree as usize)?;
    let bc = b.children().nth(t.tree as usize)?;
    let mut cells = Vec::with_capacity(t.cells.len());
    for c in &t.cells {
        let ol = oc.children().nth(c.tree as usize)?;
        let bl = bc.children().nth(c.tree as usize)?;
        if ol.children().count() != c.paras.len() || bl.children().count() != c.paras.len() {
            return None;
        }
        let paras = c.paras.iter().zip(ol.children().zip(bl.children())).map(|(p, (x, y))| para_lock(x, y, p, eq)).collect();
        cells.push(CellLock { tree: c.tree, paras });
    }
    Some(TableLock { tree: t.tree, cells })
}

/// 지도에 글을 고칠 수 있는 문단이 하나라도 있는가.
pub(crate) fn has_open_text(p: &ParaLock) -> bool {
    p.any_text()
}

/// 단위 하나(O·R0' 뿌리 문단 마디)의 `Inner` 뿌리 지도. 두 나무의 모양이 다르거나 열린 글이 없으면 `None`(Locked).
/// 순번 짝은 R0' 나무와 모형으로 짓는다. 뿌리는 통째가 아니고(통째로 같으면 Open이다), 글은 `top_text`일 때만 연다.
pub(crate) fn root_lock(
    o: &Node,
    b: &Node,
    model: &ParaShape,
    opt: CaptureOptions,
    eq: &mut dyn FnMut(&Node, &Node) -> (bool, bool),
) -> Option<ParaLock> {
    if !same_shape(o, b) {
        return None;
    }
    let mut root = para_lock(o, b, &pair(b, model), eq);
    root.whole = false;
    root.text = root.text && opt.top_text;
    has_open_text(&root).then_some(root)
}

/// 뿌리 문단의 머리말·꼬리말 가운데 글을 고칠 수 있는 것(모형 컨트롤 순번). `root_lock`을 지난(모양이 같은) 두 뿌리만 온다.
/// `kinds`는 컨트롤 마디에 든 머리말(참)·꼬리말(거짓)을 차례대로, `same`은 O와 R0' 마디가 병합이 하위 나무째 받을 만큼 같은가를
/// 답한다.
pub(crate) fn open_heads(
    o: &Node,
    b: &Node,
    model: &ParaShape,
    kinds: impl Fn(&Node) -> Vec<bool>,
    same: impl Fn(&Node, &Node) -> bool,
) -> Vec<u32> {
    let shape = |c: &CtrlShape| if let CtrlShape::HeadFoot { header } = c { Some(*header) } else { None };
    open_ctrls(o, b, model, &kinds, shape, &same)
}

/// 뿌리 문단의 미주 가운데 글을 고칠 수 있는 것(모형 컨트롤 순번). `count`는 컨트롤 마디에 든 미주의 수, `same`은 O와 R0' 마디가
/// 병합이 글 문단을 받을 만큼 같은가를 답한다.
pub(crate) fn open_ends(
    o: &Node,
    b: &Node,
    model: &ParaShape,
    count: impl Fn(&Node) -> usize,
    same: impl Fn(&Node, &Node) -> bool,
) -> Vec<u32> {
    open_ctrls(o, b, model, &|n: &Node| vec![(); count(n)], |c| matches!(c, CtrlShape::Endnote).then_some(()), &same)
}

/// 뿌리에 바로 놓인 표의 칸 문단마다, 글을 고칠 수 있는 각주를 지도에 적는다. `count`는 컨트롤 마디에 든 각주의 수, `same`은
/// `open_heads`의 것과 같다. 칸 문단의 글이 잠겼어도 각주는 열린다(병합이 자기 부분은 원본대로 둔다).
pub(crate) fn open_notes(
    root: &mut ParaLock,
    o: &Node,
    b: &Node,
    model: &ParaShape,
    count: impl Fn(&Node) -> usize,
    same: impl Fn(&Node, &Node) -> bool,
) {
    let kinds = |n: &Node| vec![(); count(n)];
    let shape = |c: &CtrlShape| matches!(c, CtrlShape::Footnote).then_some(());
    for (lock, ctrl) in root.controls.iter_mut().zip(&model.controls) {
        let (Some(t), CtrlShape::Table { cells }) = (lock, ctrl) else { continue };
        let (Some(oc), Some(bc)) = (o.children().nth(t.tree as usize), b.children().nth(t.tree as usize)) else { continue };
        for (cell, shapes) in t.cells.iter_mut().zip(cells) {
            let (Some(ol), Some(bl)) = (oc.children().nth(cell.tree as usize), bc.children().nth(cell.tree as usize)) else { continue };
            for (p, (m, (x, y))) in cell.paras.iter_mut().zip(shapes.iter().zip(ol.children().zip(bl.children()))) {
                p.notes = open_ctrls(x, y, m, &kinds, shape, &same);
            }
        }
    }
}

/// 문단 하나의 컨트롤 가운데 한 갈래(`shape`가 `Some`인 것)에서 열린 것의 모형 순번. 나무와 모형은 나온 차례로 짝짓고, 차례나 수가
/// 맞지 않으면 하나도 열지 않는다.
fn open_ctrls<K: Copy + PartialEq>(
    o: &Node,
    b: &Node,
    model: &ParaShape,
    kinds: &impl Fn(&Node) -> Vec<K>,
    shape: impl Fn(&CtrlShape) -> Option<K>,
    same: &impl Fn(&Node, &Node) -> bool,
) -> Vec<u32> {
    let tree: Vec<(K, bool)> = o
        .children()
        .zip(b.children())
        .flat_map(|(x, y)| {
            let found = kinds(y);
            let open = !found.is_empty() && same(x, y);
            found.into_iter().map(move |kind| (kind, open))
        })
        .collect();
    let shapes: Vec<(u32, K)> = (0u32..).zip(&model.controls).filter_map(|(k, c)| shape(c).map(|kind| (k, kind))).collect();
    if !tree.iter().map(|t| t.0).eq(shapes.iter().map(|s| s.1)) {
        return Vec::new();
    }
    tree.iter().zip(&shapes).filter(|(t, _)| t.1).map(|(_, s)| s.0).collect()
}
