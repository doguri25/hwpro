//! 한컴 한글 확인 꾸러미(M3g 지난 모습으로 돌아가기): 빛글이 지난 모습으로 돌아가며 쓴 파일을 hwp·hwpx로 낸다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m3g_hancom -- <out_dir>`
//!
//! 입력 인자는 없고 출력 폴더 하나뿐이다. 남의 문서는 쓰지 않는다(testkit이 만든 문서뿐).
//! 형식마다 제품 길 그대로 돌린다: 파일을 `DocManager`로 열어 → 고쳐 저장(`save_now`) 세 번 →
//! ① 둘째 모습(`history_restore`)으로 돌아간 파일 ② 받은 그대로(`revert_original`)로 돌아간 파일을 내보낸다.
//! 자료 폴더와 작업 폴더는 실행마다 새 임시 폴더다(사용자 자료 폴더를 건드리지 않는다).
//!
//! 자체 검사(하나라도 어긋나면 꾸러미에 파일을 두지 않고 0이 아닌 코드로 끝난다):
//! - 기록 목록이 네 개(받은 원본 + 저장 셋)이고 저장본 셋의 바이트가 서로 다르다.
//! - ①은 둘째 저장본과, ②는 받은 원본과 **바이트까지 같다**(내보내는 바이트와 견준다).
//! - 돌아간 뒤 `before`(돌아가기 직전 모습)가 셋째 저장본이다.
//! - 내보낸 파일을 rhwp로 다시 열 수 있다.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::preserve::text_walk;
use bitgeul_core::protocol::{DocStatus, EditCmd, HistorySource, SaveState, TextPos};
use bitgeul_core::session::DocManager;
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture};
use rhwp::DocumentCore;
use sha2::{Digest, Sha256};

const LONG: Duration = Duration::from_secs(60);
/// 저장할 때마다 첫 문단 맨 앞에 넣는 글(저장본 셋이 서로 달라지게).
const EDITS: [&str; 3] = ["첫째 저장. ", "둘째 저장. ", "셋째 저장. "];

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

fn hex8(b: &[u8]) -> String {
    sha(b).iter().take(4).fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    /// 둘째 모습으로 돌아간 파일.
    Second,
    /// 받은 그대로로 돌아간 파일.
    Original,
}

/// 형식 하나가 낸 파일 둘과 자체 검사 결과 글.
struct Made {
    second: Vec<u8>,
    original: Vec<u8>,
    second_result: String,
    original_result: String,
}

