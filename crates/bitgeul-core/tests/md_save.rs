//! 첫 바퀴 C3: 마크다운 세션 연결과 저장. 고친 말단 조각의 범위만 새 글로 바꿔 끼우고, 쓰기 전에 검증하고,
//! 어긋나면 파일을 그대로 둔다. 사용자가 고치지 않은 바이트는 한 바이트도 바뀌지 않는다.
//! `cargo test -p bitgeul-core --all-features --test md_save`
//!
//! 시계는 `ManualClock`이라 자동 저장은 돌지 않는다. 저장은 `save_now`(강제)로만 한다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::archive::archive_id;
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::markdown::{self, Eol, FragKind, MdEdits, SourceMap, Span};
use bitgeul_core::protocol::{
    CharProps, DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, FindMatch, ParaProps, SaveReason, SaveState, TextPos,
};
use bitgeul_core::session::DocManager;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

struct Env {
    m: DocManager,
    dir: TempDir,
    data: TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = clock;
    cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
    cfg.temp_roots = Vec::new();
    Env { m: DocManager::with_config(Arc::new(cfg)), dir, data }
}

impl Env {
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        let s = self.m.wait_settled(&s.doc_id, LONG).unwrap();
        assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
        assert_eq!(s.format, Some(DocFormat::Markdown));
        s.doc_id
    }

    fn edit(&self, id: &str, cmds: Vec<EditCmd>) -> Result<(), ErrorCode> {
        self.m.edit(id, cmds).map(|_| ())
    }

    fn save(&self, id: &str) -> SaveState {
        self.m.save_now(id).unwrap()
    }

    /// 지금 최상위 문단 글.
    fn texts(&self, id: &str) -> Vec<String> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.m
            .engine_for_test(id, move |e| {
                *o.lock().unwrap() = e.para_texts().into_iter().map(|r| r.2).collect();
            })
            .unwrap();
        let v = out.lock().unwrap().clone();
        v
    }

    fn summary(&self, id: &str) -> DocSummary {
        self.m.status(id).unwrap()
    }
}

fn revision(s: &DocSummary) -> u64 {
    match s.status {
        DocStatus::Ready { revision, .. } => revision,
        ref other => panic!("Ready여야 한다: {other:?}"),
    }
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/md_samples").join(name)).unwrap()
}

fn samples() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/md_samples");
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    out.sort();
    assert!(out.len() >= 20);
    out
}

fn crlf(b: &[u8]) -> Vec<u8> {
    String::from_utf8(b.to_vec()).unwrap().replace('\n', "\r\n").into_bytes()
}

fn bom(b: &[u8]) -> Vec<u8> {
    let mut v = vec![0xEF, 0xBB, 0xBF];
    v.extend_from_slice(b);
    v
}

fn no_final_newline(b: &[u8]) -> Vec<u8> {
    let mut v = b.to_vec();
    while matches!(v.last(), Some(b'\n' | b'\r')) {
        v.pop();
    }
    v
}

/// 블록(= 엔진 최상위 문단) 번호와 그 조각.
fn block(map: &SourceMap, text: &str) -> (u32, bitgeul_core::markdown::Frag) {
    let blocks = map.blocks();
    let i = blocks.iter().position(|b| b.text == text).unwrap_or_else(|| panic!("블록 {text:?}: {blocks:#?}"));
    let Span::Frag(f) = &map.spans[blocks[i].frag] else { unreachable!() };
    (i as u32, f.clone())
}

fn char_len(s: &str) -> u32 {
    s.chars().count() as u32
}

/// `a`와 `b`가 같은 앞부분·뒷부분을 갖고 가운데만 다르다고 할 때, 바뀐 범위(`a` 기준).
fn changed_range(a: &[u8], b: &[u8]) -> std::ops::Range<usize> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let suf = suf.min(a.len() - pre).min(b.len() - pre);
    pre..a.len() - suf
}

// ---------- 시험 ----------

#[test]
fn open_save_untouched_is_byte_identical() {
    // 쓰기 함수: 예 전부와 CRLF·BOM·끝 줄바꿈 없음 변형에서, 고친 것 없이 쓰면 원문 그대로이고 검증을 지난다.
    for (name, bytes) in samples() {
        for (label, b) in [
            ("원문", bytes.clone()),
            ("CRLF", crlf(&bytes)),
            ("BOM", bom(&bytes)),
            ("끝 줄바꿈 없음", no_final_newline(&bytes)),
        ] {
            let map = SourceMap::parse(&b).unwrap();
            let out = markdown::write(&map, &MdEdits::default()).unwrap();
            assert_eq!(out, b, "{name} {label}");
            markdown::verify(&map, &out, &MdEdits::default()).unwrap_or_else(|f| panic!("{name} {label}: {f:?}"));
        }
    }
    // 세션: 열고 강제 저장해도, 다른 곳에 저장(늘 쓴다)해도 바이트가 같다.
    let e = env();
    for (name, bytes) in samples() {
        let path = e.put(&name, &bytes);
        let id = e.open(&path);
        assert_eq!(e.save(&id), SaveState::Saved, "{name}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name}: 강제 저장");
        let other = e.dir.path().join(format!("사본-{name}"));
        e.m.save_as(&id, &other).unwrap_or_else(|c| panic!("{name}: 다른 곳에 저장 {c:?}"));
        assert_eq!(std::fs::read(&other).unwrap(), bytes, "{name}: 다른 곳에 저장");
        e.m.close(&id).unwrap();
    }
}

