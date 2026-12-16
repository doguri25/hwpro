//! 조사 A(M3 스파이크): 잠긴 표·개체 단위를 "단위 안 세 갈래 병합"으로 풀 수 있는가.
//!
//! `BITGEUL_CORPUS_DIR=<폴더> cargo test --release -p bitgeul-core --all-features --test unlock_spike -- --ignored --nocapture <이름>`
//!
//! - 단위(최상위 문단)를 나무로 푼다: 문단(자기 레코드·글 + 컨트롤들) → 컨트롤(자기 레코드 + 목록들) → 목록(칸·글상자: 머리 + 문단들).
//!   hwp는 레코드 level로, hwpx는 요소(`p` / 표·개체·`ctrl`·`secPr` = 구멍 / `subList`)로 나눈다.
//! - 안쪽 문단을 고칠 수 있다 = 뿌리에서 그 문단까지 O와 R0'의 나무 모양(자식 수)이 같고, 그 문단의 자기 부분이
//!   O와 R0'에서 같다(줄 배치 가림).
//! - 병합(`merge_node`): R1 마디가 R0'와 같으면 O, 자기 부분이 바뀌었으면 O 자기 부분 = R0' 자기 부분일 때만 R1 것,
//!   자식은 짝지어 다시 내려간다(칸 문단 목록은 R0'↔R1 맞추기). 짝이 안 맞으면 거절.
//!
//! 남의 문서이므로 이름·경로·내용을 찍지 않는다. 순번과 숫자만 찍는다.
#![cfg(feature = "testkit")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, section_names, units, Rec};

// ---------- 표본 돌기(lock_measure.rs와 같은 방식) ----------

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

fn corpus(ext: &str) -> Vec<(usize, PathBuf)> {
    let Some(dir) = std::env::var_os("BITGEUL_CORPUS_DIR") else { return Vec::new() };
    let mut files = Vec::new();
    collect(Path::new(&dir), ext, &mut files);
    files.sort();
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").ok().and_then(|v| {
        let (i, n) = v.split_once('/')?;
        Some((i.parse::<usize>().ok()?, n.parse::<usize>().ok()?)).filter(|(i, n)| *n > 0 && i < n)
    });
    files.into_iter().enumerate().filter(|(i, _)| shard.is_none_or(|(k, n)| i % n == k)).collect()
}

/// 알려진 느린 표본(`BITGEUL_SPIKE_SKIP`, 쉼표로 순번): 시간 초과로 센다.
fn skipped(i: usize) -> bool {
    std::env::var("BITGEUL_SPIKE_SKIP").is_ok_and(|v| v.split(',').any(|x| x.trim().parse() == Ok(i)))
}

fn with_timeout<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> Result<T, &'static str> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)));
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Err(_) => Err("시간 초과"),
        Ok(Err(_)) => Err("패닉"),
        Ok(Ok(v)) => Ok(v),
    }
}

// ---------- hwp 나무 ----------

const TAG_PARA_HEADER: u16 = 66;
const TAG_PARA_TEXT: u16 = 67;
const TAG_PARA_LINE_SEG: u16 = 69;
const TAG_CTRL_HEADER: u16 = 71;
const TAG_LIST_HEADER: u16 = 72;
const TAG_TABLE: u16 = 77;

fn tag_name(t: u16) -> &'static str {
    match t {
        66 => "PARA_HEADER",
        67 => "PARA_TEXT",
        68 => "PARA_CHAR_SHAPE",
        69 => "PARA_LINE_SEG",
        70 => "PARA_RANGE_TAG",
        71 => "CTRL_HEADER",
        72 => "LIST_HEADER",
        73 => "PAGE_DEF",
        74 => "FOOTNOTE_SHAPE",
        75 => "PAGE_BORDER_FILL",
        76 => "SHAPE_COMPONENT",
        77 => "TABLE",
        78 => "SC_LINE",
        79 => "SC_RECTANGLE",
        80 => "SC_ELLIPSE",
        81 => "SC_ARC",
        82 => "SC_POLYGON",
        83 => "SC_CURVE",
        84 => "SC_OLE",
        85 => "SC_PICTURE",
        86 => "SC_CONTAINER",
        87 => "CTRL_DATA",
        88 => "EQEDIT",
        90 => "SC_TEXTART",
        91 => "FORM_OBJECT",
        92 => "MEMO_SHAPE",
        93 => "MEMO_LIST",
        95 => "CHART_DATA",
        98 => "VIDEO_DATA",
        99 => "SC_UNKNOWN",
        _ => "기타",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Para,
    Ctrl,
    List,
}

/// 나무 마디. `items`는 자기 조각(hwp: 레코드 하나, hwpx: 글 조각)과 자식이 문서 순서로 놓인 것.
#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    /// hwp: 컨트롤 id 4글자(예 "tbl "), hwpx: 요소 이름. 문단·목록은 빈 글.
    label: String,
    items: Vec<Item>,
    /// 표 칸 안 문단인가(어느 깊이든).
    in_cell: bool,
}

#[derive(Clone, Debug)]
enum Item {
    Own(std::ops::Range<usize>),
    Child(Node),
}

impl Node {
    fn children(&self) -> impl Iterator<Item = &Node> {
        self.items.iter().filter_map(|i| if let Item::Child(c) = i { Some(c) } else { None })
    }
    fn own(&self) -> impl Iterator<Item = &std::ops::Range<usize>> {
        self.items.iter().filter_map(|i| if let Item::Own(r) = i { Some(r) } else { None })
    }
    fn child_count(&self) -> usize {
        self.children().count()
    }
}

struct HwpParser<'a> {
    b: &'a [u8],
    r: &'a [Rec],
}

impl HwpParser<'_> {
    fn range(&self, i: usize) -> std::ops::Range<usize> {
        self.r[i].start..self.r[i].end
    }

    /// PARA_HEADER(level L)에서 시작하는 문단: level L+1 CTRL_HEADER는 자식 컨트롤, 나머지 더 깊은 레코드는 자기 것.
    fn para(&self, i: usize, in_cell: bool) -> (Node, usize) {
        let l = self.r[i].level;
        let mut items = vec![Item::Own(self.range(i))];
        let mut j = i + 1;
        while j < self.r.len() && self.r[j].level > l {
            if self.r[j].level == l + 1 && self.r[j].tag == TAG_CTRL_HEADER {
                let (c, nj) = self.ctrl(j, in_cell);
                items.push(Item::Child(c));
                j = nj;
            } else {
                items.push(Item::Own(self.range(j)));
                j += 1;
            }
        }
        (Node { kind: Kind::Para, label: String::new(), items, in_cell }, j)
    }

    /// CTRL_HEADER(level C): 하위 나무 안 LIST_HEADER(또는 목록 머리 없이 나온 PARA_HEADER)는 목록, 나머지는 자기 것.
    fn ctrl(&self, i: usize, in_cell: bool) -> (Node, usize) {
        let c = self.r[i].level;
        let body = &self.b[self.r[i].body..self.r[i].end];
        let label: String = body.get(..4).map(|id| id.iter().rev().map(|x| *x as char).collect()).unwrap_or_default();
        let cell = in_cell || label == "tbl ";
        let mut items = vec![Item::Own(self.range(i))];
        let mut j = i + 1;
        while j < self.r.len() && self.r[j].level > c {
            if self.r[j].tag == TAG_LIST_HEADER || self.r[j].tag == TAG_PARA_HEADER {
                let (n, nj) = self.list(j, cell);
                items.push(Item::Child(n));
                j = nj;
            } else {
                items.push(Item::Own(self.range(j)));
                j += 1;
            }
        }
        (Node { kind: Kind::Ctrl, label, items, in_cell }, j)
    }

    /// LIST_HEADER(level X) 뒤 level X PARA_HEADER들. 머리 없이 PARA_HEADER로 시작하면 자기 조각 없는 목록.
    fn list(&self, i: usize, in_cell: bool) -> (Node, usize) {
        let x = self.r[i].level;
        let mut items = Vec::new();
        let mut j = i;
        if self.r[i].tag == TAG_LIST_HEADER {
            items.push(Item::Own(self.range(i)));
            j += 1;
        }
        while j < self.r.len() && self.r[j].tag == TAG_PARA_HEADER && self.r[j].level == x {
            let (p, nj) = self.para(j, in_cell);
            items.push(Item::Child(p));
            j = nj;
        }
        (Node { kind: Kind::List, label: String::new(), items, in_cell }, j)
    }
}

/// hwp 단위(최상위 문단 하나) → 나무. 레코드를 못 풀거나 다 쓰지 못하면 None.
fn hwp_tree(unit: &[u8]) -> Option<Node> {
    let r = parse_recs(unit).ok()?;
    if r.first()?.tag != TAG_PARA_HEADER {
        return None;
    }
    let p = HwpParser { b: unit, r: &r };
    let (n, end) = p.para(0, false);
    (end == r.len()).then_some(n)
}

#[test]
#[ignore = "탐침: 시험 문서 레코드 나무"]
fn probe_fixture() {
    use bitgeul_core::testkit::{edit_fixture, EditFixture};
    let o = edit_fixture(EditFixture::Table);
    let s = cfb_streams(&o).unwrap();
    let c = compressed(&s).unwrap();
    let b = plain(&s, &section_names(&s).unwrap()[0], c).unwrap();
    let r = parse_recs(&b).unwrap();
    for x in &r {
        eprintln!("{:>3} {:<16} lv{} len{}", x.tag, tag_name(x.tag), x.level, x.end - x.body);
    }
    for u in units(&r) {
        let t = hwp_tree(&b[u.start..u.end]).unwrap();
        eprintln!("{:#?}", shape(&t));
    }
}

fn shape(n: &Node) -> String {
    let kids: Vec<String> = n.children().map(shape).collect();
    format!("{:?}{}[{}]", n.kind, n.label, kids.join(","))
}

// ---------- hwp 자기 부분 비교 ----------

/// 같은 길이 레코드 몸에서 다른 필드 이름들(레코드마다 한 번씩).
fn diff_fields(tag: u16, ctx: &str, x: &[u8], y: &[u8]) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    if tag == TAG_PARA_TEXT {
        let u: Vec<u16> = x.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let v: Vec<u16> = y.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let mut i = 0;
        while i < u.len() {
            let c = u[i];
            let w = if c < 32 && matches!(c, 1..=9 | 11 | 12 | 14..=23) { 8 } else { 1 };
            let end = (i + w).min(u.len());
            if u[i..end] != v[i..end] {
                if w == 8 {
                    out.insert(format!("컨트롤 글자 {c}의 덧붙은 값"));
                } else {
                    out.insert("글자".into());
                }
            }
            i = end;
        }
        return out;
    }
    let cell = ctx.contains("칸");
    let fields: &[(usize, &str)] = match tag {
        TAG_LIST_HEADER if cell => &[
            (0, "문단 수"), (2, "속성"), (6, "칸 확장 속성"), (8, "열"), (10, "행"), (12, "열 합침"), (14, "행 합침"),
            (16, "칸 너비"), (20, "칸 높이"), (24, "칸 안 여백"), (32, "테두리 채우기"), (34, "덧붙은 자료"),
        ],
        TAG_LIST_HEADER => &[(0, "문단 수"), (2, "속성"), (6, "그 뒤")],
        TAG_PARA_HEADER => &[
            (0, "글자 수·끝 표지"), (4, "컨트롤 마스크"), (8, "문단 모양"), (10, "스타일"), (11, "단 나누기"),
            (12, "글자 모양 수"), (14, "범위 태그 수"), (16, "줄 수"), (18, "인스턴스 id"), (22, "변경 추적"),
        ],
        TAG_CTRL_HEADER if ctx.contains("gso") || ctx.contains("tbl") || ctx.contains("eqed") => &[
            (0, "컨트롤 id"), (4, "속성"), (8, "세로 자리"), (12, "가로 자리"), (16, "너비"), (20, "높이"),
            (24, "z 순서"), (28, "바깥 여백"), (36, "인스턴스 id"), (40, "쪽 나눔 막기"), (44, "설명"),
        ],
        TAG_TABLE => &[(0, "속성"), (4, "행 수"), (6, "열 수"), (8, "칸 간격"), (10, "안 여백"), (18, "행 크기·그 뒤")],
        _ => &[],
    };
    for (k, (a, b)) in x.iter().zip(y).enumerate() {
        if a == b {
            continue;
        }
        let name = fields.iter().rev().find(|(at, _)| *at <= k).map(|(_, n)| n.to_string());
        out.insert(name.unwrap_or_else(|| format!("자리 {}", k / 4 * 4)));
    }
    out
}

/// 레코드 하나(단위 안 범위)의 (태그, 줄 배치를 가린 몸). PARA_LINE_SEG는 None(비교에서 뺀다).
fn masked_rec(b: &[u8], r: &std::ops::Range<usize>) -> Option<(u16, Vec<u8>)> {
    let x = *parse_recs(&b[r.clone()]).ok()?.first()?;
    if x.tag == TAG_PARA_LINE_SEG {
        return None;
    }
    let body = &b[r.start + x.body..r.start + x.end];
    let mut v = body.to_vec();
    if x.tag == TAG_PARA_HEADER && v.len() >= 18 {
        v[16] = 0;
        v[17] = 0;
    }
    Some((x.tag, v))
}

fn own_masked(n: &Node, b: &[u8]) -> Vec<(u16, Vec<u8>)> {
    n.own().filter_map(|r| masked_rec(b, r)).collect()
}

/// 탭(컨트롤 글자 9)의 덧붙은 값까지 가린 자기 부분.
fn own_masked_tab(n: &Node, b: &[u8]) -> Vec<(u16, Vec<u8>)> {
    own_masked(n, b)
        .into_iter()
        .map(|(t, mut v)| {
            if t == TAG_PARA_TEXT {
                let mut i = 0;
                while i + 1 < v.len() {
                    let c = u16::from_le_bytes([v[i], v[i + 1]]);
                    if c < 32 && matches!(c, 1..=9 | 11 | 12 | 14..=23) {
                        // 확장 컨트롤 글자(8단위)의 덧붙은 값(두째~일곱째 단위)을 가린다. 탭이면 탭 너비, 그 밖은 컨트롤 id·예약.
                        let end = (i + 14).min(v.len());
                        for x in v.iter_mut().take(end).skip(i + 2) {
                            *x = 0;
                        }
                        i += 16;
                    } else {
                        i += 2;
                    }
                }
            }
            (t, v)
        })
        .collect()
}

fn own_full(n: &Node, b: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    for r in n.own() {
        v.extend_from_slice(&b[r.clone()]);
    }
    v
}

