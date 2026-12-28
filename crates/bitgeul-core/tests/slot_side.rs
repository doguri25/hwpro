//! 각주나 미주의 번호와 누름틀이 맞붙은 자리: 친 글은 커서가 보이던 쪽에 놓인다.
//!
//! 번호는 글자로 세지 않고 틀의 표지도 그렇다. 그래서 `가¹[값]`의 번호 앞, 번호 뒤, 값의 처음은 `offset`이 모두 1이고, 번호의 앞뒤만
//! `Caret.after`로 가린다. 원소 넷(번호, 빈 틀, 찬 틀, 글)을 길이 셋까지 늘어놓은 모든 줄에서, 커서가 설 수 있는 모든 자리에 넣는다.
//! 바라는 자리는 여기서 따로 센다([`landing`]). 저장한 파일의 표지 차례와 견준다.
//!
//! 저장은 비싸므로 한 문서에 여러 줄을 문단으로 두고 줄마다 같은 순번의 경우를 한 뒤 한 번만 저장한다.

use std::io::Read;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, TAG_PARA_HEADER, TAG_PARA_TEXT};
use bitgeul_core::protocol::{Caret, CellStep, CharProps, EditCmd, EditResult, Motion, SlotAt, TextPos};
use bitgeul_core::testkit::{check_once, edit_fixture, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::{CharShapeRef, FieldRange, Paragraph};
use rhwp::DocumentCore;

/// 문단의 글, 틀의 표지(`[`, `]`), 각주 번호(`¹`)를 놓인 차례로.
type Line = Vec<char>;

const NOTE: char = '¹';
const GUIDE: &str = "안내";

fn is_text(c: char) -> bool {
    !matches!(c, '[' | ']' | NOTE)
}

/// 원소 넷을 길이 셋까지 늘어놓은 줄들과, 번호 둘 뒤의 빈 틀 바로 뒤에 글자가 있는 줄. 글자는 자리마다 다르다.
fn all_lines() -> Vec<Line> {
    let one = |e: usize, i: usize| match e {
        0 => vec![NOTE],
        1 => vec!['[', ']'],
        2 => vec!['[', ['김', '이', '박'][i], ']'],
        _ => vec![['가', '나', '다'][i]],
    };
    let mut out: Vec<Line> = Vec::new();
    for len in 1..=3u32 {
        for n in 0..4usize.pow(len) {
            out.push((0..len as usize).flat_map(|i| one(n / 4usize.pow(i as u32) % 4, i)).collect());
        }
    }
    out.push([one(0, 0), one(0, 1), one(1, 2), one(3, 2)].concat());
    out
}

/// 글 자리 `offset`에 모인 표지들의 처음과 끝.
fn gap(t: &[char], offset: usize) -> (usize, usize) {
    let texts: Vec<usize> = (0..t.len()).filter(|&i| is_text(t[i])).collect();
    (offset.checked_sub(1).map_or(0, |i| texts[i] + 1), texts.get(offset).copied().unwrap_or(t.len()))
}

/// `offset`에 달린 각주들의 (컨트롤 순번, 놓인 자리).
fn notes(t: &[char], offset: usize) -> Vec<(u32, usize)> {
    let (lo, hi) = gap(t, offset);
    let control = |i: usize| t[..i].iter().filter(|c| matches!(**c, '[' | NOTE)).count() as u32;
    (lo..hi).filter(|&i| t[i] == NOTE).map(|i| (control(i), i)).collect()
}

/// 커서가 `offset`(`after`가 있으면 그 번호 바로 뒤)에 있을 때 친 글이 놓일 자리. 커서가 닿는 곳은 이웃한 두 번호의 사이다. 거기에 틀이 있으면
/// 틀 안이고(빈 틀, 앞의 틀 차례), 없으면 번호에 바로 붙는다.
fn landing(t: &[char], offset: usize, after: Option<u32>) -> usize {
    let (lo, hi) = gap(t, offset);
    let here = notes(t, offset);
    let from = after.map_or(lo, |k| here.iter().find(|n| n.0 == k).expect("번호").1 + 1);
    let to = here.iter().map(|n| n.1).find(|&i| i >= from).unwrap_or(hi);
    let left = |m: usize| m.checked_sub(1).map(|i| t[i]);
    let empty = |m: &usize| left(*m) == Some('[') && t.get(*m) == Some(&']');
    let end = |m: &usize| left(*m).is_some_and(is_text) && t.get(*m) == Some(&']');
    let front = |m: &usize| left(*m) == Some('[') && t.get(*m).is_some_and(|c| is_text(*c));
    (from..=to).find(empty).or_else(|| (from..=to).find(end)).or_else(|| (from..=to).find(front)).unwrap_or(from)
}

fn with(t: &[char], m: usize, text: &str) -> Line {
    t[..m].iter().copied().chain(text.chars()).chain(t[m..].iter().copied()).collect()
}

fn show(t: &[char]) -> String {
    t.iter().collect()
}

// ---- 문서 ----

/// 줄이 놓이는 곳과 번호의 종류.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Body,
    Cell,
    /// 본문이고, 번호가 각주가 아니라 미주의 것이다.
    End,
}

fn para(core: &mut DocumentCore, place: Place, i: usize) -> &mut Paragraph {
    let body = &mut core.document_mut().sections[0].paragraphs;
    match place {
        Place::Body | Place::End => &mut body[i],
        Place::Cell => match &mut body[1].controls[0] {
            Control::Table(t) => &mut t.cells[1].paragraphs[i],
            _ => panic!("표"),
        },
    }
}

fn at(place: Place, i: usize, offset: usize) -> TextPos {
    let (i, offset) = (i as u32, offset as u32);
    match place {
        Place::Body | Place::End => TextPos { section: 0, para: i + 1, offset, cell: vec![] },
        Place::Cell => TextPos { section: 0, para: 1, offset, cell: vec![CellStep { control: 0, cell: 1, para: i }] },
    }
}

/// 줄 하나를 문단으로. 표지와 번호는 여덟 칸이고, 빈 틀에는 안내문이 글로 든다(열면 빠진다).
fn built(t: &[char], base: &Paragraph, slot: &Control, note: &Control, id: &mut u32) -> Paragraph {
    let mut p = Paragraph { para_shape_id: base.para_shape_id, style_id: base.style_id, ..Paragraph::default() };
    let mut raw = 0;
    let push = |p: &mut Paragraph, c: char, raw: &mut u32| {
        p.text.push(c);
        p.char_offsets.push(*raw);
        *raw += 1;
    };
    for (i, &c) in t.iter().enumerate() {
        let here = p.text.chars().count();
        match c {
            '[' => {
                *id += 1;
                let mut slot = slot.clone();
                if let Control::Field(f) = &mut slot {
                    f.field_id = *id;
                }
                p.field_ranges.push(FieldRange { start_char_idx: here, end_char_idx: here, control_idx: p.controls.len(), end_field_id: 0, inner_slot_count: 0 });
                p.controls.push(slot);
                raw += 8;
                if t[i + 1] == ']' {
                    GUIDE.chars().for_each(|c| push(&mut p, c, &mut raw));
                }
            }
            ']' => {
                let r = p.field_ranges.last_mut().expect("틀");
                (r.end_char_idx, r.inner_slot_count) = (here, p.controls.len() - 1 - r.control_idx);
                raw += 8;
            }
            NOTE => {
                p.controls.push(note.clone());
                raw += 8;
            }
            c => push(&mut p, c, &mut raw),
        }
    }
    p.char_count = raw + 1;
    p.ctrl_data_records = vec![None; p.controls.len()];
    p.char_shapes = vec![CharShapeRef { start_pos: 0, char_shape_id: base.char_shapes[0].char_shape_id }];
    p
}