#[test]
fn edit_one_para_changes_only_that_range() {
    let e = env();
    let orig = sample("01-reply-draft.md");
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let text = "수신: 가상시 보기구청 총무과장";
    let (para, f) = block(&map, text);
    e.edit(&id, vec![EditCmd::InsertText { at: pos(para, char_len(text)), text: " 귀하".into() }]).unwrap();
    assert_eq!(e.texts(&id)[para as usize], format!("{text} 귀하"));
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    let r = changed_range(&orig, &saved);
    assert!(r.start >= f.range.start && r.end <= f.range.end, "바뀐 범위 {r:?}가 조각 {:?} 안", f.range);
    assert_eq!(&saved[..f.range.start], &orig[..f.range.start]);
    assert_eq!(&saved[f.range.start + format!("{text} 귀하").len()..], &orig[f.range.end..]);
    // 다시 파싱하면 그 조각의 글이 화면 글이다.
    let again = SourceMap::parse(&saved).unwrap();
    assert!(again.blocks().iter().any(|b| b.text == format!("{text} 귀하")));
}

#[test]
fn escape_new_markdown_chars() {
    let e = env();
    let orig = sample("20-short.md");
    let path = e.put("짧은.md", &orig);
    let id = e.open(&path);
    let typed = " *별* _밑_ `코드` [링크](주소) <b>굵게</b> a&b | 칸 ~~취소~~ # 끝 ";
    e.edit(&id, vec![EditCmd::InsertText { at: pos(0, char_len("짧은 메모 한 줄.")), text: typed.into() }])
        .unwrap();
    // 새 문단: 줄 앞에서 뜻을 갖는 글들.
    let lines = ["# 제목 아님", "- 목록 아님", "1. 번호 아님", "> 인용 아님", "---", "    네 칸 들여쓰기"];
    let mut cmds = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        let p = k as u32;
        let end = if k == 0 { char_len("짧은 메모 한 줄.") + char_len(typed) } else { char_len(lines[k - 1]) };
        cmds.push(EditCmd::SplitParagraph { at: pos(p, end) });
        cmds.push(EditCmd::InsertText { at: pos(p + 1, 0), text: (*l).into() });
    }
    e.edit(&id, cmds).unwrap();
    let screen = e.texts(&id);
    assert_eq!(screen.len(), 1 + lines.len());
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    let map = SourceMap::parse(&saved).unwrap();
    let got: Vec<String> = map.blocks().into_iter().map(|b| b.text).collect();
    assert_eq!(got, screen, "다시 파싱한 글 = 화면 글\n{}", String::from_utf8_lossy(&saved));
    assert!(map.blocks().iter().all(|b| b.kind == FragKind::Para), "모두 문단이어야 한다: {:?}", map.blocks());
    // 다시 열어도 같은 글이다.
    e.m.close(&id).unwrap();
    let id = e.open(&path);
    assert_eq!(e.texts(&id), screen);
}

#[test]
fn crlf_doc_keeps_crlf() {
    let e = env();
    let orig = crlf(&sample("01-reply-draft.md"));
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let text = "붙임 자료는 두 가지입니다.";
    let (para, _) = block(&map, text);
    e.edit(
        &id,
        vec![
            EditCmd::InsertText { at: pos(para, 0), text: "다음 ".into() },
            EditCmd::SplitParagraph { at: pos(para, char_len("다음 붙임 자료는")) },
        ],
    )
    .unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    assert_ne!(saved, orig);
    let lone_lf = saved.iter().enumerate().filter(|(i, b)| **b == b'\n' && (*i == 0 || saved[i - 1] != b'\r')).count();
    assert_eq!(lone_lf, 0, "LF만 쓴 줄이 없어야 한다: {:?}", String::from_utf8_lossy(&saved));
    let again = SourceMap::parse(&saved).unwrap();
    assert_eq!(again.eol, Eol::Crlf);
    let texts: Vec<String> = again.blocks().into_iter().map(|b| b.text).collect();
    assert!(texts.contains(&"다음 붙임 자료는".to_string()) && texts.contains(&" 두 가지입니다.".to_string()), "{texts:?}");
}

#[test]
fn format_cmd_refused() {
    let e = env();
    let path = e.put("짧은.md", &sample("20-short.md"));
    let id = e.open(&path);
    let before = revision(&e.summary(&id));
    // 굵게·기울임·취소선·코드는 받지만(W3, `md_inline.rs`), 마크다운에 없는 속성이 하나라도 섞이면 거절한다.
    let bold = CharProps { bold: Some(true), size: Some(1200), ..Default::default() };
    for props in [
        bold.clone(),
        CharProps { size: Some(1200), ..Default::default() },
        CharProps { underline: Some(true), ..Default::default() },
        CharProps { color: Some("#ff0000".into()), ..Default::default() },
        CharProps { font: Some("바탕".into()), ..Default::default() },
    ] {
        let r = e.edit(&id, vec![EditCmd::FormatChars { start: pos(0, 0), end: pos(0, 2), props }]);
        assert_eq!(r, Err(ErrorCode::MdEditUnsupported));
    }
    let center = ParaProps { align: Some(bitgeul_core::protocol::Align::Center), ..Default::default() };
    let r = e.edit(&id, vec![EditCmd::FormatParas { start: pos(0, 0), end: pos(0, 0), props: center }]);
    assert_eq!(r, Err(ErrorCode::MdEditUnsupported));
    // 글 넣기와 섞여 와도 묶음 전체를 거절한다.
    let r = e.edit(
        &id,
        vec![
            EditCmd::InsertText { at: pos(0, 0), text: "가".into() },
            EditCmd::FormatChars { start: pos(0, 0), end: pos(0, 1), props: bold },
        ],
    );
    assert_eq!(r, Err(ErrorCode::MdEditUnsupported));
    assert_eq!(revision(&e.summary(&id)), before);
    assert_eq!(e.texts(&id), vec!["짧은 메모 한 줄.".to_string()]);
}

