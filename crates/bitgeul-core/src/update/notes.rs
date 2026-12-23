//! "이번 판에서 바뀐 것" 글. 앱을 지을 때 `docs/release/demo-notes.md`를 넣고, 게시하는 목록의 `notes`를 뽑는
//! `scripts/update-manifest.mjs`(`notesFromText`)와 **같은 규칙**으로 뽑는다. 두 쪽의 시험은
//! `scripts/fixtures/notes-cases.json`을 함께 읽는다. 네트워크를 쓰지 않는다.

use super::manifest::{MAX_NOTES, MAX_NOTE_CHARS};

const TEXT: &str = include_str!("../../../../docs/release/demo-notes.md");

/// 이 판의 바뀐 것.
pub(super) fn current() -> Vec<String> {
    from_text(TEXT)
}

/// 자바스크립트의 `\s`와 같은 빈칸.
fn is_space(c: char) -> bool {
    c != '\u{85}' && (c.is_whitespace() || c == '\u{feff}')
}

/// `prefix` 바로 뒤에 빈칸이 오면 그 뒤(빈칸 포함).
fn after<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix).filter(|rest| rest.starts_with(is_space))
}

/// 목록 줄(`- …`)이면 표시와 빈칸을 뗀 글.
fn item(line: &str) -> Option<&str> {
    after(line.trim_start_matches(is_space), "-").map(|rest| rest.trim_start_matches(is_space))
}

/// "## …달라진 것" 절이 있으면 그 절의 목록 줄, 없으면 빈 줄이 아닌 모든 줄. [`MAX_NOTES`]줄·[`MAX_NOTE_CHARS`]자까지.
fn from_text(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let start = lines.iter().position(|l| after(l, "##").is_some_and(|rest| rest.contains("달라진 것")));
    let picked: Vec<&str> = match start {
        Some(at) => lines[at + 1..].iter().copied().take_while(|l| after(l, "##").is_none()).filter(|l| item(l).is_some()).collect(),
        None => lines,
    };
    picked
        .into_iter()
        .map(|l| item(l).unwrap_or(l).replace("**", "").replace('`', ""))
        .map(|l| l.trim_matches(is_space).to_owned())
        .filter(|l| !l.is_empty())
        .take(MAX_NOTES)
        .map(|l| {
            if l.chars().count() > MAX_NOTE_CHARS {
                l.chars().take(MAX_NOTE_CHARS - 1).chain(['…']).collect()
            } else {
                l
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `scripts/update-manifest.test.mjs`와 같은 사례.
    #[test]
    fn same_rules_as_the_manifest_script() {
        let cases: serde_json::Value = serde_json::from_str(include_str!("../../../../scripts/fixtures/notes-cases.json")).unwrap();
        let cases = cases.as_array().unwrap();
        assert!(!cases.is_empty());
        for c in cases {
            let got = serde_json::json!(from_text(c["text"].as_str().unwrap()));
            assert_eq!(got, c["notes"], "{}", c["name"]);
        }
    }

    #[test]
    fn this_build_has_notes() {
        let notes = current();
        assert!(!notes.is_empty() && notes.len() <= MAX_NOTES, "{notes:?}");
    }
}
