//! ODT의 목록 고치기(`odt/lists.rs`, `odt/weave.rs`, `engine/lists.rs`, 세션 길). 화면에 보이는 기호와 번호가 저장본의 것과 같고, 고치지 않은 곳의
//! 바이트가 그대로이며, 되돌리면 받은 바이트인지 본다. `odt_samples/lists.odt`는 우리가 지은 글을 LibreOffice가 적은 것이다.
//! `cargo test -p bitgeul-core --all-features --test odt_list`

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::odt::{self, ListSpot, OdtEdits, OdtMap, Seat, Span, VerifyMismatch, FRESH};
use bitgeul_core::protocol::{BlockKind, CharProps, DocStatus, EditCmd, ErrorCode, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{make_odt_with_content, odt_content_xml, outline};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);
const LO: &[u8] = include_bytes!("odt_samples/lists.odt");

struct Env {
    m: DocManager,
    dir: TempDir,
    _data: TempDir,
}

fn env() -> Env {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, _data: data }
}

impl Env {
    fn ready(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    }

    fn file(&self, bytes: Vec<u8>) -> Doc<'_> {
        let path = self.dir.path().join("글.odt");
        std::fs::write(&path, &bytes).unwrap();
        Doc { e: self, id: self.ready(&path), path, orig: bytes }
    }

    /// 목록 스타일 셋(`B` 글머리표, `N` 번호, `R` 괄호 친 로마자)이 있는 문서.
    fn open(&self, body: &str) -> Doc<'_> {
        self.file(doc(body))
    }

    /// 문단마다 "기호 글"(목록은 깊이마다 두 칸씩 들여 쓰고, 이어지는 문단의 기호는 `…`다)과 첫 줄의 왼쪽 자리.
    fn lines(&self, id: &str) -> (Vec<String>, Vec<i32>) {
        let out = Arc::new(Mutex::new(None));
        let o = out.clone();
        self.m
            .engine_for_test(id, move |e| {
                let core = e.core_for_test();
                let line = |(mark, text): (Option<(String, u8)>, String)| match mark {
                    None => text,
                    Some((m, d)) => format!("{}{} {text}", "  ".repeat(usize::from(d)), if m.is_empty() { "…" } else { &m }),
                };
                let shapes = &core.document().doc_info.para_shapes;
                let left = core.document().sections[0].paragraphs.iter().map(|p| &shapes[usize::from(p.para_shape_id)]).map(|s| (s.margin_left + s.indent) / 100).collect();
                *o.lock().unwrap() = Some((outline(core).into_iter().map(line).collect(), left));
            })
            .unwrap();
        let v = out.lock().unwrap().take();
        v.unwrap()
    }
}

struct Doc<'a> {
    e: &'a Env,
    id: String,
    path: PathBuf,
    orig: Vec<u8>,
}

impl Doc<'_> {
    fn edit(&self, cmds: Vec<EditCmd>) -> Result<(u32, u32), ErrorCode> {
        let r = self.e.m.edit(&self.id, cmds)?;
        Ok((r.caret.pos.para, r.caret.pos.offset))
    }

    /// 고치고 그 뒤의 커서를 준다.
    #[track_caller]
    fn ok(&self, cmd: EditCmd) -> (u32, u32) {
        let said = format!("{cmd:?}");
        self.edit(vec![cmd]).unwrap_or_else(|e| panic!("{e:?}: {said}\n{:#?}", self.lines()))
    }

    fn lines(&self) -> Vec<String> {
        self.e.lines(&self.id).0
    }

    #[track_caller]
    fn shows(&self, want: &[&str]) {
        assert_eq!(self.lines(), want);
    }

    /// 저장하고 본문 바이트를 준다. 다시 연 화면의 기호와 번호, 여백이 지금 화면과 같은지도 본다.
    #[track_caller]
    fn save(&self) -> String {
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved, "{:#?}", self.lines());
        let copy = self.path.with_extension("copy.odt");
        std::fs::copy(&self.path, &copy).unwrap();
        let again = self.e.ready(&copy);
        let body = body_of(&std::fs::read(&self.path).unwrap());
        assert_eq!(self.e.lines(&again), self.e.lines(&self.id), "다시 연 화면 = 지금 화면\n{body}");
        self.e.m.close(&again).unwrap();
        body
    }

    #[track_caller]
    fn undo(&self) {
        assert!(self.e.m.undo(&self.id).unwrap().is_some());
    }

    /// 모두 되돌리면 받은 바이트다.
    #[track_caller]
    fn back(&self) {
        while self.e.m.undo(&self.id).unwrap().is_some() {}
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved);
        assert!(std::fs::read(&self.path).unwrap() == self.orig, "되돌리면 받은 바이트");
    }

    /// `cmd` 하나만 하고 저장한 본문을 준 뒤 되돌린다. 화면도 본다.
    #[track_caller]
    fn once(&self, cmd: EditCmd, want: &[&str]) -> String {
        self.ok(cmd);
        self.shows(want);
        let out = self.save();
        self.undo();
        self.back();
        out
    }
}

fn content(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name("content.xml").unwrap(), &mut s).unwrap();
    s
}

fn body_of(bytes: &[u8]) -> String {
    let xml = content(bytes);
    let from = xml.find("<office:text").unwrap();
    let from = from + xml[from..].find('>').unwrap() + 1;
    xml[from..xml.find("</office:text>").unwrap()].to_owned()
}

fn at(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn put(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: at(para, offset), text: text.into() }
}

fn cut(from: (u32, u32), to: (u32, u32)) -> EditCmd {
    EditCmd::DeleteRange { from: at(from.0, from.1), to: at(to.0, to.1) }
}

fn enter(para: u32, offset: u32) -> EditCmd {
    EditCmd::SplitParagraph { at: at(para, offset) }
}

fn join(para: u32) -> EditCmd {
    EditCmd::JoinWithPrevious { at: at(para, 0) }
}

fn set(from: u32, to: u32, block: BlockKind) -> EditCmd {
    EditCmd::SetBlockKind { start: at(from, 0), end: at(to, 0), block }
}

/// 목록 스타일 하나. 수준마다 글머리표 하나나 번호 꼴(`1.`, `(가)`, `a)#2`: 함께 보일 수준 수, `1.@3`: 첫 번호)이다.
fn list_style(name: &str, levels: &[&str]) -> String {
    const DIGITS: &[(char, &str)] = &[('1', "1"), ('I', "I"), ('i', "i"), ('A', "A"), ('a', "a"), ('가', "가, 나, 다, ..."), ('ㄱ', "ㄱ, ㄴ, ㄷ, ..."), ('①', "①, ②, ③, ...")];
    let mut out = format!("<text:list-style style:name=\"{name}\">");
    for (n, level) in (1..).zip(levels) {
        let (mark, start) = level.split_once('@').unwrap_or((level, "1"));
        let (mark, shown) = mark.split_once('#').unwrap_or((mark, "1"));
        let place = format!("<style:list-level-properties text:space-before=\"{n}cm\" text:min-label-width=\"0.6cm\"/>");
        out += &match DIGITS.iter().find_map(|(c, f)| mark.split_once(*c).map(|(a, b)| (a, b, f))) {
            None => format!("<text:list-level-style-bullet text:level=\"{n}\" text:bullet-char=\"{mark}\">{place}</text:list-level-style-bullet>"),
            Some((a, b, f)) => format!(
                "<text:list-level-style-number text:level=\"{n}\" style:num-prefix=\"{a}\" style:num-suffix=\"{b}\" style:num-format=\"{f}\" text:display-levels=\"{shown}\" text:start-value=\"{start}\">{place}</text:list-level-style-number>"
            ),
        };
    }
    out + "</text:list-style>"
}

fn styles() -> String {
    list_style("B", &["•", "◦", "▪"]) + &list_style("N", &["1.", "a)", "i.#2"]) + &list_style("R", &["(I)", "가."])
}

fn doc_with(styles: &str, body: &str) -> Vec<u8> {
    let xml = odt_content_xml(body)
        .replace("<office:automatic-styles/>", &format!("<office:automatic-styles>{styles}</office:automatic-styles>"))
        .replace(" xmlns:text=", " xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:text=");
    make_odt_with_content(&xml)
}

fn doc(body: &str) -> Vec<u8> {
    doc_with(&styles(), body)
}

fn p(text: &str) -> String {
    format!("<text:p text:style-name=\"S\">{text}</text:p>")
}

fn li(inner: &str) -> String {
    format!("<text:list-item>{inner}</text:list-item>")
}

fn list(style: &str, more: &str, items: &str) -> String {
    let style = if style.is_empty() { String::new() } else { format!(" text:style-name=\"{style}\"") };
    format!("<text:list{style}{more}>{items}</text:list>")
}

/// 글마다 항목 하나.
fn lis(texts: &[&str]) -> String {
    texts.iter().map(|t| li(&p(t))).collect()
}

/// 앞뒤에 본문이 있는 문서의 본문.
fn between(inner: &str) -> String {
    p("앞") + inner + &p("뒤")
}

// ───────────────────────── 보이기 ─────────────────────────

