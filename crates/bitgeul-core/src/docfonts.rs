//! 앱에 실린 문서 글꼴을 PDF에도 쓴다.
//!
//! 화면은 앱에 실린 글꼴 파일(`ui/src/assets/docfonts`, Pretendard)을 `@font-face`로 읽어 그린다. PDF는 rhwp가 이 컴퓨터의
//! 글꼴 폴더만 뒤져 만들므로, 그대로 두면 화면의 나눔명조가 PDF에서는 다른 글꼴로 나온다. 그래서 PDF를 만드는 동안만 앱에
//! 실린 글꼴을 캐시 폴더에 풀어 rhwp에 그 자리를 알려 준다. 다 만들면 폴더째 지운다.
//!
//! - 글꼴 파일은 실행 파일에 한 벌만 들어 있다(화면 묶음). 핵심부는 앱이 준 [`FontFiles`]로 그 벌을 읽는다.
//! - woff2는 rhwp의 PDF 길이 읽지 못해 TTF로 푼다(`wuff`, rhwp가 이미 쓰는 판).
//! - 문서가 쓰는 것만 푼다: 글꼴 표에 적힌 이름과 맞는 것, 그리고 대체 목록에 늘 들어가는 바탕과 Pretendard.
//! - 못 읽거나 못 푼 파일은 건너뛴다. PDF는 전처럼 이 컴퓨터의 글꼴로 나온다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// 앱에 실린 글꼴 파일을 이름으로 읽는 자리. 앱은 화면 묶음에서, 개발 서버와 시험은 저장소 폴더에서 읽는다.
pub trait FontFiles: Send + Sync {
    /// `BUNDLED`의 `file`. 없으면 `None`.
    fn read(&self, file: &str) -> Option<Vec<u8>>;
}

/// 앱에 실린 글꼴 파일 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bundled {
    pub file: &'static str,
    /// 이 파일로 그리는 글꼴 이름(문서에 적히는 이름과 rhwp가 대체 목록에 쓰는 이름).
    pub names: &'static [&'static str],
    /// 문서에 적히지 않아도 대체 목록이 쓰는가.
    pub fallback: bool,
}

/// 앱에 실린 글꼴 전부. 화면의 선언은 `ui/src/lib/theme/docfonts.css`이고, 둘이 같은지는 `docfonts.test.ts`가 본다.
pub const BUNDLED: [Bundled; 13] = [
    Bundled { file: "Batang-hangul-400.woff2", names: &["바탕", "Batang"], fallback: true },
    Bundled { file: "Gulim-hangul-400.woff2", names: &["굴림", "Gulim", "굴림체", "GulimChe"], fallback: false },
    Bundled { file: "Dotum-hangul-400.woff2", names: &["돋움", "Dotum"], fallback: false },
    Bundled { file: "Gungsuh-hangul-400.woff2", names: &["궁서", "Gungsuh"], fallback: false },
    Bundled { file: "NanumGothic-Regular.ttf", names: &["나눔고딕", "NanumGothic"], fallback: false },
    Bundled { file: "NanumGothic-Bold.ttf", names: &["나눔고딕", "NanumGothic"], fallback: false },
    Bundled { file: "NanumMyeongjo-Regular.ttf", names: &["나눔명조", "NanumMyeongjo"], fallback: false },
    Bundled { file: "NanumMyeongjo-Bold.ttf", names: &["나눔명조", "NanumMyeongjo"], fallback: false },
    Bundled { file: "GowunBatang-hangul-400.woff2", names: &["고운바탕", "Gowun Batang"], fallback: false },
    Bundled { file: "GowunBatang-hangul-700.woff2", names: &["고운바탕", "Gowun Batang"], fallback: false },
    Bundled { file: "GowunDodum-hangul-400.woff2", names: &["고운돋움", "Gowun Dodum"], fallback: false },
    Bundled { file: "Pretendard-Regular.woff2", names: &["Pretendard"], fallback: true },
    Bundled { file: "Pretendard-Bold.woff2", names: &["Pretendard"], fallback: true },
];

/// 글꼴 파일이 든 폴더 하나에서 읽는다(개발 서버와 시험). 앞 폴더부터 찾는다.
#[derive(Debug, Clone)]
pub struct FontDirs(pub Vec<PathBuf>);

impl FontDirs {
    /// 저장소의 글꼴 폴더들. `repo`는 저장소의 맨 위.
    pub fn in_repo(repo: &Path) -> FontDirs {
        FontDirs(vec![repo.join("ui/src/assets/docfonts"), repo.join("ui/node_modules/pretendard/dist/web/static/woff2")])
    }
}

impl FontFiles for FontDirs {
    fn read(&self, file: &str) -> Option<Vec<u8>> {
        // 이름은 `BUNDLED`의 것뿐이지만, 폴더 밖을 가리키는 이름은 읽지 않는다.
        if file.contains(['/', '\\']) {
            return None;
        }
        self.0.iter().find_map(|d| std::fs::read(d.join(file)).ok())
    }
}

