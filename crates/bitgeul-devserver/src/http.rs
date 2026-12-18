//! 개발 서버의 작은 HTTP/1.1 받기 고리(개발 전용). 연결마다 스레드 하나를 쓴다.
//!
//! 전에 쓰던 tiny_http 0.12는 연결 하나를 일꾼 풀의 일감 하나로 맡기는데, 풀이 쉬는 스레드 수를
//! 줄이기 전에 연결이 또 오면 그 연결은 줄에만 들어가고 알림이 사라졌다. 그러면 다른 keep-alive
//! 연결이 닫힐 때까지 그 연결의 요청이 답 없이 멈췄다. 여기서는 연결마다 스레드를 바로 만든다.
//!
//! 받는 것: 요청 줄 + 머리(`Limits::max_head`까지), `Content-Length` 본문, keep-alive(HTTP/1.1 기본,
//! `Connection: close`면 닫음), 한 연결에서 차례로 오는 요청 여럿, `Expect: 100-continue`.
//! 받지 않는 것: `Transfer-Encoding`(411로 답하고 닫음), HTTP/1.0의 keep-alive(답한 뒤 닫음).

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// 받기 고리의 상한과 시간 제한.
#[derive(Clone, Debug)]
pub struct Limits {
    /// 요청 줄과 머리를 합친 크기 상한(넘으면 431).
    pub max_head: usize,
    /// 본문 상한. 넘으면 본문을 읽지 않고 `Request::body_too_large`로 알린 뒤, 답하고 연결을 닫는다.
    pub max_body: u64,
    /// 읽기 한 번의 시간 제한(쉬는 keep-alive 연결도 이만큼 지나면 닫는다).
    pub idle: Duration,
    /// 쓰기 한 번의 시간 제한.
    pub write: Duration,
    /// 동시에 열어 둘 연결 수 상한. 넘는 새 연결은 바로 닫는다.
    pub max_conns: usize,
}

impl Limits {
    pub fn new(max_body: u64) -> Self {
        Limits {
            max_head: 64 * 1024,
            max_body,
            idle: Duration::from_secs(30),
            write: Duration::from_secs(30),
            max_conns: 64,
        }
    }
}

/// 받은 요청 하나.
pub struct Request {
    pub method: String,
    /// 요청 줄의 대상 그대로(퍼센트 풀기 없음).
    pub target: String,
    headers: Vec<(String, String)>,
    /// 본문. `body_too_large`면 비어 있다.
    pub body: Vec<u8>,
    /// `Content-Length`가 `Limits::max_body`를 넘었는지.
    pub body_too_large: bool,
    /// 본문이 너무 커서 아직 받지 않은 바이트 수(답한 뒤 받아 버린다).
    unread: u64,
}