/// 줄마다 문단 하나인 문서. 다시 열어 잰 줄을 받은 줄로 적는다(한/글이 쓴 문서에는 줄이 있다).
fn doc(lines: &[Line], place: Place, hwpx: bool) -> Vec<u8> {
    doc_with(lines, place, hwpx, &[])
}

/// [`doc`]와 같되, 번호를 단 각주나 미주의 둘째 문단부터가 `inside`다.
fn doc_with(lines: &[Line], place: Place, hwpx: bool, inside: &[Line]) -> Vec<u8> {
    let mut e = open(&edit_fixture(EditFixture::Table));
    let core = e.core_mut_for_test();
    if place == Place::End { core.insert_endnote_native(0, 2, 0) } else { core.insert_footnote_native(0, 2, 0) }.expect("각주·미주");
    core.insert_click_here_field_at(0, 2, 1, GUIDE, "", "틀", true).expect("누름틀");
    let (mut base, mut id) = (para(core, Place::Body, 2).clone(), 0);
    let take = |p: &mut Paragraph, f: fn(&Control) -> bool| p.controls.iter().find(|c| f(c)).cloned().expect("본보기");
    let mut note = take(&mut base, |c| matches!(c, Control::Footnote(_) | Control::Endnote(_)));
    let slot = take(&mut base, |c| matches!(c, Control::Field(_)));
    let within: Vec<Paragraph> = inside.iter().map(|t| built(t, &base, &slot, &note, &mut id)).collect();
    let paras = match &mut note {
        Control::Footnote(n) => &mut n.paragraphs,
        Control::Endnote(n) => &mut n.paragraphs,
        _ => panic!("본보기"),
    };
    paras.truncate(1);
    paras.extend(within);
    let made: Vec<Paragraph> = lines.iter().map(|t| built(t, &base, &slot, &note, &mut id)).collect();
    let end = built(&['끝'], &base, &slot, &note, &mut id);
    let body = &mut core.document_mut().sections[0].paragraphs;
    match place {
        Place::Body | Place::End => {
            body.truncate(1);
            body.extend(made);
        }
        Place::Cell => {
            body.truncate(3);
            body[2] = end;
            let Control::Table(t) = &mut body[1].controls[0] else { panic!("표") };
            // 글이 다 들어가는 높이. 모자라면 rhwp가 고칠 때마다 표를 다시 잰다.
            let (row, tall) = (t.cells[1].row, 24_000);
            let old = t.cells[1].height;
            t.cells.iter_mut().filter(|c| c.row == row).for_each(|c| c.height = tall);
            t.common.height += tall - old;
            let height = t.common.height.to_le_bytes();
            t.raw_ctrl_data[16..20].copy_from_slice(&height);
            t.cells[1].paragraphs = made;
        }
    }
    let mut laid = open(&export(core, hwpx));
    let first = if place == Place::Cell { 0 } else { 1 };
    for i in first..first + lines.len() {
        let segs = para(laid.core_mut_for_test(), place, i).line_segs.clone();
        para(core, place, i).line_segs = segs;
    }
    let out = export(core, hwpx);
    // rhwp가 다시 써도 같은 hwp여야 문단을 나눌 수 있다. hwpx는 한 번으로 그렇다.
    if hwpx { out } else { export(open(&out).core_mut_for_test(), hwpx) }
}

fn export(core: &mut DocumentCore, hwpx: bool) -> Vec<u8> {
    fn as_stored(p: &mut Paragraph) {
        p.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
        for c in &mut p.controls {
            if let Control::Table(t) = c {
                t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).for_each(as_stored);
            }
        }
    }
    for s in &mut core.document_mut().sections {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(as_stored);
    }
    core.document_mut().extra_streams.retain(|(n, _)| n != "/RhwpLineSegTags");
    if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() }.expect("내보내기")
}

fn open(o: &[u8]) -> DocEngine {
    DocEngine::open(o).expect("열기")
}

/// 제품과 같은 길의 저장.
fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|e| format!("내보내기 {}", e.detail))?;
    let out = snap.merged().map_err(|r| format!("병합 {r}"))?;
    check_once(&snap, &out).map_err(|r| format!("검증 {r}")).map(|()| out)
}

// ---- 파일에서 읽은 줄 ----

/// 각주와 미주 안의 문단을 뺀 모든 문단의 줄. 안내문은 뺀다.
fn read(o: &[u8]) -> Vec<Line> {
    read_with(o, false)
}

/// [`read`]와 같되, `ends`면 미주 안의 문단도 든다(미주를 단 줄의 다음 줄부터).
fn read_with(o: &[u8], ends: bool) -> Vec<Line> {
    let all = if o.starts_with(b"PK") { read_hwpx(o, ends) } else { read_hwp(o, ends) };
    all.into_iter().map(|t| t.replace(&format!("[{GUIDE}]"), "[]").chars().collect()).collect()
}

/// `lines`가 시작하는 문단의 차례. 만든 문서에 그 줄들이 있는지도 본다.
fn place_of(lines: &[Line], o: &[u8]) -> usize {
    let all = read(o);
    let shown = |all: &[Line]| all.iter().map(|t| show(t)).collect::<Vec<_>>();
    all.windows(lines.len()).position(|w| w == lines).unwrap_or_else(|| panic!("받은 파일의 줄 {:?}: {:?}", shown(lines), shown(&all)))
}

fn read_hwp(o: &[u8], ends: bool) -> Vec<String> {
    let streams = cfb_streams(o).expect("CFB");
    let sec = plain(&streams, "/BodyText/Section0", compressed(&streams).expect("압축")).expect("구역");
    let (mut out, mut note): (Vec<String>, Option<u16>) = (Vec::new(), None);
    for r in parse_recs(&sec).expect("레코드") {
        let body = &sec[r.body..r.end];
        note = note.filter(|&level| r.level > level);
        if note.is_some() {
            continue;
        }
        match r.tag {
            TAG_PARA_HEADER => out.push(String::new()),
            TAG_PARA_TEXT => {
                let units: Vec<u16> = body.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                let (mut i, line) = (0, out.last_mut().expect("문단"));
                while i < units.len() {
                    match units[i] {
                        3 => line.push('['),
                        4 => line.push(']'),
                        17 => line.push(NOTE),
                        c if c >= 32 => line.push(char::from_u32(u32::from(c)).expect("글자")),
                        _ => {}
                    }
                    i += if matches!(units[i], 0 | 10 | 13 | 24..) { 1 } else { 8 };
                }
            }
            _ if body.starts_with(b"  nf") || (!ends && body.starts_with(b"  ne")) => note = Some(r.level),
            _ => {}
        }
    }
    out
}

