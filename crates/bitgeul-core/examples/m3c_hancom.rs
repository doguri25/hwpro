//! 한컴 한글 확인 꾸러미(M3c 그림 넣기): testkit 문서와 testkit 그림만으로 형식마다 파일 서른 개 안팎과 `읽어보기.md`를 만든다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m3c_hancom -- <out_dir>`
//!
//! 입력 인자는 출력 폴더 하나뿐이다. 제3자 문서·바깥 그림은 쓰지 않는다. 파일은 제품 길
//! (`DocEngine::apply` → `export_for_save` → `merge` → `verify_units` → `verify`)로 만든다. 저장이 거절되는 고침은
//! 파일을 쓰지 않고 안내문에 "거절됨: 까닭"을 적는다(오류가 아니다).
//!
//! 자체 검사(어긋나면 그 파일을 쓰지 않고 0이 아닌 코드로 끝난다): 파일마다 쓰기 전에
//! ① 저장이 검증을 통과했는가, ② 저장한 바이트를 다시 열어 그림 목록(본문·표 칸, 문단·글 자리·배치·크기·바이트 해시)이
//! 뜻한 것과 정확히 같고 쪽 그림 목록(`pictures`)의 배치·크기도 같은가, ③ 고치지 않은 문단의 글이 원본과 같은가.
//!
//! 파일 이름은 `hwp_`·`hwpx_` 앞붙이:
//! `A`~`C` 글자처럼 그림을 문단 처음·가운데·끝에, `D` 빈 문단에, `E` 표 칸 안 문단에, `F` PNG·JPEG,
//! `G` 배치 방식마다, `H` 크기 바꾸기, `I` 옮기기, `Q` 배치 바꾸기, `J` 바꿔 끼우기, `K` 지우기, `L` 둘 넣기,
//! `M` 같은 그림 두 번, `N` 그림 + 다른 문단 글 고침, `O` 넣었다가 되돌린 뒤 저장, `P` 알려진 한계 둘.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::cfb_streams;
use bitgeul_core::preserve::{merge, picture_walk, text_walk, verify, verify_units, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CellStep, EditCmd, NotEditableReason, PicRef, Placement, TextPos};
use bitgeul_core::testkit::{jpeg_bytes, picture_fixture, png_bytes, PICTURE_FIXTURE_TABLE_PARA};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;
use sha2::{Digest, Sha256};

const T: u32 = PICTURE_FIXTURE_TABLE_PARA;

type Hash = [u8; 32];
type Path3 = Vec<(u32, u32, u32)>;

fn sha(b: &[u8]) -> Hash {
    Sha256::digest(b).into()
}

// ---- 시험 그림(testkit이 만드는 것만) ----

/// 그림 열쇠 → (바이트, 픽셀 너비, 높이).
fn pic_bytes(key: &str) -> (Vec<u8>, u32, u32) {
    match key {
        "png" => (png_bytes(64, 48), 64, 48),
        "png2" => (png_bytes(40, 30), 40, 30),
        "jpg" => (jpeg_bytes(80, 60, false, false), 80, 60),
        _ => panic!("모르는 그림 열쇠 {key}"),
    }
}

// ---- 모형에서 그림 읽기 ----

/// 문서 속 그림 하나(모형에서 읽은 값).
#[derive(Debug, Clone, PartialEq)]
struct Found {
    para: u32,
    cell: Path3,
    /// 가장 안쪽 문단의 컨트롤 순번.
    control: u32,
    /// 그 문단 글 속 자리(글자 수).
    pos: u32,
    place: &'static str,
    w: u32,
    h: u32,
    /// 쪽 위 오프셋(HU). 기대값에서 `None`이면 견주지 않는다.
    off: Option<(i64, i64)>,
    hash: Option<Hash>,
}

fn place_of(p: &rhwp::model::image::Picture) -> &'static str {
    if p.common.treat_as_char {
        return "글자처럼";
    }
    match format!("{:?}", p.common.text_wrap).as_str() {
        "InFrontOfText" => "글 위에",
        "BehindText" => "글 뒤로",
        _ => "둘러싸기",
    }
}

fn walk_para(para: &Paragraph, top: u32, path: &mut Path3, out: &mut Vec<Found>) {
    let positions = para.control_text_positions();
    for (ci, c) in para.controls.iter().enumerate() {
        match c {
            Control::Picture(p) => out.push(Found {
                para: top,
                cell: path.clone(),
                control: ci as u32,
                pos: positions.get(ci).copied().unwrap_or(0) as u32,
                place: place_of(p),
                w: p.common.width,
                h: p.common.height,
                off: Some((p.common.horizontal_offset as i64, p.common.vertical_offset as i64)),
                hash: None,
            }),
            Control::Table(t) => {
                for (cell_i, cell) in t.cells.iter().enumerate() {
                    for (pi, cp) in cell.paragraphs.iter().enumerate() {
                        path.push((ci as u32, cell_i as u32, pi as u32));
                        walk_para(cp, top, path, out);
                        path.pop();
                    }
                }
            }
            _ => {}
        }
    }
}

/// 문서의 그림 목록(본문 → 표 칸, `picture_walk`와 같은 차례) + 바이트 해시.
fn pictures_of(e: &DocEngine) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    let core = e.core_for_test();
    for section in &core.document().sections {
        for (i, para) in section.paragraphs.iter().enumerate() {
            walk_para(para, i as u32, &mut Vec::new(), &mut out);
        }
    }
    let hashes = picture_walk(core);
    if hashes.len() != out.len() {
        return Err(format!("그림 읽기: 그림 {}개, 지문 {}개", out.len(), hashes.len()));
    }
    for (f, h) in out.iter_mut().zip(hashes) {
        f.hash = h;
    }
    Ok(out)
}

