//! 필드가 섞인 문단을 무작위로 고쳐, 저장과 되돌리기의 약속이 깨지는 곳을 찾는다. 찾은 것은 줄여서 적어 준다.
//!
//! - 고칠 때마다 저장되고, 다시 연 저장본의 표지가 화면과 같다.
//! - 모두 되돌린 저장본은 받은 바이트이고, 모두 다시 한 저장본은 되돌리기 전에 저장한 것과 같다.
//! - 거절한 고침은 문서를 바꾸지 않는다.
//!
//! 오래 걸리는 것은 손으로 돌린다: `FUZZ=<첫 씨앗>:<수> cargo test -p bitgeul-core --all-features --test field_fuzz -- --ignored --nocapture`.
//! `ANCHOR=1`을 함께 주면 책갈피가 든 글에서 링크와 책갈피 명령도 섞는다(같은 씨앗의 고침이 달라진다).
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::open_core;
use bitgeul_core::protocol::{CharProps, EditCmd};
use bitgeul_core::testkit::marked::{build, save, shown, Place, GUIDE, NOW};
use bitgeul_core::testkit::paragraph_of;

/// splitmix64. 둘째는 링크와 책갈피 명령도 섞는가.
struct Dice(u64, bool);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.roll(n) == 0
    }
}

const LETTERS: [char; 14] = ['가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하'];

fn letters(d: &mut Dice, out: &mut String, most: usize) {
    for _ in 0..1 + d.roll(most) {
        out.push(LETTERS[d.roll(LETTERS.len())]);
    }
}

/// 필드와 개체가 섞인 글. `open`은 여기를 감싼 필드의 종류들이다.
fn stretch(d: &mut Dice, open: &mut Vec<char>, out: &mut String) {
    for _ in 0..1 + d.roll(3) {
        match d.roll(8) {
            0..=3 => letters(d, out, 2),
            4 => out.push(['¹', '▦', '¹', '▦', '№', '⚑', '⚑'][d.roll(if d.1 { 7 } else { 5 })]),
            _ => {
                let kind = ['L', 'M', 'S', 'B', 'M', 'D', 'R', 'K', 'L', 'S'][d.roll(10)];
                let slot = |c: &char| matches!(c, 'S' | 'B');
                if open.len() > 2 || open.contains(&kind) || (slot(&kind) && open.iter().any(slot)) {
                    letters(d, out, 2);
                    continue;
                }
                out.push('{');
                out.push(kind);
                if kind == 'B' {
                    letters(d, out, 3);
                } else {
                    open.push(kind);
                    stretch(d, open, out);
                    open.pop();
                    // 글이 없는 필드는 개체를 품은 것만 둔다.
                    if out.ends_with(kind) {
                        letters(d, out, 1);
                    }
                }
                out.push('}');
            }
        }
    }
}

/// 필드의 밖에서만 형광펜 하나를 친다.
fn painted(d: &mut Dice, p: &str) -> String {
    let mut depth = 0;
    let spots: Vec<usize> = p
        .char_indices()
        .filter(|(_, c)| {
            depth += i32::from(*c == '{') - i32::from(*c == '}');
            depth == 0 && LETTERS.contains(c)
        })
        .map(|x| x.0)
        .collect();
    let Some(&at) = spots.get(d.roll(spots.len().max(1))) else { return p.to_string() };
    format!("{}①{}②{}", &p[..at], &p[at..at + 3], &p[at + 3..])
}

#[derive(Clone, Debug)]
struct Round {
    place: Place,
    hwpx: bool,
    paras: Vec<String>,
    /// 받은 문서에 미리 입힌 굵은 글(문단, 글자).
    bold: Vec<[usize; 3]>,
    /// 문서가 바뀌며 글의 길이가 달라지므로 자리는 고칠 때 정한다.
    steps: Vec<Step>,
}

/// 고침 하나: 종류와, 그때의 문단·글 자리로 풀 수들.
#[derive(Clone, Copy, Debug)]
struct Step(usize, [usize; 4]);

fn round(seed: u64, anchors: bool) -> Round {
    let mut d = Dice(seed.wrapping_mul(0x1234_5678_9ABC_DEF1), anchors);
    let hwpx = !d.one_in(3);
    let place = if d.one_in(3) { Place::Cell } else { Place::Body };
    let mut paras: Vec<String> = (0..1 + d.roll(3))
        .map(|_| {
            let mut p = String::new();
            stretch(&mut d, &mut Vec::new(), &mut p);
            if hwpx && d.one_in(5) { painted(&mut d, &p) } else { p }
        })
        .collect();
    if paras.len() > 1 && d.one_in(6) {
        // 여러 문단에 걸친 링크.
        let (a, b) = (LETTERS[d.roll(14)], LETTERS[d.roll(14)]);
        paras[0].push_str(&format!("{{L{a}"));
        paras[1] = format!("{b}}}{}", paras[1]);
    }
    paras.push("딴 문단".into());
    let steps = (0..1 + d.roll(4)).map(|_| Step(d.roll(if anchors { 22 } else { 14 }), std::array::from_fn(|_| d.roll(1 << 20)))).collect();
    let bold = (0..d.roll(3)).map(|_| std::array::from_fn(|_| d.roll(1 << 20))).collect();
    Round { place, hwpx, paras, bold, steps }
}

