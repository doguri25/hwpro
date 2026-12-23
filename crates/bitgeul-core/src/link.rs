//! 문서에 든 링크의 주소를 브라우저에 넘겨도 되는지 가린다. 문서는 믿지 않는 입력이다: `http`·`https`·`mailto`만 열고, 파일
//! 경로나 다른 프로그램을 부르는 주소는 열지 않는다. 여는 일은 앱(`src-tauri`)이 하고, 사용자에게 주소를 보이고 물은 뒤에만 한다.

/// 이보다 긴 주소는 열지 않는다(바이트).
pub const URL_MAX: usize = 4_096;

/// 브라우저(메일 프로그램)에 넘길 주소. 열지 않을 주소면 `None`. 돌려준 주소는 ASCII이고 빈칸·따옴표·제어 글자가 없으며, 다시
/// 넣으면 그대로 나온다.
pub fn openable(address: &str) -> Option<String> {
    let address = address.trim_matches(' ');
    if address.len() > URL_MAX || address.chars().any(|c| c.is_control() || c == '\\' || is_hidden(c)) {
        return None;
    }
    let (scheme, rest) = address.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" => {
            let host = rest.strip_prefix("//")?.split(['/', '?', '#']).next()?;
            // `http://믿을.곳@다른.곳/`처럼 보이는 것과 가는 곳이 다른 주소는 열지 않는다.
            if host.is_empty() || host.starts_with([':', '.', '-']) || host.contains('@') || host.contains(char::is_whitespace) {
                return None;
            }
        }
        "mailto" => {
            let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
            if !to.contains('@') || to.starts_with(['/', '-']) {
                return None;
            }
            // 메일 프로그램에 따라 파일을 붙이는 머리(`attach`)가 있다. 글만 채우는 것만 받는다.
            let known = |kv: &str| {
                let key = kv.split('=').next().unwrap_or("").to_ascii_lowercase();
                ["subject", "body", "cc", "bcc", "to"].contains(&key.as_str())
            };
            if !query.is_empty() && !query.split('&').all(known) {
                return None;
            }
        }
        _ => return None,
    }
    let mut out = format!("{scheme}:");
    for b in rest.bytes() {
        if b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'`' | b'^' | b'{' | b'|' | b'}') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    (out.len() <= URL_MAX).then_some(out)
}

/// 보이지 않거나 글의 방향을 뒤집어, 보이는 주소와 가는 곳을 다르게 하는 글자.
fn is_hidden(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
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
            ("mailto:a@example.com", "mailto:a@example.com"),
            ("mailto:a@example.com?subject=안&Body=b", "mailto:a@example.com?subject=%EC%95%88&Body=b"),
        ] {
            let got = openable(address);
            assert_eq!(got.as_deref(), Some(url), "{address}");
            assert_eq!(openable(url).as_deref(), Some(url), "다시 넣기 {url}");
        }
    }

    #[test]
    fn everything_else_stays_closed() {
        for address in [
            "", "example.com", "www.example.com", "//example.com", "http:", "http://", "http:///a", "http:/example.com", "https:example.com",
            "https://:80/", "https://-a.com", "https://good.com@bad.com/", "https://exa mple.com/", "https://a\\b.com", "https://a.com/\u{202E}moc",
            "https://a.com/\n", "file:///etc/passwd", "/etc/passwd", "C:\\a.exe", "\\\\server\\a", "a.hwp", "javascript:alert(1)", "data:text/html,a",
            "vbscript:a", "smb://a/b", "ssh://a", "tel:010", "hwp://a", "?책갈피", "#책갈피", "mailto:", "mailto:a", "mailto:/etc/passwd@a",
            "mailto:a@b?attach=/etc/passwd", "mailto:a@b?subject=a&attachment=b", "mailto:-x@b",
        ] {
            assert_eq!(openable(address), None, "{address:?}");
        }
        assert_eq!(openable(&format!("https://a.com/{}", "가".repeat(URL_MAX / 9))), None, "너무 긴 주소");
    }
}
