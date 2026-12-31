//! hwpx에서 지운 그림의 파일.
//!
//! 받은 파일에서 그림으로 쓰였고(`img`의 `binaryItemIDRef`) 저장본의 어느 XML도 가리키지 않는 그림은 묶음의 파일과 `content.hpf`의 항목을 함께
//! 뺀다. 가리키는지는 넓게 본다: 어느 속성이든 값이 항목의 id이거나 값에 파일의 경로가 들어 있으면 둔다. 받을 때부터 아무도 쓰지 않던 것과 그림이 아닌
//! 것(OLE 개체 따위), 묶음에 파일이 없는 것도 그대로 둔다. XML 하나라도 읽지 못하면 아무것도 빼지 않는다.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::hwpx::{attr_spans, local, read_text, scan_tags, Tag, TagKind, Zip, CONTENT_HPF};

/// 저장본에서 뺄 것.
#[derive(Default)]
pub(super) struct Dropped {
    /// 묶음의 파일들(묶음에 적힌 이름).
    pub files: BTreeSet<String>,
    /// 항목을 뺀 `content.hpf`. 뺄 것이 없으면 `None`.
    pub hpf: Option<String>,
}

pub(super) fn plain_name(name: &str) -> &str {
    name.trim_start_matches("./").trim_start_matches('/')
}

fn value<'x>(x: &'x str, t: &Tag, name: &str) -> Option<&'x str> {
    attr_spans(x, t).into_iter().find(|(n, _)| &x[n.clone()] == name).map(|(_, v)| &x[v])
}

/// `x`의 그림들이 쓰는 항목 id.
fn drawn(x: &str) -> Option<BTreeSet<&str>> {
    let tags = scan_tags(x).ok()?;
    Some(tags.iter().filter(|t| t.kind != TagKind::Close && local(t.name(x)) == "img").filter_map(|t| value(x, t, "binaryItemIDRef")).collect())
}

/// 목록의 항목 하나: 원문의 범위(제 줄이면 줄째), id, 경로.
struct Item<'x> {
    span: Range<usize>,
    id: &'x str,
    path: &'x str,
}

fn items(hpf: &str) -> Option<Vec<Item<'_>>> {
    let tags = scan_tags(hpf).ok()?;
    let mut out = Vec::new();
    for (k, t) in tags.iter().enumerate().filter(|(_, t)| t.kind != TagKind::Close && local(t.name(hpf)) == "item") {
        let (Some(id), Some(path)) = (value(hpf, t, "id"), value(hpf, t, "href")) else { continue };
        let end = if t.kind == TagKind::Open { tags.get(k + 1).filter(|c| c.kind == TagKind::Close)?.end } else { t.end };
        let line = hpf[..t.start].rfind('\n').map_or(0, |n| n + 1);
        let rest = hpf[end..].find('\n').map_or(hpf.len(), |n| end + n + 1);
        let own = line > 0 && hpf[line..t.start].trim().is_empty() && hpf[end..rest].trim().is_empty();
        out.push(Item { span: if own { line..rest } else { t.start..end }, id, path: plain_name(path) });
    }
    Some(out)
}

/// XML `x`가 항목(`id`, `path`)을 가리킬 수 있는가. 목록에 적힌 항목 자신은 세지 않는다.
fn points(x: &str, id: &str, path: &str) -> Option<bool> {
    if !x.contains(id) && !x.contains(path) {
        return Some(false);
    }
    let tags = scan_tags(x).ok()?;
    let listed = |t: &Tag| local(t.name(x)) == "item" && value(x, t, "id") == Some(id);
    Some(tags.iter().filter(|t| t.kind != TagKind::Close && !listed(t)).any(|t| attr_spans(x, t).into_iter().any(|(_, v)| x[v.clone()] == *id || x[v].contains(path))))
}

/// 받은 묶음 `oz`와 다시 쓴 XML들(`replace`: 이름과 새 글)에서 지운 그림을 고른다.
pub(super) fn dropped(oz: &mut Zip<'_>, replace: &BTreeMap<String, String>) -> Dropped {
    find(oz, replace).unwrap_or_default()
}