/// 문단 글자 수(PARA_TEXT에서 컨트롤 글자를 뺀 UTF-16 수).
fn hwp_para_chars(n: &Node, b: &[u8]) -> usize {
    let mut count = 0;
    for r in n.own() {
        let Ok(rs) = parse_recs(&b[r.clone()]) else { continue };
        let Some(x) = rs.first() else { continue };
        if x.tag != TAG_PARA_TEXT {
            continue;
        }
        let body = &b[r.start + x.body..r.start + x.end];
        let u: Vec<u16> = body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let mut i = 0;
        while i < u.len() {
            let c = u[i];
            if c < 32 {
                i += if matches!(c, 1..=9 | 11 | 12 | 14..=23) { 8 } else { 1 };
            } else {
                count += 1;
                i += 1;
            }
        }
    }
    count
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ParaPlace {
    Top,
    Cell,
    Other,
}

fn place(n: &Node, depth: usize) -> ParaPlace {
    if depth == 0 {
        ParaPlace::Top
    } else if n.in_cell {
        ParaPlace::Cell
    } else {
        ParaPlace::Other
    }
}

fn ctx_of(n: &Node, depth: usize) -> String {
    match n.kind {
        Kind::Para => match place(n, depth) {
            ParaPlace::Top => "최상위 문단".into(),
            ParaPlace::Cell => "칸 문단".into(),
            ParaPlace::Other => "그 밖 안쪽 문단(글상자·머리말 등)".into(),
        },
        Kind::Ctrl => format!("컨트롤[{}]", n.label.trim()),
        Kind::List => if n.in_cell { "목록 머리(칸)".into() } else { "목록 머리(그 밖)".into() },
    }
}

/// 문단 하나의 판정.
#[derive(Clone, Debug)]
struct ParaInfo {
    place: ParaPlace,
    chars: usize,
    editable: bool,
    /// 뿌리에서의 길: (컨트롤 순번, 목록 순번, 문단 순번).
    path: Vec<(usize, usize, usize)>,
    /// 이 문단에 컨트롤이 있는가.
    has_ctrl: bool,
    /// 고칠 수 없지만 탭 덧붙은 값을 가리면 자기 부분이 같다.
    tab_only: bool,
}

/// 잠긴 단위 하나 비교 결과.
#[derive(Default)]
struct UnitCmp {
    paras: Vec<ParaInfo>,
    /// Q1 열쇠(단위 안에서 한 번씩): "자리\t태그\t어떻게".
    keys: BTreeMap<String, usize>,
    /// 같은 길이 몸이 다를 때 처음 다른 바이트 자리: "태그\t자리\t오프셋".
    offs: BTreeMap<String, usize>,
}

struct HwpCmp<'a> {
    ob: &'a [u8],
    bb: &'a [u8],
}

impl HwpCmp<'_> {
    fn walk(&self, o: &Node, b: &Node, depth: usize, path: &mut Vec<(usize, usize, usize)>, ok: bool, out: &mut UnitCmp) {
        let (oo, bo) = (own_masked(o, self.ob), own_masked(b, self.bb));
        let own_eq = oo == bo;
        let ctx = ctx_of(o, depth);
        if !own_eq {
            self.diff_own(&ctx, &oo, &bo, out);
        }
        if o.kind == Kind::Para {
            out.paras.push(ParaInfo {
                place: place(o, depth),
                chars: hwp_para_chars(o, self.ob),
                editable: ok && own_eq,
                path: path.clone(),
                has_ctrl: o.child_count() > 0,
                tab_only: ok && !own_eq && own_masked_tab(o, self.ob) == own_masked_tab(b, self.bb),
            });
        }
        let same_shape = o.child_count() == b.child_count()
            && o.children().zip(b.children()).all(|(x, y)| x.kind == y.kind && x.label == y.label);
        if !same_shape {
            *out.keys.entry(format!("{ctx}\t-\t자식 모양 다름")).or_default() += 1;
        }
        let ok = ok && same_shape;
        for (ci, (oc, bc)) in o.children().zip(b.children()).enumerate() {
            let _ = ci;
            self.walk_child(o, ci, oc, bc, depth, path, ok, out);
        }
        if !same_shape {
            // 짝이 없는 O 자식 밑 문단도 센다(고칠 수 없음).
            for (ci, oc) in o.children().enumerate().skip(b.child_count()) {
                let mut p = path.clone();
                push_step(o.kind, ci, &mut p);
                collect_o_only(oc, self.ob, depth + usize::from(oc.kind == Kind::Para), &mut p, out);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_child(
        &self,
        parent: &Node,
        ci: usize,
        oc: &Node,
        bc: &Node,
        depth: usize,
        path: &mut Vec<(usize, usize, usize)>,
        ok: bool,
        out: &mut UnitCmp,
    ) {
        let saved = path.clone();
        push_step(parent.kind, ci, path);
        let d = if oc.kind == Kind::Para { depth + 1 } else { depth };
        self.walk(oc, bc, d, path, ok, out);
        *path = saved;
    }

    fn diff_own(&self, ctx: &str, o: &[(u16, Vec<u8>)], b: &[(u16, Vec<u8>)], out: &mut UnitCmp) {
        let ot: Vec<u16> = o.iter().map(|x| x.0).collect();
        let bt: Vec<u16> = b.iter().map(|x| x.0).collect();
        let Some(al) = bitgeul_core::preserve::records::align(&ot, &bt, 1_000_000) else {
            *out.keys.entry(format!("{ctx}\t-\t맞추기 못함")).or_default() += 1;
            return;
        };
        let mut used = vec![false; o.len()];
        for (j, m) in al.iter().enumerate() {
            match m {
                Some(i) => {
                    used[*i] = true;
                    let (x, y) = (&o[*i].1, &b[j].1);
                    if x != y {
                        let how = if x.len() == y.len() { "몸 다름(길이 같음)" } else { "몸 다름(길이 다름)" };
                        *out.keys.entry(format!("{ctx}\t{}\t{how}", b[j].0)).or_default() += 1;
                        if x.len() == y.len() {
                            for f in diff_fields(b[j].0, ctx, x, y) {
                                *out.offs.entry(format!("{}\t{ctx}\t{f}", b[j].0)).or_default() += 1;
                            }
                        } else {
                            *out.offs.entry(format!("{}\t{ctx}\t길이 {}→{}", b[j].0, x.len(), y.len())).or_default() += 1;
                        }
                    }
                }
                None => *out.keys.entry(format!("{ctx}\t{}\tR0'에만", b[j].0)).or_default() += 1,
            }
        }
        for (i, u) in used.iter().enumerate() {
            if !u {
                *out.keys.entry(format!("{ctx}\t{}\tO에만", o[i].0)).or_default() += 1;
            }
        }
    }
}

fn push_step(parent: Kind, ci: usize, path: &mut Vec<(usize, usize, usize)>) {
    match parent {
        Kind::Para => path.push((ci, 0, 0)),
        Kind::Ctrl => {
            if let Some(l) = path.last_mut() {
                l.1 = ci;
            }
        }
        Kind::List => {
            if let Some(l) = path.last_mut() {
                l.2 = ci;
            }
        }
    }
}

/// O 나무 밑 문단을 모두 "고칠 수 없음"으로 센다.
fn collect_o_only(n: &Node, ob: &[u8], depth: usize, path: &mut Vec<(usize, usize, usize)>, out: &mut UnitCmp) {
    if n.kind == Kind::Para {
        out.paras.push(ParaInfo {
            place: place(n, depth),
            chars: hwp_para_chars(n, ob),
            editable: false,
            path: path.clone(),
            has_ctrl: n.child_count() > 0,
            tab_only: false,
        });
    }
    for (ci, c) in n.children().enumerate() {
        let saved = path.clone();
        push_step(n.kind, ci, path);
        let d = if c.kind == Kind::Para { depth + 1 } else { depth };
        collect_o_only(c, ob, d, path, out);
        *path = saved;
    }
}

/// 잠기지 않은 단위: 모든 문단 고칠 수 있음.
fn collect_all(n: &Node, ob: &[u8], depth: usize, editable: bool, out: &mut Vec<ParaInfo>) {
    if n.kind == Kind::Para {
        out.push(ParaInfo {
            place: place(n, depth),
            chars: hwp_para_chars(n, ob),
            editable,
            path: Vec::new(),
            has_ctrl: n.child_count() > 0,
            tab_only: false,
        });
    }
    for c in n.children() {
        let d = if c.kind == Kind::Para { depth + 1 } else { depth };
        collect_all(c, ob, d, editable, out);
    }
}

fn hwp_kind(recs: &[Rec]) -> usize {
    if recs.iter().any(|r| r.tag == 77) {
        0
    } else if recs.iter().any(|r| matches!(r.tag, 76 | 78..=86 | 88 | 90 | 91 | 95 | 98 | 99)) {
        1
    } else {
        2
    }
}

// ---------- 물음 1·2 측정 ----------

/// 종류마다 셈.
#[derive(Default, Clone, Copy)]
struct KindCount {
    units: usize,
    locked: usize,
    /// 잠긴 단위 중 안쪽 문단(칸·그 밖)이 하나라도 고칠 수 있게 된 것.
    unlocked_inner: usize,
    /// 잠긴 단위 중 칸 문단이 하나라도 고칠 수 있게 된 것.
    unlocked_cell: usize,
    /// 잠긴 단위 중 최상위 문단 글을 고칠 수 있게 된 것.
    unlocked_top: usize,
    /// 잠긴 단위 안 안쪽 문단 수 / 고칠 수 있게 된 수 / 글자 수 / 고칠 수 있게 된 글자 수.
    inner: usize,
    inner_ok: usize,
    inner_chars: usize,
    inner_chars_ok: usize,
    /// 그 가운데 칸 문단만.
    cell: usize,
    cell_ok: usize,
    cell_chars: usize,
    cell_chars_ok: usize,
}

const KIND_N: usize = 3;

struct DocStat {
    kinds: [KindCount; KIND_N],
    /// 칸 글자: 전체 / 전에 고칠 수 없음 / 뒤에 고칠 수 없음.
    cell_chars: (usize, usize, usize),
    /// 문단(모든 깊이): 전체 / 전에 고칠 수 없음 / 뒤에 고칠 수 없음.
    paras: (usize, usize, usize),
    /// 뒤에도 고칠 수 없는 칸 문단 중 탭 덧붙은 값만 다른 것: 수, 글자.
    tab_only: (usize, usize),
    keys: BTreeMap<String, usize>,
    offs: BTreeMap<String, usize>,
    /// 잠긴 단위의 까닭 갈래(문단 자기 부분만 / 컨트롤·목록만 / 둘 다 / 모양).
    why: BTreeMap<String, usize>,
}

enum HwpOutcome {
    Skip(&'static str),
    ViewOnly(&'static str),
    Done(Box<DocStat>),
}

/// 엔진으로 열고 잠금 무시로 기준(와 R0')을 만든다.
fn engine_with_base(o: &[u8]) -> Result<(bitgeul_core::engine::DocEngine, std::sync::Arc<bitgeul_core::preserve::PreserveBase>, Vec<u8>), &'static str> {
    let mut e = bitgeul_core::engine::DocEngine::open(o).map_err(|_| "열기 실패")?;
    if !e.editability().editable {
        return Err("고칠 수 없음");
    }
    e.keep_r0_for_test();
    e.force_skip_locks_for_test();
    let base = e.ensure_base_for_test().map_err(|_| "기준 못 만듦")?;
    let r0 = e.r0_for_test().ok_or("R0' 없음")?.to_vec();
    Ok((e, base, r0))
}

fn measure_hwp(o: Vec<u8>) -> HwpOutcome {
    let (_e, base, r0) = match engine_with_base(&o) {
        Ok(x) => x,
        Err("기준 못 만듦") => return HwpOutcome::ViewOnly("기준 못 만듦"),
        Err(w) => return HwpOutcome::Skip(w),
    };
    let Ok(os) = cfb_streams(&o) else { return HwpOutcome::Skip("CFB") };
    let Ok(rs) = cfb_streams(&r0) else { return HwpOutcome::Skip("CFB") };
    let (Ok(co), Ok(cr)) = (compressed(&os), compressed(&rs)) else { return HwpOutcome::Skip("CFB") };
    let Ok(names) = section_names(&os) else { return HwpOutcome::Skip("구역") };
    let mut st = DocStat {
        kinds: [KindCount::default(); KIND_N],
        cell_chars: (0, 0, 0),
        paras: (0, 0, 0),
        tab_only: (0, 0),
        keys: BTreeMap::new(),
        offs: BTreeMap::new(),
        why: BTreeMap::new(),
    };
    for (k, name) in names.iter().enumerate() {
        let (Ok(ob), Ok(bb)) = (plain(&os, name, co), plain(&rs, name, cr)) else { return HwpOutcome::Skip("구역 풀기") };
        let (Ok(orr), Ok(brr)) = (parse_recs(&ob), parse_recs(&bb)) else { return HwpOutcome::Skip("레코드") };
        let (uo, ub) = (units(&orr), units(&brr));
        let n = base.paras.get(k).copied().unwrap_or(0);
        for i in 0..n.min(uo.len()).min(ub.len()) {
            let (ou, bu) = (&ob[uo[i].start..uo[i].end], &bb[ub[i].start..ub[i].end]);
            let recs: Vec<Rec> = orr.iter().filter(|r| r.start >= uo[i].start && r.end <= uo[i].end).copied().collect();
            let kind = hwp_kind(&recs);
            let kc = &mut st.kinds[kind];
            kc.units += 1;
            let locked = base.locked[k][i];
            let Some(ot) = hwp_tree(ou) else { return HwpOutcome::Skip("나무") };
            if !locked {
                let mut ps = Vec::new();
                collect_all(&ot, ou, 0, true, &mut ps);
                for p in &ps {
                    st.paras.0 += 1;
                    if p.place == ParaPlace::Cell {
                        st.cell_chars.0 += p.chars;
                    }
                }
                continue;
            }
            kc.locked += 1;
            let Some(bt) = hwp_tree(bu) else { return HwpOutcome::Skip("나무") };
            let cmp = HwpCmp { ob: ou, bb: bu };
            let mut uc = UnitCmp::default();
            cmp.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc);
            classify_why(&uc, &mut st.why);
            for (key, _) in uc.keys {
                *st.keys.entry(key).or_default() += 1;
            }
            for (key, c) in uc.offs {
                *st.offs.entry(key).or_default() += c;
            }
            let (mut any_inner, mut any_cell, mut top) = (false, false, false);
            for p in &uc.paras {
                st.paras.0 += 1;
                st.paras.1 += 1;
                if !p.editable {
                    st.paras.2 += 1;
                }
                if p.place == ParaPlace::Cell {
                    st.cell_chars.0 += p.chars;
                    st.cell_chars.1 += p.chars;
                    if !p.editable {
                        st.cell_chars.2 += p.chars;
                        if p.tab_only {
                            st.tab_only.0 += 1;
                            st.tab_only.1 += p.chars;
                        }
                    }
                }
                match p.place {
                    ParaPlace::Top => top |= p.editable,
                    ParaPlace::Cell | ParaPlace::Other => {
                        kc.inner += 1;
                        kc.inner_chars += p.chars;
                        if p.editable {
                            kc.inner_ok += 1;
                            kc.inner_chars_ok += p.chars;
                            any_inner = true;
                        }
                        if p.place == ParaPlace::Cell {
                            kc.cell += 1;
                            kc.cell_chars += p.chars;
                            if p.editable {
                                kc.cell_ok += 1;
                                kc.cell_chars_ok += p.chars;
                                any_cell = true;
                            }
                        }
                    }
                }
            }
            kc.unlocked_inner += usize::from(any_inner);
            kc.unlocked_cell += usize::from(any_cell);
            kc.unlocked_top += usize::from(top);
        }
    }
    HwpOutcome::Done(Box::new(st))
}

/// 잠긴 단위가 왜 잠겼나(큰 갈래).
fn classify_why(uc: &UnitCmp, why: &mut BTreeMap<String, usize>) {
    let mut para = false;
    let mut other = false;
    let mut shape = false;
    for k in uc.keys.keys() {
        if k.contains("자식 모양 다름") {
            shape = true;
        } else if k.contains("문단\t") {
            para = true;
        } else {
            other = true;
        }
    }
    let label = match (shape, para, other) {
        (true, _, _) => "자식 모양(컨트롤·칸·문단 수) 다름",
        (false, true, true) => "문단 자기 부분 + 컨트롤·목록 머리",
        (false, true, false) => "문단 자기 부분만",
        (false, false, true) => "컨트롤·목록 머리만",
        (false, false, false) => "차이 못 찾음(줄 배치만 등)",
    };
    *why.entry(label.into()).or_default() += 1;
}

fn out_path(name: &str) -> PathBuf {
    let dir = std::env::var_os("BITGEUL_SPIKE_OUT").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let shard = std::env::var("BITGEUL_CORPUS_SHARD").unwrap_or_else(|_| "all".into()).replace('/', "of");
    dir.join(format!("{name}-{shard}.tsv"))
}

#[test]
#[ignore = "물음 1·2(hwp): 표본 전체 release"]
fn hwp_unlock_ratios() {
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut lines: Vec<String> = Vec::new();
    for (i, p) in corpus("hwp") {
        let Ok(bytes) = std::fs::read(&p) else { continue };
        match with_timeout(secs, move || measure_hwp(bytes)) {
            Err(w) => lines.push(format!("doc\t{i}\terr\t{w}")),
            Ok(HwpOutcome::Skip(w)) => lines.push(format!("doc\t{i}\tskip\t{w}")),
            Ok(HwpOutcome::ViewOnly(w)) => lines.push(format!("doc\t{i}\tview\t{w}")),
            Ok(HwpOutcome::Done(st)) => {
                let mut row = format!(
                    "doc\t{i}\tok\t{}\t{}\t{}\t{}\t{}\t{}",
                    st.cell_chars.0, st.cell_chars.1, st.cell_chars.2, st.paras.0, st.paras.1, st.paras.2
                );
                for k in &st.kinds {
                    row.push_str(&format!(
                        "\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        k.units, k.locked, k.unlocked_inner, k.unlocked_cell, k.unlocked_top, k.inner, k.inner_ok,
                        k.inner_chars, k.inner_chars_ok, k.cell, k.cell_ok, k.cell_chars, k.cell_chars_ok
                    ));
                }
                row.push_str(&format!("\t{}\t{}", st.tab_only.0, st.tab_only.1));
                lines.push(row);
                for (k, c) in &st.keys {
                    lines.push(format!("q1\t{i}\t{k}\t{c}"));
                }
                for (k, c) in &st.offs {
                    lines.push(format!("off\t{i}\t{k}\t{c}"));
                }
                for (k, c) in &st.why {
                    lines.push(format!("why\t{i}\t{k}\t{c}"));
                }
            }
        }
        if i % 50 == 0 {
            eprintln!("hwp #{i}");
        }
    }
    lines.push("끝".into());
    std::fs::write(out_path("hwp-q12"), lines.join("\n") + "\n").expect("쓰기");
}

// ---------- 물음 3·4(hwp): 단위 안 세 갈래 병합을 실제로 ----------

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::PreserveBase;
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

type Path3 = Vec<(usize, usize, usize)>;

fn span(n: &Node) -> std::ops::Range<usize> {
    let first = match n.items.first() {
        Some(Item::Own(r)) => r.start,
        Some(Item::Child(c)) => span(c).start,
        None => 0,
    };
    let last = match n.items.last() {
        Some(Item::Own(r)) => r.end,
        Some(Item::Child(c)) => span(c).end,
        None => 0,
    };
    first..last
}

/// 줄 배치를 가린 하위 나무 열쇠.
fn masked_key(n: &Node, b: &[u8]) -> Vec<u8> {
    let mut v = vec![n.kind as u8];
    for (t, body) in own_masked(n, b) {
        v.extend(t.to_le_bytes());
        v.extend((body.len() as u32).to_le_bytes());
        v.extend(body);
    }
    for c in n.children() {
        let k = masked_key(c, b);
        v.extend((k.len() as u32).to_le_bytes());
        v.extend(k);
    }
    v
}

/// 자기 레코드 바이트들(순서대로).
fn own_recs<'a>(n: &Node, b: &'a [u8]) -> Vec<&'a [u8]> {
    n.own().map(|r| &b[r.clone()]).collect()
}