/// LibreOffice가 적은 문서의 기호와 번호가 LibreOffice의 것과 같다: 겹 목록, 이어지는 문단, 이어 세기, 번호 없는 머리말, 정한 번호, 가나다.
#[test]
fn a_libreoffice_document_shows_its_marks() {
    let e = env();
    let d = e.file(LO.to_vec());
    d.shows(&[
        "번호 붙은 제목",
        "머리 글",
        "• 사과",
        "• 배",
        "  ◦ 신고배",
        "  ◦ 돌배",
        "• 감",
        "사이 하나",
        "1. 하나",
        "2. 둘",
        "… 둘에 이어지는 문단",
        "  a) 안쪽 에이",
        "    2.a.1. 더 안쪽",
        "  b) 안쪽 비",
        "사이 둘",
        "3. 이어서 셋",
        "… 번호 없는 머리말",
        "(I) 로마 하나",
        "(V) 로마 다섯",
        "(VI) 로마 여섯",
        "사이 셋",
        "4. 멀리서 넷",
        "가. 첫 갈래",
        "  ㄷ. 셋째 자음부터",
        "나. 둘째 갈래",
        "둘째 제목",
        "끝 글",
    ]);
    d.back();
}

/// 풀 수 없는 목록은 앞처럼 잠긴다. 그 목록을 잇는 목록도 몇부터인지 몰라 잠긴다.
#[test]
fn lists_that_cannot_be_followed_stay_locked() {
    let e = env();
    let heading = "<text:h text:style-name=\"H\" text:outline-level=\"1\">제목</text:h>";
    let shut = list("N", " xml:id=\"a\"", &(li(heading) + &li(&p("글"))));
    let on = list("N", " text:continue-list=\"a\"", &lis(&["이어"]));
    let open = list("N", "", &lis(&["하나"]));
    let d = e.open(&between(&(shut.clone() + &on + &open + &list("없는스타일", "", &lis(&["모름"])))));
    assert_eq!(d.lines()[2..], ["이어", "1. 하나", "모름", "뒤"]);
    for at in [1, 2, 4] {
        assert_eq!(d.edit(vec![put(at, 0, "새")]), Err(ErrorCode::PartLocked), "{at}");
    }
    // 잠긴 목록 곁의 고침은 그 바이트를 건드리지 않는다.
    d.ok(enter(3, 2));
    assert!(d.save().contains(&(shut + &on + &list("N", "", &lis(&["하나", ""])))));
    d.back();
}

/// 잠긴 목록이 앞의 목록을 이어 세면, 그 이음이 끊기는 고침은 받지 않는다. 앞의 목록이 줄어 풀 수 있게 되는 것은 괜찮다.
#[test]
fn a_locked_list_keeps_counting_from_the_one_before() {
    let e = env();
    let shut = list("N", "", &li("<text:h text:style-name=\"H\" text:outline-level=\"1\">제목</text:h>"));
    let on = list("N", " text:continue-numbering=\"true\"", &lis(&["이어"]));
    let d = e.open(&(shut + &p("사이") + &on + &p("뒤")));
    assert_eq!(d.edit(vec![set(1, 1, BlockKind::Bullet)]), Err(ErrorCode::OdtEditUnsupported));
    d.ok(set(3, 3, BlockKind::Bullet));
    d.save();
    d.back();

    // 사이의 다른 목록이 없어지면 뒤의 목록이 잠긴 목록을 이어 세게 된다: 화면의 번호와 달라지므로 받지 않는다.
    let shut = list("N", "", &li("<text:h text:style-name=\"H\" text:outline-level=\"1\">제목</text:h>"));
    let d = e.open(&(shut + &p("사이") + &list("R", "", &lis(&["딴"])) + &on + &p("뒤")));
    assert_eq!(d.lines()[1..], ["사이", "(I) 딴", "1. 이어", "뒤"]);
    assert_eq!(d.edit(vec![set(2, 2, BlockKind::Body)]), Err(ErrorCode::OdtEditUnsupported));
    d.ok(put(3, 0, "새"));
    d.save();
    d.back();

    // 열다섯째 `가나다` 번호는 화면과 LibreOffice가 달라 잠긴다. 앞의 항목을 지우면 열넷째가 된다.
    let texts: Vec<String> = (1..=14).map(|n| format!("글{n}")).collect();
    let many = list("R", " xml:id=\"a\"", &li(&(p("로마") + &list("", "", &lis(&texts.iter().map(String::as_str).collect::<Vec<_>>())))));
    let on = list("R", " text:continue-list=\"a\"", &li(&list("", "", &lis(&["열다섯째"]))));
    let d = e.open(&(many + &p("사이") + &on));
    assert_eq!(d.lines()[14..], ["  하. 글14", "사이", "열다섯째"]);
    assert_eq!(d.edit(vec![put(16, 0, "새")]), Err(ErrorCode::PartLocked));
    d.ok(join(5));
    // 잠긴 목록은 이 화면에서는 잠긴 채고, 다시 열면 풀린다.
    assert_eq!(e.m.save_now(&d.id).unwrap(), SaveState::Saved);
    let out = body_of(&std::fs::read(&d.path).unwrap());
    assert!(out.ends_with(&on), "{out}");
    assert_eq!(e.open(&out).lines()[13..], ["  파. 글14", "사이", "  하. 열다섯째"]);
    d.back();
}

/// 줄마다 목록 하나를 둔 문서가 보이는 것. 잠긴 목록이면 `shut`이다.
#[track_caller]
fn counts(e: &Env, body: &str, want: &[&str]) {
    let d = e.open(&(body.to_owned() + &p("끝")));
    d.shows(&[want, &["끝"]].concat());
    d.back();
    e.m.close(&d.id).unwrap();
}

/// 항목을 세는 법이 LibreOffice와 같다(기대는 모두 LibreOffice가 보인 것이다).
#[test]
fn items_are_counted_the_way_libreoffice_does() {
    let e = env();
    let inner = |t: &[&str]| list("", "", &lis(t));
    let first = list("N", " xml:id=\"x\"", &li(&(p("하나") + &inner(&["가", "나"]))));
    let on = |items: &str| first.clone() + &p("사이") + &list("N", " text:continue-list=\"x\"", items);
    let head = ["1. 하나", "  a) 가", "  b) 나", "사이"];
    // 안쪽 목록부터 시작하는 항목은 안쪽 번호를 잇고, 보이지 않아도 바깥 항목 하나로 센다.
    counts(&e, &on(&(li(&inner(&["다"])) + &li(&p("셋")))), &[&head[..], &["  c) 다", "2. 셋"]].concat());
    counts(&e, &list("N", "", &(li(&inner(&["가"])) + &li(&p("둘")))), &["  a) 가", "2. 둘"]);
    // 안쪽 목록 뒤의 문단은 번호가 없고, 그 항목이 정한 번호도 쓰이지 않는다.
    let odd = format!("<text:list-item text:start-value=\"5\">{}{}</text:list-item>", inner(&["가"]), p("뒤 문단"));
    counts(&e, &list("N", "", &(odd + &li(&p("둘")))), &["  a) 가", "… 뒤 문단", "2. 둘"]);
    // 번호 없는 머리의 문단이 하나면 그 아래의 안쪽 항목 때문에 하나를 센 것이고, 둘이면 세지 않는다.
    let head = |body: &str| format!("<text:list-header>{body}</text:list-header>");
    let two = p("머리") + &p("머리 둘");
    counts(&e, &list("N", "", &(head(&p("머리")) + &li(&inner(&["가"])) + &li(&p("둘")))), &["… 머리", "  a) 가", "2. 둘"]);
    counts(&e, &list("N", "", &(head(&two) + &li(&inner(&["가"])) + &li(&p("둘")))), &["… 머리", "… 머리 둘", "  a) 가", "1. 둘"]);
    counts(&e, &list("N", "", &(head(&(two.clone() + &inner(&["가"]))) + &li(&p("둘")))), &["… 머리", "… 머리 둘", "  a) 가", "1. 둘"]);
    counts(&e, &list("N", "", &(head(&(p("머리") + &inner(&["가"]) + &p("머리 둘"))) + &li(&p("둘")))), &["… 머리", "  a) 가", "… 머리 둘", "2. 둘"]);
    // 수준마다의 첫 번호와 건너뛴 수준.
    let styles = list_style("S", &["1.@4", "a)@3", "i.#2"]) + &list_style("G", &["•", "(1)", "1.#2", "A.#3"]) + &list_style("Z", &["1.", "a)", "A.#3"]) + &list_style("H", &["1.", "a)", "i."]);
    let styled = |body: &str, want: &[&str]| {
        let d = e.file(doc_with(&styles, &(body.to_owned() + &p("끝"))));
        d.shows(&[want, &["끝"]].concat());
        e.m.close(&d.id).unwrap();
    };
    styled(&list("S", "", &(li(&p("가")) + &li(&(p("나") + &inner(&["다"]))))), &["4. 가", "5. 나", "  c) 다"]);
    styled(&list("S", "", &(li(&inner(&["다"])) + &li(&p("나")))), &["  c) 다", "5. 나"]);
    // 함께 보일 바깥 수준이 글머리표면 그 자리만 남는다.
    let deep = list("G", "", &li(&(p("가") + &list("", "", &li(&(p("나") + &list("", "", &li(&(p("다") + &inner(&["라"]))))))))));
    styled(&deep, &["• 가", "  (1) 나", "    1.1. 다", "      1.1.A. 라"]);
    let deep = list("Z", "", &li(&(p("가") + &list("", "", &li(&(p("나") + &inner(&["다"])))))));
    styled(&deep, &["1. 가", "  a) 나", "    1.a.A. 다"]);
    // 안쪽 목록의 머리도 같다.
    let deep = |head: String| list("H", "", &(li(&(p("하나") + &list("", "", &(head + &li(&inner(&["깊이"])) + &li(&p("가")))))) + &li(&p("둘"))));
    styled(&deep(head(&two)), &["1. 하나", "  … 머리", "  … 머리 둘", "    i. 깊이", "  a) 가", "2. 둘"]);
    styled(&deep(head(&p("머리"))), &["1. 하나", "  … 머리", "    i. 깊이", "  b) 가", "2. 둘"]);
}

