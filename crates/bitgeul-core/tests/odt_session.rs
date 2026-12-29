//! 첫 바퀴 F3·O2: ODT 세션 연결과 저장. 받는 편집은 글 고치기와 문단 나누기·합치기이고, 원본 서식대로 적을 수 없는 고침은
//! 고치는 순간(엔진을 바꾸기 전에) 거절한다. 저장은 `odt::save`(쓰기 + 검증)를 지난 바이트만 단계 쓰기로 쓴다.
//! `cargo test -p bitgeul-core --all-features --test odt_session`
//!
//! 시계는 `ManualClock`이라 자동 저장은 돌지 않는다. 저장은 `save_now`(강제)로만 한다.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::archive::archive_id;
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::ParaKind;
use bitgeul_core::odt::{self, OdtMap, Span, ODT_MIME};
use bitgeul_core::protocol::{
    CharProps, DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, ParaProps, SaveReason, SaveState, TextPos,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{make_odt_parts, make_odt_with_content, odt_content_xml, odt_sample, ODT_SAMPLE_TEXTS};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

/// `odt_sample`의 블록 번호.
const HEAD: u32 = 0;
const FIRST: u32 = 1;
const MIXED: u32 = 2;
const TABLE: u32 = 3;
const LAST: u32 = 4;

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
        assert_eq!(s.format, Some(DocFormat::Odt));
        s.doc_id
    }

    fn edit(&self, id: &str, cmds: Vec<EditCmd>) -> Result<(), ErrorCode> {
        self.m.edit(id, cmds).map(|_| ())
    }

    /// 고치고 그 뒤의 커서를 준다.
    fn caret(&self, id: &str, cmds: Vec<EditCmd>) -> (u32, u32) {
        let at = self.m.edit(id, cmds.clone()).unwrap_or_else(|e| panic!("{e:?}: {cmds:?}")).caret.pos;
        (at.para, at.offset)
    }

    /// 새 파일로 열어 (문서, 파일)을 준다.
    fn open_body(&self, name: &str, body: &str) -> (String, PathBuf) {
        let path = self.put(name, &make_odt_with_content(&odt_content_xml(body)));
        (self.open(&path), path)
    }

    /// 저장하고 본문(`office:text` 안) 바이트를 준다. 저장본의 글과 제목이 화면과 같은지 함께 본다.
    fn saved_body(&self, id: &str, path: &Path) -> String {
        assert_eq!(self.save(id), SaveState::Saved);
        let map = OdtMap::parse(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(block_texts(&map), self.texts(id), "저장본의 글");
        let kinds: Vec<ParaKind> = map.blocks().into_iter().map(|(_, b)| b.kind()).collect();
        assert_eq!(kinds, self.kinds(id), "저장본의 종류");
        let xml = String::from_utf8(map.content_xml().to_vec()).unwrap();
        xml.split("<office:text>").nth(1).unwrap().split("</office:text>").next().unwrap().to_owned()
    }

    /// 지금 최상위 문단 종류(화면 모양).
    fn kinds(&self, id: &str) -> Vec<ParaKind> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.m
            .engine_for_test(id, move |e| {
                let n = e.para_texts().len() as u32;
                *o.lock().unwrap() = (0..n).map(|p| e.para_kind(p).unwrap()).collect();
            })
            .unwrap();
        let v = out.lock().unwrap().clone();
        v
    }

    fn save(&self, id: &str) -> SaveState {
        self.m.save_now(id).unwrap()
    }

    /// 지금 최상위 문단 글. 표가 든 문단의 제 글은 비어 있다(칸은 `odt_table_session`이 본다).
    fn texts(&self, id: &str) -> Vec<String> {
        let out = Arc::new(Mutex::new(Vec::new()));
        let o = out.clone();
        self.m
            .engine_for_test(id, move |e| {
                *o.lock().unwrap() = e.para_grids().into_iter().map(|r| r.0).collect();
            })
            .unwrap();
        let v = out.lock().unwrap().clone();
        v
    }

    fn revision(&self, id: &str) -> u64 {
        revision(&self.m.status(id).unwrap())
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

fn insert(para: u32, offset: u32, text: &str) -> EditCmd {
    EditCmd::InsertText { at: pos(para, offset), text: text.into() }
}

fn enter(para: u32, offset: u32) -> EditCmd {
    EditCmd::SplitParagraph { at: pos(para, offset) }
}

/// 문단 맨 앞 Backspace.
fn join(para: u32) -> EditCmd {
    EditCmd::JoinWithPrevious { at: pos(para, 0) }
}

fn delete(a: (u32, u32), b: (u32, u32)) -> EditCmd {
    EditCmd::DeleteRange { from: pos(a.0, a.1), to: pos(b.0, b.1) }
}

/// 여러 줄 붙여넣기(화면이 보내는 꼴, `ui/src/lib/edit/textCmds.ts`).
fn paste(para: u32, offset: u32, lines: &[&str]) -> Vec<EditCmd> {
    let mut out = vec![insert(para, offset, lines[0])];
    let mut end = offset + char_len(lines[0]);
    for (p, line) in (para..).zip(&lines[1..]) {
        out.push(enter(p, end));
        out.push(insert(p + 1, 0, line));
        end = char_len(line);
    }
    out
}

fn char_len(s: &str) -> u32 {
    s.chars().count() as u32
}

fn sample_texts() -> Vec<String> {
    ODT_SAMPLE_TEXTS.iter().enumerate().map(|(i, s)| if i == TABLE as usize { "" } else { s }.to_string()).collect()
}

/// 지도의 블록 글(다시 연 파일의 화면 글). 표는 `Env::texts`처럼 비운다.
fn block_texts(map: &OdtMap) -> Vec<String> {
    let text = |f: usize| if map.table(f).is_some() { String::new() } else { map.frag(f).unwrap().plain_text.clone() };
    map.blocks().into_iter().map(|(f, _)| text(f)).collect()
}

/// 블록 번호 → `spans` 안 조각 자리.
fn frag_of(map: &OdtMap, block: u32) -> usize {
    map.blocks()[block as usize].0
}

/// zip 항목마다 (이름, 압축 방식, 압축된 바이트).
fn raw_entries(bytes: &[u8]) -> Vec<(Vec<u8>, String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index_raw(i).unwrap();
            let name = f.name_raw().to_vec();
            let method = format!("{:?}", f.compression());
            let mut raw = Vec::new();
            f.read_to_end(&mut raw).unwrap();
            (name, method, raw)
        })
        .collect()
}

/// `content.xml` 밖의 항목은 이름·차례·압축 방식·압축된 바이트가 같고, `mimetype`이 첫 항목·무압축이다.
fn assert_other_entries_same(orig: &[u8], saved: &[u8]) {
    let (a, b) = (raw_entries(orig), raw_entries(saved));
    assert_eq!(a.len(), b.len(), "항목 수");
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.0, y.0, "차례");
        if x.0 == b"content.xml" {
            assert_eq!(x.1, y.1, "content.xml 압축 방식");
            continue;
        }
        assert_eq!(x, y, "다른 항목은 압축된 바이트 그대로: {:?}", String::from_utf8_lossy(&x.0));
    }
    assert_eq!(b[0].0, b"mimetype");
    assert_eq!(b[0].1, "Stored");
}

