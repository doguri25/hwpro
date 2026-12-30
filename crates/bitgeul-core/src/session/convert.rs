//! 다른 형식으로 저장(`doc_convert`와 앱의 저장 대화 상자).
//!
//! 두 걸음이다. 먼저 지금 문서(저장하지 않은 고침 포함)를 저장과 같은 병합·검증으로 파일 바이트로 만들고, 그것을 다른 형식으로 바꿔 달라지는
//! 것을 찾는다(`crate::convert`). 여기까지는 파일을 쓰지 않는다. 사람이 달라지는 것을 보고 저장할 곳을 고르면 바꿔 둔 바로 그 바이트를 새
//! 파일로 쓴다. 그사이 문서를 고쳤으면 알린 것과 다를 수 있으므로 쓰지 않고 `ConvertStale`로 답한다.
//!
//! 이 문서의 저장 자리와 이름, 저장 상태는 바뀌지 않는다. 파일을 쓰는 규칙은 사본 저장과 같다.

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use super::md_pics::Beside;
use super::save::SaveDoc;
use super::source::{self, MdDoc, OdtDoc, SaveBody, SourceKind};
use super::{copy_refused, md_links, odt_blocks, DocManager, Job, NewFile, WORKER_STACK_BYTES};
use crate::convert::{self, About, Converted, Shown};
use crate::engine::anchor;
use crate::engine::bare::{Place, Ties};
use crate::engine::bare_lists;
use crate::engine::{DocEngine, EngineError};
use crate::link::{openable, unescaped};
use crate::markdown::link_address;
use crate::protocol::{ConvertReport, DocFormat, DocStatus, ErrorCode, SavedCopy};

/// 바꿔 두고 저장을 기다리는 것. 마지막에 바꾼 것 하나만 든다.
#[derive(Default)]
pub(super) struct Slot {
    last: u32,
    kept: Option<Kept>,
}

struct Kept {
    ticket: u32,
    doc_id: String,
    /// 바꾼 문서의 저장 자리. 파일을 다시 불러오거나 예전 모습으로 돌아가면 문서 번호는 그대로인데 수정 번호가 처음부터 다시 가므로, 번호만으로는
    /// 다른 내용인 것을 모른다.
    save: Weak<SaveDoc>,
    revision: u64,
    made: Converted,
}

fn ext(to: DocFormat) -> &'static str {
    match to {
        DocFormat::Hwp => "hwp",
        DocFormat::Markdown => "md",
        DocFormat::Odt => "odt",
        _ => "hwpx",
    }
}

/// 문서 작업 스레드가 떠 주는 것. 한글 문서의 병합은 받은 쪽이 한다.
pub(crate) enum Body {
    Save(SaveBody),
    Ready(convert::From),
}

pub(crate) fn body(kind: &SourceKind, engine: &mut DocEngine) -> Result<Body, EngineError> {
    if matches!(engine.format(), DocFormat::Hwp3 | DocFormat::Hml) {
        return Ok(Body::Ready(convert::From::Old(engine.original().clone())));
    }
    engine.ensure_editable()?;
    let (mut ties, dead_links, lost, about) = match kind {
        SourceKind::Hancom => return source::export(kind, engine).map(Body::Save),
        SourceKind::Markdown(md) => {
            let (ties, dead) = md_ties(md, engine);
            (ties, dead, source::picture_notes(md, engine), About::default())
        }
        SourceKind::Odt(odt) => {
            let (ties, dead) = odt_ties(odt, engine);
            (ties, dead, odt.unseen(), odt.about())
        }
    };
    ties.starts = bare_lists::starts(engine.core_ref());
    let heads = bare_lists::heads(engine.core_ref());
    Ok(Body::Ready(convert::From::Shown(Box::new(Shown { bytes: engine.export_shown()?, ties, about, dead_links, lost, heads }))))
}