/// PDF를 만드는 동안 쓰는 글꼴 폴더. 버리면 지워진다.
#[derive(Debug)]
pub struct Unpacked {
    dir: PathBuf,
    count: usize,
}

impl Unpacked {
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// 푼 파일 수.
    pub fn count(&self) -> usize {
        self.count
    }
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 푼 글꼴을 두는 폴더 이름의 앞부분. 뒤에 이 실행의 번호와 차례가 붙는다.
const PREFIX: &str = "pdf-fonts-";

/// 문서의 글꼴 이름들(`used`)이 쓰는 글꼴 파일만 `cache` 아래 새 폴더에 푼다. 하나도 풀지 못했으면 `None`.
pub fn unpack(files: &dyn FontFiles, used: &[&str], cache: &Path) -> Option<Unpacked> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let own = format!("{PREFIX}{}-", std::process::id());
    clear_left(cache, &own);
    let dir = cache.join(format!("{own}{}", SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).ok()?;
    let mut out = Unpacked { dir, count: 0 };
    for font in needed(used) {
        let Some(bytes) = files.read(font.file).and_then(to_sfnt) else {
            eprintln!("빛글: 실린 글꼴을 읽지 못해 PDF에 쓰지 않음: {}", font.file);
            continue;
        };
        if std::fs::write(out.dir.join(Path::new(font.file).with_extension("ttf")), bytes).is_ok() {
            out.count += 1;
        }
    }
    (out.count > 0).then_some(out)
}

/// 앱이 갑자기 꺼져 남은 폴더를 치운다. 이 실행이 지금 쓰는 것(`own`)은 두고, 이름이 다른 것은 건드리지 않는다.
fn clear_left(cache: &Path, own: &str) {
    let Ok(dir) = std::fs::read_dir(cache) else { return };
    for e in dir.flatten() {
        let name = e.file_name();
        let left = name.to_str().is_some_and(|n| n.starts_with(PREFIX) && !n.starts_with(own));
        if left && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// 풀 글꼴: 대체 목록에 늘 드는 것과, 이름이 문서에 있는 것.
fn needed<'a>(used: &'a [&str]) -> impl Iterator<Item = &'static Bundled> + 'a {
    BUNDLED.iter().filter(|b| b.fallback || b.names.iter().any(|n| used.contains(n)))
}

/// 글꼴 파일의 바이트를 TTF로. woff2가 아니면 그대로 둔다. 풀 수 없으면 `None`.
fn to_sfnt(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.starts_with(b"wOF2") {
        return wuff::decompress_woff2(&bytes).ok();
    }
    (bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"OTTO") || bytes.starts_with(b"true")).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn only_the_fonts_the_document_uses_are_unpacked() {
        let files: Vec<&str> = needed(&["함초롬바탕", "나눔고딕"]).map(|b| b.file).collect();
        assert_eq!(
            files,
            ["Batang-hangul-400.woff2", "NanumGothic-Regular.ttf", "NanumGothic-Bold.ttf", "Pretendard-Regular.woff2", "Pretendard-Bold.woff2"]
        );
    }

    #[test]
    fn woff2_becomes_a_plain_font_and_the_folder_goes_away() {
        let dirs = FontDirs(vec![repo().join("ui/src/assets/docfonts")]);
        let cache = tempfile::tempdir().unwrap();
        // 지난번에 갑자기 꺼져 남은 폴더는 치우고, 다른 캐시는 둔다.
        std::fs::create_dir(cache.path().join("pdf-fonts-0-3")).unwrap();
        std::fs::create_dir(cache.path().join("다른 것")).unwrap();
        let out = unpack(&dirs, &["궁서", "나눔명조"], cache.path()).expect("푼 글꼴");
        // 바탕, 궁서, 나눔명조 둘. Pretendard는 이 폴더에 없어 건너뛴다.
        assert_eq!(out.count(), 4);
        let head = std::fs::read(out.path().join("Gungsuh-hangul-400.ttf")).unwrap();
        assert_eq!(&head[..4], [0, 1, 0, 0]);
        // 나눔은 저자가 낸 파일 그대로다.
        let nanum = std::fs::read(out.path().join("NanumMyeongjo-Regular.ttf")).unwrap();
        assert_eq!(nanum, std::fs::read(repo().join("ui/src/assets/docfonts/NanumMyeongjo-Regular.ttf")).unwrap());
        drop(out);
        let left: Vec<_> = std::fs::read_dir(cache.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["다른 것"], "만든 폴더가 남음");
    }

    #[test]
    fn a_broken_or_missing_font_is_skipped() {
        struct Broken;
        impl FontFiles for Broken {
            fn read(&self, file: &str) -> Option<Vec<u8>> {
                (file == "Batang-hangul-400.woff2").then(|| b"wOF2 not really".to_vec())
            }
        }
        let cache = tempfile::tempdir().unwrap();
        assert!(unpack(&Broken, &["바탕"], cache.path()).is_none());
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
        assert_eq!(FontDirs(vec![repo()]).read("../Cargo.toml"), None);
    }
}