#[test]
fn locked_table_row_refused() {
    let e = env();
    let orig = sample("04-table-notice.md");
    let path = e.put("표.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let row = map.blocks().iter().position(|b| b.kind == FragKind::Table).unwrap() as u32;
    let before = revision(&e.summary(&id));
    for cmds in [
        vec![EditCmd::InsertText { at: pos(row, 0), text: "가".into() }],
        // 앞 문단(고칠 수 있음)에서 표 행까지 걸친 지우기.
        vec![EditCmd::DeleteRange { from: pos(row - 1, 0), to: pos(row, 1) }],
        // 표 행 다음 문단을 표 행에 합치기.
        vec![EditCmd::JoinWithPrevious { at: pos(row + 1, 0) }],
    ] {
        assert_eq!(e.edit(&id, cmds.clone()), Err(ErrorCode::PartLocked), "{cmds:?}");
    }
    assert_eq!(revision(&e.summary(&id)), before);
    // 조합 글도 잠긴 조각에는 넣지 않는다.
    assert_eq!(e.m.compose(&id, pos(row, 0), "ㄱ".into()).map(|_| ()), Err(ErrorCode::PartLocked));
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig);
}

/// 읽지 못하는 칸(그림이 든 칸)의 글도 찾되 잠긴 곳이라고 답한다. 그것을 뺀 나머지는 한 번에 바뀐다.
#[test]
fn text_in_locked_rows_is_found_locked() {
    let e = env();
    let table = "| <b>시험</b> | 둘 |\n|---|---|\n| 하나 | 시험 ![](가.png) |\n";
    let path = e.put("표.md", format!("# 시험 제목\n\n시험 글이다.\n\n{table}").as_bytes());
    let id = e.open(&path);
    let found = e.m.find(&id, "시험".into()).unwrap().matches;
    assert_eq!(found.iter().map(|m| m.locked).collect::<Vec<_>>(), [false, false, true, true]);
    let one = |m: &FindMatch| EditCmd::ReplaceRange { start: m.start.clone(), end: m.end.clone(), text: "실습".into(), expect: m.text.clone() };
    assert_eq!(e.edit(&id, found.iter().rev().filter(|m| !m.locked).map(one).collect()), Ok(()));
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("# 실습 제목\n\n실습 글이다.\n\n{table}"));
}

#[test]
fn verify_failure_keeps_file() {
    // 검증 함수: 안 고친 조각이 바뀐 출력, 글이 다른 출력, 줄 끝이 다른 출력을 모두 거절한다.
    let orig = sample("01-reply-draft.md");
    let map = SourceMap::parse(&orig).unwrap();
    let none = MdEdits::default();
    let tampered = String::from_utf8(orig.clone()).unwrap().replace("끝.", "끝!");
    assert!(markdown::verify(&map, tampered.as_bytes(), &none).is_err());
    assert!(markdown::verify(&map, &crlf(&orig), &none).is_err());
    let (_, f) = block(&map, "끝.");
    let frag = map.spans.iter().position(|s| matches!(s, Span::Frag(x) if x.range == f.range)).unwrap();
    let edits = MdEdits { edited: vec![(frag, "끝입니다.".into())], ..Default::default() };
    let out = markdown::write(&map, &edits).unwrap();
    markdown::verify(&map, &out, &edits).unwrap();
    let wrong = MdEdits { edited: vec![(frag, "다른 글".into())], ..Default::default() };
    assert!(markdown::verify(&map, &out, &wrong).is_err());
    // 이스케이프가 모자라 조각이 바뀌면 걸린다(손으로 막지 않은 출력).
    let raw = String::from_utf8(orig.clone()).unwrap().replace("끝.", "# 끝.");
    assert!(markdown::verify(&map, raw.as_bytes(), &MdEdits { edited: vec![(frag, "# 끝.".into())], ..Default::default() }).is_err());

    // 세션: 검증이 어긋나면 파일은 그대로, 저장 상태는 문제(검증 실패).
    let e = env();
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    e.m.force_verify_failure_for_test(&id).unwrap();
    let (para, _) = block(&map, "끝.");
    e.edit(&id, vec![EditCmd::InsertText { at: pos(para, 0), text: "이상 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Problem { reason: SaveReason::VerifyFailed });
    assert_eq!(std::fs::read(&path).unwrap(), orig);
    // 거두면 다음 편집 뒤 저장된다.
    e.m.clear_verify_failure_for_test(&id).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(para, 0), text: "-".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert!(String::from_utf8(std::fs::read(&path).unwrap()).unwrap().contains("\\-이상 끝."));
}

#[test]
fn split_para_adds_fragment_and_reparses() {
    let e = env();
    let orig = sample("01-reply-draft.md");
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let (p, _) = block(&map, "붙임 자료는 두 가지입니다.");
    let (li, _) = block(&map, "행사 일정표 1부");
    let (h, _) = block(&map, "협조 요청에 대한 회신(초안)");
    // 뒤 문단부터 고쳐 앞 번호가 밀리지 않게 한다.
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(li, char_len("행사 일정표 1부")) }]).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(li + 1, 0), text: "회의 자료 2부".into() }]).unwrap();
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(p, char_len("붙임 자료는")) }]).unwrap();
    // 제목 앞에서 Enter: 빈 문단은 마크다운에 없으므로 제목 조각은 그대로다.
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(h, 0) }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
    assert!(saved.starts_with("# 협조 요청에 대한 회신(초안)\n"), "{saved}");
    assert!(saved.contains("붙임 자료는\n\n 두 가지입니다.") || saved.contains("붙임 자료는\n\n&#32;두 가지입니다."), "{saved}");
    assert!(saved.contains("- 행사 일정표 1부\n- 회의 자료 2부\n- 참석자 명단 1부"), "{saved}");
    let again = SourceMap::parse(saved.as_bytes()).unwrap();
    let texts: Vec<String> = again.blocks().into_iter().map(|b| b.text).collect();
    let screen: Vec<String> = e.texts(&id).into_iter().filter(|t| !t.is_empty()).collect();
    assert_eq!(texts, screen);
    let (_, nf) = block(&again, "회의 자료 2부");
    assert!(matches!(nf.kind, FragKind::ListItemPara { .. }), "새 목록 항목: {nf:?}");
}

