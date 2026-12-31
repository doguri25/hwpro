//! W3: 굵게·기울임·취소선·코드·링크가 든 마크다운 문단 고치기(세션 길). 친 글의 모양, `FormatChars`, 나누기·합치기, 되돌리기,
//! 저장 바이트, 거절, 그리고 무작위 고침이 늘 저장되고 다시 연 모양이 화면과 같은지. 줄 안 글자 그대로의 기대는
//! `markdown/inline.rs`·`markdown/write.rs` 단위 시험에 있다.
//! `cargo test -p bitgeul-core --all-features --test md_inline`

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::markdown::{Rich, SourceMap};
use bitgeul_core::protocol::{BlockKind, CharProps, DocStatus, EditCmd, EditResult, ErrorCode, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    m: DocManager,
    dir: TempDir,
    clock: Arc<ManualClock>,
    _data: TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, clock, _data: data }
}

impl Env {
    fn open_file(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "{s:?}");
        s.doc_id
    }

    fn open(&self, src: &str) -> Doc<'_> {
        let path = self.dir.path().join("글.md");
        std::fs::write(&path, src).unwrap();
        let links = SourceMap::parse(src.as_bytes()).unwrap().links().to_vec();
        Doc { e: self, id: self.open_file(&path), path, links }
    }
}

/// 열린 마크다운 문서 하나. `links`는 연 원문의 링크 표(글자 모양에 적힌 번호의 뜻).
struct Doc<'a> {
    e: &'a Env,
    id: String,
    path: PathBuf,
    links: Vec<String>,
}

impl Doc<'_> {
    fn edit(&self, cmds: Vec<EditCmd>) -> Result<EditResult, ErrorCode> {
        // 연달아 친 글이 한 묶음으로 합쳐지지 않게 한다.
        self.e.clock.advance(5_000);
        self.e.m.edit(&self.id, cmds)
    }

    #[track_caller]
    fn ok(&self, cmd: EditCmd) -> EditResult {
        self.edit(vec![cmd]).unwrap()
    }

    #[track_caller]
    fn undo(&self) {
        assert!(self.e.m.undo(&self.id).unwrap().is_some());
    }

    #[track_caller]
    fn redo(&self) {
        assert!(self.e.m.redo(&self.id).unwrap().is_some());
    }

    /// 화면 문서의 글자 모양에서 되읽은 최상위 문단들.
    fn riches(&self) -> Vec<Rich> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        let read = move |e: &mut bitgeul_core::engine::DocEngine| *o.lock().unwrap() = (0..).map_while(|p| e.para_rich(p)).collect();
        self.e.m.engine_for_test(&self.id, read).unwrap();
        let v = out.lock().unwrap().clone();
        v
    }

    fn screen(&self) -> Vec<String> {
        self.riches().iter().map(|r| show(r, &self.links)).collect()
    }

    #[track_caller]
    fn is(&self, want: &[&str]) {
        assert_eq!(self.screen(), want);
    }

    /// 저장하고 파일 글을 준다. 다시 읽은 글과 모양이 화면(빈 문단 빼고)과 같은지도 본다.
    #[track_caller]
    fn save(&self) -> String {
        let shown = self.riches();
        assert_eq!(self.e.m.save_now(&self.id).unwrap(), SaveState::Saved, "저장이 막혔다: {:?}", self.screen());
        let saved = String::from_utf8(std::fs::read(&self.path).unwrap()).unwrap();
        let shown = shown.iter().filter(|r| !r.is_empty() && r.text != " ").map(|r| show(&r.tidy(), &self.links));
        assert_eq!(read_back(&saved), shown.collect::<Vec<_>>(), "다시 읽은 것 = 화면\n{saved}");
        saved
    }
}

/// 글과 모양을 한 줄로: 모양이 있는 구간은 `«모양:글»`(b 굵게, i 기울임, s 취소선, c 코드, 링크는 주소 원문).
fn show(r: &Rich, links: &[String]) -> String {
    let mut out = String::new();
    let mut last = String::new();
    for (c, m) in r.chars() {
        let mut look: String = [(m.bold, 'b'), (m.italic, 'i'), (m.strike, 's'), (m.code, 'c')].iter().filter(|x| x.0 > 0).map(|x| x.1).collect();
        if m.link > 0 {
            look.push_str(&links[usize::from(m.link) - 1]);
        }
        if look != last {
            out.push_str(if last.is_empty() { "" } else { "»" });
            if !look.is_empty() {
                out.push_str(&format!("«{look}:"));
            }
            last = look;
        }
        out.push(c);
    }
    out + if last.is_empty() { "" } else { "»" }
}

/// 파일을 다시 읽은 글과 모양. 지운 조각의 자리에 남긴 빈칸 하나짜리 글은 뺀다.
fn read_back(src: &str) -> Vec<String> {
    let map = SourceMap::parse(src.as_bytes()).unwrap();
    map.blocks().iter().filter(|b| b.text != " ").map(|b| show(&b.rich(), map.links())).collect()
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn put(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.into() }
}

fn del(para: u32, from: u32, to: u32) -> EditCmd {
    EditCmd::DeleteRange { from: pos(para, from), to: pos(para, to) }
}