fn lengths(e: &DocEngine, place: Place) -> Vec<usize> {
    let mut out = Vec::new();
    while let Ok(p) = catch_unwind(AssertUnwindSafe(|| paragraph_of(e.core_for_test(), &place.at(out.len(), 0)).text.chars().count())) {
        out.push(p);
    }
    if place == Place::Cell && out.len() > 1 {
        out.truncate(out.len());
    }
    out
}

impl Step {
    fn cmd(self, e: &mut DocEngine, r: &Round) -> Option<EditCmd> {
        let (len, place) = (lengths(e, r.place), r.place);
        let Step(kind, [a, b, c, k]) = self;
        let p = a % len.len();
        let x = b % (len[p] + 1);
        Some(match kind {
            0..=1 => EditCmd::InsertText { at: place.at(p, x), text: ["새", "새글", "ㄱ"][k % 3].into() },
            2..=5 => {
                let y = (x + 1 + c % 3).min(len[p]);
                if x == y {
                    return None;
                }
                EditCmd::DeleteRange { from: place.at(p, x), to: place.at(p, y) }
            }
            6 => EditCmd::DeleteRange { from: place.at(p, 0), to: place.at(p, len[p]) },
            7..=8 => {
                let q = (p + 1 + k % 2).min(len.len() - 1);
                if p == q {
                    return None;
                }
                EditCmd::DeleteRange { from: place.at(p, x), to: place.at(q, c % (len[q] + 1)) }
            }
            9 => EditCmd::SplitParagraph { at: place.at(p, x) },
            10 if p > 0 => EditCmd::JoinWithPrevious { at: place.at(p, 0) },
            12..=13 => {
                let all = e.memos().expect("목록").memos;
                let m = all.get(a % all.len().max(1))?;
                let (at, number) = (m.start.clone()?, m.number);
                if kind == 12 { EditCmd::SetMemo { at, number, text: format!("고친 글\n{k}") } } else { EditCmd::DropMemo { at, number } }
            }
            14..=16 => EditCmd::SetLink {
                start: place.at(p, x),
                end: place.at(p, (x + c % 4).min(len[p])),
                address: Some(["https://example.com/새", "mailto:a@example.com", "https://example.com/a?b=1;c#d"][k % 3].into()),
            },
            17..=18 => EditCmd::SetLink { start: place.at(p, x), end: place.at(p, (x + c % 4).min(len[p])), address: None },
            19..=20 => EditCmd::AddBookmark { at: place.at(p, x), name: format!("새 자리 {k}") },
            21 => {
                let all = e.bookmarks().expect("목록").bookmarks;
                let b = all.get(a % all.len().max(1))?;
                EditCmd::DropBookmark { at: b.at.clone()?, name: b.name.clone() }
            }
            _ if k % 2 == 0 => EditCmd::MakeNote { at: place.at(p, x), after: None },
            _ => {
                let y = (x + 1 + c % 3).min(len[p]);
                if x == y {
                    return None;
                }
                EditCmd::AddMemo { start: place.at(p, x), end: place.at(p, y), text: "확인".into(), author: String::new(), time: None }
            }
        })
    }
}

fn bare(v: Vec<String>) -> Vec<String> {
    v.into_iter().map(|p| ends_first(p.replace(GUIDE, "").replace("{S①②", "{S}①②"))).collect()
}

/// 형광펜 표지와 필드의 끝이 맞붙은 곳에서 끝을 앞에 적는다. rhwp의 hwpx 저장기는 그 차례로만 적고, 칠한 글은 어느 쪽이든 같다.
fn ends_first(mut p: String) -> String {
    loop {
        let next = p.replace("①}", "}①").replace("②}", "}②");
        if next == p {
            return p;
        }
        p = next;
    }
}

/// 문단의 표지와 글을 통째로 적은 것(거절한 고침이 문서를 바꾸지 않았는지 본다).
fn whole(e: &DocEngine, r: &Round) -> Vec<String> {
    shown(e.core_for_test(), r.place, lengths(e, r.place).len())
}

