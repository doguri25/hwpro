//! T8: 원자적 쓰기, 디스크 확인, 보관함. 시험은 `tempfile`로 만든 폴더만 쓴다.

use std::fs;
use std::path::{Path, PathBuf};

use bitgeul_core::archive::{archive_id, Archive};
use bitgeul_core::fsio::{
    check_place, stage, stamp, stamp_bytes, write_atomic, CommitError, StageError, WritePlace,
};
use bitgeul_core::protocol::ErrorCode;
use sha2::{Digest, Sha256};

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn no_tmp(dir: &Path) -> bool {
    !names(dir).iter().any(|n| n.ends_with(".tmp"))
}

#[cfg(unix)]
fn mode_of(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p).unwrap().permissions().mode() & 0o7777
}

#[cfg(unix)]
fn set_mode(p: &Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
}

#[cfg(unix)]
fn is_root() -> bool {
    // SAFETY: 인자 없는 호출.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(unix)]
#[test]
fn stage_commit_replaces_and_keeps_mode() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("문서.hwp");
    fs::write(&p, b"old").unwrap();
    set_mode(&p, 0o640);
    let before = stamp(&p).unwrap();
    let staged = stage(&p, b"new content").unwrap();
    assert_eq!(staged.read_back().unwrap(), b"new content");
    let st = staged.commit(Some(&before)).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"new content");
    assert_eq!(mode_of(&p), 0o640);
    assert!(no_tmp(dir.path()));
    assert_eq!(names(dir.path()), vec!["문서.hwp".to_string()]);
    // 돌려준 stamp는 지금 디스크와 같고, 방금 쓴 바이트의 해시다.
    assert_eq!(st, stamp(&p).unwrap());
    assert_eq!(st.sha256, sha(b"new content"));
    assert_eq!(st, stamp_bytes(&p, b"new content").unwrap());
}

#[test]
fn commit_without_expect_creates_missing_target_with_0644() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("새.hwp");
    let st = stage(&p, b"abc").unwrap().commit(None).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"abc");
    assert_eq!(st.size, 3);
    #[cfg(unix)]
    assert_eq!(mode_of(&p), 0o644);
    assert!(no_tmp(dir.path()));
}

#[test]
fn temp_name_follows_convention() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.hwp");
    fs::write(&p, b"x").unwrap();
    let staged = stage(&p, b"y").unwrap();
    let n = names(dir.path());
    let tmp = n.iter().find(|n| n.ends_with(".tmp")).unwrap();
    assert!(tmp.starts_with(&format!(".a.hwp.bitgeul-{}-", std::process::id())), "{tmp}");
    drop(staged);
}

#[test]
fn swap_refuses_when_disk_changed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.hwp");
    fs::write(&p, b"first").unwrap();
    let before = stamp(&p).unwrap();
    let staged = stage(&p, b"ours").unwrap();
    // 바깥에서 한 바이트 덧붙임.
    {
        use std::io::Write;
        let mut f = fs::OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(b"!").unwrap();
    }
    assert_eq!(staged.commit(Some(&before)).err(), Some(CommitError::ChangedOnDisk));
    assert_eq!(fs::read(&p).unwrap(), b"first!");
    assert!(no_tmp(dir.path()));
}

#[test]
fn swap_refuses_when_same_size_content_changed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.hwp");
    fs::write(&p, b"aaaa").unwrap();
    let before = stamp(&p).unwrap();
    let staged = stage(&p, b"ours").unwrap();
    fs::write(&p, b"bbbb").unwrap();
    // mtime이 우연히 같아도 해시가 다르면 거절.
    let mut forged = before.clone();
    forged.mtime_ns = stamp(&p).unwrap().mtime_ns;
    assert_eq!(staged.commit(Some(&forged)).err(), Some(CommitError::ChangedOnDisk));
    assert_eq!(fs::read(&p).unwrap(), b"bbbb");
}

#[test]
fn commit_reports_missing_target() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.hwp");
    fs::write(&p, b"first").unwrap();
    let before = stamp(&p).unwrap();
    let staged = stage(&p, b"ours").unwrap();
    fs::remove_file(&p).unwrap();
    assert_eq!(staged.commit(Some(&before)).err(), Some(CommitError::Missing));
    assert!(!p.exists());
    assert!(no_tmp(dir.path()));
}