/// 자기 레코드 열 둘이 태그 열이 같을 때, 같은 길이 레코드에서 다른 필드들.
fn own_field_diffs(ctx: &str, x: &[&[u8]], y: &[&[u8]]) -> Vec<String> {
    let mut out = Vec::new();
    if x.len() != y.len() {
        out.push(format!("{ctx}\t레코드 수 {}→{}", x.len(), y.len()));
        return out;
    }
    for (a, b) in x.iter().zip(y) {
        if a == b {
            continue;
        }
        let (Ok(ra), Ok(rb)) = (parse_recs(a), parse_recs(b)) else { continue };
        let (Some(ra), Some(rb)) = (ra.first(), rb.first()) else { continue };
        if ra.tag != rb.tag {
            out.push(format!("{ctx}\t태그 {}→{}", ra.tag, rb.tag));
            continue;
        }
        let (ba, bb) = (&a[ra.body..ra.end], &b[rb.body..rb.end]);
        let t = tag_name(ra.tag);
        if ra.tag == TAG_PARA_LINE_SEG {
            out.push(format!("{ctx}\t{t}"));
        } else if ba.len() != bb.len() {
            let n = ba.len().min(bb.len());
            let fs = diff_fields(ra.tag, ctx, &ba[..n], &bb[..n]);
            let head = if fs.is_empty() { "앞이 같음".to_string() } else { fs.into_iter().collect::<Vec<_>>().join("+") };
            out.push(format!("{ctx}\t{t}\t길이 {}→{}({head})", ba.len(), bb.len()));
        } else {
            for f in diff_fields(ra.tag, ctx, ba, bb) {
                out.push(format!("{ctx}\t{t}\t{f}"));
            }
        }
    }
    out
}

#[derive(Default, Debug)]
struct MergeSt {
    /// 줄 배치만 바뀐 마디에 R1 줄 배치를 끼운 수 / O를 둔 수(O가 R0'와 달라 못 끼움).
    grafted: usize,
    layout_kept_o: usize,
    /// 필드만 갈아 끼운 것(예: 목록 머리 문단 수).
    patched: Vec<String>,
    /// 고친 문단 밖에서 R0'→R1로 바뀐 자기 부분(물음 4): "자리\t레코드\t필드\t(ㄱ)가져옴|(ㄴ)O 둠|거절".
    deps: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum OwnSide {
    O,
    R,
    Graft,
    PatchO,
}

struct Tri<'a> {
    ob: &'a [u8],
    bb: &'a [u8],
    rb: &'a [u8],
    /// 고친 안쪽 문단의 길(R0' 기준). 나누기면 그 문단과 새 문단.
    edited: Path3,
    /// 0 엄격(R0'와 같은 O 마디만 R1 것으로), 1 필드(문단 수·높이는 변화량만 O에 더함), 2 필드 + 그래도 안 되면 O를 둔다.
    pol: u8,
}

/// 변화량을 더할 수 있는 필드(이름은 `diff_fields`의 것): (태그, 자리 글 조건, 오프셋, 크기).
const PATCH_NAMES: &[&str] = &["문단 수", "높이", "칸 높이"];
const PATCH: &[(u16, &str, usize, usize)] = &[(72, "", 0, 2), (71, "tbl", 20, 4), (72, "칸", 20, 4)];

/// O 레코드에 허용 필드의 R0'→R1 변화량을 더한다(나머지 바이트는 O 그대로).
fn apply_delta(o: &[u8], b: &[u8], r: &[u8], ctx: &str) -> Vec<u8> {
    let (Ok(xo), Ok(xb), Ok(xr)) = (parse_recs(o), parse_recs(b), parse_recs(r)) else { return o.to_vec() };
    let (xo, xb, xr) = (xo[0], xb[0], xr[0]);
    let mut v = o.to_vec();
    for (tag, cond, off, size) in PATCH {
        if xo.tag != *tag || !ctx.contains(cond) {
            continue;
        }
        let get = |buf: &[u8], body: usize, end: usize| -> Option<i64> {
            let s = buf.get(body + off..body + off + size)?;
            if body + off + size > end {
                return None;
            }
            Some(match size {
                2 => u16::from_le_bytes([s[0], s[1]]) as i64,
                _ => u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as i64,
            })
        };
        let (Some(a), Some(c), Some(d)) = (get(o, xo.body, xo.end), get(b, xb.body, xb.end), get(r, xr.body, xr.end)) else {
            continue;
        };
        if c == d {
            continue;
        }
        let n = a + (d - c);
        let at = xo.body + off;
        match size {
            2 => v[at..at + 2].copy_from_slice(&(n as u16).to_le_bytes()),
            _ => v[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes()),
        }
    }
    v
}

impl Tri<'_> {
    fn merge_node(&self, o: &Node, b: &Node, r: &Node, depth: usize, path: &Path3, st: &mut MergeSt) -> Result<Vec<u8>, String> {
        let (ob, bb, rb) = (self.ob, self.bb, self.rb);
        if rb[span(r)] == bb[span(b)] {
            return Ok(ob[span(o)].to_vec());
        }
        let ctx = ctx_of(o, depth);
        let is_edited = o.kind == Kind::Para && *path == self.edited;
        let (om, bm, rm) = (own_masked(o, ob), own_masked(b, bb), own_masked(r, rb));
        let (orec, brec, rrec) = (own_recs(o, ob), own_recs(b, bb), own_recs(r, rb));
        let mut patched: Vec<Vec<u8>> = Vec::new();
        let diffs = if rm != bm { own_field_diffs(&ctx, &brec, &rrec) } else { Vec::new() };
        // 필드 정책: 문단 아닌 마디의 차이가 모두 허용 필드(문단 수·높이)면 O 레코드에 그 필드의 R0'→R1 변화량만 더한다.
        let field_ok = self.pol >= 1
            && o.kind != Kind::Para
            && rm != bm
            && !diffs.is_empty()
            && diffs.iter().all(|d| PATCH_NAMES.iter().any(|n| d.ends_with(n) || d.contains(&format!("({n})"))))
            && orec.len() == brec.len()
            && brec.len() == rrec.len();
        let side = if rm == bm {
            if rrec == brec {
                OwnSide::O
            } else if om == bm && orec.len() == rrec.len() {
                if !is_edited {
                    st.deps.push(format!("{ctx}\t줄 배치\t(ㄱ)가져옴"));
                }
                OwnSide::Graft
            } else {
                st.deps.push(format!("{ctx}\t줄 배치\t(ㄴ)O 둠"));
                OwnSide::O
            }
        } else if field_ok {
            for ((x, y), z) in orec.iter().zip(&brec).zip(&rrec) {
                patched.push(apply_delta(x, y, z, &ctx));
            }
            st.patched.push(ctx.clone());
            for d in &diffs {
                st.deps.push(format!("{d}\t(ㄱ)필드 변화량만"));
            }
            OwnSide::PatchO
        } else if om == bm {
            if !is_edited {
                for d in &diffs {
                    st.deps.push(format!("{d}\t(ㄱ)가져옴"));
                }
            }
            OwnSide::R
        } else if self.pol == 0
            && !diffs.is_empty()
            && diffs.iter().all(|d| d.ends_with("LIST_HEADER\t문단 수"))
            && orec.len() == rrec.len()
            && brec.len() == rrec.len()
        {
            for ((x, y), z) in orec.iter().zip(&brec).zip(&rrec) {
                patched.push(apply_delta(x, y, z, &ctx));
            }
            st.patched.push(ctx.clone());
            for d in &diffs {
                st.deps.push(format!("{d}\t(ㄱ)필드 변화량만"));
            }
            OwnSide::PatchO
        } else if self.pol == 2 && o.kind != Kind::Para {
            for d in &diffs {
                st.deps.push(format!("{d}\t(ㄴ)O 둠(O가 R0'와 다름)"));
            }
            st.layout_kept_o += 1;
            OwnSide::O
        } else {
            for d in &diffs {
                st.deps.push(format!("{d}\t거절(O가 R0'와 다름)"));
            }
            return Err(format!("자기 부분 충돌: {ctx}{}", if is_edited { "(고친 문단)" } else { "" }));
        };
        // 자식
        let mut kids: Vec<Vec<u8>> = Vec::new();
        if o.kind == Kind::List {
            let (oc, bc, rc): (Vec<&Node>, Vec<&Node>, Vec<&Node>) =
                (o.children().collect(), b.children().collect(), r.children().collect());
            if oc.len() != bc.len() {
                return Err("목록 문단 수 O≠R0'".into());
            }
            let bk: Vec<Vec<u8>> = bc.iter().map(|n| masked_key(n, bb)).collect();
            let rk: Vec<Vec<u8>> = rc.iter().map(|n| masked_key(n, rb)).collect();
            let al = bitgeul_core::preserve::records::align(&bk, &rk, 4_000_000).ok_or("목록 맞추기 못함")?;
            let mut bpos = 0usize;
            let mut seg: Vec<usize> = Vec::new();
            let flush = |bs: std::ops::Range<usize>, rs: &[usize], kids: &mut Vec<Vec<u8>>, st: &mut MergeSt| -> Result<(), String> {
                if bs.len() == rs.len() {
                    for (bi, ri) in bs.zip(rs) {
                        let p = child_path(path, o.kind, bi);
                        kids.push(self.merge_node(oc[bi], bc[bi], rc[*ri], depth + 1, &p, st)?);
                    }
                } else {
                    for bi in bs {
                        if masked_key(oc[bi], ob) != masked_key(bc[bi], bb) {
                            return Err("나눔·합침 자리의 문단이 잠김".into());
                        }
                    }
                    for ri in rs {
                        kids.push(rb[span(rc[*ri])].to_vec());
                    }
                }
                Ok(())
            };
            for (ri, m) in al.iter().enumerate() {
                match m {
                    None => seg.push(ri),
                    Some(bi) => {
                        flush(bpos..*bi, &seg, &mut kids, st)?;
                        seg.clear();
                        let p = child_path(path, o.kind, *bi);
                        kids.push(self.merge_node(oc[*bi], bc[*bi], rc[ri], depth + 1, &p, st)?);
                        bpos = bi + 1;
                    }
                }
            }
            flush(bpos..bc.len(), &seg, &mut kids, st)?;
        } else {
            let same = |x: &Node, y: &Node| {
                x.child_count() == y.child_count()
                    && x.children().zip(y.children()).all(|(p, q)| p.kind == q.kind && p.label == q.label)
            };
            if !same(o, b) || !same(b, r) {
                return Err(format!("자식 모양 다름: {ctx}"));
            }
            for (ci, ((oc, bc), rc)) in o.children().zip(b.children()).zip(r.children()).enumerate() {
                let p = child_path(path, o.kind, ci);
                let d = if oc.kind == Kind::Para { depth + 1 } else { depth };
                kids.push(self.merge_node(oc, bc, rc, d, &p, st)?);
            }
        }
        if side == OwnSide::Graft {
            st.grafted += 1;
        }
        // 짜 맞추기
        let (tmpl, tb) = match side {
            OwnSide::R => (r, rb),
            _ => (o, ob),
        };
        let mut out = Vec::new();
        let mut own_i = 0usize;
        let mut kid = kids.into_iter();
        let list = o.kind == Kind::List;
        for item in &tmpl.items {
            match item {
                Item::Own(range) => {
                    let mine = &tb[range.clone()];
                    match side {
                        OwnSide::Graft => out.extend(graft_rec(mine, rrec[own_i])),
                        OwnSide::PatchO => out.extend_from_slice(&patched[own_i]),
                        _ => out.extend_from_slice(mine),
                    }
                    own_i += 1;
                }
                Item::Child(_) if !list => out.extend(kid.next().ok_or("자식 수")?),
                Item::Child(_) => {}
            }
        }
        if list {
            for k in kid {
                out.extend(k);
            }
        }
        Ok(out)
    }
}

/// 줄 배치 이식(레코드 하나): PARA_LINE_SEG는 R1 것, PARA_HEADER는 줄 수(16..18)만 R1 것.
fn graft_rec(o: &[u8], r: &[u8]) -> Vec<u8> {
    let (Ok(x), Ok(y)) = (parse_recs(o), parse_recs(r)) else { return o.to_vec() };
    let (x, y) = (x[0], y[0]);
    if x.tag == TAG_PARA_LINE_SEG {
        return r.to_vec();
    }
    if x.tag == TAG_PARA_HEADER && x.end - x.body >= 18 && x.end - x.body == y.end - y.body {
        let mut v = o.to_vec();
        v[x.body + 16..x.body + 18].copy_from_slice(&r[y.body + 16..y.body + 18]);
        return v;
    }
    o.to_vec()
}