fn read_hwpx(o: &[u8], ends: bool) -> Vec<String> {
    let mut xml = String::new();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(o)).expect("zip");
    z.by_name("Contents/section0.xml").expect("구역").read_to_string(&mut xml).expect("구역");
    let (mut out, mut open, mut in_note): (Vec<String>, Vec<usize>, bool) = (Vec::new(), Vec::new(), false);
    for tag in xml.split('<') {
        if tag.starts_with("/hp:footNote") || tag.starts_with("/hp:endNote") {
            in_note = false;
            continue;
        }
        if in_note {
            continue;
        }
        let mut push = |s: &str| out[*open.last().expect("문단")].push_str(s);
        match tag {
            _ if tag.starts_with("hp:footNote ") || tag.starts_with("hp:endNote ") => {
                push("¹");
                in_note = !(ends && tag.starts_with("hp:endNote "));
            }
            _ if tag.starts_with("hp:fieldBegin") => push("["),
            _ if tag.starts_with("hp:fieldEnd") => push("]"),
            _ if tag.starts_with("hp:t>") => push(&tag["hp:t>".len()..]),
            _ if tag.starts_with("hp:p ") => {
                open.push(out.len());
                out.push(String::new());
                if tag.ends_with("/>") {
                    open.pop();
                }
            }
            _ if tag.starts_with("/hp:p>") => drop(open.pop()),
            _ => {}
        }
    }
    out
}

// ---- 하는 일 ----

/// 줄 하나에 하는 일.
struct Hand<'a> {
    e: &'a mut DocEngine,
    place: Place,
    line: usize,
    now: u64,
}

impl Hand<'_> {
    fn at(&self, offset: usize) -> TextPos {
        at(self.place, self.line, offset)
    }

    /// 화면이 보내는 넣기: 번호 뒤에 선 커서면 그렇게 말한다.
    fn put(&self, offset: usize, after: Option<u32>, text: &str) -> EditCmd {
        match after {
            Some(control) => EditCmd::InsertTextAfter { at: self.at(offset), control, text: text.into() },
            None => EditCmd::InsertText { at: self.at(offset), text: text.into() },
        }
    }

    fn cut(&self, i: usize) -> EditCmd {
        EditCmd::DeleteRange { from: self.at(i), to: self.at(i + 1) }
    }

    fn apply(&mut self, cmds: &[EditCmd]) -> Result<EditResult, String> {
        self.now += 5_000;
        self.e.apply(cmds, self.now).map_err(|e| format!("{:?} {}", e.code, e.detail))
    }

    /// 답의 커서에서 이어 친다.
    fn on(&mut self, c: &Caret, text: &str) -> Result<EditResult, String> {
        self.apply(&[self.put(c.pos.offset as usize, c.after, text)])
    }

    fn typed(&mut self, offset: usize, after: Option<u32>) -> Result<(), String> {
        let r = self.apply(&[self.put(offset, after, "X")])?;
        self.on(&r.caret, "Y").map(drop)
    }

    fn composed(&mut self, offset: usize, after: Option<u32>) -> Result<(), String> {
        let p = self.at(offset);
        for t in ["ㅎ", "하"] {
            self.e.compose_at(&p, after, t).map_err(|e| format!("조합 {:?} {}", e.code, e.detail))?;
        }
        let r = self.apply(&[self.put(offset, after, "하")])?;
        self.on(&r.caret, "Y").map(drop)
    }
}

/// 줄에서 할 수 있는 한 가지 일: (이름, 바라는 줄, 하기). 하기의 오류는 거절된 까닭이다.
type Case = (String, Line, Box<dyn Fn(&mut Hand) -> Result<(), String>>);

/// 커서가 설 수 있는 자리: (글 자리, 번호 뒤면 그 각주).
fn carets(t: &[char]) -> Vec<(usize, Option<u32>)> {
    let len = t.iter().filter(|c| is_text(**c)).count();
    (0..=len).flat_map(|o| std::iter::once((o, None)).chain(notes(t, o).into_iter().map(move |n| (o, Some(n.0))))).collect()
}

/// 형식과 자리.
fn kinds() -> [(bool, Place); 6] {
    [(false, Place::Body), (false, Place::Cell), (true, Place::Cell), (true, Place::Body), (false, Place::End), (true, Place::End)]
}

/// 형식과 자리(`share`번째)마다 문서를 반씩, 각주와 같은 길을 가는 미주는 넷에 하나씩 나누어 본다. `BITGEUL_SLOT_ALL`이 있으면 모두 본다.
fn is_mine(share: usize, i: usize) -> bool {
    let of = if kinds()[share].1 == Place::End { 4 } else { 2 };
    std::env::var_os("BITGEUL_SLOT_ALL").is_some() || i % of == share % of
}

