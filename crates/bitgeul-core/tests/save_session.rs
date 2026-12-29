//! 자동 저장·저장 상태·닫기·종료·원본 되돌리기·다른 곳에 저장(T9).
//! `cargo test -p bitgeul-core --all-features --test save_session`
//!
//! 시간은 `ManualClock`으로만 돌린다. 기다림은 `wait_saved`·`wait_idle_for_test`(조건 변수)와
//! `save_tick_for_test`(스케줄러 한 바퀴를 부른 스레드에서 돌림)로 만든다. 실제 시간이 지나야 통과하는 시험은 없다.
//! 짧은 제한 시간으로 "아직 Pending"을 보는 곳은 시간이 모자라도 틀리게 통과하지 못하는 방향이다.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::archive::archive_id;
use bitgeul_core::clock::ManualClock;
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{compressed, cfb_streams, plain, unit_hash, unit_slices};
use bitgeul_core::preserve::{text_walk, CaptureOptions, PreserveBase, UnitLock, VERIFY_SLOT};
use bitgeul_core::protocol::{CmdError, DocFormat, DocStatus, DocSummary, EditCmd, ErrorCode, SaveReason, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{
    all_locked_hwpx_fixture, hwp_fixture, hwpx_fixture, inner_hwp_fixture, locked_hwpx_fixture, md_sample, odt_sample,
};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

/// 끝나기를 기다리는 넉넉한 한도. 조건이 맞으면 바로 돌아오므로 시험 시간을 늘리지 않는다.
const LONG: Duration = Duration::from_secs(30);
/// "아직 바뀌지 않았다"를 볼 때의 짧은 기다림.
const SHORT: Duration = Duration::from_millis(200);
const QUIET: u64 = 50;
const MAX_INTERVAL: u64 = 200;
const FIRST: &str = "빛글 시험 1-1";

// ---------- 공용 도구 ----------

struct Env {
    m: DocManager,
    clock: Arc<ManualClock>,
    dir: TempDir,
    data: TempDir,
}

fn config(data: &Path, clock: &Arc<ManualClock>, temp_roots: Vec<PathBuf>) -> CoreConfig {
    let mut cfg = CoreConfig::new(data.to_path_buf());
    cfg.clock = clock.clone();
    cfg.save = SaveTiming { quiet_ms: QUIET, max_interval_ms: MAX_INTERVAL };
    cfg.temp_roots = temp_roots;
    cfg
}

fn env() -> Env {
    env_with(|_| Vec::new())
}

/// `roots`는 시험 폴더를 받아 temp_roots를 돌려준다.
fn env_with(roots: impl FnOnce(&Path) -> Vec<PathBuf>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000_000));
    let cfg = config(data.path(), &clock, roots(dir.path()));
    Env { m: DocManager::with_config(Arc::new(cfg)), clock, dir, data }
}

fn original() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| hwp_fixture(4))
}

impl Env {
    /// 시험 폴더에 four-pages.hwp를 `name`으로 복사한다.
    fn copy(&self, name: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, original()).unwrap();
        p
    }

    fn open(&self, path: &Path) -> String {
        let s = self.m.open_path(path);
        ready(&self.m, &s.doc_id);
        s.doc_id
    }

    fn insert(&self, id: &str, para: u32, offset: u32, text: &str) {
        self.m
            .edit(id, vec![EditCmd::InsertText { at: pos(para, offset), text: text.into() }])
            .expect("편집");
    }

    /// 조용한 시간을 넘기고 저장이 끝나기를 기다린다.
    fn quiet_save(&self, id: &str) -> SaveState {
        self.clock.advance(QUIET + 10);
        self.m.wait_saved(id, LONG).unwrap()
    }
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn ready(m: &DocManager, id: &str) -> DocSummary {
    let s = m.wait_settled(id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    s
}

fn save_state(m: &DocManager, id: &str) -> SaveState {
    match m.status(id).unwrap().status {
        DocStatus::Ready { save, .. } => save,
        other => panic!("Ready여야 한다: {other:?}"),
    }
}

fn original_kept(m: &DocManager, id: &str) -> bool {
    match m.status(id).unwrap().status {
        DocStatus::Ready { original_kept, .. } => original_kept,
        other => panic!("Ready여야 한다: {other:?}"),
    }
}

/// 파일을 다시 열어 문단 글(최상위 문단과 칸 글)을 꺼낸다.
fn file_text(path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap();
    let e = DocEngine::open(&bytes).expect("저장한 파일이 열려야 한다");
    text_walk(e.core_for_test())
}

fn section_units(bytes: &[u8]) -> Vec<Vec<u8>> {
    let s = cfb_streams(bytes).unwrap();
    let p = plain(&s, "/BodyText/Section0", compressed(&s).unwrap()).unwrap();
    unit_slices(&p).unwrap().into_iter().map(<[u8]>::to_vec).collect()
}

/// `changed`가 아닌 최상위 문단 단위는 원본과 같다(줄 배치만 다른 것은 허용).
fn assert_untouched_units(orig: &[u8], saved: &[u8], changed: &[usize]) {
    let (o, s) = (section_units(orig), section_units(saved));
    assert_eq!(o.len(), s.len(), "문단 단위 수");
    for (i, (a, b)) in o.iter().zip(&s).enumerate() {
        if changed.contains(&i) {
            assert_ne!(a, b, "고친 문단 {i}은 달라야 한다");
        } else if a != b {
            assert_eq!(
                unit_hash(a).unwrap().masked,
                unit_hash(b).unwrap().masked,
                "고치지 않은 문단 {i}이 줄 배치 밖에서 다르다"
            );
        }
    }
}

fn tmp_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

fn mtime_ns(path: &Path) -> i128 {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).unwrap();
    i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec())
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn history(data: &Path) -> PathBuf {
    data.join("history").join(archive_id(&sha(original())))
}

// ---------- 계획서 시험 ----------

#[test]
fn autosave_after_quiet() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    assert_eq!(save_state(&t.m, &id), SaveState::Saved, "고친 것이 없으면 저장됨");
    t.insert(&id, 0, 0, "고침 ");
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    // 시계를 돌리지 않으면 저장하지 않는다.
    assert_eq!(t.m.wait_saved(&id, SHORT).unwrap(), SaveState::Pending);
    assert_eq!(std::fs::read(&path).unwrap(), original(), "조용한 시간 전에는 파일 그대로");

    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let text = file_text(&path);
    assert_eq!(text[0], format!("고침 {FIRST}"));
    assert_eq!(text[1], "빛글 시험 1-2");
    assert_untouched_units(original(), &std::fs::read(&path).unwrap(), &[0]);
    assert!(tmp_files(t.dir.path()).is_empty());
}

#[test]
fn max_interval_saves_while_typing() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    // 20ms마다 친다: 조용한 시간(50ms)은 오지 않는다. 처음 고친 때부터 200ms가 지나면(10번째) 저장한다.
    for i in 0..12 {
        t.insert(&id, 0, 0, "가");
        t.clock.advance(20);
        t.m.save_tick_for_test();
        if i < 9 {
            assert_eq!(std::fs::read(&path).unwrap(), original(), "{i}번째: 아직 저장하지 않는다");
        }
    }
    let state = t.m.wait_idle_for_test(&id, LONG).unwrap();
    assert_eq!(state, SaveState::Pending, "저장 뒤에도 더 친 것이 있으니 고치는 중");
    assert_eq!(file_text(&path)[0], format!("{}{FIRST}", "가".repeat(10)), "열 번째까지 친 것이 저장됨");
    assert_eq!(t.m.exports_requested_for_test(), 1, "계속 치는 동안 저장은 한 번");
    // 그친 뒤에는 나머지가 저장된다.
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("{}{FIRST}", "가".repeat(12)));
}

