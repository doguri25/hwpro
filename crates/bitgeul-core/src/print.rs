//! 인쇄(첫 바퀴 B2). CUPS 명령줄 길: `lpstat -p -d`로 프린터 목록, 임시 PDF를 만들어 `lp`로 보낸다. 맥·우분투가 같다.
//!
//! - 바깥 프로그램은 `CmdRunner`(`config().runner`)로만 부른다. 셸을 거치지 않고 인자를 하나씩 넘긴다.
//!   자식 환경은 실행기가 비우고 `PATH`·`LANG=C`와 빈 `SOFTWARE`를 둔다(출력이 영어로 고정된다. 맥의 CUPS는
//!   `SOFTWARE`가 있어야 `LANG`을 본다). 여기서는 `HOME`(사용자 `lpoptions`의
//!   기본 프린터)과 `CUPS_SERVER`만 더 넘긴다.
//! - 프린터 이름은 방금 읽은 목록에 **정확히 있는 것만** 받는다(인자 주입 막기).
//! - 임시 PDF: `cache_dir/print/`(0700) 아래 무작위 이름 `.pdf`(0600). 지금 화면의 문서(저장하지 않은 고침 포함)를
//!   그대로 그린다. 문서 파일은 건드리지 않는다. B1과 같은 단계 쓰기(쓰고 → 다시 읽어 확인 → 바꿔 넣기)를 거친다.
//! - CUPS의 `lp`는 파일 내용을 요청에 실어 보내므로, `lp`가 돌아온 뒤에는 성공·실패와 상관없이 임시 PDF를 지운다.
//!   지난번에 남은 것(앱이 꺼지는 등)은 다음 인쇄를 시작할 때 그 폴더 바로 아래 `.pdf` 파일만 치운다(링크는 따라가지 않는다).
//! - 응답·오류에는 경로가 없다. `lp`의 오류 글은 임시 경로를 가린 뒤 표준 오류에만 적는다.
//! - 시간 제한: `lpstat`·`lpoptions` 5초, `lp` 60초. 넘으면 그 자식만 끈다. `lp`가 넘으면 이미 보냈을 수 있어
//!   실패라고 하지 않고 `PRINT_UNSURE`로 답한다.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::protocol::{DocId, ErrorCode};
use crate::runner::CmdRunner;
use crate::session::DocManager;

/// 자식에게 더 넘길 환경 변수(실행기가 `PATH`·`LANG=C`는 늘 둔다).
const ENV_KEEP: &[&str] = &["HOME", "CUPS_SERVER"];

/// 프린터 서비스에 묻는 것(`lpstat`, `lpoptions` 한 번)의 시간 한도.
const ASK_LIMIT: Duration = Duration::from_secs(5);

/// `lp`로 보내는 시간 한도.
const SEND_LIMIT: Duration = Duration::from_secs(60);

/// 인쇄 작업 제목 글자 수 한도.
const MAX_TITLE_CHARS: usize = 100;

/// 부수 한도.
pub const MAX_COPIES: u32 = 99;

/// 임시 PDF를 두는 폴더 이름(`cache_dir` 아래).
const PRINT_DIR: &str = "print";

/// 프린터 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Printer {
    pub name: String,
    pub is_default: bool,
    /// 양면을 찍을 수 있는가. 모르면 `None`(화면은 그대로 둔다). `false`일 때만 흐리게 한다.
    pub duplex: Option<bool>,
}

/// `print_list`의 응답: `{ "printers": [{ "name": "Office", "isDefault": true, "duplex": null }] }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Printers {
    pub printers: Vec<Printer>,
}

/// `doc_print`의 인자. `range`는 쪽 범위 글(B1과 같다, 비면 모든 쪽). `copies`는 1..=99(없으면 1), `duplex`는 없으면 false.
/// `duplex_none`은 `print_duplex`가 그 프린터에 `Duplex=None`을 쓸 수 있다고 답했을 때만 참.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPrintArgs {
    pub doc_id: DocId,
    pub printer: String,
    #[serde(default)]
    pub range: Option<String>,
    #[serde(default = "one")]
    pub copies: u32,
    #[serde(default)]
    pub duplex: bool,
    #[serde(default)]
    pub duplex_none: bool,
}