/// 형식과 자리마다, 줄마다 `cases`가 주는 일을 모두 한다. 저장한 줄이 바라는 줄인지, 되돌린 저장본이 받은 파일인지, 다시 한 것이 처음 한 것과
/// 같은지 본다. 거절된 것은 `may`가 받아들일 때만 그대로인 것으로 본다.
fn run(cases: impl Fn(&Line) -> Vec<Case>, may: impl Fn(Place, &Line, &str) -> bool) {
    let (mut all, mut shut, mut bad) = (0, 0, Vec::new());
    for (share, (hwpx, place)) in kinds().into_iter().enumerate() {
        for lines in all_lines().chunks(12).enumerate().filter(|(i, _)| is_mine(share, *i)).map(|x| x.1) {
            let o = doc(lines, place, hwpx);
            let first = place_of(lines, &o);
            let told = bad.len();
            let mut e = open(&o);
            let todo: Vec<Vec<Case>> = lines.iter().map(&cases).collect();
            for round in 0..todo.iter().map(Vec::len).max().unwrap_or(0) {
                let what = |i: usize| format!("{} {place:?} {} {}", if hwpx { "hwpx" } else { "hwp" }, show(&lines[i]), todo[i].get(round).map_or("", |c| &c.0));
                let mut want = lines.to_vec();
                for (i, mine) in todo.iter().enumerate() {
                    let Some((name, line, act)) = mine.get(round) else { continue };
                    all += 1;
                    match act(&mut Hand { e: &mut e, place, line: i, now: (i as u64 + 1) * 100_000 }) {
                        Ok(()) => want[i] = line.clone(),
                        Err(why) if may(place, &lines[i], name) => {
                            shut += 1;
                            drop(why);
                        }
                        Err(why) => bad.push(format!("{}: 거절 {why}", what(i))),
                    }
                }
                let Ok(saved) = save(&mut e) else {
                    // 어느 줄 때문인지 하나씩 다시 본다.
                    for (i, mine) in todo.iter().enumerate().filter(|(_, mine)| mine.len() > round) {
                        e = open(&o);
                        let done = (mine[round].2)(&mut Hand { e: &mut e, place, line: i, now: 100_000 });
                        if let (Ok(()), Err(why)) = (done, save(&mut e)) {
                            bad.push(format!("{}: 저장 거절 {why}", what(i)));
                        }
                    }
                    e = open(&o);
                    continue;
                };
                let got = read(&saved);
                for (i, w) in want.iter().enumerate().filter(|(i, w)| got.get(first + i) != Some(w)) {
                    bad.push(format!("{}: {} (바란 것 {})", what(i), got.get(first + i).map_or("없음".into(), |t| show(t)), show(w)));
                }
                let undone = (0..).take_while(|_| e.undo(9_000_000).expect("되돌리기").is_some()).count();
                let back = save(&mut e);
                if back.as_ref() != Ok(&o) {
                    let back = back.map(|b| read(&b)).unwrap_or_default();
                    let i = lines.iter().enumerate().find(|(i, w)| back.get(first + i) != Some(w)).map_or(0, |x| x.0);
                    bad.push(format!("{}: 되돌린 저장본이 받은 파일과 다르다", what(i)));
                    e = open(&o);
                    continue;
                }
                (0..undone).for_each(|_| drop(e.redo(9_000_000).expect("다시 하기")));
                let again = save(&mut e);
                if again.as_ref() != Ok(&saved) {
                    let again = again.map(|b| read(&b));
                    for (i, w) in want.iter().enumerate().filter(|(i, w)| again.as_ref().ok().and_then(|t| t.get(first + i)) != Some(w)) {
                        bad.push(format!("{}: 다시 하면 {:?} (처음 {})", what(i), again.as_ref().map(|t| t.get(first + i).map(|t| show(t))), show(w)));
                    }
                    bad.push(format!("{}: 다시 한 저장본이 처음 한 것과 다르다", what(0)));
                }
                while e.undo(9_000_000).expect("되돌리기").is_some() {}
            }
            bad[told..].iter().for_each(|b| println!("{b}"));
        }
    }
    println!("{all}가지, 거절 {shut}");
    assert!(shut < all * 3 / 4, "{all}가지 가운데 {shut}가지가 거절됨");
    assert!(bad.is_empty(), "{all}가지 가운데 {}가지:\n{}", bad.len(), bad.join("\n"));
}

/// 커서가 선 자리에 친다. 이어 친 글자는 앞 글자에 붙는다. 치기 전에 화면에 알리는 것(틀 안인가)도 놓이는 자리와 같다.
#[test]
fn typing_lands_on_the_side_of_the_caret() {
    run(
        |t| {
            carets(t)
                .into_iter()
                .map(|(o, after)| -> Case {
                    let spot = landing(t, o, after);
                    let home = t[..spot].iter().rfind(|c| matches!(c, '[' | ']')) == Some(&'[');
                    let act = move |h: &mut Hand| {
                        let told = h.e.caret_at(&h.at(o), after).map_err(|e| e.detail)?;
                        assert_eq!(told.map(|c| c.slot), Some(home), "틀 안이라고 알리는가");
                        h.typed(o, after)
                    };
                    (format!("{o} {after:?} 치기"), with(t, spot, "XY"), Box::new(act))
                })
                .collect()
        },
        |_, _, _| false,
    );
}

/// 조합하고 확정한다. 그 뒤에 이어 친 글자도 붙는다.
#[test]
fn composing_lands_on_the_side_of_the_caret() {
    run(
        |t| {
            carets(t)
                .into_iter()
                .map(|(o, after)| -> Case {
                    let want = with(t, landing(t, o, after), "하Y");
                    (format!("{o} {after:?} 조합"), want, Box::new(move |h| h.composed(o, after)))
                })
                .collect()
        },
        |_, _, _| false,
    );
}

/// `i`번째 글자를 지운 줄과 그 글자가 있던 자리.
fn without(t: &[char], i: usize) -> (Line, usize) {
    let m = (0..t.len()).filter(|&m| is_text(t[m])).nth(i).expect("글자");
    ([&t[..m], &t[m + 1..]].concat(), m)
}

fn text_len(t: &[char]) -> usize {
    t.iter().filter(|c| is_text(**c)).count()
}

/// 고른 글자를 덮어쓰면 새 글이 그 글자가 있던 자리에 놓인다: 한 요청으로, 지우고 나서 이어 치기로, 조합으로. 번호 앞에서 고르기 시작했으면 번호
/// 앞에 놓인다.
#[test]
fn overwriting_lands_where_the_old_text_was() {
    run(
        |t| {
            let mut out: Vec<Case> = Vec::new();
            for i in 0..text_len(t) {
                let (rest, m) = without(t, i);
                let last = notes(t, i).last().map(|n| n.0);
                for after in [None, last] {
                    let want = with(&rest, if after == last { m } else { landing(&rest, i, None) }, "XY");
                    let act = move |h: &mut Hand| {
                        let r = h.apply(&[h.cut(i), h.put(i, after, "X")])?;
                        h.on(&r.caret, "Y").map(drop)
                    };
                    out.push((format!("{i} {after:?} 한 번에"), want, Box::new(act)));
                }
                // 화면은 고르기 시작한 쪽을 빈 넣기로 말한다. 커서와 새 글의 자리는 어느 쪽이든 같다.
                for side in std::iter::once(None).chain(notes(t, i).into_iter().map(|n| Some(n.0))) {
                    let clear = move |h: &mut Hand| h.apply(&[h.cut(i), h.put(i, side, "")]);
                    let act = move |h: &mut Hand| {
                        let r = clear(h)?;
                        h.typed(r.caret.pos.offset as usize, r.caret.after)
                    };
                    out.push((format!("{i} {side:?} 지우고 치기"), with(&rest, m, "XY"), Box::new(act)));
                    let act = move |h: &mut Hand| {
                        let r = clear(h)?;
                        h.composed(r.caret.pos.offset as usize, r.caret.after)
                    };
                    out.push((format!("{i} {side:?} 지우고 조합"), with(&rest, m, "하Y"), Box::new(act)));
                }
            }
            out
        },
        |_, _, _| false,
    );
}

/// 글자를 지운 뒤 화살표로 번호를 넘어가 치면 넘어간 쪽에 놓인다. 지운 자리를 기억하고 있어도 그렇다.
#[test]
fn crossing_a_number_after_a_cut_lands_on_the_other_side() {
    run(
        |t| {
            let mut out: Vec<Case> = Vec::new();
            for i in 0..text_len(t) {
                let (rest, m) = without(t, i);
                let here = notes(&rest, i);
                // 지운 커서는 그 글자 앞에 있던 번호의 뒤다. 거기서 왼쪽, 오른쪽으로 번호를 하나씩 넘는다.
                let before = here.iter().filter(|n| n.1 < m).count();
                for to in (0..=here.len()).filter(|&to| to != before) {
                    let after = to.checked_sub(1).map(|n| here[n].0);
                    let (motion, steps) = if to > before { (Motion::Right, to - before) } else { (Motion::Left, before - to) };
                    for by_hand in [true, false] {
                        let want = with(&rest, landing(&rest, i, after), if by_hand { "XY" } else { "하Y" });
                        let act = move |h: &mut Hand| {
                            let mut c = h.apply(&[h.cut(i), h.put(i, None, "")])?.caret;
                            for _ in 0..steps {
                                let r = h.e.move_from(&c.pos, c.after, motion, None).map_err(|e| format!("화살표 {:?}", e.code))?;
                                assert_eq!(r.pos, h.at(i), "번호를 넘는 화살표");
                                c.after = r.after;
                            }
                            assert_eq!(c.after, after, "넘어간 쪽");
                            if by_hand { h.typed(i, c.after) } else { h.composed(i, c.after) }
                        };
                        out.push((format!("{i} 지우고 {motion:?} {steps} {}", if by_hand { "치기" } else { "조합" }), want, Box::new(act)));
                    }
                }
            }
            out
        },
        |_, _, _| false,
    );
}