fn enter(para: u32, offset: u32) -> EditCmd {
    EditCmd::SplitParagraph { at: pos(para, offset) }
}

fn join(para: u32) -> EditCmd {
    EditCmd::JoinWithPrevious { at: pos(para, 0) }
}

fn chars(para: u32, from: u32, to: u32, props: CharProps) -> EditCmd {
    EditCmd::FormatChars { start: pos(para, from), end: pos(para, to), props }
}

fn bold(on: bool) -> CharProps {
    CharProps { bold: Some(on), ..Default::default() }
}

fn italic(on: bool) -> CharProps {
    CharProps { italic: Some(on), ..Default::default() }
}

fn strike(on: bool) -> CharProps {
    CharProps { strike: Some(on), ..Default::default() }
}

fn code(on: bool) -> CharProps {
    CharProps { code: Some(on), ..Default::default() }
}

#[test]
fn typing_takes_the_mark_and_leaves_other_bytes_alone() {
    let e = env();
    let src = "# __큰__ 제목 #\n\n앞 __굵은__ 글과 *기운* 글, ~지운~ 글.\n\n* 항목 **하나**  \n* 둘\n\n끝 `코드` 글\n";
    let d = e.open(src);
    d.is(&["«b:큰» 제목", "앞 «b:굵은» 글과 «i:기운» 글, «s:지운» 글.", "항목 «b:하나»", "둘", "끝 «c:코드» 글"]);
    assert_eq!(d.save(), src, "고치지 않은 문서");
    // 굵은 글 가운데와 끝에서 치면 굵다. 기호의 꼴(`__`)과 다른 줄은 그대로다.
    d.ok(put(1, 3, "직하"));
    d.ok(put(1, 6, "a"));
    d.is(&["«b:큰» 제목", "앞 «b:굵직하은a» 글과 «i:기운» 글, «s:지운» 글.", "항목 «b:하나»", "둘", "끝 «c:코드» 글"]);
    assert_eq!(d.save(), src.replace("__굵은__", "__굵직하은a__"));
    d.undo();
    d.undo();
    assert_eq!(d.save(), src);
    // 코드 안에서는 코드로, 코드 바로 뒤에서는 보통 글로 들어간다. 특수 글자도 그대로다.
    d.ok(put(4, 3, "*`&"));
    d.ok(put(4, 7, "값"));
    d.is(&["«b:큰» 제목", "앞 «b:굵은» 글과 «i:기운» 글, «s:지운» 글.", "항목 «b:하나»", "둘", "끝 «c:코*`&드»값 글"]);
    assert_eq!(d.save(), src.replace("`코드` 글", "``코*`&드``값 글"));
}

#[test]
fn format_marks_on_and_off() {
    let e = env();
    let src = "굵은글은 여기\n\n- **항목** 글\n\n# 제목 **하나**\n\n끝\n";
    let d = e.open(src);
    // 조사가 바로 붙어도 된다.
    d.ok(chars(0, 0, 3, bold(true)));
    assert_eq!(d.save(), src.replace("굵은글은", "**굵은글**은"));
    d.ok(chars(0, 1, 2, CharProps { italic: Some(true), strike: Some(true), ..Default::default() }));
    d.is(&["«b:굵»«bis:은»«b:글»은 여기", "«b:항목» 글", "제목 «b:하나»", "끝"]);
    d.save();
    d.undo();
    d.undo();
    assert_eq!(d.save(), src);
    d.redo();
    assert_eq!(d.save(), src.replace("굵은글은", "**굵은글**은"));
    d.undo();
    // 끄면 기호가 사라진다. 제목은 늘 굵으므로 켜도 달라지지 않고, 끄면 안의 `**`만 걷는다.
    d.ok(chars(1, 0, 2, bold(false)));
    d.ok(chars(2, 0, 5, bold(true)));
    assert_eq!(d.save(), src.replace("**항목**", "항목"));
    d.ok(chars(2, 0, 5, bold(false)));
    assert_eq!(d.save(), src.replace("**항목**", "항목").replace("**하나**", "하나"));
    // 여러 문단을 한 번에.
    d.ok(EditCmd::FormatChars { start: pos(1, 3), end: pos(3, 1), props: italic(true) });
    d.is(&["굵은글은 여기", "항목 «i:글»", "«i:제목 하나»", "«i:끝»"]);
    assert_eq!(d.save(), "굵은글은 여기\n\n- 항목 *글*\n\n# *제목 하나*\n\n*끝*\n");
    // 이미 그 모양이면 아무 일도 없다.
    let before = d.ok(chars(3, 0, 1, italic(true))).revision;
    assert_eq!(d.ok(chars(3, 0, 1, italic(true))).revision, before);
}

#[test]
fn punctuation_next_to_a_particle_gets_another_spelling() {
    let e = env();
    let d = e.open("그는 \"인용\"은 했다\n");
    d.ok(chars(0, 3, 7, bold(true)));
    d.is(&["그는 «b:\"인용\"»은 했다"]);
    // `**"인용"**은`은 굵게로 읽히지 않는다. 빈칸을 넣지 않고 다음 글자를 문자 참조로 적는다.
    assert_eq!(d.save(), "그는 **\"인용\"**&#51008; 했다\n");
    d.ok(put(0, 8, "!"));
    assert_eq!(d.save(), "그는 **\"인용\"**&#51008;! 했다\n");
}