#[test]
fn save_is_deferred_while_composing() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.m.compose(&id, pos(0, 0), "하".into()).unwrap();
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    t.clock.advance(10_000);
    t.m.save_tick_for_test();
    assert_eq!(t.m.wait_saved(&id, SHORT).unwrap(), SaveState::Pending, "조합 중에는 저장하지 않는다");
    assert_eq!(t.m.exports_requested_for_test(), 0);
    assert_eq!(std::fs::read(&path).unwrap(), original());

    // 확정(편집 요청이 조합 칸을 비우고 넣는다).
    t.m.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "한".into() }]).unwrap();
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("한{FIRST}"), "조합 임시 글이 따로 남지 않는다");
}

#[test]
fn verify_failure_leaves_original_untouched() {
    let t = env();
    let path = t.copy("a.hwp");
    let before_mtime = mtime_ns(&path);
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    t.m.force_verify_failure_for_test(&id).unwrap();
    assert_eq!(t.quiet_save(&id), SaveState::Problem { reason: SaveReason::VerifyFailed });
    assert_eq!(std::fs::read(&path).unwrap(), original(), "받은 파일 바이트 그대로");
    assert_eq!(mtime_ns(&path), before_mtime, "수정 시각도 그대로");
    assert!(tmp_files(t.dir.path()).is_empty(), "임시 파일이 남지 않는다");
    assert!(!original_kept(&t.m, &id), "검증 전에 실패했으니 보관도 하지 않았다");
}

/// 단위 안 잠금 지도가 틀려(잠긴 칸을 열린 것으로 적음) 병합이 거절하면 저장은 `MergeFailed` 문제가 되고
/// 받은 파일은 한 바이트도 바뀌지 않는다(M3a T8 검토 초점 3). 작업 스레드 안 엔진은 `engine_for_test`로 만진다.
#[test]
fn wrong_map_save_is_merge_failed_and_file_kept() {
    let t = env();
    let o = inner_hwp_fixture();
    let path = t.dir.path().join("inner.hwp");
    std::fs::write(&path, &o).unwrap();
    let before = sha(&std::fs::read(&path).unwrap());
    let before_mtime = mtime_ns(&path);
    let id = t.open(&path);
    t.m.engine_for_test(&id, |e| {
        e.set_capture_options_for_test(CaptureOptions { inner: true, top_text: false, ext_payload: false });
        let base = e.ensure_base_for_test().expect("기준");
        let mut b: PreserveBase = (*base).clone();
        let UnitLock::Inner(u) = &mut b.locks[0][1] else { panic!("단위 1이 Inner가 아님") };
        // 칸 3 문단 0("칸4")은 참으로 잠겼다. 지도만 열린 것으로 바꿔 넣는다.
        u.root.controls[0].as_mut().expect("표 지도").cells[3].paras[0].text = true;
        e.replace_base_for_test(b);
    })
    .expect("엔진 만지기");
    // 칸 3 문단 0에 글을 넣는다(틀린 지도라 고칠 때는 통과한다).
    t.m.edit(
        &id,
        vec![EditCmd::InsertText {
            at: TextPos {
                section: 0,
                para: 1,
                offset: 0,
                cell: vec![bitgeul_core::protocol::CellStep { control: 0, cell: 3, para: 0 }],
            },
            text: "가".into(),
        }],
    )
    .expect("틀린 지도로는 고칠 때 통과");
    assert_eq!(t.quiet_save(&id), SaveState::Problem { reason: SaveReason::MergeFailed });
    assert_eq!(sha(&std::fs::read(&path).unwrap()), before, "받은 파일 바이트 그대로");
    assert_eq!(mtime_ns(&path), before_mtime, "수정 시각도 그대로");
    assert!(tmp_files(t.dir.path()).is_empty(), "임시 파일이 남지 않는다");
}

#[test]
fn changed_on_disk_needs_location() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    // 다른 프로그램이 저장 전에 바꾼다.
    let mut outside = original().to_vec();
    outside.push(0);
    std::fs::write(&path, &outside).unwrap();
    let want = SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk };
    assert_eq!(t.quiet_save(&id), want);
    assert_eq!(std::fs::read(&path).unwrap(), outside, "바깥이 쓴 내용 그대로");
    assert!(tmp_files(t.dir.path()).is_empty());
    // 다시 고치면 다시 해 보고, 같은 이유면 같은 상태로 돌아온다.
    t.insert(&id, 0, 0, "더");
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    assert_eq!(t.quiet_save(&id), want);
    assert_eq!(std::fs::read(&path).unwrap(), outside);
    // 고치지 않으면 다시 하지 않는다.
    let n = t.m.exports_requested_for_test();
    t.clock.advance(10_000);
    t.m.save_tick_for_test();
    assert_eq!(t.m.exports_requested_for_test(), n);
}

#[test]
fn read_only_and_temp_folder_need_location() {
    use std::os::unix::fs::PermissionsExt;
    // 읽기 전용(권한 비트로 판정하므로 root여도 같다).
    let t = env();
    let path = t.copy("ro.hwp");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::NeedsLocation { reason: SaveReason::ReadOnly });
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert_eq!(t.m.exports_requested_for_test(), 1);

    // 임시 폴더(메일 첨부).
    let t = env_with(|dir| vec![dir.to_path_buf()]);
    let path = t.copy("mail.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::NeedsLocation { reason: SaveReason::TempFolder });
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert!(tmp_files(t.dir.path()).is_empty());

    // 바이트로 연 문서.
    let t = env();
    let id = t.m.open_bytes("bytes.hwp", original().to_vec()).doc_id;
    ready(&t.m, &id);
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::NeedsLocation { reason: SaveReason::NoLocation });
}

#[test]
fn save_as_moves_location() {
    let t = env_with(|dir| vec![dir.to_path_buf()]);
    let path = t.copy("mail.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침 ");
    assert_eq!(t.quiet_save(&id), SaveState::NeedsLocation { reason: SaveReason::TempFolder });

    let keep = tempfile::tempdir().unwrap();
    let target = keep.path().join("보관본.hwp");
    let s = t.m.save_as(&id, &target).unwrap();
    assert_eq!(s.doc_id, id);
    assert_eq!(s.name, "보관본.hwp");
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, original_kept: true, .. }), "{s:?}");
    assert_eq!(file_text(&target)[0], format!("고침 {FIRST}"));
    assert_eq!(std::fs::read(&path).unwrap(), original(), "옛 파일은 그대로");
    assert!(tmp_files(keep.path()).is_empty());

    // 다음 편집은 새 자리에 저장한다.
    t.insert(&id, 0, 0, "또 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&target)[0], format!("또 고침 {FIRST}"));
    assert_eq!(std::fs::read(&path).unwrap(), original());

    // 같은 파일을 다시 열면 같은 탭이다(식별자를 새 파일로 바꿨다).
    let again = t.m.open_path(&target);
    assert!(again.existing);
    assert_eq!(again.doc_id, id);

    // 확장자가 없으면 형식의 확장자를 붙인다.
    let s = t.m.save_as(&id, &keep.path().join("이름만")).unwrap();
    assert_eq!(s.name, "이름만.hwp");
    assert!(keep.path().join("이름만.hwp").is_file());
}

