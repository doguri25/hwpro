//! 한컴 한글 확인 꾸러미(M3a 잠긴 표 풀기): testkit 문서만으로 형식마다 열두 파일 안팎과 `읽어 보기.txt`를 만든다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m3a_hancom -- <out_dir>`
//!
//! 입력 인자는 없고 출력 폴더 하나뿐이다. 제3자 문서는 쓰지 않는다. 파일은 제품 길
//! (`DocEngine::apply` → `export_for_save` → `merge` → `verify_units` → `verify`)로 만든다. 저장이 거절되는 고침은
//! 파일을 쓰지 않고 `읽어 보기.txt`에 거절 이유를 적는다. 파일 이름은 `hwp_`·`hwpx_` 앞붙이:
//!
//! - 갈래 (가) 표 칸 글 고침: `A_orig` 원본, `B_short` 칸1 끝에 "가나", `C_long` 칸1 끝에 80자,
//!   `D_split` 칸1 가운데 나누기, `E_longtable_orig`·`F_longtable_long` 쪽을 넘는 표 원본과 끝 쪽 칸에 80자,
//!   `G_nested` 겹친 표의 안쪽 칸에 "가나"
//! - 갈래 (나) 개체를 품은 최상위 문단 글 고침: `H_tablepara_text` 표를 품은 문단 글, `I_picturepara_text` 그림을 품은 문단 글
//! - 갈래 (다) 확장 컨트롤 덧붙은 값이 있는 문단 글 고침(hwp만): `J_extpayload`, 원본 `J_extpayload_orig`

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{CellStep, EditCmd, NotEditableReason, TextPos};
use bitgeul_core::testkit::{
    ext_payload_fixture, inner_hwp_fixture, inner_hwpx_fixture, inner_object_fixture, long_table_fixture, LONG_TABLE_ROWS,
};

/// 80자.
const LONG: &str = "가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타";

fn step(cell: u32, para: u32) -> CellStep {
    CellStep { control: 0, cell, para }
}

/// 구역 0 문단 `para`의 표 칸 `cell`의 문단 0, 글자 `offset`.
fn cell_pos(para: u32, cell: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![step(cell, 0)] }
}

/// 표 문단 1의 칸 0 문단 1(안쪽 표를 품음)의 안쪽 표 칸 0 문단 0.
fn nested_pos(offset: u32) -> TextPos {
    TextPos { section: 0, para: 1, offset, cell: vec![step(0, 1), step(0, 0)] }
}

fn body_pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn insert(at: TextPos, text: &str) -> EditCmd {
    EditCmd::InsertText { at, text: text.to_string() }
}

/// 만들 파일 하나.
struct Item {
    name: &'static str,
    what: &'static str,
    /// 한컴에서 볼 것(한 줄).
    look: &'static str,
    /// 고치기 전 문서.
    orig: Vec<u8>,
    /// 비면 원본 그대로 쓴다(`A_orig` 같은 대조군).
    cmds: Vec<EditCmd>,
}

/// 결과 파일 하나.
struct Made {
    name: String,
    what: &'static str,
    look: &'static str,
    /// 쓸 바이트(저장이 거절되면 없다).
    bytes: Option<Vec<u8>>,
    /// 고치기 전 쪽 수, 편집 직후 쪽 수, 저장본을 다시 연 쪽 수.
    pages: (u32, u32, Option<u32>),
    /// 병합 길 결과 한 줄.
    result: String,
}

fn open(bytes: &[u8]) -> Result<DocEngine, String> {
    let mut e = DocEngine::open(bytes).map_err(|e| format!("열기: {:?} {}", e.code, e.detail))?;
    if e.editability().reason == Some(NotEditableReason::HwpxNotReady) {
        e.force_editable_for_test();
    }
    Ok(e)
}

fn build(item: &Item, hwpx: bool) -> Result<Made, String> {
    let ext = if hwpx { "hwpx" } else { "hwp" };
    let name = format!("{}_{}.{ext}", if hwpx { "hwpx" } else { "hwp" }, item.name);
    let orig_pages = open(&item.orig)?.page_count();
    let mut made = Made { name, what: item.what, look: item.look, bytes: None, pages: (orig_pages, orig_pages, None), result: String::new() };
    if item.cmds.is_empty() {
        made.bytes = Some(item.orig.clone());
        made.pages.2 = DocEngine::open(&item.orig).ok().map(|d| d.page_count());
        made.result = "원본 그대로".to_string();
        return Ok(made);
    }
    let mut e = open(&item.orig)?;
    for c in &item.cmds {
        e.apply(std::slice::from_ref(c), 0).map_err(|err| format!("{}: 고치기 {:?} {}", made.name, err.code, err.detail))?;
    }
    made.pages.1 = e.page_count();
    let snap = e.export_for_save().map_err(|err| format!("{}: 내보내기 {:?} {}", made.name, err.code, err.detail))?;
    let out = match merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()) {
        Ok((out, _)) => out,
        Err(err) => {
            made.result = format!("저장 거절(병합): {err}");
            return Ok(made);
        }
    };
    if let Err(f) = verify_units(&snap.base, &out, &snap.r1, &snap.journal) {
        made.result = format!("저장 거절(단위 검사): {f:?}");
        return Ok(made);
    }
    match verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes) {
        Ok(r) => {
            made.result = format!("검증 통과(보존본 {}쪽, rhwp 저장본 {}쪽)", r.page_count, r.r1_page_count);
        }
        Err(VerifyFailure::PageCount { preserved, r1 }) => {
            made.result = format!("저장 거절(쪽 수 다름: 보존본 {preserved}쪽, rhwp 저장본 {r1}쪽)");
            return Ok(made);
        }
        Err(f) => {
            made.result = format!("저장 거절(검증): {f:?}");
            return Ok(made);
        }
    }
    made.pages.2 = DocEngine::open(&out).ok().map(|d| d.page_count());
    made.bytes = Some(out);
    Ok(made)
}

