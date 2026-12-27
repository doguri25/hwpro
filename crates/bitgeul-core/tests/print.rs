//! 첫 바퀴 B2: 인쇄 핵심부(`print_list`, `doc_print`). 실제 `lpstat`·`lp`는 부르지 않는다 — 실행기를 바꿔 끼운다.
//! `cargo test -p bitgeul-core --all-features --test print`
//!
//! 시간은 `ManualClock`으로만 돌린다(자동 저장이 저절로 돌지 않는다). 파일은 시험마다 만든 임시 폴더에만 쓴다.
#![cfg(feature = "testkit")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitgeul_core::clock::ManualClock;
use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::CoreConfig;
use bitgeul_core::engine::pdf::check_pdf;
use bitgeul_core::print::{parse_duplex, parse_lpstat};
use bitgeul_core::protocol::{DocFormat, DocStatus, EditCmd, ErrorCode, TextPos};
use bitgeul_core::runner::{CmdRunner, FakeRunner, RunOut};
use bitgeul_core::testkit::hwpx_fixture;
use serde_json::{json, Value};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);

/// `lpstat -p -d`(LANG=C)의 영어 출력. 꺼진 프린터·인쇄 중인 프린터·이어지는 줄(탭)이 섞여 있다.
const LPSTAT: &str = "printer Office_Laser is idle.  enabled since Fri 18 Dec 2026 09:00:00 AM KST\n\
printer Home-Ink disabled since Fri 18 Dec 2026 08:00:00 AM KST -\n\
\tPaused\n\
printer PDF now printing PDF-3.  enabled since Fri 18 Dec 2026 07:00:00 AM KST\n\
system default destination: Office_Laser\n";

fn out(code: i32, stdout: &str, stderr: &str) -> RunOut {
    RunOut { code: Some(code), stdout: stdout.into(), stderr: stderr.into() }
}

/// `lp`가 불린 그때 임시 PDF를 본 것.
#[derive(Debug, Clone)]
struct Seen {
    args: Vec<String>,
    env_keep: Vec<String>,
    file: PathBuf,
    bytes: Vec<u8>,
    #[cfg(unix)]
    file_mode: u32,
    #[cfg(unix)]
    dir_mode: u32,
}

/// 시험용 실행기: `lpstat`에는 정해 둔 답, `lp`에는 그때 파일을 읽어 적어 두고 정해 둔 답.
struct Probe {
    lpstat: RunOut,
    lp: RunOut,
    seen: Mutex<Vec<Seen>>,
}