#[test]
fn join_and_multi_para_delete_accepted() {
    let e = env();
    let orig = sample("01-reply-draft.md");
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let (a, _) = block(&map, "귀 기관의 협조 요청 문서와 관련입니다.");
    let (c, _) = block(&map, "문의는 담당자 김가상에게 하시기 바랍니다.");
    let (last, _) = block(&map, "끝.");
    // 마지막 문단 글을 모두 지운다 → 조각과 그 줄을 지운다.
    e.edit(&id, vec![EditCmd::DeleteRange { from: pos(last, 0), to: pos(last, 2) }]).unwrap();
    // 둘째 번호 항목을 첫째에 합치고(문단 합치기), 셋째의 앞부분부터 지운다(여러 문단 지우기는 없음: 둘째가 사라졌다).
    e.edit(&id, vec![EditCmd::JoinWithPrevious { at: pos(a + 1, 0) }]).unwrap();
    e.edit(&id, vec![EditCmd::DeleteRange { from: pos(a, 5), to: pos(c - 1, 3) }]).unwrap();
    let screen: Vec<String> = e.texts(&id).into_iter().filter(|t| !t.is_empty()).collect();
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    let again = SourceMap::parse(&saved).unwrap();
    let texts: Vec<String> = again.blocks().into_iter().map(|b| b.text).collect();
    assert_eq!(texts, screen, "{}", String::from_utf8_lossy(&saved));
    let s = String::from_utf8(saved).unwrap();
    assert!(s.ends_with("- 참석자 명단 1부\n"), "끝 줄바꿈 유무를 지킨다: {s:?}");
    assert!(s.starts_with("# 협조 요청에 대한 회신(초안)\n\n수신: 가상시 보기구청 총무과장\n\n1. 귀 기관"), "{s}");
}

#[test]
fn undo_then_save_restores_original_bytes() {
    let e = env();
    let orig = sample("02-minutes.md");
    let path = e.put("회의.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let editable = map
        .blocks()
        .into_iter()
        .position(|b| matches!(&map.spans[b.frag], Span::Frag(f) if f.editable))
        .unwrap() as u32;
    e.edit(&id, vec![EditCmd::InsertText { at: pos(editable, 0), text: "고침 ".into() }]).unwrap();
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(editable, 2) }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_ne!(std::fs::read(&path).unwrap(), orig);
    while e.m.undo(&id).unwrap().is_some() {}
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig);
    // 다시 하기 뒤 저장하면 고친 모습으로 돌아간다.
    e.m.redo(&id).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_ne!(std::fs::read(&path).unwrap(), orig);
}

