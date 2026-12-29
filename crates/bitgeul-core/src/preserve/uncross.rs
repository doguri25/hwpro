//! 여러 문단에 걸친 필드의 끝이 다른 필드의 시작과 맞붙은 자리를 바로 적는다(hwpx 내보내기).
//!
//! rhwp 0.9.2는 한 글자 앞에 앞 문단에서 온 필드의 끝과 다른 필드의 시작이 함께 있으면 시작을 먼저 적는다. 필드의 짝은 안쪽부터 닫히므로 다시 읽으면
//! 두 필드의 끝이 뒤바뀐다: `가}{L나}`가 `가{L}나}`로 적혀, 링크 하나는 비고 다른 하나가 그 글까지 품는다. 저장 검증이 거절하므로 글을 잃지는
//! 않지만, 사이의 글을 모두 지운 문서를 저장하지 못한다.
//!
//! 내보낸 구역 XML에서 그런 끝을 맞붙은 첫 시작의 앞으로 옮긴다. 표지는 저마다 여덟 칸이라 자리만 서로 바꾸면 줄 배치와 글자 모양의 자리는 그대로다.
//! 글 없는 필드의 끝까지 다 적힌 뒤의 끝(`{S}}`)은 두 차례가 다 말이 되므로 두고, 글을 품고 엇갈린 것도 두고 본다(모형이 이미 그렇다).
//! 저장의 기준(R0')과 저장할 것(R1)이 모두 이 길로 나가야 고치지 않은 문단이 받은 그대로 남는다. rhwp가 고치면 할 일이 없다
//! (`tests/spanning_fields.rs`의 `rhwp_alone_still_crosses_them`이 알린다).

use std::io::{Cursor, Read, Write};
use std::ops::Range;

use rhwp::error::HwpError;
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::DocumentCore;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::hwpx::{attr_spans, local, scan_tags, section_paths, Tag, TagKind};
use super::unpen;

/// 문서를 hwpx로 내보낸다. 저장에 쓰는 hwpx는 모두 이것으로 만든다.
pub(crate) fn export_hwpx(core: &DocumentCore) -> Result<Vec<u8>, HwpError> {
    let out = core.export_hwpx_native()?;
    if !touching(core.document()) {
        return Ok(out);
    }
    Ok(settled(&out).unwrap_or(out))
}

/// 앞 문단에서 온 필드의 끝과 같은 자리에서 글을 품은 필드가 시작하는 문단이 있는가. 채우지 않은 누름틀은 안내문이 글로 적히므로 함께 보고, 뒤 문단에서
/// 끝나는 필드(범위가 없다)는 컨트롤의 자리로 본다.
fn touching(doc: &Document) -> bool {
    let mut found = false;
    unpen::each(doc, &mut |p| {
        if found || p.orphan_field_ends.is_empty() {
            return;
        }
        let on = |at: usize| p.orphan_field_ends.iter().any(|e| e.char_idx == at);
        let far = |c: usize| matches!(p.controls[c], Control::Field(_)) && !p.field_ranges.iter().any(|r| r.control_idx == c);
        found = p.field_ranges.iter().any(|r| on(r.start_char_idx)) || p.control_text_positions().iter().enumerate().any(|(c, at)| c < p.controls.len() && far(c) && on(*at));
    });
    found
}

/// 구역들을 바로 적은 파일. 바꿀 것이 없거나 읽지 못하면 `None`(내보낸 그대로 쓰고, 틀렸으면 저장 검증이 거절한다).
fn settled(file: &[u8]) -> Option<Vec<u8>> {
    let mut z = ZipArchive::new(Cursor::new(file)).ok()?;
    let mut changed = Vec::new();
    for path in section_paths(file).ok()? {
        let mut x = String::new();
        z.by_name(&path).ok()?.read_to_string(&mut x).ok()?;
        changed.extend(uncrossed(&x).map(|x| (path, x)));
    }
    if changed.is_empty() {
        return None;
    }
    let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(file.len())));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).ok()?;
        let new = f.name().ok().and_then(|n| changed.iter().find(|c| c.0 == n));
        let Some((name, x)) = new else {
            w.raw_copy_file(f).ok()?;
            continue;
        };
        let how = SimpleFileOptions::default().compression_method(f.compression());
        drop(f);
        w.start_file(name.as_str(), how).ok()?;
        w.write_all(x.as_bytes()).ok()?;
    }
    Some(w.finish().ok()?.into_inner())
}