/// 확장자를 붙여 만든 이름은 저장 대화 상자가 덮어쓸지 물은 이름이 아니다: 이미 있으면 아무것도 쓰지 않는다.
#[test]
fn save_as_refuses_when_added_extension_hits_existing_file() {
    for (ext, bytes) in [
        ("hwp", original().to_vec()),
        ("hwpx", hwpx_fixture(1)),
        ("md", md_sample()),
        ("odt", odt_sample()),
    ] {
        let t = env();
        let path = t.dir.path().join(format!("문서.{ext}"));
        std::fs::write(&path, &bytes).unwrap();
        let id = t.open(&path);
        let there = t.dir.path().join(format!("보고서.{ext}"));
        std::fs::write(&there, "남의 파일").unwrap();
        let refused = |name: &str, why: &str| {
            assert_eq!(t.m.save_as(&id, &t.dir.path().join(name)).map(|_| ()), Err(ErrorCode::NameTaken), "{ext}: {why}");
            assert_eq!(std::fs::read(&there).unwrap(), "남의 파일".as_bytes(), "{ext}: {why}: 있던 파일은 그대로");
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "{ext}: {why}: 내 문서도 그대로");
            assert!(tmp_files(t.dir.path()).is_empty(), "{ext}: {why}: 쓰다 만 파일이 없다");
            let s = t.m.status(&id).unwrap();
            assert_eq!(s.name, format!("문서.{ext}"), "{ext}: {why}: 자리도 그대로");
            assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, .. }), "{ext}: {why}: {s:?}");
        };
        refused("보고서", "확장자 없이 적음");
        // 자기 자리로 풀리는 이름도 묻지 않은 이름이다.
        refused("문서", "자기 자신의 자리");
        // 파일이 아니어도(폴더) 이미 있는 것이다.
        std::fs::create_dir(t.dir.path().join(format!("폴더.{ext}"))).unwrap();
        refused("폴더", "폴더");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(t.dir.path().join("없음"), t.dir.path().join(format!("끊긴.{ext}"))).unwrap();
            refused("끊긴", "끊어진 링크");
            std::os::unix::fs::symlink(&there, t.dir.path().join(format!("이은.{ext}"))).unwrap();
            refused("이은", "다른 파일을 가리키는 링크");
        }
        // 비어 있으면 붙여서 저장한다. 확장자까지 적은 이름은 대화 상자가 물었으니 덮는다.
        assert_eq!(t.m.save_as(&id, &t.dir.path().join("새 이름")).unwrap().name, format!("새 이름.{ext}"));
        assert_eq!(t.m.save_as(&id, &there).unwrap().name, format!("보고서.{ext}"));
        assert_ne!(std::fs::read(&there).unwrap(), "남의 파일".as_bytes(), "{ext}");
    }
}

#[test]
fn save_as_failure_keeps_location_and_state() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    // 없는 폴더에는 저장하지 못한다. 문서의 자리와 상태는 그대로.
    let err = t.m.save_as(&id, &t.dir.path().join("없는 폴더").join("b.hwp")).unwrap_err();
    assert_eq!(err, ErrorCode::WriteFailed);
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("고침{FIRST}"));
}

#[test]
fn first_save_archives_original() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    assert!(!original_kept(&t.m, &id));
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert!(original_kept(&t.m, &id));
    assert_eq!(std::fs::read(history(t.data.path()).join("original")).unwrap(), original());
    // 두 번째 저장은 원본 보관을 바꾸지 않는다.
    t.insert(&id, 0, 0, "또");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(std::fs::read(history(t.data.path()).join("original")).unwrap(), original());

    // 다시 시작(새 관리자)해서 저장된 파일을 열어도 원본이 보관돼 있음을 안다.
    let clock = Arc::new(ManualClock::new(0));
    let m2 = DocManager::with_config(Arc::new(config(t.data.path(), &clock, Vec::new())));
    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    let s = m2.open_path(&path);
    ready(&m2, &s.doc_id);
    assert!(original_kept(&m2, &s.doc_id));
}

#[test]
fn revert_original_restores_bytes() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "하나");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    t.insert(&id, 0, 0, "둘");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let last = std::fs::read(&path).unwrap();

    let s = t.m.revert_original(&id).unwrap();
    assert_eq!(s.doc_id, id, "같은 문서 번호로 다시 연다");
    assert_eq!(std::fs::read(&path).unwrap(), original(), "파일 = 받은 원본");
    let kept: Vec<PathBuf> = std::fs::read_dir(history(t.data.path()))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("before-revert-"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(std::fs::read(&kept[0]).unwrap(), last, "되돌리기 전 파일을 보관");
    assert!(tmp_files(t.dir.path()).is_empty());

    let s = ready(&t.m, &id);
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, original_kept: true, .. }), "{s:?}");
    assert_eq!(t.m.text(&id, pos(0, 0), pos(0, FIRST.chars().count() as u32)).unwrap(), FIRST);
    // 되돌린 뒤에도 고치고 저장할 수 있다(디스크 지문이 새것이다).
    t.insert(&id, 0, 0, "셋");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("셋{FIRST}"));
}

#[test]
fn revert_without_original_is_refused() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    assert_eq!(t.m.revert_original(&id).unwrap_err(), ErrorCode::NoOriginal);
    // 아무것도 바뀌지 않았고 문서는 그대로 쓸 수 있다.
    assert_eq!(std::fs::read(&path).unwrap(), original());
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
}

#[test]
fn close_flushes_pending_save() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    // 조용한 시간 전에 닫는다. 탭은 바로 사라진다.
    t.m.close(&id).unwrap();
    assert_eq!(t.m.status(&id), Err(ErrorCode::UnknownDoc));
    t.m.join_closed_for_test();
    assert_eq!(file_text(&path)[0], format!("고침{FIRST}"));
    assert!(tmp_files(t.dir.path()).is_empty());
    assert_eq!(t.m.worker_count(), 0);
}

#[test]
fn close_while_composing_discards_temp_text() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "가");
    t.m.compose(&id, pos(0, 1), "나".into()).unwrap();
    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    assert_eq!(file_text(&path)[0], format!("가{FIRST}"), "조합 전 편집만 저장");
}

#[test]
fn flush_all_waits() {
    let t = env();
    let a = t.copy("a.hwp");
    let b = t.copy("b.hwp");
    let ia = t.open(&a);
    let ib = t.open(&b);
    t.insert(&ia, 0, 0, "에이");
    t.insert(&ib, 0, 0, "비");
    t.m.compose(&ib, pos(0, 0), "조".into()).unwrap();
    assert!(t.m.flush_all(Duration::from_secs(30)));
    assert_eq!(save_state(&t.m, &ia), SaveState::Saved);
    assert_eq!(save_state(&t.m, &ib), SaveState::Saved);
    assert_eq!(file_text(&a)[0], format!("에이{FIRST}"));
    assert_eq!(file_text(&b)[0], format!("비{FIRST}"));
}

#[test]
fn reopen_during_close_waits_for_flush() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    t.m.close(&id).unwrap();
    let s = t.m.open_path(&path);
    assert_ne!(s.doc_id, id);
    let id2 = s.doc_id;
    ready(&t.m, &id2);
    let want = format!("고침{FIRST}");
    assert_eq!(t.m.text(&id2, pos(0, 0), pos(0, want.chars().count() as u32)).unwrap(), want);
    t.insert(&id2, 0, 0, "또");
    assert_eq!(t.quiet_save(&id2), SaveState::Saved, "CHANGED_ON_DISK가 아니다");
    assert_eq!(file_text(&path)[0], format!("또{want}"));
    t.m.join_closed_for_test();
}