fn child_path(path: &Path3, parent: Kind, ci: usize) -> Path3 {
    let mut p = path.clone();
    push_step(parent, ci, &mut p);
    p
}

/// O·R0'·R1 단위 열 → 병합한 단위(고친 단위 하나만 단위 안 병합). 그 밖 단위는 R1 것을 그대로 둔다(제품 병합이 정한다).
struct UnitMerge {
    bytes: Vec<u8>,
    st: MergeSt,
}

fn tri_merge_unit(ou: &[u8], bu: &[u8], ru: &[u8], edited: &Path3, pol: u8) -> Result<UnitMerge, String> {
    let (o, b, r) = (hwp_tree(ou).ok_or("나무 O")?, hwp_tree(bu).ok_or("나무 R0'")?, hwp_tree(ru).ok_or("나무 R1")?);
    let t = Tri { ob: ou, bb: bu, rb: ru, edited: edited.clone(), pol };
    let mut st = MergeSt::default();
    let bytes = t.merge_node(&o, &b, &r, 0, &Vec::new(), &mut st).map_err(|e| {
        let d: Vec<String> = st.deps.iter().filter(|d| d.contains("거절")).cloned().collect();
        format!("{e} | {}", d.join(" ; "))
    })?;
    Ok(UnitMerge { bytes, st })
}

/// CFB에서 스트림 하나를 바꾼 사본(압축이면 묶어서).
fn replace_stream(file: &[u8], name: &str, plain_body: &[u8], comp: bool) -> Vec<u8> {
    use std::io::Write;
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(file.to_vec())).unwrap();
    let data = if comp { bitgeul_core::preserve::records::deflate(plain_body) } else { plain_body.to_vec() };
    let mut s = c.create_stream(name).unwrap();
    s.write_all(&data).unwrap();
    drop(s);
    c.flush().unwrap();
    c.into_inner().into_inner()
}

/// 칸 길(나무 길) → TextPos. rhwp 모형과 나무 모양(컨트롤·칸·문단 수)이 맞을 때만.
fn text_pos(core: &rhwp::DocumentCore, sec: usize, para: usize, tree: &Node, path: &Path3) -> Result<(TextPos, usize), String> {
    let mut p: &Paragraph = core.document().sections.get(sec).and_then(|s| s.paragraphs.get(para)).ok_or("모형: 문단 없음")?;
    let mut n = tree;
    let mut steps = Vec::new();
    for (c, l, q) in path {
        if p.controls.len() != n.child_count() {
            return Err("모형: 컨트롤 수가 나무와 다름".into());
        }
        let Some(Control::Table(t)) = p.controls.get(*c) else { return Err("모형: 표가 아님".into()) };
        let ctrl = n.children().nth(*c).ok_or("나무 컨트롤")?;
        if ctrl.label.trim() != "tbl" {
            return Err("나무: 표가 아님".into());
        }
        if ctrl.child_count() != t.cells.len() {
            return Err(format!("모형: 칸 수가 나무 목록 수와 다름(목록{:+})", ctrl.child_count() as i64 - t.cells.len() as i64));
        }
        let list = ctrl.children().nth(*l).ok_or("나무 목록")?;
        let cell = t.cells.get(*l).ok_or("모형 칸")?;
        if list.child_count() != cell.paragraphs.len() {
            return Err("모형: 칸 문단 수가 나무와 다름".into());
        }
        p = cell.paragraphs.get(*q).ok_or("모형 칸 문단")?;
        n = list.children().nth(*q).ok_or("나무 문단")?;
        steps.push(CellStep { control: *c as u32, cell: *l as u32, para: *q as u32 });
    }
    let len = p.text.chars().count();
    Ok((TextPos { section: sec as u32, para: para as u32, offset: 0, cell: steps }, len))
}

#[derive(Clone, Copy, Debug)]
enum Scen {
    Short,
    Long,
    Split,
}

const LONG: &str = "가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차";

/// 시도 하나 결과(한 줄): 시나리오, 결과 갈래, 세부.
fn trial(o: &[u8], sec: usize, para: usize, path: &Path3, scen: Scen, out: &mut Vec<String>) -> Result<(), String> {
    let mut e = DocEngine::open(o).map_err(|_| "열기")?;
    e.keep_r0_for_test();
    e.force_skip_locks_for_test();
    let base = e.ensure_base_for_test().map_err(|_| "기준")?;
    let r0 = e.r0_for_test().ok_or("R0'")?.to_vec();
    let os = cfb_streams(o).map_err(|_| "cfb")?;
    let co = compressed(&os).map_err(|_| "cfb")?;
    let names = section_names(&os).map_err(|_| "구역")?;
    let name = names.get(sec).ok_or("구역")?.clone();
    let ob = plain(&os, &name, co).map_err(|_| "풀기")?;
    let ouu = units(&parse_recs(&ob).map_err(|_| "레코드")?);
    let tree = hwp_tree(&ob[ouu[para].start..ouu[para].end]).ok_or("나무")?;
    let (mut pos, len) = text_pos(e.core_for_test(), sec, para, &tree, path)?;
    // 실제 제품 잠금 검사는 지금 이 단위를 막는다(최상위 문단 단위).
    let product_locked = base.is_locked(sec as u32, para as u32);
    let cmd = match scen {
        Scen::Short => {
            pos.offset = len as u32;
            EditCmd::InsertText { at: pos, text: "가나".into() }
        }
        Scen::Long => {
            pos.offset = len as u32;
            EditCmd::InsertText { at: pos, text: LONG.into() }
        }
        Scen::Split => {
            pos.offset = (len / 2) as u32;
            EditCmd::SplitParagraph { at: pos }
        }
    };
    e.apply(&[cmd], 0).map_err(|x| format!("편집 거절 {:?}", x.code))?;
    let snap = e.export_for_save().map_err(|_| "내보내기")?;
    drop(e);
    let r1 = snap.r1.clone();
    let rs = cfb_streams(&r1).map_err(|_| "cfb R1")?;
    let cr = compressed(&rs).map_err(|_| "cfb")?;
    let rbs = plain(&rs, &name, cr).map_err(|_| "R1 구역")?;
    let b0 = cfb_streams(&r0).map_err(|_| "cfb")?;
    let bbs = plain(&b0, &name, compressed(&b0).map_err(|_| "cfb")?).map_err(|_| "R0' 구역")?;
    let ru = units(&parse_recs(&rbs).map_err(|_| "레코드")?);
    let bu = units(&parse_recs(&bbs).map_err(|_| "레코드")?);
    if ru.len() != bu.len() {
        return Err("R1 단위 수가 R0'와 다름(칸 편집인데)".into());
    }
    // 물음 4: 고친 단위 밖에서 R0'→R1이 바뀐 단위.
    for i in 0..bu.len() {
        if i == para {
            continue;
        }
        let (x, y) = (&bbs[bu[i].start..bu[i].end], &rbs[ru[i].start..ru[i].end]);
        if x != y {
            let hx = bitgeul_core::preserve::records::unit_hash(x).map_err(|_| "해시")?;
            let hy = bitgeul_core::preserve::records::unit_hash(y).map_err(|_| "해시")?;
            let what = if hx.masked == hy.masked { "줄 배치만" } else { "내용" };
            out.push(format!("dep\t{scen:?}\t다른 단위\t{what}\t-"));
        }
    }
    let ou = &ob[ouu[para].start..ouu[para].end];
    let bun = &bbs[bu[para].start..bu[para].end];
    let run = &rbs[ru[para].start..ru[para].end];
    for pn in [0u8, 1, 2] {
        let pol = ["엄격", "필드", "필드+O둠"][pn as usize];
        let um = match tri_merge_unit(ou, bun, run, path, pn) {
            Ok(u) => u,
            Err(e) => {
                out.push(format!("res\t{scen:?}\t{pol}\t병합 거절\t{e}"));
                continue;
            }
        };
        let done = check_merged(o, &os, co, &name, &ob, &ouu, para, path, &r1, &rbs, &ru, cr, &um, &base, &snap, sec)?;
        if pn == 0 {
            for d in &um.st.deps {
                out.push(format!("dep\t{scen:?}\t{d}"));
            }
        }
        out.push(format!("res\t{scen:?}\t{pol}\t{done}\t제품잠김={product_locked}"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_merged(
    _o: &[u8],
    os: &BTreeMap<String, Vec<u8>>,
    co: bool,
    name: &str,
    ob: &[u8],
    ouu: &[bitgeul_core::preserve::records::Unit],
    para: usize,
    path: &Path3,
    r1: &[u8],
    rbs: &[u8],
    ru: &[bitgeul_core::preserve::records::Unit],
    cr: bool,
    um: &UnitMerge,
    base: &PreserveBase,
    snap: &bitgeul_core::engine::SaveSnapshot,
    sec: usize,
) -> Result<String, String> {
    let ou = &ob[ouu[para].start..ouu[para].end];
    // R1' = R1에서 그 단위를 병합한 단위로 바꾼 것. 기준에서 그 단위를 잠기지 않은 것으로 보면 제품 병합이 R1' 단위를 그대로 쓴다.
    let mut new_sec = rbs[..ru[para].start].to_vec();
    new_sec.extend(&um.bytes);
    new_sec.extend(&rbs[ru[para].end..]);
    let r1p = replace_stream(r1, name, &new_sec, cr);
    let mut b2: PreserveBase = base.clone();
    b2.locked[sec][para] = false;
    let merged = match bitgeul_core::preserve::merge(&b2, &r1p, &snap.journal, &Default::default()) {
        Ok((m, _)) => m,
        Err(e) => return Ok(format!("제품 병합 거절\t{e}")),
    };
    // (가)(나)와 쪽 수.
    let v = bitgeul_core::preserve::verify(&merged, r1, &snap.text);
    let (ga, na, pages) = match v {
        Ok(_) => ("열림", "같음", "쪽 수 같음"),
        Err(bitgeul_core::preserve::VerifyFailure::DoesNotOpen) => ("안 열림", "-", "-"),
        Err(bitgeul_core::preserve::VerifyFailure::Text { .. }) => ("열림", "다름", "-"),
        Err(bitgeul_core::preserve::VerifyFailure::PageCount { .. }) => ("열림", "같음", "쪽 수 다름"),
    };
    // (다) O와 바이트 비교: 다른 스트림, 다른 단위, 그 단위 안 고친 문단 밖.
    let ms = cfb_streams(&merged).map_err(|_| "cfb 결과")?;
    let mut outside: Vec<String> = Vec::new();
    for (n, v) in os {
        if n == name {
            continue;
        }
        if ms.get(n) != Some(v) {
            outside.push(format!("스트림 {}", if n == "/DocInfo" { "DocInfo" } else if n.starts_with("/BodyText") { "다른 구역" } else { "그 밖" }));
        }
    }
    if ms.keys().any(|k| !os.contains_key(k)) {
        outside.push("새 스트림".into());
    }
    let mb = plain(&ms, name, co).map_err(|_| "결과 구역")?;
    let mu = units(&parse_recs(&mb).map_err(|_| "결과 레코드")?);
    if mu.len() != ouu.len() {
        outside.push("단위 수".into());
    } else {
        for i in 0..mu.len() {
            if i == para {
                continue;
            }
            let (x, y) = (&ob[ouu[i].start..ouu[i].end], &mb[mu[i].start..mu[i].end]);
            if x != y {
                let hx = bitgeul_core::preserve::records::unit_hash(x).map_err(|_| "해시")?;
                let hy = bitgeul_core::preserve::records::unit_hash(y).map_err(|_| "해시")?;
                outside.push(if hx.masked == hy.masked { "다른 단위 줄 배치(이식)".into() } else { "다른 단위 내용".into() });
            }
        }
        let mt = hwp_tree(&mb[mu[para].start..mu[para].end]).ok_or("결과 나무")?;
        let ot = hwp_tree(ou).ok_or("O 나무")?;
        diff_outside(&ot, ou, &mt, &mb[mu[para].start..mu[para].end], 0, &Vec::new(), path, &mut outside);
    }
    outside.sort();
    outside.dedup();
    let da = if outside.is_empty() { "밖 같음".to_string() } else { format!("밖 다름: {}", outside.join(" ; ")) };
    Ok(format!(
        "{ga}/{na}/{pages}\t{da}\t이식{}\tO둠{}\t필드{}",
        um.st.grafted,
        um.st.layout_kept_o,
        um.st.patched.len()
    ))
}

/// O 나무와 결과 나무를 견주어 고친 문단(과 나누기로 생긴 문단) 밖의 자기 부분 차이를 적는다.
#[allow(clippy::too_many_arguments)]
fn diff_outside(o: &Node, ob: &[u8], m: &Node, mb: &[u8], depth: usize, path: &Path3, edited: &Path3, out: &mut Vec<String>) {
    let ctx = ctx_of(o, depth);
    let is_edited = o.kind == Kind::Para && path == edited;
    let (orec, mrec) = (own_recs(o, ob), own_recs(m, mb));
    if !is_edited && orec != mrec {
        out.extend(own_field_diffs(&ctx, &orec, &mrec));
    }
    let (oc, mc): (Vec<&Node>, Vec<&Node>) = (o.children().collect(), m.children().collect());
    if oc.len() == mc.len() {
        for (ci, (x, y)) in oc.iter().zip(&mc).enumerate() {
            let p = child_path(path, o.kind, ci);
            let d = if x.kind == Kind::Para { depth + 1 } else { depth };
            diff_outside(x, ob, y, mb, d, &p, edited, out);
        }
    } else if o.kind == Kind::List {
        // 나누기: 줄 배치를 가린 열쇠로 맞춘 뒤, 짝 없는 O 문단은 고친 문단뿐이어야 한다.
        let ok: Vec<Vec<u8>> = oc.iter().map(|n| masked_key(n, ob)).collect();
        let mk: Vec<Vec<u8>> = mc.iter().map(|n| masked_key(n, mb)).collect();
        let n = path.len();
        let edited_here = n > 0
            && edited.len() == n
            && edited[..n - 1] == path[..n - 1]
            && edited[n - 1].0 == path[n - 1].0
            && edited[n - 1].1 == path[n - 1].1;
        let Some(al) = bitgeul_core::preserve::records::align(&ok, &mk, 4_000_000) else {
            out.push(format!("{ctx}\t맞추기 못함"));
            return;
        };
        let mut used = vec![false; oc.len()];
        for (mi, m) in al.iter().enumerate() {
            if let Some(oi) = m {
                used[*oi] = true;
                let p = child_path(path, o.kind, *oi);
                diff_outside(oc[*oi], ob, mc[mi], mb, depth + 1, &p, edited, out);
            }
        }
        let lost: Vec<usize> = (0..oc.len()).filter(|i| !used[*i]).collect();
        let is_target = edited_here && lost.iter().all(|i| edited.last().map(|e| e.2) == Some(*i));
        if !is_target {
            out.push(format!("{ctx}\t문단 수 {}→{}(고친 자리 밖)", oc.len(), mc.len()));
        }
    } else {
        out.push(format!("{ctx}\t자식 수 {}→{}", oc.len(), mc.len()));
    }
}

/// 문서 하나: 풀리는 칸 문단을 골라(최대 3, 서로 다른 단위 먼저) 세 시나리오를 돌린다.
fn trials_doc(o: Vec<u8>, per_doc: usize) -> Vec<String> {
    let mut out = Vec::new();
    let (_e, base, r0) = match engine_with_base(&o) {
        Ok(x) => x,
        Err(w) => {
            out.push(format!("skip\t{w}"));
            return out;
        }
    };
    drop(_e);
    let (Ok(os), Ok(rs)) = (cfb_streams(&o), cfb_streams(&r0)) else { return out };
    let (Ok(co), Ok(cr)) = (compressed(&os), compressed(&rs)) else { return out };
    let Ok(names) = section_names(&os) else { return out };
    let mut picks: Vec<(usize, usize, Path3, bool)> = Vec::new();
    for (k, name) in names.iter().enumerate() {
        let (Ok(ob), Ok(bb)) = (plain(&os, name, co), plain(&rs, name, cr)) else { continue };
        let (Ok(orr), Ok(brr)) = (parse_recs(&ob), parse_recs(&bb)) else { continue };
        let (uo, ub) = (units(&orr), units(&brr));
        let n = base.paras.get(k).copied().unwrap_or(0);
        for i in 0..n.min(uo.len()).min(ub.len()) {
            if !base.locked[k][i] {
                continue;
            }
            let (ou, bu) = (&ob[uo[i].start..uo[i].end], &bb[ub[i].start..ub[i].end]);
            let (Some(ot), Some(bt)) = (hwp_tree(ou), hwp_tree(bu)) else { continue };
            let mut uc = UnitCmp::default();
            HwpCmp { ob: ou, bb: bu }.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc);
            let mut first = true;
            for p in uc.paras.iter().filter(|p| p.editable && p.place == ParaPlace::Cell) {
                picks.push((k, i, p.path.clone(), first));
                first = false;
            }
        }
    }
    // 서로 다른 단위의 첫 칸 문단을 먼저, 모자라면 나머지.
    let mut chosen: Vec<(usize, usize, Path3)> = picks.iter().filter(|p| p.3).take(per_doc).map(|p| (p.0, p.1, p.2.clone())).collect();
    for p in picks.iter().filter(|p| !p.3) {
        if chosen.len() >= per_doc {
            break;
        }
        chosen.push((p.0, p.1, p.2.clone()));
    }
    out.push(format!("picks\t{}\t{}", picks.len(), chosen.len()));
    for (k, i, path) in chosen {
        for scen in [Scen::Short, Scen::Long, Scen::Split] {
            if let Err(e) = trial(&o, k, i, &path, scen, &mut out) {
                out.push(format!("res\t{scen:?}\t시도 못함\t{e}"));
            }
        }
    }
    out
}

#[test]
#[ignore = "물음 3·4(hwp): 표본 전체 release"]
fn hwp_unlock_trials() {
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let per_doc = env_usize("BITGEUL_SPIKE_PER_DOC").unwrap_or(3);
    let only: Option<usize> = env_usize("BITGEUL_SPIKE_ONLY");
    let mut lines: Vec<String> = Vec::new();
    for (i, p) in corpus("hwp") {
        if only.is_some_and(|x| x != i) {
            continue;
        }
        if skipped(i) {
            lines.push(format!("{i}\terr\t시간 초과(알려진 느린 표본, 건너뜀)"));
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        match with_timeout(secs, move || trials_doc(bytes, per_doc)) {
            Err(w) => lines.push(format!("{i}\terr\t{w}")),
            Ok(v) => lines.extend(v.into_iter().map(|l| format!("{i}\t{l}"))),
        }
        if i % 50 == 0 {
            eprintln!("hwp #{i}");
        }
    }
    lines.push("끝".into());
    std::fs::write(out_path("hwp-q34"), lines.join("\n") + "\n").expect("쓰기");
}

#[test]
#[ignore = "물음 3 시험 문서: testkit 표 문서의 칸 편집이 단위 안 병합으로 원본 밖을 지키는가"]
fn fixture_trial() {
    use bitgeul_core::testkit::{edit_fixture, EditFixture};
    let o = edit_fixture(EditFixture::Table);
    let mut out = Vec::new();
    for path in [vec![(0usize, 0usize, 0usize)], vec![(0, 1, 0)], vec![(0, 0, 1), (0, 0, 0)]] {
        for scen in [Scen::Short, Scen::Long, Scen::Split] {
            if let Err(e) = trial(&o, 0, 1, &path, scen, &mut out) {
                out.push(format!("res\t{scen:?}\t시도 못함\t{e}"));
            }
        }
    }
    for l in &out {
        eprintln!("{l}");
    }
}

// ---------- hwpx 나무와 물음 1·2 ----------

use bitgeul_core::preserve::hwpx::{norm_tokens, section_paths, section_prefix, tok_eq, top_units, Tok};

#[derive(Clone, Copy, PartialEq, Debug)]
enum TK {
    Open,
    Close,
    Empty,
}

#[derive(Clone, Copy, Debug)]
struct XTag {
    start: usize,
    end: usize,
    kind: TK,
    name: (usize, usize),
}

fn find_at(x: &str, from: usize, pat: &str) -> Option<usize> {
    x.get(from..)?.find(pat).map(|p| p + from)
}

/// 아주 작은 태그 훑기(주석·CDATA·처리 지시는 건너뜀, 따옴표 안 `>`는 무시).
fn xscan(x: &str) -> Option<Vec<XTag>> {
    let b = x.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = find_at(x, i, "<") {
        if x[p..].starts_with("<!--") {
            i = find_at(x, p, "-->")? + 3;
            continue;
        }
        if x[p..].starts_with("<![CDATA[") {
            i = find_at(x, p, "]]>")? + 3;
            continue;
        }
        if x[p..].starts_with("<?") {
            i = find_at(x, p, "?>")? + 2;
            continue;
        }
        if x[p..].starts_with("<!") {
            i = find_at(x, p, ">")? + 1;
            continue;
        }
        let mut j = p + 1;
        let mut q: Option<u8> = None;
        while j < b.len() {
            let c = b[j];
            match q {
                Some(qq) if c == qq => q = None,
                Some(_) => {}
                None if c == b'"' || c == b'\'' => q = Some(c),
                None if c == b'>' => break,
                None => {}
            }
            j += 1;
        }
        if j >= b.len() {
            return None;
        }
        let end = j + 1;
        let (kind, ns) = if b[p + 1] == b'/' {
            (TK::Close, p + 2)
        } else if b[j - 1] == b'/' {
            (TK::Empty, p + 1)
        } else {
            (TK::Open, p + 1)
        };
        let mut ne = ns;
        while ne < j && !b[ne].is_ascii_whitespace() && b[ne] != b'/' && b[ne] != b'>' {
            ne += 1;
        }
        out.push(XTag { start: p, end, kind, name: (ns, ne) });
        i = end;
    }
    Some(out)
}

fn lname<'a>(x: &'a str, t: &XTag) -> &'a str {
    let n = &x[t.name.0..t.name.1];
    n.rsplit(':').next().unwrap_or(n)
}

/// 문단 안에서 구멍(자식 컨트롤)으로 떼는 요소.
const HOLES: &[&str] = &[
    "tbl", "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole",
    "chart", "textart", "video", "ctrl", "secPr",
];

struct XParser<'a> {
    x: &'a str,
    t: Vec<XTag>,
    m: Vec<usize>,
}

impl<'a> XParser<'a> {
    fn new(x: &'a str) -> Option<Self> {
        let t = xscan(x)?;
        let mut m = vec![usize::MAX; t.len()];
        let mut st: Vec<usize> = Vec::new();
        for (i, tg) in t.iter().enumerate() {
            match tg.kind {
                TK::Open => st.push(i),
                TK::Close => {
                    let o = st.pop()?;
                    if lname(x, &t[o]) != lname(x, tg) {
                        return None;
                    }
                    m[o] = i;
                    m[i] = o;
                }
                TK::Empty => m[i] = i,
            }
        }
        st.is_empty().then_some(XParser { x, t, m })
    }

    fn end_of(&self, i: usize) -> usize {
        self.t[self.m[i]].end
    }

    fn para(&self, i: usize, in_cell: bool) -> Option<Node> {
        let e = self.m[i];
        let mut items = Vec::new();
        let mut own = self.t[i].start;
        let mut j = i + 1;
        while j < e {
            let tg = self.t[j];
            let n = lname(self.x, &tg);
            if tg.kind != TK::Close && HOLES.contains(&n) {
                items.push(Item::Own(own..tg.start));
                items.push(Item::Child(self.ctrl(j, in_cell)?));
                own = self.end_of(j);
                j = self.m[j] + 1;
                continue;
            }
            if n == "subList" || n == "p" {
                return None;
            }
            j += 1;
        }
        items.push(Item::Own(own..self.t[e].end));
        Some(Node { kind: Kind::Para, label: String::new(), items, in_cell })
    }

    fn ctrl(&self, i: usize, in_cell: bool) -> Option<Node> {
        let label = lname(self.x, &self.t[i]).to_string();
        let cell = in_cell || label == "tbl";
        let e = self.m[i];
        let mut items = Vec::new();
        let mut own = self.t[i].start;
        let mut j = i + 1;
        while j < e {
            let tg = self.t[j];
            if tg.kind != TK::Close && lname(self.x, &tg) == "subList" {
                items.push(Item::Own(own..tg.start));
                items.push(Item::Child(self.list(j, cell)?));
                own = self.end_of(j);
                j = self.m[j] + 1;
                continue;
            }
            if lname(self.x, &tg) == "p" {
                return None;
            }
            j += 1;
        }
        items.push(Item::Own(own..self.t[e].end));
        Some(Node { kind: Kind::Ctrl, label, items, in_cell })
    }

    fn list(&self, i: usize, in_cell: bool) -> Option<Node> {
        let e = self.m[i];
        let mut items = Vec::new();
        let mut own = self.t[i].start;
        let mut j = i + 1;
        while j < e {
            let tg = self.t[j];
            if tg.kind != TK::Close && lname(self.x, &tg) == "p" {
                items.push(Item::Own(own..tg.start));
                items.push(Item::Child(self.para(j, in_cell)?));
                own = self.end_of(j);
                j = self.m[j] + 1;
                continue;
            }
            j += 1;
        }
        items.push(Item::Own(own..self.t[e].end));
        Some(Node { kind: Kind::List, label: String::new(), items, in_cell })
    }
}

fn hwpx_tree(u: &str) -> Option<Node> {
    let p = XParser::new(u)?;
    let first = p.t.iter().position(|t| t.kind != TK::Close && lname(u, t) == "p")?;
    p.para(first, false)
}

/// 자기 부분 글(자식은 `<_구멍_이름/>`으로 바꿈).
fn xown_str(n: &Node, x: &str) -> String {
    let mut s = String::new();
    for it in &n.items {
        match it {
            Item::Own(r) => s.push_str(&x[r.clone()]),
            Item::Child(_) if n.kind == Kind::List => {}
            Item::Child(c) => s.push_str(&format!("<_h_{} />", c.label)),
        }
    }
    s
}

fn xown_toks(n: &Node, x: &str) -> Option<Vec<Tok>> {
    let mut v = norm_tokens(&xown_str(n, x)).ok()?;
    for t in v.iter_mut() {
        if let Tok::Open(_, a) = t {
            for (k, val) in a.iter_mut() {
                if k == "binaryItemIDRef" {
                    val.clear();
                }
            }
        }
    }
    Some(v)
}

fn toks_eq(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tok_eq(x, y))
}

