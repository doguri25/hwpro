//! 규칙 "미리보기": 고친 문서의 미리보기 글과 그림을 지금 문서의 것으로 갈아 쓴다.
//!
//! 한/글은 저장할 때마다 문서 첫머리의 글(hwp `PrvText`, hwpx `Preview/PrvText.txt`)과 첫 쪽의 그림(`PrvImage`)을 새로 만든다. 받은 것을 그대로 두면
//! 사용자가 지운 글과 사진이 거기 남는다. 그래서 병합본이 받은 바이트와 다르면 글은 늘 다시 만들고 그림은 늘 다시 그린다. 병합과 그 단위
//! 검사(`unit_check`)가 끝난 병합본에서 이 둘만 바꾸므로 그 검사는 전과 같고, 바꾼 것은 `preview_check`가 따로 본다.
//!
//! - 받은 문서에 없는 것은 만들지 않는다.
//! - 글은 지금 문서에서 만든다. 꼴은 한/글이 저장한 문서와 견주어 정했다([`text_of`]).
//! - 그림은 받은 형식과 크기를 지킨다([`Frame`]). 그리지 못했으면 흰 그림이다. 1·2쪽이 모두 받은 때와 같으면 그때만 받은 그림을 둔다(쪽 나누기가
//!   한/글과 달라 우리 2쪽에 있는 것이 그림에 보일 수 있다).
//! - 첫 쪽이 그대로여도 그린다. 받은 그림이 이미 낡았을 수 있다: 예전 판이 고친 파일의 그림에는 그때 지운 것이 있다.
//! - 읽을 수 없는 것은 그대로 둔다. 미리보기는 저장을 막지 않는다.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use image::{DynamicImage, ImageFormat, ImageReader, RgbImage};
use rhwp::model::control::Control;
use rhwp::model::document::Document;
use rhwp::model::paragraph::Paragraph;
use rhwp::model::shape::ShapeObject;
use sha2::{Digest, Sha256};

use super::{hwpx, preview_draw, BaseFormat, PreserveError};

/// 글의 한도(UTF-16). 넘치면 여기서 자르고, 칸 안에서 잘렸으면 `>` 하나로 닫는다.
const LIMIT: usize = 1022;

/// 미리보기에 그릴 첫 쪽.
#[derive(Debug, Clone, Default)]
pub struct FirstPage {
    /// 지금 첫 쪽의 SVG. 만들지 못했으면 없다.
    pub svg: Option<Arc<str>>,
    /// 1쪽과 2쪽이 모두 받은 때와 같은가. 그러면 그리지 못했을 때 받은 그림을 둔다.
    pub same: bool,
}

/// 문서가 들고 있는, 마지막으로 그린 그림. 첫 쪽이 그대로인 다음 저장은 다시 그리지 않는다.
pub(crate) type Drawn = Arc<Mutex<Drawing>>;

#[derive(Debug, Default)]
pub(crate) enum Drawing {
    #[default]
    None,
    /// 그리는 중이다. 이것이 저장이 볼 때까지 남아 있으면 기다리는 시간을 넘긴 것이다.
    Busy,
    /// SVG의 해시와 틀, 그 바이트.
    Done([u8; 32], Frame, Vec<u8>),
}

/// 미리보기 그림의 형식과 크기.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frame {
    kind: ImageFormat,
    width: u32,
    height: u32,
}

impl Frame {
    /// 이보다 크다고 적힌 그림은 그 크기로 만들지 않는다.
    const MAX_SIDE: u32 = 4096;
    /// 읽을 수 없는 그림 대신 넣는 것의 틀. 한/글의 세로 쪽 그림이 이 크기다.
    const USUAL: Frame = Frame { kind: ImageFormat::Png, width: 724, height: 1024 };

    pub(crate) fn of(old: &[u8]) -> Frame {
        let read = || {
            let r = ImageReader::new(Cursor::new(old)).with_guessed_format().ok()?;
            let kind = r.format().filter(|k| matches!(k, ImageFormat::Png | ImageFormat::Gif | ImageFormat::Jpeg | ImageFormat::Bmp))?;
            let (width, height) = r.into_dimensions().ok()?;
            let ok = |n| (1..=Frame::MAX_SIDE).contains(&n);
            (ok(width) && ok(height)).then_some(Frame { kind, width, height })
        };
        read().unwrap_or(Frame::USUAL)
    }