/// 몇 글자를 굵게 해서 저장한 파일.
fn dressed(bytes: Vec<u8>, r: &Round) -> Option<Vec<u8>> {
    let mut e = DocEngine::open(&bytes).expect("열기");
    for &[p, a, n] in &r.bold {
        let len = lengths(&e, r.place);
        let p = p % len.len();
        let a = a % (len[p] + 1);
        let b = (a + 1 + n % 3).min(len[p]);
        let props = CharProps { bold: Some(true), ..CharProps::default() };
        if a < b {
            e.apply(&[EditCmd::FormatChars { start: r.place.at(p, a), end: r.place.at(p, b), props }], NOW).ok()?;
        }
    }
    if r.bold.is_empty() { Some(bytes) } else { save(&mut e).ok() }
}

/// 어긋난 것의 종류와 적을 말.
type Fault = (&'static str, String);

fn play(r: &Round) -> Vec<Fault> {
    let paras: Vec<&str> = r.paras.iter().map(String::as_str).collect();
    let Ok(bytes) = catch_unwind(|| build(r.place, r.hwpx, &paras)) else { return vec![] };
    let Some(bytes) = dressed(bytes, r) else { return vec![] };
    let mut e = DocEngine::open(&bytes).expect("열기");
    // 처음부터 저장되지 않거나 표지가 어긋나게 열린 문서는 보지 않는다.
    if !save(&mut e).is_ok_and(|x| x == bytes) || whole(&e, r).iter().any(|p| p.contains('!')) {
        return vec![];
    }
    let mut bad: Vec<Fault> = Vec::new();
    let mut log = String::new();
    let mut last = None;
    for (i, s) in r.steps.iter().enumerate() {
        let Some(cmd) = s.cmd(&mut e, r) else { continue };
        let was = whole(&e, r);
        let name = brief(&cmd);
        if let Err(x) = e.apply(&[cmd], NOW + 10_000 * i as u64) {
            log += &format!(" {name}=거절({:?})", x.code);
            if whole(&e, r) != was {
                bad.push(("거절이 바꿈", format!("{log}: {was:?} -> {:?}", whole(&e, r))));
            }
            continue;
        }
        log += &format!(" {name}");
        let now = whole(&e, r);
        if now.iter().any(|p| p.contains('!')) {
            bad.push(("화면 표지", format!("{log}: {now:?}")));
        }
        match save(&mut e) {
            Err(x) => {
                bad.push(("저장막힘", format!("{log}: {now:?} {}", x.chars().take(160).collect::<String>())));
                last = None;
            }
            Ok(x) => {
                let again = bare(shown(&open_core(&x).expect("다시 열기"), r.place, now.len()));
                if again != bare(now.clone()) {
                    bad.push(("저장본 다름", format!("{log}: {now:?} -> {again:?}")));
                }
                last = Some(x);
            }
        }
    }
    let mut undone = 0;
    loop {
        match e.undo(NOW) {
            Ok(Some(_)) => undone += 1,
            Ok(None) => break,
            Err(x) => {
                bad.push(("되돌리기 실패", format!("{log}: {x:?}")));
                return bad;
            }
        }
    }
    match save(&mut e) {
        Ok(x) if x == bytes => {}
        Ok(_) => bad.push(("되돌린 바이트", format!("{log}: {:?}", whole(&e, r)))),
        Err(x) => bad.push(("되돌린 저장막힘", format!("{log}: {:?} {x}", whole(&e, r)))),
    }
    for _ in 0..undone {
        if !matches!(e.redo(NOW), Ok(Some(_))) {
            bad.push(("다시하기 실패", log.clone()));
            return bad;
        }
    }
    if let Some(last) = last.filter(|_| undone > 0) {
        match save(&mut e) {
            Ok(x) if x == last => {}
            Ok(_) => bad.push(("다시하기 바이트", format!("{log}: {:?}", whole(&e, r)))),
            Err(x) => bad.push(("다시하기 저장막힘", format!("{log}: {x}"))),
        }
    }
    bad
}

fn brief(c: &EditCmd) -> String {
    let at = |p: &bitgeul_core::protocol::TextPos| format!("{}:{}", p.cell.last().map_or(p.para, |s| s.para), p.offset);
    match c {
        EditCmd::InsertText { at: p, text } => format!("넣기({} {text})", at(p)),
        EditCmd::DeleteRange { from, to } => format!("지우기({}~{})", at(from), at(to)),
        EditCmd::SplitParagraph { at: p } => format!("나누기({})", at(p)),
        EditCmd::JoinWithPrevious { at: p } => format!("잇기({})", at(p)),
        EditCmd::AddMemo { start, end, .. } => format!("메모({}~{})", at(start), at(end)),
        EditCmd::MakeNote { at: p, .. } => format!("각주({})", at(p)),
        EditCmd::SetMemo { at: p, .. } => format!("메모고치기({})", at(p)),
        EditCmd::DropMemo { at: p, .. } => format!("메모지우기({})", at(p)),
        EditCmd::SetLink { start, end, address } => format!("링크{}({}~{})", if address.is_some() { "" } else { "떼기" }, at(start), at(end)),
        EditCmd::AddBookmark { at: p, .. } => format!("책갈피({})", at(p)),
        EditCmd::DropBookmark { at: p, .. } => format!("책갈피지우기({})", at(p)),
        _ => format!("{c:?}"),
    }
}

/// 같은 종류로 어긋나는 가장 짧은 것을 찾는다: 고침을 빼고, 문단을 빼고, 표지와 글자를 뺀다.
fn shrink(r: &Round, kind: &str) -> Round {
    let fails = |r: &Round| catch_unwind(AssertUnwindSafe(|| play(r).iter().any(|b| b.0 == kind))).unwrap_or(false);
    let mut best = r.clone();
    loop {
        let mut smaller: Vec<Round> = Vec::new();
        for i in 0..best.steps.len() {
            let mut x = best.clone();
            x.steps.remove(i);
            smaller.push(x);
        }
        for i in 0..best.bold.len() {
            let mut x = best.clone();
            x.bold.remove(i);
            smaller.push(x);
        }
        for i in 0..best.paras.len() - 1 {
            let chars: Vec<char> = best.paras[i].chars().collect();
            let mut put = |p: String| {
                let mut x = best.clone();
                x.paras[i] = p;
                smaller.push(x);
            };
            for (k, c) in chars.iter().enumerate() {
                let without = |gone: &[usize]| chars.iter().enumerate().filter(|x| !gone.contains(&x.0)).map(|x| *x.1).collect::<String>();
                match c {
                    '{' => {
                        let mut depth = 0;
                        let end = (k..chars.len()).find(|&j| {
                            depth += i32::from(chars[j] == '{') - i32::from(chars[j] == '}');
                            depth == 0
                        });
                        if let Some(end) = end {
                            put(without(&[k, k + 1, end]));
                            put(without(&(k..=end).collect::<Vec<_>>()));
                        }
                    }
                    '}' => {}
                    '①' => put(chars.iter().filter(|c| !matches!(c, '①' | '②')).collect()),
                    '②' => {}
                    _ if k > 0 && chars[k - 1] == '{' => {}
                    _ => put(without(&[k])),
                }
            }
        }
        match smaller.into_iter().find(|x| fails(x)) {
            Some(x) => best = x,
            None => return best,
        }
    }
}

fn run(from: u64, count: u64, short: bool, anchors: bool) -> BTreeMap<&'static str, Vec<String>> {
    let mut all: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for seed in from..from + count {
        let r = round(seed, anchors);
        let faults = catch_unwind(AssertUnwindSafe(|| play(&r))).unwrap_or_else(|_| vec![("패닉", String::new())]);
        let mut seen = Vec::new();
        for (kind, why) in faults {
            if seen.contains(&kind) {
                continue;
            }
            seen.push(kind);
            let line = if short {
                let s = shrink(&r, kind);
                let why = play(&s).into_iter().find(|b| b.0 == kind).map_or(why, |b| b.1);
                format!("#{seed} {:?} {} {:?} 굵게{:?}{why}", s.place, if s.hwpx { "hwpx" } else { "hwp" }, s.paras, s.bold)
            } else {
                format!("#{seed} {:?} {} {:?} 굵게{:?}{why}", r.place, if r.hwpx { "hwpx" } else { "hwp" }, r.paras, r.bold)
            };
            eprintln!("[{kind}] {line}");
            all.entry(kind).or_default().push(line);
        }
    }
    all
}

#[test]
#[ignore = "오래 걸린다"]
fn long_run() {
    let var = std::env::var("FUZZ").unwrap_or_else(|_| "1:300".into());
    let (from, count) = var.split_once(':').expect("<첫 씨앗>:<수>");
    let (from, count): (u64, u64) = (from.parse().expect("씨앗"), count.parse().expect("수"));
    std::panic::set_hook(Box::new(|_| {}));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    let each = count.div_ceil(threads);
    let parts: Vec<_> = (0..threads)
        .map(|t| std::thread::Builder::new().stack_size(64 << 20).spawn(move || run(from + t * each, each.min(count.saturating_sub(t * each)), std::env::var("SHRINK").is_ok(), std::env::var("ANCHOR").is_ok())).expect("스레드"))
        .collect();
    let mut sum: BTreeMap<&'static str, usize> = BTreeMap::new();
    for p in parts {
        for (k, v) in p.join().expect("스레드") {
            *sum.entry(k).or_default() += v.len();
        }
    }
    eprintln!("{count}바퀴: {sum:?}");
}
