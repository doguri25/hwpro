//! 이름 없는 자리(M3f): `<자료 폴더>/untitled/` 아래 파일 하나가 이름을 정하지 않은 새 문서 하나다.
//!
//! 순수 함수(`file_name`·`parse_file_name`·`next_number`·`display_name`)와
//! 폴더 입출력(`dir`·`ensure_dir`·`list`·`remove_quietly`·`remove_ours`)만 둔다. 이 모듈의 입출력은 잠금 밖에서 부른다.
//! 파일은 `fsio` 단계 쓰기로만 쓴다(여기서는 쓰지 않는다).
//! 심볼릭 링크는 따라가지 않는다: 목록에서 빼고 지우지도 않는다.

use std::path::{Path, PathBuf};

use crate::config::CoreConfig;
use crate::fsio::{self, FileIdentity};
use crate::protocol::{CmdError, DocFormat};

pub(crate) const DIR_NAME: &str = "untitled";

/// 이름 없는 문서의 자리 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UntitledSlot {
    pub path: PathBuf,
    pub number: u32,
    /// 파일 이름의 만든 시각. 되살리는 차례는 `list`가 파일 이름으로 정하므로 지금 읽는 곳은 없다
    /// (규약의 모양을 지키고 `Debug`·로그에서 자리를 가리는 데 둔다).
    #[allow(dead_code)]
    pub created_ms: u64,
}

/// 이름 없는 파일 하나를 지울 계획. 잠금 아래에서 만들고 잠금 밖에서 `remove_ours`로 한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Removal {
    /// 이름 없는 자리(`UntitledSlot::path`).
    pub path: PathBuf,
    /// 이 문서가 아는 그 파일의 지문(마지막에 쓰거나 되살릴 때 읽은 것). 있으면 지금 파일이 같을 때만 지운다.
    pub known: Option<FileIdentity>,
    /// 지문을 모르는 되살린 문서(읽지 못해 열지 못한 것)를 버린다: 그 자리의 보통 파일을 지운다.
    pub restored: bool,
}

pub(crate) fn dir(cfg: &CoreConfig) -> PathBuf {
    cfg.data_dir.join(DIR_NAME)
}

/// 폴더를 만든다(없는 폴더 모두, 유닉스 0700). 못 만들면 `WRITE_FAILED`.
pub(crate) fn ensure_dir(cfg: &CoreConfig) -> Result<PathBuf, CmdError> {
    let d = dir(cfg);
    fsio::ensure_private_dir(&d).map_err(CmdError::new)?;
    Ok(d)
}

fn ext_of(format: DocFormat) -> &'static str {
    match format {
        DocFormat::Hwp => "hwp",
        DocFormat::Markdown => "md",
        DocFormat::Odt => "odt",
        // 이름 없는 문서는 hwp·hwpx·md·odt뿐이다. 다른 형식은 만들 수 없으므로 닿지 않는다.
        _ => "hwpx",
    }
}

/// `{created_ms}-{n}.{ext}`.
pub(crate) fn file_name(created_ms: u64, number: u32, format: DocFormat) -> String {
    format!("{created_ms}-{number}.{}", ext_of(format))
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `file_name`이 만드는 모양에 정확히 맞는 것만 읽는다. 번호는 1 이상.
pub(crate) fn parse_file_name(name: &str) -> Option<(u64, u32, DocFormat)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let format = match ext {
        "hwpx" => DocFormat::Hwpx,
        "hwp" => DocFormat::Hwp,
        "md" => DocFormat::Markdown,
        "odt" => DocFormat::Odt,
        _ => return None,
    };
    let (ms, n) = stem.split_once('-')?;
    if !all_digits(ms) || !all_digits(n) {
        return None;
    }
    let created_ms: u64 = ms.parse().ok()?;
    let number: u32 = n.parse().ok()?;
    if number == 0 {
        return None;
    }
    Some((created_ms, number, format))
}

/// 죽은 실행의 `fsio` 단계 쓰기가 남긴 임시 파일 이름(`.{이름}.bitgeul-{pid}-{순번}.tmp`).
/// 지금 실행(`own` pid)의 것은 다른 문서가 저장하느라 쓰는 중일 수 있으므로 남은 것으로 치지 않는다.
fn is_stage_leftover(name: &str, own: u32) -> bool {
    name.starts_with('.') && name.ends_with(".tmp") && name.contains(".bitgeul-") && !name.contains(&format!(".bitgeul-{own}-"))
}