fn tok_chars(v: &[Tok]) -> usize {
    v.iter().map(|t| if let Tok::Text(s) = t { s.chars().count() } else { 0 }).sum()
}

struct TW<'a>(&'a Tok);
impl PartialEq for TW<'_> {
    fn eq(&self, o: &Self) -> bool {
        tok_eq(self.0, o.0)
    }
}

fn val_class(a: &str, b: &str) -> &'static str {
    let ia = a.parse::<i64>();
    let ib = b.parse::<i64>();
    match (ia, ib) {
        (Ok(x), Ok(y)) => {
            if (x as u32 as i64 == y as u32 as i64) && (x < 0 || y < 0) {
                "수: 부호 표기만 다름(u32↔i32)"
            } else if y == 0 {
                "수: R0'가 0"
            } else if x == 0 {
                "수: O가 0"
            } else {
                "수: 그 밖"
            }
        }
        _ => {
            if a.trim() == b.trim() {
                "글: 앞뒤 빈칸만"
            } else {
                "글: 다름"
            }
        }
    }
}

/// O·R0' 자기 토큰 차이 → 열쇠.
fn xdiff(ctx: &str, o: &[Tok], b: &[Tok], keys: &mut BTreeMap<String, usize>) {
    let ow: Vec<TW> = o.iter().map(TW).collect();
    let bw: Vec<TW> = b.iter().map(TW).collect();
    let Some(al) = bitgeul_core::preserve::records::align(&ow, &bw, 8_000_000) else {
        *keys.entry(format!("{ctx}\t-\t맞추기 못함(큼)")).or_default() += 1;
        return;
    };
    // 짝 없는 토큰을 모아 요소 이름으로 차례대로 짝짓는다(자리가 바뀐 요소도 짝이 된다).
    let mut used_o = vec![false; o.len()];
    for m in al.iter().flatten() {
        used_o[*m] = true;
    }
    let og: Vec<&Tok> = o.iter().zip(&used_o).filter(|(_, u)| !**u).map(|(t, _)| t).collect();
    let bg: Vec<&Tok> = b.iter().zip(&al).filter(|(_, m)| m.is_none()).map(|(t, _)| t).collect();
    let mut local = BTreeMap::new();
    gap_diff(ctx, &og, &bg, &mut local);
    if local.is_empty() {
        local.insert(format!("{ctx}\t-\t요소 차례·중첩만 다름"), 1);
    }
    for (k, v) in local {
        *keys.entry(k).or_default() += v;
    }
}

fn gap_diff(ctx: &str, og: &[&Tok], bg: &[&Tok], keys: &mut BTreeMap<String, usize>) {
    let mut bo: BTreeMap<&str, Vec<&Vec<(String, String)>>> = BTreeMap::new();
    for t in bg {
        if let Tok::Open(n, a) = t {
            bo.entry(n.as_str()).or_default().push(a);
        }
    }
    let mut used: BTreeMap<&str, usize> = BTreeMap::new();
    let mut add = |k: String| *keys.entry(k).or_default() += 1;
    for t in og {
        match t {
            Tok::Open(n, a) => {
                let u = used.entry(n.as_str()).or_default();
                match bo.get(n.as_str()).and_then(|v| v.get(*u)) {
                    Some(b) => {
                        *u += 1;
                        for (k, v) in a {
                            match b.iter().find(|(k2, _)| k2 == k) {
                                None => add(format!("{ctx}\t{n}@{k}\tR0'에서 빠짐")),
                                Some((_, v2)) => {
                                    let same = tok_eq(&Tok::Open(n.clone(), vec![(k.clone(), v.clone())]), &Tok::Open(n.clone(), vec![(k.clone(), v2.clone())]));
                                    if !same {
                                        add(format!("{ctx}\t{n}@{k}\t값 다름({})", val_class(v, v2)));
                                    }
                                }
                            }
                        }
                        for (k, _) in b.iter() {
                            if !a.iter().any(|(k2, _)| k2 == k) {
                                add(format!("{ctx}\t{n}@{k}\tR0'에 더해짐"));
                            }
                        }
                    }
                    None => add(format!("{ctx}\t{n}\t요소가 O에만")),
                }
            }
            Tok::Text(_) => add(format!("{ctx}\t글\t다름")),
            Tok::Close(_) => {}
        }
    }
    for (n, v) in &bo {
        let u = used.get(n).copied().unwrap_or(0);
        for _ in u..v.len() {
            add(format!("{ctx}\t{n}\t요소가 R0'에만"));
        }
    }
    if og.iter().all(|t| !matches!(t, Tok::Text(_))) && bg.iter().any(|t| matches!(t, Tok::Text(_))) {
        add(format!("{ctx}\t글\tR0'에만"));
    }
}