/// 마크다운의 링크와, 이을 수 없는 링크의 수. 제목으로 가는 링크가 가리키는 곳은 앱에서 누를 때와 같은 규칙으로 찾는다.
fn md_ties(md: &MdDoc, engine: &DocEngine) -> (Ties, u32) {
    let table = md.links();
    let (links, dead) = md.hidden_links(engine);
    let heads = md_links::headings(md, engine);
    let names = md_links::Names::new(&heads);
    let all = table.iter().filter_map(|tail| link_address(tail)).chain(links.iter().map(|l| l.3.clone()));
    let inner = all.filter(|a| a.starts_with('#'));
    let of = |a: String| {
        let h = &heads[names.find(&unescaped(&a[1..]).unwrap_or_else(|| a[1..].to_owned()))?];
        Some((a, (h.para as usize, h.slug.clone())))
    };
    (Ties { headings: inner.filter_map(of).collect(), table: table.to_vec(), links, ..Ties::default() }, dead)
}

/// 마크다운 `text`의 제목마다 앱이 그리로 가는 주소(`#` 빼고).
pub(crate) fn heading_slugs(text: &str) -> Option<Vec<String>> {
    let (engine, kind) = source::open(source::OpenAs::Markdown, text.as_bytes().to_vec(), None).ok()?;
    let SourceKind::Markdown(md) = kind else { return None };
    Some(md_links::headings(&md, &engine).into_iter().map(|h| h.slug).collect())
}

/// odt의 링크와 책갈피, 이을 수 없는 링크의 수. 주소는 앱이 여는 것만 옮긴다.
fn odt_ties(odt: &OdtDoc, engine: &DocEngine) -> (Ties, u32) {
    let mut ties = Ties::default();
    let mut links = Vec::new();
    let mut dead = 0;
    for g in odt_blocks::given(odt, engine) {
        let Ok(found) = g.map.anchors(g.frag) else { continue };
        let place = Place { para: g.para, cell: g.cell };
        if g.same {
            ties.marks.extend(found.marks.into_iter().map(|(at, name)| (place.clone(), at, name)));
            links.extend(found.links.into_iter().map(|l| (place.clone(), l)));
        } else {
            // 글을 고친 문단에서는 자리를 모른다.
            dead += found.links.len() as u32;
            ties.marks.extend(found.marks.into_iter().map(|m| (place.clone(), usize::MAX, m.1)));
        }
    }
    let names: BTreeSet<&str> = ties.marks.iter().filter(|m| m.1 != usize::MAX).map(|m| m.2.as_str()).filter(|n| anchor::name_ok(n)).collect();
    let goal = |to: &str| match to.strip_prefix('#') {
        Some(name) => {
            let plain = unescaped(name);
            let found = names.get(name).copied().or_else(|| names.get(plain.as_deref()?).copied())?;
            Some(format!("#{found}"))
        }
        None => openable(to).map(|url| if to.contains(char::is_whitespace) { url } else { to.to_owned() }),
    };
    for (place, (from, to, address)) in links {
        match goal(&address).filter(|_| from < to) {
            Some(uri) => ties.links.push((place, from, to, uri)),
            None => dead += 1,
        }
    }
    (ties, dead)
}

