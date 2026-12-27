//! 파일 읽기: 경로 정규화, 보통 파일인지, 크기 한도(256MiB), 같은 파일 가리기용 식별자.

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::protocol::{ErrorCode, PICTURE_SOURCE_MAX_BYTES};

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

/// 그림 파일을 읽는다(M3c, Tauri 끌어 놓기·파일 고르기 전용). `head`가 있으면 앞의 그만큼만 읽는다. `read_document`와 같은 길
/// (정규화, 보통 파일, 연 손잡이에서 다시 크기 확인)에 한도만 `PICTURE_SOURCE_MAX_BYTES`. 넘으면 `PictureTooLarge`.
pub fn read_picture(path: &Path, head: Option<u64>) -> Result<Vec<u8>, ErrorCode> {
    let max = PICTURE_SOURCE_MAX_BYTES;
    let canonical = std::fs::canonicalize(path).map_err(|e| io_code(&e))?;
    let too_big = |meta: &Metadata| -> Result<(), ErrorCode> {
        if !meta.is_file() {
            return Err(ErrorCode::UnsupportedFormat);
        }
        if meta.len() > max {
            return Err(ErrorCode::PictureTooLarge);
        }
        Ok(())
    };
    too_big(&std::fs::metadata(&canonical).map_err(|e| io_code(&e))?)?;
    let file = File::open(&canonical).map_err(|e| io_code(&e))?;
    let meta = file.metadata().map_err(|e| io_code(&e))?;
    too_big(&meta)?;
    let want = head.unwrap_or(max + 1).min(max + 1);
    let mut bytes = Vec::with_capacity(meta.len().min(want) as usize);
    file.take(want).read_to_end(&mut bytes).map_err(|e| io_code(&e))?;
    if bytes.len() as u64 > max {
        return Err(ErrorCode::PictureTooLarge);
    }
    Ok(bytes)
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

// ───────────────────────── 쓰기 (M2 저장) ─────────────────────────

/// 디스크 파일의 지문: 크기, 수정 시각(나노초), 내용 SHA-256. 마지막으로 읽거나 쓴 것과 같은지 볼 때 쓴다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskStamp {
    pub size: u64,
    pub mtime_ns: i128,
    pub sha256: [u8; 32],
}

impl DiskStamp {
    /// 내용(크기와 해시)이 같은가. 수정 시각만 바뀐 파일은 덮어도 잃는 것이 없다.
    pub fn same_content(&self, other: &DiskStamp) -> bool {
        self.size == other.size && self.sha256 == other.sha256
    }
}

fn mtime_ns_of(meta: &Metadata) -> i128 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec())
    }
    #[cfg(not(unix))]
    {
        use std::time::UNIX_EPOCH;
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i128)
            .unwrap_or(0)
    }
}

fn sha256_of(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

/// 파일을 읽어 지문을 만든다. 손잡이에서 메타데이터를 읽어 읽은 내용과 같은 순간의 것을 쓴다.
pub fn stamp(path: &Path) -> Result<DiskStamp, ErrorCode> {
    let file = File::open(path).map_err(|e| io_code(&e))?;
    let meta = file.metadata().map_err(|e| io_code(&e))?;
    if !meta.is_file() {
        return Err(ErrorCode::UnsupportedFormat);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ErrorCode::TooLarge);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|e| io_code(&e))?;
    Ok(DiskStamp { size: bytes.len() as u64, mtime_ns: mtime_ns_of(&meta), sha256: sha256_of(&bytes) })
}

/// 방금 쓴 파일의 지문: 지금 디스크의 메타데이터 + 우리가 쓴 바이트의 해시(다시 읽지 않는다).
pub fn stamp_bytes(path: &Path, bytes: &[u8]) -> Result<DiskStamp, ErrorCode> {
    stamp_with_hash(path, bytes.len() as u64, sha256_of(bytes))
}

fn stamp_with_hash(path: &Path, size: u64, sha256: [u8; 32]) -> Result<DiskStamp, ErrorCode> {
    let meta = std::fs::metadata(path).map_err(|e| io_code(&e))?;
    Ok(DiskStamp { size, mtime_ns: mtime_ns_of(&meta), sha256 })
}

/// 저장하려는 자리의 상태.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritePlace {
    Ok,
    ReadOnly,
    TempFolder,
    Missing,
}