#[test]
fn split_join_and_emptying_leave_no_stray_marks() {
    let e = env();
    let src = "가 **나다** 라\n\n- 하나 *둘셋*\n\n끝\n";
    let d = e.open(src);
    let r = d.ok(enter(0, 3));
    assert_eq!((r.caret.pos.para, r.caret.pos.offset), (1, 0));
    d.is(&["가 «b:나»", "«b:다» 라", "하나 «i:둘셋»", "끝"]);
    assert_eq!(d.save(), "가 **나**\n\n**다** 라\n\n- 하나 *둘셋*\n\n끝\n");
    d.ok(join(1));
    assert_eq!(d.save(), src);
    d.ok(enter(2 - 1, 4));
    assert_eq!(d.save(), "가 **나다** 라\n\n- 하나 *둘*\n- *셋*\n\n끝\n");
    d.undo();
    d.ok(join(1));
    d.is(&["가 «b:나다» 라하나 «i:둘셋»", "끝"]);
    assert_eq!(d.save(), "가 **나다** 라하나 *둘셋*\n\n끝\n");
    d.undo();
    // 굵은 글을 모두 지우면 기호도 없다.
    d.ok(del(0, 2, 4));
    assert_eq!(d.save(), src.replace("**나다**", ""));
    d.undo();
    assert_eq!(d.save(), src);
    // 문단 끝에서 Enter 뒤에 치는 글은 앞 글의 모양을 잇는다.
    d.ok(enter(1, 5));
    d.ok(put(2, 0, "넷"));
    assert_eq!(d.save(), src.replace("*둘셋*\n", "*둘셋*\n- *넷*\n"));
}

#[test]
fn link_text_changes_and_address_bytes_stay() {
    let e = env();
    let link = "](<https://example.invalid/가 나?q=1&amp;x=*y*>  '제 \"목')";
    let src = format!("앞 [글 **굵**{link} 뒤\n\n- [둘](b)\n");
    let d = e.open(&src);
    d.is(&[&format!("앞 «{link}:글 »«b{link}:굵» 뒤"), "«](b):둘»"]);
    d.ok(put(0, 3, "씨"));
    assert_eq!(d.save(), src.replace("[글", "[글씨"));
    // 링크 끝에서 친 글은 링크 밖이고, 앞에서 친 글도 그렇다.
    d.ok(put(1, 1, "셋"));
    d.ok(put(1, 0, "영"));
    d.is(&[&format!("앞 «{link}:글씨 »«b{link}:굵» 뒤"), "영«](b):둘»셋"]);
    assert_eq!(d.save(), src.replace("[글", "[글씨").replace("[둘](b)", "영[둘](b)셋"));
    // 가운데서 나누면 두 쪽이 모두 같은 주소의 링크다.
    d.ok(enter(0, 4));
    assert_eq!(d.save(), format!("앞 [글씨{link}\n\n[ **굵**{link} 뒤\n\n- 영[둘](b)셋\n").replace("\n\n[ **", "\n\n[&#32;**"));
    d.undo();
    // 다른 문단으로 옮겨 붙어도 주소가 따라온다.
    d.ok(join(1));
    assert_eq!(d.save(), format!("앞 [글씨 **굵**{link} 뒤영[둘](b)셋\n"));
    // 링크 글을 모두 지우면 주소도 사라진다.
    d.ok(del(0, 9, 10));
    assert_eq!(d.save(), format!("앞 [글씨 **굵**{link} 뒤영셋\n"));
}

#[test]
fn wrapped_paragraph_keeps_its_lines() {
    let e = env();
    for (bom, eol) in [("", "\n"), ("\u{feff}", "\r\n")] {
        let src = format!("{bom}첫 줄은 **굵고**\n둘째 줄은 길고\n셋째 줄이다.\n\n- 항목\n  이어진 줄\n\n끝\n").replace('\n', eol);
        let d = e.open(&src);
        d.is(&["첫 줄은 «b:굵고» 둘째 줄은 길고 셋째 줄이다.", "항목 이어진 줄", "끝"]);
        d.ok(put(0, 9, "도"));
        d.ok(put(1, 2, "은"));
        assert_eq!(d.save(), src.replace("둘째 줄은", "둘도째 줄은").replace("항목", "항목은"));
        // 줄이 나뉜 자리에서 문단을 나누면 앞뒤 줄의 자리는 남는다.
        d.ok(enter(0, 8));
        assert_eq!(d.save(), src.replace(&format!("고**{eol}둘째"), &format!("고** {eol}{eol}둘도째")).replace("** ", "**&#32;").replace("항목", "항목은"));
        e.m.close(&d.id).unwrap();
    }
}

