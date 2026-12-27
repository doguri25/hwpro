//! 비운 누름틀의 "고쳤음" 표지(비트 15) 내리기와 채운 누름틀의 표지 세우기.
//!
//! 누름틀은 비었을 때 안내문을 글로 담고 표지가 0이다(한/글의 미기입 꼴). 받을 때 값이 들어 있던 틀을 사람이 비우면 저장이 그 꼴로
//! 돌려놓는데(`engine/slot.rs`), 그러면 원본 바이트를 지켜야 할 필드 컨트롤에서 비트 하나가 달라진다. 단위 안 병합은 그 비트만 받는다.
//! 받는 조건은 넷이고 하나라도 어긋나면 예전 규칙(필드는 그대로여야 한다)으로 돌아간다:
//! 1. 셋(O, R0', R1) 모두 누름틀이고 표지가 O와 R0'에서 1, R1에서 0이다.
//! 2. R0'에서 그 비트만 내리면 R1과 같다. 곧 명령, 이름, 번호, 다른 비트는 바뀌지 않았다.
//! 3. R1에서 그 틀의 시작과 끝 표지 사이의 글이 그 틀의 안내문과 같다. 곧 값은 남지 않았다.
//! 4. 그 안내문을 명령에서 틀림없이 읽는다(`guide_of`).
//!
//! 받을 때 비어 있던 틀을 사람이 채우면 저장이 표지를 세운다(`engine/slot.rs`). 그러지 않으면 한/글과 rhwp가 안내문과 똑같은 값을 안내문으로
//! 읽는다. 받는 조건은 거울이다: 셋 모두 누름틀이고 표지가 O와 R0'에서 0, R1에서 1이며, R0'에서 그 비트만 세우면 R1과 같고, R1에서 그 틀에
//! 글이 있다(탭도 글이고, 개체나 다른 틀이 끼면 받지 않는다). O가 hwpx이고 `dirty`가 적혀 있지 않으면 더하지 않는다: 결과는 O 그대로다.
//!
//! 결과는 O에서 그 비트만 바꾼 것이다. 검증은 같은 것을 `unit_check`에서 따로 본다. 바깥 바이트를 읽으므로 패닉하지 않는다.

use rhwp::model::control::{Field, FieldType};

use super::hwpx::{attr_spans, local, scan_tags, unescape, TagKind};
use super::inner_hwpx::masked_eq;
use super::records::{ext_payloads, parse_recs, TAG_CTRL_HEADER, TAG_PARA_TEXT};
use super::tree::{Item, Node};

/// 명령에서 읽은 안내문. rhwp가 읽는 글이면서 명령에 적힌 길이와 맞는 것만 준다(어림해 자른 글을 저장본에 쓰지 않는다).
pub(crate) fn guide_of(command: &str) -> Option<String> {
    let f = Field { field_type: FieldType::ClickHere, command: command.to_string(), ..Default::default() };
    let guide = f.guide_text()?;
    let sized = format!("Direction:wstring:{}:{guide}", guide.encode_utf16().count());
    let exact = command.starts_with("Clickhere:set:")
        && command.split_once(&sized).is_some_and(|(_, rest)| rest.is_empty() || rest.starts_with(' '));
    let first = !command.starts_with("Clickhere:") && command.strip_prefix(guide).is_some_and(|rest| rest.starts_with(';'));
    let plain = !guide.trim().is_empty() && !guide.chars().any(char::is_control);
    (plain && (exact || first)).then(|| guide.to_string())
}

// ---- hwp ----

/// 누름틀의 컨트롤 id(파일에 적힌 바이트 차례)와, CTRL_HEADER 몸에서 비트 15가 든 바이트(속성 4..8의 둘째)와 명령의 자리.
const ID: &[u8] = b"klc%";
const FLAG_AT: usize = 5;
const FLAG: u8 = 0x80;
const COMMAND_AT: usize = 9;
/// 필드의 시작과 끝 표지, 탭.
const BEGIN: u16 = 3;
const END: u16 = 4;
const TAB: u16 = 9;