fn one() -> u32 {
    1
}

/// `doc_print`의 응답: `{ "job": "Office-12" }`. 작업 이름을 못 읽었으면 빈 글.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrintSent {
    pub job: String,
}

/// `lpstat -p -d`(LANG=C) 출력을 읽는다. `printer <이름> …` 줄마다 하나(꺼진 프린터도 넣는다),
/// `system default destination: <이름>` 줄이 기본 프린터. 같은 이름은 한 번만.
pub fn parse_lpstat(out: &str) -> Vec<Printer> {
    let mut names: Vec<String> = Vec::new();
    let mut default: Option<&str> = None;
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("printer ") {
            if let Some(name) = rest.split_whitespace().next() {
                if !names.iter().any(|n| n == name) {
                    names.push(name.to_owned());
                }
            }
        } else if let Some(rest) = line.strip_prefix("system default destination:") {
            default = rest.split_whitespace().next();
        }
    }
    names.into_iter().map(|name| Printer { is_default: default == Some(name.as_str()), name, duplex: None }).collect()
}

/// 프린터 목록(양면 지원은 묻지 않는다). `lpstat`이 없거나 0이 아닌 종료이거나 한 대도 없으면 `NO_PRINTER`,
/// 한도 안에 답하지 않으면 `PRINTER_SILENT`.
pub fn list(runner: &dyn CmdRunner) -> Result<Vec<Printer>, ErrorCode> {
    let out = runner
        .run_within("lpstat", &["-p", "-d"], ENV_KEEP, ASK_LIMIT)
        .map_err(|_| ErrorCode::NoPrinter)?
        .ok_or(ErrorCode::PrinterSilent)?;
    if !out.ok() {
        return Err(ErrorCode::NoPrinter);
    }
    let printers = parse_lpstat(&out.stdout);
    if printers.is_empty() {
        return Err(ErrorCode::NoPrinter);
    }
    Ok(printers)
}

/// `lpoptions -p <이름> -l`(LANG=C)의 출력에서 양면 지원. 줄이 `이름/설명: 값 값…` 꼴이고 지금 값에는 `*`가 붙는다.
/// PPD의 `Duplex`, 드라이버 없는 프린터의 `sides`를 본다. 한 면 값뿐이면 `false`, 다른 값이 있으면 `true`, 줄이 없으면 `None`.
pub fn parse_duplex(out: &str) -> Option<bool> {
    let values = out.lines().find_map(|line| {
        let (head, values) = line.split_once(':')?;
        let key = head.split('/').next().unwrap_or(head).trim();
        (key == "Duplex" || key == "sides" || key.ends_with("Duplex")).then_some(values)
    })?;
    let mut values = values.split_whitespace().map(|v| v.trim_start_matches('*')).peekable();
    values.peek()?;
    Some(values.any(|v| !["None", "Off", "False", "Simplex", "one-sided"].iter().any(|one| v.eq_ignore_ascii_case(one))))
}

/// PPD의 `Duplex` 줄에 `None` 값이 있는가(`-o Duplex=None`을 쓸 수 있는가).
pub fn has_duplex_none(out: &str) -> bool {
    out.lines().any(|line| {
        line.split_once(':').is_some_and(|(head, values)| {
            head.split('/').next().is_some_and(|k| k.trim() == "Duplex")
                && values.split_whitespace().any(|v| v.trim_start_matches('*') == "None")
        })
    })
}

/// `print_duplex`의 응답: `{ "duplex": true, "duplexNone": true }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterDuplex {
    /// 양면 지원. 모르면 `None`.
    pub duplex: Option<bool>,
    /// 한 면을 `Duplex=None`으로도 말할 수 있다.
    pub duplex_none: bool,
}

