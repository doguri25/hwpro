//! 문단 자리에 놓이는 것: 그림과 새 표.
//!
//! - 읽기: 글 없이 그림(`draw:frame` > `draw:image`) 하나만 든 문단이 그림 문단이다(`read_pic`). 묶음 안의 그림만 보인다. 다른 것이 함께 든 문단은
//!   앞처럼 잠긴 글이다. 스타일의 자르기와 틀의 돌리기는 화면의 그림에 입힌다(`turn_of`). 바르게 옮길 수 없는 꼴이면 그림을 보이지 않는다.
//! - 그림 넣기: 새 문단 하나에 글자처럼 놓는다. 그림 파일은 묶음에 새 항목으로 더하고 `manifest.xml`에 한 줄을 적는다(`write.rs`). 이름은 바이트에서
//!   정하므로 같은 그림은 한 번만 든다.
//! - 크기 바꾸기: 그림 틀의 여는 태그에서 너비와 높이만 바꾼다.
//! - 새 표: 짜임(`TableShape`)을 `table:table`로 적는다. 칸의 선은 새 자동 스타일 하나다.
//!
//! 쓴 것은 다시 읽어 뜻한 것과 같은지 본다(`check`).

use std::ops::Range;
use std::sync::Arc;

use super::blocks::{attr_value, modelled, Model};
use super::ink::{self, points, Dyes, Inks};
use super::look::{length, Styles};
use super::read::{Frag, OdtMap};
use super::reshape::{ShapeCell, TableShape};
use super::scan::{attr_spans, decode_text, local, EvKind, Walker};
use crate::engine::md_pic::PicTurn;
use crate::protocol::ErrorCode;

const UNSUPPORTED: ErrorCode = ErrorCode::OdtEditUnsupported;
const DRAW_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const SVG_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const TEXT_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const TABLE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";

/// 새 칸의 선과 안 여백, 글의 세로 자리(화면의 새 표와 같다).
const CELL_PROPS: &str = "<style:table-cell-properties fo:padding-top=\"0.05cm\" fo:padding-bottom=\"0.05cm\" fo:padding-left=\"0.18cm\" fo:padding-right=\"0.18cm\" fo:border=\"0.35pt solid #000000\" style:vertical-align=\"middle\"/>";

/// 새 문단 자리에 놓을 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Object {
    Table(TableShape),
    Picture(NewPicture),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPicture {
    /// 묶음 안 이름(`Pictures/….png`).
    pub file: String,
    /// 크기(HU).
    pub width: u32,
    pub height: u32,
    pub alt: String,
}

/// 묶음에 더할 그림 파일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFile {
    pub name: String,
    pub bytes: Arc<[u8]>,
}

/// 그림 확장자의 매체 종류. 모르는 것은 넣지 않는다.
pub(super) fn media(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1 {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "tif" | "tiff" => "image/tiff",
        _ => return None,
    })
}

/// 원문의 그림 문단.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// 묶음 안 이름.
    pub file: String,
    /// 적힌 크기(HU). 없거나 읽지 못하면 `None`.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub alt: String,
    /// 그림 틀의 스타일과 `draw:transform`.
    pub(super) style: Option<String>,
    pub(super) transform: Option<String>,
    /// 그림 틀의 여는 태그.
    pub(super) tag: Range<usize>,
}

/// 묶음 안 이름이 될 수 있는 주소이면 그 이름. 바깥 주소와 묶음의 뿌리를 벗어나는 것은 아니다.
fn inside(href: &str) -> Option<&str> {
    let name = href.strip_prefix("./").unwrap_or(href);
    let outside = name.is_empty() || name.starts_with(['/', '#']) || name.contains([':', '\\']) || name.split('/').any(|s| s == "..");
    (!outside).then_some(name)
}

/// 대체 그림이 여럿일 때 먼저 볼 차례: 그릴 수 있는 것, svg 아닌 것, 나머지. 차례가 같으면 앞의 것이다.
fn rank(file: &str) -> u8 {
    let ext = file.rsplit_once('.').map_or(String::new(), |e| e.1.to_ascii_lowercase());
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" => 0,
        "svg" => 2,
        _ => 1,
    }
}

/// `p`가 잘리고 돌아간 모양. 바르게 옮길 수 없는 꼴이면 `None`이다(LibreOffice로 잰 규칙).
pub(super) fn turn_of(styles: &Styles, p: &Picture) -> Option<PicTurn> {
    let (clip, mirror) = styles.picture(p.style.as_deref());
    let mirrored = match mirror {
        None | Some("none") => false,
        Some("horizontal") => true,
        // 위아래로 뒤집기는 LibreOffice가 하지 않고, 쪽에 따라 뒤집는 것은 화면이 알지 못한다.
        Some(_) => return None,
    };
    Some(PicTurn { cut: clip.map_or(Some([0; 4]), clipped)?, angle: p.transform.as_deref().map_or(Some(0), turned)?, mirrored })
}

