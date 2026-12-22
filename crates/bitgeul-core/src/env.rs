//! 환경 변수 위생. 조판이 사용자 환경에 따라 달라지지 않게 `RHWP_*`를 지운다.

/// 이름이 `RHWP_`로 시작하는 환경 변수를 모두 지운다. 스레드를 만들기 전에 한 번 부른다.
pub fn scrub_rhwp_env() {
    // 지우는 동안 목록이 바뀌지 않게 이름을 먼저 모은다. 유니코드가 아닌 이름도 다룬다.
    let names: Vec<std::ffi::OsString> = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| k.as_encoded_bytes().starts_with(b"RHWP_"))
        .collect();
    for name in names {
        std::env::remove_var(name);
    }
}

/// 답하지 않는 세션 버스 대신 넣는 주소. 어느 것도 만들 수 없는 자리라 붙기가 바로 실패한다.
#[cfg(target_os = "linux")]
const NO_BUS: &str = "unix:path=/dev/null/bitgeul-no-bus";

/// 세션 버스가 답을 기다리는 한도.
#[cfg(target_os = "linux")]
const BUS_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// `DBUS_SESSION_BUS_ADDRESS`의 버스가 답하지 않으면(소켓은 있는데 조용함) 이 프로세스에서는 버스가 없는 것과
/// 같게 만든다. 그대로 두면 GTK·single-instance가 끝없이 기다려 창이 뜨지 않는다. 스레드를 만들기 전에 한 번 부른다.
/// 주소가 없거나, 답하거나, 바로 실패하거나, 모르는 방식이면 아무것도 바꾸지 않는다.
#[cfg(target_os = "linux")]
pub fn drop_silent_session_bus() {
    let Ok(address) = std::env::var("DBUS_SESSION_BUS_ADDRESS") else {
        return;
    };
    if bus_is_silent(&address, BUS_LIMIT) {
        eprintln!("빛글: 세션 버스가 {BUS_LIMIT:?} 안에 답하지 않아 버스 없이 시작합니다");
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", NO_BUS);
    }
}

/// 주소(`;`로 여럿)를 모두 두드려 봤을 때 답하는 것도 바로 실패 아닌 다른 것도 없이, 조용한 것이 하나라도 있는가.
#[cfg(target_os = "linux")]
fn bus_is_silent(address: &str, limit: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + limit;
    let mut silent = false;
    for one in address.split(';').filter(|a| !a.is_empty()) {
        let Some((name, is_abstract)) = unix_socket_of(one) else {
            return false;
        };
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match knock(&name, is_abstract, left.max(std::time::Duration::from_millis(1))) {
            Ok(true) => return false,
            Ok(false) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => silent = true,
            Err(_) => {}
        }
    }
    silent
}

/// `unix:path=…` / `unix:abstract=…`의 소켓 이름(`%xx`를 푼 바이트)과 추상 이름인지. 그 밖은 `None`.
#[cfg(target_os = "linux")]
fn unix_socket_of(address: &str) -> Option<(Vec<u8>, bool)> {
    address.strip_prefix("unix:")?.split(',').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        let is_abstract = match k {
            "path" => false,
            "abstract" => true,
            _ => return None,
        };
        let mut out = Vec::with_capacity(v.len());
        let mut bytes = v.bytes();
        while let Some(b) = bytes.next() {
            if b == b'%' {
                let hex = [bytes.next()?, bytes.next()?];
                out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
            } else {
                out.push(b);
            }
        }
        Some((out, is_abstract))
    })
}

