//! 문서에 든 링크의 주소를 브라우저에 넘겨도 되는지 가린다. 문서는 믿지 않는 입력이다: `http`·`https`·`mailto`만 열고, 파일
//! 경로나 다른 프로그램을 부르는 주소는 열지 않는다. 여는 일은 앱(`src-tauri`)이 하고, 사용자에게 주소를 보이고 물은 뒤에만 한다.

use crate::protocol::LinkAt;

/// 이보다 긴 주소는 열지 않는다(바이트).
pub const URL_MAX: usize = 4_096;

/// 여는 곳(호스트와 포트)이 이보다 길면 열지 않는다(글자). 카드에 늘 다 보여야 한다.
pub const HOST_MAX: usize = 100;

/// 브라우저(메일 프로그램)에 넘길 주소. 열지 않을 주소면 `None`. 돌려준 주소는 ASCII이고 빈칸·따옴표·제어 글자가 없으며, 다시
/// 넣으면 그대로 나온다.
pub fn openable(address: &str) -> Option<String> {
    cleared(address).map(|(url, _)| url)
}

/// 문서에 적힌 주소를 화면에 줄 꼴로: 넘길 주소와 여는 곳, 열지 않으면 그 까닭.
pub fn describe(address: String) -> LinkAt {
    match cleared(&address) {
        Some((url, host)) => LinkAt { address, url: Some(url), host, odd: false, to: None },
        None => {
            let scheme = address.trim_matches(' ').split_once(':').map(|(s, _)| s.to_ascii_lowercase());
            let odd = scheme.is_some_and(|s| ["http", "https", "mailto"].contains(&s.as_str()));
            LinkAt { address, url: None, host: None, odd, to: None }
        }
    }
}

/// 넘길 주소와, 웹 주소면 여는 곳.
fn cleared(address: &str) -> Option<(String, Option<String>)> {
    let address = address.trim_matches(' ');
    if address.len() > URL_MAX || address.chars().any(|c| c.is_control() || c == '\\' || is_hidden(c)) {
        return None;
    }
    let (scheme, rest) = address.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    let (url, host) = match scheme.as_str() {
        "http" | "https" => {
            let rest = rest.strip_prefix("//")?;
            let (host, tail) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
            // 브라우저는 호스트의 `%XX`를 풀어 읽는다. 푼 것을 보고, 푼 것을 넘긴다.
            let host = unescaped(host).filter(|h| is_host(h))?;
            (format!("{scheme}://{}{}", escaped(&host), escaped(tail)), Some(host))
        }
        "mailto" => {
            let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
            if !are_mailboxes(to) {
                return None;
            }
            // 메일 프로그램에 따라 파일을 붙이는 머리(`attach`)가 있다. 글과 받는 사람만 채우는 것만 받는다.
            let known = |kv: &str| {
                let (key, value) = kv.split_once('=').unwrap_or((kv, ""));
                match key.to_ascii_lowercase().as_str() {
                    "subject" | "body" => true,
                    "to" | "cc" | "bcc" => value.is_empty() || are_mailboxes(value),
                    _ => false,
                }
            };
            if !query.is_empty() && !query.split('&').all(known) {
                return None;
            }
            (format!("{scheme}:{}", escaped(rest)), None)
        }
        _ => return None,
    };
    (url.len() <= URL_MAX).then_some((url, host))
}

/// 카드에 보이는 그대로가 가는 곳인 호스트(포트까지)인가. 받을 글자만 정해 둔다: 영문·숫자·`-`·`_`·`.`과 한글 음절. `http://믿을.곳@다른.곳/`의
/// `@`, 빗금을 닮은 글자, 다른 문자의 닮은 글자(키릴 а)는 모두 여기서 걸린다.
fn is_host(host: &str) -> bool {
    if host.chars().count() > HOST_MAX {
        return false;
    }
    let (name, port) = match host.strip_prefix('[') {
        Some(rest) => {
            let Some((v6, port)) = rest.split_once(']') else { return false };
            if v6.is_empty() || !v6.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '.')) {
                return false;
            }
            (None, port)
        }
        None => {
            let (name, port) = host.split_at(host.find(':').unwrap_or(host.len()));
            (Some(name), port)
        }
    };
    let port = port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
    port && name.is_none_or(is_name)
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(['.', '-']) && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') || is_hangul(c))
}

