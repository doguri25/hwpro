//! 파일 읽기: 경로 정규화, 보통 파일인지, 크기 한도(256MiB), 같은 파일 가리기용 식별자.

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::protocol::ErrorCode;

/// 여는 파일 크기 한도.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// 같은 파일인지 가리는 값. 유닉스에서는 (장치, inode)에 크기와 수정 시각(나노초까지)을 더한다.
/// 심볼릭 링크·다른 경로 표기에도 같다. inode만으로는 지워진 파일의 inode를 다시 받은 다른 파일과
/// 가릴 수 없고, 같은 경로의 내용이 바뀐 것도 놓치므로 크기·수정 시각을 함께 본다.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FileIdentity {
    dev: u64,
    ino: u64,
    size: u64,
    mtime_secs: i64,
    mtime_nanos: i64,
}

impl FileIdentity {
    #[cfg(unix)]
    fn of(meta: &Metadata, _canonical: &Path) -> Self {
        use std::os::unix::fs::MetadataExt;
        FileIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.len(),
            mtime_secs: meta.mtime(),
            mtime_nanos: meta.mtime_nsec(),
        }
    }

    /// 유닉스가 아니면(대상 아님) 정규화한 경로로 가린다.
    #[cfg(not(unix))]
    fn of(meta: &Metadata, canonical: &Path) -> Self {
        use std::hash::{Hash, Hasher};
        use std::time::UNIX_EPOCH;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        canonical.hash(&mut h);
        let (secs, nanos) = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| (d.as_secs() as i64, d.subsec_nanos() as i64))
            .unwrap_or((0, 0));
        FileIdentity { dev: 0, ino: h.finish(), size: meta.len(), mtime_secs: secs, mtime_nanos: nanos }
    }
}

/// 정규화한 경로를 다시 `stat`해 지금의 식별자를 얻는다. 사라졌거나 보통 파일이 아니면 `None`.
/// 같은 식별자의 문서를 찾았을 때 그 파일이 아직 그대로인지 확인하는 데 쓴다.
pub fn current_identity(canonical: &Path) -> Option<FileIdentity> {
    let meta = std::fs::metadata(canonical).ok()?;
    meta.is_file().then(|| FileIdentity::of(&meta, canonical))
}

pub struct FileRead {
    pub bytes: Vec<u8>,
    pub canonical: PathBuf,
    pub identity: FileIdentity,
    pub name: String,
}

/// 경로를 정규화하고, 보통 파일인지·크기 한도 안인지 본다. 읽지는 않는다.
/// 이름은 사용자가 준 경로의 마지막 이름이다(링크면 링크 이름).
pub fn identify(path: &Path) -> Result<(PathBuf, FileIdentity, String), ErrorCode> {
    let canonical = std::fs::canonicalize(path).map_err(|e| io_code(&e))?;
    let meta = std::fs::metadata(&canonical).map_err(|e| io_code(&e))?;
    check_meta(&meta)?;
    let identity = FileIdentity::of(&meta, &canonical);
    Ok((canonical.clone(), identity, display_name(path, &canonical)))
}

/// 파일을 읽는다. 연 파일 손잡이에서 다시 크기를 보고, 읽는 동안 커져도 한도까지만 읽는다.
pub fn read_document(path: &Path) -> Result<FileRead, ErrorCode> {
    let canonical = std::fs::canonicalize(path).map_err(|e| io_code(&e))?;
    // 열기 전에 보통 파일인지 본다. FIFO는 열기만 해도 쓰는 쪽이 올 때까지 멈춘다.
    check_meta(&std::fs::metadata(&canonical).map_err(|e| io_code(&e))?)?;
    let file = File::open(&canonical).map_err(|e| io_code(&e))?;
    let meta = file.metadata().map_err(|e| io_code(&e))?;
    check_meta(&meta)?;
    let identity = FileIdentity::of(&meta, &canonical);
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|e| io_code(&e))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ErrorCode::TooLarge);
    }
    let name = display_name(path, &canonical);
    Ok(FileRead { bytes, canonical, identity, name })
}