impl Probe {
    fn new(lp: RunOut) -> Arc<Probe> {
        Arc::new(Probe { lpstat: out(0, LPSTAT, ""), lp, seen: Mutex::new(Vec::new()) })
    }
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

impl CmdRunner for Probe {
    fn run(&self, prog: &str, args: &[&str], env_keep: &[&str]) -> Result<RunOut, ErrorCode> {
        match prog {
            "lpstat" => Ok(self.lpstat.clone()),
            "lp" => {
                let file = PathBuf::from(args.last().unwrap());
                let bytes = std::fs::read(&file).unwrap_or_default();
                #[cfg(unix)]
                let mode = |p: &Path| {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::symlink_metadata(p).map(|m| m.permissions().mode() & 0o777).unwrap_or(0)
                };
                self.seen.lock().unwrap().push(Seen {
                    args: args.iter().map(|s| (*s).to_owned()).collect(),
                    env_keep: env_keep.iter().map(|s| (*s).to_owned()).collect(),
                    #[cfg(unix)]
                    file_mode: mode(&file),
                    #[cfg(unix)]
                    dir_mode: mode(file.parent().unwrap()),
                    file,
                    bytes,
                });
                Ok(self.lp.clone())
            }
            _ => Err(ErrorCode::NotFound),
        }
    }
}

struct Env {
    core: Core,
    dir: TempDir,
    data: TempDir,
}

impl Env {
    fn print_dir(&self) -> PathBuf {
        self.data.path().join("cache").join("print")
    }
}

fn env(runner: Arc<dyn CmdRunner>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut cfg = CoreConfig::new(data.path().to_path_buf());
    cfg.clock = Arc::new(ManualClock::new(1_000_000));
    cfg.temp_roots = Vec::new();
    cfg.runner = runner;
    Env { core: Core::with_config(cfg), dir, data }
}

fn open(t: &Env, name: &str) -> (String, PathBuf) {
    let path = t.dir.path().join(name);
    std::fs::write(&path, hwpx_fixture(4)).unwrap();
    let id = t.core.docs.open_path(&path).doc_id;
    let s = t.core.docs.wait_settled(&id, LONG).unwrap();
    assert!(matches!(s.status, DocStatus::Ready { .. }), "Ready여야 한다: {s:?}");
    (id, path)
}

fn print(t: &Env, args: Value) -> Result<Value, ErrorCode> {
    dispatch(&t.core, "doc_print", args).map_err(|e| e.code)
}

/// 폴더 안 파일 이름(정렬). 폴더가 없으면 빈 목록.
fn names(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> = rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn lpstat_parses_default_and_list() {
    let printers = parse_lpstat(LPSTAT);
    let got: Vec<(&str, bool)> = printers.iter().map(|p| (p.name.as_str(), p.is_default)).collect();
    // 꺼진 프린터도 목록에 든다. 이어지는 줄(탭)은 프린터가 아니다.
    assert_eq!(got, [("Office_Laser", true), ("Home-Ink", false), ("PDF", false)]);
    // 기본 프린터가 없다는 줄.
    let none = parse_lpstat("printer A is idle.  enabled since x\nno system default destination\n");
    assert_eq!(none.len(), 1);
    assert!(!none[0].is_default);

    // 명령으로: lpstat을 `-p -d`로 한 번 부르고 화면 모양 JSON으로 답한다.
    // 양면 지원은 여기서 묻지 않는다(null). 고른 프린터만 `print_duplex`로 묻는다.
    let fake = Arc::new(FakeRunner::new(vec![("lpstat", out(0, LPSTAT, ""))]));
    let t = env(fake.clone());
    let v = dispatch(&t.core, "print_list", json!({})).unwrap();
    assert_eq!(
        v,
        json!({ "printers": [
            { "name": "Office_Laser", "isDefault": true, "duplex": null },
            { "name": "Home-Ink", "isDefault": false, "duplex": null },
            { "name": "PDF", "isDefault": false, "duplex": null },
        ] })
    );
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].prog, "lpstat");
    assert_eq!(calls[0].args, ["-p", "-d"]);
}

#[test]
fn no_lpstat_is_no_printer() {
    // 프로그램 없음(실행기에 답이 없다 → NOT_FOUND).
    let t = env(Arc::new(FakeRunner::new(Vec::new())));
    assert_eq!(dispatch(&t.core, "print_list", json!({})).unwrap_err().code, ErrorCode::NoPrinter);
    // 0이 아닌 종료.
    let t = env(Arc::new(FakeRunner::new(vec![("lpstat", out(1, "", "lpstat: Unable to connect to server"))])));
    assert_eq!(dispatch(&t.core, "print_list", json!({})).unwrap_err().code, ErrorCode::NoPrinter);
    // 0대.
    let t = env(Arc::new(FakeRunner::new(vec![("lpstat", out(0, "no system default destination\n", ""))])));
    assert_eq!(dispatch(&t.core, "print_list", json!({})).unwrap_err().code, ErrorCode::NoPrinter);
    // 인쇄도 같다: 프린터를 못 읽으면 NO_PRINTER이고 lp를 부르지 않는다.
    let fake = Arc::new(FakeRunner::new(Vec::new()));
    let t = env(fake.clone());
    let (id, _) = open(&t, "보고서.hwpx");
    assert_eq!(print(&t, json!({ "docId": id, "printer": "Office_Laser" })), Err(ErrorCode::NoPrinter));
    assert!(fake.calls().iter().all(|c| c.prog == "lpstat"));
    assert!(names(&t.print_dir()).is_empty());
}