/// 저장 자리를 판정한다. 순서: 파일 없음 → 임시 폴더 → 읽기 전용.
/// 읽기 전용은 권한 비트(`readonly()`: 쓰기 비트가 하나도 없음)와 `access(W_OK)` 둘 다 본다.
/// 이름 바꾸기는 파일 권한 없이도 되므로 비트를 안 보면 읽기 전용 파일을 덮게 된다(root는 `access`가 늘 성공한다).
pub fn check_place(path: &Path, temp_roots: &[PathBuf]) -> WritePlace {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return WritePlace::Missing;
    };
    let Ok(meta) = std::fs::metadata(&canonical) else {
        return WritePlace::Missing;
    };
    if !meta.is_file() {
        return WritePlace::Missing;
    }
    if is_in_temp_roots(&canonical, temp_roots) {
        return WritePlace::TempFolder;
    }
    if meta.permissions().readonly() {
        return WritePlace::ReadOnly;
    }
    #[cfg(unix)]
    {
        if !access_ok(&canonical, libc::W_OK) {
            return WritePlace::ReadOnly;
        }
        // 임시 파일을 만들고 이름을 바꾸려면 폴더에 쓰기·탐색 권한이 있어야 한다.
        if let Some(parent) = canonical.parent() {
            if !access_ok(parent, libc::W_OK | libc::X_OK) {
                return WritePlace::ReadOnly;
            }
        }
    }
    WritePlace::Ok
}

#[cfg(unix)]
fn access_ok(path: &Path, mode: libc::c_int) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: 끝이 NUL인 유효한 C 문자열 하나를 넘긴다.
    unsafe { libc::access(c.as_ptr(), mode) == 0 }
}

fn is_in_temp_roots(canonical: &Path, temp_roots: &[PathBuf]) -> bool {
    let in_roots = temp_roots.iter().any(|root| {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        canonical.starts_with(&root)
    });
    // 맥 규칙은 맥에서만 켠다. 함수는 어디서나 컴파일해 두 운영체제의 린트가 같은 코드를 본다.
    in_roots || (cfg!(target_os = "macos") && is_mac_container_temp(&canonical.to_string_lossy()))
}

/// 맥 앱 샌드박스의 임시 자리: 경로에 `/Library/Containers/`가 있고 그 뒤에 `/Data/tmp/`나
/// `/Data/Library/Caches/`가 있다. 계획서 "저장 설계 9"의 규칙(맥 규칙은 실기에서 확인할 것).
fn is_mac_container_temp(path: &str) -> bool {
    const MARK: &str = "/Library/Containers/";
    let Some(i) = path.find(MARK) else {
        return false;
    };
    let rest = &path[i + MARK.len() - 1..];
    rest.contains("/Data/tmp/") || rest.contains("/Data/Library/Caches/")
}

