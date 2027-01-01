//! 미리보기 그림 그리기: rhwp가 만든 첫 쪽의 SVG를 점으로 칠한다. rhwp가 PDF에 쓰는 꾸러미(`resvg`)를 함께 쓴다.
//!
//! 글꼴은 이 컴퓨터에 깔린 것만 쓴다(처음 한 번 훑는다). SVG가 가리키는 바깥 파일은 읽지 않는다.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use image::RgbImage;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{fontdb, FontResolver, ImageHrefResolver, Options, Tree};

/// 저장이 그림 한 장을 기다리는 시간. 개발 빌드는 그리기가 열 배 느리다.
pub(super) const WAIT: Duration = Duration::from_secs(if cfg!(debug_assertions) { 30 } else { 2 });

/// `work`를 따로 돌리고 끝날 때까지, 길어도 `wait`만 기다린다. 못 끝낸 것은 뒤에서 마저 한다. 돌리지 못했으면 거짓이다.
pub(super) fn aside(wait: Duration, work: impl FnOnce() + Send + 'static) -> bool {
    let (done, ended) = mpsc::channel::<()>();
    let run = move || {
        let _done = done;
        work();
    };
    let runs = thread::Builder::new().name("preview".into()).spawn(run).is_ok();
    if runs {
        let _ = ended.recv_timeout(wait);
    }
    runs
}

fn fonts() -> Arc<fontdb::Database> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    let load = || {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    };
    FONTS.get_or_init(load).clone()
}

/// 고른 글꼴의 파일은 한 번만 읽어 이 그림을 다 그릴 때까지 들고 있는다. 두면 글 조각마다 파일을 다시 연다.
fn fonts_in_hand() -> FontResolver<'static> {
    let choose = FontResolver::default_font_selector();
    let held: Mutex<HashMap<fontdb::ID, fontdb::ID>> = Mutex::default();
    let select_font = Box::new(move |font: &resvg::usvg::Font, db: &mut Arc<fontdb::Database>| {
        let id = choose(font, db)?;
        let mut held = held.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ours) = held.get(&id) {
            return Some(*ours);
        }
        let mut take = || {
            let index = db.face(id)?.index;
            let bytes = db.with_face_data(id, |bytes, _| bytes.to_vec())?;
            let faces = Arc::make_mut(db).load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
            faces.into_iter().find(|f| db.face(*f).is_some_and(|f| f.index == index))
        };
        let ours = take().unwrap_or(id);
        held.extend([(id, ours), (ours, ours)]);
        Some(ours)
    });
    FontResolver { select_font, select_fallback: FontResolver::default_fallback_selector() }
}

/// 쪽 SVG를 `width`×`height`의 흰 바탕에 그린 것. 쪽의 가로세로 비율이 그림과 다르면 비율을 지켜 가운데 놓는다. 그릴 수 없으면 `None`.
pub(super) fn draw(svg: &str, width: u32, height: u32) -> Option<RgbImage> {
    let options = Options {
        fontdb: fonts(),
        font_resolver: fonts_in_hand(),
        image_href_resolver: ImageHrefResolver { resolve_data: ImageHrefResolver::default_data_resolver(), resolve_string: Box::new(|_, _| None) },
        ..Options::default()
    };
    let tree = Tree::from_str(svg, &options).ok()?;
    let mut canvas = Pixmap::new(width, height)?;
    canvas.fill(Color::WHITE);
    let (w, h) = (tree.size().width(), tree.size().height());
    let (sx, sy) = (width as f32 / w, height as f32 / h);
    // 용지와 그림의 비율은 반올림만큼 다르다. 그만큼은 늘려서 채운다.
    let near = (sx / sy - 1.0).abs() < 0.02;
    let (sx, sy) = if near { (sx, sy) } else { (sx.min(sy), sx.min(sy)) };
    let at = Transform::from_row(sx, 0.0, 0.0, sy, (width as f32 - w * sx) / 2.0, (height as f32 - h * sy) / 2.0);
    resvg::render(&tree, at, &mut canvas.as_mut());
    // 흰 바탕을 다 칠했으니 비치는 점이 없다.
    RgbImage::from_raw(width, height, canvas.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect())
}