#[test]
fn print_builds_lp_args() {
    let probe = Probe::new(out(0, "request id is Office_Laser-12 (1 file(s))\n", ""));
    let t = env(probe.clone());
    let (id, _) = open(&t, "분기\u{7} 보고서.hwpx");
    // 양면·부수·쪽 범위.
    let v = print(&t, json!({ "docId": id, "printer": "Office_Laser", "range": "2-3", "copies": 3, "duplex": true })).unwrap();
    assert_eq!(v, json!({ "job": "Office_Laser-12" }));
    // 한 면·기본 부수.
    let v = print(&t, json!({ "docId": id, "printer": "Home-Ink" })).unwrap();
    assert_eq!(v, json!({ "job": "Office_Laser-12" }));
    let seen = probe.seen();
    assert_eq!(seen.len(), 2);
    let f0 = seen[0].file.to_string_lossy().into_owned();
    assert_eq!(
        seen[0].args,
        [
            "-d", "Office_Laser", "-n", "3", "-o", "sides=two-sided-long-edge", "-t", "분기 보고서.hwpx", "--",
            f0.as_str(),
        ],
        "제목은 제어 문자를 지운 파일 이름(경로 아님)"
    );
    let f1 = seen[1].file.to_string_lossy().into_owned();
    // 양면을 끄면 프린터 기본값이 양면이어도 한 면으로.
    assert_eq!(
        seen[1].args,
        ["-d", "Home-Ink", "-n", "1", "-o", "sides=one-sided", "-t", "분기 보고서.hwpx", "--", f1.as_str()]
    );
    // PPD에 Duplex 줄이 있다고 알려진 프린터에는 Duplex=None도 함께(저장된 작업 옵션이 sides를 무시하게 하지 못하게).
    print(&t, json!({ "docId": id, "printer": "Home-Ink", "duplexNone": true })).unwrap();
    let off = probe.seen().pop().unwrap().args;
    assert_eq!(off[4..8], ["-o", "sides=one-sided", "-o", "Duplex=None"]);
    // 양면을 켰으면 그 값은 듣지 않는다.
    print(&t, json!({ "docId": id, "printer": "Home-Ink", "duplex": true, "duplexNone": true })).unwrap();
    let on = probe.seen().pop().unwrap().args;
    assert_eq!(on[4..7], ["-o", "sides=two-sided-long-edge", "-t"]);
    // 넘긴 파일은 임시 폴더의 PDF이고, 고른 쪽만 들어 있다.
    assert_eq!(seen[0].file.parent().unwrap(), t.print_dir());
    assert!(check_pdf(&seen[0].bytes, 2), "2-3쪽만");
    assert!(check_pdf(&seen[1].bytes, 4), "모든 쪽");
    assert_ne!(seen[0].file, seen[1].file, "이름은 매번 새로");
    assert!(seen[0].env_keep.iter().all(|n| n == "HOME" || n == "CUPS_SERVER"), "{:?}", seen[0].env_keep);
    #[cfg(unix)]
    {
        assert_eq!(seen[0].file_mode, 0o600);
        assert_eq!(seen[0].dir_mode, 0o700);
    }
    // 작업 이름을 못 읽어도 종료 코드가 0이면 성공(job은 빈 글).
    let probe = Probe::new(out(0, "", ""));
    let t = env(probe.clone());
    let (id, _) = open(&t, "a.hwpx");
    assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF" })).unwrap(), json!({ "job": "" }));
    // 부수·쪽 범위가 틀리면 lp를 부르지 않는다.
    for bad in [0, 100] {
        assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF", "copies": bad })), Err(ErrorCode::BadArgs));
    }
    assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF", "range": "9" })), Err(ErrorCode::PageRange));
    assert_eq!(probe.seen().len(), 1);
    assert!(names(&t.print_dir()).is_empty());
}

#[test]
fn unknown_printer_is_bad_args() {
    let probe = Probe::new(out(0, "request id is X-1 (1 file(s))\n", ""));
    let t = env(probe.clone());
    let (id, _) = open(&t, "보고서.hwpx");
    // 목록에 정확히 있는 이름만: 없는 이름, 대소문자 다름, 앞뒤 공백, 인자처럼 보이는 이름.
    for bad in ["Nope", "office_laser", " Office_Laser", "Office_Laser ", "-o", "Office_Laser -o x", ""] {
        assert_eq!(print(&t, json!({ "docId": id, "printer": bad })), Err(ErrorCode::BadArgs), "{bad:?}");
    }
    assert!(probe.seen().is_empty(), "lp를 부르지 않는다");
    // 인자 꼴이 틀려도 BAD_ARGS, 없는 문서는 UNKNOWN_DOC.
    assert_eq!(print(&t, json!({ "docId": id })), Err(ErrorCode::BadArgs));
    assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF", "copies": "2" })), Err(ErrorCode::BadArgs));
    assert_eq!(print(&t, json!({ "docId": "없는문서", "printer": "PDF" })), Err(ErrorCode::UnknownDoc));
}