fn sort_key(f: &Found) -> (u32, Path3, u32) {
    (f.para, f.cell.clone(), f.pos)
}

// ---- 기대값 ----

/// 고친 뒤 문서가 가져야 할 그림 목록과 글.
struct Exp {
    pics: Vec<Found>,
    text: Vec<String>,
}

impl Exp {
    fn add(&mut self, para: u32, cell: Path3, pos: u32, place: &'static str, size: Option<(u32, u32)>, key: &str) {
        let (bytes, pw, ph) = pic_bytes(key);
        let (w, h) = size.unwrap_or((pw * 75, ph * 75));
        let off = if place == "글자처럼" { Some((0, 0)) } else { None };
        self.pics.push(Found { para, cell, control: 0, pos, place, w, h, off, hash: Some(sha(&bytes)) });
    }

    fn remove(&mut self, para: u32, cell: &Path3, pos: u32) -> Found {
        let i = self
            .pics
            .iter()
            .position(|f| f.para == para && &f.cell == cell && f.pos == pos)
            .unwrap_or_else(|| panic!("기대값: 지울 그림 없음 {para} {cell:?} {pos}"));
        self.pics.remove(i)
    }

    fn get(&mut self, para: u32, cell: &Path3, pos: u32) -> &mut Found {
        self.pics
            .iter_mut()
            .find(|f| f.para == para && &f.cell == cell && f.pos == pos)
            .unwrap_or_else(|| panic!("기대값: 그림 없음 {para} {cell:?} {pos}"))
    }

    /// 문단 `from`부터 뒤의 최상위 문단 번호를 `by`만큼 민다(문단이 생겼을 때).
    fn shift_from(&mut self, from: u32, by: u32) {
        for f in &mut self.pics {
            if f.para >= from {
                f.para += by;
            }
        }
    }

    fn text_index(&self, needle: &str) -> usize {
        self.text.iter().position(|t| t == needle).unwrap_or_else(|| panic!("기대값: 글 없음 {needle}"))
    }
}

// ---- 실행 길 ----

/// 고치는 중의 문서와 그림 표(바이트는 `pic_bytes`).
struct Ctx {
    e: DocEngine,
    now: u64,
    orig: Vec<Found>,
}

impl Ctx {
    fn cmd(&mut self, c: EditCmd) -> Result<(), String> {
        self.now += 1000;
        self.e.apply(std::slice::from_ref(&c), self.now).map(|_| ()).map_err(|err| format!("고치기 {:?} {}", err.code, err.detail))
    }

    fn insert(&mut self, at: TextPos, key: &str, placement: Placement) -> Result<(), String> {
        let name = self.e.put_picture(pic_bytes(key).0).map_err(|err| format!("올리기 {:?} {}", err.code, err.detail))?.name;
        self.cmd(EditCmd::InsertPicture { at, name, width: None, height: None, placement })
    }

    fn undo(&mut self) -> Result<(), String> {
        self.now += 1000;
        self.e.undo(self.now).map_err(|err| format!("되돌리기 {:?} {}", err.code, err.detail))?.ok_or("되돌릴 것이 없음")?;
        Ok(())
    }

    /// 원본에서 찾은 그림.
    fn orig_pic(&self, para: u32, cell: &Path3) -> Result<Found, String> {
        self.orig.iter().find(|f| f.para == para && &f.cell == cell).cloned().ok_or_else(|| format!("원본에 그림 없음: 문단 {para}"))
    }
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn steps(path: &Path3) -> Vec<CellStep> {
    path.iter().map(|&(control, cell, para)| CellStep { control, cell, para }).collect()
}

fn cell0(offset: u32) -> TextPos {
    TextPos { section: 0, para: T, offset, cell: vec![CellStep { control: 0, cell: 0, para: 0 }] }
}

fn pic_ref(f: &Found) -> PicRef {
    PicRef { section: 0, para: f.para, cell: steps(&f.cell), control: f.control }
}

fn set_pic(f: &Found, width: Option<u32>, height: Option<u32>, dx: i32, dy: i32, placement: Option<Placement>) -> EditCmd {
    EditCmd::SetPicture { target: pic_ref(f), width, height, natural: false, dx, dy, placement }
}

type Run = Box<dyn Fn(&mut Ctx) -> Result<(), String>>;
type Want = Box<dyn Fn(&mut Exp)>;

/// 만들 파일 하나(형식마다 한 벌).
struct Item {
    id: &'static str,
    what: String,
    look: String,
    /// 고치기 전 문서.
    orig: Vec<u8>,
    run: Run,
    want: Want,
    /// 이 항목은 알려진 한계 확인용이다(안내문에 "우리 앱에서는 이렇게 보인다 / 한컴에서는?"을 적는다).
    limit: bool,
}

/// 결과 하나.
struct Made {
    id: &'static str,
    file: String,
    what: String,
    look: String,
    limit: bool,
    bytes: Option<Vec<u8>>,
    /// 거절됨이면 까닭.
    refused: Option<String>,
    pages: (u32, u32, u32),
    bins: (usize, usize),
    same_as_orig: Option<bool>,
}

fn open(bytes: &[u8]) -> Result<DocEngine, String> {
    let mut e = DocEngine::open(bytes).map_err(|e| format!("열기: {:?} {}", e.code, e.detail))?;
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    Ok(e)
}

/// 묶음(그림 바이트) 항목 수: hwpx는 `BinData/` 항목, hwp는 `/BinData/` 스트림.
fn bin_count(bytes: &[u8]) -> usize {
    if bytes.starts_with(b"PK") {
        match zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
            Ok(z) => z.file_names().filter_map(|n| n.ok()).filter(|n| n.starts_with("BinData/") && !n.ends_with('/')).count(),
            Err(_) => 0,
        }
    } else {
        cfb_streams(bytes).map_or(0, |m| m.keys().filter(|k| k.starts_with("/BinData/")).count())
    }
}

