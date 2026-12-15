//! 화면부와의 계약. 대표 값을 JSON으로 만들어 `tests/contract/*.json`과 비교한다.
//! `ui/src/lib/protocol.test.ts`가 같은 파일들을 읽어 타입 가드로 통과시킨다.
//! 규약을 바꾸려면 `UPDATE_CONTRACT=1 cargo test -p bitgeul-core --test contract`로 파일을 다시 쓴다.

use std::path::PathBuf;

use bitgeul_core::protocol::{
    CmdError, DocFormat, DocStatus, DocSummary, ErrorCode, OpenStage, PageBox, PageSvg, PagesInfo,
};
use bitgeul_core::AppInfo;
use serde::Serialize;
use serde_json::Value;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/contract")
}

fn summary(name: &str, format: Option<DocFormat>, status: DocStatus, existing: bool) -> DocSummary {
    DocSummary {
        doc_id: "d1".into(),
        name: name.into(),
        format,
        status,
        existing,
    }
}

fn opening() -> DocSummary {
    summary(
        "공문.hwpx",
        None,
        DocStatus::Opening {
            elapsed_ms: 1500,
            stage: OpenStage::Layout,
        },
        false,
    )
}
fn ready() -> DocSummary {
    summary(
        "공문.hwpx",
        Some(DocFormat::Hwpx),
        DocStatus::Ready { page_count: 4 },
        false,
    )
}
fn failed() -> DocSummary {
    summary(
        "비밀.hwpx",
        None,
        DocStatus::Failed {
            error: CmdError::new(ErrorCode::Encrypted),
        },
        false,
    )
}
fn existing() -> DocSummary {
    summary(
        "공문.hwpx",
        Some(DocFormat::Hwpx),
        DocStatus::Ready { page_count: 4 },
        true,
    )
}

fn cases() -> Vec<(&'static str, String)> {
    let j = |v: &dyn ErasedSer| v.json();
    vec![
        ("doc_summary_opening.json", j(&opening())),
        ("doc_summary_ready.json", j(&ready())),
        ("doc_summary_failed.json", j(&failed())),
        ("doc_summary_existing.json", j(&existing())),
        (
            "pages_info.json",
            j(&PagesInfo {
                doc_id: "d1".into(),
                page_count: 2,
                pages: vec![
                    PageBox { index: 0, width: 793.7, height: 1122.5, page_number: 1 },
                    PageBox { index: 1, width: 793.7, height: 1122.5, page_number: 2 },
                ],
            }),
        ),
        (
            "page_svg.json",
            j(&PageSvg {
                doc_id: "d1".into(),
                page: 0,
                rev: 0,
                svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"793.7\" height=\"1122.5\"><text x=\"1\" y=\"2\">빛</text></svg>".into(),
            }),
        ),
        ("cmd_error.json", j(&CmdError::new(ErrorCode::NotReady))),
        ("app_info.json", j(&AppInfo { name: "빛글".into(), version: "0.1.0".into() })),
        ("doc_list.json", j(&vec![ready(), opening(), failed()])),
        // 모든 오류 코드와 사용자 문구(선언 순서). 코드를 더하거나 문구를 바꾸면 이 파일도 바뀌어야 한다.
        (
            "error_codes.json",
            j(&ErrorCode::ALL.iter().map(|c| CmdError::new(*c)).collect::<Vec<_>>()),
        ),
    ]
}

trait ErasedSer {
    fn json(&self) -> String;
}
impl<T: Serialize> ErasedSer for T {
    /// 문자열로 직렬화한다(f32가 가장 짧은 표기로 나간다: 793.7).
    fn json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap() + "\n"
    }
}

#[test]
fn contract_files_match() {
    let update = std::env::var_os("UPDATE_CONTRACT").is_some();
    for (name, fresh) in cases() {
        let path = dir().join(name);
        if update {
            std::fs::create_dir_all(dir()).unwrap();
            std::fs::write(&path, &fresh).unwrap();
            continue;
        }
        let stored = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("{name}을 읽지 못했습니다({e}). UPDATE_CONTRACT=1로 만들 수 있습니다.")
        });
        let a: Value = serde_json::from_str(&stored).unwrap();
        let b: Value = serde_json::from_str(&fresh).unwrap();
        assert_eq!(
            a, b,
            "{name}이 Rust 직렬화와 다릅니다. 규약을 바꾸려면 계획서의 명령 규약 절과 \
             ui/src/lib/protocol.ts를 함께 바꾸세요(그리고 UPDATE_CONTRACT=1로 파일을 다시 쓰세요)."
        );
    }
}

#[test]
fn no_stray_contract_files() {
    // 이 시험이 아는 파일만 있어야 한다(옛 파일이 화면 시험을 속이지 않게).
    let known: Vec<&str> = cases().iter().map(|(n, _)| *n).collect();
    for entry in std::fs::read_dir(dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(known.contains(&name.as_str()), "모르는 계약 파일: {name}");
    }
}