fn items(hwpx: bool) -> Vec<Item> {
    let inner = if hwpx { inner_hwpx_fixture() } else { inner_hwp_fixture() };
    let long_cell = u32::from(LONG_TABLE_ROWS) * 2 - 2;
    let mut v = vec![
        Item {
            name: "A_orig",
            what: "원본(표 머리만 rhwp가 다르게 쓰는 시험 문서)",
            look: "열리는가. 2×2 표(칸1~칸4)와 칸1 안에 겹친 표가 있다. 이 문서 자체가 한컴에서 정상으로 열려야 아래 비교가 뜻을 가진다",
            orig: inner.clone(),
            cmds: vec![],
        },
        Item {
            name: "B_short",
            what: "(가) 칸1 끝에 \"가나\"",
            look: "표 테두리·칸 크기가 A와 같은가. 칸1이 \"칸1가나\"로 보이는가",
            orig: inner.clone(),
            cmds: vec![insert(cell_pos(1, 0, 2), "가나")],
        },
        Item {
            name: "C_long",
            what: "(가) 칸1 끝에 80자(여러 줄로 늘어남)",
            look: "표가 늘어난 글을 덮지 않고 아래 글과 겹치지 않는가(표 높이만 늘고 칸 높이는 옛 값). 여러 줄로 늘어난 칸을 제대로 그리는가. 이웃 칸·표 아래 문단 줄 간격이 A와 같은가",
            orig: inner.clone(),
            cmds: vec![insert(cell_pos(1, 0, 2), LONG)],
        },
        Item {
            name: "D_split",
            what: "(가) 칸1 가운데 나누기(\"칸\" / \"1\")",
            look: "나눈 칸의 두 문단 모양이 같은가. 열 때 오류가 없는가",
            orig: inner.clone(),
            cmds: vec![EditCmd::SplitParagraph { at: cell_pos(1, 0, 1) }],
        },
        Item {
            name: "E_longtable_orig",
            what: "쪽을 넘는 표 원본(60행×2열)",
            look: "열리는가. 표가 두 쪽에 걸쳐 나뉘는가",
            orig: long_table_fixture(hwpx),
            cmds: vec![],
        },
        Item {
            name: "F_longtable_long",
            what: "(가) 쪽을 넘는 표의 끝 쪽 칸(행60-1)에 80자",
            look: "여러 줄로 늘어난 칸을 제대로 그리는가. 끝 쪽 표 아래 문단(\"표 뒤 문단\")과 겹치지 않는가. 쪽 수가 E와 같은가",
            orig: long_table_fixture(hwpx),
            cmds: vec![insert(cell_pos(1, long_cell, 0), LONG)],
        },
        Item {
            name: "G_nested",
            what: "(가) 겹친 표의 안쪽 칸(\"안칸\")에 \"가나\"",
            look: "칸1 안에 겹친 표의 안쪽 칸이 \"안칸가나\"로 보이는가. 바깥 표와 안쪽 표의 테두리·크기가 A와 같은가",
            orig: inner.clone(),
            cmds: vec![insert(nested_pos(2), "가나")],
        },
        Item {
            name: "H_tablepara_text",
            what: "(나) 표를 품은 최상위 문단(문단 1, 0부터 셈)의 자기 글 \"앞\"",
            look: "표 문단에 \"앞\"이 보이는가. 표 모양·위치·칸 글이 A와 같은가. 열 때 오류가 없는가",
            orig: inner.clone(),
            cmds: vec![insert(body_pos(1, 0), "앞")],
        },
        Item {
            name: "I_picturepara_text",
            what: "(나) 그림을 품은 최상위 문단(문단 1, 0부터 셈) 글 앞에 \"앞\"(그림 시험 문서)",
            look: "그림 문단 글이 \"앞가나다라\"로 보이는가. 그림이 그대로 있고 위치·크기가 바뀌지 않았는가. 열 때 오류가 없는가",
            orig: inner_object_fixture(hwpx),
            cmds: vec![insert(body_pos(1, 0), "앞")],
        },
    ];
    if !hwpx {
        v.push(Item {
            name: "J_extpayload_orig",
            what: "(다) 확장 컨트롤 덧붙은 값이 있는 원본",
            look: "열리는가. A와 같은 표 문서로 보이는가",
            orig: ext_payload_fixture(),
            cmds: vec![],
        });
        v.push(Item {
            name: "J_extpayload",
            what: "(다) 칸1 안의 덧붙은 값 문단(안쪽 표를 품은 문단)에 \"가\"",
            look: "칸1 안 문단 앞에 \"가\"가 보이는가. 안쪽 표가 그대로이고 J_extpayload_orig와 같은 모양인가(덧붙은 값은 원본 그대로 되살린다). 열 때 오류가 없는가",
            orig: ext_payload_fixture(),
            // 칸 0의 문단 1이 덧붙은 값 문단이다(문단 0은 "칸1" 글).
            cmds: vec![insert(TextPos { section: 0, para: 1, offset: 0, cell: vec![step(0, 1)] }, "가")],
        });
    }
    v
}