#[test]
fn temp_pdf_removed_after_send() {
    let probe = Probe::new(out(0, "request id is PDF-7 (1 file(s))\n", ""));
    let t = env(probe.clone());
    let (id, _) = open(&t, "보고서.hwpx");
    // 지난번에 남은 것: 바로 아래 .pdf 보통 파일만 치운다(다른 파일·링크·안쪽 폴더는 그대로).
    let pd = t.print_dir();
    std::fs::create_dir_all(pd.join("inner")).unwrap();
    std::fs::write(pd.join("old.pdf"), b"%PDF-old").unwrap();
    std::fs::write(pd.join("OLD2.PDF"), b"%PDF-old").unwrap();
    std::fs::write(pd.join("keep.txt"), b"x").unwrap();
    std::fs::write(pd.join("inner").join("deep.pdf"), b"x").unwrap();
    let outside = t.dir.path().join("밖.pdf");
    std::fs::write(&outside, b"outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, pd.join("link.pdf")).unwrap();

    assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF" })).unwrap(), json!({ "job": "PDF-7" }));
    let seen = probe.seen();
    assert_eq!(seen.len(), 1);
    // lp가 불린 그때는 온전한 PDF가 있었다.
    assert!(seen[0].bytes.starts_with(b"%PDF-") && check_pdf(&seen[0].bytes, 4));
    // 돌아온 뒤에는 없다.
    assert!(!seen[0].file.exists());
    let mut want = vec!["inner", "keep.txt"];
    #[cfg(unix)]
    want.push("link.pdf");
    want.sort_unstable();
    assert_eq!(names(&pd), want);
    assert_eq!(std::fs::read(&outside).unwrap(), b"outside", "링크를 따라가지 않는다");
    assert_eq!(names(&pd.join("inner")), ["deep.pdf"]);
}

#[test]
fn temp_pdf_removed_when_lp_fails() {
    // 0이 아닌 종료.
    let probe = Probe::new(out(1, "", "lp: The printer or class does not exist.\n"));
    let t = env(probe.clone());
    let (id, _) = open(&t, "보고서.hwpx");
    let e = dispatch(&t.core, "doc_print", json!({ "docId": id, "printer": "PDF" })).unwrap_err();
    assert_eq!(e.code, ErrorCode::PrintFailed);
    let seen = probe.seen();
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].file.exists());
    assert!(names(&t.print_dir()).is_empty());
    // lp 자체가 없음.
    let fake = Arc::new(FakeRunner::new(vec![("lpstat", out(0, LPSTAT, ""))]));
    let t = env(fake.clone());
    let (id, _) = open(&t, "보고서.hwpx");
    assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF" })), Err(ErrorCode::PrintFailed));
    assert_eq!(fake.calls().last().unwrap().prog, "lp");
    assert!(names(&t.print_dir()).is_empty());
}

#[test]
fn print_does_not_touch_document_file() {
    let probe = Probe::new(out(0, "request id is PDF-1 (1 file(s))\n", ""));
    let t = env(probe.clone());
    let (id, path) = open(&t, "그대로.hwpx");
    let at = TextPos { section: 0, para: 0, offset: 0, cell: vec![] };
    t.core.docs.edit(&id, vec![EditCmd::InsertText { at, text: "저장 안 한 글".into() }]).unwrap();
    let before = t.core.docs.status(&id).unwrap();
    assert!(matches!(&before.status, DocStatus::Ready { revision, .. } if *revision > 0), "{before:?}");
    let file_before = std::fs::read(&path).unwrap();
    let names_before = names(t.dir.path());
    print(&t, json!({ "docId": id, "printer": "PDF" })).unwrap();
    // 수정 번호·저장 상태가 그대로, 문서 파일 바이트가 그대로, 문서 폴더에 새 파일이 없다.
    assert_eq!(t.core.docs.status(&id).unwrap(), before);
    assert_eq!(std::fs::read(&path).unwrap(), file_before);
    assert_eq!(names(t.dir.path()), names_before);
    // 지금 모습(저장하지 않은 고침 포함)이 PDF로 갔다.
    let edited = probe.seen()[0].bytes.clone();
    assert!(check_pdf(&edited, 4));

    // 이름 없는 새 문서도 인쇄된다.
    let s = t.core.docs.new_doc(DocFormat::Hwpx).unwrap();
    t.core.docs.wait_settled(&s.doc_id, LONG).unwrap();
    let v = print(&t, json!({ "docId": s.doc_id, "printer": "PDF" })).unwrap();
    assert_eq!(v["job"], "PDF-1");
    let last = probe.seen().last().unwrap().clone();
    assert!(last.bytes.starts_with(b"%PDF-"));
    let title_at = last.args.iter().position(|a| a == "-t").unwrap() + 1;
    assert_eq!(last.args[title_at], s.name, "제목은 화면의 문서 이름");
}