#[test]
fn drop_without_commit_cleans_temp() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.hwp");
    fs::write(&p, b"first").unwrap();
    let staged = stage(&p, b"ours").unwrap();
    assert!(!no_tmp(dir.path()));
    drop(staged);
    assert!(no_tmp(dir.path()));
    assert_eq!(fs::read(&p).unwrap(), b"first");
}

#[cfg(unix)]
#[test]
fn read_only_file_detected_even_as_root() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.hwp");
    fs::write(&p, b"x").unwrap();
    set_mode(&p, 0o444);
    assert_eq!(check_place(&p, &[]), WritePlace::ReadOnly);
    // 읽기 전용 파일을 덮어쓰는 길도 없다.
    assert!(matches!(stage(&p, b"y"), Err(StageError::ReadOnly)));
    assert_eq!(fs::read(&p).unwrap(), b"x");
    set_mode(&p, 0o644);
    assert_eq!(check_place(&p, &[]), WritePlace::Ok);
}

#[cfg(unix)]
#[test]
fn read_only_folder_detected() {
    if is_root() {
        eprintln!("건너뜀: root는 폴더 권한과 상관없이 쓴다(read_only_folder_detected)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("ro");
    fs::create_dir(&sub).unwrap();
    let p = sub.join("a.hwp");
    fs::write(&p, b"x").unwrap();
    set_mode(&sub, 0o555);
    assert_eq!(check_place(&p, &[]), WritePlace::ReadOnly);
    assert!(matches!(stage(&p, b"y"), Err(StageError::ReadOnly)));
    set_mode(&sub, 0o755);
}

#[test]
fn temp_roots_detected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("mail-tmp");
    fs::create_dir(&root).unwrap();
    let inside = root.join("첨부.hwp");
    fs::write(&inside, b"x").unwrap();
    let outside = dir.path().join("문서.hwp");
    fs::write(&outside, b"x").unwrap();
    let roots = vec![fs::canonicalize(&root).unwrap()];
    assert_eq!(check_place(&inside, &roots), WritePlace::TempFolder);
    assert_eq!(check_place(&outside, &roots), WritePlace::Ok);
    assert_eq!(check_place(&root.join("없음.hwp"), &roots), WritePlace::Missing);
    // 비슷한 이름의 다른 폴더는 앞부분이 같아도 임시 폴더가 아니다.
    let sibling = dir.path().join("mail-tmp2");
    fs::create_dir(&sibling).unwrap();
    let s = sibling.join("a.hwp");
    fs::write(&s, b"x").unwrap();
    assert_eq!(check_place(&s, &roots), WritePlace::Ok);
}

#[test]
fn default_temp_roots_are_existing_canonical_dirs() {
    let roots = bitgeul_core::fsio::default_temp_roots();
    assert!(!roots.is_empty());
    for r in &roots {
        assert!(r.is_dir(), "{r:?}");
        assert_eq!(&fs::canonicalize(r).unwrap(), r);
    }
}

/// 한글 파일 이름은 글자당 3바이트라 255바이트 한계에 쉽게 닿는다. 임시 파일 이름이 길어져 저장이 막히면 안 된다.
#[test]
fn long_korean_name_still_saves() {
    let dir = tempfile::tempdir().unwrap();
    let name = format!("{}.hwp", "가".repeat(83)); // 253바이트
    let p = dir.path().join(&name);
    fs::write(&p, b"old").unwrap();
    let before = stamp(&p).unwrap();
    let staged = stage(&p, b"new").unwrap();
    staged.commit(Some(&before)).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"new");
    assert!(no_tmp(dir.path()));
    assert_eq!(names(dir.path()), vec![name]);
}

#[test]
fn write_atomic_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("x.json");
    write_atomic(&p, b"1").unwrap();
    write_atomic(&p, b"22").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"22");
    assert!(no_tmp(dir.path()));
    assert_eq!(write_atomic(&dir.path().join("no/dir/x"), b"1").err(), Some(ErrorCode::WriteFailed));
}

fn data_dir(tmp: &tempfile::TempDir) -> PathBuf {
    tmp.path().join("data")
}