#[test]
fn save_through_symlink_keeps_symlink() {
    let t = env();
    let real = t.copy("real.hwp");
    let link = t.dir.path().join("link.hwp");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let id = t.open(&link);
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "링크는 링크로 남는다");
    assert_eq!(file_text(&real)[0], format!("고침{FIRST}"));
    let again = t.m.open_path(&real);
    assert!(again.existing, "실제 경로로 열면 같은 탭");
    assert_eq!(again.doc_id, id);
}

#[test]
fn scheduler_sleeps_when_clean() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    assert!(t.m.wait_scheduler_idle_for_test(LONG), "고친 문서가 없으면 잠든다");
    let wakeups = t.m.scheduler_wakeups_for_test();
    t.clock.advance(10_000);
    std::thread::sleep(SHORT);
    assert_eq!(t.m.exports_requested_for_test(), 0, "고친 문서가 없으면 내보내기를 청하지 않는다");
    assert_eq!(t.m.scheduler_wakeups_for_test(), wakeups, "주기적으로 깨지 않는다");

    // 한 번 저장한 뒤에도 다시 잠든다.
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert!(t.m.wait_scheduler_idle_for_test(LONG));
    let wakeups = t.m.scheduler_wakeups_for_test();
    t.clock.advance(10_000);
    std::thread::sleep(SHORT);
    assert_eq!(t.m.exports_requested_for_test(), 1);
    assert_eq!(t.m.scheduler_wakeups_for_test(), wakeups);
}

// ---------- 더한 시험 ----------

/// 저장 중에 고친 것이 있으면 저장이 끝나도 "저장됨"이 아니다. 저장이 화면 명령을 막지 않는다.
#[test]
fn edit_during_save_stays_pending() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "하나");
    // 검증 자리를 붙잡아 저장 스레드를 검증 앞에 세운다.
    let slot = VERIFY_SLOT.lock().unwrap_or_else(|e| e.into_inner());
    t.clock.advance(QUIET + 10);
    t.m.save_tick_for_test();
    let deadline = std::time::Instant::now() + LONG;
    while save_state(&t.m, &id) != SaveState::Saving {
        assert!(std::time::Instant::now() < deadline, "저장 중이 되어야 한다");
        std::thread::yield_now();
    }
    // 저장 중에도 편집·질의는 바로 된다(작업 스레드는 저장을 기다리지 않는다).
    t.insert(&id, 0, 0, "둘");
    assert!(t.m.render_svg(&id, 0).is_ok());
    assert_eq!(save_state(&t.m, &id), SaveState::Saving);
    drop(slot);
    assert_eq!(t.m.wait_idle_for_test(&id, LONG).unwrap(), SaveState::Pending, "더 고친 것이 남았다");
    assert_eq!(file_text(&path)[0], format!("하나{FIRST}"));
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("둘하나{FIRST}"));
}

#[test]
fn save_now_saves_without_waiting_for_quiet() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    assert_eq!(t.m.save_now(&id).unwrap(), SaveState::Saved, "고친 것이 없으면 할 일 없음");
    assert_eq!(std::fs::read(&path).unwrap(), original());
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.m.save_now(&id).unwrap(), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("고침{FIRST}"));
}

#[test]
fn archive_failure_writes_nothing() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    // 보관함 자리(history)를 파일로 막아 둔다.
    std::fs::write(t.data.path().join("history"), b"x").unwrap();
    t.insert(&id, 0, 0, "고침");
    assert_eq!(t.quiet_save(&id), SaveState::Problem { reason: SaveReason::ArchiveFailed });
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert!(tmp_files(t.dir.path()).is_empty());
}

// ---------- 지금 저장(doc_flush, T18a) ----------

/// flush는 조용한 시간을 기다리지 않고 바로 저장한다(시계를 움직이지 않는다).
#[test]
fn flush_saves_without_waiting_quiet() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "지금 ");
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    let s = t.m.flush(&id, LONG).unwrap();
    assert_eq!(s.doc_id, id);
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, .. }), "{s:?}");
    assert_eq!(file_text(&path)[0], format!("지금 {FIRST}"));
    assert!(tmp_files(t.dir.path()).is_empty());
}

/// 읽기 전용 자리: 저장할 곳 필요를 답하고 파일은 그대로. 같은 수정 번호에서 다시 불러도 다시 해 보지 않는다.
#[test]
fn flush_reports_needs_location() {
    use std::os::unix::fs::PermissionsExt;
    let t = env();
    let path = t.copy("ro.hwp");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침");
    let want = SaveState::NeedsLocation { reason: SaveReason::ReadOnly };
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { save, .. } if save == want), "{s:?}");
    assert_eq!(std::fs::read(&path).unwrap(), original());
    let n = t.m.exports_requested_for_test();
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { save, .. } if save == want), "{s:?}");
    assert_eq!(t.m.exports_requested_for_test(), n, "일정 스레드도 다시 청하지 않는다");
    assert_eq!(std::fs::read(&path).unwrap(), original());
}

#[test]
fn flush_clean_doc_returns_at_once() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, revision: 0, .. }), "{s:?}");
    assert_eq!(std::fs::read(&path).unwrap(), original(), "고친 것이 없으면 쓰지 않는다");
    assert!(!original_kept(&t.m, &id), "보관도 하지 않는다");
}

#[test]
fn flush_unknown_doc() {
    let t = env();
    assert_eq!(t.m.flush("d999", LONG).unwrap_err(), ErrorCode::UnknownDoc);
}

/// 보기 전용(첫 고침에서 보기만으로 바뀐 hwpx)·여는 중·열지 못한 문서는 지금 요약을 바로 준다.
#[test]
fn flush_view_only_doc_returns_status() {
    let t = env();
    let p = t.dir.path().join("x.hwpx");
    std::fs::write(&p, all_locked_hwpx_fixture()).unwrap();
    let id = t.open(&p);
    assert_eq!(t.m.edit(&id, vec![EditCmd::SplitParagraph { at: pos(0, 0) }]).unwrap_err(), ErrorCode::NotEditable);
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(
        matches!(&s.status, DocStatus::Ready { editable, save: SaveState::Saved, .. } if !editable.editable),
        "{s:?}"
    );

    let bad = t.dir.path().join("garbage.hwp");
    std::fs::write(&bad, b"hello").unwrap();
    let id = t.m.open_path(&bad).doc_id;
    t.m.wait_settled(&id, LONG).unwrap();
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Failed { .. }), "{s:?}");
}

/// 조합 중이면 저장하지 못한 채 기다리지 않고 지금 상태(고치는 중)를 답한다.
#[test]
fn flush_while_composing_returns_pending_at_once() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "가");
    t.m.compose(&id, pos(0, 1), "나".into()).unwrap();
    let started = std::time::Instant::now();
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(started.elapsed() < LONG / 2, "한도까지 기다리지 않는다");
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Pending, .. }), "{s:?}");
    assert_eq!(std::fs::read(&path).unwrap(), original());
}

/// flush가 저장됨을 답한 뒤 닫고 다시 열면 고친 글이 있다.
#[test]
fn flush_then_close_keeps_text() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "남김 ");
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, .. }), "{s:?}");
    t.m.close(&id).unwrap();
    t.m.join_closed_for_test();
    let id2 = t.open(&path);
    let want = format!("남김 {FIRST}");
    assert_eq!(t.m.text(&id2, pos(0, 0), pos(0, want.chars().count() as u32)).unwrap(), want);
}

