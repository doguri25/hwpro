//! 조각의 화면 글에서 링크(`text:a`)와 책갈피(`text:bookmark`, `text:bookmark-start`)의 자리를 찾는다(다른 형식으로 저장). 글을 모으는 규칙은 화면 글과
//! 같은 것(`read::Collect`)을 그대로 돌리므로 자리가 글자까지 맞는다.

use super::read::{Collect, Frag, OdtMap};
use super::scan::{decode_text, EvKind, Walker};
use crate::protocol::ErrorCode;

/// 조각 하나의 링크와 책갈피. 자리는 `Frag::plain_text`의 글자 순번이다.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Anchors {
    /// (처음, 끝, 주소). 앞뒤 빈칸은 넣지 않는다. 글이 없는 링크는 처음과 끝이 같다.
    pub links: Vec<(usize, usize, String)>,
    /// (자리, 이름).
    pub marks: Vec<(usize, String)>,
}

impl OdtMap {
    /// 조각 `frag`(이 지도의 것)의 링크와 책갈피. 보이지 않는 것(각주, 틀 안의 것)은 넣지 않는다.
    pub(crate) fn anchors(&self, frag: &Frag) -> Result<Anchors, ErrorCode> {
        let xml = std::str::from_utf8(self.content_xml()).ok().and_then(|x| x.get(frag.range.clone())).ok_or(ErrorCode::Corrupt)?;
        let mut out = Anchors::default();
        if !xml.contains(":a") && !xml.contains(":bookmark") {
            return Ok(out);
        }
        let mut w = Walker::with_ns(xml, &self.ns);
        let mut text = Collect::default();
        // 열린 링크: (처음, 주소).
        let mut open: Vec<(usize, String)> = Vec::new();
        while let Some(ev) = w.next_ev()? {
            let shown = !text.hides();
            match &ev.kind {
                EvKind::Open { name, attrs, empty, .. } => {
                    let of = |key: &str| attrs.iter().find(|a| a.0 == key).map(|a| a.1.clone()).unwrap_or_default();
                    match name.as_str() {
                        "text:a" if shown && *empty => out.links.push((text.at(), text.at(), of("xlink:href"))),
                        "text:a" if shown => open.push((text.at(), of("xlink:href"))),
                        "text:bookmark" | "text:bookmark-start" if shown => out.marks.push((text.at(), of("text:name"))),
                        _ => {}
                    }
                    text.open(name, attrs, *empty);
                }
                EvKind::Close { name, .. } => {
                    text.close(name);
                    if let Some((from, to)) = open.pop_if(|_| shown && name == "text:a") {
                        out.links.push((from, text.at(), to));
                    }
                }
                EvKind::Text => {
                    let mut s = String::new();
                    decode_text(xml.get(ev.range.clone()).ok_or(ErrorCode::Corrupt)?, &mut s)?;
                    text.chars(&s);
                }
                EvKind::CData { inner } => text.chars(xml.get(inner.clone()).ok_or(ErrorCode::Corrupt)?),
                _ => {}
            }
        }
        let shown: Vec<char> = frag.plain_text.chars().collect();
        for (from, to, _) in &mut out.links {
            *to = (*to).min(shown.len());
            *from = (*from).min(*to);
            while *from < *to && shown[*from].is_whitespace() {
                *from += 1;
            }
            while *from < *to && shown[*to - 1].is_whitespace() {
                *to -= 1;
            }
        }
        out.marks.iter_mut().for_each(|m| m.0 = m.0.min(shown.len()));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{make_odt_with_content, odt_content_xml};

    fn of(body: &str) -> (String, Anchors) {
        let map = OdtMap::parse(&make_odt_with_content(&odt_content_xml(body))).unwrap();
        let frag = map.frag(map.blocks()[0].0).unwrap();
        (frag.plain_text.clone(), map.anchors(frag).unwrap())
    }

    fn cut(text: &str, l: &(usize, usize, String)) -> String {
        text.chars().skip(l.0).take(l.1 - l.0).collect()
    }

    #[test]
    fn links_sit_on_the_shown_letters() {
        let a = |t: &str| format!("<text:a xlink:href=\"u\">{t}</text:a>");
        for (body, want) in [
            (format!("<text:p>  앞  {} 뒤</text:p>", a("하나")), vec!["하나"]),
            (format!("<text:p>앞{}뒤</text:p>", a(" 하나 ")), vec!["하나"]),
            (format!("<text:p>앞 <text:span>{}</text:span>{}</text:p>", a("하<text:tab/>나"), a("둘")), vec!["하\t나", "둘"]),
            (format!("<text:list><text:list-item><text:p>{}</text:p></text:list-item><text:list-item><text:p>{}</text:p></text:list-item></text:list>", a("하나"), a("둘")), vec!["하나", "둘"]),
            (format!("<text:p>글<text:note><text:note-body><text:p>{}</text:p></text:note-body></text:note>{}</text:p>", a("숨은 것"), a("보인 것")), vec!["보인 것"]),
            (format!("<text:p>글{}</text:p>", a("")), vec![""]),
        ] {
            let (text, got) = of(&body);
            assert_eq!(got.links.iter().map(|l| cut(&text, l)).collect::<Vec<_>>(), want, "{text:?} {got:?}");
        }
    }

    #[test]
    fn marks_sit_before_their_letter() {
        let (text, got) = of("<text:list><text:list-item><text:p>하나</text:p></text:list-item><text:list-item><text:p><text:bookmark text:name=\"가\"/>둘 <text:bookmark-start text:name=\"나\"/>셋<text:bookmark-end text:name=\"나\"/></text:p></text:list-item></text:list>");
        assert_eq!(text, "하나\n둘 셋");
        assert_eq!(got.marks, [(3, "가".to_owned()), (5, "나".to_owned())]);
    }
}