/// 고른 프린터 하나의 양면 지원. 방금 읽은 목록에 정확히 있는 이름만 묻는다(아니면 `BAD_ARGS`). `lpoptions`가 답하지
/// 않거나 실패하면 모름.
pub fn duplex_of(runner: &dyn CmdRunner, printer: &str) -> Result<PrinterDuplex, ErrorCode> {
    if !list(runner)?.iter().any(|p| p.name == printer) {
        return Err(ErrorCode::BadArgs);
    }
    Ok(match runner.run_within("lpoptions", &["-p", printer, "-l"], ENV_KEEP, ASK_LIMIT) {
        Ok(Some(out)) if out.ok() => {
            PrinterDuplex { duplex: parse_duplex(&out.stdout), duplex_none: has_duplex_none(&out.stdout) }
        }
        _ => PrinterDuplex::default(),
    })
}

/// 인쇄 작업 제목: 문서 이름(파일 이름만)에서 제어 문자를 지우고 길이를 줄인다. 비면 `빛글`.
pub fn job_title(doc_name: &str) -> String {
    let t: String = doc_name.chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
    let t = t.trim();
    if t.is_empty() {
        "빛글".to_owned()
    } else {
        t.to_owned()
    }
}

/// `lp` 인자: `-d <printer> -n <copies> -o sides=… [-o Duplex=None] -t <title> -- <file>`. 양면을 끄면 한 면을 분명히
/// 말한다(프린터 기본값이 양면일 수 있다).
pub fn lp_args(printer: &str, copies: u32, duplex: bool, duplex_none: bool, title: &str, file: &str) -> Vec<String> {
    let mut v = vec!["-d".to_owned(), printer.to_owned(), "-n".to_owned(), copies.to_string()];
    let sides = if duplex { "sides=two-sided-long-edge" } else { "sides=one-sided" };
    v.extend(["-o".to_owned(), sides.to_owned()]);
    if !duplex && duplex_none {
        v.extend(["-o".to_owned(), "Duplex=None".to_owned()]);
    }
    v.extend(["-t".to_owned(), title.to_owned(), "--".to_owned(), file.to_owned()]);
    v
}

/// `lp`의 답 `request id is <프린터>-<번호> (1 file(s))`에서 작업 이름. 못 읽으면 빈 글.
pub fn parse_job(stdout: &str) -> String {
    stdout
        .lines()
        .find_map(|l| l.trim_start().strip_prefix("request id is "))
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or_default()
        .to_owned()
}

/// 인쇄 하나가 끝날 때까지 다음 인쇄는 기다린다(남은 임시 PDF 치우기가 진행 중인 인쇄의 파일을 지우지 않게).
static PRINT_LOCK: Mutex<()> = Mutex::new(());

/// 문서를 인쇄로 보낸다(`doc_print`).
/// 부수가 맞지 않으면 `BAD_ARGS`, 프린터를 못 읽으면 `NO_PRINTER`, 목록에 없는 프린터면 `BAD_ARGS`,
/// 쪽 범위가 틀리면 `PAGE_RANGE`, PDF를 못 만들거나 `lp`가 실패하면 `PRINT_FAILED`, `lpstat`이 답하지 않으면
/// `PRINTER_SILENT`, `lp`가 답하지 않으면 `PRINT_UNSURE`. 문서 찾기 오류는 그대로.
pub fn print_doc(docs: &DocManager, a: &DocPrintArgs) -> Result<PrintSent, ErrorCode> {
    if !(1..=MAX_COPIES).contains(&a.copies) {
        return Err(ErrorCode::BadArgs);
    }
    let title = job_title(&docs.status(&a.doc_id)?.name);
    let cfg = docs.config();
    let runner = cfg.runner.as_ref();
    let printers = list(runner)?;
    if !printers.iter().any(|p| p.name == a.printer) {
        return Err(ErrorCode::BadArgs);
    }

    let _one_at_a_time = PRINT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = prepare_dir(&cfg.cache_dir.join(PRINT_DIR))?;
    let temp = TempPdf::reserve(&dir)?;
    docs.export_pdf_for_print(&a.doc_id, a.range.as_deref(), &temp.path).map_err(|code| match code {
        ErrorCode::PageRange => ErrorCode::PageRange,
        ErrorCode::PdfFailed | ErrorCode::WriteFailed | ErrorCode::ReadFailed => ErrorCode::PrintFailed,
        other => other,
    })?;

    let file = temp.path.to_string_lossy().into_owned();
    let args = lp_args(&a.printer, a.copies, a.duplex, a.duplex_none, &title, &file);
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let res = runner.run_within("lp", &argv, ENV_KEEP, SEND_LIMIT);
    // lp가 돌아왔거나 껐다: 어느 쪽이든 지운다.
    drop(temp);
    match res {
        Ok(Some(out)) if out.ok() => Ok(PrintSent { job: parse_job(&out.stdout) }),
        Ok(None) => {
            eprintln!("빛글: lp가 {}초 안에 답하지 않아 껐다. 보냈는지 알 수 없다", SEND_LIMIT.as_secs());
            Err(ErrorCode::PrintUnsure)
        }
        Ok(Some(out)) => {
            eprintln!(
                "빛글: 인쇄 실패(lp 종료 {:?}): {}",
                out.code,
                out.stderr.replace(&file, "<임시 PDF>").trim()
            );
            Err(ErrorCode::PrintFailed)
        }
        Err(code) => {
            eprintln!("빛글: 인쇄 실패: lp를 실행하지 못함({code:?})");
            Err(ErrorCode::PrintFailed)
        }
    }
}

