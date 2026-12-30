//! 자른 그림에서 보이는 부분만 남기기. 자르기는 문서에 "보일 네모"로만 적혀 있고 그림 파일에는 잘라 낸 부분이 그대로 있다. 마크다운과 빛글이 적는 odt에는
//! 그 네모를 적을 자리가 없어, 가리려고 자른 것이 드러난다. 화질을 잃지 않는 형식(PNG, BMP)은 정말로 잘라 PNG로 적고, 그 밖(JPEG 따위)은 그대로
//! 두고 센다([`super::Pictures::uncut`]).

use std::io::Cursor;

use image::codecs::bmp::BmpDecoder;
use image::codecs::png::{PngDecoder, PngEncoder};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, Limits};

use crate::engine::crop::Seen;

/// 반올림해 적힌 자리를 봐주는 거리(px).
const NEAR: f64 = 0.05;

/// `bytes`에서 `seen`만 남긴 PNG. 화질을 잃지 않고는 자를 수 없으면 `None`.
pub(super) fn cut(bytes: &[u8], seen: Seen) -> Option<Vec<u8>> {
    let mut icc = None;
    let whole = match image::guess_format(bytes).ok()? {
        ImageFormat::Png => {
            let mut d = PngDecoder::with_limits(Cursor::new(bytes), Limits::default()).ok()?;
            // 움직이는 그림은 첫 모습만 남는다.
            if d.is_apng().ok()? {
                return None;
            }
            icc = d.icc_profile().ok()?;
            DynamicImage::from_decoder(d).ok()?
        }
        ImageFormat::Bmp => {
            let mut d = BmpDecoder::new(Cursor::new(bytes)).ok()?;
            d.set_limits(Limits::default()).ok()?;
            DynamicImage::from_decoder(d).ok()?
        }
        _ => return None,
    };
    // 걸친 픽셀은 버린다: 잘라 낸 쪽이 한 줄도 남지 않게.
    let span = |from: u32, to: u32, full: u32| {
        let at = |part: u32| f64::from(part) / f64::from(Seen::FULL) * f64::from(full);
        let (a, b) = ((at(from) - NEAR).ceil().max(0.0) as u32, ((at(to) + NEAR).floor() as u32).min(full));
        (a < b).then(|| (a, b - a))
    };
    let (x, w) = span(seen.left, seen.right, whole.width())?;
    let (y, h) = span(seen.top, seen.bottom, whole.height())?;
    let mut out = Vec::new();
    let mut to = PngEncoder::new(&mut out);
    if let Some(icc) = icc {
        to.set_icc_profile(icc).ok()?;
    }
    whole.crop_imm(x, y, w, h).write_with_encoder(to).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit;

    #[test]
    fn only_what_is_seen_is_left() {
        let seen = Seen { left: 250_000, top: 0, right: 1_000_000, bottom: 500_000 };
        for bytes in [testkit::png_bytes(40, 20), testkit::bmp_bytes(40, 20)] {
            let whole = image::load_from_memory(&bytes).unwrap().to_rgba8();
            let part = image::load_from_memory(&cut(&bytes, seen).unwrap()).unwrap().to_rgba8();
            assert_eq!(part.dimensions(), (30, 10));
            assert!(part.enumerate_pixels().all(|(x, y, p)| p == whole.get_pixel(x + 10, y)), "픽셀이 그대로다");
        }
        assert_eq!(cut(&testkit::jpeg_bytes(40, 20, false, false), seen), None);
        assert_eq!(cut(b"BM", seen), None);
        // 픽셀에 걸친 자리는 안쪽으로 좁힌다.
        let part = cut(&testkit::png_bytes(10, 10), Seen { left: 120_000, top: 0, right: 880_000, bottom: 1_000_000 }).unwrap();
        assert_eq!(image::load_from_memory(&part).unwrap().width(), 6);
        assert_eq!(cut(&testkit::png_bytes(10, 10), Seen { left: 110_000, top: 0, right: 190_000, bottom: 1_000_000 }), None);
    }
}
