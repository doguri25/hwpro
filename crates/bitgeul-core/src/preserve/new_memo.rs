//! hwpx 병합이 받는 새 메모와 새 필드.
//!
//! 고친 단위에 받은 파일에 없던 참조가 생기면 병합은 거절한다(`hwpx.rs`의 `check_cross_refs`). rhwp가 번호를 다시 매긴 것과 가를 수
//! 없기 때문이다. 메모를 달면 필드의 `id`와 끝 표지의 `beginIDRef`가 하나씩 는다. 아래를 모두 채운 메모의 번호만 그 셈에서 뺀다.
//! - `fieldBegin type="MEMO"`이고, 받은 문서 전체의 어느 필드도 그 번호를 쓰지 않는다. 병합본에도 그 번호의 필드는 하나뿐이다.
//! - 끝 표지가 병합본에 하나뿐이고, 시작과 같은 `p` 안에서 시작 뒤에 있다.
//! - 메모 번호(`Number`)가 명령(`MEMO/모양/번호/…`)의 것과 같고, 병합본의 다른 메모와 겹치지 않는다.
//! - `subList`가 하나이고 문단이 하나 이상 있으며, 그 안에 글과 줄 배치 말고 다른 것(표, 그림, 필드)이 없다.
//!
//! 표 칸을 복사해 붙이면 링크와 누름틀 같은 필드도 함께 새로 생긴다. 메모가 아닌 새 필드는 이것을 채우면 받는다.
//! - 메모와 같이 받은 문서 전체가 쓰지 않는 번호이고, 병합본에 시작과 끝이 하나씩이다.
//! - 시작과 끝이 같은 글 목록(같은 구역의 본문이나 같은 칸)에 있고 시작이 앞이다. 여러 문단에 걸친 링크가 있어 문단까지 같을 필요는 없다.
//! - 필드 안에는 인자(`parameters`와 그 값)뿐이다.
//!
//! 받은 파일이 쓴 번호를 피하는 일은 번호를 고르는 엔진이 한다([`Highest`]).
//!
//! 독립 검사(`unit_check.rs`)는 이 파일을 부르지 않고 같은 것을 제 토큰으로 다시 본다.

use std::collections::{BTreeMap, BTreeSet};

use super::hwpx::{attr_spans, local, scan_tags, unescape, Tag, TagKind};
use super::PreserveError;

/// 메모 글에 있어도 되는 요소.
const PLAIN: &[&str] = &["p", "run", "t", "tab", "lineBreak", "nbSpace", "fwSpace", "hyphen", "linesegarray", "lineseg"];

/// 메모가 아닌 필드의 안에 있어도 되는 요소.
const ARGS: &[&str] = &["parameters", "booleanParam", "integerParam", "unsignedintegerParam", "floatParam", "stringParam", "listParam", "elementParam"];

/// 필드 시작이나 끝 하나의 자리.
#[derive(Clone, Copy)]
struct Spot {
    section: usize,
    /// 품은 `p`와, 그것을 품은 글 목록(`subList`. 본문이면 없음)의 태그 순번.
    para: Option<usize>,
    list: Option<usize>,
    /// 태그 순번.
    at: usize,
}

#[derive(Default)]
struct Fields {
    begins: BTreeMap<String, Vec<Spot>>,
    ends: BTreeMap<String, Vec<Spot>>,
    /// 메모의 필드 번호와 메모 번호. 번호를 읽지 못한 메모는 빈 글이다.
    memos: Vec<(String, String)>,
    /// 꼴이 온전한 메모의 필드 번호.
    sound: BTreeSet<String>,
    /// 안에 인자뿐인, 메모가 아닌 필드의 번호.
    plain: BTreeSet<String>,
}

impl Fields {
    /// 시작과 끝이 하나씩이면 그 둘.
    fn pair(&self, id: &str) -> Option<(Spot, Spot)> {
        let only = |map: &BTreeMap<String, Vec<Spot>>| match map.get(id).map(Vec::as_slice) {
            Some([one]) => Some(*one),
            _ => None,
        };
        only(&self.begins).zip(only(&self.ends)).filter(|(b, e)| b.section == e.section && b.at < e.at)
    }

    fn knows(&self, id: &str) -> bool {
        self.begins.contains_key(id) || self.ends.contains_key(id)
    }
}