/// 화면이 LibreOffice와 같은 번호를 보일 수 없는 목록은 잠근다.
#[test]
fn lists_with_numbers_we_cannot_show_stay_locked() {
    let e = env();
    let inner = |s: &str, t: &[&str]| list(s, "", &lis(t));
    let many = |n: usize| (0..n).map(|_| "ㅁ").collect::<Vec<_>>();
    let styles = list_style("N", &["1.", "a)", "i.#2"]) + &list_style("M", &["가.", "(1)", "1.#2"]) + &list_style("P", &["^1.", "a%"]) + &list_style("B", &["•", "•"]);
    let shut = |why: &str, body: String, yes: bool| {
        let d = e.file(doc_with(&styles, &(body + &p("끝"))));
        assert_eq!(d.edit(vec![put(0, 0, "새")]).is_err(), yes, "{why}: {:?}", d.lines());
        d.back();
        e.m.close(&d.id).unwrap();
    };
    // `하` 다음은 화면이 `거`, LibreOffice가 `가`다.
    shut("열넷", list("M", "", &lis(&many(14))), false);
    shut("열다섯", list("M", "", &lis(&many(15))), true);
    // 한 항목 안의 둘째 안쪽 목록은 새로 세는데 화면은 이어 센다. 글머리표면 상관없다.
    let twice = |s: &str| list(s, "", &li(&(p("하나") + &inner("", &["가"]) + &p("또") + &inner("", &["나"]))));
    shut("둘째 안쪽 목록", twice("N"), true);
    shut("둘째 안쪽 글머리표", twice("B"), false);
    // 다른 스타일의 바깥 번호를 함께 보이는 것.
    let mixed = |s: &str| list("N", "", &li(&(p("하나") + &list(s, "", &li(&(p("가") + &inner("N", &["나"])))))));
    shut("같은 스타일의 바깥", mixed("N"), false);
    shut("다른 스타일의 바깥", mixed("M"), true);
    // 항목 하나만 다른 스타일.
    let one = format!("<text:list-item text:style-override=\"M\">{}</text:list-item>", p("하나"));
    shut("항목만 다른 스타일", list("N", "", &one), true);
    // 화면이 쓰는 표시와 겹치는 글자.
    shut("`^`가 든 번호", list("P", "", &lis(&["하나"])), true);
}

// ───────────────────────── 글 고치기 ─────────────────────────

/// 항목의 글을 고치면 그 글만 바뀐다. 글자 모양도 된다.
#[test]
fn typing_in_an_item_changes_only_its_text() {
    let e = env();
    let d = e.file(LO.to_vec());
    let was = body_of(LO);
    d.ok(put(12, 0, "가장 "));
    d.ok(put(16, 0, "<새> "));
    assert_eq!(d.save(), was.replace("더 안쪽", "가장 더 안쪽").replace("번호 없는", "&lt;새&gt; 번호 없는"));
    d.back();
    let bold = CharProps { bold: Some(true), ..CharProps::default() };
    d.ok(EditCmd::FormatChars { start: at(8, 0), end: at(9, 1), props: bold });
    let body = d.save();
    assert!(body.contains("<text:span text:style-name=\"BG1\">하나</text:span>"), "{body}");
    assert_eq!(d.lines()[8..10], ["1. 하나", "2. 둘"]);
    d.back();
}

// ───────────────────────── Enter와 지우기 ─────────────────────────

#[test]
fn enter_makes_the_next_item() {
    let e = env();
    let d = e.open(&between(&(list("N", " xml:id=\"n\"", &format!("\n {}\n {}\n", li(&p("하나둘")), li(&p("셋")))))));
    // 가운데, 끝, 맨 앞(위에 빈 항목). 새 항목은 앞 항목 바로 뒤에 붙고 둘레의 빈칸은 그대로다.
    let whole = |items: &str| between(&list("N", " xml:id=\"n\"", items));
    let got = d.once(enter(1, 2), &["앞", "1. 하나", "2. 둘", "3. 셋", "뒤"]);
    assert_eq!(got, whole(&format!("\n {}{}\n {}\n", li(&p("하나")), li(&p("둘")), li(&p("셋")))));
    let got = d.once(enter(2, 1), &["앞", "1. 하나둘", "2. 셋", "3. ", "뒤"]);
    assert_eq!(got, whole(&format!("\n {}\n {}{}\n", li(&p("하나둘")), li(&p("셋")), li(&p("")))));
    let got = d.once(enter(2, 0), &["앞", "1. 하나둘", "2. ", "3. 셋", "뒤"]);
    assert_eq!(got, whole(&format!("\n {}{}\n {}\n", li(&p("하나둘")), li(&p("")), li(&p("셋")))));
    let got = d.once(enter(1, 0), &["앞", "1. ", "2. 하나둘", "3. 셋", "뒤"]);
    assert_eq!(body_text(&got), ["앞", "", "하나둘", "셋", "뒤"]);
    // 이어 치기: 새 항목 셋에 글을 넣는다.
    assert_eq!(d.ok(enter(2, 1)), (3, 0));
    d.ok(put(3, 0, "넷"));
    assert_eq!(d.ok(enter(3, 1)), (4, 0));
    d.ok(put(4, 0, "다섯"));
    d.shows(&["앞", "1. 하나둘", "2. 셋", "3. 넷", "4. 다섯", "뒤"]);
    assert_eq!(d.save(), whole(&format!("\n {}\n {}{}{}\n", li(&p("하나둘")), li(&p("셋")), li(&p("넷")), li(&p("다섯")))));
    d.back();
}

/// 본문에서 문단마다의 글.
fn body_text(body: &str) -> Vec<String> {
    let each = body.split("<text:p").skip(1).map(|s| s.split_once('>').unwrap().1.split("</text:p>").next().unwrap_or_default());
    each.map(str::to_owned).collect()
}

/// 빈 항목에서 Enter를 치면 목록에서 나온다. 목록 가운데면 둘로 갈라지고 뒤의 번호는 이어진다.
#[test]
fn enter_in_an_empty_item_leaves_the_list() {
    let e = env();
    let d = e.open(&between(&list("N", " xml:id=\"n\"", &lis(&["하나", "둘", "셋"]))));
    d.ok(enter(3, 1));
    assert_eq!(d.ok(enter(4, 0)), (4, 0));
    d.ok(put(4, 0, "본문"));
    d.shows(&["앞", "1. 하나", "2. 둘", "3. 셋", "본문", "뒤"]);
    assert_eq!(d.save(), between(&(list("N", " xml:id=\"n\"", &lis(&["하나", "둘", "셋"])) + &p("본문"))));
    d.back();
    d.ok(enter(1, 2));
    d.ok(enter(2, 0));
    d.shows(&["앞", "1. 하나", "", "2. 둘", "3. 셋", "뒤"]);
    let cut = |more: &str| list("N", " xml:id=\"n\"", &lis(&["하나"])) + &p(more) + &list("N", " text:continue-numbering=\"true\"", &lis(&["둘", "셋"]));
    assert_eq!(d.save(), between(&cut("")));
    d.ok(put(2, 0, "사이"));
    assert_eq!(d.save(), between(&cut("사이")));
    d.back();
}

/// 앞 항목에 합치면 항목이 사라지고, 목록 밖의 문단을 끌어오거나 목록의 첫 항목을 밖으로 합칠 수 있다.
#[test]
fn joining_takes_the_item_away() {
    let e = env();
    let d = e.open(&between(&list("N", "", &lis(&["하나", "둘", "셋"]))));
    let got = d.once(join(2), &["앞", "1. 하나둘", "2. 셋", "뒤"]);
    assert_eq!(got, between(&list("N", "", &lis(&["하나둘", "셋"]))));
    let got = d.once(join(1), &["앞하나", "1. 둘", "2. 셋", "뒤"]);
    assert_eq!(got, p("앞하나") + &list("N", "", &lis(&["둘", "셋"])) + &p("뒤"));
    let got = d.once(join(4), &["앞", "1. 하나", "2. 둘", "3. 셋뒤"]);
    assert_eq!(got, p("앞") + &list("N", "", &lis(&["하나", "둘", "셋뒤"])));
    // 여러 문단을 지운다. 목록이 통째로 사라지면 태그도 없다.
    let got = d.once(cut((1, 0), (3, 1)), &["앞", "1. ", "뒤"]);
    assert_eq!(got, between(&list("N", "", &lis(&[""]))));
    let got = d.once(cut((0, 1), (4, 0)), &["앞뒤"]);
    assert_eq!(got, p("앞뒤"));
    let got = d.once(cut((0, 0), (2, 0)), &["1. 둘", "2. 셋", "뒤"]);
    assert_eq!(got, list("N", "", &lis(&["둘", "셋"])) + &p("뒤"));
}