/// 쪽 그림 목록(`pictures`)을 모든 쪽에서 모은다.
fn page_items(e: &mut DocEngine) -> Result<Vec<bitgeul_core::protocol::PicItem>, String> {
    let n = e.page_count();
    let mut out = Vec::new();
    let all: Vec<u32> = (0..n).collect();
    for chunk in all.chunks(8) {
        let r = e.pictures(chunk).map_err(|err| format!("쪽 그림 목록 {:?} {}", err.code, err.detail))?;
        for p in r.pages {
            out.extend(p.pictures);
        }
    }
    Ok(out)
}

/// 자체 검사 ②③. 어긋나면 까닭.
fn self_check(orig: &[u8], out: &[u8], want: &Want) -> Result<(), String> {
    let eo = open(orig)?;
    let mut es = open(out)?;
    let mut exp = Exp { pics: pictures_of(&eo)?, text: text_walk(eo.core_for_test()) };
    want(&mut exp);
    exp.pics.sort_by_key(sort_key);
    let mut got = pictures_of(&es)?;
    got.sort_by_key(sort_key);
    // ② 그림 목록: 개수·자리·배치·크기·(옮긴 것은 오프셋)·바이트.
    if exp.pics.len() != got.len() {
        return Err(format!("그림 수: 기대 {} 저장본 {}", exp.pics.len(), got.len()));
    }
    for (w, g) in exp.pics.iter().zip(&got) {
        let same = w.para == g.para
            && w.cell == g.cell
            && w.pos == g.pos
            && w.place == g.place
            && w.w == g.w
            && w.h == g.h
            && w.hash == g.hash
            && w.off.is_none_or(|o| Some(o) == g.off);
        if !same {
            return Err(format!("그림이 뜻과 다름:\n    기대 {w:?}\n    저장본 {g:?}"));
        }
    }
    // 쪽 그림 목록: 글 뒤 그림을 뺀 모든 그림이 한 번씩 나오고 배치·크기가 같다(1px 안팎).
    let items = page_items(&mut es)?;
    for g in got.iter().filter(|g| g.place != "글 뒤로") {
        let at = PicRef { section: 0, para: g.para, cell: steps(&g.cell), control: g.control };
        let hits: Vec<_> = items.iter().filter(|i| i.at == at).collect();
        let [item] = hits.as_slice() else {
            return Err(format!("쪽 그림 목록에 {at:?}가 {}번 나옴", hits.len()));
        };
        let place = match g.place {
            "글자처럼" => Placement::Inline,
            "글 위에" => Placement::Front,
            _ => Placement::Wrap,
        };
        if item.placement != place {
            return Err(format!("쪽 그림 목록 배치 {:?} ≠ {:?}", item.placement, place));
        }
        let (wpx, hpx) = (g.w as f32 / 75.0, g.h as f32 / 75.0);
        if (item.width - wpx).abs() > 1.5 || (item.height - hpx).abs() > 1.5 {
            return Err(format!("쪽 그림 목록 크기 {}x{} ≠ {wpx}x{hpx}px", item.width, item.height));
        }
        for key in ["png", "png2", "jpg"] {
            let (b, pw, ph) = pic_bytes(key);
            if g.hash == Some(sha(&b)) && item.natural != Some([pw, ph]) {
                return Err(format!("원래 크기 {:?} ≠ {pw}x{ph}", item.natural));
            }
        }
    }
    // ③ 고치지 않은 문단의 글.
    let text = text_walk(es.core_for_test());
    if text != exp.text {
        let i = (0..text.len().max(exp.text.len())).find(|&i| text.get(i) != exp.text.get(i)).unwrap_or(0);
        return Err(format!("글이 다름(차례 {i}): 기대 {:?} 저장본 {:?}", exp.text.get(i), text.get(i)));
    }
    Ok(())
}

/// 한 항목 만들기. `Err`는 자체 검사·도구 오류(프로그램이 실패로 끝난다), 저장 거절은 `Ok(refused)`.
fn build(item: &Item, hwpx: bool) -> Result<Made, String> {
    let ext = if hwpx { "hwpx" } else { "hwp" };
    let file = format!("{ext}_{}.{ext}", item.id);
    let fail = |m: String| format!("{file}: {m}");
    let eo = open(&item.orig).map_err(&fail)?;
    let orig_pages = eo.page_count();
    let orig_found = pictures_of(&eo).map_err(&fail)?;
    let mut made = Made {
        id: item.id,
        file: file.clone(),
        what: item.what.clone(),
        look: item.look.clone(),
        limit: item.limit,
        bytes: None,
        refused: None,
        pages: (orig_pages, orig_pages, orig_pages),
        bins: (bin_count(&item.orig), bin_count(&item.orig)),
        same_as_orig: None,
    };
    let mut ctx = Ctx { e: open(&item.orig).map_err(&fail)?, now: 0, orig: orig_found };
    (item.run)(&mut ctx).map_err(&fail)?;
    made.pages.1 = ctx.e.page_count();
    // 저장 길: 보존 병합 → 단위 검사 → 검증(앱과 같다).
    let snap = ctx.e.export_for_save().map_err(|err| fail(format!("내보내기 {:?} {}", err.code, err.detail)))?;
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => {
            made.refused = Some(format!("병합: {err}"));
            return Ok(made);
        }
    };
    if let Err(f) = verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        made.refused = Some(format!("단위 검사: {f:?}"));
        return Ok(made);
    }
    match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(r) => made.pages.2 = r.page_count,
        Err(VerifyFailure::PageCount { preserved, r1 }) => {
            made.refused = Some(format!("쪽 수가 다름(보존본 {preserved}쪽, rhwp 저장본 {r1}쪽)"));
            return Ok(made);
        }
        Err(f) => {
            made.refused = Some(format!("검증: {f:?}"));
            return Ok(made);
        }
    }
    self_check(&item.orig, &out, &item.want).map_err(&fail)?;
    made.bins.1 = bin_count(&out);
    made.same_as_orig = Some(out == item.orig);
    made.bytes = Some(out);
    Ok(made)
}

