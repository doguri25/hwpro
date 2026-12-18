//! 한컴 한글 확인 꾸러미(M3f 새 문서 만들기): 빛글이 새로 만든 문서를 hwp·hwpx로 하나씩 저장해 `볼 것.txt`와 함께 낸다.
//!
//! `cargo run -p bitgeul-core --features testkit --example m3f_hancom -- <out_dir>`
//!
//! 입력 인자는 없고 출력 폴더 하나뿐이다. 남의 문서는 쓰지 않는다. 파일은 제품 길 그대로 만든다:
//! `doc_new`(이름 없는 새 문서) → 편집(`DocManager::edit`) → 이름 없는 자리 자동 저장 → 이름 정하기(`DocManager::save_as`).
//! 자료 폴더는 실행마다 새 임시 폴더다(사용자 자료 폴더를 건드리지 않는다).
//!
//! 자체 검사: 이름을 정한 파일을 다시 열어 문단 글이 넣은 그대로인지, 표 수·줄·칸 수가 뜻한 값인지, 쪽이 하나인지,
//! 이름 정하기 뒤 이름 없는 폴더가 비었는지 본다. 하나라도 어긋나면 그 파일을 꾸러미에 두지 않고 0이 아닌 코드로 끝난다.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::config::{CoreConfig, SaveTiming};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::{table_walk, text_walk};
use bitgeul_core::protocol::{DocFormat, DocSummary, EditCmd, Motion, TextPos};
use rhwp::DocumentCore;
use serde_json::json;

const LONG: Duration = Duration::from_secs(60);

/// 문단 몇 개 넣은 문서의 글(한 줄이 한 문단).
const PARAS: [&str; 4] = [
    "빛글에서 새로 만든 문서입니다.",
    "두 번째 문단입니다. 글자 모양과 문단 모양은 새 문서의 기본 그대로입니다.",
    "Hello, 빛글 123",
    "마지막 문단입니다.",
];
/// 표 문서: 표 앞 문단 글, 표 크기, 표 뒤 문단 글.
const TABLE_BEFORE: &str = "아래에 3줄 3칸 표가 있습니다.";
const TABLE_AFTER: &str = "표 뒤 문단입니다.";
const TABLE_ROWS: u16 = 3;
const TABLE_COLS: u16 = 3;

#[derive(Clone, Copy)]
enum Kind {
    Blank,
    Paras,
    Table,
}

struct Item {
    no: usize,
    kind: Kind,
    format: DocFormat,
}

impl Item {
    fn ext(&self) -> &'static str {
        match self.format {
            DocFormat::Hwp => "hwp",
            _ => "hwpx",
        }
    }
    fn file_name(&self) -> String {
        let what = match self.kind {
            Kind::Blank => "빈 문서",
            Kind::Paras => "문단 넣은 문서",
            Kind::Table => "표 넣은 문서",
        };
        format!("{}. {} ({}).{}", self.no, what, self.ext(), self.ext())
    }
    fn want_paras(&self) -> Vec<String> {
        match self.kind {
            Kind::Blank => vec![String::new()],
            Kind::Paras => PARAS.iter().map(|s| s.to_string()).collect(),
            // 표를 품은 문단(글 없음)과 빈 칸마다 빈 문단 하나. text_walk는 칸 문단도 센다.
            Kind::Table => {
                let mut v = vec![TABLE_BEFORE.to_string()];
                v.extend(std::iter::repeat_n(String::new(), 1 + usize::from(TABLE_ROWS * TABLE_COLS)));
                v.push(TABLE_AFTER.to_string());
                v
            }
        }
    }
}

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

struct Maker {
    core: Core,
    data: PathBuf,
}

impl Maker {
    fn new(data: PathBuf) -> Self {
        let mut cfg = CoreConfig::new(data.clone());
        cfg.save = SaveTiming { quiet_ms: 50, max_interval_ms: 200 };
        Maker { core: Core::with_config(cfg), data }
    }

    fn untitled_count(&self) -> usize {
        std::fs::read_dir(self.data.join("untitled")).map(|rd| rd.flatten().count()).unwrap_or(0)
    }

    fn edit(&self, id: &str, cmd: EditCmd) -> Result<(), String> {
        self.core.docs.wait_settled(id, LONG).map_err(|e| format!("기다리기: {e:?}"))?;
        self.core.docs.edit(id, vec![cmd]).map_err(|e| format!("편집: {e:?}"))?;
        Ok(())
    }