/// 저장 중(검증 앞에 붙잡힘)에 flush를 부르면 그 저장이 끝나기를 기다린다. 한도가 지나면 그때 상태를 준다.
#[test]
fn flush_waits_for_save_in_flight_and_honours_timeout() {
    let t = env();
    let path = t.copy("a.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "하나");
    let slot = VERIFY_SLOT.lock().unwrap_or_else(|e| e.into_inner());
    let s = t.m.flush(&id, SHORT).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saving, .. }), "한도가 지나면 저장 중: {s:?}");
    drop(slot);
    let s = t.m.flush(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { save: SaveState::Saved, .. }), "{s:?}");
    assert_eq!(file_text(&path)[0], format!("하나{FIRST}"));
}

/// 끝내기 전 확인용: 준비된 문서 가운데 저장할 곳 필요·문제인 것만.
#[test]
fn at_risk_lists_attention_docs() {
    use std::os::unix::fs::PermissionsExt;
    let t = env();
    let ok = t.copy("ok.hwp");
    let ro = t.copy("ro.hwp");
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o444)).unwrap();
    let a = t.open(&ok);
    let b = t.open(&ro);
    assert!(t.m.at_risk().is_empty());
    t.insert(&a, 0, 0, "가");
    t.insert(&b, 0, 0, "나");
    assert!(t.m.at_risk().is_empty(), "고치는 중은 위험으로 치지 않는다(끝내기가 먼저 저장한다)");
    assert!(t.m.flush_all(LONG));
    let risky = t.m.at_risk();
    assert_eq!(risky.len(), 1, "{risky:?}");
    assert_eq!(risky[0].doc_id, b);
    assert_eq!(risky[0].name, "ro.hwp");
}

// ---------- hwpx(T10b) ----------

/// hwpx를 문서 관리자로 열어 고치면 자동 저장이 원본 보존 병합으로 쓰고, 다시 열면 고친 글이 보인다.
/// 잠긴 문단을 고치면 `PART_LOCKED`이고 문서·파일·저장 상태는 그대로다.
#[test]
fn hwpx_autosave_is_preserved_merge_and_locked_unit_is_refused() {
    use bitgeul_core::preserve::hwpx::{section_prefix, top_units};

    let t = env();
    let o = locked_hwpx_fixture();
    let path = t.dir.path().join("a.hwpx");
    std::fs::write(&path, &o).unwrap();
    let id = t.open(&path);
    match t.m.status(&id).unwrap().status {
        DocStatus::Ready { editable, .. } => assert!(editable.editable, "hwpx는 고칠 수 있다"),
        other => panic!("{other:?}"),
    }
    // 잠긴 문단 1.
    let locked = vec![EditCmd::InsertText { at: pos(1, 0), text: "가".into() }];
    assert_eq!(t.m.edit(&id, locked.clone()).unwrap_err(), ErrorCode::PartLocked);
    assert_eq!(save_state(&t.m, &id), SaveState::Saved, "거절된 고침은 저장할 것을 만들지 않는다");
    assert_eq!(t.m.wait_saved(&id, SHORT).unwrap(), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), o, "파일 그대로");

    t.insert(&id, 2, 0, "고침 ");
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let saved = std::fs::read(&path).unwrap();
    assert_ne!(saved, o);
    assert!(file_text(&path)[2].starts_with("고침 "), "다시 열면 고친 글");
    // 보존 병합: 고친 문단 2 말고는 O 단위 그대로(잠긴 문단 1 포함), 머리 정보도 O 것.
    let xml = |b: &[u8], name: &str| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
        s
    };
    assert_eq!(xml(&saved, "Contents/header.xml"), xml(&o, "Contents/header.xml"));
    let (ox, sx) = (xml(&o, "Contents/section0.xml"), xml(&saved, "Contents/section0.xml"));
    let pfx = section_prefix(&ox).unwrap();
    let (ou, su) = (top_units(&ox, &pfx).unwrap(), top_units(&sx, &pfx).unwrap());
    assert_eq!(ou.len(), su.len());
    for (i, (a, b)) in ou.iter().zip(&su).enumerate() {
        if i != 2 {
            assert_eq!(ox[a.clone()], sx[b.clone()], "단위 {i}");
        }
    }
    // 저장 뒤에도 잠긴 문단은 거절하고 파일은 그대로.
    assert_eq!(t.m.edit(&id, locked).unwrap_err(), ErrorCode::PartLocked);
    assert_eq!(t.m.wait_saved(&id, SHORT).unwrap(), SaveState::Saved);
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

// ---------- 사본으로 저장 ----------

/// 고친 것이 없는 사본은 받은 파일과 바이트까지 같고, 원본 문서의 자리·이름·상태·보관은 그대로다.
#[test]
fn save_copy_of_untouched_document_is_byte_identical_and_leaves_the_document_alone() {
    for (ext, bytes) in
        [("hwp", original().to_vec()), ("hwpx", hwpx_fixture(1)), ("md", md_sample()), ("odt", odt_sample())]
    {
        let t = env();
        let path = t.dir.path().join(format!("문서.{ext}"));
        std::fs::write(&path, &bytes).unwrap();
        let id = t.open(&path);
        let before = t.m.status(&id).unwrap();
        let target = t.dir.path().join(format!("문서 (사본).{ext}"));
        let made = t.m.save_copy(&id, &target).unwrap();
        assert_eq!(made.name, format!("문서 (사본).{ext}"), "{ext}");
        assert_eq!(std::fs::read(&target).unwrap(), bytes, "{ext}: 바이트까지 같다");
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{ext}");
        assert!(tmp_files(t.dir.path()).is_empty(), "{ext}");
        let after = t.m.status(&id).unwrap();
        assert_eq!(after.name, before.name, "{ext}");
        assert_eq!(format!("{:?}", after.status), format!("{:?}", before.status), "{ext}");
        assert!(!t.data.path().join("history").exists(), "{ext}: 사본은 보관함을 만들지 않는다");

        let opened = t.m.open_copy(made.copy).unwrap();
        assert!(!opened.existing && opened.doc_id != id, "{ext}");
        std::fs::remove_file(&target).unwrap();
        assert_eq!(t.m.open_copy(made.copy).map(|_| ()), Err(ErrorCode::NotFound), "{ext}");
        assert_eq!(t.m.open_copy(made.copy + 1).map(|_| ()), Err(ErrorCode::NotFound), "{ext}");
    }
}

/// 저장하기 전의 고침도 사본에 담기고, 원본 파일은 그때 그대로이며 원본의 자동 저장은 하던 대로 간다.
#[test]
fn save_copy_takes_unsaved_edits_without_saving_the_original() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침 ");
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    let target = t.dir.path().join("사본.hwp");
    t.m.save_copy(&id, &target).unwrap();
    assert_eq!(file_text(&target)[0], format!("고침 {FIRST}"));
    assert_eq!(std::fs::read(&path).unwrap(), original(), "원본은 아직 그대로");
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("고침 {FIRST}"));
    // 저장한 뒤의 사본은 저장한 파일과 같다.
    let again = t.dir.path().join("사본2.hwp");
    t.m.save_copy(&id, &again).unwrap();
    assert_eq!(std::fs::read(&again).unwrap(), std::fs::read(&path).unwrap());
    // 있던 파일(대화 상자가 덮어쓰기를 물었다)은 바꿔 쓴다.
    std::fs::write(&again, "옛 사본").unwrap();
    t.m.save_copy(&id, &again).unwrap();
    assert_eq!(std::fs::read(&again).unwrap(), std::fs::read(&path).unwrap());
}