#[test]
fn response_has_no_path() {
    let probe = Probe::new(out(0, "request id is PDF-2 (1 file(s))\n", ""));
    let t = env(probe.clone());
    let (id, path) = open(&t, "경로.hwpx");
    let ok = print(&t, json!({ "docId": id, "printer": "PDF" })).unwrap().to_string();
    let list = dispatch(&t.core, "print_list", json!({})).unwrap().to_string();
    // 실패 응답(lp 오류 글에 임시 경로가 들어 있어도).
    let failing = Probe::new(out(2, "", "lp: Error - unable to access \"/x/y.pdf\" - No such file or directory\n"));
    let t2 = env(failing.clone());
    let (id2, path2) = open(&t2, "경로.hwpx");
    let err = serde_json::to_string(&dispatch(&t2.core, "doc_print", json!({ "docId": id2, "printer": "PDF" })).unwrap_err())
        .unwrap();
    let temp = failing.seen()[0].file.to_string_lossy().into_owned();
    for text in [&ok, &list, &err] {
        assert!(!text.contains('/'), "경로 글자가 없다: {text}");
        for p in [
            t.data.path(),
            t.dir.path(),
            path.as_path(),
            t2.data.path(),
            path2.as_path(),
            Path::new(&temp),
            &probe.seen()[0].file,
        ] {
            assert!(!text.contains(&*p.to_string_lossy()), "{text}에 {p:?}");
        }
        assert!(!text.contains("cache") && !text.contains(".pdf"), "{text}");
    }
}

// ---- 양면 지원과 답하지 않는 프린터 서비스 ----

const HAS_DUPLEX: &str = "PageSize/Media Size: *A4 Letter\n\
Duplex/2-Sided Printing: *None DuplexNoTumble DuplexTumble\n";
const NO_DUPLEX: &str = "PageSize/Media Size: *A4 Letter\nDuplex/2-Sided Printing: *None\n";
const NO_LINE: &str = "PageSize/Media Size: *A4 Letter\nResolution/Output Resolution: *600dpi\n";

#[test]
fn lpoptions_duplex_lines() {
    assert_eq!(parse_duplex(HAS_DUPLEX), Some(true));
    assert_eq!(parse_duplex(NO_DUPLEX), Some(false));
    assert_eq!(parse_duplex(NO_LINE), None);
    assert_eq!(parse_duplex(""), None);
    // 드라이버 없는 프린터(IPP)의 이름.
    assert_eq!(parse_duplex("sides/Sides: *one-sided two-sided-long-edge two-sided-short-edge\n"), Some(true));
    assert_eq!(parse_duplex("sides/Sides: *one-sided\n"), Some(false));
    // 값이 없는 줄은 모름.
    assert_eq!(parse_duplex("Duplex/2-Sided Printing:\n"), None);
    // 양면 장치를 따로 적는 "OptionDuplexer" 따위는 양면 줄이 아니다.
    assert_eq!(parse_duplex("OptionDuplexer/Duplexer: *False True\n"), None);
}

/// 부른 것과 한도를 적고, `silent`에 든 프로그램은 답하지 않는(한도를 넘는) 실행기.
struct Slow {
    silent: &'static str,
    calls: Mutex<Vec<(String, Vec<String>, Duration)>>,
    lp_file: Mutex<Option<PathBuf>>,
}

impl Slow {
    fn new(silent: &'static str) -> Arc<Slow> {
        Arc::new(Slow { silent, calls: Mutex::new(Vec::new()), lp_file: Mutex::new(None) })
    }
    fn calls(&self) -> Vec<(String, Vec<String>, Duration)> {
        self.calls.lock().unwrap().clone()
    }
}