    fn para_end(&self, id: &str, para: u32) -> Result<TextPos, String> {
        self.core.docs.wait_settled(id, LONG).map_err(|e| format!("기다리기: {e:?}"))?;
        Ok(self.core.docs.move_caret(id, pos(para, 0), Motion::LineEnd, None).map_err(|e| format!("커서: {e:?}"))?.pos)
    }

    fn doc_end(&self, id: &str) -> Result<TextPos, String> {
        self.core.docs.wait_settled(id, LONG).map_err(|e| format!("기다리기: {e:?}"))?;
        Ok(self.core.docs.move_caret(id, pos(0, 0), Motion::DocEnd, None).map_err(|e| format!("커서: {e:?}"))?.pos)
    }

    /// 문단 `para` 끝에 글을 넣고, `split`이면 그 뒤에서 문단을 나눈다.
    fn write_para(&self, id: &str, para: u32, text: &str, split: bool) -> Result<(), String> {
        let at = self.para_end(id, para)?;
        self.edit(id, EditCmd::InsertText { at, text: text.to_string() })?;
        if split {
            let at = self.para_end(id, para)?;
            self.edit(id, EditCmd::SplitParagraph { at })?;
        }
        Ok(())
    }

    /// 새 문서 하나를 만들어 고치고 `dest`로 이름을 정한 뒤 다시 열어 검사한다.
    fn make(&self, item: &Item, dest: &Path) -> Result<Checked, String> {
        let s: DocSummary = serde_json::from_value(
            dispatch(&self.core, "doc_new", json!({ "format": item.ext() })).map_err(|e| format!("doc_new: {e:?}"))?,
        )
        .map_err(|e| format!("요약: {e}"))?;
        let id = s.doc_id.clone();
        self.core.docs.wait_settled(&id, LONG).map_err(|e| format!("열기: {e:?}"))?;
        match item.kind {
            Kind::Blank => {}
            Kind::Paras => {
                for (i, t) in PARAS.iter().enumerate() {
                    self.write_para(&id, i as u32, t, i + 1 < PARAS.len())?;
                }
            }
            Kind::Table => {
                // 표 앞 문단 → 나눔 → (빈 둘째 문단에) 표 → 표 뒤 문단 글.
                self.write_para(&id, 0, TABLE_BEFORE, true)?;
                let at = self.para_end(&id, 1)?;
                self.edit(&id, EditCmd::TableCreate { at, rows: TABLE_ROWS, cols: TABLE_COLS })?;
                let end = self.doc_end(&id)?;
                self.edit(&id, EditCmd::InsertText { at: end, text: TABLE_AFTER.to_string() })?;
            }
        }
        // 고친 문서는 이름 없는 자리에 먼저 자동 저장된다(제품의 길). 그 뒤 이름을 정한다.
        if !matches!(item.kind, Kind::Blank) {
            self.core.docs.wait_saved(&id, LONG).map_err(|e| format!("자동 저장: {e:?}"))?;
            if self.untitled_count() != 1 {
                return Err(format!("자동 저장 뒤 이름 없는 파일이 {}개(1이어야 함)", self.untitled_count()));
            }
        }
        let named = self.core.docs.save_as(&id, dest).map_err(|e| format!("이름 정하기: {e:?}"))?;
        let left = self.untitled_count();
        let _ = dispatch(&self.core, "doc_close", json!({ "docId": id }));
        self.core.docs.join_closed_for_test();
        if named.new_doc.is_none_or(|n| n.untitled) {
            return Err("이름 정한 뒤에도 이름 없는 문서로 남음".into());
        }
        if left != 0 {
            return Err(format!("이름 정한 뒤 이름 없는 파일이 {left}개 남음"));
        }
        check(item, dest)
    }
}

fn mm(hu: u32) -> String {
    format!("{:.1}mm", f64::from(hu) * 25.4 / 7200.0)
}

/// 다시 연 파일에서 읽은 값. `볼 것.txt`의 견줄 값은 이것(첫 파일)으로 적는다.
struct Checked {
    /// 만든 사람이 볼 결과 한 줄.
    result: String,
    /// 쪽 값("A4 세로 210.0mm×297.0mm, 여백 위 …").
    page: String,
    /// 첫 문단 첫 글자의 한글 글꼴 이름과 크기("함초롬바탕 10pt").
    font: String,
}