struct XCmp<'a> {
    ox: &'a str,
    bx: &'a str,
}

impl XCmp<'_> {
    fn walk(&self, o: &Node, b: &Node, depth: usize, path: &mut Path3, ok: bool, out: &mut UnitCmp) {
        let ctx = ctx_of(o, depth);
        let (ot, bt) = (xown_toks(o, self.ox), xown_toks(b, self.bx));
        let own_eq = match (&ot, &bt) {
            (Some(x), Some(y)) => toks_eq(x, y),
            _ => false,
        };
        if !own_eq {
            match (&ot, &bt) {
                (Some(x), Some(y)) => xdiff(&ctx, x, y, &mut out.keys),
                _ => *out.keys.entry(format!("{ctx}\t-\t토큰 못 만듦")).or_default() += 1,
            }
        }
        if o.kind == Kind::Para {
            out.paras.push(ParaInfo {
                place: place(o, depth),
                chars: ot.as_deref().map(tok_chars).unwrap_or(0),
                editable: ok && own_eq,
                path: path.clone(),
                has_ctrl: o.child_count() > 0,
                tab_only: false,
            });
        }
        let same_shape = o.child_count() == b.child_count()
            && o.children().zip(b.children()).all(|(x, y)| x.kind == y.kind && x.label == y.label);
        if !same_shape {
            *out.keys.entry(format!("{ctx}\t-\t자식 모양 다름")).or_default() += 1;
        }
        let ok = ok && same_shape;
        for (ci, (oc, bc)) in o.children().zip(b.children()).enumerate() {
            let saved = path.clone();
            push_step(o.kind, ci, path);
            let d = if oc.kind == Kind::Para { depth + 1 } else { depth };
            self.walk(oc, bc, d, path, ok, out);
            *path = saved;
        }
        if !same_shape {
            for (ci, oc) in o.children().enumerate().skip(b.child_count()) {
                let mut p = path.clone();
                push_step(o.kind, ci, &mut p);
                xcollect(oc, self.ox, depth + usize::from(oc.kind == Kind::Para), false, &mut out.paras);
            }
        }
    }
}

fn xcollect(n: &Node, x: &str, depth: usize, editable: bool, out: &mut Vec<ParaInfo>) {
    if n.kind == Kind::Para {
        out.push(ParaInfo {
            place: place(n, depth),
            chars: xown_toks(n, x).as_deref().map(tok_chars).unwrap_or(0),
            editable,
            path: Vec::new(),
            has_ctrl: n.child_count() > 0,
            tab_only: false,
        });
    }
    for c in n.children() {
        let d = if c.kind == Kind::Para { depth + 1 } else { depth };
        xcollect(c, x, d, editable, out);
    }
}

const XOBJECTS: &[&str] = &[
    "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole", "chart",
    "textart", "video",
];

fn hwpx_kind(u: &str) -> usize {
    let Some(t) = xscan(u) else { return 2 };
    let names: Vec<&str> = t.iter().filter(|x| x.kind != TK::Close).map(|x| lname(u, x)).collect();
    if names.contains(&"tbl") {
        0
    } else if names.iter().any(|n| XOBJECTS.contains(n)) {
        1
    } else {
        2
    }
}

fn zip_text(b: &[u8], path: &str) -> Option<String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).ok()?;
    let mut s = String::new();
    z.by_name(path.trim_start_matches('/')).ok()?.read_to_string(&mut s).ok()?;
    Some(s)
}

fn measure_hwpx(o: Vec<u8>) -> HwpOutcome {
    let (_e, base, r0) = match engine_with_base(&o) {
        Ok(x) => x,
        Err("기준 못 만듦") => return HwpOutcome::ViewOnly("기준 못 만듦"),
        Err(w) => return HwpOutcome::Skip(w),
    };
    drop(_e);
    let (Ok(op), Ok(rp)) = (section_paths(&o), section_paths(&r0)) else { return HwpOutcome::Skip("구역 경로") };
    let mut st = DocStat {
        kinds: [KindCount::default(); KIND_N],
        cell_chars: (0, 0, 0),
        paras: (0, 0, 0),
        tab_only: (0, 0),
        keys: BTreeMap::new(),
        offs: BTreeMap::new(),
        why: BTreeMap::new(),
    };
    for (k, (opath, rpath)) in op.iter().zip(&rp).enumerate() {
        let (Some(ox), Some(rx)) = (zip_text(&o, opath), zip_text(&r0, rpath)) else { return HwpOutcome::Skip("구역 읽기") };
        let (Ok(opf), Ok(rpf)) = (section_prefix(&ox), section_prefix(&rx)) else { return HwpOutcome::Skip("접두어") };
        let (Ok(uo), Ok(ub)) = (top_units(&ox, &opf), top_units(&rx, &rpf)) else { return HwpOutcome::Skip("단위") };
        let n = base.paras.get(k).copied().unwrap_or(0);
        for i in 0..n.min(uo.len()).min(ub.len()) {
            let (ou, bu) = (&ox[uo[i].clone()], &rx[ub[i].clone()]);
            let kind = hwpx_kind(ou);
            let kc = &mut st.kinds[kind];
            kc.units += 1;
            let locked = base.locked[k][i];
            let Some(ot) = hwpx_tree(ou) else {
                *st.why.entry("O 나무 못 만듦".into()).or_default() += usize::from(locked);
                if locked {
                    kc.locked += 1;
                }
                continue;
            };
            if !locked {
                let mut ps = Vec::new();
                xcollect(&ot, ou, 0, true, &mut ps);
                for p in &ps {
                    st.paras.0 += 1;
                    if p.place == ParaPlace::Cell {
                        st.cell_chars.0 += p.chars;
                    }
                }
                continue;
            }
            kc.locked += 1;
            let mut uc = UnitCmp::default();
            match hwpx_tree(bu) {
                Some(bt) => XCmp { ox: ou, bx: bu }.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc),
                None => {
                    uc.keys.insert("R0' 나무 못 만듦".into(), 1);
                    xcollect(&ot, ou, 0, false, &mut uc.paras);
                }
            }
            classify_why(&uc, &mut st.why);
            for (key, _) in uc.keys {
                *st.keys.entry(key).or_default() += 1;
            }
            let (mut any_inner, mut any_cell, mut top) = (false, false, false);
            for p in &uc.paras {
                st.paras.0 += 1;
                st.paras.1 += 1;
                if !p.editable {
                    st.paras.2 += 1;
                }
                if p.place == ParaPlace::Cell {
                    st.cell_chars.0 += p.chars;
                    st.cell_chars.1 += p.chars;
                    if !p.editable {
                        st.cell_chars.2 += p.chars;
                    }
                }
                match p.place {
                    ParaPlace::Top => top |= p.editable,
                    ParaPlace::Cell | ParaPlace::Other => {
                        kc.inner += 1;
                        kc.inner_chars += p.chars;
                        if p.editable {
                            kc.inner_ok += 1;
                            kc.inner_chars_ok += p.chars;
                            any_inner = true;
                        }
                        if p.place == ParaPlace::Cell {
                            kc.cell += 1;
                            kc.cell_chars += p.chars;
                            if p.editable {
                                kc.cell_ok += 1;
                                kc.cell_chars_ok += p.chars;
                                any_cell = true;
                            }
                        }
                    }
                }
            }
            kc.unlocked_inner += usize::from(any_inner);
            kc.unlocked_cell += usize::from(any_cell);
            kc.unlocked_top += usize::from(top);
        }
    }
    HwpOutcome::Done(Box::new(st))
}

#[test]
#[ignore = "물음 1·2(hwpx): 표본 전체 release"]
fn hwpx_unlock_ratios() {
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let mut lines: Vec<String> = Vec::new();
    for (i, p) in corpus("hwpx") {
        if skipped(i) {
            lines.push(format!("doc\t{i}\terr\t시간 초과(알려진 느린 표본, 건너뜀)"));
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        match with_timeout(secs, move || measure_hwpx(bytes)) {
            Err(w) => lines.push(format!("doc\t{i}\terr\t{w}")),
            Ok(HwpOutcome::Skip(w)) => lines.push(format!("doc\t{i}\tskip\t{w}")),
            Ok(HwpOutcome::ViewOnly(w)) => lines.push(format!("doc\t{i}\tview\t{w}")),
            Ok(HwpOutcome::Done(st)) => {
                let mut row = format!(
                    "doc\t{i}\tok\t{}\t{}\t{}\t{}\t{}\t{}",
                    st.cell_chars.0, st.cell_chars.1, st.cell_chars.2, st.paras.0, st.paras.1, st.paras.2
                );
                for k in &st.kinds {
                    row.push_str(&format!(
                        "\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        k.units, k.locked, k.unlocked_inner, k.unlocked_cell, k.unlocked_top, k.inner, k.inner_ok,
                        k.inner_chars, k.inner_chars_ok, k.cell, k.cell_ok, k.cell_chars, k.cell_chars_ok
                    ));
                }
                row.push_str("\t0\t0");
                lines.push(row);
                for (k, c) in &st.keys {
                    lines.push(format!("q1\t{i}\t{k}\t{c}"));
                }
                for (k, c) in &st.why {
                    lines.push(format!("why\t{i}\t{k}\t{c}"));
                }
            }
        }
        if i % 50 == 0 {
            eprintln!("hwpx #{i}");
        }
    }
    lines.push("끝".into());
    std::fs::write(out_path("hwpx-q12"), lines.join("\n") + "\n").expect("쓰기");
}

#[test]
#[ignore = "탐침: hwpx 시험 문서 나무"]
fn probe_fixture_hwpx() {
    use bitgeul_core::testkit::{edit_fixture_hwpx, EditFixture};
    let o = edit_fixture_hwpx(EditFixture::Table);
    let p = section_paths(&o).unwrap();
    let x = zip_text(&o, &p[0]).unwrap();
    let pf = section_prefix(&x).unwrap();
    for r in top_units(&x, &pf).unwrap() {
        let t = hwpx_tree(&x[r]).unwrap();
        eprintln!("{}", shape(&t));
    }
}

// ---------- 물음 3·4(hwpx) ----------

/// 태그 글 안 속성들: (이름 범위, 값 범위).
fn xattrs(x: &str, t: &XTag) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let b = x.as_bytes();
    let mut out = Vec::new();
    let mut i = t.name.1;
    let end = t.end - 1;
    while i < end {
        while i < end && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let ns = i;
        while i < end && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'/' {
            i += 1;
        }
        let ne = i;
        while i < end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end || b[i] != b'=' {
            break;
        }
        i += 1;
        while i < end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end {
            break;
        }
        let q = b[i];
        if q != b'"' && q != b'\'' {
            break;
        }
        let vs = i + 1;
        let mut j = vs;
        while j < end && b[j] != q {
            j += 1;
        }
        out.push((ns..ne, vs..j));
        i = j + 1;
    }
    out
}

fn root_ns(x: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    // 뿌리 시작 태그 끝까지만 훑는다(따옴표 안 `>`는 건너뜀).
    let b = x.as_bytes();
    let mut i = 0;
    let start = loop {
        let Some(p) = find_at(x, i, "<") else { return out };
        if x[p..].starts_with("<?") || x[p..].starts_with("<!") {
            i = p + 2;
            continue;
        }
        break p;
    };
    let mut j = start;
    let mut q: Option<u8> = None;
    while j < b.len() {
        match (q, b[j]) {
            (Some(qq), c) if c == qq => q = None,
            (None, b'"') | (None, b'\'') => q = Some(b[j]),
            (None, b'>') => break,
            _ => {}
        }
        j += 1;
    }
    let Some(t) = xscan(&x[..(j + 1).min(x.len())]) else { return out };
    let Some(root) = t.iter().find(|t| t.kind != TK::Close) else { return out };
    for (n, v) in xattrs(x, root) {
        if let Some(p) = x[n].strip_prefix("xmlns:") {
            out.insert(p.to_string(), x[v].to_string());
        }
    }
    out
}

/// R1 접두어 → O 접두어(같은 URI).
fn pfx_map(o: &BTreeMap<String, String>, r: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for (p, uri) in r {
        if o.get(p) == Some(uri) {
            m.insert(p.clone(), p.clone());
        } else if let Some((q, _)) = o.iter().find(|(_, u)| *u == uri) {
            m.insert(p.clone(), q.clone());
        }
    }
    m
}

/// R1 조각의 접두어를 O 것으로. 모르는 접두어·묶음 참조가 있으면 거절.
fn fix_piece(s: &str, m: &BTreeMap<String, String>) -> Result<String, String> {
    let tags = xscan(s).ok_or("조각 훑기")?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for t in &tags {
        let name = &s[t.name.0..t.name.1];
        if let Some((p, _)) = name.split_once(':') {
            let q = m.get(p).ok_or_else(|| format!("모르는 접두어 {p}"))?;
            if q != p {
                edits.push((t.name.0..t.name.0 + p.len(), q.clone()));
            }
        }
        if t.kind == TK::Close {
            continue;
        }
        for (nr, _) in xattrs(s, t) {
            let n = &s[nr.clone()];
            if n.starts_with("xmlns") {
                return Err("조각 안 이름공간 선언".into());
            }
            if n.ends_with("binaryItemIDRef") {
                return Err("묶음 항목 참조".into());
            }
            if let Some((p, _)) = n.split_once(':') {
                if p == "xml" {
                    continue;
                }
                let q = m.get(p).ok_or_else(|| format!("모르는 접두어 {p}"))?;
                if q != p {
                    edits.push((nr.start..nr.start + p.len(), q.clone()));
                }
            }
        }
    }
    edits.sort_by_key(|e| e.0.start);
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for (r, v) in edits {
        out.push_str(&s[at..r.start]);
        out.push_str(&v);
        at = r.end;
    }
    out.push_str(&s[at..]);
    Ok(out)
}

/// 자기 조각 안 줄 배치 요소 글들.
fn xsegs(n: &Node, x: &str) -> Vec<String> {
    let mut v = Vec::new();
    for r in n.own() {
        let s = &x[r.clone()];
        let Some(t) = xscan(s) else { continue };
        let mut open: Option<usize> = None;
        for tg in &t {
            if lname(s, tg) != "linesegarray" {
                continue;
            }
            match tg.kind {
                TK::Empty => v.push(s[tg.start..tg.end].to_string()),
                TK::Open => open = Some(tg.start),
                TK::Close => {
                    if let Some(a) = open.take() {
                        v.push(s[a..tg.end].to_string());
                    }
                }
            }
        }
    }
    v
}

fn xkey(n: &Node, x: &str) -> String {
    let mut s = format!("{:?}{:?}", n.kind, xown_toks(n, x));
    for c in n.children() {
        s.push('|');
        s.push_str(&xkey(c, x));
        s.push('|');
    }
    s
}

fn xfull_eq(a: &Node, ax: &str, b: &Node, bx: &str) -> bool {
    let (Some(ta), Some(tb)) = (xown_toks(a, ax), xown_toks(b, bx)) else { return false };
    toks_eq(&ta, &tb)
        && xsegs(a, ax) == xsegs(b, bx)
        && a.child_count() == b.child_count()
        && a.children().zip(b.children()).all(|(p, q)| xfull_eq(p, ax, q, bx))
}

struct XTri<'a> {
    ox: &'a str,
    bx: &'a str,
    rx: &'a str,
    edited: Path3,
    pol: u8,
    pm: BTreeMap<String, String>,
}

/// hwpx에서 변화량을 더할 수 있는 속성(요소@속성).
const XPATCH: &[(&str, &str)] = &[("sz", "height"), ("cellSz", "height")];

