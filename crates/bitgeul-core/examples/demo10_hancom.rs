//! 한컴 한글 확인 꾸러미(데모 10): 글꼴, 한자와 기호, 새로 만든 글상자, 표 옆의 각주, 둘러싸기 그림 옆의 표가 든 문서 하나를 hwp와 hwpx로 낸다.
//!
//! `cargo run -p bitgeul-core --features testkit --example demo10_hancom -- <out_dir>`
//!
//! 문서 안의 글이 무엇이 어떻게 보여야 하는지 말한다. 남의 문서는 쓰지 않는다. 제품과 같은 길(명령, 병합, 검증)로 만들고, 다시 열어 화면과
//! 같은지 본 뒤에만 쓴다. 어긋나면 0이 아닌 코드로 끝난다.

use std::path::PathBuf;
use std::process::ExitCode;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CellStep, CharProps, DocFormat, EditCmd, Placement, TextPos};
use bitgeul_core::testkit::png_bytes;
use rhwp::model::control::Control;

const FONTS: [&str; 9] = ["바탕", "돋움", "굴림", "궁서", "나눔고딕", "나눔명조", "고운바탕", "고운돋움", "Pretendard"];

struct Maker {
    e: DocEngine,
    at: u64,
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

impl Maker {
    fn open(bytes: &[u8]) -> Result<Maker, String> {
        Ok(Maker { e: DocEngine::open(bytes).map_err(|e| format!("열기: {e:?}"))?, at: 0 })
    }

    fn run(&mut self, cmd: EditCmd) -> Result<bitgeul_core::protocol::EditResult, String> {
        self.at += 10_000;
        let what = format!("{cmd:?}").chars().take(60).collect::<String>();
        self.e.apply(&[cmd], self.at).map_err(|e| format!("{what}: {e:?}"))
    }

    fn last(&self) -> u32 {
        self.e.core_for_test().document().sections[0].paragraphs.len() as u32 - 1
    }

    /// 문서 끝에 한 문단을 쓰고 그 번호를 준다.
    fn line(&mut self, text: &str) -> Result<u32, String> {
        let k = self.last();
        let p = &self.e.core_for_test().document().sections[0].paragraphs[k as usize];
        let (len, bare) = (p.text.chars().count() as u32, p.text.is_empty() && self.at == 0);
        if !bare {
            self.run(EditCmd::SplitParagraph { at: body(k, len) })?;
        }
        let k = self.last();
        if !text.is_empty() {
            self.run(EditCmd::InsertText { at: body(k, 0), text: text.into() })?;
            // 새 문단은 앞 문단의 모양을 이어받는다
            self.style(k, CharProps { bold: Some(false), size: Some(1000), font: Some("바탕".into()), ..CharProps::default() })?;
        }
        Ok(k)
    }

    fn style(&mut self, para: u32, props: CharProps) -> Result<(), String> {
        let n = self.e.core_for_test().document().sections[0].paragraphs[para as usize].text.chars().count() as u32;
        self.run(EditCmd::FormatChars { start: body(para, 0), end: body(para, n), props }).map(drop)
    }

    fn head(&mut self, text: &str) -> Result<u32, String> {
        self.line("")?;
        let k = self.line(text)?;
        self.style(k, CharProps { bold: Some(true), size: Some(1200), ..CharProps::default() })?;
        Ok(k)
    }

    fn boxed(&mut self, para: u32, text: &str, width: u32, placement: Placement) -> Result<bitgeul_core::protocol::PicRef, String> {
        let done = self.run(EditCmd::InsertBox { at: body(para, 0), width, height: 4_000, placement })?;
        let r = done.picture.ok_or("글상자 자리 없음")?;
        let inside = TextPos { section: 0, para: r.para, offset: 0, cell: vec![CellStep { control: r.control, cell: 0, para: 0 }] };
        self.run(EditCmd::InsertText { at: inside, text: text.into() })?;
        Ok(r)
    }