impl Request {
    /// 이름이 같은(대소문자 무시) 첫 머리의 값.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// 보낼 답. `Content-Length`와 (닫을 때) `Connection: close`는 받기 고리가 붙인다.
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Response { status, headers: Vec::new(), body: body.into() }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

/// 열린 연결 수를 세는 표. 연결 스레드가 끝나면(패닉해도) 줄인다.
struct ConnGuard(Arc<AtomicUsize>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `listener`에서 연결을 받아 연결마다 스레드에서 `handler`를 부른다. 돌아오지 않는다.
/// 요청은 연결마다 차례로, 연결끼리는 나란히 처리된다(`handler`는 여러 스레드에서 동시에 불린다).
pub fn serve<H>(listener: TcpListener, limits: Limits, handler: H)
where
    H: Fn(&Request) -> Response + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    let limits = Arc::new(limits);
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(_) => {
                // 파일 서술자가 모자라는 따위. 잠깐 쉬었다가 다시 받는다.
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        if open.fetch_add(1, Ordering::AcqRel) >= limits.max_conns {
            open.fetch_sub(1, Ordering::AcqRel);
            drop(stream);
            continue;
        }
        let guard = ConnGuard(open.clone());
        let (handler, limits) = (handler.clone(), limits.clone());
        // 스레드를 못 만들면 클로저가 버려지면서 연결이 닫히고 수도 줄어든다.
        let _ = std::thread::Builder::new().name("devserver-conn".into()).spawn(move || {
            let _guard = guard;
            serve_conn(stream, &limits, &*handler);
        });
    }
}

/// 연결 하나를 끝까지 맡는다.
fn serve_conn<H: Fn(&Request) -> Response>(mut stream: TcpStream, limits: &Limits, handler: &H) {
    let _ = stream.set_nodelay(true);
    if stream.set_read_timeout(Some(limits.idle)).is_err() || stream.set_write_timeout(Some(limits.write)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    loop {
        let (req, keep_alive) = match read_request(&mut stream, &mut buf, limits) {
            Ok(Some(r)) => r,
            Ok(None) => return,
            Err(status) => {
                let _ = write_response(&mut stream, &Response::new(status, Vec::new()), false, false);
                close(&mut stream, 0);
                return;
            }
        };
        let (resp, panicked) = match catch_unwind(AssertUnwindSafe(|| handler(&req))) {
            Ok(r) => (r, false),
            Err(_) => (Response::new(500, Vec::new()), true),
        };
        let keep = keep_alive && !panicked && !req.body_too_large;
        if write_response(&mut stream, &resp, req.method == "HEAD", keep).is_err() {
            return;
        }
        if !keep {
            // 본문이 너무 커서 읽지 않았으면 클라이언트가 다 보내도록 받아 버린 뒤 닫는다
            // (안 읽은 채 닫으면 RST가 가서 클라이언트가 답을 못 읽을 수 있다).
            close(&mut stream, req.unread);
            return;
        }
    }
}

/// 쓰기 쪽을 닫고, 아직 올 본문 `unread` 바이트를 (시간 제한 안에서) 받아 버린다.
fn close(stream: &mut TcpStream, unread: u64) {
    let _ = stream.shutdown(Shutdown::Write);
    let _ = io::copy(&mut (&mut *stream).take(unread), &mut io::sink());
}

/// 읽어서 `buf` 끝에 붙인다. 끝(EOF)·시간 초과·오류면 `false`.
fn fill(stream: &mut impl Read, buf: &mut Vec<u8>) -> bool {
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return false,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                return true;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

/// RFC 9110 token 글자.
fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn is_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_tchar)
}

/// 머리 값에 허용하는 글자: 제어 문자는 HT만.
fn value_ok(s: &str) -> bool {
    s.chars().all(|c| c == '\t' || !c.is_control())
}

/// 머리 글(끝의 빈 줄 뺀 것)을 본문 없는 요청과 HTTP 부 버전으로.
fn parse_head(head: &[u8]) -> Result<(Request, u8), u16> {
    let head = std::str::from_utf8(head).map_err(|_| 400u16)?;
    let mut lines = head.split("\r\n");
    let line = lines.next().unwrap_or("");
    let parts: Vec<&str> = line.split(' ').collect();
    let [method, target, version] = parts[..] else { return Err(400) };
    if !is_token(method) || target.is_empty() || !value_ok(target) || target.contains(['\t', ' ']) {
        return Err(400);
    }
    let minor = match version {
        "HTTP/1.1" => 1,
        "HTTP/1.0" => 0,
        v if v.starts_with("HTTP/") => return Err(505),
        _ => return Err(400),
    };
    let mut headers = Vec::new();
    for l in lines {
        // 줄 이어 쓰기(obs-fold)는 받지 않는다.
        if l.starts_with([' ', '\t']) {
            return Err(400);
        }
        let Some((name, value)) = l.split_once(':') else { return Err(400) };
        let value = value.trim_matches([' ', '\t']);
        if !is_token(name) || !value_ok(value) {
            return Err(400);
        }
        headers.push((name.to_string(), value.to_string()));
    }
    let req = Request {
        method: method.to_string(),
        target: target.to_string(),
        headers,
        body: Vec::new(),
        body_too_large: false,
        unread: 0,
    };
    Ok((req, minor))
}

/// 연결 머리 값에 낱말 `token`이 있는지(쉼표로 나뉨, 대소문자 무시).
fn has_token(value: Option<&str>, token: &str) -> bool {
    value.is_some_and(|v| v.split(',').any(|t| t.trim().eq_ignore_ascii_case(token)))
}

/// 요청 하나를 읽는다. `Ok(None)`: 연결이 끝남(EOF·시간 초과). `Err(status)`: 그 상태로 답하고 닫는다.
/// 성공이면 요청과 keep-alive 여부.
fn read_request<S: Read + Write>(
    stream: &mut S,
    buf: &mut Vec<u8>,
    limits: &Limits,
) -> Result<Option<(Request, bool)>, u16> {
    let head_len = loop {
        // 요청 앞의 빈 줄은 건너뛴다(RFC 9112 2.2).
        let skip = buf.iter().take_while(|&&b| b == b'\r' || b == b'\n').count();
        buf.drain(..skip);
        if let Some(end) = find_head_end(buf) {
            break end;
        }
        if buf.len() >= limits.max_head {
            return Err(431);
        }
        if !fill(stream, buf) {
            return Ok(None);
        }
    };
    if head_len > limits.max_head {
        return Err(431);
    }
    let (mut req, minor) = parse_head(&buf[..head_len - 4])?;
    buf.drain(..head_len);

    if req.header("Transfer-Encoding").is_some() {
        return Err(411);
    }
    let mut len: Option<u64> = None;
    for (_, v) in req.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case("Content-Length")) {
        if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
            return Err(400);
        }
        let n: u64 = v.parse().map_err(|_| 400u16)?;
        if len.is_some_and(|m| m != n) {
            return Err(400);
        }
        len = Some(n);
    }
    let len = len.unwrap_or(0);
    let expect_continue = match req.header("Expect") {
        None => false,
        Some(v) if v.eq_ignore_ascii_case("100-continue") => minor == 1,
        Some(_) => return Err(417),
    };
    let keep_alive = minor == 1 && !has_token(req.header("Connection"), "close");

    if len > limits.max_body {
        req.body_too_large = true;
        // 이미 받은 몫은 버린다(연결은 답한 뒤 닫는다). 나머지는 `close`가 받아 버린다.
        req.unread = len.saturating_sub(buf.len() as u64);
        buf.clear();
        return Ok(Some((req, false)));
    }
    let len = len as usize;
    if expect_continue && len > buf.len() && stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() {
        return Ok(None);
    }
    while buf.len() < len {
        if !fill(stream, buf) {
            return Ok(None);
        }
    }
    req.body = buf.drain(..len).collect();
    Ok(Some((req, keep_alive)))
}