// ───────────────────────── 겹 목록 ─────────────────────────

fn nested() -> String {
    let inner = list("", "", &(li(&(p("안 하나") + &list("", "", &lis(&["더 안"])))) + &li(&p("안 둘"))));
    between(&list("N", "", &(li(&(p("하나") + &p("하나에 이어")+ &inner)) + &li(&p("둘")))))
}

#[test]
fn nested_items_grow_and_shrink() {
    let e = env();
    let d = e.open(&nested());
    d.shows(&["앞", "1. 하나", "… 하나에 이어", "  a) 안 하나", "    a.i. 더 안", "  b) 안 둘", "2. 둘", "뒤"]);
    // 안쪽 항목 뒤의 새 항목은 안쪽에 든다.
    let got = d.once(enter(5, 3), &["앞", "1. 하나", "… 하나에 이어", "  a) 안 하나", "    a.i. 더 안", "  b) 안 둘", "  c) ", "2. 둘", "뒤"]);
    assert_eq!(got, nested().replace(&li(&p("안 둘")), &(li(&p("안 둘")) + &li(&p("")))));
    let got = d.once(enter(4, 2), &["앞", "1. 하나", "… 하나에 이어", "  a) 안 하나", "    a.i. 더 ", "    a.ii. 안", "  b) 안 둘", "2. 둘", "뒤"]);
    assert_eq!(body_text(&got).len(), 9);
    // 바깥 항목을 나누면 안쪽 목록은 뒤의 항목에 딸린다.
    d.once(enter(1, 1), &["앞", "1. 하", "2. 나", "… 하나에 이어", "  a) 안 하나", "    a.i. 더 안", "  b) 안 둘", "3. 둘", "뒤"]);
    // 항목의 첫 문단이 목록 밖으로 나가면 남은 것은 번호 없는 항목에 든다. 안쪽 목록을 품은 번호 없는 항목도 하나로 센다(LibreOffice가 그렇게 센다).
    let got = d.once(join(1), &["앞하나", "… 하나에 이어", "  a) 안 하나", "    a.i. 더 안", "  b) 안 둘", "2. 둘", "뒤"]);
    assert!(got.contains(&format!("<text:list-header>{}", p("하나에 이어"))), "{got}");
}

/// 새 항목이 원문의 태그 사이에 어색하게 놓여도 저장본이 화면과 같다(무작위로 고치다 찾은 것들).
#[test]
fn awkward_places_are_written_so_they_read_back() {
    let e = env();
    let try_it = |body: &str, cmds: Vec<EditCmd>, want: &[&str]| {
        let d = e.file(doc_with(&(styles() + &list_style("Q", &["1.", "a)", "i."])), body));
        for c in cmds {
            d.ok(c);
        }
        d.shows(want);
        let out = d.save();
        d.back();
        e.m.close(&d.id).unwrap();
        out
    };
    let head = |t: &str| format!("<text:list-header>{}</text:list-header>", p(t));
    let start = |n: u32, inner: &str| format!("<text:list-item text:start-value=\"{n}\">{inner}</text:list-item>");
    // 머리말은 목록의 맨 앞에 하나만 있다. 그 앞에 새 문단이 생기면 한데 든다.
    let got = try_it(&list("N", "", &(head("머리") + &lis(&["하나"]))), vec![enter(0, 0)], &["… ", "… 머리", "1. 하나"]);
    assert_eq!(got, list("N", "", &(format!("<text:list-header>{}{}</text:list-header>", p(""), p("머리")) + &lis(&["하나"]))));
    // 안쪽 목록 뒤의 문단만 남은 항목도 그렇다.
    let odd = |a: &str, b: &str| li(&(list("", "", &lis(&[a])) + &p(b)));
    let body = list("B", "", &(li(&(p("하나") + &list("", "", &(odd("가", "가 뒤") + &odd("나", "나 뒤") + &lis(&["끝"])))))));
    try_it(&body, vec![cut((0, 2), (1, 1)), cut((1, 3), (2, 1))], &["• 하나", "  … 가 뒤", "  … 나 뒤", "  ◦ 끝"]);
    // 스타일을 적지 않은 안쪽 목록을 베낄 때는 바깥 목록의 것과 같아야 한다.
    let deep = |s: &str, a: &str, b: &str| li(&(p(a) + &list(s, "", &li(&(p(b) + &list("", "", &lis(&["안"])))))));
    let body = list("Q", "", &(deep("B", "하나", "가") + &deep("", "둘", "나")));
    let got = try_it(&body, vec![enter(5, 0), set(3, 4, BlockKind::Body)], &["1. 하나", "  ◦ 가", "    ▪ 안", "둘", "나", "    ii. ", "    iii. 안"]);
    assert!(!got.contains("text:style-name=\"B\"><text:list-item><text:list>"), "{got}");
    // 앞 항목에 합친 글은 뒤 항목이 정한 번호를 잇지 않는다.
    let body = list("N", "", &(li(&(p("하나") + &p("이어"))) + &start(7, &p("일곱")) + &lis(&["여덟"])));
    try_it(&body, vec![set(1, 1, BlockKind::Number), join(2)], &["1. 하나", "2. 이어일곱", "3. 여덟"]);
    let got = try_it(&body, vec![set(2, 2, BlockKind::Body), set(2, 2, BlockKind::Number)], &["1. 하나", "… 이어", "7. 일곱", "8. 여덟"]);
    assert_eq!(got, body, "제자리로 돌아온 항목은 원문 그대로다");
    // 목록이 뒤의 문단으로 옮겨 가 받은 항목이 하나도 남지 않아도 그 목록이다.
    let body = p("앞") + &list("N", " xml:id=\"a\" text:continue-numbering=\"true\"", &lis(&["하나"])) + &p("둘") + &p("셋");
    try_it(&body, vec![set(2, 3, BlockKind::Number), set(1, 2, BlockKind::Body)], &["앞", "하나", "둘", "1. 셋"]);
    // 태그 앞의 빈칸이 뒤에 올 조각보다 먼저 나와도 그 조각의 고침이 살아 있다.
    let body = format!("<text:list text:style-name=\"N\">\n <text:list-item>\n  {}\n  {}\n </text:list-item>\n</text:list>", p("하나"), p("이어"));
    let got = try_it(&body, vec![enter(0, 2), put(2, 0, "새로 ")], &["1. 하나", "2. ", "… 새로 이어"]);
    assert!(got.contains(&p("새로 이어")), "{got}");
}

// ───────────────────────── 이어 세기와 정한 번호 ─────────────────────────

#[test]
fn continued_lists_keep_counting() {
    let e = env();
    let first = |items: &[&str]| list("N", " xml:id=\"a\"", &lis(items));
    let other = list("R", "", &lis(&["로마"]));
    let far = |items: &[&str]| list("N", " text:continue-list=\"a\"", &lis(items));
    let near = |items: &[&str]| list("N", " text:continue-numbering=\"true\"", &lis(items));
    let d = e.open(&(first(&["하나", "둘"]) + &other + &far(&["셋"]) + &p("사이") + &near(&["넷"])));
    d.shows(&["1. 하나", "2. 둘", "(I) 로마", "3. 셋", "사이", "4. 넷"]);
    let got = d.once(enter(0, 2), &["1. 하나", "2. ", "3. 둘", "(I) 로마", "4. 셋", "사이", "5. 넷"]);
    assert_eq!(got, first(&["하나", "", "둘"]) + &other + &far(&["셋"]) + &p("사이") + &near(&["넷"]));
    let got = d.once(join(1), &["1. 하나둘", "(I) 로마", "2. 셋", "사이", "3. 넷"]);
    assert_eq!(got, first(&["하나둘"]) + &other + &far(&["셋"]) + &p("사이") + &near(&["넷"]));
}

#[test]
fn an_item_with_its_own_number_keeps_it() {
    let e = env();
    let five = format!("<text:list-item text:start-value=\"5\">{}</text:list-item>", p("다섯"));
    let whole = |a: &str, b: &str| between(&list("N", "", &(a.to_owned() + &five + b)));
    let d = e.open(&whole(&lis(&["하나"]), &lis(&["여섯"])));
    d.shows(&["앞", "1. 하나", "5. 다섯", "6. 여섯", "뒤"]);
    let got = d.once(enter(1, 2), &["앞", "1. 하나", "2. ", "5. 다섯", "6. 여섯", "뒤"]);
    assert_eq!(got, whole(&lis(&["하나", ""]), &lis(&["여섯"])));
    let got = d.once(enter(2, 2), &["앞", "1. 하나", "5. 다섯", "6. ", "7. 여섯", "뒤"]);
    assert_eq!(got, whole(&lis(&["하나"]), &lis(&["", "여섯"])));
}

// ───────────────────────── 글머리표와 번호 명령 ─────────────────────────