/// 폴더 안의 이름 없는 문서 파일을 `(created_ms, number)` 오름차순으로. 폴더가 없으면 빈 목록.
/// 앞선 실행이 단계 쓰기 때 남긴 임시 파일은 지운다. 모양이 안 맞는 이름·폴더는 건드리지 않고 건너뛴다.
pub(crate) fn list(cfg: &CoreConfig) -> Vec<(PathBuf, u64, u32, DocFormat)> {
    let d = dir(cfg);
    let Ok(rd) = std::fs::read_dir(&d) else { return Vec::new() };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let path = ent.path();
        // 링크를 따라가지 않는다(`symlink_metadata`): 링크는 목록에서 빼고 지우지 않는다.
        if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Some(name) = ent.file_name().to_str().map(str::to_owned) else { continue };
        if is_stage_leftover(&name, std::process::id()) {
            remove_quietly(&path);
            continue;
        }
        if let Some((ms, n, f)) = parse_file_name(&name) {
            out.push((path, ms, n, f));
        }
    }
    out.sort_by_key(|(_, ms, n, _)| (*ms, *n));
    out
}

/// 열린 이름 없는 문서의 번호와 폴더 안 파일 번호를 모두 피한 가장 작은 번호(1부터).
pub(crate) fn next_number(open: &[u32], on_disk: &[u32]) -> u32 {
    (1u32..)
        .find(|n| !open.contains(n) && !on_disk.contains(n))
        .unwrap_or(u32::MAX)
}

/// `새 문서 {n}`.
pub(crate) fn display_name(number: u32) -> String {
    format!("새 문서 {number}")
}

/// 파일을 지운다. 없으면 조용히, 실패는 로그만 남긴다.
pub(crate) fn remove_quietly(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("이름 없는 파일을 지우지 못했습니다({:?}): {e}", e.kind()),
    }
}

