//! 규칙 "미리보기"(`preview`)의 확인. 만드는 쪽을 부르지 않고, 갈아 쓰기 앞뒤의 두 병합본만 보고 다시 판단한다.
//!
//! - 미리보기의 글과 그림 말고는 묶음의 모든 파일(hwp는 스트림)이 차례와 바이트까지 그대로다. 없던 것이 생기거나 있던 것이 없어지지 않는다.
//! - 글의 낱말은 모두 지금 구역들의 글에 있다. 구역의 바이트에서 직접 읽은 글이다. 한도(1023자)를 넘지 않는다.
//! - 그림은 두기로 했으면 받은 바이트다. 아니면 받은 것과 형식과 크기가 같고 끝까지 풀리는 다른 그림이다. 받은 그림이 그림이 아니었으면 724×1024의
//!   PNG다.
//! - 묶음에서 꺼낼 수 없는 글은 받은 바이트 그대로다.

use std::io::{Cursor, Read};

use super::hwpx::{local, scan_tags, unescape, TagKind};
use super::records::{cfb_streams, parse_recs, TAG_PARA_TEXT};
use super::unit_check::bodies;
use super::{BaseFormat, VerifyFailure};

const TEXT: VerifyFailure = VerifyFailure::Preview { what: "글" };
const PICTURE: VerifyFailure = VerifyFailure::Preview { what: "그림" };
const REST: VerifyFailure = VerifyFailure::Preview { what: "다른 파일" };

/// 병합본 `before`의 미리보기를 간 것이 `after`인가. `kept`는 받은 그림을 그대로 두었는가다.
pub fn verify_preview(format: BaseFormat, before: &[u8], after: &[u8], kept: bool) -> Result<(), VerifyFailure> {
    let (was, now) = (parts(format, before).ok_or(REST)?, parts(format, after).ok_or(REST)?);
    if was.len() != now.len() {
        return Err(REST);
    }
    for (i, (a, b)) in was.iter().zip(&now).enumerate() {
        if a.0 != b.0 {
            return Err(REST);
        }
        match a.0.as_str() {
            "/PrvText" | "Preview/PrvText.txt" if a.1 == b.1 && whole(format, before, i, a).is_none() => {}
            "/PrvText" | "Preview/PrvText.txt" => {
                let text = whole(format, after, i, b).and_then(|v| decode(format, &v)).ok_or(TEXT)?;
                let here = bodies(format, after).and_then(|v| v.iter().map(|s| spoken(format, s)).collect::<Option<String>>()).ok_or(TEXT)?;
                let word = |w: &str| here.contains(w);
                if text.encode_utf16().count() > 1023 || !text.split(|c: char| c.is_whitespace() || c == '<' || c == '>').all(word) {
                    return Err(TEXT);
                }
            }
            n if n == "/PrvImage" || n.starts_with("Preview/PrvImage.") => {
                let ok = if kept {
                    a.1 == b.1
                } else {
                    whole(format, before, i, a).zip(whole(format, after, i, b)).is_some_and(|(a, b)| redrawn(&a, &b))
                };
                if !ok {
                    return Err(PICTURE);
                }
            }
            _ if a.1 == b.1 => {}
            _ => return Err(REST),
        }
    }
    Ok(())
}

/// 이름과 저장된 바이트(hwpx는 압축된 채).
type Part = (String, Vec<u8>);

fn parts(format: BaseFormat, file: &[u8]) -> Option<Vec<Part>> {
    if format == BaseFormat::Hwp {
        return Some(cfb_streams(file).ok()?.into_iter().collect());
    }
    let mut z = zip::ZipArchive::new(Cursor::new(file)).ok()?;
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index_raw(i).ok()?;
            let mut v = Vec::new();
            f.read_to_end(&mut v).ok()?;
            let name = f.name().ok()?.trim_start_matches("./").to_owned();
            Some((name, v))
        })
        .collect()
}