    fn save(&mut self) -> Result<Vec<u8>, String> {
        let snap = self.e.export_for_save().map_err(|e| format!("내보내기: {e:?}"))?;
        let out = snap.merged().map_err(|e| format!("병합: {e}"))?;
        snap.check(&out).map_err(|e| format!("검증: {e}"))?;
        Ok(out)
    }
}

fn make(format: DocFormat) -> Result<Vec<u8>, String> {
    let blank = blank_bytes(format).map_err(|e| format!("새 문서: {e:?}"))?;
    let mut m = Maker::open(&blank)?;
    let k = m.line("빛글 데모 10 확인용 문서")?;
    m.style(k, CharProps { bold: Some(true), size: Some(1600), ..CharProps::default() })?;
    m.line("빛글에서 만들어 저장한 파일입니다. 한글에서 열었을 때 아래에 적힌 대로 보이는지 봐 주세요.")?;

    m.head("1. 글꼴")?;
    m.line("줄마다 앞에 적힌 글꼴로 보여야 합니다. 컴퓨터에 없는 글꼴은 한글이 다른 것으로 바꿔 보입니다.")?;
    for f in FONTS {
        let k = m.line(&format!("{f}: 다람쥐 헌 쳇바퀴에 타고파 1234"))?;
        m.style(k, CharProps { font: Some(f.into()), ..CharProps::default() })?;
    }

    m.head("2. 한자와 기호")?;
    m.line("學校에서 安全 敎育을 합니다. 가격(價格), 역사(歷史)")?;
    m.line("ㆍ ※ ○ ● 〔〕 ㈜ Ⅳ ⅳ ⑴ ㉮ ㈎ ½ ² √ ℓ ㎎ ㏊ ☑ ☐ ✔ ♡")?;

    m.head("3. 글상자")?;
    let k = m.line(" 글자처럼 놓은 글상자가 이 글 앞에 있습니다.")?;
    m.boxed(k, "글자처럼 놓은 상자", 17_008, Placement::Inline)?;
    let text = "둘러싸기로 놓은 글상자가 있고 이 글이 상자를 비켜 갑니다. ".repeat(4);
    let k = m.line(text.trim_end())?;
    m.boxed(k, "둘러싸기로 놓은 상자", 17_008, Placement::Wrap)?;
    let k = m.line("아래 글 위에 뜬 글상자가 오른쪽에 있습니다.")?;
    let r = m.boxed(k, "글 앞에 놓고 옮긴 상자", 17_008, Placement::Front)?;
    m.run(EditCmd::SetPicture { target: r, width: Some(20_000), height: Some(3_500), natural: false, dx: 22_000, dy: 0, placement: None })?;
    m.line("")?;

    // 표의 줄과 그 아래 줄이 한 쪽에 있게 새 쪽에서 시작한다
    let k = m.head("4. 표와 각주")?;
    m.run(EditCmd::PageBreak { at: body(k, 0), on: true })?;
    let k = m.line("표와 글이 한 줄에 있고 각주가 달렸습니다. ")?;
    let n = m.e.core_for_test().document().sections[0].paragraphs[k as usize].text.chars().count() as u32;
    m.line("이 줄은 위 표의 아래에 있어야 합니다. 표와 겹치면 안 됩니다.")?;
    m.run(EditCmd::TableCreate { at: body(k, n), rows: 3, cols: 2 })?;
    // 앱에는 표를 글자처럼 바꾸는 명령이 없다. 그런 표가 든 문서를 받은 것으로 친다.
    let core = m.e.core_mut_for_test();
    let paras = &core.document().sections[0].paragraphs;
    let table = |c: &Control| matches!(c, Control::Table(_));
    let (p, c) = paras.iter().enumerate().find_map(|(p, q)| Some((p, q.controls.iter().position(table)?))).ok_or("표 없음")?;
    core.set_table_properties_native(0, p, c, r#"{"treatAsChar":true}"#).map_err(|e| format!("글자처럼: {e:?}"))?;
    let Control::Table(t) = &mut core.document_mut().sections[0].paragraphs[p].controls[c] else { unreachable!() };
    t.common.width = 14_000;
    t.raw_ctrl_data[12..16].copy_from_slice(&14_000u32.to_le_bytes());
    t.cells.iter_mut().for_each(|c| c.width = 7_000);
    let bytes = if format == DocFormat::Hwp { core.export_hwp_native() } else { core.export_hwpx_native() }.map_err(|e| format!("받은 문서: {e:?}"))?;
    let at = m.at;
    let mut m = Maker { at, ..Maker::open(&bytes)? };
    let p = p as u32;
    if p != k {
        m.run(EditCmd::JoinWithPrevious { at: body(p, 0) })?;
    }
    let note = m.run(EditCmd::MakeNote { at: body(k, 2), after: None })?.caret.pos;
    m.run(EditCmd::InsertText { at: note, text: "각주의 글입니다.".into() })?;

    m.head("5. 그림 옆의 표")?;
    let text = "둘러싸기로 놓은 그림 옆의 글입니다. 그림을 비켜 가야 합니다. ".repeat(4);
    let k = m.line(text.trim_end())?;
    let name = m.e.put_picture(png_bytes(120, 90)).map_err(|e| format!("그림: {e:?}"))?.name;
    m.run(EditCmd::InsertPicture { at: body(k, 0), name, width: Some(9_000), height: Some(6_750), placement: Placement::Wrap })?;
    let k = m.line("이 글 뒤에 표를 넣었습니다. 글과 표가 그림에 가려지면 안 됩니다.")?;
    m.run(EditCmd::TableCreate { at: body(k, 38), rows: 2, cols: 3 })?;
    m.line("끝.")?;

    let out = m.save()?;
    let again = Maker::open(&out)?;
    if again.e.page_count() != m.e.page_count() {
        return Err(format!("쪽 수가 다름: 화면 {}, 저장본 {}", m.e.page_count(), again.e.page_count()));
    }
    Ok(out)
}

fn main() -> ExitCode {
    let Some(dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("사용: demo10_hancom <out_dir>");
        return ExitCode::from(2);
    };
    let write = || -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (format, ext) in [(DocFormat::Hwp, "hwp"), (DocFormat::Hwpx, "hwpx")] {
            let bytes = make(format).map_err(|e| format!("{ext}: {e}"))?;
            let path = dir.join(format!("데모 10 확인용.{ext}"));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            println!("{}", path.display());
        }
        Ok(())
    };
    match write() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("실패: {e}");
            ExitCode::FAILURE
        }
    }
}