    fn encode(&self, picture: RgbImage) -> Option<Vec<u8>> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(picture).write_to(&mut out, self.kind).ok()?;
        Some(out.into_inner())
    }

    fn white(&self) -> Option<Vec<u8>> {
        self.encode(RgbImage::from_pixel(self.width, self.height, image::Rgb([255; 3])))
    }

    /// 첫 쪽 `svg`를 이 틀로 그린 것. `wait` 안에 못 그리면 `None`이고, 그것은 뒤에서 마저 그려 다음 저장이 쓴다.
    fn drawn(self, svg: &Arc<str>, last: &Drawn, wait: Duration) -> Option<Vec<u8>> {
        // rhwp가 만든 묶음의 그림은 한 점이다.
        if self.width.min(self.height) < 8 {
            return None;
        }
        let key: [u8; 32] = Sha256::digest(svg.as_bytes()).into();
        let held = || match &*hold(last) {
            Drawing::Done(k, frame, bytes) if *k == key && *frame == self => Some(bytes.clone()),
            _ => None,
        };
        if let Some(bytes) = held() {
            return Some(bytes);
        }
        if matches!(std::mem::replace(&mut *hold(last), Drawing::Busy), Drawing::Busy) {
            return None;
        }
        let (svg, slot) = (svg.clone(), last.clone());
        let runs = preview_draw::aside(wait, move || {
            let draw = || self.encode(preview_draw::draw(&svg, self.width, self.height)?);
            let bytes = catch_unwind(AssertUnwindSafe(draw)).ok().flatten();
            *hold(&slot) = bytes.map_or(Drawing::None, |b| Drawing::Done(key, self, b));
        });
        if !runs {
            *hold(last) = Drawing::None;
        }
        held()
    }
}

fn hold(last: &Drawn) -> MutexGuard<'_, Drawing> {
    last.lock().unwrap_or_else(|e| e.into_inner())
}

/// 병합본 `merged`의 미리보기를 글 `text`와 첫 쪽 `first`로 갈아 쓴 것과, 받은 그림을 그대로 두었는가. 바꿀 것이 없으면 `None`. `last`가 없으면 그림을
/// 그리지 않는다.
pub(crate) fn renew(format: BaseFormat, merged: &[u8], text: &str, first: &FirstPage, last: Option<&Drawn>) -> Result<Option<(Vec<u8>, bool)>, PreserveError> {
    let mut new = BTreeMap::new();
    let (held_text, held_picture) = read(format, merged)?;
    if let Some((name, old)) = held_text {
        let bytes: Vec<u8> = match format {
            BaseFormat::Hwp => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            BaseFormat::Hwpx => text.as_bytes().to_vec(),
        };
        if bytes != old {
            new.insert(name, bytes);
        }
    }
    let mut kept = true;
    if let Some((name, old)) = held_picture {
        let frame = Frame::of(&old);
        let drawn = first.svg.as_ref().zip(last).and_then(|(svg, last)| frame.drawn(svg, last, preview_draw::WAIT));
        // 보이지 않는 것만 고쳤으면 우리가 그려 둔 그림과 같다.
        kept = drawn.as_ref().map_or(first.same, |d| *d == old);
        if !kept {
            new.insert(name, drawn.or_else(|| frame.white()).ok_or_else(|| PreserveError::Parse("미리보기 그림 쓰기".into()))?);
        }
    }
    if new.is_empty() {
        return Ok(None);
    }
    match format {
        BaseFormat::Hwp => swap_streams(merged, &new).map_err(|e| PreserveError::Parse(format!("미리보기 쓰기: {e}"))),
        BaseFormat::Hwpx => hwpx::swap_files(merged, &new),
    }
    .map(|file| Some((file, kept)))
}

/// 묶음 `file`을 읽어 만든 글([`text_of`]).
pub(crate) fn opening_in(file: &[u8]) -> Option<String> {
    catch_unwind(AssertUnwindSafe(|| rhwp::parser::parse_document(file).ok().map(|d| text_of(&d)))).ok().flatten()
}

/// 글을 만들 수 없을 때의 것. 한/글이 빈 문서에 적는 글이다.
pub(crate) const BLANK: &str = "\r\n";

type Part = Option<(String, Vec<u8>)>;