/// 임시 폴더로 보는 자리들(있는 폴더만, 정규화해서). 저장 설계 9의 목록.
pub fn default_temp_roots() -> Vec<PathBuf> {
    let mut cands: Vec<PathBuf> = vec![std::env::temp_dir()];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(target_os = "linux")]
    {
        cands.push(PathBuf::from("/tmp"));
        cands.push(PathBuf::from("/var/tmp"));
        if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR") {
            cands.push(PathBuf::from(d));
        }
        match std::env::var_os("XDG_CACHE_HOME") {
            Some(d) if !d.is_empty() => cands.push(PathBuf::from(d)),
            _ => {
                if let Some(h) = &home {
                    cands.push(h.join(".cache"));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        cands.push(PathBuf::from("/private/var/folders"));
        cands.push(PathBuf::from("/private/tmp"));
        if let Some(h) = &home {
            cands.push(h.join("Library/Caches"));
            cands.push(h.join("Library/Containers/com.apple.mail/Data/Library/Mail Downloads"));
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = &home;
    let mut out: Vec<PathBuf> = Vec::new();
    for c in cands {
        if c.as_os_str().is_empty() {
            continue;
        }
        if let Ok(canon) = std::fs::canonicalize(&c) {
            if canon.is_dir() && !out.contains(&canon) {
                out.push(canon);
            }
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum StageError {
    ReadOnly,
    Write(ErrorCode),
}

#[derive(Debug, PartialEq, Eq)]
pub enum CommitError {
    ChangedOnDisk,
    Missing,
    Io(ErrorCode),
}

/// 같은 폴더에 써 둔 임시 파일. `commit`하지 않고 버리면 임시 파일을 지운다.
#[derive(Debug)]
pub struct Staged {
    tmp: PathBuf,
    target: PathBuf,
    size: u64,
    sha256: [u8; 32],
    done: bool,
}

static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 쓰기 뒤 디스크까지 내린다. 맥은 `F_FULLFSYNC`(실패하면 `sync_all`), 그 밖에는 `sync_all`.
fn sync_file(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: 열려 있는 파일의 손잡이에 인자 없는 fcntl 명령 하나를 보낸다.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC) } == 0 {
            return Ok(());
        }
    }
    file.sync_all()
}

/// 임시 파일 이름에 넣을 대상 이름. 파일 이름은 255바이트까지라(한글은 글자당 3바이트)
/// 긴 이름은 앞쪽 180바이트만 쓴다. 덧붙는 `.`·`.bitgeul-{pid}-{순번}.tmp`를 더해도 한계 안이다.
fn clip_name(name: &str) -> &str {
    const MAX: usize = 180;
    if name.len() <= MAX {
        return name;
    }
    let mut end = MAX;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// 대상과 같은 폴더에 임시 파일을 만들어 `bytes`를 쓰고 fsync한다. 권한은 대상(있으면)을 따르고 없으면 0644.
pub fn stage(target: &Path, bytes: &[u8]) -> Result<Staged, StageError> {
    use std::io::Write;
    let parent = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = clip_name(&name);
    let perms = match std::fs::metadata(target) {
        Ok(m) => {
            if m.permissions().readonly() {
                return Err(StageError::ReadOnly);
            }
            Some(m.permissions())
        }
        Err(_) => None,
    };
    let pid = std::process::id();
    let mut attempts = 0;
    let (mut file, tmp) = loop {
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = parent.join(format!(".{name}.bitgeul-{pid}-{seq}.tmp"));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&tmp) {
            Ok(f) => break (f, tmp),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempts < 16 => attempts += 1,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(StageError::ReadOnly),
            Err(_) => return Err(StageError::Write(ErrorCode::WriteFailed)),
        }
    };
    let staged = Staged { tmp, target: target.to_path_buf(), size: bytes.len() as u64, sha256: sha256_of(bytes), done: false };
    let write = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        match &perms {
            Some(p) => file.set_permissions(p.clone())?,
            None => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    file.set_permissions(std::fs::Permissions::from_mode(0o644))?;
                }
            }
        }
        sync_file(&file)
    })();
    if write.is_err() {
        // staged가 버려지면서 임시 파일을 지운다.
        return Err(StageError::Write(ErrorCode::WriteFailed));
    }
    Ok(staged)
}

impl Staged {
    /// 써 둔 임시 파일을 다시 읽는다(검증용).
    pub fn read_back(&self) -> Result<Vec<u8>, ErrorCode> {
        std::fs::read(&self.tmp).map_err(|e| io_code(&e))
    }

    /// 대상을 임시 파일로 바꿔 넣는다(있으면 덮는다). `expect`가 있으면 바꾸기 직전 대상의 지문이 같아야 한다.
    /// 다르면 `ChangedOnDisk`, 대상이 없으면 `Missing`(둘 다 임시 파일을 지우고 대상은 그대로).
    /// 성공하면 새 파일의 지문(방금 쓴 바이트의 해시 + 바꾼 뒤의 메타데이터).
    pub fn commit(self, expect: Option<&DiskStamp>) -> Result<DiskStamp, CommitError> {
        if let Some(expect) = expect {
            match stamp(&self.target) {
                Ok(now) if now.same_content(expect) => {}
                Ok(_) => return Err(CommitError::ChangedOnDisk),
                Err(ErrorCode::NotFound) => return Err(CommitError::Missing),
                Err(code) => return Err(CommitError::Io(code)),
            }
        }
        std::fs::rename(&self.tmp, &self.target).map_err(|_| CommitError::Io(ErrorCode::WriteFailed))?;
        self.finish()
    }

    /// 대상 이름이 비어 있을 때만 넣는다(새 이름으로 저장). 그사이 무엇이 생겼으면 `ChangedOnDisk`이고
    /// 임시 파일만 지운다.
    pub fn commit_new(self) -> Result<DiskStamp, CommitError> {
        rename_noreplace(&self.tmp, &self.target).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => CommitError::ChangedOnDisk,
            _ => CommitError::Io(ErrorCode::WriteFailed),
        })?;
        self.finish()
    }

    /// 이름을 바꾼 뒤: 폴더를 내리고 새 파일의 지문을 만든다.
    fn finish(mut self) -> Result<DiskStamp, CommitError> {
        self.done = true;
        #[cfg(target_os = "linux")]
        if let Some(parent) = self.target.parent() {
            let dir = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
            // 이름 바꾸기는 이미 끝났다. 폴더 fsync 실패는 되돌릴 수 없으니 저장 실패로 알리지 않는다.
            if let Ok(d) = File::open(dir) {
                let _ = d.sync_all();
            }
        }
        stamp_with_hash(&self.target, self.size, self.sha256).map_err(CommitError::Io)
    }
}