/// 받은 구역들(`was`)과 병합본의 구역들(`now`)을 견줘, 온전한 새 메모와 새 필드의 번호.
pub(super) fn new_fields(was: &[String], now: &[String]) -> Result<BTreeSet<String>, PreserveError> {
    let (was, now) = (fields(was)?, fields(now)?);
    let memo = |id: &str, number: &str| {
        let paired = now.pair(id).is_some_and(|(b, e)| b.para.is_some() && b.para == e.para);
        !was.knows(id) && paired && now.sound.contains(id) && now.memos.iter().filter(|m| m.1 == number).count() == 1
    };
    let plain = |id: &&String| !was.knows(id) && now.pair(id).is_some_and(|(b, e)| b.para.is_some() && e.para.is_some() && b.list == e.list);
    let memos = now.memos.iter().filter(|(id, number)| memo(id, number)).map(|m| m.0.clone());
    Ok(memos.chain(now.plain.iter().filter(plain).cloned()).collect())
}

/// 받은 구역들에서 가장 큰 번호. 새 메모는 이보다 큰 번호를 받아야 위의 규칙을 지킨다. rhwp는 지금 문서에 남은 것만 세고(지운 필드의 번호를
/// 다시 준다) 캡션 같은 자리의 메모를 세지 않는다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Highest {
    /// 필드 번호: `fieldBegin`의 `id`·`fieldid`와 `fieldEnd`의 `beginIDRef`·`fieldid`.
    pub field: u32,
    /// 메모 번호: 인자 `Number`와 명령의 셋째 칸.
    pub memo: u32,
}

impl Highest {
    /// 구역 하나를 더 본다. `u32`로 읽히지 않는 번호는 새 번호와 같을 수 없으므로 지나간다.
    pub(super) fn see(&mut self, x: &str) -> Result<(), PreserveError> {
        if !x.contains("fieldBegin") && !x.contains("fieldEnd") {
            return Ok(());
        }
        let tags = scan_tags(x)?;
        for (i, t) in tags.iter().enumerate().filter(|(_, t)| t.kind != TagKind::Close) {
            let first = match local(t.name(x)) {
                "fieldBegin" => "id",
                "fieldEnd" => "beginIDRef",
                _ => continue,
            };
            let high = [first, "fieldid"].iter().filter_map(|name| attr(x, t, name).trim().parse().ok()).max();
            self.field = self.field.max(high.unwrap_or(0));
            if t.kind == TagKind::Open && attr(x, t, "type") == "MEMO" {
                let within = &tags[i + 1..close_of(&tags, i)];
                let (number, command) = (param(x, within, "Number"), param(x, within, "Command"));
                let high = [number.as_str(), command.split('/').nth(2).unwrap_or("")].iter().filter_map(|n| n.parse().ok()).max();
                self.memo = self.memo.max(high.unwrap_or(0));
            }
        }
        Ok(())
    }
}

fn attr(x: &str, t: &Tag, name: &str) -> String {
    attr_spans(x, t).into_iter().find(|(n, _)| local(&x[n.clone()]) == name).map(|(_, v)| unescape(&x[v])).unwrap_or_default()
}