#[test]
fn save_copy_says_refusal_and_reports_the_name_it_made() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "고침 ");
    let target = t.dir.path().join("사본.hwp");
    t.m.force_verify_failure_for_test(&id).unwrap();
    assert_eq!(t.m.save_copy(&id, &target).map(|_| ()), Err(ErrorCode::SaveRefused), "쓰기 실패로 말하지 않는다");
    assert!(!target.exists());
    assert!(tmp_files(t.dir.path()).is_empty());
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    t.m.clear_verify_failure_for_test(&id).unwrap();

    let doc = t.dir.path().join("새.hwpx");
    std::fs::write(&doc, hwpx_fixture(1)).unwrap();
    let other = t.open(&doc);
    let old = t.dir.path().join("옛.hwp");
    std::fs::write(&old, "옛 파일").unwrap();
    let made = t.m.save_copy(&other, &old).unwrap();
    assert_eq!(made.name, "옛.hwp.hwpx");
    assert_eq!(std::fs::read(&old).unwrap(), "옛 파일".as_bytes(), "고른 파일은 그대로");
}

#[test]
fn save_copy_never_writes_over_an_open_document_or_an_unasked_name() {
    let t = env();
    let path = t.copy("문서.hwp");
    let other = t.copy("다른.hwp");
    let id = t.open(&path);
    t.open(&other);
    let link = t.dir.path().join("하드.hwp");
    std::fs::hard_link(&path, &link).unwrap();
    std::fs::write(t.dir.path().join("보고서.hwp"), "남의 파일").unwrap();
    t.insert(&id, 0, 0, "고침 ");
    for name in ["문서.hwp", "다른.hwp", "하드.hwp", "보고서"] {
        assert_eq!(t.m.save_copy(&id, &t.dir.path().join(name)).map(|_| ()), Err(ErrorCode::NameTaken), "{name}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert_eq!(std::fs::read(&other).unwrap(), original());
    assert_eq!(std::fs::read(t.dir.path().join("보고서.hwp")).unwrap(), "남의 파일".as_bytes());
    assert!(tmp_files(t.dir.path()).is_empty());
}

// ---------- 다른 형식으로 저장 ----------

/// 살펴보는 동안에는 파일을 쓰지 않고, 저장하면 저장하지 않은 고침까지 담긴 다른 형식의 새 파일이 생긴다. 원본 문서는 그대로다.
#[test]
fn convert_shows_first_and_then_writes_a_new_file() {
    for (ext, to, bytes) in [("hwp", "hwpx", hwp_fixture(2)), ("hwpx", "hwp", hwpx_fixture(2))] {
        let t = env();
        let path = t.dir.path().join(format!("문서.{ext}"));
        std::fs::write(&path, &bytes).unwrap();
        let id = t.open(&path);
        t.insert(&id, 0, 0, "고침 ");
        let r = t.m.convert(&id, None).unwrap();
        assert_eq!((r.name.as_str(), serde_json::to_value(r.to).unwrap()), (format!("문서.{to}").as_str(), to.into()));
        assert_eq!(r.notes, []);
        assert_eq!(t.m.convert_hint(&id, r.ticket).unwrap(), (format!("문서.{to}"), Some(std::fs::canonicalize(t.dir.path()).unwrap())));
        assert_eq!(std::fs::read_dir(t.dir.path()).unwrap().count(), 1, "{ext}: 아직 쓰지 않았다");
        let target = t.dir.path().join(format!("문서.{to}"));
        let made = t.m.save_converted(&id, r.ticket, &target).unwrap();
        assert_eq!(made.name, format!("문서.{to}"));
        assert_eq!(file_text(&target)[0], format!("고침 {FIRST}"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{ext}: 원본");
        assert_eq!(save_state(&t.m, &id), SaveState::Pending);
        assert_eq!(t.m.status(&id).unwrap().name, format!("문서.{ext}"));
        // 한 번 쓴 번호는 다시 쓰지 못한다.
        assert_eq!(t.m.save_converted(&id, r.ticket, &target).map(|_| ()), Err(ErrorCode::ConvertStale));
        let opened = t.m.open_copy(made.copy).unwrap();
        ready(&t.m, &opened.doc_id);
        assert!(!opened.existing && opened.doc_id != id);
    }
}

/// 살펴본 뒤 고쳤으면 쓰지 않는다. 다른 문서의 번호로도 쓰지 못한다. 있는 파일과 열어 둔 파일의 규칙은 사본 저장과 같다.
#[test]
fn a_stale_conversion_is_not_written() {
    let t = env();
    let id = t.open(&t.copy("문서.hwp"));
    let other = t.open(&t.copy("다른.hwp"));
    let target = t.dir.path().join("바꾼 것.hwpx");
    let save = |id: &str, ticket: u32, p: &Path| t.m.save_converted(id, ticket, p).map(|c| c.name);
    let old = t.m.convert(&id, None).unwrap().ticket;
    assert_eq!(save(&other, old, &target), Err(ErrorCode::ConvertStale));
    t.insert(&id, 0, 0, "고침 ");
    assert_eq!(save(&id, old, &target), Err(ErrorCode::ConvertStale));
    let now = t.m.convert(&id, None).unwrap().ticket;
    assert_eq!(save(&id, old, &target), Err(ErrorCode::ConvertStale));
    // 확장자를 붙인 이름은 물은 적이 없다.
    std::fs::write(&target, "남의 파일").unwrap();
    assert_eq!(save(&id, now, &t.dir.path().join("바꾼 것")), Err(ErrorCode::NameTaken));
    assert_eq!(save(&id, now, &t.dir.path().join("없는 폴더/가.hwpx")), Err(ErrorCode::WriteFailed));
    assert!(tmp_files(t.dir.path()).is_empty());
    assert_eq!(std::fs::read(&target).unwrap(), "남의 파일".as_bytes());
    // 거절된 뒤에도 바꿔 둔 것은 남아 있다. 대화 상자가 덮어쓰기를 물은 이름에는 쓴다.
    assert_eq!(save(&id, now, &target).as_deref(), Ok("바꾼 것.hwpx"));
    assert_eq!(file_text(&target)[0], format!("고침 {FIRST}"));
    // 원본과 이름이 같아도 확장자는 바꾼 형식의 것이다.
    let again = t.m.convert(&id, None).unwrap().ticket;
    assert_eq!(save(&id, again, &t.dir.path().join("문서.hwp")).as_deref(), Ok("문서.hwp.hwpx"));
    let last = t.m.convert(&id, None).unwrap().ticket;
    t.m.close(&id).unwrap();
    assert_eq!(save(&id, last, &target), Err(ErrorCode::UnknownDoc));
}

/// 바뀐 파일을 다시 불러오거나 예전 모습으로 돌아가면 문서 번호는 같고 수정 번호는 처음부터 다시 간다. 그 앞에 바꿔 둔 것은 옛 내용이니 쓰지 않는다.
#[test]
fn a_conversion_from_before_a_reopening_is_stale() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let target = t.dir.path().join("바꾼 것.hwpx");
    let save = |ticket: u32| t.m.save_converted(&id, ticket, &target).map(|c| c.name);

    let old = t.m.convert(&id, None).unwrap().ticket;
    std::fs::write(&path, hwp_fixture(1)).unwrap();
    t.m.reload(&id).unwrap();
    ready(&t.m, &id);
    assert_eq!(save(old), Err(ErrorCode::ConvertStale), "불러온 뒤");
    assert!(!target.exists());

    t.insert(&id, 0, 0, "하나 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let was = t.m.history_list(&id).unwrap().entries.iter().map(|e| e.version).min().unwrap();
    t.insert(&id, 0, 0, "둘 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    let old = t.m.convert(&id, None).unwrap().ticket;
    t.m.history_restore(&id, was).unwrap();
    ready(&t.m, &id);
    assert_eq!(save(old), Err(ErrorCode::ConvertStale), "되살린 뒤");
    assert!(!target.exists());
    let now = t.m.convert(&id, None).unwrap().ticket;
    assert_eq!(save(now).as_deref(), Ok("바꾼 것.hwpx"));
}

/// 새 문서도 된다. 마크다운과 odt는 hwpx로만 간다(`convert_out.rs`).
#[test]
fn convert_takes_new_documents_and_the_ways_we_know() {
    let t = env();
    let new = t.m.new_doc(DocFormat::Hwpx).unwrap();
    ready(&t.m, &new.doc_id);
    let r = t.m.convert(&new.doc_id, None).unwrap();
    assert!(r.name.ends_with(".hwp"), "{}", r.name);
    let target = t.dir.path().join(&r.name);
    t.m.save_converted(&new.doc_id, r.ticket, &target).unwrap();
    assert_eq!(file_text(&target), [""]);
    for (name, bytes) in [("가.md", md_sample()), ("나.odt", odt_sample())] {
        let path = t.dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let id = t.open(&path);
        assert_eq!(t.m.convert(&id, Some(DocFormat::Hwp)).map(|_| ()), Err(ErrorCode::NotEditable), "{name}");
        assert_eq!(t.m.convert(&id, None).unwrap().to, DocFormat::Hwpx, "{name}");
    }
}

/// 병합·검증이 거절한 문서는 바꾸지도 않는다.
#[test]
fn convert_says_refusal() {
    let t = env();
    let id = t.open(&t.copy("문서.hwp"));
    t.insert(&id, 0, 0, "고침 ");
    t.m.force_verify_failure_for_test(&id).unwrap();
    assert_eq!(t.m.convert(&id, None).map(|_| ()), Err(ErrorCode::SaveRefused));
}

// ---------- 최근 문서 ----------

/// 읽어 연 문서와 다른 곳에 저장한 파일만 적는다. 새 문서·열지 못한 파일·사본은 적지 않는다.
#[test]
fn recent_documents_follow_what_was_opened() {
    use bitgeul_core::recent;
    let t = env();
    let names = || recent::list(t.data.path()).items.into_iter().map(|i| i.name).collect::<Vec<_>>();
    let path = t.copy("가.hwp");
    let other = t.copy("나.hwp");
    let id = t.open(&path);
    t.open(&other);
    assert_eq!(names(), ["나.hwp", "가.hwp"]);
    t.clock.advance(5);
    assert!(t.m.open_path(&path).existing, "이미 연 것을 다시 열면 앞으로 온다");
    assert_eq!(names(), ["가.hwp", "나.hwp"]);

    let broken = t.dir.path().join("깨짐.hwp");
    std::fs::write(&broken, b"not a document").unwrap();
    let s = t.m.open_path(&broken);
    assert!(matches!(t.m.wait_settled(&s.doc_id, LONG).unwrap().status, DocStatus::Failed { .. }));
    let new = t.m.new_doc(DocFormat::Hwpx).unwrap();
    ready(&t.m, &new.doc_id);
    t.m.save_copy(&id, &t.dir.path().join("사본.hwp")).unwrap();
    assert_eq!(names(), ["가.hwp", "나.hwp"]);

    t.m.save_as(&id, &t.dir.path().join("다.hwp")).unwrap();
    assert_eq!(names()[0], "다.hwp");
}

// ---------- 바깥에서 바뀐 파일 ----------

/// `doc_outside`가 화면에 주는 답.
fn seen_outside(m: &DocManager, id: &str) -> serde_json::Value {
    serde_json::to_value(m.outside_change(id).unwrap()).unwrap()
}

/// 우리가 저장한 것은 바깥 변경이 아니고, 남이 바꾸면 알린다. 고친 것이 없으면 다시 읽고, 있으면 읽지도 덮지도 않는다.
#[test]
fn outside_changes_are_seen_and_reloaded_only_without_unsaved_edits() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let outside = |t: &Env| seen_outside(&t.m, &id)["change"].as_str().unwrap().to_string();
    assert_eq!(outside(&t), "same");
    t.insert(&id, 0, 0, "내 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(outside(&t), "same", "자기가 저장한 것");
    // 내용이 같은 다시 쓰기(시각만 바뀜)도 아니다.
    let same = std::fs::read(&path).unwrap();
    std::fs::write(&path, &same).unwrap();
    assert_eq!(outside(&t), "same");

    std::fs::write(&path, original()).unwrap();
    assert_eq!(outside(&t), "changed");
    t.m.reload(&id).unwrap();
    ready(&t.m, &id);
    assert_eq!(outside(&t), "same");
    let again = t.dir.path().join("사본.hwp");
    t.m.save_copy(&id, &again).unwrap();
    assert_eq!(std::fs::read(&again).unwrap(), original(), "바뀐 파일을 읽었다");
    // 다시 읽은 뒤의 고침은 저장된다.
    t.insert(&id, 0, 0, "또 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);

    t.insert(&id, 0, 0, "안 저장 ");
    std::fs::write(&path, original()).unwrap();
    assert_eq!(outside(&t), "edited");
    assert_eq!(t.m.reload(&id).map(|_| ()), Err(ErrorCode::RestoreBlocked));
    assert_eq!(t.quiet_save(&id), SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk });
    assert_eq!(std::fs::read(&path).unwrap(), original(), "덮어쓰지 않는다");
    assert_eq!(outside(&t), "edited");
}

/// 읽어서 견준 것만 `same`이다. 지웠거나 바꾼 뒤 지운 파일은 까닭과 함께 `unread`이고, 갈아 끼운 파일은 바뀐 것이다.
#[test]
fn an_outside_file_that_cannot_be_read_is_never_called_the_same() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let seen = || seen_outside(&t.m, &id);
    let gone = || serde_json::json!({ "change": "unread", "error": CmdError::new(ErrorCode::NotFound) });
    let changed = hwp_fixture(3);

    std::fs::remove_file(&path).unwrap();
    assert_eq!(seen(), gone(), "지움");
    std::fs::write(&path, original()).unwrap();
    assert_eq!(seen(), serde_json::json!({ "change": "same" }), "같은 것을 도로 둠");

    std::fs::write(&path, &changed).unwrap();
    assert_eq!(seen()["change"], "changed");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(seen(), gone(), "바꾼 뒤 지움");
    assert_eq!(t.m.reload(&id).map(|_| ()), Err(ErrorCode::NotFound));

    // 다른 프로그램의 저장처럼 새 파일을 만들어 이름을 바꿔 끼운다.
    let next = t.dir.path().join("다음");
    std::fs::write(&next, &changed).unwrap();
    std::fs::rename(&next, &path).unwrap();
    let swapped = seen();
    assert_eq!(swapped["change"], "changed", "갈아 끼움");
    assert_eq!(seen(), swapped, "같은 내용이면 번호도 같다");

    // 그 자리에 폴더가 생겼다.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(seen()["change"], "unread");
    std::fs::remove_dir(&path).unwrap();

    std::fs::write(&path, &changed).unwrap();
    t.insert(&id, 0, 0, "안 저장 ");
    assert_eq!(seen()["change"], "edited");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(seen(), gone(), "고침이 있어도 읽지 못한 것이 먼저다");
}

/// 읽기 권한을 뺀 파일도 `same`이 아니다. root로 돌면 읽는 스레드의 파일 권한만 다른 사용자로 낮춰서 본다.
#[cfg(target_os = "linux")]
#[test]
fn an_outside_file_without_read_permission_is_not_called_the_same() {
    use std::os::unix::fs::PermissionsExt;
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let mode = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    mode(t.dir.path(), 0o755);
    mode(&path, 0o644);
    let seen = || {
        std::thread::scope(|s| {
            s.spawn(|| {
                // SAFETY: 이 스레드(와 여기서 띄우는 스레드)의 파일 권한만 바뀐다. root가 아니면 아무 일도 없다.
                unsafe { libc::setfsuid(65_534) };
                seen_outside(&t.m, &id)
            })
            .join()
            .unwrap()
        })
    };
    assert_eq!(seen()["change"], "same", "읽을 수 있을 때");
    mode(&path, 0o000);
    assert_eq!(seen(), serde_json::json!({ "change": "unread", "error": CmdError::new(ErrorCode::ReadFailed) }));
    mode(&path, 0o644);
    assert_eq!(seen()["change"], "same");
}

/// 저장이 도는 동안에는 견주지 못한다: 바뀌었든 아니든 `busy`이고, 끝나면 사실을 답한다.
#[test]
fn outside_is_busy_while_a_save_is_in_flight() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "내 ");
    let latch = t.m.block_worker_for_test(&id).unwrap();
    t.clock.advance(QUIET + 10);
    // 저장을 청했고(작업 스레드가 아직 내보내지 못했다) 화면의 상태는 고치는 중이다.
    t.m.save_tick_for_test();
    assert_eq!(t.m.exports_requested_for_test(), 1);
    assert_eq!(save_state(&t.m, &id), SaveState::Pending);
    assert_eq!(seen_outside(&t.m, &id), serde_json::json!({ "change": "busy" }));
    std::fs::write(&path, hwp_fixture(3)).unwrap();
    assert_eq!(seen_outside(&t.m, &id), serde_json::json!({ "change": "busy" }));
    latch.release();
    assert_eq!(t.m.wait_saved(&id, LONG).unwrap(), SaveState::NeedsLocation { reason: SaveReason::ChangedOnDisk });
    assert_eq!(seen_outside(&t.m, &id)["change"], "edited");
}

/// 답이 없는 드라이브: 한도까지만 기다리고 읽지 못했다고 한다. 그 읽기가 붙들려 있는 동안은 곧바로 그렇게 답하고, 풀리면 다시 본다.
#[test]
fn an_outside_read_gives_up_at_its_limit_and_recovers() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let unread = serde_json::json!({ "change": "unread", "error": CmdError::new(ErrorCode::ReadFailed) });
    t.m.slow_reload_for_test(Duration::from_millis(1_500), Duration::from_millis(50));
    assert_eq!(seen_outside(&t.m, &id), unread);
    let asked = std::time::Instant::now();
    assert_eq!(seen_outside(&t.m, &id), unread, "붙들린 읽기가 남아 있으면 곧바로");
    assert!(asked.elapsed() < Duration::from_millis(1_000), "또 기다리지 않는다");
    // 드라이브가 돌아와 그 읽기가 끝나면 다시 읽는다(한도가 짧아 붐비는 기계에서는 몇 번 놓칠 수 있다).
    while seen_outside(&t.m, &id)["change"] != "same" {
        assert!(asked.elapsed() < LONG, "풀린 뒤에는 다시 본다");
        std::thread::sleep(Duration::from_millis(20));
    }
    t.m.slow_reload_for_test(Duration::ZERO, LONG);
    t.insert(&id, 0, 0, "고침 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
}

/// 새 파일이 열리지 않으면 지금 문서를 그대로 둔다. 파일이 온전해지면 다시 불러온다.
#[test]
fn reload_keeps_the_document_when_the_new_file_cannot_be_opened() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let half = original()[..original().len() / 3].to_vec();
    for (what, bytes) in [("반만 쓰인 파일", half), ("0바이트", Vec::new()), ("다른 것", b"not a document".to_vec())] {
        std::fs::write(&path, &bytes).unwrap();
        assert!(t.m.reload(&id).is_err(), "{what}");
        ready(&t.m, &id);
        let copy = t.dir.path().join("사본.hwp");
        t.m.save_copy(&id, &copy).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), original(), "{what}: 문서는 그대로");
    }
    std::fs::write(&path, original()).unwrap();
    t.m.reload(&id).unwrap();
    ready(&t.m, &id);
    t.insert(&id, 0, 0, "또 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
}