/// 여러 줄을 붙일 때(Enter는 빈 두 줄이다) 화면이 보내는 명령들(`textToCmds`). 번호 뒤에서는 첫 명령만 번호 뒤에 한다(`behindNote`): 나누기면 번호가
/// 다음 줄로 따라가지 않게 빈칸을 넣고 그 뒤에서 나눈 뒤 지운다.
fn put_lines(h: &Hand, offset: usize, after: Option<u32>, lines: &[&str]) -> Vec<EditCmd> {
    let below = |p: &TextPos| {
        let mut p = TextPos { offset: 0, ..p.clone() };
        match p.cell.last_mut() {
            Some(step) => step.para += 1,
            None => p.para += 1,
        }
        p
    };
    let mut cur = h.at(offset);
    let mut out = Vec::new();
    for (k, text) in lines.iter().enumerate() {
        if !text.is_empty() {
            out.push(EditCmd::InsertText { at: cur.clone(), text: text.to_string() });
            cur.offset += text.chars().count() as u32;
        }
        if k + 1 < lines.len() {
            out.push(EditCmd::SplitParagraph { at: cur.clone() });
            cur = below(&cur);
        }
    }
    let Some(control) = after else { return out };
    let first = match out.remove(0) {
        EditCmd::InsertText { at, text } => vec![EditCmd::InsertTextAfter { at, control, text }],
        EditCmd::SplitParagraph { at } => {
            let end = TextPos { offset: at.offset + 1, ..at.clone() };
            vec![
                EditCmd::InsertTextAfter { at: at.clone(), control, text: " ".into() },
                EditCmd::SplitParagraph { at: end.clone() },
                EditCmd::DeleteRange { from: at.clone(), to: end },
                EditCmd::InsertText { at: below(&at), text: String::new() },
            ]
        }
        c => panic!("첫 명령 {c:?}"),
    };
    first.into_iter().chain(out).collect()
}

/// 번호 뒤에서 Enter를 치거나 여러 줄을 붙이면 번호가 없는 줄에서 한 것과 같다. 고른 글 위에서 한 것도, 번호가 값 가운데에 있는 것도 그렇다.
#[test]
fn new_lines_behind_a_number_are_the_same_as_without_it() {
    let line = |t: &str| t.chars().collect::<Line>();
    // 번호 앞의 것과, 번호 없는 줄에서 그 자리에 둘 것. 값의 끝은 번호가 없으면 커서가 닿으므로 여느 글로 바꾼다.
    let fronts = [("", ""), ("가", "가"), ("[김]", "가")];
    let rests = ["", "[]", "[이]", "[이박]", "나", "[]다", "[이]다", "[이박]다", "[][박]", "[이][박]", "나[박]"];
    let mut cases: Vec<(&str, &str, &str, bool)> = fronts.iter().flat_map(|f| rests.map(|rest| (f.0, f.1, rest, false))).collect();
    cases.extend(["이]", "이]다"].map(|rest| ("[김", "[김", rest, false)));
    let picked: Vec<_> = cases.iter().filter(|c| c.2.chars().any(is_text)).map(|c| (c.0, c.1, c.2, true)).collect();
    cases.extend(picked);
    let (mut all, mut shut, mut bad) = (0, 0, Vec::new());
    for (share, (hwpx, place)) in kinds().into_iter().enumerate() {
        for cases in cases.chunks(12).enumerate().filter(|(i, _)| is_mine(share, *i)).map(|x| x.1) {
            let marked: Vec<Line> = cases.iter().map(|(front, _, rest, _)| line(&format!("{front}{NOTE}{rest}"))).collect();
            let bare: Vec<Line> = cases.iter().map(|(_, front, rest, _)| line(&format!("{front}{rest}"))).collect();
            let (o, plain) = (doc(&marked, place, hwpx), doc(&bare, place, hwpx));
            let first = place_of(&marked, &o);
            assert_eq!(first, place_of(&bare, &plain), "줄이 시작하는 문단");
            for (i, &(front, bare, rest, cut)) in cases.iter().enumerate() {
                for lines in [&["", ""][..], &["X", "Y"], &["", "Y"], &["X", ""], &["X", "", "Y"]] {
                    all += 1;
                    let k = front.matches('[').count() as u32;
                    let what = format!("{} {place:?} {front}{NOTE}|{rest} {lines:?}{}", if hwpx { "hwpx" } else { "hwp" }, if cut { " 고른 글" } else { "" });
                    // 한 뒤의 줄들. 첫 줄은 번호 뒤부터다.
                    let run = |o: &[u8], front: &str, after: Option<u32>| {
                        let mut e = open(o);
                        let h = Hand { e: &mut e, place, line: i, now: 0 };
                        let offset = text_len(&line(front));
                        let mut cmds: Vec<EditCmd> = cut.then(|| h.cut(offset)).into_iter().collect();
                        cmds.extend(put_lines(&h, offset, after, lines));
                        if let Err(e) = e.apply(&cmds, 0) {
                            return Ok(Err(format!("{:?} {}", e.code, e.detail)));
                        }
                        let saved = save(&mut e).map_err(|why| format!("저장 거절 {why}"))?;
                        let shown = |b: &[u8]| {
                            let got = read(b);
                            let grown = got.len() - read(o).len();
                            let mut got: Vec<String> = got[first + i..=first + i + grown].iter().map(|t| show(t)).collect();
                            // rhwp의 hwpx 저장기는 값의 끝에 있는 번호를 틀 뒤에 적는다.
                            if hwpx && k == 1 && !front.contains(']') {
                                got[0] = got[0].replace("]¹", "¹]");
                            }
                            got[0] = got[0].strip_prefix(front).unwrap_or(&got[0]).to_string();
                            got
                        };
                        while e.undo(9_000_000).expect("되돌리기").is_some() {}
                        if save(&mut e).as_deref() != Ok(o) {
                            return Err("되돌린 저장본이 받은 파일과 다르다".to_string());
                        }
                        while e.redo(9_000_000).expect("다시 하기").is_some() {}
                        let again = save(&mut e).map_err(|why| format!("다시 한 뒤 저장 거절 {why}"))?;
                        if again != saved {
                            return Err(format!("다시 하면 {:?} (처음 {:?})", shown(&again), shown(&saved)));
                        }
                        Ok(Ok(shown(&saved)))
                    };
                    let mine: Result<_, String> = run(&o, &format!("{front}{NOTE}"), Some(k));
                    let want: Result<_, String> = run(&plain, bare, None);
                    match (&mine, &want) {
                        (Ok(Ok(a)), Ok(Ok(b))) if a == b => {}
                        (Ok(Err(_)), Ok(Err(_))) => shut += 1,
                        _ => bad.push(format!("{what}: {mine:?} (번호가 없으면 {want:?})")),
                    }
                }
            }
        }
    }
    println!("{all}가지, 거절 {shut}");
    assert!(bad.is_empty(), "{all}가지 가운데 {}가지:\n{}", bad.len(), bad.join("\n"));
}

