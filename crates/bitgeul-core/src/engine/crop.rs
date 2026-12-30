//! 그림 자르기와 돌리기, 뒤집기(`ShapePicture`), 돌아간 그림의 크기 바꾸기.
//!
//! - 자르기는 원본의 바이트를 건드리지 않는다. 한글은 그림에 "원본에서 보일 네모"(`crop`)와 그 좌표계에서 원본 전체의 크기(`img_dim`)를 적는다. rhwp의
//!   그림 속성 JSON은 자르기의 기준으로 개체의 처음 크기를 쓰는데, 그것은 원본 크기가 아니라서(rhwp 렌더러의 주석) 여기서 모형에 바로 적는다.
//! - 원본 전체의 크기가 안 적힌 옛 그림은 rhwp가 그릴 때와 같은 방법으로 어림하고(`Window::of`), 자를 때 함께 적는다. 안 그러면 잘린 뒤의 네모를
//!   전체로 어림해 그림이 늘어난다. 적을 자리를 모르는 그림(효과가 있는 옛 hwp)은 자르지 않는다.
//! - 돌아간 그림의 `common` 크기는 돌아간 뒤의 바깥 네모이고, 바로 세웠을 때의 크기는 `current_width`·`current_height`다. rhwp는 돌아간 그림의
//!   너비를 바꾸라고 하면 바로 세운 너비를 같은 비율로 바꾸므로 90도 돌아간 그림에서 가로와 세로가 뒤바뀐다. 그래서 먼저 모형을 바로 세우고,
//!   바로 세운 크기와 각도를 한 번에 준다.

use rhwp::model::image::Picture;
use rhwp::model::shape::{HorzAlign, HorzRelTo, VertAlign, VertRelTo};
use rhwp::DocumentCore;
use serde_json::{json, Map, Value};

use super::picture::natural_px;
use crate::protocol::{PicCrop, PicFlip, PicShape, HU_PER_PX, PICTURE_CROP_FULL, PICTURE_MIN_HU};

/// 자르기 좌표계에서 원본 전체의 크기와 보이는 네모(왼쪽, 위, 오른쪽, 아래).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Window {
    full: (f64, f64),
    seen: [f64; 4],
}

impl Window {
    /// 모르면 None: 원본을 읽지 못하는데 전체 크기도 안 적혔거나, 보이는 네모가 비었다.
    fn of(core: &DocumentCore, pic: &Picture) -> Option<Window> {
        let seen = pic.render_crop_rect().map(|(l, t, r, b)| [l, t, r, b].map(f64::from));
        let full = match (pic.crop_reference_size(), seen) {
            (Some((w, h)), _) => (f64::from(w), f64::from(h)),
            (None, seen) => {
                let (w, h) = natural_px(core, pic).map(|(w, h)| (f64::from(w), f64::from(h)))?;
                let scale = seen.map_or(f64::from(HU_PER_PX), |s| guessed_scale(s, w, h));
                (w * scale, h * scale)
            }
        };
        let [l, t, r, b] = seen.unwrap_or([0.0, 0.0, full.0, full.1]);
        let seen = [l.max(0.0), t.max(0.0), r.min(full.0), b.min(full.1)];
        (full.0 > 0.0 && full.1 > 0.0 && seen[2] > seen[0] && seen[3] > seen[1]).then_some(Window { full, seen })
    }

    fn size(&self) -> (f64, f64) {
        (self.seen[2] - self.seen[0], self.seen[3] - self.seen[1])
    }

    fn middle(&self) -> (f64, f64) {
        ((self.seen[0] + self.seen[2]) / 2.0, (self.seen[1] + self.seen[3]) / 2.0)
    }

    /// 네 변에서 잘라 낸 몫. 뒤집힌 그림은 보이는 대로 좌우나 위아래를 바꾼다.
    fn crop(&self, flips: (bool, bool)) -> PicCrop {
        let part = |v: f64, full: f64| (v / full * f64::from(PICTURE_CROP_FULL)).round() as u32;
        let ((w, h), [l, t, r, b]) = (self.full, self.seen);
        turned_over(PicCrop { left: part(l, w), top: part(t, h), right: part(w - r, w), bottom: part(h - b, h) }, flips)
    }

    /// `crop`만큼 자른 것. 지금과 같은 변은 적힌 값을 그대로 둔다(만분율로 오가며 조금씩 밀리지 않는다).
    fn cut(&self, crop: PicCrop, flips: (bool, bool)) -> Window {
        let (now, crop) = (self.crop((false, false)), turned_over(crop, flips));
        let at = |v: u32, full: f64| (f64::from(v) / f64::from(PICTURE_CROP_FULL) * full).round();
        let ((w, h), [l, t, r, b]) = (self.full, self.seen);
        let seen = [
            if crop.left == now.left { l } else { at(crop.left, w) },
            if crop.top == now.top { t } else { at(crop.top, h) },
            if crop.right == now.right { r } else { w - at(crop.right, w) },
            if crop.bottom == now.bottom { b } else { h - at(crop.bottom, h) },
        ];
        Window { full: self.full, seen }
    }
}