/// 똑같은 줄이 여럿이거나 같은 글자가 많아 어디가 그대로인지 여러 가지로 볼 수 있을 때도, 손대지 않은 표기는 바이트까지 그대로다.
#[test]
fn repeated_text_keeps_its_notation_when_two_places_change() {
    let e = env();
    for (line, eol) in [
        ("담당 &middot; 교무부", "<br>\n"),
        ("담당 &middot; 교무부", "\\\n"),
        ("담당 &middot; 교무부", "  \n"),
        ("담당 &middot; 교무부", "\n"),
        ("담당 &amp; 교무부", "<br>\n"),
        ("담당 \\* 교무부", "<br>\n"),
        ("담당 <https://a.kr> 교무부", "<br>\n"),
    ] {
        for n in [3, 4, 6] {
            let src = format!("{}끝\n", format!("{line}{eol}").repeat(n));
            let d = e.open(&src);
            let len = (d.riches()[0].text.chars().count() as u32 - 1) / n as u32;
            // 셋째 줄 끝, 그리고 첫 줄 앞.
            d.ok(put(0, 3 * len - 1, "나"));
            d.ok(put(0, 0, "새"));
            let mut lines = vec![line.to_string(); n];
            lines[0].insert(0, '새');
            lines[2].push('나');
            assert_eq!(d.save(), lines.iter().map(|l| format!("{l}{eol}")).collect::<String>() + "끝\n", "{line} {eol:?} {n}");
            d.undo();
            d.undo();
            assert_eq!(d.save(), src);
            e.m.close(&d.id).unwrap();
        }
    }
    // 한 줄 안에서도 그렇다.
    let d = e.open("가 &copy; 가격 100원 제목\n");
    d.ok(del(0, 4, 11));
    d.ok(put(0, 4, "새"));
    d.ok(put(0, 1, " 끼움 "));
    assert_eq!(d.save(), "가 끼움  &copy; 새 제목\n");
}

/// 한 문단의 떨어진 두 곳을 고쳐도 그 사이의 줄은 바이트까지 그대로다.
#[test]
fn lines_between_two_edits_keep_their_bytes() {
    let e = env();
    // 첫 줄의 맨 앞과 마지막 줄의 첫 글자 뒤에 글을 넣는다.
    for src in [
        "수신 하나<br>\n참조 둘 &middot; 셋<br>\n경유 셋<br>\n제목 넷\n",
        "하나   \n둘 &amp; 셋    \n셋   \n넷\n",
        "하나  \n둘  \n셋\\\n넷\n",
        "하나  \n둘  \n셋  \r\n넷\r\n",
        "하나 \n  둘 \\* 별\n 셋 &#45;\n넷\n",
        "하나<br />둘 __굵게__ &lt;<BR>\n셋<br/>\n넷\n",
        "- 하나<br>\n  둘 &middot; 셋<br>\n    넷\n- 다음\n",
        "가 __나__ &middot; ~다~ <https://a.b/c_d> ``라`` \\\\\n넷\n",
    ] {
        let d = e.open(src);
        let shown = d.riches()[0].text.clone();
        let last = shown.chars().count() as u32 - shown.chars().rev().position(|c| c == '넷').unwrap() as u32;
        let (head, rest) = src.split_at(if src.starts_with("- ") { 2 } else { 0 });
        let want = format!("{head}새{}", rest.replacen('넷', "넷끝", 1));
        d.ok(put(0, 0, "새"));
        d.ok(put(0, last + 1, "끝"));
        assert_eq!(d.save(), want);
        d.undo();
        d.undo();
        assert_eq!(d.save(), src);
        // 한 묶음으로 고쳐도 같다.
        d.edit(vec![put(0, last, "끝"), put(0, 0, "새")]).unwrap();
        assert_eq!(d.save(), want);
        e.m.close(&d.id).unwrap();
    }
    // 두 줄을 통째로 바꾸고 하나를 지워도 남은 줄은 그대로다.
    let src = "하나 &middot; 일<br>\n둘 &middot; 이<br>\n셋 &middot; 삼<br>\n넷 &middot; 사<br>\n다섯\n";
    let d = e.open(src);
    d.ok(del(0, 13, 18));
    d.ok(put(0, 13, "새 줄"));
    d.ok(del(0, 0, 6));
    d.ok(put(0, 0, "처음"));
    assert_eq!(d.save(), "처음<br>\n둘 &middot; 이<br>\n새 줄<br>\n넷 &middot; 사<br>\n다섯\n");
}