/// 덮어쓰지 않는 이름 바꾸기. `to`에 무엇이든(끊어진 링크도) 있으면 `AlreadyExists`.
/// 운영체제의 원자적 호출이 그 파일 시스템에서 안 되면 `link` + `unlink`, 그것도 안 되면 확인한 뒤 바꾼다.
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    match rename_excl(from, to) {
        Err(e) if excl_unsupported(&e) => rename_by_link(from, to),
        r => r,
    }
}

#[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"))]
fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let from = std::ffi::CString::new(from.as_os_str().as_bytes())?;
    let to = std::ffi::CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: 끝이 NUL인 유효한 C 문자열 둘을 넘긴다.
    #[cfg(target_os = "linux")]
    let rc = unsafe { libc::renameat2(libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) };
    // SAFETY: 위와 같다.
    #[cfg(target_os = "macos")]
    let rc = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos")))]
fn rename_excl(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn excl_unsupported(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    #[cfg(unix)]
    {
        matches!(e.raw_os_error(), Some(c) if c == libc::EINVAL || c == libc::ENOSYS || c == libc::ENOTSUP)
    }
    #[cfg(not(unix))]
    false
}

fn rename_by_link(from: &Path, to: &Path) -> io::Result<()> {
    match std::fs::hard_link(from, to) {
        Ok(()) => {
            // 새 이름은 이미 생겼다. 임시 이름을 못 지워도 저장은 된 것이다.
            let _ = std::fs::remove_file(from);
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        // 링크를 못 만드는 파일 시스템(FAT 등).
        Err(_) if std::fs::symlink_metadata(to).is_ok() => Err(io::ErrorKind::AlreadyExists.into()),
        Err(_) => std::fs::rename(from, to),
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// 보관함·색인용: 임시 파일에 쓰고 바로 바꿔 넣는다(확인 없음).
pub fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), ErrorCode> {
    let staged = stage(target, bytes).map_err(|e| match e {
        StageError::ReadOnly => ErrorCode::WriteFailed,
        StageError::Write(c) => c,
    })?;
    staged.commit(None).map(|_| ()).map_err(|e| match e {
        CommitError::Io(c) => c,
        _ => ErrorCode::WriteFailed,
    })
}

/// 기록 줄 덧붙이기: 파일 끝에 `line`을 한 줄로 붙이고 fsync한다. 없으면 만든다(유닉스 0600).
/// 줄은 끝의 `\n`까지 디스크에 있어야 쓰인 것이다. 그래서 파일 끝이 `\n`이 아니면(쓰다 꺼진 꼬리 —
/// 온전한 JSON이어도) 그 꼬리를 잘라 낸 뒤(마지막 `\n` 바로 뒤까지, `\n`이 없으면 길이 0) 붙인다.
/// `line` 끝에 `\n`이 없으면 붙인다. 쓰기는 한 번의 `write_all`. 유닉스에서는 링크를 따라가지 않는다
/// (`O_NOFOLLOW`, 링크면 `WriteFailed`). 잘라 내기와 덧붙이기 사이의 배타는 부르는 쪽 잠금이 맡는다.
pub fn append_line(path: &Path, line: &[u8]) -> Result<(), ErrorCode> {
    let mut buf = Vec::with_capacity(line.len() + 1);
    buf.extend_from_slice(line);
    if line.last() != Some(&b'\n') {
        buf.push(b'\n');
    }
    append(path, &buf, whole_lines_len)
}

/// 길이가 `row`인 줄의 이어짐에 줄들을 덧붙인다. 쓰다 만 끝 줄은 잘라 낸 뒤 붙인다. 나머지는 [`append_line`]과 같다.
pub(crate) fn append_rows(path: &Path, rows: &[u8], row: usize) -> Result<(), ErrorCode> {
    append(path, rows, |_, len| Ok(len - len % row as u64))
}

/// `keep`이 정한 길이 뒤를 잘라 내고 `bytes`를 붙인다.
fn append(path: &Path, bytes: &[u8], keep: impl FnOnce(&mut File, u64) -> std::io::Result<u64>) -> Result<(), ErrorCode> {
    use std::io::{Seek, SeekFrom, Write};
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = opts.open(path).map_err(|_| ErrorCode::WriteFailed)?;
    if !file.metadata().map(|m| m.is_file()).unwrap_or(false) {
        return Err(ErrorCode::WriteFailed);
    }
    let len = file.seek(SeekFrom::End(0)).map_err(|_| ErrorCode::WriteFailed)?;
    let keep = keep(&mut file, len).map_err(|_| ErrorCode::WriteFailed)?;
    if keep < len {
        file.set_len(keep).map_err(|_| ErrorCode::WriteFailed)?;
    }
    // append 모드라 쓰기는 늘 (잘라 낸 뒤의) 파일 끝에 붙는다(읽느라 옮긴 자리와 상관없다).
    file.write_all(bytes).map_err(|_| ErrorCode::WriteFailed)?;
    sync_file(&file).map_err(|_| ErrorCode::WriteFailed)
}

/// 길이 `len`인 파일에서 마지막 `\n`까지의 길이(그 `\n` 포함). `\n`이 없으면 0. 끝에서부터 조금씩 읽는다.
fn whole_lines_len(file: &mut File, len: u64) -> std::io::Result<u64> {
    use std::io::{Seek, SeekFrom};
    const STEP: u64 = 4096;
    let mut end = len;
    let mut block = vec![0u8; STEP as usize];
    while end > 0 {
        let start = end.saturating_sub(STEP);
        // end - start ≤ STEP = block 길이.
        let part = &mut block[..(end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(part)?;
        if let Some(i) = part.iter().rposition(|&b| b == b'\n') {
            return Ok(start + i as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// 보관함이 쓰는 폴더 만들기: 없는 폴더를 모두 만들고 유닉스에서는 0700.
pub(crate) fn ensure_private_dir(path: &Path) -> Result<(), ErrorCode> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path).map_err(|_| ErrorCode::WriteFailed)
}

/// 보관함이 읽는 작은 파일. 없으면 `NotFound`.
pub(crate) fn read_plain(path: &Path) -> Result<Vec<u8>, ErrorCode> {
    std::fs::read(path).map_err(|e| io_code(&e))
}

pub(crate) fn is_plain_file(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

/// 깨진 색인을 옆으로 치운다.
pub(crate) fn move_aside(from: &Path, to: &Path) -> Result<(), ErrorCode> {
    std::fs::rename(from, to).map_err(|_| ErrorCode::WriteFailed)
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

    #[test]
    fn mac_container_temp_rule() {
        assert!(is_mac_container_temp("/Users/a/Library/Containers/com.x.app/Data/tmp/a.hwp"));
        assert!(is_mac_container_temp("/Users/a/Library/Containers/com.x.app/Data/Library/Caches/a/b.hwp"));
        assert!(!is_mac_container_temp("/Users/a/Library/Containers/com.x.app/Data/Documents/a.hwp"));
        assert!(!is_mac_container_temp("/Users/a/Documents/Data/tmp/a.hwp"));
        // 컨테이너 앞쪽의 /Data/tmp/는 세지 않는다.
        assert!(!is_mac_container_temp("/Data/tmp/Library/Containers/com.x/Data/Documents/a.hwp"));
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

    #[cfg(unix)]
    #[test]
    fn commit_new_never_replaces() {
        let dir = scratch("noreplace");
        let p = dir.join("새 이름.hwp");
        // 임시 파일을 써 둔 뒤, 바꿔 넣기 전에 남이 같은 이름을 만든다.
        let staged = stage(&p, b"ours").unwrap();
        std::fs::write(&p, b"theirs").unwrap();
        assert_eq!(staged.commit_new().err(), Some(CommitError::ChangedOnDisk));
        assert_eq!(std::fs::read(&p).unwrap(), b"theirs");
        // 끊어진 링크도 "있는 것"이다.
        let link = dir.join("link.hwp");
        let staged = stage(&link, b"ours").unwrap();
        std::os::unix::fs::symlink(dir.join("없음"), &link).unwrap();
        assert_eq!(staged.commit_new().err(), Some(CommitError::ChangedOnDisk));
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        // 비어 있으면 그대로 생긴다.
        let free = dir.join("free.hwp");
        let st = stage(&free, b"ours").unwrap().commit_new().unwrap();
        assert_eq!(st, stamp(&free).unwrap());
        // 임시 파일은 남지 않는다.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn link_fallback_never_replaces() {
        let dir = scratch("linkfallback");
        let (from, to) = (dir.join("a.tmp"), dir.join("b.hwp"));
        std::fs::write(&from, b"ours").unwrap();
        std::fs::write(&to, b"theirs").unwrap();
        assert_eq!(rename_by_link(&from, &to).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&to).unwrap(), b"theirs");
        std::fs::remove_file(&to).unwrap();
        rename_by_link(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"ours");
        assert!(!from.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