impl DocManager {
    /// 문서를 `to`(없으면 먼저 권하는 형식)로 바꿔 두고 달라지는 것을 알린다. 이 길이 없는 형식과 고칠 수 없는 문서(옛 형식 빼고)는 `NotEditable`.
    pub fn convert(&self, id: &str, to: Option<DocFormat>) -> Result<ConvertReport, ErrorCode> {
        let h = self.handle(id, None)?;
        let all = convert::targets(h.format);
        let to = to.or(all.first().copied()).filter(|t| all.contains(t)).ok_or(ErrorCode::NotEditable)?;
        let save = Arc::downgrade(&h.save);
        drop(h);
        // 앞에 바꿔 둔 것은 다시 쓰이지 않는다. 큰 문서 두 벌을 함께 들지 않게 먼저 버린다.
        self.converted.lock().unwrap_or_else(|e| e.into_inner()).kept = None;
        let (revision, body) = self.call(id, None, Job::ExportConvert)?;
        let from = match body {
            Body::Ready(from) => from,
            Body::Save(body) => convert::From::Hancom(
                body.bytes(Path::new(""), None)
                    .map_err(|r| {
                        eprintln!("빛글: 문서 {id}: 바꿀 바이트 만들기 실패: {r:?}");
                        copy_refused(r)
                    })?
                    .0,
            ),
        };
        #[cfg(any(test, feature = "testkit"))]
        if self.handle(id, None)?.save.lock().force_verify_failure {
            return Err(ErrorCode::SaveRefused);
        }
        // 열기와 같은 크기의 스택에서 차례를 받아 한다(문서를 두 번 연다).
        let permit = self.gate.acquire();
        let made = std::thread::Builder::new()
            .name("convert".into())
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || catch_unwind(AssertUnwindSafe(|| from.convert(to))))
            .map_err(|_| ErrorCode::EngineGone)?
            .join();
        drop(permit);
        let made = match made {
            Ok(Ok(Ok(made))) => made,
            Ok(Ok(Err(e))) => {
                eprintln!("빛글: 문서 {id}: 다른 형식으로 바꾸기 실패: {e}");
                return Err(if e.code == ErrorCode::NotEditable { e.code } else { ErrorCode::ConvertFailed });
            }
            _ => return Err(ErrorCode::ConvertFailed),
        };
        let name = self.convert_name(id, ext(to))?;
        let mut slot = self.converted.lock().unwrap_or_else(|e| e.into_inner());
        slot.last += 1;
        let report = ConvertReport { ticket: slot.last, to, name, notes: made.notes.clone() };
        slot.kept = Some(Kept { ticket: slot.last, doc_id: id.to_string(), save, revision, made });
        Ok(report)
    }

    /// 바꿔 둔 것(`ticket`)을 `path`에 쓴다. 그 뒤 문서를 고쳤거나 다시 열었거나 다른 것을 바꿨으면 `ConvertStale`. 확장자와 `NameTaken`은
    /// [`DocManager::save_copy`]와 같다.
    pub fn save_converted(&self, id: &str, ticket: u32, path: &Path) -> Result<SavedCopy, ErrorCode> {
        let h = self.handle(id, None)?;
        let DocStatus::Ready { revision, .. } = self.status(id)?.status else { return Err(ErrorCode::NotReady) };
        let slot = || self.converted.lock().unwrap_or_else(|e| e.into_inner());
        let fits = |k: &mut Kept| k.ticket == ticket && k.doc_id == id && k.revision == revision && k.save.as_ptr() == Arc::as_ptr(&h.save);
        // 쓰는 동안 쥐고 있지 않는다: 느린 드라이브에 쓰는 사이 다른 문서를 닫지 못하게 된다.
        let kept = slot().kept.take_if(fits).ok_or(ErrorCode::ConvertStale)?;
        let saved = self
            .copy_place(kept.made.to, path)
            .and_then(|NewFile { target, expect, .. }| {
                let mut beside = Beside::default();
                let bytes = place(&kept.made, &target, &mut beside)?;
                self.write_copy(&h.save, target, expect.as_ref(), &bytes, beside)
            });
        if saved.is_err() && self.handle(id, None).is_ok() {
            // 다른 곳을 골라 다시 저장할 수 있게 둔다. 그사이 새로 바꾼 것이 있으면 그것이 맞다.
            slot().kept.get_or_insert(kept);
        }
        saved
    }

    /// 저장 대화 상자가 권할 이름과 폴더. 이름의 확장자만 바꾼다.
    pub fn convert_hint(&self, id: &str, ticket: u32) -> Result<(String, Option<PathBuf>), ErrorCode> {
        let ext = {
            let slot = self.converted.lock().unwrap_or_else(|e| e.into_inner());
            ext(slot.kept.as_ref().filter(|k| k.ticket == ticket && k.doc_id == id).ok_or(ErrorCode::ConvertStale)?.made.to)
        };
        Ok((self.convert_name(id, ext)?, self.save_as_hint(id)?.1))
    }

    /// 닫은 문서의 것은 버린다.
    pub(super) fn drop_converted(&self, id: &str) {
        let mut slot = self.converted.lock().unwrap_or_else(|e| e.into_inner());
        slot.kept.take_if(|k| k.doc_id == id);
    }

    fn convert_name(&self, id: &str, ext: &str) -> Result<String, ErrorCode> {
        let (name, _) = self.save_as_hint(id)?;
        let stem = match name.rsplit_once('.') {
            Some((stem, was)) if !stem.is_empty() && matches!(was.to_ascii_lowercase().as_str(), "hwp" | "hwpx" | "md" | "markdown" | "odt" | "hml") => stem,
            _ => &name,
        };
        Ok(format!("{stem}.{ext}"))
    }
}