/// 버스에 붙어 인증 첫 줄을 보내고 한 바이트라도 받는지 본다. 붙기·쓰기·읽기 모두 `limit`을 넘기지 않는다
/// (듣기만 하는 소켓은 밀린 연결이 차면 붙기부터 멈추므로 붙기 전에 한도를 건다).
#[cfg(target_os = "linux")]
fn knock(name: &[u8], is_abstract: bool, limit: std::time::Duration) -> std::io::Result<bool> {
    use std::io::{Error, ErrorKind, Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;

    // SAFETY: 정수만 넘긴다.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: 방금 만든, 아무도 갖지 않은 손잡이다.
    let mut sock = UnixStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
    sock.set_write_timeout(Some(limit))?;
    sock.set_read_timeout(Some(limit))?;
    // SAFETY: 모든 바이트가 0이어도 올바른 `sockaddr_un`이다.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    // 추상 이름은 앞에 NUL 하나, 경로는 뒤에 NUL 하나.
    let skip = usize::from(is_abstract);
    if name.len() + 1 > addr.sun_path.len() {
        return Err(ErrorKind::InvalidInput.into());
    }
    for (dst, src) in addr.sun_path[skip..].iter_mut().zip(name) {
        *dst = *src as libc::c_char;
    }
    let len = std::mem::offset_of!(libc::sockaddr_un, sun_path) + name.len() + 1;
    // SAFETY: `addr`은 살아 있고 `len`은 그 크기를 넘지 않는다.
    let rc = unsafe { libc::connect(sock.as_raw_fd(), std::ptr::addr_of!(addr).cast(), len as libc::socklen_t) };
    if rc != 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: 인자 없는 호출.
    let uid = unsafe { libc::geteuid() };
    let hex: String = uid.to_string().bytes().map(|b| format!("{b:02x}")).collect();
    sock.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
    Ok(sock.read(&mut [0u8; 1])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn silent_bus_is_told_apart_within_the_limit() {
        use std::io::{Read, Write};
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixListener};
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let limit = Duration::from_millis(300);
        let at = |name: &str| format!("unix:path={},guid=0123", dir.path().join(name).display());

        // 듣기만 하고 답하지 않는다.
        let _dead = UnixListener::bind(dir.path().join("dead")).unwrap();
        let start = Instant::now();
        assert!(bus_is_silent(&at("dead"), limit));
        assert!(start.elapsed() < limit * 3);

        // 추상 이름 공간도 같다.
        let abs = format!("bitgeul-bus-test-{}", std::process::id());
        let _dead_abs = UnixListener::bind_addr(&SocketAddr::from_abstract_name(abs.as_bytes()).unwrap()).unwrap();
        assert!(bus_is_silent(&format!("unix:abstract={abs}"), limit));

        // 인증에 답하는 버스.
        let live = UnixListener::bind(dir.path().join("live")).unwrap();
        let server = std::thread::spawn(move || {
            let (mut c, _) = live.accept().unwrap();
            let mut buf = [0u8; 64];
            let n = c.read(&mut buf).unwrap();
            assert!(buf[..n].starts_with(b"\0AUTH EXTERNAL "));
            c.write_all(b"OK 0123456789abcdef\r\n").unwrap();
        });
        let start = Instant::now();
        assert!(!bus_is_silent(&at("live"), limit));
        assert!(start.elapsed() < Duration::from_millis(50));
        server.join().unwrap();

        // 바로 실패하는 주소, 모르는 방식, 여러 주소 가운데 하나라도 다른 것이면 그대로 둔다.
        assert!(!bus_is_silent(&at("없음"), limit));
        assert!(!bus_is_silent("tcp:host=localhost,port=1", limit));
        assert!(!bus_is_silent("disabled:", limit));
        assert!(!bus_is_silent("", limit));
        assert!(!bus_is_silent(&format!("{};tcp:host=localhost,port=1", at("dead")), limit));
        // `%2d`처럼 적은 글자도 푼다.
        let _dead2 = UnixListener::bind(dir.path().join("de-ad")).unwrap();
        assert!(bus_is_silent(&at("de%2dad"), limit));
    }

    #[test]
    fn scrub_removes_only_rhwp_vars() {
        std::env::set_var("RHWP_BITGEUL_TEST_X", "1");
        std::env::set_var("RHWP_BITGEUL_TEST_Y", "2");
        std::env::set_var("BITGEUL_ENV_TEST_KEEP", "3");
        scrub_rhwp_env();
        assert!(std::env::var_os("RHWP_BITGEUL_TEST_X").is_none());
        assert!(std::env::var_os("RHWP_BITGEUL_TEST_Y").is_none());
        assert_eq!(std::env::var("BITGEUL_ENV_TEST_KEEP").unwrap(), "3");
        assert!(std::env::var_os("PATH").is_some());
    }
}
