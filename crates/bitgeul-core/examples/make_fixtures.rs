//! 시험 문서 폴더를 만든다: `cargo run -p bitgeul-core --features testkit --example make_fixtures -- <dir>`
//! 파일 이름과 순서는 `testkit::write_fixture_dir`가 정하고, 그 뒤에 `testkit::write_e2e_fixtures`의 문서와
//! 편집 재기(`scripts/measure-edit.mjs`)가 쓰는 `long-120.hwp`(`testkit::hwp_fixture(120)`)를 더한다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bitgeul_core::testkit::{hwp_fixture, write_e2e_fixtures, write_fixture_dir};

fn write_all(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = write_fixture_dir(dir)?;
    files.extend(write_e2e_fixtures(dir)?);
    let long = dir.join("long-120.hwp");
    std::fs::write(&long, hwp_fixture(120))?;
    files.push(long);
    Ok(files)
}

fn main() -> ExitCode {
    let Some(dir) = std::env::args_os().nth(1) else {
        eprintln!("사용법: make_fixtures <폴더>");
        return ExitCode::from(2);
    };
    match write_all(Path::new(&dir)) {
        Ok(files) => {
            for f in &files {
                println!("{}", f.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("시험 폴더를 만들지 못했습니다: {e}");
            ExitCode::FAILURE
        }
    }
}