/// O 자기 조각들에서 요소 `el`의 k번째 나타남의 속성 `at` 값을 `f(옛 값)`으로 바꾼다.
fn patch_attr(pieces: &mut [String], el: &str, k: usize, at: &str, delta: i64) -> bool {
    let mut seen = 0usize;
    for p in pieces.iter_mut() {
        let Some(tags) = xscan(p) else { return false };
        for t in &tags {
            if t.kind == TK::Close || lname(p, t) != el {
                continue;
            }
            if seen == k {
                for (nr, vr) in xattrs(p, t) {
                    let n = &p[nr];
                    if n.rsplit(':').next() == Some(at) {
                        let Ok(old) = p[vr.clone()].trim().parse::<i64>() else { return false };
                        p.replace_range(vr, &(old + delta).to_string());
                        return true;
                    }
                }
                return false;
            }
            seen += 1;
        }
    }
    false
}

/// 요소 `el`의 나타남마다 속성 `at` 값(정수).
fn attr_vals(t: &[Tok], el: &str, at: &str) -> Vec<Option<i64>> {
    t.iter()
        .filter_map(|x| match x {
            Tok::Open(n, a) if n == el => Some(a.iter().find(|(k, _)| k == at).and_then(|(_, v)| v.trim().parse().ok())),
            _ => None,
        })
        .collect()
}

impl XTri<'_> {
    fn xm(&self, o: &Node, b: &Node, r: &Node, depth: usize, path: &Path3, st: &mut MergeSt) -> Result<String, String> {
        let (ox, bx, rx) = (self.ox, self.bx, self.rx);
        if xfull_eq(r, rx, b, bx) {
            return Ok(ox[span(o)].to_string());
        }
        let ctx = ctx_of(o, depth);
        let is_edited = o.kind == Kind::Para && *path == self.edited;
        let (ot, bt, rt) = (
            xown_toks(o, ox).ok_or("토큰 O")?,
            xown_toks(b, bx).ok_or("토큰 R0'")?,
            xown_toks(r, rx).ok_or("토큰 R1")?,
        );
        let (os, bs, rs) = (xsegs(o, ox), xsegs(b, bx), xsegs(r, rx));
        let mut k_br = BTreeMap::new();
        if !toks_eq(&rt, &bt) {
            xdiff(&ctx, &bt, &rt, &mut k_br);
        }
        let field_ok = self.pol >= 1
            && o.kind != Kind::Para
            && !k_br.is_empty()
            && k_br.keys().all(|d| XPATCH.iter().any(|(e, a)| d.contains(&format!("\t{e}@{a}\t값 다름"))));
        let mut deltas: Vec<(&str, &str, usize, i64)> = Vec::new();
        if field_ok {
            for (e, a) in XPATCH {
                let (vo, vb, vr) = (attr_vals(&ot, e, a), attr_vals(&bt, e, a), attr_vals(&rt, e, a));
                if vb.len() != vr.len() || vo.len() != vb.len() {
                    deltas.clear();
                    break;
                }
                for (k, (b_, r_)) in vb.iter().zip(&vr).enumerate() {
                    if let (Some(b_), Some(r_)) = (b_, r_) {
                        if b_ != r_ {
                            deltas.push((e, a, k, r_ - b_));
                        }
                    }
                }
            }
        }
        let side = if toks_eq(&rt, &bt) {
            if rs == bs {
                OwnSide::O
            } else if toks_eq(&ot, &bt) && os.len() == rs.len() {
                if !is_edited {
                    st.deps.push(format!("{ctx}\t줄 배치\t(ㄱ)가져옴"));
                }
                OwnSide::Graft
            } else {
                st.deps.push(format!("{ctx}\t줄 배치\t(ㄴ)O 둠"));
                OwnSide::O
            }
        } else if field_ok && !deltas.is_empty() {
            for d in k_br.keys() {
                st.deps.push(format!("{d}\t(ㄱ)필드 변화량만"));
            }
            st.patched.push(ctx.clone());
            OwnSide::PatchO
        } else if toks_eq(&ot, &bt) {
            if !is_edited {
                for d in k_br.keys() {
                    st.deps.push(format!("{d}\t(ㄱ)가져옴"));
                }
            }
            OwnSide::R
        } else if self.pol == 2 && o.kind != Kind::Para {
            for d in k_br.keys() {
                st.deps.push(format!("{d}\t(ㄴ)O 둠(O가 R0'와 다름)"));
            }
            st.layout_kept_o += 1;
            OwnSide::O
        } else {
            for d in k_br.keys() {
                st.deps.push(format!("{d}\t거절(O가 R0'와 다름)"));
            }
            return Err(format!("자기 부분 충돌: {ctx}{}", if is_edited { "(고친 문단)" } else { "" }));
        };
        let mut kids: Vec<String> = Vec::new();
        if o.kind == Kind::List {
            let (oc, bc, rc): (Vec<&Node>, Vec<&Node>, Vec<&Node>) =
                (o.children().collect(), b.children().collect(), r.children().collect());
            if oc.len() != bc.len() {
                return Err("목록 문단 수 O≠R0'".into());
            }
            let bk: Vec<String> = bc.iter().map(|n| xkey(n, bx)).collect();
            let rk: Vec<String> = rc.iter().map(|n| xkey(n, rx)).collect();
            let al = bitgeul_core::preserve::records::align(&bk, &rk, 4_000_000).ok_or("목록 맞추기 못함")?;
            let mut bpos = 0usize;
            let mut seg: Vec<usize> = Vec::new();
            let flush = |bs_: std::ops::Range<usize>, rs_: &[usize], kids: &mut Vec<String>, st: &mut MergeSt| -> Result<(), String> {
                if bs_.len() == rs_.len() {
                    for (bi, ri) in bs_.zip(rs_) {
                        let p = child_path(path, o.kind, bi);
                        kids.push(self.xm(oc[bi], bc[bi], rc[*ri], depth + 1, &p, st)?);
                    }
                } else {
                    for bi in bs_ {
                        if xkey(oc[bi], ox) != xkey(bc[bi], bx) {
                            return Err("나눔·합침 자리의 문단이 잠김".into());
                        }
                    }
                    for ri in rs_ {
                        kids.push(fix_piece(&rx[span(rc[*ri])], &self.pm)?);
                    }
                }
                Ok(())
            };
            for (ri, m) in al.iter().enumerate() {
                match m {
                    None => seg.push(ri),
                    Some(bi) => {
                        flush(bpos..*bi, &seg, &mut kids, st)?;
                        seg.clear();
                        let p = child_path(path, o.kind, *bi);
                        kids.push(self.xm(oc[*bi], bc[*bi], rc[ri], depth + 1, &p, st)?);
                        bpos = bi + 1;
                    }
                }
            }
            flush(bpos..bc.len(), &seg, &mut kids, st)?;
        } else {
            let same = |x: &Node, y: &Node| {
                x.child_count() == y.child_count()
                    && x.children().zip(y.children()).all(|(p, q)| p.kind == q.kind && p.label == q.label)
            };
            if !same(o, b) || !same(b, r) {
                return Err(format!("자식 모양 다름: {ctx}"));
            }
            for (ci, ((oc, bc), rc)) in o.children().zip(b.children()).zip(r.children()).enumerate() {
                let p = child_path(path, o.kind, ci);
                let d = if oc.kind == Kind::Para { depth + 1 } else { depth };
                kids.push(self.xm(oc, bc, rc, d, &p, st)?);
            }
        }
        if side == OwnSide::Graft {
            st.grafted += 1;
        }
        let (tmpl, tx) = match side {
            OwnSide::R => (r, rx),
            _ => (o, ox),
        };
        let mut pieces: Vec<String> = Vec::new();
        for rr in tmpl.own() {
            let s = &tx[rr.clone()];
            pieces.push(if side == OwnSide::R { fix_piece(s, &self.pm)? } else { s.to_string() });
        }
        if side == OwnSide::PatchO {
            for (e, a, k, d) in &deltas {
                if !patch_attr(&mut pieces, e, *k, a, *d) {
                    return Err(format!("필드 갈아 끼우기 실패: {ctx}"));
                }
            }
        }
        if side == OwnSide::Graft {
            let mut k = 0usize;
            for p in pieces.iter_mut() {
                let segs_here = {
                    let n = Node { kind: Kind::Para, label: String::new(), items: vec![Item::Own(0..p.len())], in_cell: false };
                    xsegs(&n, p)
                };
                for old in segs_here {
                    let new = fix_piece(&rs[k], &self.pm)?;
                    *p = p.replacen(&old, &new, 1);
                    k += 1;
                }
            }
        }
        let mut out = String::new();
        if o.kind == Kind::List {
            let first = pieces.first().cloned().unwrap_or_default();
            let last = if pieces.len() > 1 { pieces.last().cloned().unwrap_or_default() } else { String::new() };
            let between = if pieces.len() > 2 { pieces[1].clone() } else { String::new() };
            out.push_str(&first);
            for (i, k) in kids.iter().enumerate() {
                if i > 0 {
                    out.push_str(&between);
                }
                out.push_str(k);
            }
            out.push_str(&last);
        } else {
            let mut pi = pieces.into_iter();
            let mut ki = kids.into_iter();
            for it in &tmpl.items {
                match it {
                    Item::Own(_) => out.push_str(&pi.next().ok_or("조각 수")?),
                    Item::Child(_) => out.push_str(&ki.next().ok_or("자식 수")?),
                }
            }
        }
        Ok(out)
    }
}

/// O 묶음에서 항목 하나를 바꾼 사본(원래 압축 방식).
fn zip_replace(o: &[u8], path: &str, data: &str) -> Result<Vec<u8>, String> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let mut oz = zip::ZipArchive::new(std::io::Cursor::new(o)).map_err(|e| e.to_string())?;
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let want = path.trim_start_matches('/');
    for i in 0..oz.len() {
        let f = oz.by_index_raw(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.into_owned();
        if name == want || name.trim_start_matches("./") == want {
            let mut opts = SimpleFileOptions::default().compression_method(f.compression());
            if let Some(t) = f.last_modified() {
                opts = opts.last_modified_time(t);
            }
            drop(f);
            zw.start_file(name, opts).map_err(|e| e.to_string())?;
            zw.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        } else {
            zw.raw_copy_file(f).map_err(|e| e.to_string())?;
        }
    }
    Ok(zw.finish().map_err(|e| e.to_string())?.into_inner())
}