fn fields(sections: &[String]) -> Result<Fields, PreserveError> {
    let mut out = Fields::default();
    for (s, x) in sections.iter().enumerate().filter(|(_, x)| x.contains("fieldBegin") || x.contains("fieldEnd")) {
        let tags = scan_tags(x)?;
        let (mut paras, mut lists): (Vec<usize>, Vec<usize>) = Default::default();
        for (i, t) in tags.iter().enumerate() {
            let name = local(t.name(x));
            let spot = Spot { section: s, para: paras.last().copied(), list: lists.last().copied(), at: i };
            match (name, t.kind) {
                ("p", TagKind::Open) => paras.push(i),
                ("p", TagKind::Close) => drop(paras.pop()),
                ("subList", TagKind::Open) => lists.push(i),
                ("subList", TagKind::Close) => drop(lists.pop()),
                ("fieldEnd", TagKind::Open | TagKind::Empty) => {
                    out.ends.entry(attr(x, t, "beginIDRef")).or_default().push(spot);
                }
                ("fieldBegin", TagKind::Open | TagKind::Empty) => {
                    let id = attr(x, t, "id");
                    out.begins.entry(id.clone()).or_default().push(spot);
                    let within = if t.kind == TagKind::Open { &tags[i + 1..close_of(&tags, i)] } else { &[] };
                    if attr(x, t, "type") != "MEMO" {
                        if within.iter().all(|t| ARGS.contains(&local(t.name(x)))) {
                            out.plain.insert(id);
                        }
                    } else {
                        let number = param(x, within, "Number");
                        let command = param(x, within, "Command");
                        let mut parts = command.split('/');
                        let named = parts.next() == Some("MEMO") && parts.nth(1) == Some(number.as_str());
                        if named && !number.is_empty() && plain_list(x, within) {
                            out.sound.insert(id.clone());
                        }
                        out.memos.push((id, number));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

/// 여는 태그 `i`의 닫는 태그 순번. 없으면 끝.
fn close_of(tags: &[Tag], i: usize) -> usize {
    let mut depth = 0usize;
    for (k, t) in tags.iter().enumerate().skip(i) {
        match t.kind {
            TagKind::Open => depth += 1,
            TagKind::Close => depth -= 1,
            TagKind::Empty => {}
        }
        if depth == 0 {
            return k;
        }
    }
    tags.len()
}

/// 필드 인자 `name`의 글. 둘 이상이거나 없으면 빈 글.
fn param(x: &str, within: &[Tag], name: &str) -> String {
    let mut found = within.windows(2).filter(|w| {
        w[0].kind == TagKind::Open && matches!(local(w[0].name(x)), "integerParam" | "stringParam") && attr(x, &w[0], "name") == name
    });
    match (found.next(), found.next()) {
        (Some(w), None) => unescape(&x[w[0].end..w[1].start]).trim().to_string(),
        _ => String::new(),
    }
}

/// `subList`가 하나이고 그 안이 글 문단뿐이며, 문단이 하나 이상인가.
fn plain_list(x: &str, within: &[Tag]) -> bool {
    let lists: Vec<usize> = (0..within.len()).filter(|&i| within[i].kind != TagKind::Close && local(within[i].name(x)) == "subList").collect();
    let [at] = lists[..] else { return false };
    if within[at].kind != TagKind::Open {
        return false;
    }
    let inner = &within[at + 1..close_of(within, at)];
    let paras = inner.iter().filter(|t| t.kind == TagKind::Open && local(t.name(x)) == "p").count();
    paras > 0 && inner.iter().all(|t| PLAIN.contains(&local(t.name(x))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memo(id: u32, number: u32) -> String {
        format!(
            r#"<hp:p><hp:run><hp:ctrl><hp:fieldBegin id="{id}" type="MEMO"><hp:parameters cnt="2"><hp:stringParam name="Command">MEMO/65535/{number}/1/2//\;;</hp:stringParam><hp:integerParam name="Number">{number}</hp:integerParam></hp:parameters><hp:subList><hp:p><hp:run><hp:t>글</hp:t></hp:run></hp:p></hp:subList></hp:fieldBegin></hp:ctrl><hp:t>가</hp:t><hp:ctrl><hp:fieldEnd beginIDRef="{id}"/></hp:ctrl></hp:run></hp:p>"#
        )
    }

    /// 받은 필드가 이번에 지워졌어도 그 번호를 물려받은 메모는 새 메모로 보지 않는다(rhwp가 번호를 다시 매긴 것일 수 있다).
    #[test]
    fn a_number_the_received_file_used_is_not_new() {
        let now = |id| vec![memo(5, 1), memo(id, 2)];
        for (was, taken) in [
            (memo(5, 1), false),
            (memo(5, 1) + r#"<hp:p><hp:ctrl><hp:fieldBegin id="7" type="HYPERLINK"/></hp:ctrl></hp:p>"#, true),
            (memo(5, 1) + r#"<hp:p><hp:ctrl><hp:fieldEnd beginIDRef="7"/></hp:ctrl></hp:p>"#, true),
        ] {
            let got = new_fields(&[was], &now(7)).expect("훑기");
            assert_eq!(got.contains("7"), !taken);
            assert!(!got.contains("5"), "받은 메모는 새 메모가 아니다");
        }
        // 끝 표지가 같은 단위의 다른 칸 문단에 있다.
        let apart = memo(7, 1).replace("<hp:t>가</hp:t>", "<hp:t>가</hp:t></hp:run></hp:p><hp:p><hp:run>");
        let cells = |inner: &str| vec![format!("<hp:p><hp:run><hp:tbl><hp:subList>{inner}</hp:subList></hp:tbl></hp:run></hp:p>")];
        assert_eq!([memo(7, 1), apart].map(|m| new_fields(&[String::new()], &cells(&m)).expect("훑기").len()), [1, 0]);
        // 메모 번호는 다른 구역의 메모와도 겹치지 않아야 한다.
        assert!(new_fields(&[String::new()], &[memo(5, 1), memo(7, 1)]).expect("훑기").is_empty());
    }

    /// 메모가 아닌 새 필드: 번호를 받은 파일이 쓰지 않았고, 시작과 끝이 하나씩 같은 글 목록에 차례로 있으며, 안에 인자뿐이어야 한다.
    #[test]
    fn a_new_plain_field() {
        let args = r#"<hp:parameters cnt="1"><hp:stringParam name="Command">http\:;</hp:stringParam></hp:parameters>"#;
        let begin = |id: u32, inner: &str| format!(r#"<hp:ctrl><hp:fieldBegin id="{id}" type="HYPERLINK">{inner}</hp:fieldBegin></hp:ctrl>"#);
        let end = |id: u32| format!(r#"<hp:ctrl><hp:fieldEnd beginIDRef="{id}"/></hp:ctrl>"#);
        let p = |inner: &str| format!("<hp:p><hp:run>{inner}</hp:run></hp:p>");
        let cell = |inner: &str| p(&format!("<hp:tbl><hp:subList>{inner}</hp:subList></hp:tbl>"));
        let (b, e, t) = (begin(7, args), end(7), "<hp:t>글</hp:t>");
        let sound = p(&format!("{b}{t}{e}"));
        let got = |was: &str, now: &str| new_fields(&[was.to_string()], &[now.to_string()]).expect("훑기").contains("7");
        for (now, want) in [
            (sound.clone(), true),
            (cell(&sound), true),
            // 여러 문단에 걸쳤다. 칸을 넘어가는 것은 안 된다.
            (cell(&format!("{}{}", p(&b), p(&e))), true),
            (format!("{}{}", cell(&p(&b)), p(&e)), false),
            (format!("{}{}", cell(&p(&b)), cell(&p(&e))), false),
            // 뒤집혔거나, 한쪽뿐이거나, 둘이다.
            (p(&format!("{e}{t}{b}")), false),
            (p(&b), false),
            (p(&e), false),
            (format!("{sound}{sound}"), false),
            // 인자 말고 다른 것이 들었다.
            (p(&format!("{}{t}{e}", begin(7, &format!("<hp:subList>{}</hp:subList>", p(t))))), false),
        ] {
            assert_eq!(got("", &now), want, "{now}");
        }
        for was in [p(&b), p(&e), sound.clone()] {
            assert!(!got(&was, &sound), "받은 파일이 쓴 번호: {was}");
        }
    }

    /// 가장 큰 번호는 구역을 넘어 세고, 끝 표지만 쓰는 번호와 `fieldid`도 본다. 수가 아닌 번호는 지나간다.
    #[test]
    fn the_highest_numbers_are_counted_over_the_sections() {
        let high = |list: &[String]| {
            let mut h = Highest::default();
            list.iter().for_each(|x| h.see(x).expect("훑기"));
            (h.field, h.memo)
        };
        let link = |a: &str, b: &str| format!(r#"<hp:p><hp:ctrl><hp:fieldBegin {a} type="HYPERLINK"/></hp:ctrl><hp:ctrl><hp:fieldEnd {b}/></hp:ctrl></hp:p>"#);
        assert_eq!(high(&[]), (0, 0));
        assert_eq!(high(&[memo(9, 4), memo(5, 7)]), (9, 7));
        assert_eq!(high(&[memo(9, 4).replace(r#"<hp:integerParam name="Number">4<"#, r#"<hp:integerParam name="Number">2<"#)]), (9, 4));
        for (a, b, want) in [
            (r#"id="3""#, r#"beginIDRef="3""#, 3),
            (r#"id="3" fieldid="8""#, r#"beginIDRef="3""#, 8),
            (r#"id="3""#, r#"beginIDRef="12" fieldid="4""#, 12),
            (r#"id="3""#, r#"beginIDRef="3" fieldid="20""#, 20),
            (r#"id="4294967295""#, r#"beginIDRef="4294967296""#, u32::MAX),
            (r#"id="-1""#, r#"beginIDRef="글""#, 0),
        ] {
            assert_eq!(high(&[link(a, b)]), (want, 0), "{a} {b}");
        }
    }
}