#[test]
fn a_command_makes_a_new_list_or_joins_a_neighbour() {
    let e = env();
    let d = e.open(&(p("가") + &p("나") + &p("다") + &list("N", "", &lis(&["하나"])) + &p("라")));
    // 새 목록은 문서 머리에 새 목록 스타일로 적는다.
    let got = d.once(set(0, 1, BlockKind::Bullet), &["• 가", "• 나", "다", "1. 하나", "라"]);
    assert_eq!(got, list("BG1", "", &lis(&["가", "나"])) + &p("다") + &list("N", "", &lis(&["하나"])) + &p("라"));
    let got = d.once(set(0, 1, BlockKind::Number), &["1. 가", "2. 나", "다", "1. 하나", "라"]);
    assert_eq!(got, list("BG1", "", &lis(&["가", "나"])) + &p("다") + &list("N", "", &lis(&["하나"])) + &p("라"));
    // 이웃한 번호 목록에 든다.
    let got = d.once(set(2, 2, BlockKind::Number), &["가", "나", "1. 다", "2. 하나", "라"]);
    assert_eq!(got, p("가") + &p("나") + &list("N", "", &lis(&["다", "하나"])) + &p("라"));
    let got = d.once(set(4, 4, BlockKind::Number), &["가", "나", "다", "1. 하나", "2. 라"]);
    assert_eq!(got, p("가") + &p("나") + &p("다") + &list("N", "", &lis(&["하나", "라"])));
    // 갈래가 다르면 새 목록이다.
    d.once(set(4, 4, BlockKind::Bullet), &["가", "나", "다", "1. 하나", "• 라"]);
    // 항목을 본문으로. 목록에 든 문단이 없으면 태그도 없다.
    let got = d.once(set(3, 3, BlockKind::Body), &["가", "나", "다", "하나", "라"]);
    assert_eq!(got, ["가", "나", "다", "하나", "라"].map(p).concat());
    // 번호를 글머리표로.
    d.once(set(3, 3, BlockKind::Bullet), &["가", "나", "다", "• 하나", "라"]);
    // 제목으로 바꾸는 일은 받지 않는다.
    assert_eq!(d.edit(vec![set(0, 0, BlockKind::Heading(1))]), Err(ErrorCode::OdtEditUnsupported));
}

/// 닮을 본문이 없는 문서에서도 목록 밖의 문단과 새 목록이 저장본과 같은 모양이다.
#[test]
fn a_document_of_only_a_list_can_leave_it() {
    let e = env();
    let items = |t: &[&str]| list("N", "", &lis(t));
    let bare = |t: &str| format!("<text:p text:style-name=\"Standard\">{t}</text:p>");
    let big = "<office:styles><style:style style:name=\"Standard\" style:family=\"paragraph\"><style:paragraph-properties fo:margin-left=\"1cm\"/><style:text-properties fo:font-size=\"20pt\" style:font-size-asian=\"20pt\"/></style:style></office:styles>";
    let head = " xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:text=";
    let d = e.file(with_entry(&doc(&items(&["하나", "둘"])), "styles.xml", |s| s.replacen(" xmlns:text=", head, 1).replace("<office:styles/>", big)));
    let got = d.once(set(1, 1, BlockKind::Body), &["1. 하나", "둘"]);
    assert_eq!(got, items(&["하나"]) + &bare("둘"));
    let got = d.once(set(0, 0, BlockKind::Bullet), &["• 하나", "1. 둘"]);
    assert_eq!(got, list("BG1", "", &li(&bare("하나"))) + &items(&["둘"]));
    d.ok(enter(1, 1));
    d.ok(enter(2, 0));
    d.ok(put(2, 0, "본문"));
    d.shows(&["1. 하나", "2. 둘", "본문"]);
    d.save();
    let sizes = |id: &str| (0..3).map(|p| e.m.format_state(id, at(p, 0), at(p, 1)).unwrap().chars_first.size).collect::<Vec<_>>();
    let again = e.ready(&d.path.with_extension("copy.odt"));
    assert_eq!(sizes(&again), sizes(&d.id));
    assert_eq!(sizes(&again)[2], 2000);
}

/// 문단의 지금 종류를 알려 준다. 제목도 목록과 본문이 된다.
#[test]
fn the_kind_of_a_paragraph_is_told() {
    let e = env();
    let heading = "<text:h text:style-name=\"H\" text:outline-level=\"2\">제목</text:h>";
    let shut = list("없는스타일", "", &lis(&["모름"]));
    let body = heading.to_owned() + &p("본문") + &list("N", "", &(li(&(p("하나") + &p("이어") + &list("B", "", &lis(&["안"])))) + &li(&p("둘")))) + &shut;
    let d = e.open(&body);
    let kind = |a: u32, b: u32| e.m.format_state(&d.id, at(a, 0), at(b, 0)).unwrap().block;
    d.shows(&["제목", "본문", "1. 하나", "… 이어", "  ◦ 안", "2. 둘", "모름"]);
    let got: Vec<_> = (0..7).map(|k| kind(k, k)).collect();
    assert_eq!(got, [Some(BlockKind::Heading(2)), Some(BlockKind::Body), Some(BlockKind::Number), None, Some(BlockKind::Bullet), Some(BlockKind::Number), None]);
    assert_eq!((kind(1, 2), kind(5, 5)), (None, Some(BlockKind::Number)));
    let rest = &["본문", "1. 하나", "… 이어", "  ◦ 안", "2. 둘", "모름"];
    let got = d.once(set(0, 0, BlockKind::Bullet), &[&["• 제목"], &rest[..]].concat());
    assert_eq!(got, body.replace(heading, &list("BG1", "", &li(&p("제목")))));
    let got = d.once(set(0, 0, BlockKind::Body), &[&["제목"], &rest[..]].concat());
    assert_eq!(got, body.replace(heading, &p("제목")));
    // 여러 문단. 이미 그 종류인 문단은 그대로다.
    let got = d.once(set(0, 2, BlockKind::Number), &["1. 제목", "2. 본문", "3. 하나", "… 이어", "  ◦ 안", "4. 둘", "모름"]);
    assert_eq!(got, body.replace(&(heading.to_owned() + &p("본문") + "<text:list text:style-name=\"N\">"), &("<text:list text:style-name=\"N\">".to_owned() + &li(&p("제목")) + &li(&p("본문")))));
}

/// 새 목록에서 이어 치고, 나오고, 다시 이어 만든다.
#[test]
fn a_new_list_is_written_from_scratch() {
    let e = env();
    let d = e.open(&(p("") + &p("끝")));
    d.ok(set(0, 0, BlockKind::Number));
    d.ok(put(0, 0, "하나"));
    d.ok(enter(0, 2));
    d.ok(put(1, 0, "둘"));
    d.ok(enter(1, 1));
    d.ok(enter(2, 0));
    d.ok(put(2, 0, "본문"));
    d.shows(&["1. 하나", "2. 둘", "본문", "끝"]);
    assert_eq!(d.save(), list("BG1", "", &lis(&["하나", "둘"])) + &p("본문") + &p("끝"));
    // 떨어진 새 목록은 처음부터 센다.
    d.ok(set(3, 3, BlockKind::Number));
    d.shows(&["1. 하나", "2. 둘", "본문", "1. 끝"]);
    assert_eq!(d.save(), list("BG1", "", &lis(&["하나", "둘"])) + &p("본문") + &list("BG1", "", &lis(&["끝"])));
    d.back();
}

// ───────────────────────── 거절 ─────────────────────────

fn with_entry(bytes: &[u8], name: &str, change: impl Fn(String) -> String) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut from = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let f = from.by_index_raw(i).unwrap();
        if f.name().unwrap() != name {
            to.raw_copy_file(f).unwrap();
            continue;
        }
        let opts = zip::write::SimpleFileOptions::default().compression_method(f.compression());
        drop(f);
        let mut text = String::new();
        from.by_index(i).unwrap().read_to_string(&mut text).unwrap();
        to.start_file(name, opts).unwrap();
        to.write_all(change(text).as_bytes()).unwrap();
    }
    to.finish().unwrap().into_inner()
}