/// 0으로 볼 자르기(0.1mm).
const CUT_SLACK_HU: i32 = 28;

/// `rect(위, 오른쪽, 아래, 왼쪽)`. 네 변을 모두 적지 않았거나 그림 밖까지 보이는 것은 모른다.
fn clipped(v: &str) -> Option<[i32; 4]> {
    if v == "auto" {
        return Some([0; 4]);
    }
    let sides: Vec<&str> = v.strip_prefix("rect")?.trim().strip_prefix('(')?.strip_suffix(')')?.split([',', ' ']).filter(|s| !s.is_empty()).collect();
    let sides: [&str; 4] = sides.try_into().ok()?;
    if sides == ["auto"; 4] {
        return Some([0; 4]);
    }
    let mut out = [0; 4];
    for (o, s) in out.iter_mut().zip(sides) {
        let cut = if s == "0" { 0 } else { length(s)? };
        *o = if cut.abs() <= CUT_SLACK_HU { 0 } else { cut };
    }
    out.iter().all(|v| *v >= 0).then_some(out)
}

/// `draw:transform`이 한 번 돌리고 옮기기만 하면 시계 방향 각도(0~359). 적힌 각도는 시계 반대 방향의 라디안이다. 옮긴 자리는 보지 않는다: 화면의 그림은
/// 늘 글자처럼 놓인다.
fn turned(v: &str) -> Option<u32> {
    let mut angle = None;
    let mut rest = v.trim();
    while !rest.is_empty() {
        let (name, more) = rest.split_once('(')?;
        let (args, more) = more.split_once(')')?;
        match name.trim() {
            "translate" => {}
            "rotate" if angle.is_none() => angle = Some(args.trim().parse::<f64>().ok().filter(|a| a.is_finite())?),
            _ => return None,
        }
        rest = more.trim_start_matches([',', ' ']).trim();
    }
    Some((-angle.unwrap_or(0.0).to_degrees()).round().rem_euclid(360.0) as u32)
}

