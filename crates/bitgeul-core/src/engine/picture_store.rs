//! 그림 표(M3c): 문서마다 하나, 바이트 SHA-256(16진 64글자)이 이름이다. 같은 바이트는 한 항목.
//!
//! 화면이 올린 바이트(`pic_put`)를 `sniff`로 가려(내용으로, 확장자는 믿지 않는다) 담고, 편집 명령이 이름만 들고 온다.
//! 사는 동안: 되돌리기 기록이 가리키는 이름은 늘 두고, 그 밖은 가장 최근에 올린 `PICTURE_STORE_SPARE`개까지.
//! 문서를 닫으면 엔진과 함께 버린다.

use std::fmt::Write as _;
use std::io::Cursor;
use std::sync::Arc;

use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};

use crate::protocol::{
    ErrorCode, PicFormat, PicInfo, PicName, PICTURE_MAX_BYTES, PICTURE_MAX_SIDE_PX, PICTURE_STORE_SPARE,
};

/// 그림 표의 항목 하나.
#[derive(Debug, Clone)]
pub(crate) struct PicEntry {
    pub info: PicInfo,
    pub bytes: Arc<[u8]>,
    /// rhwp에 주는 확장자(형식에서 정한다).
    pub ext: &'static str,
}

/// 그림 머리를 읽어 형식과 픽셀 크기를 가린다. 바이트는 바꾸지 않는다.
/// 20MB 넘음 `PictureTooLarge`. 형식이 PNG·JPEG·GIF·BMP가 아니거나 머리가 깨졌거나 크기가 0·한 변 30,000px 넘음 `PictureFormat`.
pub fn sniff(bytes: &[u8]) -> Result<(PicFormat, u32, u32), ErrorCode> {
    if bytes.len() > PICTURE_MAX_BYTES {
        return Err(ErrorCode::PictureTooLarge);
    }
    let guessed = image::guess_format(bytes).map_err(|_| ErrorCode::PictureFormat)?;
    let format = match guessed {
        ImageFormat::Png => PicFormat::Png,
        ImageFormat::Jpeg => PicFormat::Jpeg,
        ImageFormat::Gif => PicFormat::Gif,
        ImageFormat::Bmp => PicFormat::Bmp,
        _ => return Err(ErrorCode::PictureFormat),
    };
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), guessed)
        .into_dimensions()
        .map_err(|_| ErrorCode::PictureFormat)?;
    if w == 0 || h == 0 || w > PICTURE_MAX_SIDE_PX || h > PICTURE_MAX_SIDE_PX {
        return Err(ErrorCode::PictureFormat);
    }
    Ok((format, w, h))
}

/// 그림에 적힌 1인치의 점 수(가로, 세로). 적혀 있지 않으면 96이다. LibreOffice처럼 png는 pHYs(미터), jpg는 JFIF 머리만 본다(EXIF의 해상도는 보지 않는다).
pub(crate) fn per_inch(bytes: &[u8]) -> (f64, f64) {
    let known = match image::guess_format(bytes) {
        Ok(ImageFormat::Png) => png_density(bytes),
        Ok(ImageFormat::Jpeg) => jpeg_density(bytes),
        Ok(ImageFormat::Bmp) => {
            let at = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
            at(14).filter(|n| *n >= 40).and_then(|_| Some((f64::from(at(38)?) * 0.0254, f64::from(at(42)?) * 0.0254)))
        }
        _ => None,
    };
    known.filter(|(x, y)| (1.0..=100_000.0).contains(x) && (1.0..=100_000.0).contains(y)).unwrap_or((96.0, 96.0))
}

fn png_density(bytes: &[u8]) -> Option<(f64, f64)> {
    let word = |i: usize| Some(u32::from_be_bytes(bytes.get(i..i.checked_add(4)?)?.try_into().ok()?));
    let mut at = 8usize;
    loop {
        let len = word(at)? as usize;
        match bytes.get(at + 4..at + 8)? {
            b"pHYs" => return (*bytes.get(at + 16)? == 1).then_some((f64::from(word(at + 8)?) * 0.0254, f64::from(word(at + 12)?) * 0.0254)),
            b"IDAT" => return None,
            _ => at = at.checked_add(len)?.checked_add(12)?,
        }
    }
}

fn jpeg_density(bytes: &[u8]) -> Option<(f64, f64)> {
    let mut at = 2usize;
    while let [0xff, mark @ 0xe0..=0xef, a, b] = *bytes.get(at..at + 4)? {
        let part = bytes.get(at + 4..at + 2 + usize::from(u16::from_be_bytes([a, b])))?;
        if let (0xe0, [b'J', b'F', b'I', b'F', 0, _, _, unit, x0, x1, y0, y1, ..]) = (mark, part) {
            let by = match unit {
                1 => 1.0,
                2 => 2.54,
                _ => return None,
            };
            return Some((f64::from(u16::from_be_bytes([*x0, *x1])) * by, f64::from(u16::from_be_bytes([*y0, *y1])) * by));
        }
        at += 4 + part.len();
    }
    None
}

pub(crate) fn ext_of(format: PicFormat) -> &'static str {
    match format {
        PicFormat::Png => "png",
        PicFormat::Jpeg => "jpg",
        PicFormat::Gif => "gif",
        PicFormat::Bmp => "bmp",
    }
}

/// 바이트의 SHA-256을 16진 64글자로.
pub(crate) fn name_of(bytes: &[u8]) -> PicName {
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    digest.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// 문서 하나의 그림 표. 앞이 오래된 것, 뒤가 가장 최근에 올린 것.
#[derive(Debug, Default)]
pub(crate) struct PictureStore {
    entries: Vec<PicEntry>,
}

impl PictureStore {
    /// 바이트를 가려 담는다. 같은 바이트면 새 항목 없이 가장 최근으로 옮기고 같은 정보를 준다.
    pub(crate) fn put(&mut self, bytes: Vec<u8>) -> Result<PicInfo, ErrorCode> {
        let (format, width_px, height_px) = sniff(&bytes)?;
        let name = name_of(&bytes);
        if let Some(i) = self.entries.iter().position(|e| e.info.name == name) {
            let entry = self.entries.remove(i);
            let info = entry.info.clone();
            self.entries.push(entry);
            return Ok(info);
        }
        let info = PicInfo { name, format, width_px, height_px, bytes: bytes.len() as u64 };
        self.entries.push(PicEntry { info: info.clone(), bytes: Arc::from(bytes), ext: ext_of(format) });
        Ok(info)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&PicEntry> {
        self.entries.iter().find(|e| e.info.name == name)
    }

    /// `used`(되돌리기 기록이 가리키는 이름)는 모두 두고, 그 밖은 가장 최근 `PICTURE_STORE_SPARE`개만 둔다.
    pub(crate) fn retain<'a>(&mut self, used: impl Iterator<Item = &'a PicName>) {
        let used: Vec<&PicName> = used.collect();
        let mut spare = PICTURE_STORE_SPARE;
        let mut keep = vec![false; self.entries.len()];
        for (i, e) in self.entries.iter().enumerate().rev() {
            if used.iter().any(|n| **n == e.info.name) {
                keep[i] = true;
            } else if spare > 0 {
                spare -= 1;
                keep[i] = true;
            }
        }
        let mut i = 0;
        self.entries.retain(|_| {
            i += 1;
            keep[i - 1]
        });
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn names(&self) -> Vec<PicName> {
        self.entries.iter().map(|e| e.info.name.clone()).collect()
    }
}