/// 접어 쓴 문단의 여러 줄에 빈칸이 든 말을 넣어도 원문의 줄 수는 그대로다: 친 빈칸은 빈칸이고 줄바꿈은 제자리에 남는다.
#[test]
fn typed_spaces_do_not_become_line_ends() {
    let e = env();
    for (head, pad) in [("", ""), ("1. ", "   "), ("- ", "  ")] {
        // 넣을 (자리, 글)과 그 뒤의 세 줄.
        type Way = (&'static [(u32, &'static str)], [&'static str; 3]);
        let ways: [Way; 6] = [
            (&[(2, "바꾼 말")], ["가나바꾼 말", "다라", "마바"]),
            (&[(2, "바꾼 말"), (9, "바꾼 말")], ["가나바꾼 말", "다라바꾼 말", "마바"]),
            (&[(2, " 바꾼 말")], ["가나 바꾼 말", "다라", "마바"]),
            (&[(2, " 바꾼 말"), (10, " 또 넣은 말")], ["가나 바꾼 말", "다라 또 넣은 말", "마바"]),
            (&[(3, "바꾼 말 "), (9, " 말")], ["가나", "바꾼 말 다 말라", "마바"]),
            (&[(6, "새 말 "), (3, "새 말 "), (0, "새 말 ")], ["새 말 가나", "새 말 다라", "새 말 마바"]),
        ];
        for (puts, want) in ways {
            let lines = |l: [&str; 3]| format!("{head}{}\n{pad}{}\n{pad}{}\n", l[0], l[1], l[2]);
            let src = lines(["가나", "다라", "마바"]);
            let d = e.open(&src);
            for (at, text) in puts {
                d.ok(put(0, *at, text));
            }
            assert_eq!(d.save(), lines(want), "{puts:?}");
            while e.m.undo(&d.id).unwrap().is_some() {}
            assert_eq!(d.save(), src);
            e.m.close(&d.id).unwrap();
        }
    }
    // 줄바꿈이던 빈칸을 지우고 다시 친 빈칸은 원문의 줄바꿈으로 둔다.
    let d = e.open("가나\n다라\n");
    d.ok(del(0, 2, 3));
    d.ok(put(0, 2, " "));
    assert_eq!(d.save(), "가나\n다라\n");
}

/// 앞에 글자가 붙으면 다르게 적어야 하는 표기로 시작하는 줄의 맨 앞에 글을 쳐도, 앞 줄은 줄 나눔의 표기까지 그대로다.
#[test]
fn typing_at_a_line_start_leaves_the_line_above() {
    let e = env();
    for eol in ["<br/>\n", "<BR>\n", "    \n", "  \n", "\\\n", "<br>\n", "\n", "<br/>"] {
        for (line, want) in [("__둘__ 끝", "새**둘** 끝"), ("_둘_ 끝", "새*둘* 끝"), ("**\"둘\"** 끝", ""), ("**둘** 끝", "새**둘** 끝")] {
            let src = format!("가나 &middot; 글{eol}{line}<br/>\n셋 &middot;    \n넷\\\n다섯\n");
            let d = e.open(&src);
            let at = d.riches()[0].text.chars().position(|c| c == '둘').unwrap() as u32 - u32::from(line.contains('"'));
            d.ok(put(0, at, "새"));
            let saved = d.save();
            let (head, tail) = (format!("가나 &middot; 글{eol}"), "<br/>\n셋 &middot;    \n넷\\\n다섯\n");
            assert!(saved.starts_with(&head) && saved.ends_with(tail), "{src:?} → {saved:?}");
            // 따옴표에 붙은 굵은 글은 그 줄 안에서 어떻게 적든 된다.
            if !want.is_empty() {
                assert_eq!(saved, format!("{head}{want}{tail}"));
            }
            d.undo();
            assert_eq!(d.save(), src);
            e.m.close(&d.id).unwrap();
        }
    }
}

/// 여러 줄 문단의 아무 줄에나 잇달아 글을 넣어도, 손대지 않은 줄은 줄 나눔의 표기까지 바이트 그대로고 줄 수도 그대로다. `MD_LINES_ROUNDS`(판 수)와
/// `MD_LINES_SEED`(첫 씨앗)를 줄 수 있다.
#[test]
fn untouched_lines_keep_their_bytes() {
    let env = env();
    let var = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, rounds) = (var("MD_LINES_SEED", 1), var("MD_LINES_ROUNDS", 60));
    // (원문, 보이는 글)
    let lines = [
        ("하나", "하나"),
        ("둘 &middot; 셋", "둘 · 셋"),
        ("__넷__ 끝", "넷 끝"),
        ("_다섯_ 여섯", "다섯 여섯"),
        ("**\"인용\"** 뒤", "\"인용\" 뒤"),
        ("[일곱](a) 뒤", "일곱 뒤"),
        ("앞 `여덟`", "앞 여덟"),
        ("**아홉** &amp;", "아홉 &"),
        ("가 \\* 나", "가 * 나"),
    ];
    let ends = ["\n", "\n", "  \n", "    \n", "<br>\n", "<br/>\n", "\\\n"];
    for seed in from..from + rounds {
        let mut rng = Rng(0xd1b5_4a32 ^ (seed * 7_393));
        let picks: Vec<_> = (0..3 + rng.below(4)).map(|_| (lines[rng.below(lines.len())], ends[rng.below(ends.len())])).collect();
        let last = picks.len() - 1;
        let was: Vec<String> = picks.iter().enumerate().map(|(i, (l, e))| format!("{}{}", l.0, if i == last { "\n" } else { e })).collect();
        let mut lens: Vec<usize> = picks.iter().map(|p| p.0 .1.chars().count()).collect();
        let src = was.concat();
        let d = env.open(&src);
        let mut hit = vec![false; lens.len()];
        let mut log = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let i = rng.below(lens.len());
            let word = ["새", "바꾼 말", " 앞칸", "뒤칸 "][rng.below(4)];
            let o = [0, lens[i], rng.below(lens[i] + 1)][rng.below(3)];
            let at = lens[..i].iter().map(|n| n + 1).sum::<usize>() + o;
            log.push(format!("{i}째 줄 {o} {word:?}"));
            d.ok(put(0, at as u32, word));
            lens[i] += word.chars().count();
            hit[i] = true;
            let saved = d.save();
            let now: Vec<&str> = saved.split_inclusive('\n').collect();
            assert_eq!(now.len(), was.len(), "씨앗 {seed} {src:?} {log:?} → {saved:?}");
            for k in (0..was.len()).filter(|k| !hit[*k]) {
                assert_eq!(now[k], was[k], "씨앗 {seed} {k}째 줄 {src:?} {log:?} → {saved:?}");
            }
        }
        while env.m.undo(&d.id).unwrap().is_some() {}
        assert_eq!(d.save(), src);
        env.m.close(&d.id).unwrap();
    }
}