/// 문단 `f`가 그림 하나만 든 문단이면 그 그림.
pub(super) fn read_pic(xml: &str, ns: &[(String, String)], f: &Frag) -> Option<Picture> {
    if f.editable || !f.plain_text.is_empty() || f.empty_element {
        return None;
    }
    let src = &xml[f.range.clone()];
    let mut w = Walker::with_ns(src, ns);
    let mut found: Option<Picture> = None;
    let mut inside: Option<usize> = None;
    let mut saying = false;
    while let Some(ev) = w.next_ev().ok()? {
        if ev.depth == 0 {
            continue;
        }
        let raw = &src[ev.range.clone()];
        match &ev.kind {
            EvKind::Open { name, attrs, empty, .. } => {
                let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
                match (inside, name.as_str()) {
                    (None, "text:span" | "text:soft-page-break") => {}
                    (None, "draw:frame") if found.is_none() && !*empty => {
                        let size = |k: &str| get(k).and_then(length).and_then(|v| u32::try_from(v).ok()).filter(|v| *v > 0);
                        let tag = f.range.start + ev.range.start..f.range.start + ev.range.end;
                        let own = |k: &str| get(k).map(str::to_owned);
                        let (style, transform) = (own("draw:style-name"), own("draw:transform"));
                        found = Some(Picture { file: String::new(), width: size("svg:width"), height: size("svg:height"), alt: String::new(), style, transform, tag });
                        inside = Some(ev.depth);
                    }
                    (Some(d), "draw:image") if ev.depth == d + 1 => {
                        let pic = found.as_mut()?;
                        let file = self::inside(get("xlink:href")?)?;
                        if pic.file.is_empty() || rank(file) < rank(&pic.file) {
                            pic.file = file.to_owned();
                        }
                        // 그림 안의 글(글상자처럼 쓰는 것)은 보이지 못한다.
                        if !*empty {
                            continue;
                        }
                    }
                    (Some(d), "svg:desc" | "svg:title") if ev.depth == d + 1 => saying = !*empty && (name == "svg:desc" || found.as_ref()?.alt.is_empty()),
                    (Some(d), "text:p") if ev.depth > d + 1 => {}
                    _ => return None,
                }
            }
            EvKind::Close { .. } => {
                if inside == Some(ev.depth) {
                    inside = None;
                }
                if inside.is_some_and(|d| ev.depth == d + 1) {
                    saying = false;
                }
            }
            EvKind::Text | EvKind::CData { .. } => {
                if saying {
                    let mut s = String::new();
                    decode_text(raw, &mut s).ok()?;
                    found.as_mut()?.alt = s;
                } else if !raw.trim().is_empty() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    found.filter(|p| !p.file.is_empty())
}

/// 그림 틀의 태그 `tag`에서 크기만 바꾼 것.
pub(super) fn sized(tag: &str, (width, height): (u32, u32)) -> Result<String, ErrorCode> {
    let mut out = tag.to_owned();
    // 문단이나 쪽에 견준 크기가 따로 적혀 있으면 이 값은 쓰이지 않는다.
    if attr_spans(tag).iter().any(|(n, _)| matches!(local(&tag[n.clone()]), "rel-width" | "rel-height")) {
        return Err(UNSUPPORTED);
    }
    for (name, v) in [("width", width), ("height", height)] {
        let spans = attr_spans(&out);
        let old = spans.into_iter().find(|(n, _)| out[n.clone()].split_once(':').is_some_and(|x| x.1 == name && x.0 == "svg")).ok_or(UNSUPPORTED)?.1;
        out.replace_range(old, &format!("svg:{name}=\"{}\"", points(v as i32)));
    }
    Ok(out)
}

/// 저장본의 그림 문단 `at`이 원문의 그림 문단 `i`에서 크기만 바뀐 것인가.
pub(super) fn check_size(map: &OdtMap, i: usize, (width, height): (u32, u32), new: &OdtMap, at: usize) -> Result<(), &'static str> {
    let (Some(a), Some(b), Some(f), Some(g)) = (map.picture(i), new.picture(at), map.frag(i), new.frag(at)) else { return Err("그림이 사라짐") };
    if (b.width, b.height) != (Some(width), Some(height)) {
        return Err("그림의 크기");
    }
    let bare = |xml: &str, f: &Frag, tag: &Range<usize>| {
        let own = attr_spans(&xml[tag.clone()]).into_iter().filter(|(n, _)| !matches!(&xml[tag.clone()][n.clone()], "svg:width" | "svg:height"));
        let own: Vec<String> = own.map(|(_, r)| xml[tag.clone()][r].to_owned()).collect();
        (xml[f.range.start..tag.start].to_owned(), own, xml[tag.end..f.range.end].to_owned())
    };
    if bare(map.xml(), f, &a.tag) == bare(new.xml(), g, &b.tag) { Ok(()) } else { Err("그림의 크기 밖") }
}

/// 이 접두어가 제 이름공간에 걸려 있지 않으면 그 선언.
fn decls(map: &OdtMap, all: &[(&str, &str)]) -> String {
    let bound = |p: &str, uri: &str| map.ns.iter().rev().find(|n| n.0 == p).is_some_and(|n| n.1 == uri);
    all.iter().filter(|(p, uri)| !bound(p, uri)).map(|(p, uri)| format!(" xmlns:{p}=\"{uri}\"")).collect()
}

/// `stem`에 번호를 붙인 이름 가운데 원문에서 쓴 가장 큰 번호의 다음.
fn unused(map: &OdtMap, stem: &str) -> String {
    let head = format!("\"{stem}");
    let numbers = map.xml().split(&head).skip(1).filter_map(|s| s.split_once('"')?.0.parse::<u32>().ok());
    format!("{stem}{}", numbers.max().unwrap_or(0).saturating_add(1))
}

/// 그림 하나만 든 새 문단. `para`는 그 자리의 새 본문 문단의 (여는 태그, 이름)이다.
pub(super) fn picture(map: &OdtMap, p: &NewPicture, para: (&str, &str), dyes: &Dyes) -> Result<String, ErrorCode> {
    let kind = media(&p.file).ok_or(UNSUPPORTED)?;
    let ns = decls(map, &[("draw", DRAW_NS), ("svg", SVG_NS), ("xlink", XLINK_NS), ("text", TEXT_NS)]);
    let size = |v: u32| i32::try_from(v).ok().filter(|v| *v > 0).map(points).ok_or(UNSUPPORTED);
    let alt = if p.alt.is_empty() { String::new() } else { format!("<svg:desc>{}</svg:desc>", attr_value(&p.alt)) };
    Ok(format!(
        "{}<draw:frame{ns} draw:name=\"{}\" text:anchor-type=\"as-char\" svg:width=\"{}\" svg:height=\"{}\"><draw:image xlink:href=\"{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\" draw:mime-type=\"{kind}\"/>{alt}</draw:frame></{}>",
        para.0,
        dyes.once("그림", || unused(map, "그림")),
        size(p.width)?,
        size(p.height)?,
        attr_value(&p.file),
        para.1
    ))
}

/// 새 표. `paras`는 칸 하나에 놓을 문단들을 적는다.
pub(super) fn table(map: &OdtMap, t: &TableShape, paras: impl Fn(&ShapeCell) -> Result<String, ErrorCode>, dyes: &Dyes) -> Result<String, ErrorCode> {
    let cover = t.cover().ok_or(UNSUPPORTED)?;
    let ns = decls(map, &[("table", TABLE_NS)]);
    let style = dyes.style("table-cell", CELL_PROPS.to_owned());
    // 맞닿은 칸의 선은 하나로 겹친다.
    let whole = dyes.style("table", format!("<style:table-properties{ns} table:border-model=\"collapsing\"/>"));
    let name = dyes.once("표", || unused(map, "표"));
    let cols = usize::from(t.cols);
    let mut out = format!("<table:table{ns} table:name=\"{name}\" table:style-name=\"{whole}\"><table:table-column table:number-columns-repeated=\"{cols}\"/>");
    for r in 0..usize::from(t.rows) {
        out.push_str("<table:table-row>");
        for c in 0..cols {
            let cell = &t.cells[cover[r * cols + c]];
            if (usize::from(cell.row), usize::from(cell.col)) != (r, c) {
                out.push_str("<table:covered-table-cell/>");
                continue;
            }
            out.push_str(&format!("<table:table-cell table:style-name=\"{style}\""));
            for (name, v) in [("number-columns-spanned", cell.col_span), ("number-rows-spanned", cell.row_span)] {
                if v > 1 {
                    out.push_str(&format!(" table:{name}=\"{v}\""));
                }
            }
            out.push('>');
            out.push_str(&paras(cell)?);
            out.push_str("</table:table-cell>");
        }
        out.push_str("</table:table-row>");
    }
    out.push_str("</table:table>");
    Ok(out)
}

/// 저장본의 조각 `at`이 뜻한 것인가. `style`은 그림이 든 문단의 스타일이다.
pub(super) fn check(map: &OdtMap, o: &Object, style: &Option<String>, new: &OdtMap, at: usize, styles: Option<&Styles>) -> Result<(), &'static str> {
    match o {
        Object::Picture(p) => {
            let got = new.picture(at).ok_or("새 그림이 없음")?;
            let same = got.file == p.file && (got.width, got.height) == (Some(p.width), Some(p.height)) && got.alt == p.alt;
            if same && new.frag(at).is_some_and(|f| f.style == *style) { Ok(()) } else { Err("새 그림") }
        }
        Object::Table(t) => {
            let b = new.table(at).ok_or("새 표가 없음")?;
            if (b.rows, b.cols) != (t.rows, t.cols) || b.grid.len() != t.cells.len() {
                return Err("새 표 크기");
            }
            for (s, now) in t.cells.iter().zip(&b.grid) {
                if (s.row, s.col, s.row_span, s.col_span) != (now.row, now.col, now.row_span, now.col_span) {
                    return Err("새 표의 칸 자리");
                }
                let cell = now.cell.map(|c| &b.cells[c]).filter(|c| !c.locked).ok_or("새 표의 칸")?;
                let frags: Vec<&Frag> = cell.map.spans.iter().filter_map(|s| if let super::read::Span::Frag(f) = s { Some(f) } else { None }).collect();
                let want: Vec<&str> = if s.paras.is_empty() { vec![""] } else { s.paras.iter().map(String::as_str).collect() };
                if !frags.iter().map(|f| f.plain_text.as_str()).eq(want) {
                    return Err("새 표의 글");
                }
                let model = |(f, m): (&&Frag, &Option<Model>)| m.as_ref().is_none_or(|m| f.style == modelled(map, m).0);
                if !frags.iter().zip(&s.models).all(model) {
                    return Err("새 표의 문단 스타일");
                }
                if let Some(styles) = styles {
                    let shown = |(f, i): (&&Frag, &Inks)| i.is_empty() || ink::matches(styles, f, &ink::settle(map.styles(), f.style.as_deref(), i));
                    if !frags.iter().zip(&s.inks).all(shown) {
                        return Err("새 표의 모양");
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_size_of_the_frame_changes() {
        let tag = "<draw:frame draw:name='a \"b' svg:height=\"2cm\" svg:width='3in' draw:z-index=\"0\">";
        let want = "<draw:frame draw:name='a \"b' svg:height=\"50pt\" svg:width=\"120.5pt\" draw:z-index=\"0\">";
        assert_eq!(sized(tag, (12_050, 5_000)).unwrap(), want);
        assert!(sized("<draw:frame svg:width=\"1cm\">", (1, 1)).is_err());
    }
}