#[test]
fn refused_edit_leaves_engine_untouched() {
    let e = env();
    let orig = sample("04-table-notice.md");
    let path = e.put("표.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let row = map.blocks().iter().position(|b| b.kind == FragKind::Table).unwrap() as u32;
    let (p, _) = block(&map, "아래 표를 보고 신청하시기 바랍니다.");
    let texts = e.texts(&id);
    let before = revision(&e.summary(&id));
    // 앞 명령은 받을 수 있고 뒤 명령이 잠긴 조각을 건드린다: 앞 명령도 하지 않는다.
    let r = e.edit(
        &id,
        vec![
            EditCmd::InsertText { at: pos(p, 0), text: "먼저 ".into() },
            EditCmd::SplitParagraph { at: pos(p, 2) },
            // 나누기로 표 행이 한 칸 밀렸다.
            EditCmd::InsertText { at: pos(row + 1, 0), text: "가".into() },
        ],
    );
    assert_eq!(r, Err(ErrorCode::PartLocked));
    assert_eq!(e.texts(&id), texts);
    assert_eq!(revision(&e.summary(&id)), before);
    assert_eq!(e.m.undo(&id).unwrap(), None, "되돌릴 것이 없어야 한다");
    // 같은 묶음에서 밀린 번호를 따라간다: 나누기로 생긴 새 문단(p + 1)에는 넣을 수 있다.
    e.edit(
        &id,
        vec![EditCmd::SplitParagraph { at: pos(p, 2) }, EditCmd::InsertText { at: pos(p + 1, 0), text: "가".into() }],
    )
    .unwrap();
}

#[test]
fn bom_and_no_final_newline_kept() {
    let e = env();
    let orig = bom(&no_final_newline(&sample("01-reply-draft.md")));
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let (last, _) = block(&map, "끝.");
    let (first, _) = block(&map, "협조 요청에 대한 회신(초안)");
    e.edit(
        &id,
        vec![
            EditCmd::InsertText { at: pos(last, 2), text: " 고맙습니다".into() },
            EditCmd::SplitParagraph { at: pos(last, char_len("끝. 고맙습니다")) },
            EditCmd::InsertText { at: pos(last + 1, 0), text: "덧붙임".into() },
            EditCmd::InsertText { at: pos(first, 0), text: "다시 ".into() },
        ],
    )
    .unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    assert!(saved.starts_with(&[0xEF, 0xBB, 0xBF]), "BOM");
    assert!(saved.starts_with("\u{feff}# 다시 협조".as_bytes()));
    assert!(saved.ends_with("끝. 고맙습니다\n\n덧붙임".as_bytes()), "{:?}", String::from_utf8_lossy(&saved));
    let again = SourceMap::parse(&saved).unwrap();
    assert!(again.bom && !again.final_newline);
}

/// 저장할 때마다 지난 모습이 쌓이고, 보고 견주고 돌아갈 수 있다. 모두 md 바이트 그대로다.
#[test]
fn md_keeps_its_past() {
    let e = env();
    let orig = "# 제목\n\n첫 문단\n\n| 가 | 나 |\n|---|---|\n| 1 | 2 |\n".as_bytes().to_vec();
    let path = e.put("짧은.md", &orig);
    let id = e.open(&path);
    e.edit(&id, vec![EditCmd::InsertText { at: pos(1, 0), text: "새 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let first = std::fs::read(&path).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(1, 0), text: "또 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    match e.summary(&id).status {
        DocStatus::Ready { original_kept, history_count, history_failed, .. } => {
            assert_eq!((original_kept, history_count, history_failed), (true, 3, false));
        }
        other => panic!("{other:?}"),
    }
    // 보관한 원본은 받은 md 바이트다.
    let sha: [u8; 32] = Sha256::digest(&orig).into();
    let kept = e.data.path().join("history").join(archive_id(&sha)).join("original");
    assert_eq!(std::fs::read(&kept).unwrap(), orig);
    let list = e.m.history_list(&id).unwrap().entries;
    assert_eq!(list.iter().map(|v| (v.version, v.readable, v.current)).collect::<Vec<_>>(), [(2, true, true), (1, true, false), (0, true, false)]);
    // 지난 모습은 마크다운으로 읽어 그린다(기호가 글로 보이지 않는다).
    let page = e.m.history_page_svg(&id, 1, 0).unwrap();
    assert_eq!(page.page_count, 1);
    assert!(!page.svg.contains(">#<") && !page.svg.contains(">|<"));
    let diff = e.m.history_diff(&id, 0).unwrap();
    assert_eq!((diff.added, diff.changed, diff.removed), (0, 1, 0));
    // 앞 모습으로 돌아가면 그때의 바이트이고, 받은 원본으로도 돌아간다.
    let r = e.m.history_restore(&id, 1).unwrap();
    assert_eq!(r.before, 2);
    e.m.wait_settled(&id, LONG).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), first);
    e.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "큰 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    e.m.revert_original(&id).unwrap();
    e.m.wait_settled(&id, LONG).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), orig);
    // 닫았다 다시 열어도 이어진다.
    e.m.close(&id).unwrap();
    let id = e.open(&path);
    assert_eq!(e.m.history_list(&id).unwrap().entries.len(), 6);
}