/// 원본 전체의 크기가 안 적힌 그림에서 1픽셀이 자르기 좌표로 얼마인지. rhwp `compute_image_crop_src`와 같은 셈이다.
fn guessed_scale([l, t, r, b]: [f64; 4], w: f64, h: f64) -> f64 {
    let axis = |from: f64, to: f64, px: f64| (from == 0.0 && to > 0.0 && px > 0.0).then_some(to / px);
    match (axis(l, r, w), axis(t, b, h)) {
        (Some(x), Some(y)) => x.max(y),
        (Some(x), None) | (None, Some(x)) => x,
        (None, None) => f64::from(HU_PER_PX),
    }
}

fn turned_over(c: PicCrop, (horz, vert): (bool, bool)) -> PicCrop {
    let (left, right) = if horz { (c.right, c.left) } else { (c.left, c.right) };
    let (top, bottom) = if vert { (c.bottom, c.top) } else { (c.top, c.bottom) };
    PicCrop { left, top, right, bottom }
}

fn flips(pic: &Picture) -> (bool, bool) {
    (pic.shape_attr.horz_flip, pic.shape_attr.vert_flip)
}

/// 원본 전체의 크기를 적을 수 있는가: 이미 적혔거나, 꼬리가 없거나(새로 적는다), 꼬리에 효과가 없어 뒤에 붙일 수 있다.
fn can_note_full(pic: &Picture) -> bool {
    let tail = &pic.raw_picture_extra;
    pic.img_dim != (0, 0) || matches!(tail.len(), 0 | 1 | 5) || (tail.len() == 9 && tail[5..] == [0; 4])
}

/// 원본 전체의 크기를 적는다(없던 것만).
fn note_full(pic: &mut Picture, full: (f64, f64)) {
    if pic.img_dim != (0, 0) {
        return;
    }
    pic.img_dim = (full.0.round() as u32, full.1.round() as u32);
    let tail = &mut pic.raw_picture_extra;
    if !tail.is_empty() {
        tail.resize(9, 0);
        tail.extend_from_slice(&pic.img_dim.0.to_le_bytes());
        tail.extend_from_slice(&pic.img_dim.1.to_le_bytes());
    }
}

/// 돌아간 각도(0~359).
pub(super) fn angle_of(pic: &Picture) -> u32 {
    i32::from(pic.shape_attr.rotation_angle).rem_euclid(360) as u32
}

/// 그림이 잘리고 돌아간 모양.
pub(crate) fn shape_of(core: &DocumentCore, pic: &Picture) -> PicShape {
    let crop = Window::of(core, pic).filter(|_| can_note_full(pic)).map(|w| w.crop(flips(pic)));
    let (horz, vert) = flips(pic);
    PicShape { crop, angle: angle_of(pic), flip: PicFlip { horz, vert } }
}

/// 원본에서 보이는 네모. 변마다 원본의 왼쪽이나 위에서 잰 몫(`FULL`분율)이고, 뒤집기와 돌리기 앞의 것이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Seen {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Seen {
    pub const FULL: u32 = 1_000_000;
}

/// 자른 그림이면 보이는 네모. 자르지 않았거나 알 수 없으면 `None`.
pub(crate) fn seen_of(core: &DocumentCore, pic: &Picture) -> Option<Seen> {
    let w = Window::of(core, pic)?;
    let c = w.crop((false, false));
    let part = |v: f64, full: f64| (v / full * f64::from(Seen::FULL)).round() as u32;
    let ((x, y), [l, t, r, b]) = (w.full, w.seen);
    (c.left + c.top + c.right + c.bottom > 0).then(|| Seen { left: part(l, x), top: part(t, y), right: part(r, x), bottom: part(b, y) })
}

/// 문서를 보지 않는 검사.
pub(super) fn precheck(crop: Option<&PicCrop>, angle: Option<u32>) -> bool {
    let left = |a: u32, b: u32| a.checked_add(b).is_some_and(|cut| cut < PICTURE_CROP_FULL);
    crop.is_none_or(|c| left(c.left, c.right) && left(c.top, c.bottom)) && angle.is_none_or(|a| a < 360)
}