impl CmdRunner for Slow {
    fn run(&self, prog: &str, _: &[&str], _: &[&str]) -> Result<RunOut, ErrorCode> {
        panic!("인쇄는 시간 제한 없이 부르지 않는다: {prog}")
    }
    fn run_within(&self, prog: &str, args: &[&str], _: &[&str], limit: Duration) -> Result<Option<RunOut>, ErrorCode> {
        self.calls.lock().unwrap().push((prog.to_owned(), args.iter().map(|s| (*s).to_owned()).collect(), limit));
        if prog == "lp" {
            *self.lp_file.lock().unwrap() = args.last().map(PathBuf::from);
        }
        if prog == self.silent {
            return Ok(None);
        }
        Ok(Some(match prog {
            "lpstat" => out(0, LPSTAT, ""),
            "lpoptions" => out(0, if args[1] == "Home-Ink" { NO_DUPLEX } else { HAS_DUPLEX }, ""),
            _ => out(0, "request id is PDF-9 (1 file(s))\n", ""),
        }))
    }
}

#[test]
fn print_list_asks_nothing_about_duplex() {
    let slow = Slow::new("");
    let t = env(slow.clone());
    let v = dispatch(&t.core, "print_list", json!({})).unwrap();
    assert!(v["printers"].as_array().unwrap().iter().all(|p| p["duplex"].is_null()), "{v}");
    let calls = slow.calls();
    assert_eq!(calls.len(), 1, "프린터마다 묻지 않는다: {calls:?}");
    assert_eq!(calls[0].2, Duration::from_secs(5), "lpstat은 5초");
}

#[test]
fn print_duplex_asks_one_listed_printer() {
    let slow = Slow::new("");
    let t = env(slow.clone());
    let ask = |name: &str| dispatch(&t.core, "print_duplex", json!({ "printer": name })).map_err(|e| e.code);
    assert_eq!(ask("Office_Laser"), Ok(json!({ "duplex": true, "duplexNone": true })));
    assert_eq!(ask("Home-Ink"), Ok(json!({ "duplex": false, "duplexNone": true })));
    let asked: Vec<Vec<String>> = slow.calls().into_iter().filter(|c| c.0 == "lpoptions").map(|c| c.1).collect();
    assert_eq!(asked, ["Office_Laser", "Home-Ink"].map(|n| vec!["-p".to_owned(), n.to_owned(), "-l".to_owned()]));
    for bad in ["Nope", "-o", ""] {
        assert_eq!(ask(bad), Err(ErrorCode::BadArgs), "{bad:?}");
    }
    assert_eq!(slow.calls().iter().filter(|c| c.0 == "lpoptions").count(), 2, "목록에 없는 이름은 묻지 않는다");

    let slow = Slow::new("lpoptions");
    let t = env(slow.clone());
    let v = dispatch(&t.core, "print_duplex", json!({ "printer": "PDF" })).unwrap();
    assert_eq!(v, json!({ "duplex": null, "duplexNone": false }));
}

#[test]
fn silent_lpstat_is_printer_silent() {
    let slow = Slow::new("lpstat");
    let t = env(slow.clone());
    let e = dispatch(&t.core, "print_list", json!({})).unwrap_err();
    assert_eq!(e.code, ErrorCode::PrinterSilent);
    assert_eq!(e.message, "프린터 목록을 읽지 못했습니다. 잠시 뒤 다시 열어 주세요.");
    let (id, _) = open(&t, "보고서.hwpx");
    assert_eq!(print(&t, json!({ "docId": id, "printer": "PDF" })), Err(ErrorCode::PrinterSilent));
    assert!(slow.calls().iter().all(|c| c.0 == "lpstat"), "lp는 부르지 않는다");
}

#[test]
fn silent_lp_is_unsure_and_temp_pdf_is_removed() {
    let slow = Slow::new("lp");
    let t = env(slow.clone());
    let (id, _) = open(&t, "보고서.hwpx");
    let e = dispatch(&t.core, "doc_print", json!({ "docId": id, "printer": "PDF" })).unwrap_err();
    assert_eq!(e.code, ErrorCode::PrintUnsure);
    assert_eq!(e.message, "프린터가 답하지 않아 보냈는지 알 수 없습니다. 인쇄 대기열을 확인해 주세요.");
    let calls = slow.calls();
    assert_eq!(calls.last().unwrap().2, Duration::from_secs(60), "lp는 60초");
    assert!(calls.iter().all(|c| c.0 != "lpoptions"), "인쇄할 때는 양면을 묻지 않는다");
    assert!(!slow.lp_file.lock().unwrap().clone().unwrap().exists());
    assert!(names(&t.print_dir()).is_empty());
}
