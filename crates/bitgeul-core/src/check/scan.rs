//! 규칙들이 함께 쓰는 글자 훑기. 정규식 없이 스칼라 열과 순번으로 본다.

/// 빈칸으로 보는 글자(보통 빈칸, 묶음 빈칸, 고정폭 빈칸, 전각 빈칸). 탭은 넣지 않는다.
pub(super) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{2007}' | '\u{3000}')
}

/// `i`부터 빈칸을 건너뛴 자리.
pub(super) fn skip_spaces(line: &[char], mut i: usize) -> usize {
    while line.get(i).copied().is_some_and(is_space) {
        i += 1;
    }
    i
}

/// `i`부터 이어지는 숫자 모두. 자릿수가 `max`를 넘으면 `None`. (값, 숫자 뒤 자리)
pub(super) fn number(line: &[char], i: usize, max: usize) -> Option<(u32, usize)> {
    let mut end = i;
    let mut value = 0u32;
    while let Some(d) = line.get(end).and_then(|c| c.to_digit(10)) {
        if end - i == max {
            return None;
        }
        value = value * 10 + d;
        end += 1;
    }
    (end > i).then_some((value, end))
}

/// `i`에서 `word`가 시작하는가.
pub(super) fn starts(line: &[char], i: usize, word: &str) -> bool {
    word.chars().enumerate().all(|(k, w)| line.get(i + k) == Some(&w))
}

/// `i`에서 `words` 가운데 하나가 시작하는가.
pub(super) fn starts_any(line: &[char], i: usize, words: &[&str]) -> bool {
    words.iter().any(|w| starts(line, i, w))
}

/// `end`에서 끝나는(그 앞의 글이) `word`인가.
pub(super) fn ends(line: &[char], end: usize, word: &str) -> bool {
    let n = word.chars().count();
    end >= n && starts(line, end - n, word)
}

/// `i` 앞의 빈칸을 거꾸로 건너뛴 자리(그 앞 글자가 빈칸이 아니다).
pub(super) fn back_spaces(line: &[char], mut i: usize) -> usize {
    while i > 0 && is_space(line[i - 1]) {
        i -= 1;
    }
    i
}

/// 범위를 잇는 말(`~`류). 앞뒤 빈칸까지 넘은 자리.
pub(super) fn range_mark(line: &[char], i: usize) -> Option<usize> {
    let i = skip_spaces(line, i);
    matches!(line.get(i), Some('~' | '∼' | '～' | '〜' | '-' | '–' | '—')).then(|| skip_spaces(line, i + 1))
}

/// 따옴표·낫표 안인가. 법령·사업·글 이름을 그대로 옮긴 자리이므로 규칙을 대지 않는다.
/// 여닫는 짝이 문단 안에 다 있을 때만 안으로 본다.
pub(super) fn quoted(line: &[char], at: usize) -> bool {
    const PAIRS: [(char, char); 7] =
        [('「', '」'), ('『', '』'), ('“', '”'), ('‘', '’'), ('《', '》'), ('〈', '〉'), ('｢', '｣')];
    for (open, close) in PAIRS {
        let opened = line[..at].iter().rev().find(|c| **c == open || **c == close);
        if opened == Some(&open) && line[at..].contains(&close) {
            return true;
        }
    }
    // 곧은 큰따옴표는 여닫는 모양이 같아 앞에 놓인 수로 가른다.
    line[..at].iter().filter(|c| **c == '"').count() % 2 == 1 && line[at..].contains(&'"')
}

/// 뒤따르는 글이 파일 이름의 꼬리(`….hwp`)인가. 파일 이름 안의 날짜·번호는 그대로 둔다.
pub(super) fn in_file_name(line: &[char], from: usize) -> bool {
    const EXTS: [&str; 13] =
        ["hwp", "pdf", "xls", "doc", "ppt", "zip", "jpg", "jpeg", "png", "txt", "csv", "mp4", "md"];
    let stop = line.len().min(from + 40);
    for i in from..stop {
        match line[i] {
            ',' | ';' | '\n' | '\t' => return false,
            '.' if starts_any(line, i + 1, &EXTS) => return true,
            _ => {}
        }
    }
    false
}

/// 바로 뒤에 `(×)`가 붙었는가. 표기법을 설명하는 글의 틀린 보기다.
pub(super) fn wrong_example(line: &[char], end: usize) -> bool {
    let i = skip_spaces(line, end);
    matches!(line.get(i), Some('(' | '（'))
        && matches!(line.get(i + 1), Some('×' | '✕' | '✗' | 'x' | 'X' | 'ｘ'))
        && matches!(line.get(i + 2), Some(')' | '）'))
}