fn run(out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("폴더 만들기: {e}"))?;
    let mut all: Vec<Made> = Vec::new();
    for hwpx in [false, true] {
        for item in items(hwpx) {
            all.push(build(&item, hwpx)?);
        }
    }
    let mut rows = String::new();
    let mut looks = String::new();
    for m in &all {
        if let Some(b) = &m.bytes {
            std::fs::write(out_dir.join(&m.name), b).map_err(|e| format!("{} 쓰기: {e}", m.name))?;
        }
        let pages = match m.pages.2 {
            Some(p) => format!("원본 {}쪽, 편집 직후 {}쪽, 저장본 {}쪽", m.pages.0, m.pages.1, p),
            None => format!("원본 {}쪽, 편집 직후 {}쪽", m.pages.0, m.pages.1),
        };
        let line = format!(
            "{:<28} {}\n{:<28} 결과: {} / {}{}",
            m.name,
            m.what,
            "",
            m.result,
            pages,
            if m.bytes.is_none() { " (파일 없음)" } else { "" }
        );
        println!("{line}");
        let _ = writeln!(rows, "  {line}");
        let _ = writeln!(looks, "  {}: {}", m.name, m.look);
    }

    let readme = format!(
        "빛글 잠긴 표 풀기(M3a) — 한컴 한글 확인 꾸러미\n\
         \n\
         모두 빛글 시험 문서(testkit)로 만들었습니다. 파일마다 hwp·hwpx 앞붙이가 있고, 고친 파일은 빛글이 저장하는 길\n\
         (고치기 → 보존 저장 병합 → 단위 검사 → 검증) 그대로 만든 것입니다. 고치지 않은 부분은 원본 바이트 그대로입니다.\n\
         \n\
         시험 문서는 \"표 머리만 rhwp가 다르게 쓰는\" 손잡이를 단 문서입니다(그래서 예전에는 표 칸이 통째로 잠겼습니다).\n\
         - hwp: 모든 칸 목록 머리(LIST_HEADER) 속성의 비트 25를 켭니다(rhwp는 다시 쓸 때 버립니다).\n\
         - hwpx: 모든 칸 목록(subList)의 textWidth를 칸 글 너비로 씁니다(rhwp는 읽지 않고 0으로 다시 씁니다).\n\
         이 손잡이 자체를 한컴이 받아들이는지도 A_orig(와 E_longtable_orig, J_extpayload_orig)에서 봐 주세요.\n\
         쪽 수가 달라지는 남의 표본 문서(조사 6-6 ⑤)는 남의 문서라 이 꾸러미에 넣지 않았습니다.\n\
         \n\
         세 갈래\n\
         (가) 표 칸 글 고침(겹친 표의 안쪽 칸 포함): B·C·D·F·G\n\
         (나) 개체(표·그림)를 품은 최상위 문단의 글 고침: H·I\n\
         (다) 확장 컨트롤 덧붙은 값이 있는 문단의 글 고침(hwp만): J\n\
         \n\
         파일\n{rows}\n\
         한컴 한글에서 볼 것(파일마다)\n{looks}\n\
         공통: 모든 파일이 오류·손상 경고·\"복구\" 물음 없이 열리는가. 열리지 않거나 이상한 파일은 이름과 증상을 적어 주세요.\n\
         \"파일 없음\"으로 적힌 것은 빛글이 저장을 거절하는 고침이라 만들지 않았습니다(받은 파일은 그대로 남습니다).\n\
         표 높이만 늘고 칸 높이는 옛 값인 것(C·F)은 의도한 것입니다: 보존 저장은 표 머리를 원본대로 두고 표 높이만 고칩니다.\n"
    );
    std::fs::write(out_dir.join("읽어 보기.txt"), readme).map_err(|e| format!("읽어 보기 쓰기: {e}"))?;
    println!("{}에 파일과 읽어 보기.txt를 썼습니다.", out_dir.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        eprintln!("사용법: m3a_hancom <out_dir>");
        return ExitCode::from(2);
    }
    match run(Path::new(&args[1])) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("꾸러미를 만들지 못했습니다: {e}");
            ExitCode::FAILURE
        }
    }
}