/// 새 줄 나눔은 그 문단이나 문서가 쓰는 꼴을 따른다. `<br>`도 그 하나이고, 그 뒤에서 줄을 바꾸는지까지 따른다.
#[test]
fn new_breaks_follow_the_document() {
    let e = env();
    for (src, want) in [
        ("다라\n", "다\\\n라\n"),
        ("가  \n나\n\n다라\n", "다  \n라\n"),
        ("가<br>\n나\n\n다라\n", "다<br>\n라\n"),
        ("가<br/>\r\n나\r\n\r\n다라\r\n", "다<br>\r\n라\r\n"),
        ("가<br>나\n\n다라\n", "다<br>라\n"),
        ("가<br>\n나<br>\n라<br>\n마\n\n나  \n나\n\n라  \n나\n\n다라\n", "다  \n라\n"),
        ("- 가<br>\n  나\n- 다라\n", "- 다<br>\n  라\n"),
        // 한 줄 제목과 문단 끝에는 `<br>`밖에 쓸 수 없으므로 고른 꼴이 아니다.
        ("# 가<br>나\n\n다<br>\n\n다라\n", "다\\\n라\n"),
        ("`<br>` 표시\n\n다라\n", "다\\\n라\n"),
    ] {
        let d = e.open(src);
        let last = d.riches().len() as u32 - 1;
        d.ok(put(last, 1, "\n"));
        let saved = d.save();
        assert_eq!(saved.strip_prefix(src.trim_end().strip_suffix("다라").unwrap().trim_end_matches("- ")), Some(want), "{src:?} → {saved:?}");
        e.m.close(&d.id).unwrap();
    }
    // 문단이 쓰는 꼴이 문서보다 앞선다.
    let d = e.open("가  \n나\n\n가  \n나\n\n다<br>\n라마\n");
    d.ok(put(2, 3, "\n"));
    assert_eq!(d.save(), "가  \n나\n\n가  \n나\n\n다<br>\n라<br>\n마\n");
}

#[test]
fn kind_change_keeps_marks() {
    let e = env();
    let src = "가 **나** [다](a)\n\n끝\n";
    let d = e.open(src);
    let set = |block| EditCmd::SetBlockKind { start: pos(0, 0), end: pos(0, 0), block };
    d.ok(set(BlockKind::Heading(2)));
    d.is(&["가 «b:나» «](a):다»", "끝"]);
    assert_eq!(d.save(), format!("## {src}"));
    d.ok(put(0, 3, "라"));
    d.ok(set(BlockKind::Bullet));
    assert_eq!(d.save(), "- 가 **나라** [다](a)\n\n끝\n");
    d.undo();
    d.undo();
    d.undo();
    assert_eq!(d.save(), src);
}

/// 화면이 보내는 그대로: 닫는 기호까지 친 뒤 "모양 입히고 기호 지우기"를 한 요청으로. 되돌리기 한 번이면 친 글자가 남는다.
#[test]
fn typed_delimiters_become_marks_and_undo_returns_them() {
    let e = env();
    let d = e.open("");
    d.ok(put(0, 0, "가 **굵게**"));
    let turn = |props: CharProps, from: u32, to: u32, n: u32| {
        // 첫 명령(빈 범위)은 되돌린 뒤의 커서를 친 글자 뒤에 두려는 것이다.
        vec![chars(0, to, to, props.clone()), chars(0, from + n, to - n, props), del(0, from, from + n), del(0, to - 2 * n, to - n)]
    };
    let r = d.edit(turn(bold(true), 2, 8, 2)).unwrap();
    assert_eq!(r.caret.pos, pos(0, 4));
    d.is(&["가 «b:굵게»"]);
    d.edit(vec![put(0, 4, "는"), chars(0, 4, 5, bold(false))]).unwrap();
    d.is(&["가 «b:굵게»는"]);
    assert_eq!(d.save(), "가 **굵게**는");
    d.undo();
    let back = e.m.undo(&d.id).unwrap().unwrap();
    assert_eq!(back.caret.pos, pos(0, 8));
    d.is(&["가 **굵게**"]);
    assert_eq!(d.save(), "가 \\*\\*굵게\\*\\*");
    d.ok(put(0, 8, " `a*b`"));
    d.edit(turn(code(true), 9, 14, 1)).unwrap();
    assert_eq!(d.save(), "가 \\*\\*굵게\\*\\* `a*b`");
}