/// 고치지 않은 조각과 빈틈은 `content.xml` 안 바이트가 같다(`changed`는 고친 블록).
fn assert_untouched_frags_same(orig: &OdtMap, saved: &OdtMap, changed: &[u32]) {
    assert_eq!(orig.spans.len(), saved.spans.len(), "조각 수가 그대로여야 한다");
    let changed: Vec<usize> = changed.iter().map(|b| frag_of(orig, *b)).collect();
    for (i, (a, b)) in orig.spans.iter().zip(&saved.spans).enumerate() {
        if changed.contains(&i) {
            assert!(matches!(b, Span::Frag(_)), "고친 조각도 조각으로 남는다");
            continue;
        }
        assert_eq!(orig.slice(a), saved.slice(b), "안 고친 구간 {i}");
    }
}

// ---------- 시험 ----------

#[test]
fn odt_session_roundtrip() {
    let e = env();
    let orig = odt_sample();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    assert_eq!(e.texts(&id), sample_texts());
    // 한 문단 안에서 넣기·지우기·바꾸기.
    e.edit(&id, vec![EditCmd::InsertText { at: pos(FIRST, 0), text: "고친 ".into() }]).unwrap();
    e.edit(&id, vec![EditCmd::DeleteRange { from: pos(FIRST, char_len("고친 첫 문단")), to: pos(FIRST, char_len("고친 첫 문단입니다")) }])
        .unwrap();
    e.edit(
        &id,
        vec![EditCmd::ReplaceRange { start: pos(FIRST, 0), end: pos(FIRST, 2), text: "새로".into(), expect: "고친".into() }],
    )
    .unwrap();
    let want = "새로 첫 문단.";
    assert_eq!(e.texts(&id)[FIRST as usize], want);
    assert_eq!(e.save(&id), SaveState::Saved);

    let saved = std::fs::read(&path).unwrap();
    assert_ne!(saved, orig);
    assert_other_entries_same(&orig, &saved);
    let (om, sm) = (OdtMap::parse(&orig).unwrap(), OdtMap::parse(&saved).unwrap());
    assert_untouched_frags_same(&om, &sm, &[FIRST]);
    let mut texts = sample_texts();
    texts[FIRST as usize] = want.into();
    assert_eq!(block_texts(&sm), texts);
    // 고친 조각의 여는 태그(문단 스타일)는 그대로다.
    let (of, sf) = (om.frag(frag_of(&om, FIRST)).unwrap(), sm.frag(frag_of(&sm, FIRST)).unwrap());
    assert_eq!(&om.content_xml()[of.open_tag.clone()], &sm.content_xml()[sf.open_tag.clone()]);

    // 받은 원본(받은 .odt 바이트)을 보관하고 지난 모습을 남긴다.
    match e.m.status(&id).unwrap().status {
        DocStatus::Ready { original_kept, history_count, .. } => {
            assert_eq!((original_kept, history_count), (true, 2));
        }
        other => panic!("{other:?}"),
    }
    let sha: [u8; 32] = Sha256::digest(&orig).into();
    let kept = e.data.path().join("history").join(archive_id(&sha)).join("original");
    assert_eq!(std::fs::read(&kept).unwrap(), orig);
    assert_eq!(e.m.history_page_svg(&id, 0, 0).unwrap().page_count, 1);
    assert_eq!(e.m.history_diff(&id, 0).unwrap().changed, 1);
    // 받은 원본으로 되돌렸다가 고친 모습으로 돌아온다.
    e.m.revert_original(&id).unwrap();
    e.m.wait_settled(&id, LONG).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), orig);
    e.m.history_restore(&id, 1).unwrap();
    e.m.wait_settled(&id, LONG).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), saved);

    // 다시 열면 고친 글이다.
    e.m.close(&id).unwrap();
    let id = e.open(&path);
    assert_eq!(e.texts(&id), texts);
}

#[test]
fn open_save_untouched_is_byte_identical() {
    let e = env();
    let orig = odt_sample();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig, "강제 저장");
    // 고쳤다가 되돌려도 그대로.
    e.edit(&id, vec![EditCmd::InsertText { at: pos(LAST, 0), text: "가".into() }]).unwrap();
    e.m.undo(&id).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig, "되돌린 뒤 저장");
    // 다른 이름으로 저장은 .odt로, 바이트 그대로.
    let s = e.m.save_as(&id, &e.dir.path().join("사본")).unwrap();
    assert_eq!(s.name, "사본.odt");
    assert_eq!(std::fs::read(e.dir.path().join("사본.odt")).unwrap(), orig);
}

#[test]
fn locked_frag_refused() {
    let e = env();
    let orig = odt_sample();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    let before = e.revision(&id);
    for cmds in [
        vec![EditCmd::InsertText { at: pos(TABLE, 0), text: "가".into() }],
        vec![EditCmd::DeleteRange { from: pos(TABLE, 0), to: pos(TABLE, 1) }],
        // 받을 수 있는 앞 명령이 있어도 묶음 전체를 거절한다.
        vec![
            EditCmd::InsertText { at: pos(FIRST, 0), text: "가".into() },
            EditCmd::InsertText { at: pos(TABLE, 0), text: "나".into() },
        ],
        // 잠긴 조각이 낀 여러 문단 지우기.
        vec![EditCmd::DeleteRange { from: pos(MIXED, 0), to: pos(LAST, 1) }],
    ] {
        assert_eq!(e.edit(&id, cmds.clone()), Err(ErrorCode::PartLocked), "{cmds:?}");
    }
    assert_eq!(e.m.compose(&id, pos(TABLE, 0), "ㄱ".into()).map(|_| ()), Err(ErrorCode::PartLocked));
    assert_eq!(e.revision(&id), before);
    assert_eq!(e.texts(&id), sample_texts());
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig);
}

