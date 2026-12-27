//! 머리말·꼬리말을 만들고 정리하기 앞의 마지막 문: 저장해 다시 열어도 지금 화면 그대로인가(docs/dev/M5-글자리-넓히기.md 10절).
//!
//! 고친 화면이 저장본과 달라지는 까닭 가운데 아는 것은 따로 없앴다(`zone_edit::as_saved`, `DocEngine::free_para`). 남는 것은 받은
//! 문서마다 다른 rhwp의 줄 배치 규칙이라 미리 가릴 수 없다. 그래서 고친 문서를 파일 없이 저장해 보고(저장 스레드와 같은
//! `SaveSnapshot::merged`와 `check`의 견주기), 그 검사가 다시 연 화면과 견준다. 다르면 부른 쪽이 되돌리고 거절한다. 만든 것에는
//! 견주는 동안만 글을 넣어 둔다: 빈 머리말은 그려지지 않아 글이 놓일 자리가 달라져도 모른다.

use std::panic::{catch_unwind, AssertUnwindSafe};

use rhwp::DocumentCore;

use super::error::EngineError;
use super::place::page_range;
use super::DocEngine;
use crate::redraw;

/// 견주는 동안만 넣는 글.
pub(super) const SAMPLE: &str = "가나다 123";
/// 구역 첫 쪽부터 견줄 쪽 수. 그 뒤가 달라지는 것은 거의 쪽 수로 드러난다.
const PAGES: usize = 12;
/// 같다고 볼 자리의 차이(px).
const NEAR: f64 = 0.5;

/// 두 쪽 그림(svg)이 같은가. 숫자는 `NEAR`까지 같다고 보고, 잘라내기 이름의 번호(그 쪽의 몇째 마디인가)는 보지 않는다. 글자뿐
/// 아니라 그림·선·도형의 자리도, 돌려 세운 글자도 함께 견준다.
fn near(mut a: &str, mut b: &str) -> bool {
    fn cut(s: &str, end: impl Fn(char) -> bool) -> (&str, &str) {
        s.split_at(s.find(end).unwrap_or(s.len()))
    }
    loop {
        let ((x, p), (y, q)) = (cut(a, |c| c.is_ascii_digit()), cut(b, |c| c.is_ascii_digit()));
        if x != y || p.is_empty() || q.is_empty() {
            return x == y && p == q;
        }
        let number = |c: char| !(c.is_ascii_digit() || c == '.');
        let ((m, p), (n, q)) = (cut(p, number), cut(q, number));
        let same = || m.parse::<f64>().ok().zip(n.parse::<f64>().ok()).is_some_and(|(m, n)| (m - n).abs() <= NEAR);
        if m != n && !x.ends_with("-clip-") && !same() {
            return false;
        }
        (a, b) = (p, q);
    }
}

/// 두 문서의 쪽 수와, 구역 `section` 첫 쪽부터 `PAGES`쪽의 그림이 같은가. 그릴 수 없는 쪽이 있으면 거짓.
fn same_look(live: &mut DocumentCore, saved: &mut DocumentCore, section: u32) -> bool {
    let (pages, count) = (live.page_count(), saved.page_count());
    let first = page_range(live, section, 0).0;
    let draw = |core: &mut DocumentCore, p| {
        redraw::settle(core);
        core.render_page_svg_native(p)
    };
    let same = |p| matches!((draw(live, p), draw(saved, p)), (Ok(a), Ok(b)) if near(&a, &b));
    count == pages && (first..pages).take(PAGES).all(same)
}

impl DocEngine {
    /// 지금 문서를 저장할 수 있고, 저장본을 다시 연 화면이 지금 화면과 같은가. 해 보지 못하면 거짓.
    pub(super) fn saves_the_same_look(&mut self, section: u32) -> bool {
        self.saved_and_opened(|live, saved| same_look(live, saved, section)) == Some(true)
    }

    /// 파일 없이 저장해 보고(저장 스레드와 같은 병합과 검사) 그 검사가 다시 연 저장본을 `see`(지금 문서, 저장본)로 본다. 저장할 수 없으면
    /// `None`.
    pub(super) fn saved_and_opened<T>(&mut self, see: impl FnOnce(&mut DocumentCore, &mut DocumentCore) -> T) -> Option<T> {
        let run = |e: &mut DocEngine| -> Result<Option<T>, EngineError> {
            let snap = e.export_for_save()?;
            let Ok(bytes) = snap.merged() else { return Ok(None) };
            let mut seen = None;
            let sound = snap.check_with(&bytes, |saved| seen = Some(see(&mut e.core, saved))).is_ok();
            Ok(seen.filter(|_| sound))
        };
        catch_unwind(AssertUnwindSafe(|| run(self))).ok()?.ok()?
    }
}

#[cfg(test)]
mod tests {
    use super::near;

    #[test]
    fn pages_are_compared_by_number() {
        let page = |id: u32, x: &str, t: &str| format!(r#"<g clip="url(#cell-clip-{id})"><text x="{x}" y="12">{t}</text></g>"#);
        let a = page(3, "113.386", "가");
        assert!(near(&a, &page(25, "113.7", "가")), "0.5px와 잘라내기 번호");
        assert!(!near(&a, &page(3, "114", "가")), "자리");
        assert!(!near(&a, &page(3, "113.386", "나")), "글");
        assert!(!near(&page(3, "1", "1"), &page(3, "1", "2")), "숫자 글");
        assert!(!near(&a, &a[..a.len() - 1]) && !near(&a, &format!("{a}1")), "길이");
        assert!(near("", "") && !near("", "1"));
    }
}