/// 쉼표로 이은 메일 주소들인가. 하나라도 이상하면 아니다.
fn are_mailboxes(list: &str) -> bool {
    let one = |a: &str| {
        a.trim_matches(' ').split_once('@').is_some_and(|(who, at)| {
            let letters = who.chars().all(|c| is_hangul(c) || c.is_ascii_graphic());
            !who.is_empty() && !who.starts_with(['/', '-']) && letters && at.chars().count() <= HOST_MAX && is_name(at)
        })
    };
    unescaped(list).is_some_and(|l| l.split(',').all(one))
}

/// 한글 음절. 홀로 선 자모(`ㅣ`·`ㅡ`)와 조합용 자모는 다른 글자를 닮아 뺀다.
fn is_hangul(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// `%XX`를 푼다. 꼴이 틀렸거나 UTF-8이 아니면 `None`.
pub(crate) fn unescaped(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut half = || char::from(bytes.next()?).to_digit(16);
        out.push((half()? * 16 + half()?) as u8);
    }
    String::from_utf8(out).ok()
}

/// 주소에 그대로 둘 수 없는 바이트를 `%XX`로 적는다. 이미 있는 `%`는 그대로 둔다.
fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'`' | b'^' | b'{' | b'|' | b'}') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 보이지 않거나 글의 방향을 뒤집어, 보이는 글과 든 글을 다르게 하는 글자. 한글 채움 글자와 태그 글자도 든다.
/// 앞 글자의 그림을 고르는 글자(U+FE00~FE0F)는 아니다.
pub(crate) fn is_hidden(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}'
        | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_and_mail_addresses_open() {
        for (address, url) in [
            ("https://example.com", "https://example.com"),
            (" HTTP://example.com:8080/a?b=1&c=2#d ", "http://example.com:8080/a?b=1&c=2#d"),
            ("https://예시.한국/길 하나?q=가", "https://%EC%98%88%EC%8B%9C.%ED%95%9C%EA%B5%AD/%EA%B8%B8%20%ED%95%98%EB%82%98?q=%EA%B0%80"),
            ("https://example.com/a'b\"c", "https://example.com/a%27b%22c"),
            ("https://example.com/%20", "https://example.com/%20"),
            ("https://ex%61mple.com%3A80/%61", "https://example.com:80/%61"),
            ("http://[::1]:80/", "http://[::1]:80/"),
            ("https://my_site-1.example.com?a", "https://my_site-1.example.com?a"),
            ("https://example.com/가⁄나", "https://example.com/%EA%B0%80%E2%81%84%EB%82%98"),
            ("mailto:a@example.com", "mailto:a@example.com"),
            ("mailto:a@example.com, 나@example.com?cc=b%40example.com", "mailto:a@example.com,%20%EB%82%98@example.com?cc=b%40example.com"),
            ("mailto:a@example.com?subject=안&Body=b", "mailto:a@example.com?subject=%EC%95%88&Body=b"),
        ] {
            let got = openable(address);
            assert_eq!(got.as_deref(), Some(url), "{address}");
            assert_eq!(openable(url).as_deref(), Some(url), "다시 넣기 {url}");
        }
    }

    /// 보이는 곳과 가는 곳이 다른 호스트. `%XX`로 적어도 같다.
    #[test]
    fn lookalike_hosts_stay_closed() {
        // 닮은 글자는 모두 \u로 적는다. 편집기나 도구가 풀어 쓴 한글을 합치거나 글자를 바꾸면 시험이 다른 것을 본다.
        for host in [
            "www.example.go.kr\u{2044}login.example.com",
            "www.example.go.kr\u{2215}login.example.com",
            "www.example.go.kr\u{2571}login.example.com",
            "www.example.go.kr\u{30ce}login.example.com",
            "www.example.go.kr\u{ff0f}login.example.com",
            // 키릴 а와 х, 전각 ｅ, 고리 마침표.
            "ex\u{430}mple.com",
            "e\u{445}ample.한국",
            "\u{ff45}xample.com",
            "example\u{3002}com",
            // 낱자 ㅣ, 풀어 쓴 "가".
            "예\u{3163}시.한국",
            "\u{1100}\u{1161}.한국",
            "a.com:80@example.com",
            "\u{4f8b}\u{3048}.jp",
            "\u{e9}.com",
        ] {
            let raw = format!("https://{host}/");
            let written: String = host.chars().map(|c| if c.is_ascii() { c.to_string() } else { escaped(&c.to_string()) }).collect();
            for address in [raw, format!("https://{written}/"), format!("mailto:a@{host}"), format!("mailto:a@b.com?bcc=a@{written}")] {
                assert_eq!(openable(&address), None, "{address}");
                let told = describe(address.clone());
                assert_eq!((told.address, told.url, told.host, told.odd), (address, None, None, true));
            }
        }
        for address in ["https://a.com%2F.example.com/", "https://a.com%23.example.com/", "https://a%2561.com/"] {
            assert_eq!(openable(address), None, "{address}");
        }
    }

    #[test]
    fn the_host_is_told_as_it_opens() {
        for (address, host) in [
            ("https://example.com/https://www.example.go.kr/", Some("example.com")),
            ("HTTPS://%EC%98%88%EC%8B%9C.%ED%95%9C%EA%B5%AD:8080?a", Some("예시.한국:8080")),
            ("mailto:a@example.com", None),
        ] {
            let told = describe(address.into());
            assert_eq!((told.address.as_str(), told.host.as_deref(), told.url.is_some(), told.odd), (address, host, true, false));
        }
        let long = "a".repeat(HOST_MAX - 4);
        assert_eq!(describe(format!("https://{long}.com/")).host, Some(format!("{long}.com")));
        assert!(describe(format!("https://a{long}.com/")).odd);
        for address in ["file:///home/a.hwp", "C:\\a.exe", "?책갈피", "", "javascript:a"] {
            assert!(!describe(address.into()).odd, "{address}");
        }
    }

    #[test]
    fn everything_else_stays_closed() {
        for address in [
            "", "example.com", "www.example.com", "//example.com", "http:", "http://", "http:///a", "http:/example.com", "https:example.com",
            "https://:80/", "https://-a.com", "https://good.com@bad.com/", "https://exa mple.com/", "https://a\\b.com", "https://a.com/\u{202E}moc",
            "https://a.com/\n", "file:///etc/passwd", "/etc/passwd", "C:\\a.exe", "\\\\server\\a", "a.hwp", "javascript:alert(1)", "data:text/html,a",
            "vbscript:a", "smb://a/b", "ssh://a", "tel:010", "hwp://a", "?책갈피", "#책갈피", "mailto:", "mailto:a", "mailto:/etc/passwd@a",
            "https://a.com:80:90/", "https://a.com:x/", "https://[a.com]/", "https://[::1/", "https://[]/", "https://a%/", "https://a%zz.com/", "https://%FF.com/",
            "mailto:a@b?cc=x", "mailto:a@b,c", "mailto:a@b@c", "mailto:a@b?attach=/etc/passwd", "mailto:a@b?subject=a&attachment=b", "mailto:-x@b",
        ] {
            assert_eq!(openable(address), None, "{address:?}");
        }
        assert_eq!(openable(&format!("https://a.com/{}", "가".repeat(URL_MAX / 9))), None, "너무 긴 주소");
    }
}