/// 잘못 엮은 저장본은 쓰지 않는다: 태그가 기대와 다르거나, 다시 읽은 번호와 깊이가 화면과 다르면 거절한다.
#[test]
fn a_wrongly_woven_copy_is_refused() {
    let inner = list("", "", &lis(&["안 하나", "안 둘"]));
    let five = format!("<text:list-item text:start-value=\"5\">{}</text:list-item>", p("다섯"));
    let body = between(&(list("N", " xml:id=\"a\"", &(li(&(p("하나") + &inner)) + &five)) + &p("사이") + &list("N", " text:continue-list=\"a\"", &lis(&["여섯"]))));
    let orig = with_entry(&make_odt_with_content(&odt_content_xml(&body)), "styles.xml", |s| s.replace("<office:styles/>", &format!("<office:styles>{}</office:styles>", styles())));
    let map = OdtMap::parse(&orig).unwrap();
    let ix: Vec<usize> = map.spans.iter().enumerate().filter(|(_, s)| matches!(s, Span::Frag(f) if f.shown)).map(|x| x.0).collect();
    let Span::Frag(f) = &map.spans[ix[2]] else { panic!() };
    let style = f.list.as_ref().unwrap().spot.style;
    let spot = |depth: u8, follow: bool| ListSpot { list: 0, depth, ordered: true, follow, style, start: None };
    // `안 하나` 뒤에 새 항목과 이어지는 문단을, `여섯` 뒤에 본문과 새 목록을 둔다.
    let mut edits = OdtEdits::default();
    let (a, b) = (Some(ix[2]), Some(ix[6]));
    edits.added = vec![(a, "새 항목".into()), (a, "새로 이어".into()), (b, "새 본문".into()), (b, "새 목록".into())];
    let spots = [Some(spot(1, false)), Some(spot(1, true)), None, Some(ListSpot { list: FRESH, depth: 0, ordered: true, follow: false, style: 0, start: None })];
    edits.spots = (0..).zip(spots).filter_map(|(k, s)| Some((Seat::Added(k), s?))).collect();
    let good = odt::save(&orig, &map, &edits).unwrap();
    assert_eq!(odt::verify(&map, &orig, &good, &edits), Ok(()));
    let xml = content(&good);
    let item = li(&p("안 둘"));
    for (why, from, to) in [
        ("새 항목이 앞 항목에 듦", "</text:p></text:list-item><text:list-item><text:p text:style-name=\"S\">새 항목", "</text:p><text:p text:style-name=\"S\">새 항목"),
        ("이어지는 문단이 항목이 됨", "</text:p><text:p text:style-name=\"S\">새로 이어", "</text:p></text:list-item><text:list-item><text:p text:style-name=\"S\">새로 이어"),
        ("항목이 한 깊이 밖으로 나옴", &format!("{item}</text:list>"), &format!("</text:list></text:list-item>{item}<text:list-item>")),
        ("항목이 머리말이 됨", &li(&p("여섯")), &format!("<text:list-header>{}</text:list-header>", p("여섯"))),
        ("정한 번호가 사라짐", " text:start-value=\"5\"", ""),
        ("이어 세지 않음", " text:continue-list=\"a\"", ""),
        ("다른 스타일의 목록", "text:style-name=\"N\" text:continue-list", "text:style-name=\"R\" text:continue-list"),
        ("새 목록의 스타일이 없음", "text:style-name=\"BG1\"><text:list-item>", "text:style-name=\"BG2\"><text:list-item>"),
        ("새 스타일이 글머리표", "<text:list-level-style-number text:level=\"1\"", "<text:list-level-style-number text:level=\"9\""),
        ("항목의 차례", &(p("여섯") + "</text:list-item></text:list>" + &p("새 본문")), &(p("새 본문") + "</text:list-item></text:list>" + &p("여섯"))),
    ] {
        assert_eq!(xml.matches(from).count(), 1, "{why}: {from}\n{xml}");
        let bad = with_entry(&good, "content.xml", |s| s.replace(from, to));
        assert!(odt::verify(&map, &orig, &bad, &edits).is_err(), "{why}");
    }
    // 본문 바이트가 같아도 다시 읽은 번호가 다르면 거절한다.
    let bad = with_entry(&good, "styles.xml", |s| s.replacen("text:start-value=\"1\"", "text:start-value=\"3\"", 4));
    assert_eq!(odt::verify(&map, &orig, &bad, &edits), Err(VerifyMismatch("목록의 자리")));
    // 적을 수 없는 자리는 처음부터 받지 않는다: 없는 목록, 갈래가 다른 자리, 건너뛴 이어지는 문단.
    for s in [ListSpot { list: 7, ..spot(0, false) }, ListSpot { ordered: false, ..spot(1, false) }, spot(3, true)] {
        let edits = OdtEdits { added: vec![(a, "새".into())], spots: [(Seat::Added(0), s)].into(), ..OdtEdits::default() };
        assert_eq!(odt::can_write(&map, &edits), Err(ErrorCode::OdtEditUnsupported), "{s:?}");
        assert!(odt::save(&orig, &map, &edits).is_err(), "{s:?}");
    }
}

// ───────────────────────── 무작위 ─────────────────────────

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }

    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
}

/// 목록의 자리를 적는 두 방식(`O` 옛, `W` 새)과 문단 스타일의 여백이 얽힌 문서. (문단 글, 기호의 자리 cm, 이어지는 문단의 자리 cm)를 함께 준다.
fn placed() -> (Vec<u8>, Vec<(String, f64, f64)>) {
    const OLD: &str = "<style:list-level-properties text:space-before=\"2cm\" text:min-label-width=\"1cm\"/>";
    const NEW: &str = "<style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" text:list-tab-stop-position=\"3cm\" fo:text-indent=\"-1cm\" fo:margin-left=\"3cm\"/></style:list-level-properties>";
    /// 이름, 왼쪽 여백, 첫 줄.
    const MARGINS: &[(&str, Option<f64>, Option<f64>)] = &[("none", None, None), ("left", Some(5.0), None), ("zero", Some(0.0), None), ("first", None, Some(1.0)), ("both", Some(5.0), Some(1.0))];
    let level = |name: &str, place: &str| format!("<text:list-style style:name=\"{name}\"><text:list-level-style-number text:level=\"1\" style:num-suffix=\".\" style:num-format=\"1\">{place}</text:list-level-style-number></text:list-style>");
    let paras = |family: &str| {
        let one = |(k, l, i): &(&str, Option<f64>, Option<f64>)| {
            let l = l.map_or(String::new(), |v| format!(" fo:margin-left=\"{v}cm\""));
            let i = i.map_or(String::new(), |v| format!(" fo:text-indent=\"{v}cm\""));
            format!("<style:style style:name=\"{family}{k}\" style:family=\"paragraph\"><style:paragraph-properties{l}{i}/></style:style>")
        };
        MARGINS.iter().map(one).collect::<String>()
    };
    // 이름 있는 스타일을 부모로만 둔 자동 스타일.
    let kids: String = MARGINS.iter().map(|(k, ..)| format!("<style:style style:name=\"K{k}\" style:family=\"paragraph\" style:parent-style-name=\"N{k}\"/>")).collect();
    let (mut body, mut want, mut n) = (p("base"), Vec::new(), 0);
    for list in ["O", "W"] {
        for family in ["A", "N", "K"] {
            for (k, left, first) in MARGINS {
                n += 1;
                let para = |t: &str| format!("<text:p text:style-name=\"{family}{k}\">{t}{n}</text:p>");
                body += &self::list(list, "", &li(&(para("x") + &para("y"))));
                let (mark, text) = match (list, family) {
                    ("O", _) => (2.0 + left.unwrap_or(0.0) + first.unwrap_or(0.0), 3.0 + left.unwrap_or(0.0)),
                    (_, "A") => (left.unwrap_or(3.0) + first.unwrap_or(-1.0), left.unwrap_or(3.0)),
                    _ => (2.0, 3.0),
                };
                want.push((format!("x{n}"), mark, text));
            }
        }
    }
    // 목록 밖의 문단들(`turned`가 목록으로 만든다).
    for (family, k) in ["A", "N", "K"].iter().flat_map(|f| MARGINS.iter().map(move |m| (f, m.0))) {
        n += 1;
        body += &format!("<text:p text:style-name=\"{family}{k}\">z{n}</text:p>");
    }
    let auto = level("O", OLD) + &level("W", NEW) + &paras("A") + &kids;
    let bytes = doc_with(&auto, &body);
    let head = content(&bytes);
    let head = head[head.find("<office:document-content").unwrap() + 24..].split('>').next().unwrap().to_owned();
    let styles = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-styles{head}><office:styles>{}</office:styles></office:document-styles>", paras("N"));
    (with_entry(&bytes, "styles.xml", |_| styles.clone()), want)
}

/// 화면의 여백(HWP 단위의 두 배를 100으로 나눈 것)을 cm로.
fn cm(left: i32) -> f64 {
    f64::from(left) * 100.0 / 2.0 / 7200.0 * 2.54
}

/// 기호와 이어지는 문단의 자리가 LibreOffice의 규칙과 같다(`libreoffice_puts_marks_at_the_same_place`가 그 규칙을 LibreOffice와 견준다).
#[test]
fn margins_come_from_the_list_and_the_paragraph() {
    let e = env();
    let (bytes, want) = placed();
    let d = e.file(bytes);
    let (_, left) = e.lines(&d.id);
    for ((name, mark, text), at) in want.iter().zip(left[1..].chunks(2)) {
        let near = |a: i32, b: f64| (cm(a) - b.max(0.0)).abs() < 0.02;
        assert!(near(at[0], *mark) && near(at[1], *text), "{name}: {mark} {text}, 화면 {} {}", cm(at[0]), cm(at[1]));
    }
    turned(&e);
}

/// `placed`의 본문 문단들을 새 목록으로 만들어 저장한 것. 다시 연 자리가 화면과 같다.
fn turned(e: &Env) -> Vec<u8> {
    let d = e.file(placed().0);
    let last = d.lines().len() as u32 - 1;
    d.ok(set(last - 14, last, BlockKind::Number));
    d.save();
    std::fs::read(&d.path).unwrap()
}

/// 목록이 여럿인 문서를 마구 짓는다. 문단의 글은 `t1`, `t2` …다.
struct Maker {
    r: Rng,
    n: usize,
    ids: usize,
    /// 머리말, 안쪽 목록의 다른 스타일, 문단 없는 항목 같은 드문 꼴도 넣는다.
    odd: bool,
}

const STYLES: usize = 4;

impl Maker {
    fn text(&mut self) -> String {
        self.n += 1;
        p(&format!("t{}", self.n))
    }

