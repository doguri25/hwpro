//! 시험 문서 폴더를 만든다: `cargo run -p bitgeul-core --features testkit --example make_fixtures -- <dir>`
//! 파일 이름과 순서는 `testkit::write_fixture_dir`가 정한다.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(dir) = std::env::args_os().nth(1) else {
        eprintln!("사용법: make_fixtures <폴더>");
        return ExitCode::from(2);
    };
    match bitgeul_core::testkit::write_fixture_dir(Path::new(&dir)) {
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