fn make(hwpx: bool) -> Result<Made, String> {
    let work = tempfile::tempdir().map_err(|e| format!("임시 폴더: {e}"))?;
    let data = work.path().join("data");
    std::fs::create_dir_all(&data).map_err(|e| format!("자료 폴더: {e}"))?;
    let mut cfg = CoreConfig::new(data);
    // 작업 폴더가 시스템 임시 폴더 아래라서, 임시 폴더 자리 규칙에 걸리지 않게 비운다(제품은 사용자 폴더에서 연다).
    cfg.temp_roots = Vec::new();
    let m = DocManager::with_config(Arc::new(cfg));

    let path = work.path().join(if hwpx { "문서.hwpx" } else { "문서.hwp" });
    let received = if hwpx { hwpx_fixture(2) } else { hwp_fixture(2) };
    std::fs::write(&path, &received).map_err(|e| format!("받은 파일 쓰기: {e}"))?;
    let read_now = |what: &str| std::fs::read(&path).map_err(|e| format!("{what} 읽기: {e}"));

    let id = m.open_path(&path).doc_id;
    let s = m.wait_settled(&id, LONG).map_err(|e| format!("열기: {e:?}"))?;
    if !matches!(s.status, DocStatus::Ready { .. }) {
        return Err(format!("열리지 않음: {:?}", s.status));
    }

    // 고쳐 저장 세 번. 저장본(B1..B3)을 그때마다 읽어 둔다.
    let mut saves: Vec<Vec<u8>> = Vec::new();
    for text in EDITS {
        m.edit(&id, vec![EditCmd::InsertText { at: pos(0, 0), text: text.to_string() }])
            .map_err(|e| format!("편집: {e:?}"))?;
        match m.save_now(&id).map_err(|e| format!("저장: {e:?}"))? {
            SaveState::Saved => {}
            other => return Err(format!("저장이 끝나지 않음: {other:?}")),
        }
        saves.push(read_now("저장본")?);
    }
    let (b1, b2, b3) = match saves.as_slice() {
        [a, b, c] => (a, b, c),
        _ => return Err("저장본이 셋이 아님".into()),
    };
    if b1 == b2 || b2 == b3 || b1 == b3 || *b1 == received {
        return Err("저장본이 서로(또는 받은 원본과) 같음".into());
    }

    // 기록: 받은 원본(0번) + 저장 셋.
    let list = m.history_list(&id).map_err(|e| format!("기록 목록: {e:?}"))?;
    // 목록은 가장 새 모습이 앞이다(받은 원본 0번이 끝).
    let mut versions: Vec<u32> = list.entries.iter().map(|e| e.version).collect();
    versions.sort_unstable();
    if versions != [0, 1, 2, 3] {
        return Err(format!("기록 모습 번호가 0,1,2,3이 아님: {versions:?}"));
    }
    if list.entries.iter().filter(|e| !e.original).any(|e| e.sources != [HistorySource::Typed]) {
        return Err("저장 셋의 출처가 모두 typed가 아님".into());
    }

    // ① 둘째 모습으로 돌아가기.
    let restored = m.history_restore(&id, 2).map_err(|e| format!("둘째 모습으로 돌아가기: {e:?}"))?;
    if restored.before != 3 {
        return Err(format!("돌아가기 직전 모습이 3번이 아님: {}", restored.before));
    }
    m.wait_settled(&id, LONG).map_err(|e| format!("돌아간 뒤 열기: {e:?}"))?;
    let second = read_now("둘째 모습으로 돌아간 파일")?;
    if second != *b2 {
        return Err("① 둘째 모습으로 돌아간 파일이 둘째 저장본과 바이트가 다름".into());
    }

    // ② 받은 그대로로 돌아가기(받은 원본 되돌리기).
    m.revert_original(&id).map_err(|e| format!("받은 원본으로 되돌리기: {e:?}"))?;
    m.wait_settled(&id, LONG).map_err(|e| format!("되돌린 뒤 열기: {e:?}"))?;
    let original = read_now("받은 그대로로 돌아간 파일")?;
    if original != received {
        return Err("② 받은 그대로로 돌아간 파일이 받은 원본과 바이트가 다름".into());
    }

    // 내보낼 파일이 rhwp로 다시 열리고, 첫 문단 글이 `볼 것.txt`에 적은 그대로다.
    for (what, bytes, has) in [("①", &second, true), ("②", &original, false)] {
        let core = DocumentCore::from_bytes(bytes).map_err(|e| format!("{what} 다시 열기: {e:?}"))?;
        let first = text_walk(&core).into_iter().next().unwrap_or_default();
        if first.starts_with("둘째 저장. 첫째 저장. ") != has || first.contains("셋째 저장.") {
            return Err(format!("{what} 첫 문단 글이 예상과 다름: {first:?}"));
        }
    }
    let _ = m.close(&id);
    m.join_closed_for_test();

    let result = |bytes: &[u8], what: &str| {
        format!("자체 검사 통과(기록 4개, {what}과 바이트까지 같음, {}바이트·sha256 앞 4바이트 {})", bytes.len(), hex8(bytes))
    };
    let second_result = result(&second, "둘째 저장본");
    let original_result = result(&original, "받은 원본");
    Ok(Made { second, original, second_result, original_result })
}

struct Row {
    file: String,
    what: &'static str,
    result: String,
}

fn file_name(no: usize, which: Which, hwpx: bool) -> String {
    let ext = if hwpx { "hwpx" } else { "hwp" };
    let what = match which {
        Which::Second => "둘째 모습으로 돌아간 문서",
        Which::Original => "받은 그대로로 돌아간 문서",
    };
    format!("{no}. {what} ({ext}).{ext}")
}