#[test]
fn composition_takes_the_mark() {
    let e = env();
    let d = e.open("**가** `나` 다\n");
    for (at, want) in [(1, "«b:가글» «c:나» 다"), (3, "«b:가» «c:나»글 다"), (2, "«b:가» 글«c:나» 다")] {
        e.m.compose(&d.id, pos(0, at), "그".into()).unwrap();
        e.m.compose(&d.id, pos(0, at), "글".into()).unwrap();
        assert_eq!(d.screen(), [want], "조합 중 {at}");
        // 조합 중인 글이 있어도 검사는 그 글이 없는 문서 기준이다.
        d.ok(put(0, at, "글"));
        assert_eq!(d.screen(), [want], "굳힌 뒤 {at}");
        d.undo();
    }
    assert_eq!(d.save(), "**가** `나` 다\n");
}

#[test]
fn state_reports_marks() {
    let e = env();
    let d = e.open("**가**나~~다~~\n");
    let state = |a, b| {
        let s = e.m.format_state(&d.id, pos(0, a), pos(0, b)).unwrap();
        assert_eq!(s.code, Some(false));
        (s.chars.bold, s.strike)
    };
    assert_eq!(state(0, 1), (Some(true), Some(false)));
    assert_eq!(state(1, 2), (Some(false), Some(false)));
    assert_eq!(state(2, 3), (Some(false), Some(true)));
    assert_eq!(state(1, 3).1, Some(false));
    let d = e.open("가`나`다\n");
    let code = |a, b| e.m.format_state(&d.id, pos(0, a), pos(0, b)).unwrap().code;
    assert_eq!((code(1, 2), code(0, 2), code(2, 2)), (Some(true), Some(false), Some(true)));
}

#[test]
fn list_heads_do_not_take_the_look_of_the_last_words() {
    let e = env();
    // 글자마다의 `<text …>`에서 글을 뺀 모양(자리도 뺀다).
    let looks = |d: &Doc| {
        let svg = e.m.render_svg(&d.id, 0).unwrap();
        let head = |c: &str| {
            let end = svg.find(&format!(">{c}</text>")).unwrap_or_else(|| panic!("{c}: {svg}"));
            let tag = &svg[svg[..end].rfind("<text").unwrap()..end];
            tag.split_once("font-family").unwrap().1.to_string()
        };
        (head("•"), head("7"))
    };
    let plain = looks(&e.open("- 가 나\n\n7. 다 라\n"));
    for marked in ["- 가 [나](b)\n\n7. 다 **라**\n", "- 가 *나*\n\n7. 다 [라](b)\n", "- **가**\n\n7. `라`\n"] {
        assert_eq!(looks(&e.open(marked)), plain, "{marked}");
    }
}

#[test]
fn unsure_inline_stays_locked() {
    let e = env();
    for src in [
        "가 ![그림](a.png) 나\n",
        "가 <b>나</b>\n",
        "가[^1] 나\n\n[^1]: 각주\n",
        "가 $x$ 와 $y$\n",
        "가 [나][이름] 다\n\n[이름]: https://example.invalid\n",
        "가 [나](a \"제\n목\") 다\n",
        "가 *나 **다* 라**\n",
        "가&#10;나\n",
    ] {
        let d = e.open(src);
        let r = d.edit(vec![put(0, 0, "가")]).map(|_| ());
        assert_eq!(r, Err(ErrorCode::PartLocked), "{src:?} {:?}", d.screen());
        let r = d.edit(vec![chars(0, 0, 1, bold(true))]).map(|_| ());
        assert_eq!(r, Err(ErrorCode::PartLocked), "{src:?}");
        assert_eq!(d.save_bytes(), src);
        e.m.close(&d.id).unwrap();
    }
}

impl Doc<'_> {
    fn save_bytes(&self) -> String {
        self.e.m.save_now(&self.id).unwrap();
        String::from_utf8(std::fs::read(&self.path).unwrap()).unwrap()
    }
}

