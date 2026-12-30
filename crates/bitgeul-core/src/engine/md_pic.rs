//! 마크다운의 그림 문단: 그림 하나만 든 문단을 짓고(`build.rs`가 부른다) 되읽는다. 그림은 늘 글자처럼 놓인다.
//!
//! 어느 그림인지는 문서의 그림 표 번호(`bin`)로 안다. 지은 그림의 번호는 세션이 적어 두고, 새로 넣은 그림은 다른 번호를 받는다.

use std::sync::Arc;

use rhwp::model::control::Control;
use rhwp::model::image::Picture;
use rhwp::DocumentCore;

use super::picture;
use super::{DocEngine, EngineError};
use crate::protocol::{ErrorCode, PicRef, Placement};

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
}

/// 바이트를 가려 지을 그림으로. 그릴 수 없는 형식이면 None.
pub(crate) fn build_pic(bytes: Vec<u8>, alt: &str) -> Option<BuildPic> {
    let (format, width_px, height_px) = super::picture_store::sniff(&bytes).ok()?;
    Some(BuildPic { bytes: Arc::from(bytes), ext: super::picture_store::ext_of(format), width_px, height_px, alt: alt.to_owned(), size: None })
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
    picture::place_new(core, &r, Placement::Inline).map_err(|e: EngineError| e.code)
}

/// 문단에 든 그림의 지금 모습.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PicNow {
    pub control: u32,
    pub bin: u16,
    /// 크기(HU).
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
        Some(PicNow { control: control as u32, bin: p.image_attr.bin_data_id, width: p.common.width, height: p.common.height })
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