fn guide(rows: &[Row]) -> String {
    let mut g = String::new();
    let _ = writeln!(g, "빛글 지난 모습으로 돌아가기 — 한컴 한글에서 볼 것");
    let _ = writeln!(g);
    let _ = writeln!(g, "이 꾸러미에는 빛글이 \"지난 모습으로 돌아가기\"로 쓴 파일 네 개가 들어 있습니다.");
    let _ = writeln!(g, "빛글의 시험용 문서(2쪽, 한 줄씩 짧은 글)를 hwp·hwpx로 하나씩 열어 글을 고쳐 저장하기를 세 번 한 뒤,");
    let _ = writeln!(g, "  ① 둘째 저장으로 돌아간 파일, ② 처음 받은 그대로로 돌아간 파일을 낸 것입니다.");
    let _ = writeln!(g, "다른 사람의 문서는 하나도 들어 있지 않습니다. ①은 둘째 저장본과, ②는 받은 원본과 바이트까지 같다는 것을");
    let _ = writeln!(g, "빛글이 만들 때 스스로 확인했습니다(아래 \"만든 사람이 볼 참고\"). 한/글에서 열리는지는 아직 확인하지 못했습니다.");
    let _ = writeln!(g);
    let _ = writeln!(g, "들어 있는 파일");
    for r in rows {
        let _ = writeln!(g, "  {}", r.file);
        let _ = writeln!(g, "      {}", r.what);
    }
    let _ = writeln!(g);
    let _ = writeln!(g, "한/글에서 볼 것 (파일마다 한 줄)");
    let _ = writeln!(g);
    let _ = writeln!(g, "  파일을 두 번 눌러 한/글로 엽니다. 경고 창이나 \"문서가 손상되었습니다\" 같은 말 없이 바로 열리는지만 봐 주세요.");
    let _ = writeln!(g, "  ①은 첫 문단 맨 앞에 \"둘째 저장. 첫째 저장. \"이 붙어 있고, ②에는 그런 글이 없어야 합니다(글이 그렇게 보이는지도 봐 주세요).");
    for r in rows {
        let _ = writeln!(g, "  {}: 경고 없이 열리는가?  (예 / 아니오 — 아니오면 어떤 말이 떴는지)", r.file);
    }
    let _ = writeln!(g);
    let _ = writeln!(g, "답 적는 법");
    let _ = writeln!(g, "  파일 이름 앞 번호로 적어 주시면 됩니다. 예: \"3번: 경고 없이 열림\", \"2번: '파일이 손상되었다'는 창이 뜸\".");
    let _ = writeln!(g, "  다른 점이 보이면 화면을 찍어 함께 주시면 좋습니다.");
    let _ = writeln!(g);
    let _ = writeln!(g, "만든 사람이 볼 참고(빛글이 만들며 확인한 값)");
    for r in rows {
        let _ = writeln!(g, "  {}", r.file);
        let _ = writeln!(g, "      {}", r.result);
    }
    g
}

fn write_all(out: &Path, rows: &[Row], files: &[(String, Vec<u8>)]) -> Result<(), String> {
    for (name, bytes) in files {
        std::fs::write(out.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    std::fs::write(out.join("볼 것.txt"), guide(rows)).map_err(|e| format!("볼 것.txt: {e}"))
}

fn main() -> ExitCode {
    let Some(out) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("쓰는 법: m3g_hancom <내보낼 폴더>");
        return ExitCode::from(2);
    };
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("폴더를 만들 수 없습니다: {e}");
        return ExitCode::FAILURE;
    }
    let mut rows = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut failed = false;
    let mut no = 1;
    // 파일 이름 순서: 1·2는 ①(hwp·hwpx), 3·4는 ②(hwp·hwpx).
    let mut made = Vec::new();
    for hwpx in [false, true] {
        let label = if hwpx { "hwpx" } else { "hwp" };
        match make(hwpx) {
            Ok(m) => {
                println!("{label}: ① {} / ② {}", m.second_result, m.original_result);
                made.push((hwpx, m));
            }
            Err(e) => {
                eprintln!("{label}: 실패 — {e}");
                failed = true;
            }
        }
    }
    if failed {
        return ExitCode::FAILURE;
    }
    for which in [Which::Second, Which::Original] {
        for (hwpx, m) in &made {
            let file = file_name(no, which, *hwpx);
            no += 1;
            let (bytes, what, result) = if which == Which::Second {
                (
                    m.second.clone(),
                    "고쳐 저장을 세 번 한 뒤 둘째 저장으로 돌아간 파일(둘째 저장본과 같은 바이트)",
                    m.second_result.clone(),
                )
            } else {
                (
                    m.original.clone(),
                    "고쳐 저장을 세 번 한 뒤 처음 받은 그대로로 돌아간 파일(받은 원본과 같은 바이트)",
                    m.original_result.clone(),
                )
            };
            rows.push(Row { file: file.clone(), what, result });
            files.push((file, bytes));
        }
    }
    // 이전에 낸 같은 이름 파일을 먼저 지운다.
    for (name, _) in &files {
        let _ = std::fs::remove_file(out.join(name));
    }
    if let Err(e) = write_all(&out, &rows, &files) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    println!("꾸러미 {}개 파일과 볼 것.txt를 {}에 썼습니다. 자체 검사 모두 통과.", files.len(), out.display());
    ExitCode::SUCCESS
}