#[test]
fn saved_file_is_never_hwpx() {
    let e = env();
    let orig = sample("05-tech-memo.md");
    let path = e.put("메모.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let p = map
        .blocks()
        .into_iter()
        .position(|b| matches!(&map.spans[b.frag], Span::Frag(f) if f.editable))
        .unwrap() as u32;
    e.edit(&id, vec![EditCmd::InsertText { at: pos(p, 0), text: "가".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    assert!(!saved.starts_with(b"PK"), "zip(hwpx)이면 안 된다");
    assert!(std::str::from_utf8(&saved).is_ok(), "UTF-8 글이어야 한다");
    assert_eq!(saved.len(), orig.len() + "가".len());
    // 다른 곳에 저장도 마크다운으로, 확장자는 md.
    let other = e.dir.path().join("사본");
    let s = e.m.save_as(&id, &other).unwrap();
    assert_eq!(s.name, "사본.md");
    let copied = std::fs::read(e.dir.path().join("사본.md")).unwrap();
    assert_eq!(copied, saved);
    // 읽기만 하는 명령: 쪽 그리기, 찾기, PDF 내보내기.
    assert!(e.m.render_svg(&id, 0).unwrap().contains("<svg"));
    assert!(e.m.find(&id, "가".into()).unwrap().total >= 1);
    let pdf = e.m.export_pdf_to(&id, &e.dir.path().join("메모.pdf"), None).unwrap();
    assert!(pdf.pages >= 1);
}

#[test]
fn markdown_save_as_refuses_other_extension() {
    let e = env();
    let orig = sample("20-short.md");
    let path = e.put("메모.md", &orig);
    let id = e.open(&path);
    // 다른 형식 이름을 골라도 그 파일은 건드리지 않고 `.md`를 붙인다(hwp·hwpx·odt와 같은 방식). 이미 있는 파일은 바이트 그대로.
    let hwpx = bitgeul_core::testkit::hwpx_fixture(1);
    for name in ["보고서.hwpx", "보고서.hwp", "보고서.odt", "보고서.txt"] {
        let other = e.put(name, &hwpx);
        let s = e.m.save_as(&id, &other).unwrap();
        assert_eq!(s.name, format!("{name}.md"));
        assert_eq!(std::fs::read(&other).unwrap(), hwpx, "{name}은 그대로여야 한다");
        assert_eq!(std::fs::read(e.dir.path().join(format!("{name}.md"))).unwrap(), orig);
    }
    // 이미 마크다운 확장자(`md`·`markdown`, 대소문자 무시)면 고른 이름 그대로.
    // 줄기를 다르게 둔다: 맥의 파일 시스템은 대소문자만 다른 이름을 같은 파일로 본다.
    for name in ["사본.md", "사본.markdown", "큰글자.MARKDOWN"] {
        let s = e.m.save_as(&id, &e.dir.path().join(name)).unwrap();
        assert_eq!(s.name, name);
        assert_eq!(std::fs::read(e.dir.path().join(name)).unwrap(), orig, "{name}");
    }
}

#[test]
fn second_save_uses_new_map() {
    let e = env();
    let orig = sample("01-reply-draft.md");
    let path = e.put("회신.md", &orig);
    let id = e.open(&path);
    let map = SourceMap::parse(&orig).unwrap();
    let (a, _) = block(&map, "수신: 가상시 보기구청 총무과장");
    let (b, _) = block(&map, "끝.");
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(a, 3) }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let first = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
    assert!(first.contains("수신:\n\n&#32;가상시"), "{first}");
    e.edit(&id, vec![EditCmd::InsertText { at: pos(b + 1, 2), text: " 이상".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let second = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
    // 둘째 저장은 첫 저장 바이트에서 '끝.' 줄만 바뀐다.
    let r = changed_range(first.as_bytes(), second.as_bytes());
    assert_eq!(&first[r.clone()], "", "{r:?}");
    assert!(second.ends_with("끝. 이상\n"), "{second}");
    let want = String::from_utf8(orig).unwrap().replace("수신: 가상", "수신:\n\n&#32;가상").replace("끝.\n", "끝. 이상\n");
    assert_eq!(second, want);
    // 고친 것 없이 다시 강제 저장해도 그대로다.
    e.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "가".into() }]).unwrap();
    e.m.undo(&id).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(String::from_utf8(std::fs::read(&path).unwrap()).unwrap(), want);
}

#[test]
fn external_change_detected_for_md() {
    let e = env();
    let orig = sample("20-short.md");
    let path = e.put("짧은.md", &orig);
    let id = e.open(&path);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&path, "바깥에서 고친 글.\n").unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "안에서 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk });
    assert_eq!(std::fs::read(&path).unwrap(), "바깥에서 고친 글.\n".as_bytes());
}

#[test]
fn non_utf8_md_fails_to_open() {
    let e = env();
    let path = e.put("깨짐.md", &[0x23, 0x20, 0xFF, 0xFE, 0x0A]);
    let s = e.m.open_path(&path);
    let s = e.m.wait_settled(&s.doc_id, LONG).unwrap();
    match s.status {
        DocStatus::Failed { error } => assert_eq!(error.code, ErrorCode::NotUtf8),
        other => panic!("{other:?}"),
    }
}

/// 원문 보기: 고치기 전에는 받은 글 그대로고, 고친 뒤에는 저장본과 글자까지 같다. 줄마다 제 문단이 달리고, 고친 문단의 줄만 `changed`다.
#[test]
fn source_is_what_a_save_would_write() {
    let e = env();
    for (name, bytes) in samples() {
        for (tag, bytes) in [("", bytes.clone()), ("crlf-", crlf(&bytes)), ("bom-", bom(&bytes)), ("tail-", no_final_newline(&bytes))] {
            let path = e.put(&format!("{tag}{name}"), &bytes);
            let id = e.open(&path);
            let s = e.m.source(&id).unwrap();
            assert_eq!(s.more, 0);
            assert!(s.lines.iter().all(|l| !l.changed), "{tag}{name}: 고치지 않았는데 달라진 줄");
            let text = String::from_utf8(bytes.clone()).unwrap();
            let want: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
            assert_eq!(s.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), want, "{tag}{name}");
            let paras: Vec<u32> = s.lines.iter().filter_map(|l| l.para).collect();
            assert!(paras.windows(2).all(|w| w[0] <= w[1]), "{tag}{name}: 문단 차례 {paras:?}");
            e.m.close(&id).unwrap();
        }
    }
    let path = e.put("본문.md", "# 제목\n\n첫 문단\n이어진 줄\n\n- 하나\n- 둘\n\n끝 문단\n".as_bytes());
    let id = e.open(&path);
    e.edit(&id, vec![EditCmd::InsertText { at: pos(3, 1), text: "째".into() }, EditCmd::SplitParagraph { at: pos(4, 2) }]).unwrap();
    let s = e.m.source(&id).unwrap();
    assert!(matches!(e.save(&id), SaveState::Saved));
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(s.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), saved.lines().collect::<Vec<_>>());
    let seen: Vec<(&str, Option<u32>, bool)> = s.lines.iter().filter(|l| !l.text.is_empty()).map(|l| (l.text.as_str(), l.para, l.changed)).collect();
    assert_eq!(
        seen,
        [
            ("# 제목", Some(0), false),
            ("첫 문단", Some(1), false),
            ("이어진 줄", Some(1), false),
            ("- 하나", Some(2), false),
            ("- 둘째", Some(3), true),
            ("끝&#32;", Some(4), true),
            ("문단", Some(5), true)
        ]
    );
    // 기준은 연 때의 파일이다: 저장해도 고친 자리가 남고, 다시 열면 없다.
    assert_eq!(e.m.source(&id).unwrap(), s);
    e.m.close(&id).unwrap();
    let id = e.open(&path);
    assert!(e.m.source(&id).unwrap().lines.iter().all(|l| !l.changed));
}