/// 여러 문단에 걸쳐 고른 글을 덮어써도 새 글은 지운 첫 글자가 있던 쪽에 놓인다: 틀 밖에서 고르기 시작했으면 틀 밖, 값 안에서 시작했으면 틀 안. 문단
/// 끝에서 시작했으면 지운 첫 글자는 줄바꿈이라 그 앞의 틀 밖이다. 뒤 문단의 틀은 언제나 새 글보다 뒤에 있다. 여러 줄은 틀 밖에서만 나뉜다.
#[test]
fn overwriting_across_paragraphs_lands_where_the_old_text_began() {
    // 이어진 문단들, 첫 문단에서 고르기 시작한 글 자리, 끝 문단에서 멈춘 글 자리, 바라는 줄(`X`가 새 글).
    let cases: [(&[&str], usize, usize, &str); 22] = [
        // 틀 바로 뒤에서 시작한다.
        (&["[김]나", "다라"], 1, 1, "[김]X라"),
        (&["[김]나", "다"], 1, 1, "[김]X"),
        (&["가[김]나", "[이]라"], 2, 0, "가[김]X[이]라"),
        (&["[]나", "다라"], 0, 1, "[]X라"),
        // 틀 바로 앞에서 끝난다.
        (&["가나", "다[이]라"], 1, 1, "가X[이]라"),
        (&["가나", "다[이]라"], 0, 1, "X[이]라"),
        (&["가나", "[이]"], 0, 0, "X[이]"),
        (&["가나", "다[]라"], 1, 1, "가X[]라"),
        // 양쪽이 틀에 닿고, 사이 문단의 틀은 함께 지워진다.
        (&["[김]나", "다[이]라"], 1, 1, "[김]X[이]라"),
        (&["[김]나", "[박]", "다[이]라"], 1, 1, "[김]X[이]라"),
        // 문단의 끝에서 시작한다. 줄바꿈만 고른 것도 있다.
        (&["[김]", "다라"], 1, 1, "[김]X라"),
        (&["[김]", "다라"], 1, 0, "[김]X다라"),
        (&["가", "[이]라"], 1, 0, "가X[이]라"),
        (&["", "[이]라"], 0, 0, "X[이]라"),
        (&["가[]", "다라"], 1, 1, "가[]X라"),
        // 값의 가운데에서 시작하거나 끝난다.
        (&["[김이]나", "다라"], 1, 1, "[김X]라"),
        (&["[김]나", "다라"], 0, 1, "[X]라"),
        (&["가나", "다[이박]라"], 1, 2, "가X[박]라"),
        (&["[김]나", "다[이박]라"], 1, 2, "[김]X[박]라"),
        (&["[김이]나", "다[이박]라"], 1, 2, "[김X][박]라"),
        // 고른 글에 틀이 통째로 든다. 양 끝 문단의 틀은 빈 채로 남는다.
        (&["가나[김]", "다라"], 1, 1, "가X[]라"),
        (&["가나", "[이]다라"], 1, 2, "가X[]라"),
    ];
    let ways = [("한 번에", "XY"), ("지우고 치기", "XY"), ("지우고 조합", "하Y"), ("여러 줄", "X\nYZ"), ("서식까지 여러 줄", "X\nYZ")];
    let clip = {
        let mut e = open(&edit_fixture(EditFixture::Table));
        let mut h = Hand { e: &mut e, place: Place::Body, line: 0, now: 0 };
        let two = put_lines(&h, 0, None, &["X", "Y"]);
        h.apply(&two).expect("복사할 글");
        e.copy_rich(&at(Place::Body, 0, 0), &at(Place::Body, 1, 1)).expect("복사").expect("복사한 것").0.away()
    };
    let (mut all, mut bad) = (0, Vec::new());
    // 번호가 없는 줄들이라 번호의 종류는 가리지 않는다.
    for (share, (hwpx, place)) in kinds().into_iter().enumerate().filter(|k| k.1.1 != Place::End) {
        // 한 문서에 넷씩: 표 칸이면 줄들이 표 높이 안에 다 들어가야 한다.
        for cases in cases.chunks(4) {
            let lines: Vec<Line> = cases.iter().flat_map(|c| c.0).map(|t| t.chars().collect()).collect();
            let o = doc(&lines, place, hwpx);
            let first = place_of(&lines, &o);
            let mut line = 0;
            for (i, &(paras, a, b, want)) in cases.iter().enumerate() {
                for (way, text) in ways.iter().enumerate().filter(|(k, _)| is_mine(share, i + usize::from(matches!(k, 1 | 2)))).map(|x| *x.1) {
                    all += 1;
                    let run = || -> Result<(), String> {
                        let mut e = open(&o);
                        let mut h = Hand { e: &mut e, place, line, now: 0 };
                        let cut = EditCmd::DeleteRange { from: h.at(a), to: at(place, line + paras.len() - 1, b) };
                        let rest = match way {
                            "한 번에" => vec![h.put(a, None, "X")],
                            "여러 줄" => put_lines(&h, a, None, &["X", "Y"]),
                            "서식까지 여러 줄" => vec![EditCmd::PasteRich { at: h.at(a), after: None, clip: 0, rich: Some(clip.clone()) }],
                            _ => vec![h.put(a, None, "")],
                        };
                        let r = h.apply(&[vec![cut], rest].concat())?;
                        match way {
                            "한 번에" => drop(h.on(&r.caret, "Y")?),
                            "여러 줄" | "서식까지 여러 줄" => drop(h.apply(&[EditCmd::InsertText { at: r.caret.pos, text: "Z".into() }])?),
                            "지우고 치기" => h.typed(a, r.caret.after)?,
                            _ => h.composed(a, r.caret.after)?,
                        }
                        let saved = save(h.e).map_err(|why| format!("저장 거절 {why}"))?;
                        let got: Vec<String> = read(&saved)[first + line..].iter().map(|t| show(t)).collect();
                        // 값의 가운데면 여러 줄이 빈칸으로 이어진다. 다음 경우의 줄은 그대로다.
                        let front = &want[..want.find('X').expect("X")];
                        let text = if front.matches('[').count() > front.matches(']').count() { text.replace('\n', " ") } else { text.to_string() };
                        let next = lines.get(line + paras.len()).map(|t| show(t));
                        let want: Vec<String> = want.replace('X', &text).split('\n').map(String::from).chain(next).collect();
                        if !got.starts_with(&want) {
                            return Err(format!("{:?} (바란 것 {want:?})", &got[..want.len().min(got.len())]));
                        }
                        while h.e.undo(9_000_000).expect("되돌리기").is_some() {}
                        if save(h.e).as_deref() != Ok(&o) {
                            return Err("되돌린 저장본이 받은 파일과 다르다".to_string());
                        }
                        while h.e.redo(9_000_000).expect("다시 하기").is_some() {}
                        if save(h.e).as_ref() != Ok(&saved) {
                            return Err("다시 한 저장본이 처음 한 것과 다르다".to_string());
                        }
                        Ok(())
                    };
                    if let Err(why) = run() {
                        bad.push(format!("{} {place:?} {paras:?} {a}~{b} {way}: {why}", if hwpx { "hwpx" } else { "hwp" }));
                    }
                }
                line += paras.len();
            }
        }
    }
    println!("{all}가지");
    assert!(bad.is_empty(), "{all}가지 가운데 {}가지:\n{}", bad.len(), bad.join("\n"));
}