/// 바로 세운 `size`를 `angle`만큼 돌렸을 때의 바깥 네모. 반올림이 rhwp와 같아야 자리를 미리 셀 수 있다.
fn turned((w, h): (u32, u32), angle: u32) -> (u32, u32) {
    if angle == 0 {
        return (w, h);
    }
    let (sin, cos) = f64::from(angle).to_radians().sin_cos();
    let (w, h, sin, cos) = (f64::from(w), f64::from(h), sin.abs(), cos.abs());
    ((w * cos + h * sin).round().max(1.0) as u32, (w * sin + h * cos).round().max(1.0) as u32)
}

/// 바로 세웠을 때의 크기.
pub(super) fn upright(pic: &Picture) -> (u32, u32) {
    let (w, h) = ((pic.shape_attr.current_width as i32).unsigned_abs(), (pic.shape_attr.current_height as i32).unsigned_abs());
    if angle_of(pic) == 0 || w == 0 || h == 0 {
        (pic.common.width, pic.common.height)
    } else {
        (w, h)
    }
}

/// 바깥 네모가 `to`가 되게 하는 바로 세운 크기. 기울어진 그림은 비율을 지켜 바꾼다.
fn upright_for(pic: &Picture, to: (u32, u32)) -> (u32, u32) {
    let was = upright(pic);
    match angle_of(pic) % 180 {
        0 => to,
        90 => (to.1, to.0),
        _ => {
            let by = |to: u32, from: u32| f64::from(to) / f64::from(from.max(1));
            let now = (pic.common.width, pic.common.height);
            let s = (by(to.0, now.0) + by(to.1, now.1)) / 2.0;
            let grown = |v: u32| (f64::from(v) * s).round().max(1.0) as u32;
            (grown(was.0), grown(was.1))
        }
    }
}

/// 원래 크기의 픽셀: 자르고 돌린 뒤 보이는 네모의 것.
pub(super) fn natural_shown(core: &DocumentCore, pic: &Picture) -> Option<(u32, u32)> {
    let (w, h) = natural_px(core, pic)?;
    let part = Window::of(core, pic).map_or((1.0, 1.0), |w| (w.size().0 / w.full.0, w.size().1 / w.full.1));
    let keep = |v: u32, by: f64| (f64::from(v) * by).round().max(1.0) as u32;
    Some(turned((keep(w, part.0), keep(h, part.1)), angle_of(pic)))
}

/// 그림을 돌리거나 자르거나, 돌아간 그림의 크기를 바꾸는 일 하나: 모형에 먼저 할 것(`ready`)과 이어서 입힐 속성(`props`).
pub(super) struct Reshape {
    size: (u32, u32),
    angle: u32,
    /// 바뀐 뒤 바깥 네모의 자리 값(HU).
    offset: (i64, i64),
    window: Option<Window>,
}

/// 왼쪽 위 모서리를 `by`만큼 옮기고 `grow`만큼 커질 때의 새 자리 값. 오른쪽이나 가운데에 맞춘 그림은 그 변에서 센다.
pub(super) fn moved(pic_align: (HorzAlign, VertAlign), at: (i64, i64), by: (i64, i64), grow: (i64, i64)) -> (i64, i64) {
    let x = match pic_align.0 {
        HorzAlign::Center => at.0 + by.0 + grow.0 / 2,
        HorzAlign::Right | HorzAlign::Outside => at.0 - by.0 - grow.0,
        _ => at.0 + by.0,
    };
    let y = match pic_align.1 {
        VertAlign::Center => at.1 + by.1 + grow.1 / 2,
        VertAlign::Bottom | VertAlign::Outside => at.1 - by.1 - grow.1,
        _ => at.1 + by.1,
    };
    (x, y)
}

/// 종이의 가장자리에서 센 자리는 종이 밖으로 나가지 않는다. 종이의 가운데에서 센 것은 가운데의 왼쪽이나 위가 0보다 작다.
pub(super) fn on_paper(v: i64, paper: bool, centered: bool) -> i64 {
    if paper && !centered { v.max(0) } else { v }
}

impl Reshape {
    /// 갓 놓은 그림을 `shape`대로 자르고 돌려, 자른 뒤 바로 세운 크기가 `size`가 되게 한다. 자른 변은 뒤집기 전의 그림에서 센다. 자를 수 없는 그림이면 None.
    pub(super) fn laid(core: &DocumentCore, pic: &Picture, size: (u32, u32), shape: &PicShape) -> Option<Reshape> {
        let window = match shape.crop.filter(|c| *c != PicCrop::default()) {
            Some(crop) => Some(Window::of(core, pic).filter(|_| can_note_full(pic))?.cut(crop, (false, false))),
            None => None,
        };
        Some(Reshape { size, angle: shape.angle, offset: (0, 0), window })
    }