#[test]
fn mixed_span_cross_edit_refused_at_edit_time() {
    let e = env();
    let orig = odt_sample();
    let map = OdtMap::parse(&orig).unwrap();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    let before = e.revision(&id);
    // "앞 글 |굵은 글| 뒤 글": "글 굵"을 지우면 span 밖 글과 안 글이 한 번에 바뀐다 — 서식을 잃는다.
    let cross = vec![EditCmd::DeleteRange { from: pos(MIXED, 2), to: pos(MIXED, 5) }];
    assert_eq!(e.edit(&id, cross), Err(ErrorCode::OdtEditUnsupported));
    let cross = vec![EditCmd::ReplaceRange {
        start: pos(MIXED, 0),
        end: pos(MIXED, char_len(ODT_SAMPLE_TEXTS[MIXED as usize])),
        text: "모두 새 글".into(),
        expect: ODT_SAMPLE_TEXTS[MIXED as usize].into(),
    }];
    assert_eq!(e.edit(&id, cross), Err(ErrorCode::OdtEditUnsupported));
    // 한 묶음 안의 두 넣기가 서로 다른 노드에 걸쳐도 거절한다.
    let two = vec![
        EditCmd::InsertText { at: pos(MIXED, 0), text: "가".into() },
        EditCmd::InsertText { at: pos(MIXED, 1 + char_len("앞 글 굵은")), text: "나".into() },
    ];
    assert_eq!(e.edit(&id, two), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(e.revision(&id), before);
    assert_eq!(e.texts(&id), sample_texts());

    // span 안에서만 고치면 받는다.
    e.edit(&id, vec![EditCmd::InsertText { at: pos(MIXED, char_len("앞 글 굵은")), text: "(정말)".into() }]).unwrap();
    // 판정은 늘 받은 원본 글 대비다: 이미 span 안이 바뀐 조각에서 앞 글 노드까지 바꾸면 노드 둘에 걸친다 — 따로 와도 거절.
    let rev = e.revision(&id);
    assert_eq!(
        e.edit(&id, vec![EditCmd::InsertText { at: pos(MIXED, 0), text: "맨 ".into() }]),
        Err(ErrorCode::OdtEditUnsupported)
    );
    assert_eq!(e.m.compose(&id, pos(MIXED, 0), "ㄱ".into()).map(|_| ()), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(e.revision(&id), rev);
    assert!(!odt::can_edit(&map, frag_of(&map, MIXED), "맨 앞 글 굵은(정말) 글 뒤 글"));
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    let sm = OdtMap::parse(&saved).unwrap();
    assert_eq!(block_texts(&sm)[MIXED as usize], "앞 글 굵은(정말) 글 뒤 글");
    let xml = String::from_utf8(sm.content_xml().to_vec()).unwrap();
    assert!(xml.contains("<text:span text:style-name=\"T1\">굵은(정말) 글</text:span>"), "{xml}");
    assert_untouched_frags_same(&map, &sm, &[MIXED]);

    // 문단 글을 모두 지워도 조각은 남는다(빈 문단). 적을 수 있을 때만 받는다.
    let last = ODT_SAMPLE_TEXTS[LAST as usize];
    let r = e.edit(&id, vec![EditCmd::DeleteRange { from: pos(LAST, 0), to: pos(LAST, char_len(last)) }]);
    if odt::can_edit(&map, frag_of(&map, LAST), "") {
        r.unwrap();
        assert_eq!(e.save(&id), SaveState::Saved);
        let again = OdtMap::parse(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(again.spans.len(), map.spans.len());
        assert_eq!(again.frag(frag_of(&map, LAST)).unwrap().plain_text, "");
    } else {
        assert_eq!(r, Err(ErrorCode::OdtEditUnsupported));
    }
}

#[test]
fn format_cmd_refused() {
    let e = env();
    let path = e.put("예.odt", &odt_sample());
    let id = e.open(&path);
    let before = e.revision(&id);
    let bold = CharProps { bold: Some(true), ..Default::default() };
    let center = ParaProps { align: Some(bitgeul_core::protocol::Align::Center), ..Default::default() };
    for cmds in [
        vec![EditCmd::FormatChars { start: pos(FIRST, 0), end: pos(FIRST, 2), props: bold.clone() }],
        vec![EditCmd::FormatParas { start: pos(FIRST, 0), end: pos(FIRST, 0), props: center }],
        vec![EditCmd::TableCreate { at: pos(FIRST, 0), rows: 2, cols: 2 }],
        vec![
            EditCmd::InsertText { at: pos(FIRST, 0), text: "가".into() },
            EditCmd::FormatChars { start: pos(FIRST, 0), end: pos(FIRST, 1), props: bold },
        ],
    ] {
        assert_eq!(e.edit(&id, cmds.clone()), Err(ErrorCode::OdtEditUnsupported), "{cmds:?}");
    }
    assert_eq!(e.revision(&id), before);
    assert_eq!(e.texts(&id), sample_texts());
}

#[test]
fn encrypted_refused() {
    let manifest = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\">",
        "<manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>",
        "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\">",
        "<manifest:encryption-data manifest:checksum-type=\"SHA1/1K\" manifest:checksum=\"AAAA\">",
        "<manifest:algorithm manifest:algorithm-name=\"Blowfish CFB\" manifest:initialisation-vector=\"AAAA\"/>",
        "</manifest:encryption-data></manifest:file-entry></manifest:manifest>"
    );
    let e = env();
    let path = e.put("암호.odt", &make_odt_parts(ODT_MIME, manifest, "\u{1}not xml"));
    let s = e.m.open_path(&path);
    let s = e.m.wait_settled(&s.doc_id, LONG).unwrap();
    match s.status {
        DocStatus::Failed { error } => assert_eq!(error.code, ErrorCode::OdtEncrypted),
        other => panic!("{other:?}"),
    }
    // 이름이 .odt가 아니면 한컴 길로 연다(ODT로 판별하지 않는다).
    let path = e.put("예.hwpx", &odt_sample());
    let s = e.m.open_path(&path);
    let s = e.m.wait_settled(&s.doc_id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Failed { .. }), "{s:?}");
}

#[test]
fn verify_failure_keeps_file() {
    let e = env();
    let orig = odt_sample();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    e.m.force_verify_failure_for_test(&id).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(LAST, 0), text: "이제 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Problem { reason: SaveReason::VerifyFailed });
    assert_eq!(std::fs::read(&path).unwrap(), orig);
    // 거두면 다음 편집 뒤 저장된다.
    e.m.clear_verify_failure_for_test(&id).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(LAST, 0), text: "꼭 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let sm = OdtMap::parse(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(block_texts(&sm)[LAST as usize], "꼭 이제 마지막 문단입니다.");
    // 바깥에서 파일이 바뀌면 쓰지 않는다.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&path, b"outside").unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(LAST, 0), text: "또 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk });
    assert_eq!(std::fs::read(&path).unwrap(), b"outside");
}

#[test]
fn undo_keeps_mapping() {
    let e = env();
    let orig = odt_sample();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    e.edit(&id, vec![EditCmd::InsertText { at: pos(HEAD, 0), text: "새 ".into() }]).unwrap();
    e.edit(&id, vec![EditCmd::InsertText { at: pos(LAST, 0), text: "끝 ".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_ne!(std::fs::read(&path).unwrap(), orig);
    while e.m.undo(&id).unwrap().is_some() {}
    assert_eq!(e.texts(&id), sample_texts());
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig, "모두 되돌리면 받은 바이트");
    // 다시 하기 하나: 제목만 고친 모습.
    e.m.redo(&id).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let sm = OdtMap::parse(&std::fs::read(&path).unwrap()).unwrap();
    let mut want = sample_texts();
    want[HEAD as usize] = "새 빛글 ODT 예".into();
    assert_eq!(block_texts(&sm), want);
    // 되돌린 뒤에도 문단 번호와 조각이 맞다: 잠긴 조각은 여전히 잠기고, 마지막 문단 고침은 마지막 조각으로 간다.
    assert_eq!(e.edit(&id, vec![EditCmd::InsertText { at: pos(TABLE, 0), text: "가".into() }]), Err(ErrorCode::PartLocked));
    e.edit(&id, vec![EditCmd::InsertText { at: pos(LAST, char_len("마지막")), text: "의".into() }]).unwrap();
    assert_eq!(e.save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    let sm = OdtMap::parse(&saved).unwrap();
    want[LAST as usize] = "마지막의 문단입니다.".into();
    assert_eq!(block_texts(&sm), want);
    assert_other_entries_same(&orig, &saved);
    assert_untouched_frags_same(&OdtMap::parse(&orig).unwrap(), &sm, &[HEAD, LAST]);
}

// ---------- 문단 나누기·합치기(O2) ----------

const H1: &str = "<text:h text:style-name=\"Heading_20_1\" text:outline-level=\"1\">빛글 ODT 예</text:h>";
const P1: &str = "<text:p text:style-name=\"Standard\">첫 문단입니다.</text:p>";
const P_MIXED: &str =
    "<text:p text:style-name=\"Standard\">앞 글 <text:span text:style-name=\"T1\">굵은 글</text:span> 뒤 글</text:p>";
/// 글이 보이는 잠긴 조각.
const LOCK: &str = "<text:list><text:list-item><text:p>칸</text:p></text:list-item></text:list>";
const TBL: &str = "<table:table><table:table-row><table:table-cell><text:p>칸</text:p></table:table-cell></table:table-row></table:table>";

fn std_p(inner: &str) -> String {
    format!("<text:p text:style-name=\"Standard\">{inner}</text:p>")
}

fn t1(text: &str) -> String {
    format!("<text:span text:style-name=\"T1\">{text}</text:span>")
}

#[test]
fn split_and_join_keep_formatting() {
    let e = env();
    let body = format!("{P1}\n{P_MIXED}\n{P1}");
    let (id, path) = e.open_body("예.odt", &body);
    let orig = std::fs::read(&path).unwrap();
    // 굵은 글자 가운데에서 나눈다: 두 문단 모두 자기 글자의 span을 지닌다.
    assert_eq!(e.caret(&id, vec![enter(1, 5)]), (2, 0));
    assert_eq!(e.texts(&id), ["첫 문단입니다.", "앞 글 굵", "은 글 뒤 글", "첫 문단입니다."]);
    let split = format!("{P1}\n{}{}\n{P1}", std_p(&format!("앞 글 {}", t1("굵"))), std_p(&format!("{} 뒤 글", t1("은 글"))));
    assert_eq!(e.saved_body(&id, &path), split);
    // 나뉜 채로 양쪽을 고친다.
    e.edit(&id, vec![insert(2, 6, "(끝)")]).unwrap();
    e.edit(&id, vec![insert(1, 0, "맨 ")]).unwrap();
    assert_eq!(
        e.saved_body(&id, &path),
        format!("{P1}\n{}{}\n{P1}", std_p(&format!("맨 앞 글<text:s/>{}", t1("굵"))), std_p(&format!("{}<text:s/>뒤 (끝)글", t1("은 글"))))
    );
    assert!(e.m.undo(&id).unwrap().is_some() && e.m.undo(&id).unwrap().is_some());
    // 문단 맨 앞 Backspace로 도로 합치면 받은 바이트다.
    assert_eq!(e.caret(&id, vec![join(2)]), (1, 5));
    assert_eq!(e.saved_body(&id, &path), body);
    assert_eq!(std::fs::read(&path).unwrap(), orig);
    // 다른 원본 문단과 합친다(Backspace와 문단 끝 Delete가 같다). 굵은 글자는 그대로 굵다.
    let joined = format!("{}\n\n{P1}", std_p(&format!("첫 문단입니다.앞 글 {} 뒤 글", t1("굵은 글"))));
    for cmd in [join(1), delete((0, char_len("첫 문단입니다.")), (1, 0))] {
        assert_eq!(e.caret(&id, vec![cmd]), (0, char_len("첫 문단입니다.")));
        assert_eq!(e.saved_body(&id, &path), joined);
        e.m.undo(&id).unwrap();
        // 되돌리면 두 원본이 제자리로 온다.
        assert_eq!(e.saved_body(&id, &path), body);
    }
    // 여러 문단에 걸쳐 지우기.
    e.edit(&id, vec![delete((0, 1), (1, 7))]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{}\n\n{P1}", std_p(&format!("첫{} 뒤 글", t1("글")))));
    // 나누기가 섞인 묶음은 자리가 틀린 명령 하나로 통째로 거절된다.
    let before = (e.revision(&id), e.texts(&id));
    assert_eq!(e.edit(&id, vec![enter(0, 1), insert(1, 99, "가")]), Err(ErrorCode::BadPosition));
    assert_eq!((e.revision(&id), e.texts(&id)), before);
}

#[test]
fn delete_whole_paragraphs_keeps_the_rest_byte_identical() {
    let e = env();
    let p = |n: u32, t: &str| format!("<text:p text:style-name=\"P{n}\" xml:id=\"p{n}\">{t}</text:p>");
    let (a, b, c, d) = (p(1, "하나"), p(2, "둘"), p(3, "세 번째"), p(4, "넷"));
    let (id, path) = e.open_body("예.odt", &format!("{a}\n{b}\n{c}\n{d}"));
    // 두 문단을 줄째로 고르면(문단 처음 → 다음 문단 처음) 남은 문단은 자기 스타일과 바이트 그대로다.
    assert_eq!(e.caret(&id, vec![delete((1, 0), (3, 0))]), (1, 0));
    assert_eq!(e.saved_body(&id, &path), format!("{a}\n\n\n{d}"));
    e.m.undo(&id).unwrap();
    // 문서 끝까지 고르면 첫 문단의 자리에 빈 문단이 남는다.
    assert_eq!(e.caret(&id, vec![delete((1, 0), (3, 1))]), (1, 0));
    assert_eq!(e.saved_body(&id, &path), format!("{a}\n{}\n\n", p(2, "")));
    e.m.undo(&id).unwrap();
    // 맨 앞 문단 지우기: 첫 문단이 사라져도 뒤 문단은 그대로다.
    assert_eq!(e.caret(&id, vec![delete((0, 0), (2, 0))]), (0, 0));
    assert_eq!(e.saved_body(&id, &path), format!("\n\n{c}\n{d}"));
    // 그 자리에서 이어 고친다.
    e.edit(&id, vec![insert(0, 4, " 문단")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("\n\n{}\n{d}", p(3, "세 번째 문단")));
    e.edit(&id, vec![insert(0, 0, "이 ")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("\n\n{}\n{d}", p(3, "이 세 번째 문단")));
    while e.m.undo(&id).unwrap().is_some() {}
    // 모두 지우고 새로 쓴다.
    e.edit(&id, vec![delete((0, 0), (3, 1))]).unwrap();
    assert_eq!(e.texts(&id), [""]);
    assert_eq!(e.saved_body(&id, &path), format!("{}\n\n\n", p(1, "")));
    e.edit(&id, paste(0, 0, &["새", "글"])).unwrap();
    let new = "<text:p text:style-name=\"P1\">글</text:p>";
    assert_eq!(e.saved_body(&id, &path), format!("{}{new}\n\n\n", p(1, "새")));
}

/// 첫 문단이 제목이고 그것을 지우면 뒤 본문이 맨 앞에 온다: 화면도 저장본도 본문이다.
#[test]
fn delete_first_heading() {
    let e = env();
    let (id, path) = e.open_body("예.odt", &format!("{H1}\n{P_MIXED}\n{P1}"));
    e.edit(&id, vec![delete((0, 0), (1, 0))]).unwrap();
    assert_eq!(e.kinds(&id), [ParaKind::Body; 2]);
    assert_eq!(e.saved_body(&id, &path), format!("\n{P_MIXED}\n{P1}"));
    // 위에 새 문단을 두고 고쳐도 본문이다.
    e.edit(&id, vec![delete((0, 0), (0, 4)), enter(0, 0), insert(1, 0, "새 ")]).unwrap();
    e.edit(&id, vec![insert(0, 0, "맨 위")]).unwrap();
    assert_eq!(e.kinds(&id), [ParaKind::Body; 3]);
    assert_eq!(e.saved_body(&id, &path), format!("{}\n{}\n{P1}", std_p("맨 위"), P_MIXED.replace("앞 글", "새")));
}

#[test]
fn paste_lines_undo_and_redo() {
    let e = env();
    let body = format!("{P1}\n{P_MIXED}");
    let (id, path) = e.open_body("예.odt", &body);
    // 고른 글을 지우며 세 줄을 붙여넣는다(한 묶음).
    let mut cmds = vec![delete((0, 2), (0, 4))];
    cmds.extend(paste(0, 2, &["가", "", "나 <다>"]));
    assert_eq!(e.caret(&id, cmds), (2, 5));
    let pasted = format!("{}{}{}\n{P_MIXED}", std_p("첫 가"), std_p(""), std_p("나 &lt;다&gt;입니다."));
    assert_eq!(e.texts(&id)[..3], ["첫 가", "", "나 <다>입니다."]);
    assert_eq!(e.saved_body(&id, &path), pasted);
    // 이어서 굵은 글자 문단 앞에서 합치고 고친다.
    e.edit(&id, vec![join(3)]).unwrap();
    e.edit(&id, vec![insert(2, 0, "라")]).unwrap();
    let last = e.saved_body(&id, &path);
    // 하나씩 되돌리면 그때그때의 원본 짝이 맞다.
    e.m.undo(&id).unwrap();
    e.m.undo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), pasted);
    e.m.undo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    assert!(e.m.undo(&id).unwrap().is_none());
    e.m.redo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), pasted);
    e.m.redo(&id).unwrap();
    e.m.redo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), last);
}

#[test]
fn enter_around_headings() {
    let e = env();
    let h2 = "<text:h text:style-name=\"H2\" text:outline-level=\"2\">가나 다라</text:h>";
    let body = format!("{H1}\n{P1}\n{h2}\n{P_MIXED}");
    let (id, path) = e.open_body("예.odt", &body);
    let len = char_len("빛글 ODT 예");
    // 제목 끝: 다음 문단은 화면에서도 저장본에서도 본문이다.
    assert_eq!(e.caret(&id, vec![enter(0, len)]), (1, 0));
    assert_eq!(e.kinds(&id)[..3], [ParaKind::Heading(1), ParaKind::Body, ParaKind::Body]);
    e.edit(&id, vec![insert(1, 0, "본문")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{H1}{}\n{P1}\n{h2}\n{P_MIXED}", std_p("본문")));
    // 되돌리기 두 번이면 처음 그대로.
    e.m.undo(&id).unwrap();
    e.m.undo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    // 제목 가운데: 둘 다 제목이다. 뒤 제목의 글을 새로 쳐도 제목으로 남는다.
    assert_eq!(e.caret(&id, vec![enter(2, 3)]), (3, 0));
    let h = |t: &str| format!("<text:h text:style-name=\"H2\" text:outline-level=\"2\">{t}</text:h>");
    let halves = |a: &str, b: &str| format!("{H1}\n{P1}\n{}{}\n{P_MIXED}", h(a), h(b));
    assert_eq!(e.saved_body(&id, &path), halves("가나<text:s/>", "다라"));
    e.edit(&id, vec![delete((3, 0), (3, 2)), insert(3, 0, "새 이름")]).unwrap();
    assert_eq!(e.kinds(&id)[2..4], [ParaKind::Heading(2); 2]);
    assert_eq!(e.saved_body(&id, &path), halves("가나<text:s/>", "새 이름"));
    while e.m.undo(&id).unwrap().is_some() {}
    // 제목 맨 앞: 위에 빈 본문이 생기고 제목은 바이트 그대로다. 커서는 제목에 남는다.
    assert_eq!(e.caret(&id, vec![enter(2, 0)]), (3, 0));
    assert_eq!(e.saved_body(&id, &path), format!("{H1}\n{P1}{}\n{h2}\n{P_MIXED}", std_p("")));
    assert_eq!(e.caret(&id, vec![enter(0, 0)]), (1, 0));
    assert_eq!(e.kinds(&id)[..2], [ParaKind::Body, ParaKind::Heading(1)]);
    assert_eq!(e.saved_body(&id, &path), format!("{}{H1}\n{P1}{}\n{h2}\n{P_MIXED}", std_p(""), std_p("")));
    // 위 빈 문단에 치고, 다시 지워 제목을 맨 앞으로 되돌린다(빈 줄에서 Delete).
    e.edit(&id, vec![insert(0, 0, "위")]).unwrap();
    assert_eq!(e.kinds(&id)[..2], [ParaKind::Body, ParaKind::Heading(1)]);
    e.edit(&id, vec![delete((0, 0), (0, 1))]).unwrap();
    assert_eq!(e.caret(&id, vec![join(1)]), (0, 0));
    e.edit(&id, vec![join(2)]).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    // 제목과 본문 합치기: 앞 문단의 종류다.
    e.edit(&id, vec![join(1)]).unwrap();
    assert_eq!(e.kinds(&id)[0], ParaKind::Heading(1));
    e.edit(&id, vec![join(1)]).unwrap();
    e.edit(&id, vec![enter(0, len), insert(1, 0, "새 ")]).unwrap();
    assert_eq!(e.kinds(&id)[..2], [ParaKind::Heading(1), ParaKind::Heading(1)]);
    let _ = e.saved_body(&id, &path);
}

/// 제목 아래 새 본문을 다음 문단과 합치면 그 문단의 서식(문단 스타일과 굵은 글자)이 남는다.
#[test]
fn new_body_under_heading_joins_next_paragraph() {
    let e = env();
    let p = P_MIXED.replace("Standard", "P7");
    let (id, path) = e.open_body("예.odt", &format!("{H1}\n{p}"));
    e.edit(&id, vec![enter(0, char_len("빛글 ODT 예")), insert(1, 0, "새 글 ")]).unwrap();
    e.edit(&id, vec![join(2)]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{H1}\n{}", p.replace("앞 글", "새 글 앞 글")));
}

#[test]
fn next_to_locked() {
    let e = env();
    let body = format!("{P_MIXED}\n{LOCK}\n{P1}");
    let (id, path) = e.open_body("예.odt", &body);
    let before = e.revision(&id);
    for cmd in [
        join(2),
        join(1),
        delete((0, 12), (1, 0)),
        delete((1, 1), (2, 0)),
        delete((0, 0), (2, 0)),
        delete((1, 0), (2, 1)),
    ] {
        assert_eq!(e.edit(&id, vec![cmd.clone()]), Err(ErrorCode::PartLocked), "{cmd:?}");
    }
    assert_eq!(e.revision(&id), before);
    assert_eq!(e.saved_body(&id, &path), body);
    // 목록 뒤의 새 문단: 목록 끝에서 Enter를 치거나 목록 다음 문단의 맨 앞에서 Enter를 친다.
    assert_eq!(e.caret(&id, vec![enter(1, 1)]), (2, 0));
    e.edit(&id, vec![insert(2, 0, "목록 뒤")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{P_MIXED}\n{LOCK}{}\n{P1}", std_p("목록 뒤")));
    // 글이 있으면 목록과 합칠 수 없고, 비우면 Backspace로 지워진다.
    assert_eq!(e.edit(&id, vec![join(2)]), Err(ErrorCode::PartLocked));
    e.edit(&id, vec![delete((2, 0), (2, 4))]).unwrap();
    e.edit(&id, vec![join(2)]).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    assert_eq!(e.caret(&id, vec![enter(2, 0)]), (3, 0));
    assert_eq!(e.saved_body(&id, &path), format!("{P_MIXED}\n{LOCK}{}\n{P1}", std_p("")));
    // 목록 앞: Enter로 빈 문단을 만들고 Delete로 지운다. 목록은 바이트 그대로다.
    e.edit(&id, vec![enter(1, 0)]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{P_MIXED}{}\n{LOCK}{}\n{P1}", std_p(""), std_p("")));
    e.edit(&id, vec![delete((1, 0), (2, 0))]).unwrap();
    // 목록 뒤의 빈 문단과 원본 문단: 빈 줄을 지우면 원본 문단이 그대로 남는다.
    e.edit(&id, vec![delete((2, 0), (3, 0))]).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    // 목록 앞 원본 문단을 비워 지운다.
    e.edit(&id, vec![enter(0, 12)]).unwrap();
    e.edit(&id, vec![join(2)]).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    // 목록이 맨 앞이면 그 앞에는 넣지 못한다.
    let (id, path) = e.open_body("목록.odt", &format!("{LOCK}\n{P1}"));
    assert_eq!(e.edit(&id, vec![enter(0, 0)]), Err(ErrorCode::PartLocked));
    // 본문 문단이 하나도 남지 않게는 지우지 못한다.
    e.edit(&id, vec![delete((1, 0), (1, 8))]).unwrap();
    assert_eq!(e.edit(&id, vec![join(1)]), Err(ErrorCode::OdtEditUnsupported));
    e.edit(&id, vec![enter(0, 1), insert(1, 0, "다시")]).unwrap();
    e.edit(&id, vec![join(2)]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{LOCK}{}\n", std_p("다시")));
}

/// 화면은 고른 글만 지울 때 그 자리에 빈 넣기를 붙인다(`editor.svelte.ts`의 `clear`). 커서가 잠긴 문단에 닿아도 지우기만 할 때와 같다.
#[test]
fn an_empty_insert_after_a_delete_changes_nothing() {
    let e = env();
    let body = format!("{P_MIXED}\n{LOCK}\n{P1}");
    let (id, path) = e.open_body("예.odt", &body);
    // 목록 앞의 빈 줄을 골라 지운다(커서는 목록의 처음). 목록 뒤의 문단을 줄째로 골라 지운다(커서는 목록의 끝).
    e.edit(&id, vec![enter(1, 0)]).unwrap();
    assert_eq!(e.caret(&id, vec![delete((1, 0), (2, 0)), insert(1, 0, "")]), (1, 0));
    assert_eq!(e.saved_body(&id, &path), body);
    let end = char_len(&e.texts(&id)[2]);
    assert_eq!(e.edit(&id, vec![delete((1, 1), (2, end)), insert(1, 1, "가")]), Err(ErrorCode::PartLocked), "글은 넣지 못한다");
    assert_eq!(e.caret(&id, vec![delete((1, 1), (2, end)), insert(1, 1, "")]), (1, 1));
    assert_eq!(e.saved_body(&id, &path), format!("{P_MIXED}\n{LOCK}\n"));
    e.m.undo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
}

/// 굵은 글자가 섞인 문단을 나눈 뒤 양 끝을 고쳐도 가운데 남은 굵은 글은 굵다.
#[test]
fn both_ends_of_split_paragraph_can_change() {
    let e = env();
    let (id, path) = e.open_body("예.odt", P_MIXED);
    e.edit(&id, vec![enter(0, 2)]).unwrap();
    e.edit(&id, vec![insert(1, 10, "!")]).unwrap();
    e.edit(&id, vec![insert(1, 0, "그 ")]).unwrap();
    e.edit(&id, vec![insert(0, 2, "쪽")]).unwrap();
    assert_eq!(e.texts(&id), ["앞 쪽", "그 글 굵은 글 뒤 글!"]);
    assert_eq!(e.saved_body(&id, &path), format!("{}{}", std_p("앞 쪽"), std_p(&format!("그 글<text:s/>{}<text:s/>뒤 글!", t1("굵은 글")))));
}

/// 첫 문단이 쪽을 나누는 스타일이면 그 앞에 문단을 둘 수 없다. 화면이 저장본과 어긋나지 않게 그 문단이 맨 앞에 남는다.
#[test]
fn first_paragraph_with_page_break_stays_first() {
    let e = env();
    let styles = "<style:style style:name=\"Brk\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:master-page-name=\"First\"/>";
    let h = "<text:h text:style-name=\"Brk\" text:outline-level=\"1\">제목</text:h>";
    let xml = odt_content_xml(&format!("{h}{P1}{P_MIXED}"))
        .replace("<office:automatic-styles/>", &format!("<office:automatic-styles>{styles}</office:automatic-styles>"));
    let path = e.put("쪽.odt", &make_odt_with_content(&xml));
    let id = e.open(&path);
    e.edit(&id, vec![enter(0, 0)]).unwrap();
    assert_eq!(e.kinds(&id)[..2], [ParaKind::Heading(1); 2]);
    let empty = h.replace("제목", "");
    let next = "<text:h text:style-name=\"Standard\" text:outline-level=\"1\">제목</text:h>";
    assert_eq!(e.saved_body(&id, &path), format!("{empty}{next}{P1}{P_MIXED}"));
    e.m.undo(&id).unwrap();
    // 첫 문단을 줄째로 지우면 뒤 글이 그 자리로 온다.
    e.edit(&id, vec![delete((0, 0), (1, 0))]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{}{P_MIXED}", h.replace("제목", "첫 문단입니다.")));
}

#[test]
fn compose_in_new_paragraph() {
    let e = env();
    let (id, path) = e.open_body("예.odt", &format!("{P_MIXED}\n{LOCK}"));
    e.edit(&id, vec![enter(0, 12)]).unwrap();
    for t in ["ㄱ", "가", "각"] {
        e.m.compose(&id, pos(1, 0), t.into()).unwrap();
    }
    e.edit(&id, vec![insert(1, 0, "각")]).unwrap();
    e.m.compose(&id, pos(1, 1), "ㅎ".into()).unwrap();
    // 조합 중에 Enter: 임시 글은 자리 셈에 들지 않는다.
    e.edit(&id, vec![insert(1, 1, "하"), enter(1, 2)]).unwrap();
    e.m.compose(&id, pos(2, 0), "ㄴ".into()).unwrap();
    e.edit(&id, vec![insert(2, 0, "나")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{P_MIXED}{}{}\n{LOCK}", std_p("각하"), std_p("나")));
    // 새 문단이 있어도 잠긴 조각은 잠겨 있다.
    assert_eq!(e.m.compose(&id, pos(3, 0), "ㄱ".into()).map(|_| ()), Err(ErrorCode::PartLocked));
}

/// 이웃한 문단을 잇달아 고쳐도 받은 고침은 늘 저장된다: 지운 글과 같은 글을 다른 서식의 이웃 문단에 쳐도 된다.
#[test]
fn neighbour_edits_never_block_saving() {
    let e = env();
    let (a, b) = (std_p(&t1("우리는 밥을 먹었습니다.")), std_p("그리고 잠을 잤다."));
    let (id, path) = e.open_body("예.odt", &format!("{a}\n{b}"));
    e.edit(&id, vec![delete((0, 6), (0, 12))]).unwrap();
    e.edit(&id, vec![insert(1, 9, " 또 먹었습니다")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{}\n{}", a.replace(" 먹었습니다", ""), b.replace("잤다", "잤다 또 먹었습니다")));
    // 새 문단에 쳐도 된다. 네 글자보다 짧은 글은 우연히 겹치기 쉽다.
    let (id, path) = e.open_body("새.odt", P_MIXED);
    e.edit(&id, vec![delete((0, 4), (0, 6))]).unwrap();
    e.edit(&id, vec![enter(0, 10), insert(1, 0, "여기도 굵은 줄")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{}{}", P_MIXED.replace("굵은 글", "<text:s/>글"), std_p("여기도 굵은 줄")));
}

/// 제목에서 본문까지(사이에 빈 문단) 지운 것을 되돌리면 빈 문단도 제 종류로 돌아온다. 엔진의 되돌리기는 빈 문단의 글자 모양을
/// 기억하지 않는다.
#[test]
fn undo_restores_kind_of_empty_paragraphs() {
    let e = env();
    let body = format!("{H1}{}{P1}{H1}{}{H1}", std_p(""), std_p(""));
    let (id, path) = e.open_body("예.odt", &body);
    let kinds = e.kinds(&id);
    for cmd in [delete((0, 2), (2, 1)), delete((2, 0), (5, 2)), delete((0, 0), (5, 1)), delete((2, 3), (4, 0)), delete((3, 0), (4, 0))] {
        e.edit(&id, vec![cmd.clone()]).unwrap();
        e.saved_body(&id, &path);
        e.m.undo(&id).unwrap();
        assert_eq!(e.kinds(&id), kinds, "{cmd:?}");
        assert_eq!(e.saved_body(&id, &path), body, "{cmd:?}");
        e.m.redo(&id).unwrap();
        e.saved_body(&id, &path);
        e.m.undo(&id).unwrap();
    }
}

/// 여러 문단을 합친 뒤 가운데에서 나눠도 양쪽 글이 제 서식을 지닌다: 합쳐진 조각의 글이 두 문단에 걸친다.
#[test]
fn split_inside_joined_paragraphs() {
    let e = env();
    let (a, b) = (std_p(&format!("가나다라 {}", t1("굵은 글 하나"))), std_p(&format!("{}마바사아 자차카타", t1("다른 굵은 글"))));
    let (id, path) = e.open_body("예.odt", &format!("{a}\n{b}"));
    e.edit(&id, vec![enter(0, 2)]).unwrap();
    e.edit(&id, vec![join(2)]).unwrap();
    assert_eq!(e.texts(&id), ["가나", "다라 굵은 글 하나다른 굵은 글마바사아 자차카타"]);
    e.edit(&id, vec![enter(1, 19)]).unwrap();
    let two = t1("굵은 글 하나다른 굵은 글");
    let want = format!("{}{}{}\n", std_p("가나"), std_p(&format!("다라<text:s/>{two}마바")), std_p("사아 자차카타"));
    assert_eq!(e.saved_body(&id, &path), want);
}

/// 서식을 잃는 옮김은 그 자리에서 거절하고 문서는 그대로다. 옮겨도 서식이 따라가면 받는다.
#[test]
fn losing_formatting_is_refused_at_edit_time() {
    let e = env();
    let body = std_p(&format!("앞 글 {} 뒤 글", t1("아주 굵은 글자")));
    let (id, path) = e.open_body("예.odt", &body);
    e.edit(&id, vec![enter(0, 13)]).unwrap();
    // 굵은 글을 오려 뒤 문단에 붙이면 나뉜 자리만 옮긴 셈이라 굵기가 따라간다.
    e.edit(&id, vec![delete((0, 4), (0, 12)), insert(1, 0, "아주 굵은 글자 ")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{}{}", std_p("앞 글<text:s text:c=\"2\"/>"), std_p(&format!("{} 뒤 글", t1("아주 굵은 글자")))));
    e.m.undo(&id).unwrap();
    // 앞으로 옮겨도 그렇다.
    e.edit(&id, vec![delete((0, 4), (0, 12)), insert(0, 0, "아주 굵은 글자 ")]).unwrap();
    assert_eq!(e.saved_body(&id, &path), format!("{}{}", std_p(&format!("{}<text:s/>앞 글<text:s text:c=\"2\"/>", t1("아주 굵은 글자"))), std_p("뒤 글")));
    while e.m.undo(&id).unwrap().is_some() {}
    assert_eq!(e.saved_body(&id, &path), body);

    // 서식이 다른 두 글의 차례를 바꾸면 하나는 서식을 잃는다.
    let body = std_p(&format!("{}{} 뒤 글", t1("아주 굵은 글자"), t1("기울인 글자들").replace("T1", "T2")));
    let (id, path) = e.open_body("둘.odt", &body);
    e.edit(&id, vec![enter(0, 16)]).unwrap();
    let before = (e.revision(&id), e.texts(&id));
    assert_eq!(e.edit(&id, vec![delete((0, 0), (0, 8)), insert(0, 7, "아주 굵은 글자")]), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!((e.revision(&id), e.texts(&id)), before);
    e.m.undo(&id).unwrap();
    assert_eq!(e.saved_body(&id, &path), body);
    // 종류를 바꾸는 명령은 ODT에서 아직 받지 않는다.
    let kind = EditCmd::SetBlockKind { start: pos(0, 0), end: pos(0, 0), block: bitgeul_core::protocol::BlockKind::Heading(1) };
    assert_eq!(e.edit(&id, vec![kind]), Err(ErrorCode::OdtEditUnsupported));
}

// ---------- 무작위 ----------

/// 씨앗을 고정한 난수(xorshift).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }

    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
}

/// 원문에서 한글 글자마다의 (글자, span 스타일). 문단이 바뀌면 `\n`을 끼운다.
fn hangul_marks(raw: &str) -> Vec<(char, String)> {
    let (mut stack, mut out): (Vec<String>, Vec<(char, String)>) = (Vec::new(), Vec::new());
    for piece in raw.split('<').skip(1) {
        let (tag, text) = piece.split_once('>').unwrap();
        if tag.starts_with("text:span") && !tag.ends_with('/') {
            stack.push(tag.split("text:style-name=\"").nth(1).unwrap().split('"').next().unwrap().to_owned());
        } else if tag == "/text:span" {
            stack.pop();
        } else {
            // 문단 경계나 공백 태그: 여기서 이어진 글이 끊긴다.
            out.push(('\n', String::new()));
        }
        out.extend(text.chars().map(|c| (c, stack.join("/"))));
    }
    out
}

/// 세션 길로 넣기·나누기·합치기·지우기·붙여넣기·되돌리기·저장을 섞는다. 받은 고침 뒤의 저장은 늘 성공하고 다시 연 글과 제목이
/// 화면과 같다(`saved_body`). 거절한 고침은 문서를 바꾸지 않는다. 짝수 판은 글자가 모두 다른 문서라 이어서 남은 네 글자의 span을
/// 견주고, 홀수 판은 같은 글자가 되풀이되는 문서라 애매한 맞추기를 두드린다. 판을 늘려 한 번 돌려 볼 만하다(씨앗 스물로 돌려 보았다).
#[test]
fn random_session_edits_always_save() {
    let mut r = Rng(0x02_0d70_5eed_4321);
    let e = env();
    let (mut accepted, mut denied, mut saves, mut kept) = (0, 0, 0, 0);
    for round in 0..4 {
        let unique = round % 2 == 0;
        let mut next = '가' as u32;
        let mut word = |r: &mut Rng| -> String {
            (0..2 + r.below(6))
                .map(|_| {
                    next += 1;
                    if unique { char::from_u32(next).unwrap() } else { r.pick(&["을", "를", "다", " "]).chars().next().unwrap() }
                })
                .collect::<String>()
                .trim()
                .to_owned()
        };
        let mut body = String::new();
        for n in 0..2 + r.below(4) {
            let mut w = || word(&mut r);
            let inner = match (n + round) % 4 {
                0 => w(),
                1 => format!("{} {}", w(), t1(&w())),
                2 => format!("{}{}{}", t1(&w()), t1(&w()).replace("T1", "T2"), w()),
                _ => t1(&w()),
            };
            body.push_str(&match r.below(8) {
                0 => (if n % 2 == 0 { LOCK } else { TBL }).to_owned(),
                1 | 2 => format!("<text:h text:style-name=\"H{0}\" text:outline-level=\"{0}\">{inner}</text:h>\n", 1 + n % 2),
                3 => "<text:p text:style-name=\"Standard\"/>".to_owned(),
                _ => std_p(&inner),
            });
        }
        body.push_str(&std_p(&word(&mut r)));
        let (id, path) = e.open_body(&format!("무작위{round}.odt"), &body);
        let before = hangul_marks(&body);
        for step in 0..30 {
            let texts = e.texts(&id);
            let p = r.below(texts.len()) as u32;
            let len = |p: u32| char_len(&texts[p as usize]) as usize;
            let at = r.below(len(p) + 1) as u32;
            let token = r.pick(&["a", " ", "bc d", "  ", "\t", "<&>", if unique { "e" } else { "을" }, if unique { "f" } else { "다를" }]);
            let cmds = match r.below(12) {
                0..=2 => vec![insert(p, at, token)],
                3 | 4 => vec![enter(p, at)],
                5 => vec![enter(p, if r.below(2) == 0 { 0 } else { len(p) as u32 })],
                6 | 7 => vec![join(p)],
                8 => paste(p, at, &[token, "g", ""]),
                9 | 10 => {
                    let q = (p as usize + r.below(3)).min(texts.len() - 1) as u32;
                    let end = r.below(len(q) + 1) as u32;
                    let (a, b) = if p == q { (at.min(end), at.max(end)) } else { (at, end) };
                    let mut v = vec![delete((p, a), (q, b))];
                    // 골라 놓고 Enter·글자. 지우기만 하면 화면은 빈 넣기를 붙인다.
                    match r.below(3) {
                        0 => v.push(enter(p, a)),
                        1 => v.push(insert(p, a, token)),
                        _ if step % 4 != 0 => v.push(insert(p, a, "")),
                        _ => {}
                    }
                    v
                }
                _ => {
                    for _ in 0..1 + r.below(3) {
                        e.m.undo(&id).unwrap();
                    }
                    if r.below(2) == 0 {
                        e.m.redo(&id).unwrap();
                    }
                    Vec::new()
                }
            };
            if !cmds.is_empty() {
                let was = (e.revision(&id), e.kinds(&id));
                match e.edit(&id, cmds.clone()) {
                    Ok(()) => accepted += 1,
                    Err(ErrorCode::OdtEditUnsupported | ErrorCode::PartLocked) => {
                        denied += 1;
                        assert_eq!((e.revision(&id), e.kinds(&id), e.texts(&id)), (was.0, was.1, texts), "{cmds:?}");
                        continue;
                    }
                    Err(other) => panic!("{other:?}: {cmds:?}\n{body}"),
                }
            }
            if step % 3 != 0 && step != 29 {
                continue;
            }
            let saved = e.saved_body(&id, &path);
            saves += 1;
            if !unique {
                continue;
            }
            let now = hangul_marks(&saved);
            for w in now.windows(4) {
                let found = before.windows(4).find(|o| o.iter().zip(w).all(|(a, b)| a.0 == b.0 && ('가'..='힣').contains(&a.0)));
                if let Some(o) = found {
                    assert_eq!(o, w, "{body}\n{saved}");
                    kept += 1;
                }
            }
        }
        // 모두 되돌리면 받은 바이트 그대로다.
        while e.m.undo(&id).unwrap().is_some() {}
        assert_eq!(e.saved_body(&id, &path), body);
        e.m.close(&id).ok();
    }
    println!("받음 {accepted}, 거절 {denied}, 저장 {saves}, 서식을 견준 네 글자 {kept}");
    assert!(accepted > 70 && kept > 30, "받음 {accepted}, 거절 {denied}, 서식 {kept}");
}