/// 할 일 목록: 상자는 글 앞의 `☐`와 `☑`로 보이고, 바꾸면 `[ ]`와 `[x]`만 바뀐다. Enter는 새 할 일을 잇고 빈 할 일에서는 목록을 끝낸다.
#[test]
fn task_lists_are_edited_in_place() {
    let e = env();
    let src = "# 준비\n\n- [ ] 책 **사기**\n- [X] 방 치우기\n1. [x] 셋째\n\n끝\n";
    let path = e.put("할일.md", src.as_bytes());
    let id = e.open(&path);
    let swap = |p: u32, was: &str, to: &str| EditCmd::ReplaceRange { start: pos(p, 0), end: pos(p, 1), text: to.into(), expect: was.into() };
    e.edit(&id, vec![swap(1, "☐", "☑")]).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(2, 7), text: "!".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let read = || std::fs::read_to_string(&path).unwrap();
    assert_eq!(read(), src.replace("[ ] 책", "[x] 책").replace("치우기", "치우기!"));
    // 첫 글 끝에서 Enter.
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(1, 6) }]).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(2, 2), text: "새 일".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert!(read().contains("- [x] 책 **사기**\n- [ ] 새 일\n- [X] 방"), "{}", read());
    // 상자만 있는 항목에서 Enter는 상자를 지우고 본문이 된다.
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(2, 5) }]).unwrap();
    e.edit(&id, vec![EditCmd::SplitParagraph { at: pos(3, 2) }]).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(3, 0), text: "사이".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert!(read().contains("- [ ] 새 일\n\n사이\n\n- [X] 방"), "{}", read());
    for _ in 0..6 {
        e.m.undo(&id).unwrap();
    }
    assert_eq!(e.save(&id), SaveState::Saved);
    let back = read();
    assert!(back == src || e.m.undo(&id).unwrap().is_some(), "{back}");
}

/// `src`에 `cmds`를 하나씩 넣고 저장한다: 디스크, 원문 보기의 줄(고친 줄이면 앞에 `*`), 새로 연 문단을 준다. 되돌리면 처음 바이트다.
fn typed(e: &Env, src: &str, cmds: Vec<EditCmd>) -> (String, Vec<String>, Vec<String>) {
    let path = e.put("줄끝.md", src.as_bytes());
    let id = e.open(&path);
    for c in cmds {
        e.edit(&id, vec![c]).unwrap();
    }
    let source = e.m.source(&id).unwrap_or_else(|x| panic!("{src:?}: 원문 보기 {x:?}"));
    let lines = source.lines.iter().map(|l| format!("{}{}", if l.changed { "*" } else { "" }, l.text)).collect();
    assert!(matches!(e.save(&id), SaveState::Saved), "{src:?}: {:?}", e.save(&id));
    let disk = std::fs::read_to_string(&path).unwrap();
    let again = e.open(&e.put("다시.md", disk.as_bytes()));
    let texts = e.texts(&again);
    assert_eq!(texts, e.texts(&id), "{src:?}: 화면과 저장본");
    e.m.close(&again).unwrap();
    while e.m.undo(&id).unwrap().is_some() {}
    e.save(&id);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), src, "되돌리면 처음 바이트");
    e.m.close(&id).unwrap();
    (disk, lines, texts)
}

fn ins(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.into() }
}