// ---- 항목 ----

const WRAP: Placement = Placement::Wrap;
const INLINE: Placement = Placement::Inline;
const FRONT: Placement = Placement::Front;

fn place_name(p: Placement) -> &'static str {
    match p {
        Placement::Inline => "글자처럼",
        Placement::Wrap => "둘러싸기",
        Placement::Front => "글 위에",
    }
}

/// 문서 공통 설명: 시험 문서 모양.
const DOC: &str = "시험 문서는 1쪽 안팎: 문단 0 \"첫 문단\", 문단 1~4에 떠 있는 그림 하나씩(글 \"가나다라\"/\"마바사아\"/\"자차카타\"/글 없음), 문단 5 \"파하\", 문단 6 2×2 표(칸1~칸4, 칸2에 그림), 문단 7 \"표 뒤 문단\", 문단 8부터 \"채움 1\"… (0부터 셈)";

/// 본문 문단 `para`의 글 자리 `offset`에 `key` 그림을 `placement`로 넣는 항목.
#[allow(clippy::too_many_arguments)]
fn insert_item(
    id: &'static str,
    hwpx: bool,
    para: u32,
    offset: u32,
    key: &'static str,
    placement: Placement,
    what: &str,
    look: &str,
    limit: bool,
) -> Item {
    let (_, pw, ph) = pic_bytes(key);
    Item {
        id,
        what: format!("{what} (그림 {pw}×{ph}px, 배치 {})", place_name(placement)),
        look: look.to_string(),
        orig: picture_fixture(hwpx),
        run: Box::new(move |c| c.insert(body(para, offset), key, placement)),
        want: Box::new(move |x| x.add(para, vec![], offset, place_name(placement), None, key)),
        limit,
    }
}

const SEE_INLINE: &str = "그림이 말한 글자 사이에 글자처럼 끼어 있는가(앞뒤 글이 그림 옆에 이어지는가). 줄 높이가 그림만큼 커졌는가. 고치지 않은 다른 문단·표·그림이 원본 파일과 같은가";