/// 누름틀 마디의 (표지가 든 바이트의 자리, 명령).
fn hwp_slot(u: &[u8]) -> Option<(usize, String)> {
    let head = *parse_recs(u).ok()?.first()?;
    let body = u.get(head.body..head.end).filter(|b| head.tag == TAG_CTRL_HEADER && b.starts_with(ID))?;
    let len = usize::from(u16::from_le_bytes([*body.get(COMMAND_AT)?, *body.get(COMMAND_AT + 1)?]));
    let units = body.get(COMMAND_AT + 2..COMMAND_AT + 2 + 2 * len)?.as_chunks::<2>().0;
    let command = String::from_utf16(&units.iter().map(|u| u16::from_le_bytes(*u)).collect::<Vec<_>>()).ok()?;
    Some((head.body + FLAG_AT, command))
}

/// 비트를 `up`으로 바꾼 것. 벌써 그 값이면 `None`.
fn hwp_turned(u: &[u8], up: bool) -> Option<Vec<u8>> {
    let (at, _) = hwp_slot(u)?;
    let mut v = u.to_vec();
    let byte = v.get_mut(at).filter(|b| (**b & FLAG != 0) != up)?;
    *byte ^= FLAG;
    Some(v)
}

/// 문단 `p`의 `t`째 컨트롤(필드)의 시작 표지 바로 뒤부터 끝 표지 앞까지의 글(탭은 여덟 칸 그대로). 그 사이에 탭 말고 다른 것이 있으면 `None`.
fn hwp_inside(u: &[u8], p: &Node, t: usize) -> Option<Vec<u16>> {
    let is_field = |c: &&Node| c.label.starts_with('%');
    // 문단 글의 시작 표지는 필드 컨트롤과 차례대로 짝이다.
    let nth = p.children().take(t).filter(is_field).count();
    let mut bodies = Vec::new();
    for r in p.own() {
        let own = u.get(r.clone())?;
        for x in parse_recs(own).ok()?.iter().filter(|x| x.tag == TAG_PARA_TEXT) {
            bodies.push(own.get(x.body..x.end)?);
        }
    }
    let [body] = bodies[..] else { return None };
    let marks = ext_payloads(body)?;
    let begins: Vec<usize> = (0..marks.len()).filter(|&i| marks[i].0 == BEGIN).collect();
    if begins.len() != p.children().filter(is_field).count() {
        return None;
    }
    let begin = *begins.get(nth)?;
    let end = marks.get(begin + 1..)?.iter().find(|m| m.0 != TAB).filter(|m| m.0 == END)?;
    // 덧붙은 값 뒤에 같은 코드가 한 번 더 온다.
    let units = body.get(marks[begin].1.end + 2..end.1.start.checked_sub(2)?)?.as_chunks::<2>().0;
    Some(units.iter().map(|u| u16::from_le_bytes(*u)).collect())
}

/// `r`은 R1 단위, `p`는 그 안의 문단 마디, `t`는 컨트롤의 차례. 나머지는 그 컨트롤 마디의 바이트다.
pub(super) fn hwp(o: &[u8], b: &[u8], new: &[u8], r: &[u8], p: &Node, t: usize) -> Option<Vec<u8>> {
    let (at, command) = hwp_slot(new)?;
    let up = new.get(at)? & FLAG != 0;
    let inside = hwp_inside(r, p, t).filter(|_| hwp_turned(b, up).is_some_and(|b| b == new))?;
    let fits = if up { !inside.is_empty() } else { inside.iter().copied().eq(guide_of(&command)?.encode_utf16()) };
    fits.then(|| hwp_turned(o, up)).flatten()
}

// ---- hwpx ----

/// 누름틀 하나를 연 `ctrl` 마디의 (표지 값의 자리, 필드 번호). `fieldBegin`이 둘이거나 누름틀이 아니면 `None`. 표지가 적혀 있지 않으면 자리가
/// `None`이다.
fn hwpx_slot(x: &str) -> Option<(Option<std::ops::Range<usize>>, &str)> {
    let tags = scan_tags(x).ok()?;
    let mut begins = tags.iter().filter(|t| t.kind != TagKind::Close && local(t.name(x)) == "fieldBegin");
    let (one, more) = (begins.next()?, begins.next());
    let spans = attr_spans(x, one);
    let value = |name: &str| spans.iter().find(|(n, _)| x.get(n.clone()) == Some(name)).map(|(_, v)| v.clone());
    let ok = more.is_none() && x.get(value("type")?) == Some("CLICK_HERE");
    ok.then_some((value("dirty"), x.get(value("id")?)?))
}

