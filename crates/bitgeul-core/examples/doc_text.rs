//! 문서의 최상위 문단 글을 한 줄씩 찍는다: `cargo run -p bitgeul-core --example doc_text -- <파일>`
//! 구역 순서대로, 문단 하나가 한 줄이다(표 칸·각주 글은 찍지 않는다). 입력기 점검 스크립트가 쓴다.
//! 시험 기능(`testkit`) 없이 빌드된다.

use std::process::ExitCode;

use rhwp::DocumentCore;

/// rhwp는 깊은 재귀를 쓰므로 앱 작업 스레드와 같은 큰 스택에서 연다.
const STACK_BYTES: usize = 64 * 1024 * 1024;

fn run(path: std::path::PathBuf) -> Result<(), String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("파일을 읽지 못했습니다: {e}"))?;
    let core = DocumentCore::from_bytes(&bytes).map_err(|e| format!("문서를 열지 못했습니다: {e}"))?;
    for section in &core.document().sections {
        for para in &section.paragraphs {
            println!("{}", para.text);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("사용법: doc_text <파일>");
        return ExitCode::from(2);
    };
    let worker = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || run(path.into()))
        .expect("작업 스레드");
    match worker.join() {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(msg)) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
        Err(_) => {
            eprintln!("문서를 읽다가 멈췄습니다");
            ExitCode::FAILURE
        }
    }
}