fn reason(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        411 => "Length Required",
        413 => "Payload Too Large",
        417 => "Expectation Failed",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

/// 답을 쓴다. 머리에 CR·LF가 든 것은 빼고 쓴다(머리 끼워 넣기 방어).
fn write_response(w: &mut impl Write, resp: &Response, head_only: bool, keep: bool) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {} {}\r\n", resp.status, reason(resp.status));
    for (n, v) in &resp.headers {
        if n.contains(['\r', '\n']) || v.contains(['\r', '\n']) {
            continue;
        }
        head.push_str(&format!("{n}: {v}\r\n"));
    }
    let bodyless = matches!(resp.status, 100..=199 | 204 | 304);
    if !bodyless {
        head.push_str(&format!("Content-Length: {}\r\n", resp.body.len()));
    }
    if !keep {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    if bodyless || head_only || resp.body.is_empty() {
        w.write_all(head.as_bytes())?;
    } else if resp.body.len() <= 64 * 1024 {
        // 작은 답은 한 번에 보낸다.
        let mut out = head.into_bytes();
        out.extend_from_slice(&resp.body);
        w.write_all(&out)?;
    } else {
        w.write_all(head.as_bytes())?;
        w.write_all(&resp.body)?;
    }
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    const WAIT: Duration = Duration::from_secs(5);

    fn start<H>(limits: Limits, handler: H) -> SocketAddr
    where
        H: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || serve(listener, limits, handler));
        addr
    }

    /// 대상·본문을 그대로 돌려주는 처리기. 본문이 상한을 넘었으면 413.
    fn echo(req: &Request) -> Response {
        if req.body_too_large {
            return Response::new(413, "too large");
        }
        let mut body = format!("{} {}|", req.method, req.target).into_bytes();
        body.extend_from_slice(&req.body);
        Response::new(200, body).with_header("Content-Type", "text/plain; charset=utf-8")
    }

    fn limits() -> Limits {
        Limits { idle: Duration::from_secs(10), ..Limits::new(1024) }
    }

    struct Resp {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Resp {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
        }
        fn text(&self) -> String {
            String::from_utf8(self.body.clone()).unwrap()
        }
    }

    struct Client {
        stream: TcpStream,
        buf: Vec<u8>,
    }

    impl Client {
        fn connect(addr: SocketAddr) -> Client {
            let stream = TcpStream::connect(addr).unwrap();
            stream.set_read_timeout(Some(WAIT)).unwrap();
            Client { stream, buf: Vec::new() }
        }

        fn send(&mut self, bytes: &[u8]) {
            self.stream.write_all(bytes).unwrap();
        }

        fn post(&mut self, target: &str, body: &str) {
            let req = format!(
                "POST {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            self.send(req.as_bytes());
        }

        /// 답 하나를 읽는다(시간 안에 못 받으면 패닉).
        fn recv(&mut self) -> Resp {
            let end = loop {
                if let Some(e) = find_head_end(&self.buf) {
                    break e;
                }
                assert!(fill(&mut self.stream, &mut self.buf), "답의 머리를 받지 못했다");
            };
            let head = String::from_utf8(self.buf[..end - 4].to_vec()).unwrap();
            self.buf.drain(..end);
            let mut lines = head.split("\r\n");
            let status: u16 = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
            let headers: Vec<(String, String)> = lines
                .map(|l| {
                    let (n, v) = l.split_once(": ").unwrap();
                    (n.to_string(), v.to_string())
                })
                .collect();
            let len: usize = headers
                .iter()
                .find(|(n, _)| n == "Content-Length")
                .map(|(_, v)| v.parse().unwrap())
                .unwrap_or(0);
            while self.buf.len() < len {
                assert!(fill(&mut self.stream, &mut self.buf), "답의 본문을 받지 못했다");
            }
            let body = self.buf.drain(..len).collect();
            Resp { status, headers, body }
        }

        /// 서버가 연결을 닫았는지(시간 안에 EOF가 오는지).
        fn closed(&mut self) -> bool {
            let mut b = [0u8; 64];
            loop {
                match self.stream.read(&mut b) {
                    Ok(0) => return true,
                    Ok(_) => continue,
                    Err(e) if e.kind() == io::ErrorKind::ConnectionReset => return true,
                    Err(_) => return false,
                }
            }
        }
    }

    #[test]
    fn one_request() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        c.post("/cmd/app_info", "null");
        let r = c.recv();
        assert_eq!(r.status, 200);
        assert_eq!(r.text(), "POST /cmd/app_info|null");
        assert_eq!(r.header("Content-Type"), Some("text/plain; charset=utf-8"));
        assert_eq!(r.header("Connection"), None, "keep-alive면 Connection 머리를 붙이지 않는다");
    }

    #[test]
    fn three_requests_on_one_connection() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        for i in 0..3 {
            c.post(&format!("/cmd/n{i}"), &format!("{{\"i\":{i}}}"));
            assert_eq!(c.recv().text(), format!("POST /cmd/n{i}|{{\"i\":{i}}}"));
        }
    }

    #[test]
    fn pipelined_requests_in_one_write() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        c.send(
            b"POST /a HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\n\r\nAPOST /b HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\n\r\nB",
        );
        assert_eq!(c.recv().text(), "POST /a|A");
        assert_eq!(c.recv().text(), "POST /b|B");
    }

    /// 처리기 안에서 "같은 때 들어와 있는 요청 수"를 세는 장치. 시계가 아니라 구조로 나란함을 본다.
    /// `n`개가 모두 들어올 때까지(또는 `DEADLINE`) 붙들어 두므로, 줄 세워 처리하면 최댓값이 `n`에 못 미친다.
    struct Gate {
        arrived: AtomicUsize,
        inside: AtomicUsize,
        max_inside: AtomicUsize,
    }

    impl Gate {
        const DEADLINE: Duration = Duration::from_secs(10);

        fn new() -> Gate {
            Gate { arrived: AtomicUsize::new(0), inside: AtomicUsize::new(0), max_inside: AtomicUsize::new(0) }
        }

        /// 들어왔다고 알리고, `n`개가 들어올 때까지 기다린 뒤 나간다. 기한에 걸려 풀렸으면 false.
        fn pass(&self, n: usize) -> bool {
            let now = self.inside.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_inside.fetch_max(now, Ordering::SeqCst);
            self.arrived.fetch_add(1, Ordering::SeqCst);
            let end = Instant::now() + Self::DEADLINE;
            let mut all = true;
            while self.arrived.load(Ordering::SeqCst) < n {
                if Instant::now() >= end {
                    all = false;
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            self.inside.fetch_sub(1, Ordering::SeqCst);
            all
        }
    }

    /// 바로 tiny_http에서 멈추던 꼴: keep-alive 연결 여럿을 열어 둔 채 각각 요청한다.
    /// (가) 8개 모두 답을 받는다. (나) 두 번째 바퀴의 8개가 나란히 처리된다(같은 때 8개가 처리기 안에 있었다).
    #[test]
    fn eight_open_connections_all_answered() {
        const N: usize = 8;
        assert!(limits().max_conns >= N, "서버 한도가 연결 {N}개를 같은 때 허락해야 이 시험이 성립한다");
        let gate = Arc::new(Gate::new());
        let g = gate.clone();
        let addr = start(limits(), move |req: &Request| {
            // 첫 바퀴(/r1)는 그냥 답한다. 두 번째 바퀴(/r2)만 8개가 모일 때까지 붙든다.
            if req.target.starts_with("/r2/") {
                g.pass(N);
            }
            echo(req)
        });
        let mut clients: Vec<Client> = (0..N).map(|_| Client::connect(addr)).collect();
        for c in &clients {
            // 느린 기계에서도 헛실패하지 않게 넉넉히(처리기의 기한보다 길게).
            c.stream.set_read_timeout(Some(Gate::DEADLINE * 2)).unwrap();
        }
        // 한 바퀴: 연결을 모두 열어 둔 채 하나씩.
        for (i, c) in clients.iter_mut().enumerate() {
            c.post(&format!("/r1/{i}"), "x");
            assert_eq!(c.recv().text(), format!("POST /r1/{i}|x"));
        }
        // 두 바퀴: 모두 한꺼번에 보내고 받는다.
        for (i, c) in clients.iter_mut().enumerate() {
            c.post(&format!("/r2/{i}"), "y");
        }
        let handles: Vec<_> = clients
            .into_iter()
            .enumerate()
            .map(|(i, mut c)| std::thread::spawn(move || assert_eq!(c.recv().text(), format!("POST /r2/{i}|y"))))
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(
            gate.max_inside.load(Ordering::SeqCst),
            N,
            "두 번째 바퀴의 요청 {N}개가 같은 때 처리기 안에 있어야 한다(줄 세워 처리하거나 연결 한도가 모자라면 못 채운다)"
        );
    }

    #[test]
    fn handler_runs_in_parallel_across_connections() {
        // 한 연결의 느린 요청이 다른 연결의 요청을 막지 않는다(tiny_http 시절과 같은 성질).
        // 느린 요청은 빠른 요청이 처리될 때까지 처리기 안에서 기다린다 — 막혔다면 기한까지 풀리지 않는다.
        let slow_in = Arc::new(AtomicBool::new(false));
        let fast_done = Arc::new(AtomicBool::new(false));
        let slow_saw_fast = Arc::new(AtomicBool::new(false));
        let (si, fd, ss) = (slow_in.clone(), fast_done.clone(), slow_saw_fast.clone());
        let addr = start(limits(), move |req: &Request| {
            if req.target == "/slow" {
                si.store(true, Ordering::SeqCst);
                let end = Instant::now() + Gate::DEADLINE;
                while !fd.load(Ordering::SeqCst) && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(2));
                }
                ss.store(fd.load(Ordering::SeqCst), Ordering::SeqCst);
            } else if req.target == "/fast" {
                fd.store(true, Ordering::SeqCst);
            }
            echo(req)
        });
        let mut slow = Client::connect(addr);
        slow.stream.set_read_timeout(Some(Gate::DEADLINE * 2)).unwrap();
        slow.post("/slow", "");
        let end = Instant::now() + Gate::DEADLINE;
        while !slow_in.load(Ordering::SeqCst) {
            assert!(Instant::now() < end, "느린 요청이 처리기에 들어오지 않았다");
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut fast = Client::connect(addr);
        fast.stream.set_read_timeout(Some(Gate::DEADLINE * 2)).unwrap();
        fast.post("/fast", "");
        assert_eq!(fast.recv().text(), "POST /fast|");
        assert_eq!(slow.recv().text(), "POST /slow|");
        assert!(
            slow_saw_fast.load(Ordering::SeqCst),
            "느린 요청이 처리기 안에 있는 동안 빠른 요청이 처리돼야 한다(막혔다면 기한에 걸려 풀린다)"
        );
    }

    #[test]
    fn body_arrives_in_pieces() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        c.send(b"POST /p HTTP/1.1\r\nHost: x\r\nContent-Length: 10\r\n\r\n012");
        std::thread::sleep(Duration::from_millis(50));
        c.send(b"345");
        std::thread::sleep(Duration::from_millis(50));
        c.send(b"6789");
        assert_eq!(c.recv().text(), "POST /p|0123456789");
    }

    #[test]
    fn head_split_across_reads() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        c.send(b"POST /h HTTP/1.1\r\nHo");
        std::thread::sleep(Duration::from_millis(50));
        c.send(b"st: x\r\nContent-Length: 2\r\n\r");
        std::thread::sleep(Duration::from_millis(50));
        c.send(b"\nok");
        assert_eq!(c.recv().text(), "POST /h|ok");
    }

    #[test]
    fn body_over_limit_is_flagged_and_connection_closed() {
        let addr = start(Limits { max_body: 16, ..limits() }, echo);
        let mut c = Client::connect(addr);
        let body = "z".repeat(40_000);
        c.post("/big", &body);
        let r = c.recv();
        assert_eq!(r.status, 413);
        assert_eq!(r.text(), "too large");
        assert_eq!(r.header("Connection"), Some("close"));
        assert!(c.closed());
        // 상한 바로 아래는 받는다.
        let mut c = Client::connect(addr);
        c.post("/ok", &"z".repeat(16));
        assert_eq!(c.recv().status, 200);
    }

    #[test]
    fn bad_request_line_gets_400_and_close() {
        let addr = start(limits(), echo);
        for bad in [
            &b"GARBAGE\r\n\r\n"[..],
            b"GET  / HTTP/1.1\r\n\r\n",
            b"GET / FTP/1.0\r\n\r\n",
            b"G(T / HTTP/1.1\r\n\r\n",
            b"GET / HTTP/1.1\r\nno colon\r\n\r\n",
            b"GET / HTTP/1.1\r\nBad Name: x\r\n\r\n",
            b"GET / HTTP/1.1\r\nA: b\r\n folded\r\n\r\n",
            b"GET / HTTP/1.1\r\nA: b\nInjected: c\r\n\r\n",
            b"GET /\xff HTTP/1.1\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: 1x\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab",
        ] {
            let mut c = Client::connect(addr);
            c.send(bad);
            let r = c.recv();
            assert_eq!(r.status, 400, "{:?}", String::from_utf8_lossy(bad));
            assert_eq!(r.header("Connection"), Some("close"));
            assert!(c.closed());
        }
        let mut c = Client::connect(addr);
        c.send(b"GET / HTTP/2.0\r\n\r\n");
        assert_eq!(c.recv().status, 505);
    }

    #[test]
    fn connection_close_is_honored() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        c.send(b"POST /c HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 1\r\n\r\nq");
        let r = c.recv();
        assert_eq!(r.text(), "POST /c|q");
        assert_eq!(r.header("Connection"), Some("close"));
        assert!(c.closed());
        // HTTP/1.0도 답한 뒤 닫는다.
        let mut c = Client::connect(addr);
        c.send(b"GET /old HTTP/1.0\r\n\r\n");
        assert_eq!(c.recv().text(), "GET /old|");
        assert!(c.closed());
    }

    #[test]
    fn chunked_request_is_rejected() {
        let called = Arc::new(AtomicBool::new(false));
        let flag = called.clone();
        let addr = start(limits(), move |req: &Request| {
            flag.store(true, Ordering::SeqCst);
            echo(req)
        });
        let mut c = Client::connect(addr);
        c.send(b"POST /t HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n");
        assert_eq!(c.recv().status, 411);
        assert!(c.closed());
        assert!(!called.load(Ordering::SeqCst), "처리기를 부르지 않는다");
    }

    #[test]
    fn idle_connection_is_closed_after_timeout() {
        let idle = Duration::from_millis(300);
        let addr = start(Limits { idle, ..limits() }, echo);
        let mut c = Client::connect(addr);
        c.post("/i", "");
        assert_eq!(c.recv().status, 200);
        let t = Instant::now();
        assert!(c.closed());
        let e = t.elapsed();
        // 끊기기 전에는 살아 있었다(제한 시간의 2/3는 지나서야 끊긴다). 위쪽은 느린 기계를 위해 넉넉히:
        // 닫힘은 클라이언트 읽기 기한(WAIT) 안에 와야 한다.
        assert!(e >= idle * 2 / 3 && e < WAIT, "{e:?}");
        // 머리를 반만 보내고 멈춘 연결도.
        let mut c = Client::connect(addr);
        c.send(b"POST /half HTTP/1.1\r\nHo");
        assert!(c.closed());
    }

    #[test]
    fn korean_target_and_body_are_utf8() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        let body = r#"{"text":"한글 본문 ✓"}"#;
        c.post("/cmd/한글", body);
        let r = c.recv();
        assert_eq!(r.status, 200);
        let want = format!("POST /cmd/한글|{body}");
        assert_eq!(r.text(), want);
        assert_eq!(r.header("Content-Length"), Some(want.len().to_string().as_str()), "바이트 수");
    }

    #[test]
    fn expect_100_continue() {
        let addr = start(limits(), echo);
        let mut c = Client::connect(addr);
        c.send(b"POST /e HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: 3\r\n\r\n");
        let r = c.recv();
        assert_eq!(r.status, 100);
        c.send(b"abc");
        assert_eq!(c.recv().text(), "POST /e|abc");
        let mut c = Client::connect(addr);
        c.send(b"POST /e HTTP/1.1\r\nHost: x\r\nExpect: something\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(c.recv().status, 417);
    }

    #[test]
    fn headers_pass_through_exactly() {
        let addr = start(limits(), |req: &Request| {
            Response::new(204, Vec::new())
                .with_header("Access-Control-Allow-Origin", req.header("origin").unwrap_or("-"))
                .with_header("Vary", "Origin")
                .with_header("Bad", "a\r\nInjected: 1")
        });
        let mut c = Client::connect(addr);
        c.send(b"OPTIONS /cmd/x HTTP/1.1\r\nHost: x\r\nORIGIN:   http://localhost:5173  \r\n\r\n");
        let r = c.recv();
        assert_eq!(r.status, 204);
        assert_eq!(
            r.headers,
            vec![
                ("Access-Control-Allow-Origin".to_string(), "http://localhost:5173".to_string()),
                ("Vary".to_string(), "Origin".to_string()),
            ],
            "204에는 Content-Length가 없고, CR·LF가 든 머리는 빠진다"
        );
    }

    #[test]
    fn header_too_large_gets_431() {
        let addr = start(Limits { max_head: 256, ..limits() }, echo);
        let mut c = Client::connect(addr);
        c.send(format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(400)).as_bytes());
        assert_eq!(c.recv().status, 431);
        assert!(c.closed());
    }

    #[test]
    fn handler_panic_does_not_kill_server() {
        let addr = start(limits(), |req: &Request| {
            if req.target == "/boom" {
                panic!("시험용 패닉");
            }
            echo(req)
        });
        let mut c = Client::connect(addr);
        c.post("/boom", "");
        assert_eq!(c.recv().status, 500);
        assert!(c.closed());
        let mut c = Client::connect(addr);
        c.post("/after", "");
        assert_eq!(c.recv().text(), "POST /after|");
    }

    #[test]
    fn connections_over_cap_are_closed() {
        let addr = start(Limits { max_conns: 2, ..limits() }, echo);
        let mut a = Client::connect(addr);
        let mut b = Client::connect(addr);
        a.post("/a", "");
        b.post("/b", "");
        assert_eq!(a.recv().status, 200);
        assert_eq!(b.recv().status, 200);
        let mut over = Client::connect(addr);
        assert!(over.closed(), "상한을 넘는 연결은 바로 닫는다");
        // 하나가 닫히면 다시 받는다.
        drop(a);
        let t = Instant::now();
        loop {
            let mut c = Client::connect(addr);
            let _ = c.stream.write_all(b"POST /again HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n");
            if fill(&mut c.stream, &mut c.buf) {
                assert_eq!(c.recv().text(), "POST /again|");
                break;
            }
            assert!(t.elapsed() < WAIT * 2, "닫힌 연결 몫이 돌아오지 않았다");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 개발 서버의 `handle`을 진짜 소켓 너머로: 머리 이름·값·차례가 tiny_http 시절 `handle`이 붙이던 그대로.
    #[test]
    fn devserver_handle_headers_over_socket() {
        let core = bitgeul_core::commands::Core::with_fixture_root(std::path::PathBuf::from("/nonexistent-bitgeul-root"));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let port = addr.port();
        std::thread::spawn(move || serve(listener, Limits::new(crate::MAX_BODY), move |r| crate::handle(&core, port, r)));
        let mut c = Client::connect(addr);
        let cors = |len: usize| {
            vec![
                ("Content-Type".to_string(), "application/json; charset=utf-8".to_string()),
                ("Access-Control-Allow-Origin".to_string(), "http://127.0.0.1:5173".to_string()),
                ("Access-Control-Allow-Methods".to_string(), "POST, OPTIONS".to_string()),
                ("Access-Control-Allow-Headers".to_string(), "Content-Type".to_string()),
                ("Vary".to_string(), "Origin".to_string()),
            ]
            .into_iter()
            .chain((len != usize::MAX).then(|| ("Content-Length".to_string(), len.to_string())))
            .collect::<Vec<_>>()
        };
        // 앞머리(요청 줄 + Host + Origin)에 나머지 머리를 붙인다.
        let head = |method: &str, rest: &str| {
            format!("{method} /cmd/app_info HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:5173\r\n{rest}\r\n")
        };
        c.send(head("OPTIONS", "Access-Control-Request-Method: POST\r\n").as_bytes());
        let r = c.recv();
        assert_eq!(r.status, 204);
        assert_eq!(r.headers, cors(usize::MAX));
        let body = "null";
        let rest = format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len());
        c.send(format!("{}{body}", head("POST", &rest)).as_bytes());
        let r = c.recv();
        assert_eq!(r.status, 200);
        assert_eq!(r.headers, cors(r.body.len()));
        let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["name"], "빛글");
        // 상한을 넘는 본문은 지금처럼 400 BAD_ARGS(CORS 머리도 붙는다). 그 뒤 연결을 닫는다.
        let mut c = Client::connect(addr);
        c.send(head("POST", &format!("Content-Length: {}\r\n", crate::MAX_BODY + 1)).as_bytes());
        let r = c.recv();
        assert_eq!(r.status, 400);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&r.body).unwrap()["error"]["code"], "BAD_ARGS");
        assert_eq!(r.header("Access-Control-Allow-Origin"), Some("http://127.0.0.1:5173"));
        assert_eq!(r.header("Connection"), Some("close"));
        // 남의 Host는 403.
        let mut c = Client::connect(addr);
        c.send(b"POST /cmd/app_info HTTP/1.1\r\nHost: evil.com\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(c.recv().status, 403);
    }

    #[test]
    fn parse_head_keeps_raw_target_and_first_header_wins() {
        let (req, minor) =
            parse_head(b"POST /cmd/a%20b?x=1 HTTP/1.1\r\nHost: 127.0.0.1:8787\r\nhost: evil\r\nX-Empty:").unwrap();
        assert_eq!((req.method.as_str(), req.target.as_str(), minor), ("POST", "/cmd/a%20b?x=1", 1));
        assert_eq!(req.header("HOST"), Some("127.0.0.1:8787"));
        assert_eq!(req.header("x-empty"), Some(""));
        assert_eq!(req.header("Origin"), None);
    }
}
