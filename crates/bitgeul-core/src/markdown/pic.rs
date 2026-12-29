//! 그림 하나만 든 문단: 읽기(`Scan`), 경로 풀기(`local_path`), 새 그림 적기(`write`).
//!
//! 그림이 글과 섞인 문단은 이 모듈의 일이 아니다. 그런 문단은 글(대체 글)로 보이고 잠긴다. 링크로 감싼 그림 하나는 그림으로 본다.

use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use pulldown_cmark::{Event, Tag, TagEnd};

/// 문단을 채운 그림 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pic {
    /// 파서가 이스케이프를 푼 주소(퍼센트 표기는 그대로다).
    pub path: String,
    /// 대체 글.
    pub alt: String,
}

/// 문단의 이벤트를 따라가며 그림 하나뿐인지 본다.
#[derive(Default)]
pub(super) enum Scan {
    #[default]
    Before,
    /// 그림의 대체 글을 읽는 중(안에 겹친 모양의 수).
    In(Pic, u32),
    After(Pic),
    /// 그림 하나만 든 문단이 아니다.
    No,
}

impl Scan {
    pub(super) fn feed(&mut self, ev: &Event) {
        *self = match (std::mem::replace(self, Scan::No), ev) {
            (Scan::Before, Event::Start(Tag::Link { .. })) => Scan::Before,
            (Scan::Before, Event::Start(Tag::Image { dest_url, .. })) => Scan::In(Pic { path: dest_url.to_string(), alt: String::new() }, 0),
            (Scan::In(p, 0), Event::End(TagEnd::Image)) => Scan::After(p),
            (Scan::In(p, n), Event::Start(_)) => Scan::In(p, n + 1),
            (Scan::In(p, n), Event::End(_)) => Scan::In(p, n.saturating_sub(1)),
            (Scan::In(mut p, n), Event::Text(s) | Event::Code(s)) => {
                p.alt.push_str(s);
                Scan::In(p, n)
            }
            (Scan::In(mut p, n), Event::SoftBreak | Event::HardBreak) => {
                p.alt.push(' ');
                Scan::In(p, n)
            }
            (Scan::After(p), Event::End(TagEnd::Link)) => Scan::After(p),
            _ => Scan::No,
        };
    }

    pub(super) fn done(self) -> Option<Pic> {
        match self {
            Scan::After(p) if !p.path.is_empty() => Some(p),
            _ => None,
        }
    }
}

/// `%20` 같은 표기를 푼다. 깨진 표기나 UTF-8이 아닌 결과는 None.
fn unescape(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let Some((b, tail)) = rest.split_first() {
        if *b != b'%' {
            out.push(*b);
            rest = tail;
            continue;
        }
        let hex = std::str::from_utf8(tail.get(..2)?).ok().filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        out.push(u8::from_str_radix(hex, 16).ok()?);
        rest = &tail[2..];
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

/// 주소가 가리킬 수 있는 파일들(차례로 찾아본다). 문서 폴더 기준의 상대 경로만 준다. 인터넷 주소, 절대 경로, 드라이브 글자는 비어 있다.
pub(crate) fn local_paths(path: &str, folder: &Path) -> Vec<PathBuf> {
    let path = path.strip_prefix("./").unwrap_or(path);
    let first = path.split(['/', '\\']).next().unwrap_or("");
    if path.is_empty() || path.starts_with(['/', '\\', '#', '?', '~']) || first.contains(':') {
        return Vec::new();
    }
    // 뒤에 붙은 `?...`와 `#...`는 파일 이름이 아닐 때가 많다. 적힌 그대로를 먼저 본다.
    let bare = path.split(['?', '#']).next().unwrap_or(path);
    let mut names = vec![path.to_owned()];
    names.extend(unescape(path));
    names.push(bare.to_owned());
    names.extend(unescape(bare));
    names.dedup();
    let sound = |p: &Path| p.components().all(|c| matches!(c, Component::Normal(_) | Component::ParentDir | Component::CurDir));
    names.iter().filter(|n| !n.is_empty()).map(PathBuf::from).filter(|p| sound(p)).map(|p| folder.join(p)).collect()
}

/// 상대 경로를 마크다운에 적는 꼴로: 빈칸과 괄호처럼 주소를 끊는 글자는 퍼센트로 적고 한글은 그대로 둔다.
pub(crate) fn address(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        let odd = c.is_whitespace() || c.is_control() || matches!(c, '(' | ')' | '<' | '>' | '\\' | '%' | '?' | '#' | '&' | '*' | '_' | '`' | '[' | ']' | '"' | '\'' | ':');
        if odd {
            c.to_string().bytes().for_each(|b| {
                let _ = write!(out, "%{b:02X}");
            });
        } else {
            out.push(c);
        }
    }
    out
}

/// 새 그림 문단. `path`는 `address`로 적은 것이고 대체 글에는 기호가 없어야 한다(되읽어 확인한다).
pub(super) fn write(p: &Pic) -> String {
    format!("![{}]({})", p.alt, p.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_relative_paths_reach_the_disk() {
        let at = |p: &str| local_paths(p, Path::new("/글"));
        for bad in ["https://a.kr/b.png", "//a.kr/b.png", "/etc/a.png", "C:\\a.png", "data:image/png;base64,AA", "file:///a.png", "\\\\서버\\a.png", "~/a.png", "", "#a", "%zz:/a"] {
            assert_eq!(at(bad), Vec::<PathBuf>::new(), "{bad}");
        }
        assert_eq!(at("a.png"), [PathBuf::from("/글/a.png")]);
        assert_eq!(at("./그림/a%20b.png"), [PathBuf::from("/글/그림/a%20b.png"), PathBuf::from("/글/그림/a b.png"), PathBuf::from("/글/그림/a%20b.png"), PathBuf::from("/글/그림/a b.png")]);
        assert_eq!(at("../a.png")[0], PathBuf::from("/글/../a.png"));
        assert!(at("a.png?raw=1").contains(&PathBuf::from("/글/a.png")));
    }

    #[test]
    fn address_reads_back() {
        for name in ["그림 1.png", "a(1)_[x].png", "100%.png", "a#b?.png", "보고서.assets/그림1.png"] {
            assert_eq!(unescape(&address(name)).as_deref(), Some(name));
            let map = super::super::SourceMap::parse(write(&Pic { path: address(name), alt: "그림1".into() }).as_bytes()).unwrap();
            let b = &map.blocks()[0];
            assert_eq!(b.pic, Some(Pic { path: address(name), alt: "그림1".into() }), "{name}");
        }
        assert_eq!(unescape("a%2"), None);
        assert_eq!(unescape("%FF"), None);
    }

    #[test]
    fn only_a_picture_alone_counts() {
        let of = |s: &str| super::super::SourceMap::parse(s.as_bytes()).unwrap().blocks()[0].pic.clone();
        let pic = |path: &str, alt: &str| Some(Pic { path: path.into(), alt: alt.into() });
        assert_eq!(of("![가 **나**](a.png)\n"), pic("a.png", "가 나"));
        assert_eq!(of("- ![](a.png \"제목\")\n"), pic("a.png", ""));
        assert_eq!(of("[![가](a.png)](https://a.kr)\n"), pic("a.png", "가"));
        assert_eq!(of("![가][x]\n\n[x]: b.png\n"), pic("b.png", "가"));
        for s in ["글 ![](a.png)\n", "![](a.png) 글\n", "![](a.png)\n![](b.png)\n", "# ![](a.png)\n", "![]()\n", "[글](a.png)\n"] {
            assert_eq!(of(s), None, "{s}");
        }
    }
}