/// 임시 PDF 폴더를 만들고(0700) 진짜 폴더인지(링크가 아닌지) 본 뒤, 지난번에 남은 `.pdf`를 치운다.
fn prepare_dir(dir: &Path) -> Result<PathBuf, ErrorCode> {
    crate::fsio::ensure_private_dir(dir).map_err(|_| ErrorCode::PrintFailed)?;
    let meta = std::fs::symlink_metadata(dir).map_err(|_| ErrorCode::PrintFailed)?;
    if !meta.file_type().is_dir() {
        eprintln!("빛글: 인쇄 임시 폴더가 폴더가 아님(링크 등). 인쇄하지 않는다");
        return Err(ErrorCode::PrintFailed);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o777 != 0o700 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|_| ErrorCode::PrintFailed)?;
        }
    }
    sweep(dir);
    Ok(dir.to_path_buf())
}

/// 폴더 바로 아래의 `.pdf` 보통 파일만 지운다(링크·폴더·다른 파일은 그대로).
fn sweep(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let is_file = e.file_type().is_ok_and(|t| t.is_file());
        let is_pdf = Path::new(&e.file_name()).extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf"));
        if is_file && is_pdf {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// 자리를 잡아 둔 임시 PDF. 버리면 지운다(오류·패닉에서도).
struct TempPdf {
    path: PathBuf,
}

impl TempPdf {
    /// 무작위 이름의 빈 파일을 새로 만든다(`create_new`, 0600 — 링크나 있는 파일 위에 만들지 않는다).
    /// 뒤의 단계 쓰기가 이 파일의 권한(0600)을 물려받아 바꿔 넣는다.
    fn reserve(dir: &Path) -> Result<TempPdf, ErrorCode> {
        for _ in 0..16 {
            let path = dir.join(random_name());
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&path) {
                Ok(_) => return Ok(TempPdf { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(ErrorCode::PrintFailed),
            }
        }
        Err(ErrorCode::PrintFailed)
    }
}

impl Drop for TempPdf {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// 짐작하기 어려운 파일 이름(`<16자리 16진수>.pdf`). 새 의존 없이 표준 라이브러리의 무작위 해시 씨앗을 쓴다.
fn random_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    h.write_u32(std::process::id());
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        h.write_u128(d.as_nanos());
    }
    format!("{:016x}.pdf", h.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_strips_controls_and_clips() {
        assert_eq!(job_title("보고서\n\u{7}.hwpx"), "보고서.hwpx");
        assert_eq!(job_title("\t\n"), "빛글");
        assert_eq!(job_title(&"가".repeat(300)).chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn job_parse() {
        assert_eq!(parse_job("request id is Office-12 (1 file(s))\n"), "Office-12");
        assert_eq!(parse_job("something else\n"), "");
    }
}