#[test]
fn archive_id_is_first_32_hex() {
    let h = sha(b"abc");
    let id = archive_id(&h);
    assert_eq!(id.len(), 32);
    assert!(id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    assert!(id.starts_with("ba7816bf8f01cfea414140de5dae2223"));
}

#[test]
fn archive_keeps_first_original_only() {
    let tmp = tempfile::tempdir().unwrap();
    let a = Archive::new(data_dir(&tmp));
    let id = archive_id(&sha(b"orig"));
    assert!(!a.has_original(&id));
    assert_eq!(a.read_original(&id).err(), Some(ErrorCode::NoOriginal));
    a.keep_original(&id, b"orig").unwrap();
    a.keep_original(&id, b"CHANGED").unwrap();
    assert!(a.has_original(&id));
    assert_eq!(a.read_original(&id).unwrap(), b"orig");
    let doc_dir = data_dir(&tmp).join("history").join(&id);
    assert_eq!(fs::read(doc_dir.join("original")).unwrap(), b"orig");
    #[cfg(unix)]
    {
        assert_eq!(mode_of(&doc_dir), 0o700);
        assert_eq!(mode_of(&data_dir(&tmp).join("history")), 0o700);
    }
    assert!(no_tmp(&doc_dir));
}

#[test]
fn archive_lookup_by_latest() {
    let tmp = tempfile::tempdir().unwrap();
    let (o, l) = (sha(b"orig"), sha(b"latest"));
    let id = archive_id(&o);
    {
        let a = Archive::new(data_dir(&tmp));
        assert_eq!(a.lookup(&o), None);
        a.keep_original(&id, b"orig").unwrap();
        a.note_saved(&id, &o, &l, 1234).unwrap();
    }
    let a = Archive::new(data_dir(&tmp));
    assert_eq!(a.lookup(&l), Some(id.clone()));
    assert_eq!(a.lookup(&o), Some(id.clone()));
    assert_eq!(a.lookup(&sha(b"other")), None);
    // 색인 모양.
    let v: serde_json::Value =
        serde_json::from_slice(&fs::read(data_dir(&tmp).join("history/index.json")).unwrap()).unwrap();
    assert_eq!(v["version"], 1);
    assert_eq!(v["docs"][&id]["savedAtMs"], 1234);
    assert_eq!(v["docs"][&id]["original"].as_str().unwrap().len(), 64);
    assert_eq!(v["docs"][&id]["latest"].as_str().unwrap().len(), 64);
    // 다시 저장하면 latest만 바뀐다.
    let l2 = sha(b"latest2");
    a.note_saved(&id, &o, &l2, 9999).unwrap();
    assert_eq!(a.lookup(&l2), Some(id.clone()));
    assert_eq!(a.lookup(&l), None);
}

#[test]
fn broken_index_is_set_aside() {
    let tmp = tempfile::tempdir().unwrap();
    let hist = data_dir(&tmp).join("history");
    fs::create_dir_all(&hist).unwrap();
    fs::write(hist.join("index.json"), b"{ not json").unwrap();
    let a = Archive::new(data_dir(&tmp));
    let (o, l) = (sha(b"o"), sha(b"l"));
    let id = archive_id(&o);
    assert_eq!(a.lookup(&o), None);
    let n = names(&hist);
    let broken: Vec<_> = n.iter().filter(|x| x.starts_with("index.json.broken-")).collect();
    assert_eq!(broken.len(), 1, "{n:?}");
    assert_eq!(fs::read(hist.join(broken[0])).unwrap(), b"{ not json");
    assert!(!n.contains(&"index.json".to_string()));
    // 빈 색인으로 다시 시작해 쓸 수 있다.
    a.note_saved(&id, &o, &l, 1).unwrap();
    assert_eq!(a.lookup(&l), Some(id));
}

#[test]
fn keep_before_revert_and_bad_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let a = Archive::new(data_dir(&tmp));
    let id = archive_id(&sha(b"orig"));
    a.keep_before_revert(&id, b"current", 42).unwrap();
    let p = data_dir(&tmp).join("history").join(&id).join("before-revert-42");
    assert_eq!(fs::read(p).unwrap(), b"current");
    // 경로를 벗어나는 번호는 거절.
    let bad = "../../etc".to_string();
    assert!(a.keep_original(&bad, b"x").is_err());
    assert!(!a.has_original(&bad));
    assert!(a.read_original(&bad).is_err());
}
