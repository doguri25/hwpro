//! 파일 읽기: 경로 정규화, 보통 파일인지, 크기 한도(256MiB), 같은 파일 가리기용 식별자.

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::protocol::ErrorCode;

/// 여는 파일 크기 한도.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// 같은 파일인지 가리는 값. 유닉스에서는 (장치, inode)라 심볼릭 링크·다른 경로 표기에도 같다.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FileIdentity {
    dev: u64,
    ino: u64,
}

impl FileIdentity {
    #[cfg(unix)]
    fn of(meta: &Metadata, _canonical: &Path) -> Self {
        use std::os::unix::fs::MetadataExt;
        FileIdentity { dev: meta.dev(), ino: meta.ino() }
    }

    /// 유닉스가 아니면(대상 아님) 정규화한 경로로 가린다.
    #[cfg(not(unix))]
    fn of(_meta: &Metadata, canonical: &Path) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        canonical.hash(&mut h);
        FileIdentity { dev: 0, ino: h.finish() }
    }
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
    if !meta.is_file() {
        return Err(ErrorCode::ReadFailed);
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
        // 폴더는 열지 않는다.
        assert_eq!(identify(&dir).err(), Some(ErrorCode::ReadFailed));
        assert_eq!(read_document(&dir).err(), Some(ErrorCode::ReadFailed));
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