fn find(oz: &mut Zip<'_>, replace: &BTreeMap<String, String>) -> Option<Dropped> {
    let new: BTreeMap<&str, &String> = replace.iter().map(|(n, x)| (plain_name(n), x)).collect();
    // 다시 쓴 XML에서 사라진 id만 후보다.
    let mut gone = BTreeSet::new();
    for (name, x) in &new {
        let was = read_text(oz, name).ok()?;
        let now = drawn(x)?;
        gone.extend(drawn(&was)?.into_iter().filter(|id| !id.is_empty() && !now.contains(id)).map(str::to_string));
    }
    if gone.is_empty() {
        return None;
    }
    let names: Vec<String> = oz.file_names().filter_map(|n| n.ok().map(|c| c.into_owned())).collect();
    let is_xml = |n: &str| n.rsplit_once('.').is_some_and(|(_, e)| ["xml", "hpf", "rdf"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    let mut all = Vec::new();
    for n in names.iter().filter(|n| is_xml(n)) {
        all.push(match new.get(plain_name(n)) {
            Some(x) => (*x).clone(),
            None => read_text(oz, n).ok()?,
        });
    }
    let hpf = read_text(oz, CONTENT_HPF).ok()?;
    let list = items(&hpf)?;
    let mut out = Dropped::default();
    let mut cut: Vec<&Item<'_>> = Vec::new();
    for i in list.iter().filter(|i| gone.contains(i.id) && !i.path.is_empty()) {
        let Some(file) = names.iter().find(|n| plain_name(n) == i.path && !is_xml(n)) else { continue };
        if all.iter().map(|x| points(x, i.id, i.path)).collect::<Option<Vec<_>>>()?.contains(&true) {
            continue;
        }
        cut.push(i);
        out.files.insert(file.clone());
    }
    // 다른 항목도 가리키는 파일은 둔다.
    let kept = |n: &str| list.iter().any(|i| i.path == plain_name(n) && !cut.iter().any(|c| c.span == i.span));
    out.files.retain(|n| !kept(n));
    cut.retain(|i| out.files.iter().any(|n| plain_name(n) == i.path));
    let mut text = hpf.clone();
    cut.iter().rev().for_each(|i| text.replace_range(i.span.clone(), ""));
    out.hpf = (!cut.is_empty()).then_some(text);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 제 줄에 있는 항목은 줄째 사라지고, 한 줄에 모인 항목은 그 태그만 사라진다.
    #[test]
    fn an_item_goes_with_its_line() {
        let cut = |x: &str| {
            let span = items(x).unwrap().into_iter().find(|i| i.id == "b").unwrap().span;
            format!("{}{}", &x[..span.start], &x[span.end..])
        };
        assert_eq!(cut("<m>\n  <o:item id=\"a\" href=\"x\"/>\n  <o:item id=\"b\" href=\"y\"/>\r\n</m>"), "<m>\n  <o:item id=\"a\" href=\"x\"/>\n</m>");
        assert_eq!(cut("<m><item id=\"a\" href=\"x\"/><item id=\"b\" href=\"y\"></item></m>"), "<m><item id=\"a\" href=\"x\"/></m>");
    }

    /// 가리키는지는 넓게 본다. 목록의 제 항목만 세지 않는다.
    #[test]
    fn any_attribute_may_point() {
        let at = |x: &str| points(x, "image1", "BinData/a.png").unwrap();
        assert!(at("<a><b other=\"image1\"/></a>"));
        assert!(at("<a href=\"../BinData/a.png\"/>"));
        assert!(!at("<a><b c=\"image10\">image1</b></a>"));
        assert!(!at("<m><o:item id=\"image1\" href=\"BinData/a.png\"/></m>"));
        assert!(at("<m><o:item id=\"image1\" href=\"BinData/a.png\"/><itemref idref=\"image1\"/></m>"));
    }
}