/// 한 문단에서 이제까지 읽은 필드 표지.
#[derive(Default)]
struct Para<'x> {
    /// 이 문단에서 열려 아직 닫히지 않은 필드의 번호.
    open: Vec<&'x str>,
    /// 마지막 글자 뒤로 이어진 표지들: 놓인 자리(`<hp:ctrl>` 하나의 범위), 거기에 적을 표지의 원래 자리, 열려 있는 시작이면 그 번호.
    gap: Vec<(Range<usize>, Range<usize>, Option<&'x str>)>,
}

/// 엇갈려 적힌 끝을 제자리로 옮긴 XML. 옮길 것이 없으면 `None`.
fn uncrossed(x: &str) -> Option<String> {
    let tags = scan_tags(x).ok()?;
    let mut paras: Vec<Para<'_>> = Vec::new();
    let mut moves: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut close = |p: &mut Para<'_>| moves.extend(std::mem::take(&mut p.gap).into_iter().map(|(at, from, _)| (at, from)).filter(|(at, from)| at != from));
    let mut i = 0;
    while let Some(t) = tags.get(i) {
        i += 1;
        match (local(t.name(x)), t.kind) {
            ("p", TagKind::Open) => paras.push(Para::default()),
            ("p", TagKind::Close) => close(&mut paras.pop()?),
            // 묶음의 경계와 줄 배치는 글이 아니다.
            ("p", TagKind::Empty) | ("run" | "linesegarray" | "lineseg", _) => {}
            ("t", TagKind::Open) => {
                let end = tags.get(i)?;
                if end.start == t.end && end.kind == TagKind::Close {
                    i += 1;
                } else if let Some(p) = paras.last_mut() {
                    close(p);
                }
            }
            ("ctrl", TagKind::Open) if paras.last().is_some() => {
                let Some((mark, last)) = mark(x, &tags, i) else {
                    close(paras.last_mut()?);
                    continue;
                };
                i = last + 1;
                let at = t.start..tags[last].end;
                put(paras.last_mut()?, at, mark);
            }
            (_, TagKind::Close) => {}
            _ => {
                if let Some(p) = paras.last_mut() {
                    close(p);
                }
            }
        }
    }
    if moves.is_empty() {
        return None;
    }
    moves.sort_by_key(|(at, _)| at.start);
    let mut out = String::with_capacity(x.len());
    let mut done = 0;
    for (at, from) in moves {
        out.push_str(&x[done..at.start]);
        out.push_str(&x[from]);
        done = at.end;
    }
    out.push_str(&x[done..]);
    Some(out)
}

/// 필드 표지 하나.
enum Mark<'x> {
    Begin(&'x str),
    End(&'x str),
}

/// `<hp:ctrl>` 다음 태그 `i`부터가 필드 표지 하나뿐이면 그것과 `</hp:ctrl>`의 순번.
fn mark<'x>(x: &'x str, tags: &[Tag], i: usize) -> Option<(Mark<'x>, usize)> {
    let t = tags.get(i)?;
    let value = |name: &str| attr_spans(x, t).into_iter().find(|(n, _)| &x[n.clone()] == name).map(|(_, v)| &x[v]);
    let name = t.name(x);
    let mark = match local(name) {
        "fieldBegin" => Mark::Begin(value("id")?),
        "fieldEnd" => Mark::End(value("beginIDRef")?),
        _ => return None,
    };
    let own = if t.kind == TagKind::Empty { i } else { i + 1 + tags[i + 1..].iter().position(|c| c.kind == TagKind::Close && c.name(x) == name)? };
    let last = tags.get(own + 1)?;
    (last.kind == TagKind::Close && local(last.name(x)) == "ctrl").then_some((mark, own + 1))
}