/// 묶음이 가진 미리보기 글과 그림(이름, 바이트). 읽을 수 없는 것은 없는 것으로 본다.
fn read(format: BaseFormat, file: &[u8]) -> Result<(Part, Part), PreserveError> {
    let held = |part: Result<Part, PreserveError>| {
        part.unwrap_or_else(|e| {
            eprintln!("빛글: 미리보기를 읽지 못해 받은 그대로 둠: {e}");
            None
        })
    };
    if format == BaseFormat::Hwpx {
        return Ok((held(hwpx::file_under(file, "Preview/PrvText.")), held(hwpx::file_under(file, "Preview/PrvImage."))));
    }
    let io = |e: std::io::Error| PreserveError::Parse(format!("미리보기 읽기: {e}"));
    let mut c = cfb::CompoundFile::open(Cursor::new(file)).map_err(io)?;
    let mut take = |name: &str| -> Result<Part, PreserveError> {
        if !c.is_stream(name) {
            return Ok(None);
        }
        let mut v = Vec::new();
        c.open_stream(name).and_then(|mut s| s.read_to_end(&mut v)).map_err(io)?;
        Ok(Some((name.to_owned(), v)))
    };
    Ok((held(take("/PrvText")), held(take("/PrvImage"))))
}

/// 스트림을 갈아 쓴다. 옛 바이트는 먼저 0으로 덮는다: 그러지 않으면 파일의 빈 자리에 남는다.
fn swap_streams(file: &[u8], new: &BTreeMap<String, Vec<u8>>) -> std::io::Result<Vec<u8>> {
    let mut c = cfb::CompoundFile::open(Cursor::new(file.to_vec()))?;
    for (name, data) in new {
        let len = c.entry(name)?.len() as usize;
        c.open_stream(name)?.write_all(&vec![0; len])?;
        c.create_stream(name)?.write_all(data)?;
    }
    c.flush()?;
    Ok(c.into_inner().into_inner())
}

/// 문서 첫머리의 글을 한/글이 미리보기에 적는 꼴로 쓴 것.
///
/// - 문단마다 `\r\n`으로 끝난다. 이어지는 빈 문단은 하나만 적는다(표나 그림이 든 문단은 빈 문단이 아니다).
/// - 표는 칸마다 `<글>`이고, 첫 열의 칸 앞에서 줄을 바꾼다. 글상자도 `<글>`이다(묶은 개체 안의 것도). 그 안의 문단은 빈칸 하나로 잇는다.
/// - 탭과 고정폭 빈칸과 묶음 빈칸은 빈칸이고, 강제 줄바꿈과 제어 하이픈은 없앤다.
/// - 머리말과 꼬리말, 각주와 미주, 숨은 설명, 캡션은 적지 않는다.
pub(crate) fn text_of(doc: &Document) -> String {
    let mut w = Writer::default();
    for section in &doc.sections {
        let mut blank = false;
        for p in &section.paragraphs {
            let empty = p.text.is_empty() && p.controls.iter().all(|c| matches!(c, Control::SectionDef(_) | Control::ColumnDef(_)));
            if empty && blank {
                continue;
            }
            blank = empty;
            w.para(p);
            w.put("\r\n");
            if w.full {
                break;
            }
        }
    }
    String::from_utf16_lossy(&w.out)
}

#[derive(Default)]
struct Writer {
    out: Vec<u16>,
    /// 열린 `<`의 수.
    depth: usize,
    full: bool,
}

impl Writer {
    fn put(&mut self, s: &str) {
        for u in s.encode_utf16() {
            if self.full {
                return;
            }
            if self.out.len() < LIMIT {
                self.out.push(u);
                continue;
            }
            self.full = true;
            if self.out.last().is_some_and(|c| (0xd800..0xdc00).contains(c)) {
                self.out.pop();
            }
            if self.out.last() == Some(&0x0d) {
                self.out.push(0x0a);
            } else if self.depth > 0 {
                self.out.push(u16::from(b'>'));
            }
        }
    }

    fn para(&mut self, p: &Paragraph) {
        let chars: Vec<char> = p.text.chars().collect();
        let at = p.control_text_positions();
        let mut done = 0;
        for (k, c) in p.controls.iter().enumerate() {
            let to = at.get(k).copied().unwrap_or(done).min(chars.len());
            if to > done {
                self.text(p, &chars, done, to);
                done = to;
            }
            match c {
                Control::Table(t) => {
                    for cell in &t.cells {
                        if cell.col == 0 && cell.row > 0 {
                            self.put("\r\n");
                        }
                        self.list(&cell.paragraphs);
                        if self.full {
                            return;
                        }
                    }
                }
                Control::Shape(s) => self.shape(s),
                _ => {}
            }
        }
        self.text(p, &chars, done, chars.len());
    }