/// 저장한 파일을 다시 열어 자체 검사를 하고 결과 글을 만든다.
fn check(item: &Item, dest: &Path) -> Result<Checked, String> {
    let bytes = std::fs::read(dest).map_err(|e| format!("읽기: {e}"))?;
    let engine = DocEngine::open(&bytes).map_err(|e| format!("다시 열기: {:?} {}", e.code, e.detail))?;
    let paras = text_walk(engine.core_for_test());
    if paras != item.want_paras() {
        return Err(format!("문단 글이 다름: {paras:?}"));
    }
    if engine.page_count() != 1 {
        return Err(format!("쪽 수 {}(1이어야 함)", engine.page_count()));
    }
    let core = DocumentCore::from_bytes(&bytes).map_err(|e| format!("rhwp 다시 열기: {e:?}"))?;
    let tables = table_walk(&core);
    let want_tables: Vec<(u16, u16)> = match item.kind {
        Kind::Table => vec![(TABLE_ROWS, TABLE_COLS)],
        _ => vec![],
    };
    let got_tables: Vec<(u16, u16)> = tables.iter().map(|t| (t.rows, t.cols)).collect();
    if got_tables != want_tables {
        return Err(format!("표가 다름: {got_tables:?}"));
    }
    let doc = core.document();
    let pd = doc.sections.first().ok_or("구역이 없음")?.section_def.page_def.clone();
    let page = format!(
        "{} {}×{}, 여백 위 {}·아래 {}·왼쪽 {}·오른쪽 {}·머리말 {}·꼬리말 {}",
        if pd.landscape { "가로" } else { "세로" },
        mm(pd.width),
        mm(pd.height),
        mm(pd.margin_top),
        mm(pd.margin_bottom),
        mm(pd.margin_left),
        mm(pd.margin_right),
        mm(pd.margin_header),
        mm(pd.margin_footer),
    );
    // 첫 문단 첫 글자 모양의 한글(언어 0) 글꼴과 크기(base_size는 1/100pt).
    let shape = doc.sections[0]
        .paragraphs
        .first()
        .and_then(|p| p.char_shapes.first())
        .and_then(|r| doc.doc_info.char_shapes.get(r.char_shape_id as usize))
        .ok_or("첫 글자 모양을 찾지 못함")?;
    let face = doc
        .doc_info
        .font_faces
        .first()
        .and_then(|v| v.get(usize::from(shape.font_ids[0])))
        .map(|f| f.name.clone())
        .ok_or("한글 글꼴을 찾지 못함")?;
    let font = format!("{face} {}pt", f64::from(shape.base_size) / 100.0);
    let result = format!(
        "자체 검사 통과(문단 {}개, 표 {}개, 1쪽, 이름 없는 폴더 비움). 종이 {page}. 글꼴 {font}. 크기 {}바이트",
        paras.len(),
        tables.len(),
        bytes.len(),
    );
    Ok(Checked { result, page, font })
}