/// 우리 파일만 지운다(잠금 밖에서). 아는 지문이 있으면 지금 그 자리의 파일이 그 지문과 같을 때만,
/// 모르면 되살린 문서일 때만 그 자리의 보통 파일을(링크는 아니다) 지운다. 한 번도 쓰지 않은 새 문서는
/// 지울 것이 없다. 누가 바꿔 놓은 파일은 남기고 로그 한 줄만 남긴다. 지웠으면 true.
pub(crate) fn remove_ours(r: &Removal) -> bool {
    let plain = std::fs::symlink_metadata(&r.path).is_ok_and(|m| m.is_file());
    let ours = match r.known {
        Some(id) => plain && fsio::current_identity(&r.path) == Some(id),
        None => r.restored && plain,
    };
    if ours {
        remove_quietly(&r.path);
    } else if std::fs::symlink_metadata(&r.path).is_ok() && (r.known.is_some() || r.restored) {
        eprintln!("빛글: 이름 없는 파일이 그사이 바뀌어 지우지 않고 남깁니다");
    }
    ours
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_round_trips() {
        let n = file_name(1765843200000, 3, DocFormat::Hwpx);
        assert_eq!(n, "1765843200000-3.hwpx");
        assert_eq!(parse_file_name(&n), Some((1765843200000, 3, DocFormat::Hwpx)));
        let h = file_name(5, 1, DocFormat::Hwp);
        assert_eq!(parse_file_name(&h), Some((5, 1, DocFormat::Hwp)));
        let m = file_name(5, 2, DocFormat::Markdown);
        assert_eq!(m, "5-2.md");
        assert_eq!(parse_file_name(&m), Some((5, 2, DocFormat::Markdown)));
        let o = file_name(5, 3, DocFormat::Odt);
        assert_eq!(o, "5-3.odt");
        assert_eq!(parse_file_name(&o), Some((5, 3, DocFormat::Odt)));
    }

    #[test]
    fn parse_rejects_noise() {
        for s in [
            ".1-1.hwpx",
            "1-0.hwpx",
            "a-1.hwp",
            "1-1.hwp3",
            "1-1.hwpx.tmp",
            "1765843200000-1",
            "-1.hwp",
            "1-+1.hwp",
            "1--1.hwp",
            "99999999999999999999999-1.hwp",
            "1-99999999999.hwp",
        ] {
            assert_eq!(parse_file_name(s), None, "{s}");
        }
    }

    #[test]
    fn next_number_skips_open_and_files() {
        assert_eq!(next_number(&[], &[]), 1);
        assert_eq!(next_number(&[1, 2], &[3]), 4);
        assert_eq!(next_number(&[2], &[1, 4]), 3);
    }

    #[test]
    fn display_name_is_korean() {
        assert_eq!(display_name(2), "새 문서 2");
    }

    fn cfg_in(root: &Path) -> CoreConfig {
        CoreConfig::new(root.to_path_buf())
    }

    /// 목록을 읽는 동안(새 문서 만들기) 다른 이름 없는 문서가 저장되고 있을 수 있다. 그 임시 파일을 지우면 그 저장이 실패한다.
    #[test]
    fn listing_keeps_the_temp_file_of_a_save_in_progress() {
        let root = std::env::temp_dir().join(format!("bitgeul-untitled-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cfg = cfg_in(&root);
        let d = ensure_dir(&cfg).unwrap();
        let target = d.join(file_name(7, 1, DocFormat::Hwpx));
        let staged = fsio::stage(&target, "쓰는 중".as_bytes()).unwrap_or_else(|_| panic!("임시 파일을 만들지 못함"));
        let dead = d.join(".7-2.hwpx.bitgeul-0-3.tmp");
        std::fs::write(&dead, b"x").unwrap();
        assert!(list(&cfg).is_empty());
        assert!(!dead.exists(), "죽은 실행이 남긴 것은 지운다");
        assert!(staged.commit(None).is_ok(), "쓰는 중인 것은 남는다");
        assert_eq!(list(&cfg).len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("bitgeul-untitled-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn list_sorts_and_ignores_noise_and_removes_stage_leftovers() {
        let root = scratch("list");
        let cfg = cfg_in(&root);
        assert!(list(&cfg).is_empty(), "폴더가 없으면 빈 목록");
        let d = ensure_dir(&cfg).unwrap();
        assert_eq!(d, root.join("untitled"));
        for n in ["20-1.hwpx", "10-2.hwp", "10-1.hwpx", "메모.txt", ".숨김-1.hwpx"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        std::fs::create_dir(d.join("30-1.hwpx")).unwrap();
        let leftover = d.join(".10-1.hwpx.bitgeul-1-0.tmp");
        std::fs::write(&leftover, b"x").unwrap();
        let got: Vec<(u64, u32)> = list(&cfg).iter().map(|(_, ms, n, _)| (*ms, *n)).collect();
        assert_eq!(got, [(10, 1), (10, 2), (20, 1)]);
        assert!(!leftover.exists(), "남은 임시 파일은 지운다");
        assert!(d.join("메모.txt").exists(), "모양이 다른 파일은 건드리지 않는다");
        remove_quietly(&d.join("10-1.hwpx"));
        remove_quietly(&d.join("없는 파일.hwp"));
        assert_eq!(list(&cfg).len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn list_skips_symlinks_and_keeps_them() {
        let root = scratch("links");
        let cfg = cfg_in(&root);
        let d = ensure_dir(&cfg).unwrap();
        let real = root.join("밖.hwpx");
        std::fs::write(&real, b"x").unwrap();
        std::fs::write(d.join("1-1.hwpx"), b"x").unwrap();
        let link = d.join("2-2.hwpx");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let tmp_link = d.join(".1-1.hwpx.bitgeul-1-0.tmp");
        std::os::unix::fs::symlink(&real, &tmp_link).unwrap();
        let got: Vec<(u64, u32)> = list(&cfg).iter().map(|(_, ms, n, _)| (*ms, *n)).collect();
        assert_eq!(got, [(1, 1)]);
        assert!(std::fs::symlink_metadata(&link).is_ok(), "링크는 지우지 않는다");
        assert!(std::fs::symlink_metadata(&tmp_link).is_ok(), "임시 이름의 링크도 지우지 않는다");
        assert!(real.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn remove_ours_checks_identity() {
        let root = scratch("ours");
        let p = root.join("1-1.hwpx");
        std::fs::write(&p, b"ours").unwrap();
        let id = fsio::current_identity(&p);
        // 한 번도 쓰지 않은 새 문서: 지울 것이 없다.
        assert!(!remove_ours(&Removal { path: p.clone(), known: None, restored: false }));
        assert!(p.exists());
        // 누가 바꿔 놓았다: 남긴다.
        std::fs::write(&p, b"someone else, longer").unwrap();
        assert!(!remove_ours(&Removal { path: p.clone(), known: id, restored: false }));
        assert!(p.exists());
        // 같은 지문이면 지운다.
        let id = fsio::current_identity(&p);
        assert!(remove_ours(&Removal { path: p.clone(), known: id, restored: false }));
        assert!(!p.exists());
        // 지문 모르는 되살린 문서: 보통 파일을 지운다.
        std::fs::write(&p, b"broken").unwrap();
        assert!(remove_ours(&Removal { path: p.clone(), known: None, restored: true }));
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