    /// 돌아간 그림의 바깥 네모를 `offset` 자리의 `to` 크기로 바꾼다.
    pub(super) fn sized(pic: &Picture, to: (u32, u32), offset: (i64, i64)) -> Reshape {
        Reshape { size: upright_for(pic, to), angle: angle_of(pic), offset, window: None }
    }

    /// 자르고 돌린다. 자르면 보이던 배율이 그대로라 남은 만큼 작아진다. 자를 수 없는 그림이거나 남는 것이 너무 작으면 None.
    pub(super) fn shaped(core: &DocumentCore, pic: &Picture, crop: Option<PicCrop>, angle: Option<u32>) -> Option<Reshape> {
        let (was, turn) = (upright(pic), angle_of(pic));
        let angle = angle.unwrap_or(turn);
        let (mut size, mut shift, mut window) = (was, (0.0, 0.0), None);
        if let Some(crop) = crop {
            let now = Window::of(core, pic).filter(|_| can_note_full(pic))?;
            let cut = now.cut(crop, flips(pic));
            let scale = (f64::from(was.0) / now.size().0, f64::from(was.1) / now.size().1);
            size = ((cut.size().0 * scale.0).round() as u32, (cut.size().1 * scale.1).round() as u32);
            if size.0 < PICTURE_MIN_HU || size.1 < PICTURE_MIN_HU {
                return None;
            }
            let side = |v: f64, over: bool| if over { -v } else { v };
            let (dx, dy) = (cut.middle().0 - now.middle().0, cut.middle().1 - now.middle().1);
            let (dx, dy) = (side(dx, flips(pic).0) * scale.0, side(dy, flips(pic).1) * scale.1);
            let (sin, cos) = f64::from(turn).to_radians().sin_cos();
            shift = (dx * cos - dy * sin, dx * sin + dy * cos);
            window = Some(cut);
        }
        let (old, new) = ((pic.common.width, pic.common.height), turned(size, angle));
        let grow = (i64::from(new.0) - i64::from(old.0), i64::from(new.1) - i64::from(old.1));
        let by = (shift.0.round() as i64 - grow.0 / 2, shift.1.round() as i64 - grow.1 / 2);
        let c = &pic.common;
        let at = (i64::from(c.horizontal_offset as i32), i64::from(c.vertical_offset as i32));
        // 글자처럼 놓인 그림의 자리 값은 쓰이지 않으므로 받은 대로 둔다.
        let mut offset = if c.treat_as_char { at } else { moved((c.horz_align, c.vert_align), at, by, grow) };
        if offset.0 != at.0 {
            offset.0 = on_paper(offset.0, c.horz_rel_to == HorzRelTo::Paper, c.horz_align == HorzAlign::Center);
        }
        if offset.1 != at.1 {
            offset.1 = on_paper(offset.1, c.vert_rel_to == VertRelTo::Paper, c.vert_align == VertAlign::Center);
        }
        Some(Reshape { size, angle, offset, window })
    }

    /// 속성을 입히기 전에 모형을 바로 세우고 자른 네모를 적는다.
    pub(super) fn ready(&self, pic: &mut Picture) {
        pic.shape_attr.rotation_angle = 0;
        // rhwp는 크기나 각도가 달라질 때만 그리기 행렬을 새로 적는다. 정사각형을 90도 돌리면 크기가 같으므로 너비를 비켜 둔다.
        (pic.common.width, pic.common.height) = (self.size.0 + 1, self.size.1);
        (pic.shape_attr.current_width, pic.shape_attr.current_height) = self.size;
        if let Some(w) = self.window {
            note_full(pic, w.full);
            let [l, t, r, b] = w.seen.map(|v| v.round() as i32);
            (pic.crop.left, pic.crop.top, pic.crop.right, pic.crop.bottom) = (l, t, r, b);
        }
    }

    /// 바로 세운 그림에 입힐 속성. rhwp는 돌릴 때 가운데를 지키며 자리를 다시 세므로, 그만큼 미리 당겨 놓는다.
    pub(super) fn props(&self, out: &mut Map<String, Value>) {
        let new = turned(self.size, self.angle);
        out.insert("width".into(), json!(self.size.0));
        out.insert("height".into(), json!(self.size.1));
        let back = |want: i64, new: u32, size: u32| (want + i64::from(new / 2) - i64::from(size / 2)).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        out.insert("horzOffset".into(), json!(back(self.offset.0, new.0, self.size.0)));
        out.insert("vertOffset".into(), json!(back(self.offset.1, new.1, self.size.1)));
        if self.angle != 0 {
            out.insert("rotationAngle".into(), json!(self.angle));
        }
    }
}