fn guide(rows: &[(String, String, Checked)]) -> String {
    let (page, font) = rows.first().map(|r| (r.2.page.as_str(), r.2.font.as_str())).unwrap_or(("", ""));
    let mut g = String::new();
    let _ = writeln!(g, "빛글 새 문서 만들기 — 한컴 한글에서 볼 것");
    let _ = writeln!(g);
    let _ = writeln!(g, "이 꾸러미에는 빛글에서 \"새 문서\"로 만든 파일 여섯 개가 들어 있습니다.");
    let _ = writeln!(g, "모두 빛글이 처음부터 만든 문서이고, 다른 사람의 문서는 하나도 들어 있지 않습니다.");
    let _ = writeln!(g, "같은 내용을 hwp와 hwpx 두 형식으로 하나씩 만들었습니다(파일 이름 끝의 괄호가 형식입니다).");
    let _ = writeln!(g);
    let _ = writeln!(g, "들어 있는 파일");
    for (file, what, _) in rows {
        let _ = writeln!(g, "  {file}");
        let _ = writeln!(g, "      {what}");
    }
    let _ = writeln!(g);
    let _ = writeln!(g, "한/글에서 해 볼 것 (파일마다)");
    let _ = writeln!(g);
    let _ = writeln!(g, "1. 파일을 두 번 눌러 한/글로 엽니다.");
    let _ = writeln!(g, "   경고 창이나 \"문서가 손상되었습니다\" 같은 말 없이 바로 열리는지 봐 주세요.");
    let _ = writeln!(g, "   글이 위 목록에 적은 그대로 보이는지도 봐 주세요(표 문서는 표 위·아래 문단과 빈 3줄 3칸 표).");
    let _ = writeln!(g);
    let _ = writeln!(g, "2. 한/글에서 따로 새 문서를 하나 엽니다(파일 → 새 문서). 두 창을 견줍니다.");
    let _ = writeln!(g, "   - 종이와 여백: [쪽] → [편집 용지](F7)에서 종이 종류(A4)·방향·여백이 한/글 새 문서와 같은지");
    let _ = writeln!(g, "     빛글 파일의 값: {page}");
    let _ = writeln!(g, "     (한/글의 새 문서와 숫자가 다르면 두 쪽의 숫자를 모두 적어 주세요)");
    let _ = writeln!(g, "   - 글꼴: 첫 글자를 골라 보면 글꼴 이름과 크기가 한/글 새 문서와 같은지(빛글 파일의 값: {font})");
    let _ = writeln!(g, "   - 줄 간격·문단 모양: 한/글 새 문서에 같은 글을 쳤을 때와 줄 높이가 같아 보이는지");
    let _ = writeln!(g, "   - 표 문서: 한/글 새 문서에 [입력] → [표](3줄 3칸)를 넣은 것과 모양(선, 칸 여백, 표 너비)이 비슷한지");
    let _ = writeln!(g);
    let _ = writeln!(g, "3. 열어 둔 파일에 아무 글이나 한 줄 더 치고 저장(Ctrl+S)한 뒤 한/글을 닫았다가 다시 엽니다.");
    let _ = writeln!(g, "   경고 없이 열리고 친 글이 남아 있는지 봐 주세요.");
    let _ = writeln!(g, "   (그렇게 저장한 파일을 돌려주시면 빛글에서 다시 열리는지도 보겠습니다.)");
    let _ = writeln!(g);
    let _ = writeln!(g, "4. 한/글 글쇠 두 개를 눌러 보고 무엇이 되는지 적어 주세요(빛글 글쇠 설명을 맞추려고 묻습니다).");
    let _ = writeln!(g, "   - Ctrl+N (맥은 Cmd+N): 새 문서가 열리나요, 다른 일이 되나요?");
    let _ = writeln!(g, "   - Alt+N (맥은 Option+N): 무엇이 되나요? 아무 일도 없으면 \"없음\"이라고 적어 주세요.");
    let _ = writeln!(g, "   빛글은 지금 두 글쇠 모두 \"새 문서 만들기\"로 씁니다.");
    let _ = writeln!(g);
    let _ = writeln!(g, "답 적는 법");
    let _ = writeln!(g, "  파일 이름 앞 번호와 위 1~4 번호로 적어 주시면 됩니다. 예: \"3번 파일 2번: 아래 여백이 10mm로 보임\".");
    let _ = writeln!(g, "  다른 점이 보이면 화면을 찍어 함께 주시면 좋습니다.");
    let _ = writeln!(g);
    let _ = writeln!(g, "만든 사람이 볼 참고(빛글이 다시 열어 확인한 값)");
    for (file, _, c) in rows {
        let _ = writeln!(g, "  {file}");
        let _ = writeln!(g, "      {}", c.result);
    }
    g
}

fn main() -> ExitCode {
    let Some(out) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("쓰는 법: m3f_hancom <내보낼 폴더>");
        return ExitCode::from(2);
    };
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("폴더를 만들 수 없습니다: {e}");
        return ExitCode::FAILURE;
    }
    let data = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("임시 자료 폴더: {e}");
            return ExitCode::FAILURE;
        }
    };
    let maker = Maker::new(data.path().to_path_buf());
    let mut items = Vec::new();
    let mut no = 1;
    for kind in [Kind::Blank, Kind::Paras, Kind::Table] {
        for format in [DocFormat::Hwp, DocFormat::Hwpx] {
            items.push(Item { no, kind, format });
            no += 1;
        }
    }
    let mut rows = Vec::new();
    let mut failed = false;
    for item in &items {
        let name = item.file_name();
        let dest = out.join(&name);
        let _ = std::fs::remove_file(&dest);
        let what = match item.kind {
            Kind::Blank => "새 문서를 만들고 아무것도 치지 않은 채 저장".to_string(),
            Kind::Paras => format!("새 문서에 문단 {}개를 쳐 넣고 저장: {}", PARAS.len(), PARAS.map(|p| format!("\"{p}\"")).join(" / ")),
            Kind::Table => format!(
                "새 문서에 \"{TABLE_BEFORE}\"를 치고, 그 아래에 빈 {TABLE_ROWS}줄 {TABLE_COLS}칸 표를 넣고, 표 뒤에 \"{TABLE_AFTER}\"를 쳐서 저장"
            ),
        };
        match maker.make(item, &dest) {
            Ok(c) => {
                println!("{name}: {}", c.result);
                rows.push((name, what, c));
            }
            Err(e) => {
                eprintln!("{name}: 실패 — {e}");
                let _ = std::fs::remove_file(&dest);
                failed = true;
            }
        }
    }
    if failed {
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::write(out.join("볼 것.txt"), guide(&rows)) {
        eprintln!("볼 것.txt: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