/// `file`의 `i`째 파일 `part`의 푼 바이트.
fn whole(format: BaseFormat, file: &[u8], i: usize, part: &Part) -> Option<Vec<u8>> {
    if format == BaseFormat::Hwp {
        return Some(part.1.clone());
    }
    let mut v = Vec::new();
    zip::ZipArchive::new(Cursor::new(file)).ok()?.by_index(i).ok()?.read_to_end(&mut v).ok()?;
    Some(v)
}

fn decode(format: BaseFormat, b: &[u8]) -> Option<String> {
    match format {
        BaseFormat::Hwp => {
            let (units, rest) = b.as_chunks::<2>();
            rest.is_empty().then(|| String::from_utf16(&units.iter().map(|u| u16::from_le_bytes(*u)).collect::<Vec<_>>()).ok())?
        }
        BaseFormat::Hwpx => String::from_utf8(b.to_vec()).ok(),
    }
}

/// 구역 하나의 문단마다의 글을 이은 것. 컨트롤 글자와 빈칸은 뺀다.
fn spoken(format: BaseFormat, body: &[u8]) -> Option<String> {
    let mut out = String::new();
    match format {
        BaseFormat::Hwp => {
            for r in parse_recs(body).ok()?.iter().filter(|r| r.tag == TAG_PARA_TEXT) {
                let units: Vec<u16> = body[r.body..r.end].as_chunks::<2>().0.iter().map(|u| u16::from_le_bytes(*u)).collect();
                let (mut kept, mut i) = (Vec::new(), 0);
                while let Some(&u) = units.get(i) {
                    i += match u {
                        0 | 10 | 13 | 24..=31 => 1,
                        1..=23 => 8,
                        _ => {
                            kept.push(u);
                            1
                        }
                    };
                }
                // 짝 없는 서로게이트는 한/글이 `□`로 보인다.
                out.extend(char::decode_utf16(kept).map(|c| c.unwrap_or('□')));
            }
        }
        BaseFormat::Hwpx => {
            let x = std::str::from_utf8(body).ok()?;
            // 문단 자기 글은 그 안의 각주나 칸에 끊기지 않게 문단마다 모은다.
            let (mut open, mut inside, mut from) = (vec![String::new()], false, 0);
            for t in scan_tags(x).ok()? {
                if inside {
                    open.last_mut()?.push_str(&unescape(x.get(from..t.start)?));
                }
                match (local(t.name(x)), &t.kind) {
                    ("t", kind) => inside = *kind == TagKind::Open,
                    ("p", TagKind::Open) => open.push(String::new()),
                    ("p", TagKind::Close) => out.push_str(&open.pop()?),
                    _ => {}
                }
                from = t.end;
            }
        }
    }
    out.retain(|c| !c.is_whitespace());
    Some(out)
}

/// `new`는 `old`의 형식과 크기를 지킨, 끝까지 풀리는 다른 그림인가. 한 빛깔뿐인 그림은 받은 것과 같아도 된다.
fn redrawn(old: &[u8], new: &[u8]) -> bool {
    let shape = |b: &[u8]| {
        let r = image::ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?;
        let kind = r.format()?;
        let size = r.into_dimensions().ok()?;
        Some((kind, size))
    };
    let usual = (image::ImageFormat::Png, (724, 1024));
    let fits = |s: &(image::ImageFormat, (u32, u32))| {
        use image::ImageFormat::{Bmp, Gif, Jpeg, Png};
        matches!(s.0, Png | Gif | Jpeg | Bmp) && (1..=4096).contains(&s.1 .0) && (1..=4096).contains(&s.1 .1)
    };
    let Ok(full) = image::load_from_memory(new) else { return false };
    let full = full.to_rgb8();
    let plain = || full.pixels().all(|p| Some(p) == full.pixels().next());
    shape(new) == Some(shape(old).filter(fits).unwrap_or(usual)) && (old != new || plain())
}