/// 미주 안의 틀. 각주처럼 틀을 따지지 않고 글만 고친다: 글은 친 자리에 있고 틀은 없어지지 않는다. 틀 곁의 번호를 단 본문을 고쳐도 미주 안은
/// 그대로다(번호의 앞뒤는 위의 시험들이 `Place::End`로 본다).
#[test]
fn endnotes_beside_and_around_slots() {
    let line = |t: &str| t.chars().collect::<Line>();
    let inside = ["가[김]나", "다[]라"];
    let beside = [("가¹[]", 1, "가X¹[]"), ("가¹[이박]", 1, "가X¹[이박]"), ("[김]¹나", 1, "[김X]¹나"), ("가¹[]나", 2, "가¹[]나X")];
    for (hwpx, (host, offset, want)) in [false, true].into_iter().flat_map(|h| beside.map(|b| (h, b))) {
        let o = doc_with(&[line(host)], Place::End, hwpx, &inside.map(line));
        let first = read_with(&o, true).iter().position(|t| show(t) == host).expect("받은 파일의 줄");
        let control = host[..host.find(NOTE).expect("번호")].matches('[').count() as u32;
        let note = |i: usize, offset: usize| {
            let cell = vec![CellStep { control, cell: 0, para: i as u32 + 1 }];
            TextPos { cell, ..at(Place::Body, 0, offset) }
        };
        let run = |cmd: EditCmd| -> Vec<String> {
            let what = format!("hwpx={hwpx} {host} {cmd:?}");
            let mut e = open(&o);
            e.apply(&[cmd], 0).unwrap_or_else(|e| panic!("{what}: {:?} {}", e.code, e.detail));
            let saved = save(&mut e).unwrap_or_else(|why| panic!("{what}: {why}"));
            e.undo(9_000_000).expect("되돌리기").expect("되돌릴 것");
            assert!(save(&mut e).as_deref() == Ok(&o), "{what}: 되돌린 저장본");
            // 본문의 줄, 미주의 첫 문단, 미주의 두 줄.
            read_with(&saved, true)[first..first + 4].iter().map(|t| show(t)).collect()
        };
        let put = |at: TextPos| EditCmd::InsertText { at, text: "X".into() };
        let got = run(put(at(Place::Body, 0, offset)));
        assert_eq!((got[0].as_str(), &got[2..]), (want, &inside.map(String::from)[..]), "hwpx={hwpx} {host}");
        for (i, t) in inside.into_iter().enumerate() {
            let bare: Vec<char> = t.chars().filter(|c| is_text(*c)).collect();
            for k in 0..=bare.len() {
                let got = run(put(note(i, k)));
                assert_eq!(got[2 + i].replace(['[', ']'], ""), show(&with(&bare, k, "X")), "hwpx={hwpx} {t} {k}: 친 자리");
                assert_eq!(got[2 + i].matches(['[', ']']).count(), 2, "hwpx={hwpx} {t} {k}: 틀");
                assert_eq!((got[0].as_str(), got[3 - i].as_str()), (host, inside[1 - i]), "hwpx={hwpx} {t} {k}: 다른 줄");
            }
        }
        let empty = run(EditCmd::DeleteRange { from: note(0, 1), to: note(0, 2) });
        assert_eq!((empty[2].as_str(), empty[3].as_str()), ("가[]나", inside[1]), "hwpx={hwpx}: 값을 다 지움");
    }
}

/// Tab으로 간 채울 곳이 번호 바로 뒤에서 시작하면 그 번호를 함께 준다. 화면이 그 뒤에 커서를 두고 친 글은 틀 안에 들고, 값도 틀 안에서 갈린다.
#[test]
fn a_slot_behind_a_number_is_reached_from_behind_it() {
    let texts = ["가¹[]나", "가¹[이박]나", "¹[]", "가¹¹[]", "[김]¹[]나", "[]¹나", "가[]¹나", "가[이]¹", "가¹나[]"];
    let lines = texts.map(|t| t.chars().collect::<Line>());
    for (hwpx, place) in kinds() {
        let o = doc(&lines, place, hwpx);
        let first = place_of(&lines, &o);
        let (mut e, mut stops) = (open(&o), Vec::<SlotAt>::new());
        // 글이 든 곳도 하나씩 모두 간다. 화면처럼 값은 통째로 고른 채 다음을 묻는다.
        while let Some(to) = {
            let now = stops.last();
            e.slot_to(now.map(|x| &x.end), now.filter(|x| x.filled).map(|x| &x.start), false, false).expect("묻기").filter(|x| x.moved)
        } {
            assert!(stops.len() < 20, "hwpx={hwpx} {place:?}: 제자리를 돈다 {:?}", stops.iter().map(|x| (x.index, x.start.para, x.start.offset, x.filled)).collect::<Vec<_>>());
            stops.push(to);
        }
        let all: Vec<(usize, usize)> = texts.iter().enumerate().flat_map(|(i, t)| (0..t.matches('[').count()).map(move |k| (i, k))).collect();
        assert_eq!(stops.len(), all.len(), "hwpx={hwpx} {place:?}");
        for (to, (i, k)) in stops.iter().zip(all) {
            let what = format!("hwpx={hwpx} {place:?} {} {k}", texts[i]);
            let open_at = texts[i].match_indices('[').nth(k).expect("틀").0;
            let behind = texts[i][..open_at].ends_with(NOTE);
            let control = texts[i][..open_at].matches(['[', NOTE]).count().checked_sub(1).map(|c| c as u32);
            assert_eq!(to.after, control.filter(|_| behind), "{what}: 번호");
            let text = "X".to_string();
            let put = match to.after {
                Some(control) => EditCmd::InsertTextAfter { at: to.start.clone(), control, text },
                None => EditCmd::InsertText { at: to.start.clone(), text },
            };
            let cut = to.filled.then(|| EditCmd::DeleteRange { from: to.start.clone(), to: to.end.clone() });
            let mut e = open(&o);
            e.apply(&cut.into_iter().chain([put]).collect::<Vec<_>>(), 0).unwrap_or_else(|e| panic!("{what}: {:?} {}", e.code, e.detail));
            let saved = save(&mut e).unwrap_or_else(|why| panic!("{what}: {why}"));
            let close = open_at + texts[i][open_at..].find(']').expect("틀의 끝");
            assert_eq!(show(&read(&saved)[first + i]), format!("{}[X{}", &texts[i][..open_at], &texts[i][close..]), "{what}");
            while e.undo(9_000_000).expect("되돌리기").is_some() {}
            assert!(save(&mut e).as_deref() == Ok(&o), "{what}: 되돌린 저장본");
        }
    }
}