fn items(hwpx: bool) -> Vec<Item> {
    let fx = picture_fixture(hwpx);
    let mut v = vec![
        Item {
            id: "00_orig",
            what: format!("받은 원본 그대로(견줄 기준). {DOC}"),
            look: "열리는가. 다른 파일을 이 파일과 견주어 본다".to_string(),
            orig: fx.clone(),
            run: Box::new(|_| Ok(())),
            want: Box::new(|_| {}),
            limit: false,
        },
        insert_item("A_inline_start", hwpx, 5, 0, "png", INLINE, "문단 5(\"파하\")의 글 처음(0)에 그림", &format!("그림이 \"파하\"의 앞에 있는가. {SEE_INLINE}"), false),
        insert_item("B_inline_middle", hwpx, 5, 1, "png", INLINE, "문단 5(\"파하\")의 글 가운데(\"파\"와 \"하\" 사이)에 그림", &format!("그림이 \"파\"와 \"하\" 사이에 있는가. {SEE_INLINE}"), false),
        insert_item("C_inline_end", hwpx, 5, 2, "png", INLINE, "문단 5(\"파하\")의 글 끝(2)에 그림", &format!("그림이 \"파하\"의 뒤에 있는가. {SEE_INLINE}"), false),
        Item {
            id: "D_inline_empty",
            what: "문단 5(\"파하\") 끝에서 문단을 나눠 빈 문단 6을 만든 뒤(표는 문단 7로 밀림) 그 빈 문단에 그림(글자처럼, 64×48px). 고치기 둘".to_string(),
            look: format!("\"파하\" 아래 빈 줄에 그림만 있는가. 표(문단 7)와 그 뒤 글이 그림 아래로 그대로 이어지는가. {SEE_INLINE}"),
            orig: fx.clone(),
            run: Box::new(|c| {
                c.cmd(EditCmd::SplitParagraph { at: body(5, 2) })?;
                c.insert(body(6, 0), "png", INLINE)
            }),
            want: Box::new(|x| {
                x.shift_from(6, 1);
                x.text.insert(6, String::new());
                x.add(6, vec![], 0, "글자처럼", None, "png");
            }),
            limit: false,
        },
        Item {
            id: "E_inline_cell",
            what: "표(문단 6) 칸1의 칸 문단 \"칸1\" 가운데(\"칸\"과 \"1\" 사이)에 그림(글자처럼, 64×48px)".to_string(),
            look: format!("그림이 칸1 안 \"칸\"과 \"1\" 사이에 있는가. 칸이 늘어나 표가 아래 글과 겹치지 않는가. 표 모양·다른 칸 글·칸2의 원래 그림이 원본과 같은가. {SEE_INLINE}"),
            orig: fx.clone(),
            run: Box::new(|c| c.insert(cell0(1), "png", INLINE)),
            want: Box::new(|x| x.add(T, vec![(0, 0, 0)], 1, "글자처럼", None, "png")),
            limit: false,
        },
        insert_item("F_png", hwpx, 8, 1, "png", INLINE, "문단 8(\"채움 1\")의 글 가운데(1)에 PNG 그림", &format!("PNG 그림이 보이는가(색 띠가 번지거나 깨지지 않는가). {SEE_INLINE}"), false),
        insert_item("F_jpeg", hwpx, 8, 1, "jpg", INLINE, "문단 8(\"채움 1\")의 글 가운데(1)에 JPEG 그림", &format!("JPEG 그림이 보이는가(색이 이상하거나 깨지지 않는가). {SEE_INLINE}"), false),
        insert_item("G_inline", hwpx, 9, 1, "png", INLINE, "문단 9(\"채움 2\")의 글 가운데(1)에 그림, 배치 글자처럼", "글자처럼: 그림이 글 속에 끼어 글과 함께 움직이는가", false),
        insert_item("G_wrap", hwpx, 9, 1, "png", WRAP, "문단 9(\"채움 2\")의 글 가운데(1)에 그림, 배치 둘러싸기(어울림)", "둘러싸기: 그림이 쪽 위에 떠 있고 글이 그림 둘레로 흐르는가. 그림이 \"채움 2\" 줄 근처에 있는가(쪽 어디에 놓이든 개체 속성을 열어 \"어울림\"인지 본다). 아래 글 줄이 그림 위에 겹치지 않는가", false),
        insert_item("G_front", hwpx, 9, 1, "png", FRONT, "문단 9(\"채움 2\")의 글 가운데(1)에 그림, 배치 글 위에", "글 위에: 그림이 글을 덮은 채 떠 있고 글 줄 배치는 그대로인가(그림이 글자를 가림). 개체 속성에서 \"글 앞으로\"인지 본다", false),
    ];

    // H 크기 바꾸기(본문 그림, 칸 그림), I 옮기기, Q 배치 바꾸기.
    v.push(Item {
        id: "H_resize_body",
        what: "문단 2(\"마바사아\")의 떠 있는 그림 크기를 가로·세로 세 배로 키움(1000×1000 → 3000×3000 HU, 약 13px → 40px)".to_string(),
        look: "그림이 세 배 크기(정사각형 그대로)인가. 위치(왼쪽 위 기준)가 그대로인가. 다른 그림·글이 원본과 같은가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(2, &vec![])?;
            c.cmd(set_pic(&f, Some(f.w * 3), Some(f.h * 3), 0, 0, None))
        }),
        want: Box::new(|x| {
            let f = x.get(2, &vec![], 0);
            f.w *= 3;
            f.h *= 3;
        }),
        limit: false,
    });
    v.push(Item {
        id: "H_resize_cell",
        what: "표(문단 6) 칸2의 그림(칸 문단 글 처음)을 가로·세로 세 배로 키움(1000×1000 → 3000×3000 HU)".to_string(),
        look: "칸2 안의 그림이 세 배 크기인가. 칸 높이가 그림에 맞게 늘고 표 테두리가 깨지지 않았는가. 다른 칸·표 뒤 글이 원본과 같은가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(T, &vec![(0, 1, 0)])?;
            c.cmd(set_pic(&f, Some(f.w * 3), Some(f.h * 3), 0, 0, None))
        }),
        want: Box::new(|x| {
            let f = x.get(T, &vec![(0, 1, 0)], 0);
            f.w *= 3;
            f.h *= 3;
        }),
        limit: false,
    });
    v.push(Item {
        id: "I_move",
        what: "문단 3(\"자차카타\")의 떠 있는 그림을 오른쪽으로 3000, 아래로 1500 HU(약 40px, 20px) 옮김".to_string(),
        look: "그림이 오른쪽 아래로 조금(약 1cm, 0.5cm) 옮겨졌는가. 크기는 그대로인가. 다른 그림·글이 원본과 같은가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(3, &vec![])?;
            c.cmd(set_pic(&f, None, None, 3000, 1500, None))
        }),
        want: Box::new(|x| {
            let f = x.get(3, &vec![], 2);
            let (a, b) = f.off.expect("원본 오프셋");
            f.off = Some((a + 3000, b + 1500));
        }),
        limit: false,
    });
    v.push(Item {
        id: "Q_placement_inline",
        what: "문단 1(\"가나다라\")의 떠 있는 그림을 글자처럼으로 바꿈(크기 그대로)".to_string(),
        look: "그림이 글자처럼 \"가나다라\" 끝에 붙었는가. 줄 높이가 그림만큼 커졌는가. 다른 문단은 원본과 같은가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(1, &vec![])?;
            c.cmd(set_pic(&f, None, None, 0, 0, Some(INLINE)))
        }),
        want: Box::new(|x| {
            let f = x.get(1, &vec![], 4);
            f.place = "글자처럼";
            f.off = None;
        }),
        limit: false,
    });
    v.push(Item {
        id: "Q_placement_front",
        what: "문단 4(글 없음)의 그림을 글 위에로 바꿈(크기 그대로)".to_string(),
        look: "그림이 글 위에 떠 있는가(개체 속성의 배치가 \"글 앞으로\"). 크기가 그대로인가. 다른 문단은 원본과 같은가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(4, &vec![])?;
            c.cmd(set_pic(&f, None, None, 0, 0, Some(FRONT)))
        }),
        want: Box::new(|x| {
            let f = x.get(4, &vec![], 0);
            f.place = "글 위에";
            f.off = None;
        }),
        limit: false,
    });

    // J 바꿔 끼우기: 지우고(고치기 하나) 같은 자리·크기에 JPEG를 넣는다(고치기 둘).
    v.push(Item {
        id: "J_replace",
        what: "문단 3(\"자차카타\")의 그림을 지운 뒤 같은 글 자리(2)에 같은 크기·같은 배치로 JPEG 그림을 넣음. 고치기 둘(앱에는 바꾸기 명령이 없다)".to_string(),
        look: "그림이 JPEG(80×60px 색 그림)로 바뀌었고 \"자차\"와 \"카타\" 사이에 있는가. 크기가 원래 그림과 같은가. 옛 그림 흔적이 없는가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(3, &vec![])?;
            c.cmd(EditCmd::DeletePicture { target: pic_ref(&f) })?;
            let name = c.e.put_picture(pic_bytes("jpg").0).map_err(|e| format!("올리기 {:?}", e.code))?.name;
            c.cmd(EditCmd::InsertPicture { at: body(3, f.pos), name, width: Some(f.w), height: Some(f.h), placement: WRAP })
        }),
        want: Box::new(|x| {
            let old = x.remove(3, &vec![], 2);
            x.add(3, vec![], 2, "둘러싸기", Some((old.w, old.h)), "jpg");
        }),
        limit: false,
    });
    // K 지우기.
    v.push(Item {
        id: "K_delete_body",
        what: "문단 3(\"자차카타\")의 그림을 지움".to_string(),
        look: "그림이 없고 흔적(빈 칸·테두리)이 없는가. \"자차카타\" 글이 그대로인가. 다른 그림 셋(문단 1·2·4)과 칸2 그림이 그대로인가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(3, &vec![])?;
            c.cmd(EditCmd::DeletePicture { target: pic_ref(&f) })
        }),
        want: Box::new(|x| {
            x.remove(3, &vec![], 2);
        }),
        limit: false,
    });
    v.push(Item {
        id: "K_delete_cell",
        what: "표(문단 6) 칸2의 그림을 지움".to_string(),
        look: "칸2 글(\"칸2\")만 남고 그림 흔적이 없는가. 표 모양이 그대로인가. 본문 그림 넷이 그대로인가".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            let f = c.orig_pic(T, &vec![(0, 1, 0)])?;
            c.cmd(EditCmd::DeletePicture { target: pic_ref(&f) })
        }),
        want: Box::new(|x| {
            x.remove(T, &vec![(0, 1, 0)], 0);
        }),
        limit: false,
    });

    // L 둘 넣기, M 같은 그림 두 번.
    v.push(Item {
        id: "L_two_pictures",
        what: "문단 5(\"파하\") 처음(0)에 PNG 64×48px, 끝(2)에 JPEG 80×60px(글자처럼). 고치기 둘".to_string(),
        look: format!("\"파하\" 앞에 PNG, 뒤에 JPEG가 있는가. {SEE_INLINE}"),
        orig: fx.clone(),
        run: Box::new(|c| {
            c.insert(body(5, 0), "png", INLINE)?;
            c.insert(body(5, 2), "jpg", INLINE)
        }),
        want: Box::new(|x| {
            x.add(5, vec![], 0, "글자처럼", None, "png");
            x.add(5, vec![], 2, "글자처럼", None, "jpg");
        }),
        limit: false,
    });
    v.push(Item {
        id: "M_same_twice",
        what: "같은 PNG(64×48px)를 문단 5(\"파하\") 처음(0)과 문단 8(\"채움 1\") 처음(0)에 두 번(글자처럼). 고치기 둘".to_string(),
        look: format!("같은 그림 둘이 두 자리에 모두 보이는가(하나만 보이거나 둘이 바뀌지 않는가). {SEE_INLINE}"),
        orig: fx.clone(),
        run: Box::new(|c| {
            c.insert(body(5, 0), "png", INLINE)?;
            c.insert(body(8, 0), "png", INLINE)
        }),
        want: Box::new(|x| {
            x.add(5, vec![], 0, "글자처럼", None, "png");
            x.add(8, vec![], 0, "글자처럼", None, "png");
        }),
        limit: false,
    });
    // N 그림 + 다른 문단 글 고침.
    v.push(Item {
        id: "N_picture_and_text",
        what: "문단 5(\"파하\") 가운데에 그림(글자처럼), 그리고 문단 8(\"채움 1\") 처음에 글 \"가나\" 넣기. 고치기 둘".to_string(),
        look: format!("문단 8이 \"가나채움 1\"로 보이는가. 그림이 \"파\"와 \"하\" 사이에 있는가. 그림 문단·글 문단 말고는 원본과 같은가. {SEE_INLINE}"),
        orig: fx.clone(),
        run: Box::new(|c| {
            c.insert(body(5, 1), "png", INLINE)?;
            c.cmd(EditCmd::InsertText { at: body(8, 0), text: "가나".to_string() })
        }),
        want: Box::new(|x| {
            x.add(5, vec![], 1, "글자처럼", None, "png");
            let i = x.text_index("채움 1");
            x.text[i] = "가나채움 1".to_string();
        }),
        limit: false,
    });
    // O 넣었다가 되돌리기.
    v.push(Item {
        id: "O_insert_then_undo",
        what: "문단 5(\"파하\") 가운데에 그림을 넣고 곧바로 되돌린 뒤 저장(고친 것이 없는 것과 같아야 한다)".to_string(),
        look: "00_orig와 같은 문서로 보이는가(그림이 늘지 않았는가, 쪽 수·서식이 같은가). 안내문의 \"받은 파일과 바이트가 같은가\" 줄을 함께 본다".to_string(),
        orig: fx.clone(),
        run: Box::new(|c| {
            c.insert(body(5, 1), "png", INLINE)?;
            c.undo()
        }),
        want: Box::new(|_| {}),
        limit: false,
    });
    // P1 알려진 한계 하나: 쪽 가운데 둘러싸기(어울림) 그림. hwpx는 다시 연 R1이 우리 화면과 달리 그려진다.
    v.push(insert_item(
        "P1_limit_wrap_middle",
        hwpx,
        5,
        1,
        "png",
        WRAP,
        "[알려진 한계] 문단 5(\"파하\")의 글 가운데(1)에 그림, 배치 둘러싸기(어울림)",
        "우리 앱에서는 이렇게 보인다: 그림이 쪽 위에 뜨고 \"파하\" 문단과 뒤따르는 줄이 그림을 비켜 흐른다(우리 앱의 쪽 그림). 한컴에서는 어떻게 보이는지 알려 주세요: 그림 둘레로 글이 흐르는가, 글이 그림과 겹치는가, 줄이 어색하게 끊기는가. hwpx에서는 저장한 파일을 다시 읽으면 어울림 띠 줄이 그림을 비켜 가지 않는 것이 알려져 있다(우리 쪽 시험이 무시된 채 남아 있음)",
        true,
    ));
    v
}