    fn styles(&mut self) -> String {
        const LEVELS: &[&str] = &["•", "◦", "▪", "1.", "1.", "(1)", "a)", "A.", "I.", "i)", "가.", "ㄱ)", "①", "1.@3", "1.#2", "a.#3", "I)#2"];
        let mut out = String::new();
        for s in 0..STYLES {
            // 함께 보일 수준 수는 제 깊이를 넘지 않는다.
            let fits = |d: usize, l: &&&str| l.split_once('#').is_none_or(|(_, n)| n.parse::<usize>().unwrap() <= d + 1);
            let levels: Vec<&str> = (0..5).map(|d| *LEVELS[self.r.below(LEVELS.len())..].iter().chain(LEVELS).find(|l| fits(d, l)).unwrap()).collect();
            out += &list_style(&format!("L{s}"), &levels);
        }
        out
    }

    /// 목록 하나. 안쪽이면 스타일을 적지 않을 때가 많다.
    fn list(&mut self, depth: usize) -> String {
        let mut more = String::new();
        let mut style = format!("L{}", self.r.below(STYLES));
        if depth > 0 {
            if !self.odd || !self.r.chance(4) {
                style = String::new();
            }
        } else {
            let far = self.ids > 0 && self.r.chance(4);
            if self.r.chance(2) {
                self.ids += 1;
                more += &format!(" xml:id=\"list{}\"", self.ids);
            }
            if far {
                more += &format!(" text:continue-list=\"list{}\"", 1 + self.r.below(self.ids));
            } else if self.r.chance(3) {
                more += " text:continue-numbering=\"true\"";
            }
        }
        let mut items = String::new();
        if self.odd && self.r.chance(6) {
            items += &format!("<text:list-header>{}</text:list-header>", self.text());
        }
        for _ in 0..1 + self.r.below(4) {
            let start = if self.r.chance(8) { format!(" text:start-value=\"{}\"", 1 + self.r.below(9)) } else { String::new() };
            let mut inner = String::new();
            let bare = self.odd && depth < 3 && self.r.chance(12);
            if !bare {
                inner += &self.text();
                if self.r.chance(6) {
                    inner += &self.text();
                }
            }
            if bare || (depth < 3 && self.r.chance(3)) {
                inner += &self.list(depth + 1);
                if self.odd && self.r.chance(5) {
                    inner += &self.text();
                }
                if self.odd && self.r.chance(6) {
                    inner += &self.list(depth + 1);
                }
            }
            items += &format!("<text:list-item{start}>{inner}</text:list-item>");
        }
        list(&style, &more, &items)
    }

    fn doc(seed: u64, odd: bool) -> Vec<u8> {
        let mut m = Maker { r: Rng(0x9E37_79B9_7F4A_7C15 ^ (seed * 7919 + 1)), n: 0, ids: 0, odd };
        let styles = m.styles();
        let mut body = String::new();
        for _ in 0..3 + m.r.below(5) {
            body += &if m.r.chance(3) { m.text() } else { m.list(0) };
        }
        body += &m.text();
        // 문서의 맨 앞 문단이 쪽을 나누는 스타일이면 그 앞에 문단을 둘 수 없다.
        let first = "<style:style style:name=\"Brk\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:master-page-name=\"First\"/>";
        if seed % 3 == 0 {
            return doc_with(&(styles + first), &body.replacen("text:style-name=\"S\"", "text:style-name=\"Brk\"", 1));
        }
        doc_with(&styles, &body)
    }
}

/// 마구 고친다: 글, Enter, 합치기, 여러 문단 지우기, 목록 만들기와 풀기, 되돌리기. (받은 수, 거절한 수)를 준다.
fn shuffle(d: &Doc, r: &mut Rng, steps: usize, log: &mut Vec<String>) -> (usize, usize) {
    let (mut took, mut refused) = (0, 0);
    for _ in 0..steps {
        let lens: Vec<u32> = d.e.texts(&d.id).iter().map(|t| t.chars().count() as u32).collect();
        let k = r.below(lens.len());
        let o = r.below(lens[k] as usize + 1) as u32;
        let (k, j) = (k as u32, (k + r.below(4)).min(lens.len() - 1) as u32);
        let cmds = match r.below(12) {
            0 => vec![put(k, o, ["새", "글 ", "가나"][r.below(3)])],
            1..=3 => vec![enter(k, if r.chance(2) { lens[k as usize] } else { o })],
            4 | 5 => vec![join(k)],
            6 => vec![cut((k, o), (j, if j == k { lens[k as usize] } else { r.below(lens[j as usize] as usize + 1) as u32 }))],
            7 => vec![set(k, j, BlockKind::Bullet)],
            8 => vec![set(k, j, BlockKind::Number)],
            9 => vec![set(k, j, BlockKind::Body)],
            // 여러 줄 붙이기.
            10 => vec![put(k, o, "가"), enter(k, o + 1), enter(k + 1, 0), put(k + 2, 0, "나")],
            _ => {
                let n = 1 + r.below(3);
                (0..n).for_each(|_| _ = d.e.m.undo(&d.id).unwrap());
                if r.chance(2) {
                    d.e.m.redo(&d.id).unwrap();
                }
                log.push(format!("되돌리기 {n}"));
                continue;
            }
        };
        let said = format!("{cmds:?}");
        match d.edit(cmds) {
            Ok(_) => took += 1,
            Err(ErrorCode::PartLocked | ErrorCode::OdtEditUnsupported) => {
                refused += 1;
                continue;
            }
            Err(e) => panic!("{e:?}: {said}\n{log:#?}\n{:#?}\n{}", d.lines(), body_of(&d.orig)),
        }
        log.push(said);
    }
    (took, refused)
}

impl Env {
    fn texts(&self, id: &str) -> Vec<String> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.m.engine_for_test(id, move |e| *o.lock().unwrap() = e.para_texts().into_iter().map(|r| r.2).collect()).unwrap();
        let v = out.lock().unwrap().clone();
        v
    }
}