/// 틀 바로 뒤의 글을 골라 쪽을 나눈 다음 앞 문단 끝으로 돌아와 치면 Enter로 나눈 것과 같이 틀 안에 든다. 되돌리고 다시 한 뒤에도 그렇다.
#[test]
fn a_page_break_over_picked_text_leaves_the_slot_open() {
    for hwpx in [false, true] {
        for (text, offset, want) in [("가[]나", 1, "가[X]"), ("가[이]나", 2, "가[이X]")] {
            let o = doc(&[text.chars().collect()], Place::Body, hwpx);
            let first = read(&o).iter().position(|t| show(t) == text).expect("받은 파일의 줄");
            let (here, end) = (at(Place::Body, 0, offset), at(Place::Body, 0, offset + 1));
            for again in [false, true] {
                let what = format!("hwpx={hwpx} {text} 다시 {again}");
                let mut e = open(&o);
                let clear = [EditCmd::DeleteRange { from: here.clone(), to: end.clone() }, EditCmd::InsertText { at: here.clone(), text: String::new() }];
                let r = e.apply(&[&clear[..], &[EditCmd::PageBreak { at: here.clone(), on: true }]].concat(), 0).unwrap_or_else(|e| panic!("{what}: {:?} {}", e.code, e.detail));
                assert_eq!(r.caret.pos, at(Place::Body, 1, 0), "{what}: 새 쪽의 커서");
                if again {
                    e.undo(1).expect("되돌리기").expect("되돌릴 것");
                    e.redo(2).expect("다시 하기").expect("다시 할 것");
                }
                e.apply(&[EditCmd::InsertText { at: here.clone(), text: "X".into() }], 9_000).unwrap_or_else(|e| panic!("{what}: {:?} {}", e.code, e.detail));
                assert_eq!(show(&read(&save(&mut e).expect("저장"))[first]), want, "{what}");
                while e.undo(9_000_000).expect("되돌리기").is_some() {}
                assert!(save(&mut e).as_deref() == Ok(&o), "{what}: 되돌린 저장본");
            }
        }
    }
}

/// 번호 뒤에 서식까지 붙인 글은 글만 붙인 것과 같은 자리에 놓이고, 이어 친 글은 그 뒤에 붙이는 자리의 모양으로 놓인다.
#[test]
fn rich_text_behind_a_number_lands_like_plain_text() {
    // 굵은 세 줄과, 그 가운데 줄의 두 글자.
    let texts = [&["홍길동", "가운데", "이몽룡"][..], &["가운"]];
    let clips = {
        let mut e = open(&edit_fixture(EditFixture::Table));
        let start = at(Place::Body, 0, 0);
        let mut h = Hand { e: &mut e, place: Place::Body, line: 0, now: 0 };
        let mut cmds = put_lines(&h, 0, None, texts[0]);
        cmds.push(EditCmd::SplitParagraph { at: at(Place::Body, 2, 3) });
        cmds.push(EditCmd::FormatChars { start: start.clone(), end: at(Place::Body, 2, 3), props: CharProps { bold: Some(true), ..CharProps::default() } });
        h.apply(&cmds).expect("복사할 글");
        let ends = [(start, at(Place::Body, 2, 3)), (at(Place::Body, 1, 0), at(Place::Body, 1, 2))];
        ends.map(|(from, to)| e.copy_rich(&from, &to).expect("복사").expect("복사한 것").0.away())
    };
    let lines: Vec<(&str, &str)> =
        vec![("", ""), ("", "[]"), ("가", "[]"), ("가", "[이박]"), ("[김]", ""), ("[김]", "[]다"), ("[김]", "[이]"), ("가", "나"), ("[김", "이]")];
    let marked: Vec<Line> = lines.iter().map(|(front, rest)| format!("{front}{NOTE}{rest}").chars().collect()).collect();
    let (mut all, mut shut, mut bad) = (0, 0, Vec::new());
    for (hwpx, place) in kinds() {
        let o = doc(&marked, place, hwpx);
        let first = place_of(&marked, &o);
        for (i, (front, rest)) in lines.iter().enumerate() {
            for (text, clip) in texts.iter().zip(&clips) {
                all += 1;
                // 붙이고 이어 친 뒤의 (줄들, 굵은 글자들).
                let run = |rich: bool| {
                    let mut e = open(&o);
                    let mut h = Hand { e: &mut e, place, line: i, now: 0 };
                    let (offset, after) = (text_len(&front.chars().collect::<Line>()), Some(front.matches('[').count() as u32));
                    let put = match rich {
                        true => vec![EditCmd::PasteRich { at: h.at(offset), after, clip: 0, rich: Some(clip.clone()) }],
                        false => put_lines(&h, offset, after, text),
                    };
                    let r = h.apply(&put)?;
                    let next = EditCmd::InsertText { at: r.caret.pos, text: "Y".into() };
                    h.apply(&[next])?;
                    let saved = save(h.e)?;
                    let got = read(&saved);
                    let grown = got.len() - read(&o).len();
                    let mut bold = String::new();
                    for k in i..=i + grown {
                        let core = h.e.core_mut_for_test();
                        let p = para(core, place, k + usize::from(place != Place::Cell)).clone();
                        let looks = &core.document().doc_info.char_shapes;
                        bold.extend(p.text.chars().enumerate().filter(|(j, c)| *c != ' ' && looks[p.char_shape_id_at(*j).expect("모양") as usize].bold).map(|x| x.1));
                    }
                    while h.e.undo(9_000_000).expect("되돌리기").is_some() {}
                    if save(h.e).as_deref() != Ok(&o) {
                        return Err("되돌린 저장본이 받은 파일과 다르다".to_string());
                    }
                    Ok::<_, String>((got[first + i..=first + i + grown].iter().map(|t| show(t)).collect::<Vec<_>>(), bold))
                };
                let what = format!("{} {place:?} {front}{NOTE}|{rest} {text:?}", if hwpx { "hwpx" } else { "hwp" });
                match (run(true), run(false)) {
                    (Ok((a, bold)), Ok((b, _))) if a == b && bold == text.concat() => {}
                    (Err(a), Err(b)) if a == b && a.starts_with("PartLocked") => shut += 1,
                    (a, b) => bad.push(format!("{what}: {a:?} (글만 붙이면 {b:?})")),
                }
            }
        }
    }
    println!("{all}가지, 거절 {shut}");
    assert!(bad.is_empty() && shut < all / 2, "{all}가지 가운데 {}가지(거절 {shut}):\n{}", bad.len(), bad.join("\n"));
}