/// 알려진 한계 둘째: 한/글이 만든 문서처럼 hwp에 rhwp 줄 표지(`/RhwpLineSegTags`)가 없을 때 쪽 가운데 둘러싸기.
fn untagged_hwp() -> Result<Vec<u8>, String> {
    let mut c = cfb::CompoundFile::open(std::io::Cursor::new(picture_fixture(false))).map_err(|e| format!("cfb 열기: {e}"))?;
    c.remove_stream("/RhwpLineSegTags").map_err(|e| format!("표지 지우기: {e}"))?;
    c.flush().map_err(|e| format!("cfb 쓰기: {e}"))?;
    Ok(c.into_inner().into_inner())
}

fn untagged_items() -> Result<Vec<Item>, String> {
    let orig = untagged_hwp()?;
    Ok(vec![
        Item {
            id: "P2_orig_untagged",
            what: "[알려진 한계 2의 원본] 한/글이 만든 문서처럼 rhwp 줄 표지 스트림을 뺀 시험 문서(00_orig와 글·그림은 같다)".to_string(),
            look: "열리는가. 00_orig와 같은 모양인가".to_string(),
            orig: orig.clone(),
            run: Box::new(|_| Ok(())),
            want: Box::new(|_| {}),
            limit: false,
        },
        Item {
            id: "P2_limit_wrap_middle_untagged",
            what: "[알려진 한계] 위 표지 없는 문서의 문단 5(\"파하\") 글 가운데(1)에 그림, 배치 둘러싸기(어울림)".to_string(),
            look: "우리 앱은 쪽 수가 달라지는 이 경우 저장을 거절한다(\"거절됨\"으로 적혀 있으면 파일이 없다). 파일이 있다면: 한컴에서 그림 둘레로 글이 흐르는지, 표(문단 6)와 쪽 수가 00_orig와 같은지 알려 주세요".to_string(),
            orig,
            run: Box::new(|c| c.insert(body(5, 1), "png", WRAP)),
            want: Box::new(|x| x.add(5, vec![], 1, "둘러싸기", None, "png")),
            limit: true,
        },
    ])
}