fn env_or(name: &str, or: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

/// 목록을 마구 고쳐도 늘 저장되고, 다시 연 화면이 같고, 모두 되돌리면 받은 바이트다. `LIST_ROUNDS`(바퀴)와 `LIST_SEED`(첫 씨앗)를 줄 수 있다.
#[test]
fn random_list_edits_always_save_and_read_back() {
    let e = env();
    let (from, rounds) = (env_or("LIST_SEED", 1), env_or("LIST_ROUNDS", 12));
    let (mut took, mut refused) = (0, 0);
    for seed in from..from + rounds {
        let d = e.file(Maker::doc(seed, seed % 2 == 0));
        let mut r = Rng(0x5851_F42D_4C95_7F2D ^ (seed * 104_729 + 3));
        let mut log = Vec::new();
        // `LIST_STEP=1`이면 고칠 때마다 저장해 본다(떨어진 씨앗을 볼 때).
        let step = env_or("LIST_STEP", 3) as usize;
        for _ in 0..24 / step {
            let (t, f) = shuffle(&d, &mut r, step, &mut log);
            (took, refused) = (took + t, refused + f);
            let state = e.m.save_now(&d.id).unwrap();
            assert_eq!(state, SaveState::Saved, "씨앗 {seed}\n{log:#?}\n{:#?}\n{}", d.lines(), body_of(&d.orig));
            let copy = d.path.with_extension("copy.odt");
            std::fs::copy(&d.path, &copy).unwrap();
            let again = e.ready(&copy);
            let (now, then) = (e.lines(&d.id), e.lines(&again));
            e.m.close(&again).unwrap();
            assert_eq!(then, now, "씨앗 {seed}: 다시 연 화면(왼쪽)과 지금 화면\n{log:#?}\n{}\n{}", body_of(&d.orig), body_of(&std::fs::read(&d.path).unwrap()));
        }
        d.back();
        e.m.close(&d.id).unwrap();
    }
    eprintln!("받은 {took}, 거절 {refused}");
    assert!(took > refused, "너무 많이 거절했다: {took}/{refused}");
}

/// 목록 스타일마다 수준들의 꼴만 추린 글.
fn regular(xml: &str) -> String {
    let of = |tag: &str, name: &str| tag.split_once(&format!(" {name}=\"")).map_or("", |(_, r)| r.split('"').next().unwrap_or_default()).to_owned();
    let mut out = String::new();
    for tag in xml.split('<') {
        if tag.starts_with("text:list-style ") {
            out += &format!("\n{}:", of(tag, "style:name"));
        } else if tag.starts_with("text:list-level-style-") {
            let all = ["text:bullet-char", "style:num-prefix", "style:num-format", "style:num-suffix", "text:display-levels", "text:start-value", "loext:num-list-format"].map(|n| of(tag, n));
            out += &format!(" {}[{}]", of(tag, "text:level"), all.join("|"));
        }
    }
    out
}

/// LibreOffice가 보이는 기호와 번호, 깊이가 우리 화면과 같다: 받은 문서도, LibreOffice가 다시 적은 것도, 우리가 고쳐 저장한 것도.
/// `LIST_ROUNDS=40 cargo test -p bitgeul-core --all-features --test odt_list -- --ignored libreoffice` (`soffice`가 있는 기계에서만)
#[test]
#[ignore = "soffice가 있는 기계에서 손으로 돌린다"]
fn libreoffice_shows_the_same_marks() {
    let e = env();
    let work = tempfile::tempdir().unwrap();
    let (from, rounds) = (env_or("LIST_SEED", 1), env_or("LIST_ROUNDS", 20));
    let office = |to: &str, dir: &Path, files: &[PathBuf]| {
        let home = format!("-env:UserInstallation=file://{}", work.path().join("home").display());
        let done = std::process::Command::new("soffice").args(["--headless", &home, "--convert-to", to, "--outdir"]).arg(dir).args(files).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    let (raw, lo, ours) = (work.path().join("raw"), work.path().join("lo"), work.path().join("ours"));
    [&raw, &lo, &ours].iter().for_each(|d| std::fs::create_dir(d).unwrap());
    let name = |seed: u64| format!("{seed}.odt");
    let files = |dir: &Path| (from..from + rounds).map(|s| dir.join(name(s))).collect::<Vec<_>>();
    for seed in from..from + rounds {
        std::fs::write(raw.join(name(seed)), Maker::doc(seed, seed % 2 == 0)).unwrap();
    }
    office("odt", &lo, &files(&raw));
    // 고친 것: 홀수는 LibreOffice가 적은 문서를, 짝수는 우리가 지은 것을 고친다.
    let mut logs = vec![Vec::new(); rounds as usize];
    for seed in from..from + rounds {
        let d = e.file(std::fs::read(if seed % 2 == 0 { &raw } else { &lo }.join(name(seed))).unwrap());
        shuffle(&d, &mut Rng(seed * 104_729 + 11), 12, &mut logs[(seed - from) as usize]);
        assert_eq!(e.m.save_now(&d.id).unwrap(), SaveState::Saved);
        std::fs::copy(&d.path, ours.join(name(seed))).unwrap();
        d.e.m.close(&d.id).unwrap();
    }
    let (mut same, mut shut, mut off) = (0, 0, Vec::new());
    for dir in [&raw, &lo, &ours] {
        office("txt:Text (encoded):UTF8", dir, &files(dir));
        for seed in from..from + rounds {
            let file = dir.join(name(seed));
            let txt = std::fs::read_to_string(file.with_extension("txt")).unwrap();
            let d = e.file(std::fs::read(&file).unwrap());
            let mine = d.lines();
            let mut theirs = txt.trim_start_matches('\u{feff}').lines();
            let (mut bad, mut seen) = (false, Vec::new());
            for (i, m) in (0..).zip(&mine) {
                // 잠긴 목록의 문단들은 한 문단에 줄을 나누어 보인다.
                if m.contains('\n') {
                    m.split('\n').for_each(|_| _ = theirs.next());
                    shut += 1;
                    seen.push("  (잠긴 목록)".to_owned());
                    continue;
                }
                let t = theirs.next().unwrap_or("(없음)");
                // LibreOffice의 글 내보내기는 글머리표를 깊이마다 정해진 기호로 적는다.
                let flat = |s: &str| s.trim().replace(['◦', '▪'], "•");
                let ours = m.trim().trim_start_matches("… ");
                let mut off = flat(t) != flat(ours) && !(ours == "…" && t.trim().is_empty());
                // 문단이 하나뿐인 잠긴 목록일 수도 있다.
                if off && d.edit(vec![put(i, 0, "x")]).map(|_| d.undo()).is_err() {
                    (off, shut) = (false, shut + 1);
                }
                bad |= off;
                seen.push(format!("{} {m:<30} | {t}", if off { '*' } else { ' ' }));
            }
            e.m.close(&d.id).unwrap();
            if bad {
                off.push(format!("== {} {}\n{}\n{}\n-- 빛글 | LibreOffice\n{}", dir.file_name().unwrap().to_string_lossy(), seed, regular(&content(&std::fs::read(&file).unwrap())), body_of(&std::fs::read(&file).unwrap()), seen.join("\n")));
            } else {
                same += 1;
            }
        }
    }
    eprintln!("같음 {same}, 다름 {}, 잠긴 목록 {shut}", off.len());
    assert!(off.is_empty(), "{}", off.into_iter().take(env_or("LIST_SHOW", 3) as usize).collect::<Vec<_>>().join("\n"));
}

/// 화면의 기호와 글의 자리가 LibreOffice의 쪽과 같다(가로 0.1cm 안쪽). `pdftotext`도 있어야 한다.
#[test]
#[ignore = "soffice와 pdftotext가 있는 기계에서 손으로 돌린다"]
fn libreoffice_puts_marks_at_the_same_place() {
    let e = env();
    let work = tempfile::tempdir().unwrap();
    let run = |cmd: &str, args: &[String]| {
        let done = std::process::Command::new(cmd).args(args).current_dir(work.path()).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    let mut docs = vec![placed().0, turned(&e), LO.to_vec()];
    docs.extend((1..=env_or("LIST_ROUNDS", 6)).map(|s| Maker::doc(s, s % 2 == 0)));
    let mut off = Vec::new();
    let mut seen = 0;
    for (n, bytes) in docs.iter().enumerate() {
        std::fs::write(work.path().join("a.odt"), bytes).unwrap();
        run("soffice", &["--headless", &format!("-env:UserInstallation=file://{}/home", work.path().display()), "--convert-to", "pdf", "a.odt"].map(str::to_owned));
        run("pdftotext", &["-bbox", "a.pdf", "a.html"].map(str::to_owned));
        let html = std::fs::read_to_string(work.path().join("a.html")).unwrap();
        let num = |t: &str, k: &str| t.split_once(&format!("{k}=\"")).and_then(|(_, r)| r.split('"').next()?.parse::<f64>().ok());
        let mut pages: Vec<Vec<(f64, f64, String)>> = Vec::new();
        for l in html.lines() {
            if l.contains("<page ") {
                pages.push(Vec::new());
            } else if let (Some(x), Some(y), Some(p)) = (num(l, "xMin"), num(l, "yMax"), pages.last_mut()) {
                p.push((x, y, l.split('>').nth(1).unwrap().split('<').next().unwrap().to_owned()));
            }
        }
        // 글마다 그 줄의 맨 왼쪽. 두 번 나오는 글은 보지 않는다.
        let once = |text: &str| pages.iter().flatten().filter(|w| w.2 == text).count() == 1;
        let spot = |text: &str| pages.iter().find_map(|p| p.iter().find(|w| w.2 == text).map(|w| p.iter().filter(|v| (v.1 - w.1).abs() < 5.0).map(|v| v.0).fold(w.0, f64::min)));
        let d = e.file(bytes.clone());
        let (_, left) = e.lines(&d.id);
        let texts = e.texts(&d.id);
        for (i, (t, l)) in (0..).zip(texts.iter().zip(left)).filter(|(_, (t, _))| once(t)) {
            let Some(x) = spot(t) else { continue };
            let theirs = (x - 72.0 / 2.54 * 2.0) / 72.0 * 2.54;
            seen += 1;
            // 문단이 하나뿐인 잠긴 목록은 견주지 않는다.
            if (theirs.max(0.0) - cm(l)).abs() > 0.1 && d.edit(vec![put(i, 0, "x")]).is_ok() {
                off.push(format!("{n} {t}: LibreOffice {theirs:.2}, 빛글 {:.2}", cm(l)));
            }
        }
        e.m.close(&d.id).unwrap();
    }
    assert!(off.is_empty() && seen > 100, "본 것 {seen}, 다른 것 {}\n{}", off.len(), off[..off.len().min(40)].join("\n"));
}

/// 큰 문서에서 고침 하나마다 걸리는 시간. `BIG`은 문단 수다.
#[test]
#[ignore = "시간을 재는 것이라 손으로 돌린다"]
fn time_of_edits_in_a_large_document() {
    let e = env();
    let n = env_or("BIG", 4000) as u32;
    let each = |i: u32| match i % 4 {
        0 if env_or("PLAIN", 0) == 0 => list("N", "", &(li(&p(&format!("항목 {i} 길이가 웬만큼 되는 글 한 줄"))) + &li(&p(&format!("다음 {i} 둘째 항목"))))),
        _ => p(&format!("본문 {i} 길이가 웬만큼 되는 글 한 줄이 여기 있습니다. 문장이 하나 더 있습니다.")),
    };
    let body: String = (0..n).map(each).collect();
    let d = e.open(&body);
    let mid = n / 8 * 5;
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        eprintln!("{what}: {:.1}ms", t.elapsed().as_secs_f64() * 1000.0);
    };
    let typing = |what: &str, para: u32| {
        time(what, &mut || (0..10).for_each(|k| d.edit(vec![put(para, k, "가")]).map(drop).unwrap()));
    };
    typing("받은 본문에 열 글자", mid + 2);
    typing("받은 항목에 열 글자", mid);
    time("항목에서 Enter", &mut || _ = d.ok(enter(mid, 3)));
    typing("새 항목이 생긴 뒤 그 항목에 열 글자", mid + 1);
    typing("새 항목이 생긴 뒤 다른 본문에 열 글자", mid + 40);
    time("본문 하나를 글머리표로", &mut || _ = d.ok(set(mid + 3, mid + 3, BlockKind::Bullet)));
    typing("새 목록에 열 글자", mid + 3);
    time("문단 200개를 번호로", &mut || _ = d.ok(set(100, 300, BlockKind::Number)));
    time("저장", &mut || assert_eq!(e.m.save_now(&d.id).unwrap(), SaveState::Saved));
    time("되돌리기", &mut || d.undo());
}
