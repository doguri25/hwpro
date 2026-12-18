//! 이름 없는 자리(M3f): `<자료 폴더>/untitled/` 아래 파일 하나가 이름을 정하지 않은 새 문서 하나다.
//!
//! 순수 함수(`file_name`·`parse_file_name`·`next_number`·`display_name`)와
//! 폴더 입출력(`dir`·`ensure_dir`·`list`·`remove_quietly`)만 둔다. 이 모듈의 입출력은 잠금 밖에서 부른다.
//! 파일은 `fsio` 단계 쓰기로만 쓴다(여기서는 쓰지 않는다).

// 뼈대: 쓰는 곳(세션)은 M3f T2~T3가 더한다.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use crate::config::CoreConfig;
use crate::fsio;
use crate::protocol::{CmdError, DocFormat};

pub(crate) const DIR_NAME: &str = "untitled";

/// 이름 없는 문서의 자리 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UntitledSlot {
    pub path: PathBuf,
    pub number: u32,
    pub created_ms: u64,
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
        // 이름 없는 문서는 hwp·hwpx뿐이다. 다른 형식은 만들 수 없으므로 닿지 않는다.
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

/// `fsio` 단계 쓰기가 남긴 임시 파일 이름(`.{이름}.bitgeul-{pid}-{순번}.tmp`).
fn is_stage_leftover(name: &str) -> bool {
    name.starts_with('.') && name.contains(".bitgeul-") && name.ends_with(".tmp")
}

/// 폴더 안의 이름 없는 문서 파일을 `(created_ms, number)` 오름차순으로. 폴더가 없으면 빈 목록.
/// 단계 쓰기 때 남은 임시 파일은 지운다. 모양이 안 맞는 이름·폴더는 건드리지 않고 건너뛴다.
pub(crate) fn list(cfg: &CoreConfig) -> Vec<(PathBuf, u64, u32, DocFormat)> {
    let d = dir(cfg);
    let Ok(rd) = std::fs::read_dir(&d) else { return Vec::new() };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let path = ent.path();
        if !fsio::is_plain_file(&path) {
            continue;
        }
        let Some(name) = ent.file_name().to_str().map(str::to_owned) else { continue };
        if is_stage_leftover(&name) {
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
}