/// 내용은 같고 시각만 바뀐 파일은 저장한다.
#[test]
fn a_touched_file_with_the_same_content_is_saved_over() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000)).unwrap();
    drop(file);
    t.insert(&id, 0, 0, "고침 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    assert_eq!(file_text(&path)[0], format!("고침 {FIRST}"));
}

/// 새 파일을 확인하는 동안에는 편집만 거절한다(그리기는 된다): 그래서 그 사이 고쳐져 불러오기가 영영 막히는 일이 없다.
#[test]
fn reload_refuses_edits_but_still_draws_while_it_checks_the_new_file() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    t.insert(&id, 0, 0, "내 ");
    assert_eq!(t.quiet_save(&id), SaveState::Saved);
    std::fs::write(&path, original()).unwrap();

    let seen = Arc::new(std::sync::Mutex::new(None));
    let (out, doc) = (seen.clone(), id.clone());
    t.m.on_reload_gap_for_test(move |m| {
        let edit = m.edit(&doc, vec![EditCmd::InsertText { at: pos(0, 0), text: "늦은".into() }]);
        let undo = m.undo(&doc);
        *out.lock().unwrap() = Some((edit.map(|_| ()), undo.map(|_| ()), m.render_svg(&doc, 0).is_ok()));
    });
    t.m.reload(&id).unwrap();
    ready(&t.m, &id);
    let (edit, undo, drawn) = seen.lock().unwrap().take().unwrap();
    assert_eq!(edit, Err(ErrorCode::NotReady));
    assert_eq!(undo, Err(ErrorCode::NotReady));
    assert!(drawn, "그리기는 된다");
    t.insert(&id, 0, 0, "또 ");
}