/// 경로의 마지막 이름. 없으면(`..`로 끝남 등) 정규화한 경로의 이름.
pub fn display_name(path: &Path, canonical: &Path) -> String {
    path.file_name()
        .filter(|n| *n != "..")
        .or_else(|| canonical.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn check_meta(meta: &Metadata) -> Result<(), ErrorCode> {
    // 폴더·FIFO·장치·소켓은 문서가 아니다. 권한 문제가 아니므로 읽기 권한을 확인하라는
    // READ_FAILED 대신 "열 수 없는 형식"으로 돌린다(문구 표는 그대로).
    if !meta.is_file() {
        return Err(ErrorCode::UnsupportedFormat);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ErrorCode::TooLarge);
    }
    Ok(())
}

fn io_code(e: &io::Error) -> ErrorCode {
    match e.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::ReadFailed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bitgeul-fsio-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_small_file() {
        let dir = scratch("small");
        let p = dir.join("한글 이름.hwp");
        std::fs::write(&p, b"abc").unwrap();
        let r = read_document(&p).unwrap();
        assert_eq!(r.bytes, b"abc");
        assert_eq!(r.name, "한글 이름.hwp");
        assert_eq!(r.canonical, std::fs::canonicalize(&p).unwrap());
        let (canon, id, name) = identify(&p).unwrap();
        assert_eq!(canon, r.canonical);
        assert_eq!(id, r.identity);
        assert_eq!(name, r.name);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn errors() {
        let dir = scratch("errors");
        assert_eq!(identify(&dir.join("없음.hwp")).err(), Some(ErrorCode::NotFound));
        assert_eq!(read_document(&dir.join("없음.hwp")).err(), Some(ErrorCode::NotFound));
        // 폴더는 열지 않는다. 권한 문제가 아니므로 READ_FAILED가 아니다.
        assert_eq!(identify(&dir).err(), Some(ErrorCode::UnsupportedFormat));
        assert_eq!(read_document(&dir).err(), Some(ErrorCode::UnsupportedFormat));
        // 한도를 넘는 파일(성긴 파일이라 디스크를 쓰지 않는다).
        let big = dir.join("big.hwp");
        File::create(&big).unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
        assert_eq!(identify(&big).err(), Some(ErrorCode::TooLarge));
        assert_eq!(read_document(&big).err(), Some(ErrorCode::TooLarge));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlink_has_same_identity_but_own_name() {
        let dir = scratch("link");
        let target = dir.join("target.hwpx");
        std::fs::write(&target, b"x").unwrap();
        let link = dir.join("link.hwpx");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let (c1, i1, n1) = identify(&target).unwrap();
        let (c2, i2, n2) = identify(&link).unwrap();
        assert_eq!(i1, i2);
        assert_eq!(c1, c2);
        assert_eq!((n1.as_str(), n2.as_str()), ("target.hwpx", "link.hwpx"));
        let other = dir.join("other.hwpx");
        std::fs::write(&other, b"x").unwrap();
        assert_ne!(identify(&other).unwrap().1, i1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn fifo_is_rejected_without_blocking() {
        use std::os::unix::ffi::OsStrExt;
        let dir = scratch("fifo");
        let p = dir.join("pipe.hwp");
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
        // SAFETY: 끝이 NUL인 유효한 C 문자열 하나를 넘긴다.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        // 열면 쓰는 쪽이 올 때까지 멈추므로, 열기 전에 거절해야 시험이 끝난다.
        assert_eq!(identify(&p).err(), Some(ErrorCode::UnsupportedFormat));
        assert_eq!(read_document(&p).err(), Some(ErrorCode::UnsupportedFormat));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn identity_changes_with_content_and_replacement() {
        let dir = scratch("identity");
        let p = dir.join("a.hwp");
        std::fs::write(&p, b"abc").unwrap();
        let first = identify(&p).unwrap().1;
        assert_eq!(current_identity(&std::fs::canonicalize(&p).unwrap()), Some(first));
        // 크기가 바뀌면 다르다.
        std::fs::write(&p, b"abcdef").unwrap();
        assert_ne!(identify(&p).unwrap().1, first);
        // 크기가 같아도 수정 시각이 다르면 다르다.
        let second = identify(&p).unwrap().1;
        let f = File::options().write(true).open(&p).unwrap();
        f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
        drop(f);
        assert_ne!(identify(&p).unwrap().1, second);
        // 지워지면 없다.
        let canon = std::fs::canonicalize(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!(current_identity(&canon), None);
        // 폴더도 없다.
        assert_eq!(current_identity(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_is_read_failed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("perm");
        let p = dir.join("locked.hwp");
        std::fs::write(&p, b"x").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
        // root는 권한과 상관없이 읽으므로 그때는 확인할 것이 없다.
        if File::open(&p).is_err() {
            assert_eq!(read_document(&p).err(), Some(ErrorCode::ReadFailed));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