    fn text(&mut self, p: &Paragraph, chars: &[char], from: usize, to: usize) {
        let mut out = String::new();
        for (i, c) in chars.iter().enumerate().take(to).skip(from) {
            match c {
                '\u{fffc}' | '\n' => {}
                '\u{ad}' if p.control_mask & (1 << 24) != 0 => {}
                '\t' => out.push(' '),
                '\u{2007}' if !p.literal_figure_spaces.contains(&i) => out.push(' '),
                '\u{a0}' if p.nb_space_is_control_at(i) => out.push(' '),
                c => out.push(*c),
            }
        }
        self.put(&out);
    }

    fn list(&mut self, paras: &[Paragraph]) {
        self.put("<");
        self.depth += 1;
        for (i, p) in paras.iter().enumerate() {
            if i > 0 {
                self.put(" ");
            }
            self.para(p);
            if self.full {
                return;
            }
        }
        self.put(">");
        self.depth -= 1;
    }

    fn shape(&mut self, s: &ShapeObject) {
        if let ShapeObject::Group(g) = s {
            g.children.iter().for_each(|c| self.shape(c));
        } else if let Some(b) = s.drawing().and_then(|d| d.text_box.as_ref()) {
            self.list(&b.paragraphs);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// 오래 걸리는 그림은 정한 시간만 기다린다. 뒤에서 다 그린 것은 다음 저장이 쓰고, 그때까지 그 문서는 또 그리지 않는다.
    #[test]
    fn a_slow_picture_does_not_hold_the_save() {
        let (go, gone) = mpsc::channel::<()>();
        let (done, ended) = mpsc::channel();
        assert!(preview_draw::aside(Duration::from_millis(20), move || {
            let _ = gone.recv();
            done.send(()).unwrap();
        }));
        assert!(ended.try_recv().is_err(), "끝나지 않은 일을 기다림");
        drop(go);
        ended.recv().unwrap();

        let svg: Arc<str> = r#"<svg xmlns="http://www.w3.org/2000/svg" width="724" height="1024"><rect width="724" height="1024" fill="red"/></svg>"#.into();
        let last = Drawn::default();
        let draw = |wait| Frame::USUAL.drawn(&svg, &last, wait);
        *hold(&last) = Drawing::Busy;
        assert!(draw(preview_draw::WAIT).is_none());
        *hold(&last) = Drawing::None;
        let bytes = draw(preview_draw::WAIT).unwrap();
        let p = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!((p.dimensions(), p.get_pixel(9, 9).0), ((724, 1024), [255, 0, 0]));
        assert!(draw(Duration::ZERO) == Some(bytes), "그려 둔 것을 쓴다");

        // 늦은 그림 대신 1·2쪽이 그대로면 받은 그림을, 아니면 흰 그림을 넣는다.
        *hold(&last) = Drawing::Busy;
        for hwpx in [false, true] {
            let format = if hwpx { BaseFormat::Hwpx } else { BaseFormat::Hwp };
            let b = if hwpx { crate::testkit::hwpx_fixture(1) } else { crate::testkit::hwp_fixture(1) };
            let picture = |b: &[u8]| read(format, b).unwrap().1.unwrap();
            let (name, _) = picture(&b);
            let new = BTreeMap::from([(name, crate::testkit::png_bytes(72, 102))]);
            let b = if hwpx { hwpx::swap_files(&b, &new).unwrap() } else { swap_streams(&b, &new).unwrap() };
            let late = |same| renew(format, &b, "새 글", &FirstPage { svg: Some(svg.clone()), same }, Some(&last)).unwrap().unwrap();
            let (file, kept) = late(true);
            assert!(kept && picture(&file) == picture(&b), "hwpx={hwpx}");
            let (file, kept) = late(false);
            let white = image::load_from_memory(&picture(&file).1).unwrap().to_rgb8();
            assert!(!kept && white.dimensions() == (72, 102) && white.pixels().all(|p| p.0 == [255; 3]), "hwpx={hwpx}");
        }
    }
}