/// 표지 하나를 읽는다. 이 문단에서 열지 않은 필드의 끝은 맞붙어 있는 열린 시작의 앞으로 간다.
fn put<'x>(p: &mut Para<'x>, at: Range<usize>, mark: Mark<'x>) {
    match mark {
        Mark::Begin(id) => {
            p.open.push(id);
            p.gap.push((at.clone(), at, Some(id)));
        }
        Mark::End(id) => match p.open.iter().rposition(|x| *x == id) {
            Some(k) => {
                p.open.remove(k);
                p.gap.iter_mut().filter(|g| g.2 == Some(id)).for_each(|g| g.2 = None);
                p.gap.push((at.clone(), at, None));
            }
            None => {
                let first = p.gap.iter().position(|g| g.2.is_some()).unwrap_or(p.gap.len());
                p.gap.push((at.clone(), at, None));
                // 자리는 두고 적을 것만 한 칸씩 민다.
                for k in (first + 1..p.gap.len()).rev() {
                    let (a, b) = p.gap.split_at_mut(k);
                    std::mem::swap(&mut a[k - 1].1, &mut b[0].1);
                    std::mem::swap(&mut a[k - 1].2, &mut b[0].2);
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(1`은 번호 1인 필드의 시작, `)1`은 그 끝, 그 밖은 글.
    fn xml(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            match c {
                '(' => out += &format!("<hp:ctrl><hp:fieldBegin id=\"{}\"><hp:parameters/></hp:fieldBegin></hp:ctrl>", it.next().expect("번호")),
                ')' => out += &format!("<hp:ctrl><hp:fieldEnd beginIDRef=\"{}\"/></hp:ctrl>", it.next().expect("번호")),
                '|' => out += "</hp:run><hp:run charPrIDRef=\"1\">",
                '#' => out += "<hp:tbl><hp:tr/></hp:tbl>",
                _ => out += &format!("<hp:t>{c}</hp:t>"),
            }
        }
        format!("<hp:p><hp:run charPrIDRef=\"0\">{out}<hp:t></hp:t></hp:run><hp:linesegarray><hp:lineseg/></hp:linesegarray></hp:p>")
    }

    #[test]
    fn an_end_from_before_goes_first() {
        for (wrong, right) in [
            ("가(1)9나)1", "가)9(1나)1"),
            ("(1)9나)1", ")9(1나)1"),
            ("가(1|)9나)1", "가)9|(1나)1"),
            ("가(1)9)8나)1", "가)9)8(1나)1"),
            ("가(1(2)9나)2)1", "가)9(1(2나)2)1"),
            ("가(1(2)2)9나)1", "가)9(1(2)2나)1"),
            ("가(1)1(2)9나)2", "가(1)1)9(2나)2"),
        ] {
            assert_eq!(uncrossed(&xml(wrong)), Some(xml(right)), "{wrong}");
            assert_eq!(uncrossed(&xml(right)), None, "{right}");
        }
    }

    #[test]
    fn everything_else_stays() {
        for s in ["가나", "(1가)1", "가)9나", "(1)1)9가", "(1가)9나)1", "(1#)9가)1", "(1(2가)2)1", "가(1나(2다)9라)2)1"] {
            assert_eq!(uncrossed(&xml(s)), None, "{s}");
        }
        // 칸 안의 문단은 바깥 문단의 표지와 맞붙지 않는다.
        let inner = format!("<hp:p><hp:run><hp:ctrl><hp:fieldBegin id=\"1\"/></hp:ctrl><hp:tbl>{}</hp:tbl></hp:run></hp:p>", xml(")9가"));
        assert_eq!(uncrossed(&inner), None);
        assert_eq!(uncrossed("<hp:p><hp:ctrl>"), None);
    }
}
