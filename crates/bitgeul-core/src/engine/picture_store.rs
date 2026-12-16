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
    #[allow(dead_code)] // T3(넣기)이 쓴다.
    pub bytes: Arc<[u8]>,
    /// rhwp에 주는 확장자(형식에서 정한다).
    #[allow(dead_code)] // T3(넣기)이 쓴다.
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

fn ext_of(format: PicFormat) -> &'static str {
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

    #[allow(dead_code)] // T3(넣기)이 쓴다.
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

    pub(crate) fn names(&self) -> Vec<PicName> {
        self.entries.iter().map(|e| e.info.name.clone()).collect()
    }
}