fn zip_all(b: &[u8]) -> BTreeMap<String, Vec<u8>> {
    use std::io::Read;
    let mut out = BTreeMap::new();
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(b)) else { return out };
    for i in 0..z.len() {
        let Ok(mut f) = z.by_index(i) else { continue };
        let mut v = Vec::new();
        if f.read_to_end(&mut v).is_ok() {
            if let Ok(n) = f.name() {
                out.insert(n.to_string(), v);
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn xdiff_outside(o: &Node, ox: &str, m: &Node, mx: &str, depth: usize, path: &Path3, edited: &Path3, out: &mut Vec<String>) {
    let ctx = ctx_of(o, depth);
    let is_edited = o.kind == Kind::Para && path == edited;
    if !is_edited {
        match (xown_toks(o, ox), xown_toks(m, mx)) {
            (Some(a), Some(b)) => {
                if !toks_eq(&a, &b) {
                    let mut k = BTreeMap::new();
                    xdiff(&ctx, &a, &b, &mut k);
                    out.extend(k.into_keys());
                } else if xsegs(o, ox) != xsegs(m, mx) {
                    out.push(format!("{ctx}\t줄 배치"));
                }
            }
            _ => out.push(format!("{ctx}\t토큰 못 만듦")),
        }
    }
    let (oc, mc): (Vec<&Node>, Vec<&Node>) = (o.children().collect(), m.children().collect());
    if oc.len() == mc.len() {
        for (ci, (x, y)) in oc.iter().zip(&mc).enumerate() {
            let p = child_path(path, o.kind, ci);
            let d = if x.kind == Kind::Para { depth + 1 } else { depth };
            xdiff_outside(x, ox, y, mx, d, &p, edited, out);
        }
    } else if o.kind == Kind::List {
        let ok: Vec<String> = oc.iter().map(|n| xkey(n, ox)).collect();
        let mk: Vec<String> = mc.iter().map(|n| xkey(n, mx)).collect();
        let n = path.len();
        let edited_here = n > 0
            && edited.len() == n
            && edited[..n - 1] == path[..n - 1]
            && edited[n - 1].0 == path[n - 1].0
            && edited[n - 1].1 == path[n - 1].1;
        let Some(al) = bitgeul_core::preserve::records::align(&ok, &mk, 4_000_000) else {
            out.push(format!("{ctx}\t맞추기 못함"));
            return;
        };
        let mut used = vec![false; oc.len()];
        for (mi, mm) in al.iter().enumerate() {
            if let Some(oi) = mm {
                used[*oi] = true;
                let p = child_path(path, o.kind, *oi);
                xdiff_outside(oc[*oi], ox, mc[mi], mx, depth + 1, &p, edited, out);
            }
        }
        let lost: Vec<usize> = (0..oc.len()).filter(|i| !used[*i]).collect();
        if !(edited_here && lost.iter().all(|i| edited.last().map(|e| e.2) == Some(*i))) {
            out.push(format!("{ctx}\t문단 수 {}→{}(고친 자리 밖)", oc.len(), mc.len()));
        }
    } else {
        out.push(format!("{ctx}\t자식 수 {}→{}", oc.len(), mc.len()));
    }
}

fn xtrial(o: &[u8], sec: usize, para: usize, path: &Path3, scen: Scen, out: &mut Vec<String>) -> Result<(), String> {
    let mut e = DocEngine::open(o).map_err(|_| "열기")?;
    e.keep_r0_for_test();
    e.force_skip_locks_for_test();
    let base = e.ensure_base_for_test().map_err(|_| "기준")?;
    let r0 = e.r0_for_test().ok_or("R0'")?.to_vec();
    let opaths = section_paths(o).map_err(|_| "구역 경로")?;
    let ox = zip_text(o, opaths.get(sec).ok_or("구역")?).ok_or("구역 읽기")?;
    let uo = top_units(&ox, &section_prefix(&ox).map_err(|_| "접두어")?).map_err(|_| "단위")?;
    let tree = hwpx_tree(&ox[uo[para].clone()]).ok_or("나무")?;
    let (mut pos, len) = text_pos(e.core_for_test(), sec, para, &tree, path)?;
    let product_locked = base.is_locked(sec as u32, para as u32);
    let cmd = match scen {
        Scen::Short => {
            pos.offset = len as u32;
            EditCmd::InsertText { at: pos, text: "가나".into() }
        }
        Scen::Long => {
            pos.offset = len as u32;
            EditCmd::InsertText { at: pos, text: LONG.into() }
        }
        Scen::Split => {
            pos.offset = (len / 2) as u32;
            EditCmd::SplitParagraph { at: pos }
        }
    };
    e.apply(&[cmd], 0).map_err(|x| format!("편집 거절 {:?}", x.code))?;
    let snap = e.export_for_save().map_err(|_| "내보내기")?;
    drop(e);
    let r1 = snap.r1.clone();
    if zip_text(&r1, bitgeul_core::preserve::hwpx::HEADER_XML) != zip_text(&r0, bitgeul_core::preserve::hwpx::HEADER_XML) {
        out.push(format!("res\t{scen:?}\t엄격\t머리 정보 바뀜(R1≠R0')"));
        return Ok(());
    }
    let bpaths = section_paths(&r0).map_err(|_| "구역 경로")?;
    let rpaths = section_paths(&r1).map_err(|_| "구역 경로")?;
    let bx = zip_text(&r0, &bpaths[sec]).ok_or("R0' 구역")?;
    let rx = zip_text(&r1, rpaths.get(sec).ok_or("R1 구역")?).ok_or("R1 구역")?;
    let ub = top_units(&bx, &section_prefix(&bx).map_err(|_| "접두어")?).map_err(|_| "단위")?;
    let ur = top_units(&rx, &section_prefix(&rx).map_err(|_| "접두어")?).map_err(|_| "단위")?;
    if ub.len() != ur.len() {
        return Err("R1 단위 수가 R0'와 다름(칸 편집인데)".into());
    }
    for i in 0..ub.len() {
        if i == para {
            continue;
        }
        let (Some(a), Some(b)) = (hwpx_tree(&bx[ub[i].clone()]), hwpx_tree(&rx[ur[i].clone()])) else { continue };
        if !xfull_eq(&a, &bx[ub[i].clone()], &b, &rx[ur[i].clone()]) {
            let what = if xkey(&a, &bx[ub[i].clone()]) == xkey(&b, &rx[ur[i].clone()]) { "줄 배치만" } else { "내용" };
            out.push(format!("dep\t{scen:?}\t다른 단위\t{what}\t-"));
        }
    }
    let pm = pfx_map(&root_ns(&ox), &root_ns(&rx));
    let (ou, bu, ru) = (&ox[uo[para].clone()], &bx[ub[para].clone()], &rx[ur[para].clone()]);
    let (ot, bt, rt) = (tree, hwpx_tree(bu).ok_or("나무 R0'")?, hwpx_tree(ru).ok_or("나무 R1")?);
    for pn in [0u8, 1, 2] {
        let pol = ["엄격", "필드", "필드+O둠"][pn as usize];
        let t = XTri { ox: ou, bx: bu, rx: ru, edited: path.clone(), pol: pn, pm: pm.clone() };
        let mut st = MergeSt::default();
        let merged_unit = match t.xm(&ot, &bt, &rt, 0, &Vec::new(), &mut st) {
            Ok(m) => m,
            Err(err) => {
                let d: Vec<String> = st.deps.iter().filter(|d| d.contains("거절")).cloned().collect();
                out.push(format!("res\t{scen:?}\t{pol}\t병합 거절\t{err} | {}", d.join(" ; ")));
                continue;
            }
        };
        if pn == 0 {
            for d in &st.deps {
                out.push(format!("dep\t{scen:?}\t{d}"));
            }
        }
        let mut sec_x = ox[..uo[para].start].to_string();
        sec_x.push_str(&merged_unit);
        sec_x.push_str(&ox[uo[para].end..]);
        let merged = zip_replace(o, &opaths[sec], &sec_x)?;
        let v = bitgeul_core::preserve::verify(&merged, &r1, &snap.text);
        let (ga, na, pages) = match v {
            Ok(_) => ("열림", "같음", "쪽 수 같음"),
            Err(bitgeul_core::preserve::VerifyFailure::DoesNotOpen) => ("안 열림", "-", "-"),
            Err(bitgeul_core::preserve::VerifyFailure::Text { .. }) => ("열림", "다름", "-"),
            Err(bitgeul_core::preserve::VerifyFailure::PageCount { .. }) => ("열림", "같음", "쪽 수 다름"),
        };
        let (oa, ma) = (zip_all(o), zip_all(&merged));
        let mut outside: Vec<String> = Vec::new();
        for (n, v) in &oa {
            if n.trim_start_matches("./") == opaths[sec].trim_start_matches('/') {
                continue;
            }
            if ma.get(n) != Some(v) {
                outside.push("다른 항목".into());
            }
        }
        let mt = hwpx_tree(&merged_unit).ok_or("결과 나무")?;
        xdiff_outside(&ot, ou, &mt, &merged_unit, 0, &Vec::new(), path, &mut outside);
        outside.sort();
        outside.dedup();
        let da = if outside.is_empty() { "밖 같음".to_string() } else { format!("밖 다름: {}", outside.join(" ; ")) };
        let done = format!("{ga}/{na}/{pages}\t{da}\t이식{}\tO둠{}\t필드{}", st.grafted, st.layout_kept_o, st.patched.len());
        out.push(format!("res\t{scen:?}\t{pol}\t{done}\t제품잠김={product_locked}"));
    }
    Ok(())
}

fn xtrials_doc(o: Vec<u8>, per_doc: usize) -> Vec<String> {
    let mut out = Vec::new();
    let (_e, base, r0) = match engine_with_base(&o) {
        Ok(x) => x,
        Err(w) => {
            out.push(format!("skip\t{w}"));
            return out;
        }
    };
    drop(_e);
    let (Ok(op), Ok(rp)) = (section_paths(&o), section_paths(&r0)) else { return out };
    let mut picks: Vec<(usize, usize, Path3, bool)> = Vec::new();
    for (k, (opath, rpath)) in op.iter().zip(&rp).enumerate() {
        let (Some(ox), Some(rx)) = (zip_text(&o, opath), zip_text(&r0, rpath)) else { continue };
        let (Ok(opf), Ok(rpf)) = (section_prefix(&ox), section_prefix(&rx)) else { continue };
        let (Ok(uo), Ok(ub)) = (top_units(&ox, &opf), top_units(&rx, &rpf)) else { continue };
        let n = base.paras.get(k).copied().unwrap_or(0);
        for i in 0..n.min(uo.len()).min(ub.len()) {
            if !base.locked[k][i] {
                continue;
            }
            let (ou, bu) = (&ox[uo[i].clone()], &rx[ub[i].clone()]);
            let (Some(ot), Some(bt)) = (hwpx_tree(ou), hwpx_tree(bu)) else { continue };
            let mut uc = UnitCmp::default();
            XCmp { ox: ou, bx: bu }.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc);
            let mut first = true;
            for p in uc.paras.iter().filter(|p| p.editable && p.place == ParaPlace::Cell) {
                picks.push((k, i, p.path.clone(), first));
                first = false;
            }
        }
    }
    let mut chosen: Vec<(usize, usize, Path3)> = picks.iter().filter(|p| p.3).take(per_doc).map(|p| (p.0, p.1, p.2.clone())).collect();
    for p in picks.iter().filter(|p| !p.3) {
        if chosen.len() >= per_doc {
            break;
        }
        chosen.push((p.0, p.1, p.2.clone()));
    }
    out.push(format!("picks\t{}\t{}", picks.len(), chosen.len()));
    for (k, i, path) in chosen {
        for scen in [Scen::Short, Scen::Long, Scen::Split] {
            if let Err(e) = xtrial(&o, k, i, &path, scen, &mut out) {
                out.push(format!("res\t{scen:?}\t시도 못함\t{e}"));
            }
        }
    }
    out
}

#[test]
#[ignore = "물음 3·4(hwpx): 표본 전체 release"]
fn hwpx_unlock_trials() {
    let secs = env_usize("BITGEUL_CORPUS_DOC_SECS").unwrap_or(300) as u64;
    let per_doc = env_usize("BITGEUL_SPIKE_PER_DOC").unwrap_or(3);
    let only: Option<usize> = env_usize("BITGEUL_SPIKE_ONLY");
    let mut lines: Vec<String> = Vec::new();
    for (i, p) in corpus("hwpx") {
        if only.is_some_and(|x| x != i) {
            continue;
        }
        if skipped(i) {
            lines.push(format!("{i}\terr\t시간 초과(알려진 느린 표본, 건너뜀)"));
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        match with_timeout(secs, move || xtrials_doc(bytes, per_doc)) {
            Err(w) => lines.push(format!("{i}\terr\t{w}")),
            Ok(v) => lines.extend(v.into_iter().map(|l| format!("{i}\t{l}"))),
        }
    }
    lines.push("끝".into());
    std::fs::write(out_path("hwpx-q34"), lines.join("\n") + "\n").expect("쓰기");
}

#[test]
#[ignore = "물음 3 시험 문서(hwpx)"]
fn fixture_trial_hwpx() {
    use bitgeul_core::testkit::{edit_fixture_hwpx, EditFixture};
    let o = edit_fixture_hwpx(EditFixture::Table);
    let mut out = Vec::new();
    for path in [vec![(0usize, 0usize, 0usize)], vec![(0, 1, 0)], vec![(0, 0, 1), (0, 0, 0)]] {
        for scen in [Scen::Short, Scen::Long, Scen::Split] {
            if let Err(e) = xtrial(&o, 0, 1, &path, scen, &mut out) {
                out.push(format!("res\t{scen:?}\t시도 못함\t{e}"));
            }
        }
    }
    for l in &out {
        eprintln!("{l}");
    }
}

// ---------- 물음 5: 기준 만들기 비용 ----------

/// 잠긴 단위마다 안쪽 문단 잠금 지도를 만든다(제품에 넣는다면 `capture` 안에서 할 일). 지도 크기(문단 수)를 돌려준다.
fn fine_map(o: &[u8], r0: &[u8], base: &PreserveBase, hwpx: bool) -> usize {
    let mut n = 0usize;
    if hwpx {
        let (Ok(op), Ok(rp)) = (section_paths(o), section_paths(r0)) else { return 0 };
        for (k, (a, b)) in op.iter().zip(&rp).enumerate() {
            let (Some(ox), Some(rx)) = (zip_text(o, a), zip_text(r0, b)) else { return 0 };
            let (Ok(uo), Ok(ub)) = (
                top_units(&ox, &section_prefix(&ox).unwrap_or_default()),
                top_units(&rx, &section_prefix(&rx).unwrap_or_default()),
            ) else {
                return 0;
            };
            for i in 0..base.paras[k].min(uo.len()).min(ub.len()) {
                if !base.locked[k][i] {
                    continue;
                }
                let (ou, bu) = (&ox[uo[i].clone()], &rx[ub[i].clone()]);
                if let (Some(ot), Some(bt)) = (hwpx_tree(ou), hwpx_tree(bu)) {
                    let mut uc = UnitCmp::default();
                    XCmp { ox: ou, bx: bu }.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc);
                    n += uc.paras.len();
                }
            }
        }
    } else {
        let (Ok(os), Ok(rs)) = (cfb_streams(o), cfb_streams(r0)) else { return 0 };
        let (Ok(co), Ok(cr)) = (compressed(&os), compressed(&rs)) else { return 0 };
        let Ok(names) = section_names(&os) else { return 0 };
        for (k, name) in names.iter().enumerate() {
            let (Ok(ob), Ok(bb)) = (plain(&os, name, co), plain(&rs, name, cr)) else { return 0 };
            let (Ok(orr), Ok(brr)) = (parse_recs(&ob), parse_recs(&bb)) else { return 0 };
            let (uo, ub) = (units(&orr), units(&brr));
            for i in 0..base.paras[k].min(uo.len()).min(ub.len()) {
                if !base.locked[k][i] {
                    continue;
                }
                let (ou, bu) = (&ob[uo[i].start..uo[i].end], &bb[ub[i].start..ub[i].end]);
                if let (Some(ot), Some(bt)) = (hwp_tree(ou), hwp_tree(bu)) {
                    let mut uc = UnitCmp::default();
                    HwpCmp { ob: ou, bb: bu }.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc);
                    n += uc.paras.len();
                }
            }
        }
    }
    n
}

fn median_ms(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

#[test]
#[ignore = "물음 5: release로 --ignored. BITGEUL_LATENCY_PICK=hwp:12,hwpx:40"]
fn capture_cost() {
    use bitgeul_core::preserve::BaseFormat;
    use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture};
    use std::time::Instant;
    let mut docs: Vec<(String, Vec<u8>, bool)> = vec![
        ("testkit hwp 120쪽".into(), hwp_fixture(120), false),
        ("testkit hwpx 120쪽".into(), hwpx_fixture(120), true),
    ];
    if let Ok(pick) = std::env::var("BITGEUL_LATENCY_PICK") {
        for item in pick.split(',') {
            let Some((ext, idx)) = item.split_once(':') else { continue };
            let Ok(idx) = idx.parse::<usize>() else { continue };
            if let Some((_, p)) = corpus(ext).into_iter().find(|(i, _)| *i == idx) {
                if let Ok(b) = std::fs::read(p) {
                    docs.push((format!("{ext} #{idx}"), b, ext == "hwpx"));
                }
            }
        }
    }
    for (label, o, hwpx) in docs {
        let t_all = Instant::now();
        let eb = engine_with_base(&o);
        let open_base_ms = t_all.elapsed().as_secs_f64() * 1000.0;
        let Ok((e, base, r0)) = eb else {
            eprintln!("{label}: 잴 수 없음");
            continue;
        };
        let pages = e.page_count();
        drop(e);
        let fmt = if hwpx { BaseFormat::Hwpx } else { BaseFormat::Hwp };
        let orig: std::sync::Arc<[u8]> = o.clone().into();
        let (mut cap, mut fine) = (Vec::new(), Vec::new());
        let mut n = 0;
        for _ in 0..5 {
            let t = Instant::now();
            let _ = PreserveBase::capture(fmt, orig.clone(), &r0);
            cap.push(t.elapsed().as_secs_f64() * 1000.0);
            let t = Instant::now();
            n = fine_map(&o, &r0, &base, hwpx);
            fine.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let locked: usize = base.locked.iter().map(|l| l.iter().filter(|x| **x).count()).sum();
        eprintln!(
            "{label} {pages}쪽: 열기+R0'+기준(1번) {open_base_ms:.0}ms, 기준 만들기(capture) {:.1}ms, 안쪽 문단 지도 더하기 {:.1}ms (잠긴 단위 {locked}, 지도 문단 {n})",
            median_ms(cap),
            median_ms(fine)
        );
    }
}

#[test]
#[ignore = "탐침: hwpx 문서 하나(BITGEUL_SPIKE_ONLY)의 잠긴 단위에서 토큰 차이가 없는 것을 본다(숫자만 찍음)"]
fn probe_hwpx_nodiff() {
    let only = env_usize("BITGEUL_SPIKE_ONLY").expect("순번");
    let (_, p) = corpus("hwpx").into_iter().find(|(i, _)| *i == only).expect("문서");
    let o = std::fs::read(p).unwrap();
    let (_e, base, r0) = engine_with_base(&o).ok().expect("기준");
    let (op, rp) = (section_paths(&o).unwrap(), section_paths(&r0).unwrap());
    let mut shown = 0;
    for (k, (a, b)) in op.iter().zip(&rp).enumerate() {
        let (ox, rx) = (zip_text(&o, a).unwrap(), zip_text(&r0, b).unwrap());
        let uo = top_units(&ox, &section_prefix(&ox).unwrap()).unwrap();
        let ub = top_units(&rx, &section_prefix(&rx).unwrap()).unwrap();
        for i in 0..base.paras[k] {
            if !base.locked[k][i] {
                continue;
            }
            let (ou, bu) = (&ox[uo[i].clone()], &rx[ub[i].clone()]);
            let (ot, bt) = (hwpx_tree(ou).unwrap(), hwpx_tree(bu).unwrap());
            let mut uc = UnitCmp::default();
            XCmp { ox: ou, bx: bu }.walk(&ot, &bt, 0, &mut Vec::new(), true, &mut uc);
            if !uc.keys.is_empty() || shown > 2 {
                continue;
            }
            shown += 1;
            let (a1, b1) = (norm_tokens(ou).unwrap(), norm_tokens(bu).unwrap());
            eprintln!("단위 {k}/{i}: 토큰 수 O {} R0' {}, 같음 {}", a1.len(), b1.len(), toks_eq(&a1, &b1));
            // 다른 첫 토큰의 종류와 이름·속성 이름만.
            if let Some(j) = a1.iter().zip(&b1).position(|(x, y)| !tok_eq(x, y)) {
                let show = |t: &Tok| match t {
                    Tok::Open(n, a) => format!("Open {n} {:?}", a.iter().map(|(k, v)| (k.clone(), v.len())).collect::<Vec<_>>()),
                    Tok::Close(n) => format!("Close {n}"),
                    Tok::Text(s) => format!("Text len {}", s.chars().count()),
                };
                eprintln!("  첫 다름 {j}: O {} / R0' {}", show(&a1[j]), show(&b1[j]));
            }
        }
    }
}