#[test]
fn a_reload_pause_is_lifted_on_every_way_out() {
    let t = env();
    let path = t.copy("문서.hwp");
    let id = t.open(&path);
    let editable = |t: &Env, what: &str| {
        t.m.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: "가".into() }]).expect(what);
        t.m.undo(&id).expect(what);
        assert_eq!(t.quiet_save(&id), SaveState::Saved, "{what}");
    };
    // 열리지 않는 새 파일.
    std::fs::write(&path, b"broken").unwrap();
    assert!(t.m.reload(&id).is_err());
    std::fs::write(&path, original()).unwrap();
    // 저장이 바깥 내용을 덮지 않게, 열 때의 내용으로 둔 채 본다.
    editable(&t, "열리지 않음");

    // 확인 중의 패닉.
    t.m.on_reload_gap_for_test(|_| panic!("시험"));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.m.reload(&id))).is_err());
    editable(&t, "패닉");

    // 시간 초과.
    t.m.slow_reload_for_test(Duration::from_millis(500), Duration::from_millis(20));
    assert_eq!(t.m.reload(&id).map(|_| ()), Err(ErrorCode::ReadFailed));
    editable(&t, "시간 초과");

    // 확인 중에 닫기.
    let doc = id.clone();
    t.m.on_reload_gap_for_test(move |m| m.close(&doc).unwrap());
    t.m.slow_reload_for_test(Duration::ZERO, LONG);
    assert_eq!(t.m.reload(&id).map(|_| ()), Err(ErrorCode::UnknownDoc));
}