/// 씨앗을 고정한 작은 난수(xorshift).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// 치기·지우기·바꾸기·나누기·합치기·모양 켜고 끄기·종류 바꾸기·되돌리기·저장을 마구 섞어도 저장이 늘 되고, 다시 읽은 글과
/// 모양이 화면과 같다. `MD_INLINE_ROUNDS`를 주면 그만큼 더 돈다.
#[test]
fn random_marks_always_save_and_read_back() {
    let docs = [
        "",
        "가 **나다** *라* ~~마~~ `바` [사아](a)\n",
        "# 제목 __하나__ 끝\n글 **굵은** 글\n이어진 *줄*\n- 가 [나 **다** 라](<b c> \"제\")\n- `코 드`다\n\n끝",
        "가 _나_ 다\r\n라 ~마~ 바\r\n\r\n1. **하나**\r\n2. 둘 \\*별\\* &amp;\r\n\r\n밑줄 *제목*\r\n===\r\n",
        "가 **나  \n다** 라\\\n[마<br>바](a)\n\n- 가<br>\n  나\n\n# 제<br>목\n\n<https://a.b/c_d> 끝\n",
        "- **가**\n  - *나* [다](c)\n\n  딸린 **글**\n- 라\n\n가 ![그림](a) 나\n\n***마***\n",
    ];
    let words = ["가", "나 다", "\n", "\n", "*", "**", "`", "_", " ", "\"말\"", "은", "[", "](", "~~", "\\", "&", "# ", "- ", "1. ", "!", "a_b"];
    let env = env();
    let rounds: u64 = std::env::var("MD_INLINE_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut refused = 0;
    let mut done = 0;
    for (n, src) in docs.iter().enumerate() {
        for seed in 1..=rounds {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 * 977 + seed * 31));
            let d = env.open(src);
            let mut log: Vec<String> = Vec::new();
            for turn in 0..48 {
                let shown = d.riches();
                let p = rng.below(shown.len());
                let len = shown[p].len();
                let mut spot = || rng.below(len as usize + 1) as u32;
                let (x, y) = (spot(), spot());
                let (a, b) = (x.min(y), x.max(y));
                let p32 = p as u32;
                let on = rng.below(3) > 0;
                let cmd = match rng.below(14) {
                    0..=3 => put(p32, x, words[rng.below(words.len())]),
                    4 => enter(p32, x),
                    5 if p > 0 => join(p32),
                    6 => del(p32, a, b.min(a + 3)),
                    7 if a < b => {
                        let expect = shown[p].text.chars().skip(a as usize).take((b - a) as usize).collect();
                        EditCmd::ReplaceRange { start: pos(p32, a), end: pos(p32, b), text: words[rng.below(words.len())].replace('\n', "가"), expect }
                    }
                    8 => chars(p32, a, b, bold(on)),
                    9 => chars(p32, a, b, italic(on)),
                    10 => chars(p32, a, b, strike(on)),
                    11 => chars(p32, a, b, code(on)),
                    12 => {
                        let back = rng.below(3) > 0;
                        let r = if back { env.m.undo(&d.id) } else { env.m.redo(&d.id) };
                        r.unwrap();
                        log.push(if back { "되돌리기" } else { "다시 하기" }.into());
                        continue;
                    }
                    _ => EditCmd::SetBlockKind {
                        start: pos(p32, 0),
                        end: pos(p32, 0),
                        block: [BlockKind::Body, BlockKind::Bullet, BlockKind::Heading(2)][rng.below(3)],
                    },
                };
                log.push(format!("{cmd:?}"));
                match d.edit(vec![cmd]) {
                    Ok(_) => done += 1,
                    Err(ErrorCode::PartLocked | ErrorCode::MdBlockKind | ErrorCode::MdEditUnsupported) => {
                        refused += 1;
                        assert_eq!(d.riches(), shown, "거절한 고침은 화면을 바꾸지 않는다");
                    }
                    Err(c) => panic!("문서 {n} 씨앗 {seed}: {c:?}\n{}", log.join("\n")),
                }
                if turn % 2 == 1 {
                    let shown = d.riches();
                    let state = env.m.save_now(&d.id).unwrap();
                    let saved = std::fs::read_to_string(&d.path).unwrap();
                    let at = || format!("문서 {n} 씨앗 {seed} {src:?}\n{}\n화면 {:#?}\n{saved}", log.join("\n"), d.screen());
                    assert_eq!(state, SaveState::Saved, "{}", at());
                    let want = shown.iter().filter(|r| !r.is_void() && r.text != " ").map(|r| show(&r.tidy(), &d.links));
                    assert_eq!(read_back(&saved), want.collect::<Vec<_>>(), "{}", at());
                }
            }
            env.m.close(&d.id).unwrap();
        }
    }
    eprintln!("한 고침 {done}, 거절 {refused}");
    assert!(done > refused * 3, "너무 많이 거절했다: {refused}/{done}");
}

/// 3,000문단 문서에서 글자 치기와 굵게 켜기에 걸리는 시간을 잰다(기록용).
/// `cargo test -p bitgeul-core --all-features --test md_inline -- --ignored --nocapture time_`
#[test]
#[ignore = "시간 재기"]
fn time_typing_in_a_long_document() {
    let e = env();
    let count: u32 = std::env::var("MD_TIME_PARAS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    for (name, para) in [("서식 있음", "앞 **굵은** 글과 *기운* 글, [링크](a) 그리고 `코드`가 든 문단이다."), ("서식 없음", "꾸밈이 하나도 없는 보통 문단이다. 길이는 비슷하게 맞춘다.")] {
        let t = Instant::now();
        let d = e.open(&format!("{para}\n\n").repeat(count as usize));
        eprintln!("{name}: 여는 시간 {:?}", t.elapsed());
        let at = count / 2;
        d.ok(put(at, 4, "가")); // 처음 한 번은 준비가 든다.
        let mid = |f: &mut dyn FnMut(u32)| {
            let mut t: Vec<Duration> = (0..40)
                .map(|i| {
                    let t = Instant::now();
                    f(i);
                    t.elapsed()
                })
                .collect();
            t.sort();
            (t[20], t[39])
        };
        let typed = mid(&mut |i| drop(d.ok(put(at, 5 + i, "나"))));
        let marked = mid(&mut |i| drop(d.ok(chars(at, 4, 20, bold(i % 2 == 0)))));
        eprintln!("{name}: 글자 치기 가운데값 {:?} 가장 긴 것 {:?}, 굵게 가운데값 {:?} 가장 긴 것 {:?}", typed.0, typed.1, marked.0, marked.1);
        e.m.close(&d.id).unwrap();
    }
}
