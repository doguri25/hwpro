//! 마크다운의 그림 문단: 그림 하나만 든 문단을 짓고(`build.rs`가 부른다) 되읽는다. 그림은 늘 글자처럼 놓인다.
//!
//! 어느 그림인지는 문서의 그림 표 번호(`bin`)로 안다. 지은 그림의 번호는 세션이 적어 두고, 새로 넣은 그림은 다른 번호를 받는다.

use std::sync::Arc;

use rhwp::model::control::Control;
use rhwp::model::image::Picture;
use rhwp::DocumentCore;

use super::picture;
use super::{DocEngine, EngineError};
use crate::protocol::{ErrorCode, PicCrop, PicRef, PicShape, Placement, PICTURE_CROP_FULL};

/// 지을 그림 하나.
#[derive(Debug, Clone)]
pub(crate) struct BuildPic {
    pub bytes: Arc<[u8]>,
    pub ext: &'static str,
    pub width_px: u32,
    pub height_px: u32,
    pub alt: String,
    /// 원문에 적힌 크기(HU). 없으면 픽셀에서 정한다.
    pub size: Option<(u32, u32)>,
    /// 자르고 돌리고 뒤집은 것. `size`는 자른 뒤, 돌리기 전의 크기이고, 자른 변은 뒤집기 전의 그림에서 센다.
    pub shape: Option<PicShape>,
}

/// 원문이 그림을 자르고 돌린 것(ODT).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PicTurn {
    /// 위, 오른쪽, 아래, 왼쪽에서 잘라 낸 길이(HU). 원래 그림의 실제 크기에 견준 값이다.
    pub cut: [i32; 4],
    /// 시계 방향 각도(0~359).
    pub angle: u32,
    pub mirrored: bool,
}

impl BuildPic {
    /// `turn`을 입힌 것. 남는 것이 없게 자르거나 크기를 모르면 None.
    pub fn turned(mut self, turn: &PicTurn) -> Option<BuildPic> {
        if *turn == (PicTurn { cut: [0; 4], angle: 0, mirrored: false }) {
            return Some(self);
        }
        self.size?;
        let (x, y) = super::picture_store::per_inch(&self.bytes);
        let (w, h) = (f64::from(self.width_px) / x * 7200.0, f64::from(self.height_px) / y * 7200.0);
        let part = |cut: i32, full: f64| (f64::from(cut) / full * f64::from(PICTURE_CROP_FULL)).round() as u32;
        let [top, right, bottom, left] = turn.cut;
        let crop = PicCrop { left: part(left, w), top: part(top, h), right: part(right, w), bottom: part(bottom, h) };
        self.shape = Some(PicShape { crop: Some(crop), angle: turn.angle, flip: crate::protocol::PicFlip { horz: turn.mirrored, vert: false } });
        super::crop::precheck(Some(&crop), Some(turn.angle)).then_some(self)
    }
}

/// 바이트를 가려 지을 그림으로. 그릴 수 없는 형식이면 None.
pub(crate) fn build_pic(bytes: Vec<u8>, alt: &str) -> Option<BuildPic> {
    let (format, width_px, height_px) = super::picture_store::sniff(&bytes).ok()?;
    Some(BuildPic { bytes: Arc::from(bytes), ext: super::picture_store::ext_of(format), width_px, height_px, alt: alt.to_owned(), size: None, shape: None })
}

fn picture_in(core: &DocumentCore, para: usize) -> Option<(usize, &Picture)> {
    let p = core.document().sections.first()?.paragraphs.get(para)?;
    p.controls.iter().enumerate().find_map(|(i, c)| if let Control::Picture(x) = c { Some((i, &**x)) } else { None })
}

/// 빈 문단 `para`에 그림을 글자처럼 놓는다. `max`(HU)보다 넓으면 그 너비로 줄인다.
pub(super) fn place(core: &mut DocumentCore, para: usize, pic: &BuildPic, max: u32) -> Result<(), ErrorCode> {
    let (w, h) = pic.size.unwrap_or_else(|| picture::fit_size(pic.width_px, pic.height_px, Some(max)));
    let put = core
        .insert_picture_native(0, para, 0, &[], &pic.bytes, w, h, pic.width_px, pic.height_px, pic.ext, &pic.alt, None, None)
        .map_err(super::build::fail)?;
    let control = picture::control_idx(&put).ok_or(ErrorCode::EditFailed)?;
    let r = PicRef { section: 0, para: para as u32, cell: Vec::new(), control };
    picture::place_new(core, &r, Placement::Inline)
        .and_then(|()| pic.shape.map_or(Ok(()), |s| picture::shape_new(core, &r, (w, h), &s)))
        .map_err(|e: EngineError| e.code)
}

/// 문단에 든 그림의 지금 모습.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PicNow {
    pub control: u32,
    pub bin: u16,
    /// 크기(HU). 돌아간 그림은 바로 세운 크기다.
    pub width: u32,
    pub height: u32,
}

/// 화면의 그림 하나. 확장자와 바이트.
pub(crate) struct PicBytes {
    pub ext: String,
    pub bytes: Arc<[u8]>,
}

impl DocEngine {
    /// 구역 0의 최상위 문단 `para`에 그림이 들었는가.
    pub(crate) fn has_picture(&self, para: u32) -> bool {
        picture_in(&self.core, para as usize).is_some()
    }

    /// 그 문단의 그림의 그림 표 번호.
    pub(crate) fn md_picture(&self, para: u32) -> Option<u16> {
        picture_in(&self.core, para as usize).map(|(_, p)| p.image_attr.bin_data_id)
    }

    /// 구역 0의 최상위 문단 `para`에 든 그림.
    pub(crate) fn picture_now(&self, para: u32) -> Option<PicNow> {
        let (control, p) = picture_in(&self.core, para as usize)?;
        let (width, height) = super::crop::upright(p);
        Some(PicNow { control: control as u32, bin: p.image_attr.bin_data_id, width, height })
    }

    /// 그림 표 번호의 바이트.
    pub(crate) fn picture_bytes(&self, bin: u16) -> Option<PicBytes> {
        let c = self.core.document().bin_data_content.get(usize::from(bin).checked_sub(1)?)?;
        Some(PicBytes { ext: c.extension.trim_start_matches('.').to_ascii_lowercase(), bytes: c.data.load_shared() })
    }

    /// 시험: 그 문단의 그림(지우는 명령의 대상).
    #[cfg(feature = "testkit")]
    pub fn picture_ref_for_test(&self, para: u32) -> Option<PicRef> {
        picture_in(&self.core, para as usize).map(|(i, _)| PicRef { section: 0, para, cell: Vec::new(), control: i as u32 })
    }
}