// ---- 안내문 ----

fn guide(all: &[Made]) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# 빛글 그림 넣기(M3c) — 한컴 한글 확인 꾸러미\n");
    let _ = writeln!(
        s,
        "모두 빛글 시험 문서와 시험 그림(빛글 시험 도구가 만든 PNG·JPEG)으로 만들었습니다. 고친 파일은 빛글이 저장하는 길\n\
         (고치기 → 보존 저장 병합 → 단위 검사 → 검증) 그대로 만든 것이고, 파일마다 만든 뒤 다시 열어 **뜻한 문단·뜻한 자리에 그림이 있는지**\n\
         (자리·배치·크기·그림 바이트)와 **고치지 않은 문단의 글이 원본과 같은지** 확인한 것만 넣었습니다.\n\
         시험 문서는 1쪽이 거의 꽉 차 있어, 줄이 늘어나는 고침(글자처럼 그림 등)은 끝 줄이 2쪽으로 넘어갑니다(표의 쪽 수 열). 고치지 않은 부분은 원본 바이트 그대로입니다. 파일 이름의 `hwp_`·`hwpx_`는 형식, 다음 글자(A, B, …)는 항목입니다.\n"
    );
    let _ = writeln!(s, "{DOC}.\n");
    let _ = writeln!(s, "## 먼저 이 파일부터\n");
    let _ = writeln!(s, "`hwp_00_orig.hwp`, `hwpx_00_orig.hwpx`는 받은 원본 그대로입니다(견줄 기준). 이 파일이 한컴에서 정상으로 열려야 아래 비교가 뜻을 가집니다.\n");
    let _ = writeln!(s, "## 파일마다 볼 것(공통)\n");
    for l in [
        "오류·손상 경고·\"복구\" 물음 없이 열리는가.",
        "그림이 말한 자리에, 말한 크기로 보이는가(파일 표의 \"무엇을 고쳤나\" 참고).",
        "글이 그림 둘레로 뜻대로 흐르는가(글자처럼은 글 사이에 끼고, 둘러싸기는 그림 곁으로 흐르고, 글 위에는 글을 덮는다).",
        "고치지 않은 곳(다른 문단·표·그림·쪽 나눔)이 `00_orig` 파일과 같은가.",
        "그림을 눌러 개체 속성을 열 수 있는가(크기와 배치가 표에 적힌 것과 같은가).",
        "\"다른 이름으로 저장\"이 되는가.",
    ] {
        let _ = writeln!(s, "- {l}");
    }
    let _ = writeln!(s, "\n## 파일\n");
    let _ = writeln!(s, "| 파일 | 무엇을 고쳤나 | 한컴에서 볼 것 | 쪽 수(원본/편집 직후/저장본) | 그림 묶음 수(원본→저장본) |");
    let _ = writeln!(s, "|---|---|---|---|---|");
    let cell = |t: &str| t.replace('|', "/").replace('\n', " ");
    for m in all.iter().filter(|m| m.bytes.is_some() && !m.limit) {
        let _ = writeln!(
            s,
            "| `{}` | {} | {} | {}/{}/{} | {}→{} |",
            m.file,
            cell(&m.what),
            cell(&m.look),
            m.pages.0,
            m.pages.1,
            m.pages.2,
            m.bins.0,
            m.bins.1
        );
    }
    let _ = writeln!(s, "\n### 넣었다가 되돌린 파일(O)\n");
    for m in all.iter().filter(|m| m.id == "O_insert_then_undo") {
        match (&m.bytes, m.same_as_orig) {
            (Some(_), Some(true)) => {
                let _ = writeln!(s, "- `{}`: 받은 파일과 바이트가 **같음**(고친 것이 없는 것과 같다).", m.file);
            }
            (Some(_), _) => {
                let _ = writeln!(s, "- `{}`: 받은 파일과 바이트가 **다름**(그림·글·쪽 수는 원본과 같다고 확인했다. 한컴에서 `00_orig`와 같은 문서로 보이는지 봐 주세요).", m.file);
            }
            (None, _) => {
                let _ = writeln!(s, "- `{}`: 거절됨: {}", m.file, m.refused.as_deref().unwrap_or("?"));
            }
        }
    }
    let _ = writeln!(s, "\n## 알려진 한계 확인(우리 앱에서는 이렇게 보인다 / 한컴에서는 어떻게 보이는지 알려 주세요)\n");
    for m in all.iter().filter(|m| m.limit) {
        match &m.bytes {
            Some(_) => {
                let _ = writeln!(s, "- `{}`: {}\n  - {}", m.file, m.what, m.look);
            }
            None => {
                let _ = writeln!(s, "- `{}`: {}\n  - 거절됨: {}", m.file, m.what, m.refused.as_deref().unwrap_or("?"));
            }
        }
    }
    let refused: Vec<_> = all.iter().filter(|m| m.refused.is_some() && !m.limit).collect();
    if !refused.is_empty() {
        let _ = writeln!(s, "\n## 저장이 거절되어 만들지 않은 항목\n");
        for m in refused {
            let _ = writeln!(s, "- `{}`: 거절됨: {}", m.file, m.refused.as_deref().unwrap_or("?"));
        }
    }
    let _ = writeln!(s, "\n## 알려진 한계(짧게)\n");
    for l in [
        "그림 자르기·돌리기·밝기·캡션은 아직 없습니다. 글 뒤로 두는 배치는 고르지 못합니다(원래 있던 것은 그대로 둡니다).",
        "글자처럼 둔 그림을 끌어 다른 문단으로 옮기기, 쪽을 넘겨 옮기기는 없습니다.",
        "hwp에서 그림을 지우면 그림 묶음(BinData) 스트림이 비어 있는 채로 남을 수 있습니다. 한컴이 문제 없이 여는지 `K_*` 파일에서 봐 주세요.",
        "hwpx에 새 그림을 넣으면 그림 항목과 `content.hpf` 한 줄만 더하고 `META-INF/manifest.xml`은 건드리지 않습니다. 한컴이 문제 없이 여는지 `A`~`G` 등 hwpx 파일에서 봐 주세요.",
        "그림 바이트는 줄이거나 다시 압축하지 않고 그대로 넣습니다(PNG·JPG·GIF·BMP, 20MB까지).",
        "아래 한계 둘: 쪽 가운데에 둘러싸기 그림을 넣을 때 hwpx 저장본을 다시 읽으면 어울림 띠 줄이 그림을 비켜 가지 않는 경우(P1), 한/글이 만든 hwp처럼 줄 표지가 없는 문서에서 같은 경우 쪽 수가 달라 저장을 거절하는 경우(P2).",
    ] {
        let _ = writeln!(s, "- {l}");
    }
    s
}