/// 표지를 `up`으로 바꾼 것. 벌써 그 값이거나 0과 1이 아니면 `None`.
fn hwpx_turned(x: &str, up: bool) -> Option<String> {
    let at = hwpx_slot(x)?.0?;
    let (was, now) = if up { ("0", "1") } else { ("1", "0") };
    (x.get(at.clone()) == Some(was)).then(|| {
        let mut v = x.to_string();
        v.replace_range(at, now);
        v
    })
}

/// 매개 변수 XML의 `Command` 글. 없거나 둘이거나 안에 다른 요소가 있으면 `None`.
pub(crate) fn hwpx_command(x: &str) -> Option<String> {
    let tags = scan_tags(x).ok()?;
    let named = |t: &super::hwpx::Tag| attr_spans(x, t).into_iter().any(|(n, v)| x.get(n) == Some("name") && x.get(v) == Some("Command"));
    let mut found = (0..tags.len()).filter(|&i| tags[i].kind == TagKind::Open && local(tags[i].name(x)) == "stringParam" && named(&tags[i]));
    let (one, more) = (found.next()?, found.next());
    let close = tags.get(one + 1).filter(|t| more.is_none() && t.kind == TagKind::Close)?;
    let raw = x.get(tags[one].end..close.start)?;
    (!raw.contains('<')).then(|| unescape(raw))
}

/// 문단 `p`의 `t`째 컨트롤과 그 바로 다음 컨트롤(필드 `id`의 끝) 사이의 글. 글 안의 요소(탭 따위)는 탭 하나로 친다(안내문에는 탭이 없다).
fn hwpx_inside(x: &str, p: &Node, t: usize, id: &str) -> Option<String> {
    let at = p.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Child(_))).nth(t)?.0;
    let next = p.children().nth(t + 1)?;
    let end = x.get(next.span())?;
    let closes = |t: &super::hwpx::Tag| {
        let same = |(n, v): (std::ops::Range<usize>, std::ops::Range<usize>)| end.get(n) == Some("beginIDRef") && end.get(v) == Some(id);
        local(t.name(end)) == "fieldEnd" && attr_spans(end, t).into_iter().any(same)
    };
    scan_tags(end).ok()?.iter().any(closes).then_some(())?;
    let (mut out, mut inside) = (String::new(), false);
    for own in p.items.get(at + 1..)?.iter().map_while(|i| if let Item::Own(r) = i { Some(r) } else { None }) {
        let s = x.get(own.clone())?;
        let mut from = 0;
        for t in scan_tags(s).ok()? {
            if inside {
                out.push_str(&unescape(s.get(from..t.start)?));
            }
            from = t.end;
            match (local(t.name(s)), t.kind) {
                ("t", kind) => inside = kind == TagKind::Open,
                ("run", _) if !inside => {}
                _ if inside => out.push('\t'),
                _ => return None,
            }
        }
    }
    (!inside).then_some(out)
}

/// 인자의 뜻은 [`hwp`]와 같다.
pub(super) fn hwpx(o: &str, b: &str, new: &str, r: &str, p: &Node, t: usize) -> Option<String> {
    let (at, id) = hwpx_slot(new)?;
    let up = new.get(at?)? == "1";
    let inside = hwpx_inside(r, p, t, id).filter(|_| hwpx_turned(b, up).is_some_and(|b| masked_eq(&b, new)))?;
    if !up {
        return (inside == guide_of(&hwpx_command(new)?)?).then(|| hwpx_turned(o, up)).flatten();
    }
    let silent = hwpx_slot(o)?.0.is_none();
    (!inside.is_empty()).then(|| if silent { Some(o.to_string()) } else { hwpx_turned(o, up) }).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_guide_with_the_right_length_is_read() {
        assert_eq!(guide_of("Clickhere:set:43:Direction:wstring:5:이름 쓰기 HelpState:wstring:0:  ").as_deref(), Some("이름 쓰기"));
        assert_eq!(guide_of("이름을 쓰세요;charshape=b;").as_deref(), Some("이름을 쓰세요"));
        for bad in ["", "Clickhere:set:9:", "Clickhere:set:43:Direction:wstring:9:이름 쓰기 HelpState:wstring:0:  ", " ;", "이름\n쓰기;"] {
            assert_eq!(guide_of(bad), None, "{bad:?}");
        }
    }
}