/// 저장할 자리가 정해진 파일 바이트. 마크다운의 그림은 옆 폴더(`<이름>.assets`)에 두고 그 주소를 적는다. 있던 파일은 바이트가 같을 때만 다시 쓴다.
fn place<'a>(made: &'a Converted, target: &Path, beside: &mut Beside) -> Result<std::borrow::Cow<'a, [u8]>, ErrorCode> {
    if made.pictures.is_empty() {
        return Ok(made.bytes.as_slice().into());
    }
    let pictures: Vec<(&str, Arc<[u8]>)> = made.pictures.iter().map(|p| (p.ext.as_str(), p.bytes.clone())).collect();
    let (names, assets) = super::md_pics::beside(target, &pictures);
    beside.put(&assets).map_err(copy_refused)?;
    let text = std::str::from_utf8(&made.bytes).map_err(|_| ErrorCode::ConvertFailed)?;
    Ok(convert::place_pictures(text, &names).into_bytes().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::bare::bare_by;
    use crate::engine::bare_links::{hang_all, one_by_one, Link};
    use crate::preserve::open_core;
    use crate::session::source::OpenAs;
    use rhwp::DocumentCore;
    use std::io::Read;

    fn section(hwpx: &[u8]) -> String {
        let mut xml = String::new();
        zip::ZipArchive::new(std::io::Cursor::new(hwpx)).unwrap().by_name("Contents/section0.xml").unwrap().read_to_string(&mut xml).unwrap();
        xml
    }

    /// 표 높이를 뺀 것. rhwp의 명령은 칸의 줄을 다시 짜고, 그런 표만 내보낼 때 높이를 내용에 맞춘다. 한꺼번에 걸면 링크 없는 표처럼 줄 수의 높이다.
    fn but_table_heights(xml: &str) -> String {
        let mut parts = xml.split("<hp:tbl ");
        let first = parts.next().unwrap().to_owned();
        parts.fold(first, |all, t| {
            let (a, rest) = t.split_once(" height=\"").unwrap();
            all + "<hp:tbl " + a + rest.split_once('"').unwrap().1
        })
    }

    /// 링크를 한꺼번에 건 파일이 rhwp의 명령으로 하나씩 건 파일과 같다: 글자의 자리, 링크의 범위와 번호, 다시 열었을 때의 쪽과 줄.
    #[test]
    fn links_put_at_once_are_the_links_rhwp_puts() {
        let long = "가나다라 마바사 ".repeat(9);
        let many: String = (0..20).map(|i| format!("{long}[자료 {i}](https://example.com/{i}?a=1;b#c){} ", if i % 3 == 0 { "[붙음](#제목-링크)" } else { "" })).collect();
        let text = format!(
            "[처음](https://a.example/)과 {many}\n\n# 제목 [링크](https://b.example/)\n\n{many}\n\n- 항목 [하나](https://c.example/) 😀 [둘😀](https://d.example/)끝\n- **굵은 [셋](https://e.example/)**\n\n\
             1. 번호\t[탭 뒤](https://h.example/)\n\n| 칸 | {many} |\n| --- | --- |\n| [넷](https://f.example/) | 글<br>{many} |\n\n> 인용 {many}\n\n[다섯](https://g.example/)"
        );
        let (mut engine, kind) = source::open(OpenAs::Markdown, text.into_bytes(), None).unwrap();
        let Body::Ready(convert::From::Shown(s)) = body(&kind, &mut engine).unwrap() else { panic!() };
        let hangs: [fn(&mut DocumentCore, Vec<Link>) -> u32; 2] = [hang_all, one_by_one];
        let [once, each] = hangs.map(|hang| {
            let b = bare_by(open_core(&s.bytes).unwrap(), &s.ties, &s.about, hang).unwrap();
            assert_eq!((b.dead_links, b.dead_marks), (0, 0));
            let core = open_core(&b.bytes).unwrap();
            let pages: Vec<String> = (0..core.page_count()).map(|n| core.render_page_svg_native(n).unwrap()).collect();
            (section(&b.bytes), pages)
        });
        assert_eq!(once.0.matches("<hp:fieldBegin ").count(), 5 * 27 + 8);
        assert!(but_table_heights(&once.0) == but_table_heights(&each.0));
        assert!(once.1.len() > 5 && once.1 == each.1);
    }
}