/// 빈칸만 든 줄로 된 파일에 친 글도 저장된다. 글 뒤에 남은 빈칸은 줄바꿈 표시가 되므로 떼고, 다른 줄은 그대로다.
#[test]
fn typing_into_a_blank_file_is_saved() {
    let e = env();
    for (src, want) in [
        ("", "안녕"),
        ("\n", "안녕\n"),
        ("  \n", "안녕\n"),
        ("\t\n", "안녕\n"),
        ("\u{feff}  \n", "\u{feff}안녕\n"),
        ("  \n\n", "안녕\n\n"),
        ("  \n  \n", "안녕\n  \n"),
        ("  \r\n\r\n", "안녕\r\n\r\n"),
        ("  \r", "안녕\r"),
    ] {
        assert_eq!(typed(&e, src, vec![ins(0, 0, "안녕")]).0, want, "{src:?}");
        let more = typed(&e, src, vec![ins(0, 0, "안녕"), EditCmd::SplitParagraph { at: pos(0, 2) }, ins(1, 0, "하세요")]);
        assert_eq!(more.2, ["안녕", "하세요"], "{src:?}: {more:?}");
    }
}

/// 글이 없는 목록 기호나 인용 기호만 든 파일에 친 글도 저장된다. 기호 줄은 그대로이고, 글과의 사이에 빈 줄이 있다(없으면 `-`가 밑줄 제목으로 읽힌다).
#[test]
fn typing_into_a_file_of_bare_marks_is_saved() {
    let e = env();
    for (src, want) in [
        ("- \n", "안녕\n\n- \n"),
        ("-", "안녕\n\n-"),
        ("* \n", "안녕\n\n* \n"),
        ("1. \n", "안녕\n\n1. \n"),
        ("> \n", "안녕\n\n> \n"),
        ("- \r", "안녕\r\r- \r"),
        ("-\r\n   \r\n", "안녕\r\n\r\n-\r\n   \r\n"),
        ("\u{feff}- \n", "\u{feff}안녕\n\n- \n"),
        ("- \n- \n", "안녕\n\n- \n- \n"),
        ("\n- \n", "안녕\n\n- \n"),
        ("  \n-", "안녕\n\n-"),
        ("\n\n- \n", "안녕\n\n- \n"),
    ] {
        assert_eq!(typed(&e, src, vec![ins(0, 0, "안녕")]).0, want, "{src:?}");
        let more = typed(&e, src, vec![ins(0, 0, "안녕"), EditCmd::SplitParagraph { at: pos(0, 2) }, ins(1, 0, "하세요")]);
        assert_eq!(more.2, ["안녕", "하세요"], "{src:?}: {more:?}");
    }
    let enter = |p: u32, o: u32| vec![EditCmd::SplitParagraph { at: pos(p, o) }, ins(p + 1, 0, "새 문단")];
    for (src, want) in [
        ("# 제\n- \n", "# 제\n\n새 문단\n\n- \n"),
        ("가\n\n> \n", "가\n\n새 문단\n\n> \n"),
        ("# 제\n- \n\n나\n", "# 제\n\n새 문단\n\n- \n\n나\n"),
        ("# 제\n[a]: b\n\n나 [a]\n", "# 제\n\n새 문단\n\n[a]: b\n\n나 [a]\n"),
    ] {
        assert_eq!(typed(&e, src, enter(0, 1)).0, want, "{src:?}");
    }
}

/// 새 줄은 그 파일에 있는 줄 끝으로 쓴다. 줄 끝이 CR뿐인 파일도 저장되고, 원문 보기가 줄마다 나뉜다.
#[test]
fn new_lines_use_the_line_ends_of_the_file() {
    let e = env();
    let enter = |p: u32, o: u32| vec![EditCmd::SplitParagraph { at: pos(p, o) }, ins(p + 1, 0, "새 문단")];
    for (src, cmds, want) in [
        ("가\r\r나", enter(1, 1), "가\r\r나\r\r새 문단"),
        ("가\r\r나\r", enter(1, 1), "가\r\r나\r\r새 문단\r"),
        ("가\r\r나", enter(0, 1), "가\r\r새 문단\r\r나"),
        ("- a\r- b", enter(1, 1), "- a\r- b\r- 새 문단"),
        ("# 제\r\r본문", enter(1, 2), "# 제\r\r본문\r\r새 문단"),
        ("가\r\r나", vec![ins(1, 1, "\n"), ins(1, 2, "다음")], "가\r\r나\\\r다음"),
        ("가\n\n나", enter(1, 1), "가\n\n나\n\n새 문단"),
        ("가\r\n\r\n나", enter(1, 1), "가\r\n\r\n나\r\n\r\n새 문단"),
        // 줄바꿈이 두 번 바뀐 파일.
        ("가\r\r\n\r\r\n나", enter(1, 1), "가\r\r\n\r\r\n나\r\n\r\n새 문단"),
    ] {
        let (disk, lines, _) = typed(&e, src, cmds);
        assert_eq!(disk, want, "{src:?}");
        let split: Vec<&str> = want.strip_suffix('\r').unwrap_or(want).split('\n').flat_map(|l| l.strip_suffix('\r').unwrap_or(l).split('\r')).collect();
        let plain: Vec<&str> = lines.iter().map(|l| l.trim_start_matches('*')).collect();
        assert_eq!(plain, split, "{src:?}");
        // 고친 표시는 새로 쓴 줄에만 붙는다.
        let marked: Vec<&str> = lines.iter().filter_map(|l| l.strip_prefix('*')).collect();
        assert!(marked.iter().all(|l| !l.starts_with('가') && !l.starts_with('#')) && !marked.is_empty(), "{src:?}: {lines:?}");
    }
}