fn run(out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("폴더 만들기: {e}"))?;
    let mut all: Vec<Made> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for hwpx in [false, true] {
        let mut list = items(hwpx);
        if !hwpx {
            list.extend(untagged_items()?);
        }
        for item in &list {
            match build(item, hwpx) {
                Ok(m) => all.push(m),
                Err(why) => failures.push(why),
            }
        }
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for m in &all {
        match (&m.bytes, &m.refused) {
            (Some(b), _) => {
                std::fs::write(out_dir.join(&m.file), b).map_err(|e| format!("{} 쓰기: {e}", m.file))?;
                *counts.entry("만들어짐").or_default() += 1;
                println!(
                    "{:<44} 만들어짐  쪽 {}/{}/{}  묶음 {}→{}{}",
                    m.file,
                    m.pages.0,
                    m.pages.1,
                    m.pages.2,
                    m.bins.0,
                    m.bins.1,
                    match m.same_as_orig {
                        Some(true) if m.id == "O_insert_then_undo" => "  [받은 파일과 같음]",
                        Some(false) if m.id == "O_insert_then_undo" => "  [받은 파일과 다름]",
                        _ => "",
                    }
                );
            }
            (None, why) => {
                *counts.entry("거절됨").or_default() += 1;
                println!("{:<44} 거절됨: {}", m.file, why.as_deref().unwrap_or("?"));
            }
        }
    }
    if !failures.is_empty() {
        for f in &failures {
            eprintln!("자체 검사 실패: {f}");
        }
        return Err(format!("자체 검사에서 {}개가 어긋나 꾸러미를 완성하지 않았습니다", failures.len()));
    }
    std::fs::write(out_dir.join("읽어보기.md"), guide(&all)).map_err(|e| format!("읽어보기 쓰기: {e}"))?;
    println!("{}에 파일 {}개와 읽어보기.md를 썼습니다(거절 {}).", out_dir.display(), counts.get("만들어짐").unwrap_or(&0), counts.get("거절됨").unwrap_or(&0));
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        eprintln!("사용법: m3c_hancom <out_dir>");
        return ExitCode::from(2);
    }
    match run(Path::new(&args[1])) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("꾸러미를 만들지 못했습니다: {e}");
            ExitCode::FAILURE
        }
    }
}
