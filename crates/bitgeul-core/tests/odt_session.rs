//! 첫 바퀴 F3: ODT 세션 연결과 저장. 받는 편집은 "있던 조각의 글 고치기"뿐이고, 원본 서식대로 적을 수 없는 고침은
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
use bitgeul_core::odt::{self, OdtMap, Span, ODT_MIME};
use bitgeul_core::protocol::{
    CharProps, DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, ParaProps, SaveReason, SaveState, TextPos,
};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{make_odt_parts, odt_sample, ODT_SAMPLE_TEXTS};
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

fn char_len(s: &str) -> u32 {
    s.chars().count() as u32
}

fn sample_texts() -> Vec<String> {
    ODT_SAMPLE_TEXTS.iter().map(|s| s.to_string()).collect()
}

/// 지도의 블록 글(다시 연 파일의 화면 글).
fn block_texts(map: &OdtMap) -> Vec<String> {
    map.blocks().into_iter().map(|(f, _)| map.frag(f).unwrap().plain_text.clone()).collect()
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

    // 지난 모습은 남기지 않고(G5), 받은 원본(받은 .odt 바이트)은 보관한다.
    match e.m.status(&id).unwrap().status {
        DocStatus::Ready { original_kept, history_count, .. } => {
            assert!(original_kept);
            assert_eq!(history_count, 0);
        }
        other => panic!("{other:?}"),
    }
    let sha: [u8; 32] = Sha256::digest(&orig).into();
    let kept = e.data.path().join("history").join(archive_id(&sha)).join("original");
    assert_eq!(std::fs::read(&kept).unwrap(), orig);
    assert!(e.m.history_list(&id).unwrap().entries.is_empty());
    assert_eq!(e.m.history_restore(&id, 0).map(|_| ()), Err(ErrorCode::BadArgs));
    assert_eq!(e.m.revert_original(&id).map(|_| ()), Err(ErrorCode::NoOriginal));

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
fn split_paragraph_refused() {
    let e = env();
    let orig = odt_sample();
    let path = e.put("예.odt", &orig);
    let id = e.open(&path);
    let before = e.revision(&id);
    for cmds in [
        vec![EditCmd::SplitParagraph { at: pos(FIRST, 2) }],
        vec![EditCmd::SplitParagraph { at: pos(LAST, char_len(ODT_SAMPLE_TEXTS[LAST as usize])) }],
        vec![EditCmd::JoinWithPrevious { at: pos(FIRST, 0) }],
        // 문단 끝에서 Delete(다음 문단과 합치기)와 여러 문단에 걸친 지우기.
        vec![EditCmd::DeleteRange { from: pos(HEAD, char_len(ODT_SAMPLE_TEXTS[0])), to: pos(FIRST, 0) }],
        vec![EditCmd::DeleteRange { from: pos(FIRST, 2), to: pos(MIXED, 2) }],
        // 받을 수 있는 넣기와 섞여 와도 묶음 전체를 거절한다.
        vec![EditCmd::InsertText { at: pos(FIRST, 0), text: "가".into() }, EditCmd::SplitParagraph { at: pos(FIRST, 1) }],
    ] {
        assert_eq!(e.edit(&id, cmds.clone()), Err(ErrorCode::OdtEditUnsupported), "{cmds:?}");
    }
    assert_eq!(e.revision(&id), before);
    assert_eq!(e.texts(&id), sample_texts());
    assert_eq!(e.m.undo(&id).unwrap(), None, "되돌릴 것이 없어야 한다");
    assert_eq!(e.save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), orig);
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
        vec![EditCmd::DeleteRange { from: pos(MIXED, 0), to: pos(TABLE, 1) }],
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
