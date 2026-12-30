//! 한컴 한글 확인 꾸러미(데모 10 다음에 만든 것): 모양째 붙인 칸, 옮기고 크기를 바꾼 표, 선과 배경을 바꾼 글상자와 칸 안의 글상자, 자르고 돌리고 뒤집은 그림,
//! 그림과 표의 캡션, 링크와 책갈피, 글상자 안의 표와 그림, 차례가 든 문서를 hwp와 hwpx로 내고, 저마다 다른 형식으로도 바꿔 낸다.
//!
//! `cargo run -p bitgeul-core --features testkit --example demo11_hancom -- <out_dir>`
//!
//! 문서 안의 글이 무엇이 어떻게 보여야 하는지 말한다. 남의 문서는 쓰지 않는다. 제품과 같은 길(명령, 병합, 검증)로 만들고, 다시 열어 화면과
//! 같은지 본 뒤에만 쓴다. 어긋나면 0이 아닌 코드로 끝난다.

use std::path::PathBuf;
use std::process::ExitCode;

use bitgeul_core::blank::blank_bytes;
use bitgeul_core::convert::{exchange, targets};
use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{
    BorderLine, BoxEdge, BoxFill, CaptionSet, CellRange, CellStep, CharProps, DocFormat, EditCmd, EditResult, LineStyle, PicCrop, PicFlip, PicRef, Placement, TableRef, TextPos,
};

struct Maker {
    e: DocEngine,
    at: u64,
}

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn in_cell(table: &TableRef, cell: u32) -> TextPos {
    TextPos { section: 0, para: table.para, offset: 0, cell: vec![CellStep { control: table.control, cell, para: 0 }] }
}

const fn one(row: u16, col: u16) -> CellRange {
    CellRange { top: row, left: col, bottom: row, right: col }
}

impl Maker {
    fn run(&mut self, cmd: EditCmd) -> Result<EditResult, String> {
        self.at += 10_000;
        let what = format!("{cmd:?}").chars().take(90).collect::<String>();
        self.e.apply(&[cmd], self.at).map_err(|e| format!("{what}: {e:?}"))
    }

    fn paras(&self) -> &[rhwp::model::paragraph::Paragraph] {
        &self.e.core_for_test().document().sections[0].paragraphs
    }

    /// 문서 끝에 한 문단을 쓰고 그 번호를 준다.
    fn line(&mut self, text: &str) -> Result<u32, String> {
        let k = self.paras().len() as u32 - 1;
        if self.at > 0 {
            let len = self.paras()[k as usize].text.chars().count() as u32;
            self.run(EditCmd::SplitParagraph { at: body(k, len) })?;
        }
        let k = self.paras().len() as u32 - 1;
        if !text.is_empty() {
            self.run(EditCmd::InsertText { at: body(k, 0), text: text.into() })?;
            // 새 문단은 앞 문단의 모양을 이어받는다
            self.named(k, "바탕글")?;
            self.style(k, CharProps { bold: Some(false), size: Some(1000), font: Some("바탕".into()), ..CharProps::default() })?;
        }
        Ok(k)
    }

    fn style(&mut self, para: u32, props: CharProps) -> Result<(), String> {
        let n = self.paras()[para as usize].text.chars().count() as u32;
        self.run(EditCmd::FormatChars { start: body(para, 0), end: body(para, n), props }).map(drop)
    }

    /// 이름이 `name`인 스타일을 입힌다.
    fn named(&mut self, para: u32, name: &str) -> Result<(), String> {
        let all = self.e.catalog().map_err(|e| format!("스타일: {e:?}"))?.styles;
        let style = all.iter().find(|s| s.name == name).ok_or_else(|| format!("{name} 스타일 없음"))?.id;
        self.run(EditCmd::ApplyStyle { start: body(para, 0), end: body(para, 1), style }).map(drop)
    }

    fn head(&mut self, text: &str) -> Result<u32, String> {
        self.line("")?;
        let k = self.line(text)?;
        self.named(k, "개요 1")?;
        self.style(k, CharProps { bold: Some(true), size: Some(1200), ..CharProps::default() })?;
        Ok(k)
    }

    /// 문서 끝에 칸마다 글이 든 표를 놓는다.
    fn table(&mut self, rows: u16, cols: u16, name: &str) -> Result<TableRef, String> {
        let k = self.line("")?;
        let at = self.run(EditCmd::TableCreate { at: body(k, 0), rows, cols })?.caret.pos;
        let table = TableRef { section: 0, para: at.para, cell: vec![], control: at.cell[0].control };
        for i in 0..u32::from(rows * cols) {
            self.run(EditCmd::InsertText { at: in_cell(&table, i), text: format!("{name}{}", i + 1) })?;
        }
        Ok(table)
    }

    fn boxed(&mut self, at: TextPos, text: &str, size: (u32, u32), placement: Placement) -> Result<PicRef, String> {
        let r = self.run(EditCmd::InsertBox { at, width: size.0, height: size.1, placement })?.picture.ok_or("글상자 자리 없음")?;
        let mut cell = r.cell.clone();
        cell.push(CellStep { control: r.control, cell: 0, para: 0 });
        self.run(EditCmd::InsertText { at: TextPos { section: 0, para: r.para, offset: 0, cell }, text: text.into() })?;
        Ok(r)
    }

    fn picture(&mut self, at: TextPos, size: (u32, u32), placement: Placement) -> Result<PicRef, String> {
        let name = self.e.put_picture(photo()).map_err(|e| format!("그림: {e:?}"))?.name;
        self.run(EditCmd::InsertPicture { at, name, width: Some(size.0), height: Some(size.1), placement })?.picture.ok_or_else(|| "그림 자리 없음".into())
    }

    fn save(&mut self) -> Result<Vec<u8>, String> {
        let snap = self.e.export_for_save().map_err(|e| format!("내보내기: {e:?}"))?;
        let out = snap.merged().map_err(|e| format!("병합: {e}"))?;
        snap.check(&out).map_err(|e| format!("검증: {e}"))?;
        Ok(out)
    }
}

/// 네 귀퉁이의 색이 다른 그림: 왼쪽 위 빨강, 오른쪽 위 초록, 왼쪽 아래 파랑, 오른쪽 아래 노랑. 자르거나 돌린 것이 눈에 보인다.
fn photo() -> Vec<u8> {
    use std::io::Cursor;
    let img = image::RgbImage::from_fn(240, 160, |x, y| {
        let c: [u8; 3] = match (x < 120, y < 80) {
            (true, true) => [214, 69, 65],
            (false, true) => [60, 160, 90],
            (true, false) => [58, 110, 200],
            (false, false) => [240, 196, 60],
        };
        image::Rgb(c)
    });
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("그림");
    out.into_inner()
}

fn make(format: DocFormat) -> Result<Vec<u8>, String> {
    let blank = blank_bytes(format).map_err(|e| format!("새 문서: {e:?}"))?;
    let mut m = Maker { e: DocEngine::open(&blank).map_err(|e| format!("열기: {e:?}"))?, at: 0 };
    let k = m.line("빛글 확인용 문서: 표, 글상자, 그림, 링크")?;
    m.style(k, CharProps { bold: Some(true), size: Some(1600), ..CharProps::default() })?;
    m.line("빛글에서 만들어 저장한 파일입니다. 한글에서 열었을 때 아래에 적힌 대로 보이는지 봐 주세요.")?;

    m.head("1. 모양째 복사해 붙인 칸")?;
    m.line("아래 표의 첫 칸은 노란 바탕이고 굵은 글과 그림이 들었습니다. 마지막 칸이 첫 칸과 똑같아야 합니다.")?;
    let t = m.table(2, 3, "칸 ")?;
    m.run(EditCmd::TableFill { table: t.clone(), range: one(0, 0), color: Some("#fff2cc".into()) })?;
    let first = in_cell(&t, 0);
    m.run(EditCmd::FormatChars { start: first.clone(), end: TextPos { offset: 3, ..first.clone() }, props: CharProps { bold: Some(true), ..CharProps::default() } })?;
    m.picture(TextPos { offset: 3, ..first }, (4_500, 3_000), Placement::Inline)?;
    let (cells, _) = m.e.copy_cells(&t, &one(0, 0)).map_err(|e| format!("칸 복사: {e:?}"))?.ok_or("복사할 수 없는 칸")?;
    m.run(EditCmd::TablePaste { table: t, range: one(1, 2), clip: 1, cells: Some(cells) })?;

    m.head("2. 옮기고 크기를 바꾼 표")?;
    let k = m.line("이 줄 바로 아래에 표가 있어야 합니다. 표는 본문 너비의 절반쯤이고 줄이 높습니다.")?;
    m.line("이 줄은 표 아래에 있어야 합니다.")?;
    let t = m.table(2, 2, "옮긴 칸 ")?;
    let done = m.run(EditCmd::TableMove { table: t, para: k, after: true })?;
    let at = done.caret.pos;
    let t = TableRef { section: 0, para: at.para, cell: vec![], control: at.cell.first().ok_or("옮긴 표 자리 없음")?.control };
    m.run(EditCmd::TableSet { table: t, width: Some(21_000), height: Some(6_000), dx: 0, dy: 0, placement: None })?;

    m.head("3. 글상자의 선과 배경, 칸 안의 글상자")?;
    let k = m.line(" 왼쪽 상자는 굵고 파란 끊긴 선에 연노랑 바탕입니다.")?;
    let r = m.boxed(body(k, 0), "선은 파랑, 바탕은 노랑", (15_000, 3_500), Placement::Inline)?;
    let line = BorderLine { style: Some(LineStyle::Dash), width: Some(7), color: Some("#2f5bd0".into()) };
    m.run(EditCmd::SetBox { target: r, edge: Some(BoxEdge { line: Some(line) }), fill: Some(BoxFill { color: Some("#fff2cc".into()) }) })?;
    let k = m.line(" 왼쪽 상자는 선도 바탕도 없이 글만 있습니다.")?;
    let r = m.boxed(body(k, 0), "선도 바탕도 없음", (15_000, 3_500), Placement::Inline)?;
    m.run(EditCmd::SetBox { target: r, edge: Some(BoxEdge { line: None }), fill: Some(BoxFill { color: None }) })?;
    m.line("아래 표의 둘째 칸 안에는 글상자가 있고, 상자가 칸 밖으로 나가지 않아야 합니다.")?;
    let t = m.table(1, 2, "")?;
    m.boxed(in_cell(&t, 1), "칸 안의 글상자", (12_000, 3_000), Placement::Inline)?;

    let k = m.head("4. 자르고 돌린 그림")?;
    m.run(EditCmd::PageBreak { at: body(k, 0), on: true })?;
    m.line("원래 그림은 왼쪽 위가 빨강, 오른쪽 위가 초록, 왼쪽 아래가 파랑, 오른쪽 아래가 노랑입니다.")?;
    let k = m.line(" 원래 그림")?;
    m.picture(body(k, 0), (12_000, 8_000), Placement::Inline)?;
    let k = m.line(" 왼쪽 절반을 잘라 초록과 노랑만 남은 그림")?;
    let r = m.picture(body(k, 0), (12_000, 8_000), Placement::Inline)?;
    m.run(EditCmd::ShapePicture { target: r, crop: Some(PicCrop { left: 5_000, top: 0, right: 0, bottom: 0 }), angle: None, flip: None })?;
    let k = m.line(" 오른쪽으로 90도 돌려 왼쪽 위가 파랑, 오른쪽 위가 빨강인 그림")?;
    let r = m.picture(body(k, 0), (12_000, 8_000), Placement::Inline)?;
    m.run(EditCmd::ShapePicture { target: r, crop: None, angle: Some(90), flip: None })?;
    let k = m.line(" 오른쪽으로 15도 기울인 그림")?;
    let r = m.picture(body(k, 0), (12_000, 8_000), Placement::Inline)?;
    m.run(EditCmd::ShapePicture { target: r, crop: None, angle: Some(15), flip: None })?;

    m.head("5. 링크와 책갈피")?;
    let k = m.line("여기를 누르면 예시 누리집이 열립니다.")?;
    m.run(EditCmd::SetLink { start: body(k, 0), end: body(k, 2), address: Some("https://example.com".into()) })?;
    m.run(EditCmd::AddBookmark { at: body(0, 0), name: "맨 앞".into() })?;
    let k = m.line("맨 앞으로 가는 링크입니다. 누르면 이 문서의 첫 줄로 가야 합니다.")?;
    m.run(EditCmd::SetLink { start: body(k, 0), end: body(k, 3), address: Some("#맨 앞".into()) })?;

    let k = m.head("6. 뒤집은 그림과 캡션")?;
    m.run(EditCmd::PageBreak { at: body(k, 0), on: true })?;
    let k = m.line(" 왼쪽과 오른쪽을 뒤집어 왼쪽 위가 초록인 그림. 아래에 '그림 1 네 가지 색'이라고 적혀 있습니다.")?;
    let r = m.picture(body(k, 0), (12_000, 8_000), Placement::Inline)?;
    m.run(EditCmd::ShapePicture { target: r.clone(), crop: None, angle: None, flip: Some(PicFlip { horz: true, vert: false }) })?;
    m.run(EditCmd::PictureCaption { target: r, caption: Some(CaptionSet { text: Some("네 가지 색".into()), side: None }) })?;
    m.line("아래 표의 위에는 '표 1 캡션이 달린 표'라고 적혀 있습니다.")?;
    let t = m.table(2, 2, "")?;
    m.run(EditCmd::TableCaption { table: t, caption: Some(CaptionSet { text: Some("캡션이 달린 표".into()), side: None }) })?;

    m.head("7. 글상자 안의 표와 그림, 각주와 글상자의 링크")?;
    let k = m.line(" 왼쪽 상자에는 글 아래에 두 칸짜리 표와 작은 그림이 있습니다.")?;
    let r = m.boxed(body(k, 0), "상자의 글", (18_000, 11_000), Placement::Inline)?;
    let inside = |para, offset| TextPos { section: 0, para: r.para, offset, cell: vec![CellStep { control: r.control, cell: 0, para }] };
    m.run(EditCmd::SetLink { start: inside(0, 0), end: inside(0, 3), address: Some("https://example.com/box".into()) })?;
    m.run(EditCmd::SplitParagraph { at: inside(0, 5) })?;
    m.picture(inside(1, 0), (3_000, 2_000), Placement::Inline)?;
    m.run(EditCmd::SplitParagraph { at: inside(0, 5) })?;
    let at = m.run(EditCmd::TableCreate { at: inside(1, 0), rows: 1, cols: 2 })?.caret.pos;
    m.run(EditCmd::InsertText { at, text: "상자 안 표".into() })?;
    let k = m.line("이 줄에는 각주가 있고, 각주의 글 앞부분은 링크입니다.")?;
    let note = m.run(EditCmd::MakeNote { at: body(k, 9), after: None })?.caret.pos;
    m.run(EditCmd::InsertText { at: note.clone(), text: "각주 링크 뒤의 글".into() })?;
    m.run(EditCmd::SetLink { start: note.clone(), end: TextPos { offset: note.offset + 5, ..note }, address: Some("https://example.com/note".into()) })?;
    m.line("끝.")?;

    // 차례는 첫 제목 앞의 빈 줄에 넣는다.
    let k = m.paras().iter().position(|p| p.text.starts_with("1.")).ok_or("첫 제목 없음")? as u32;
    m.run(EditCmd::MakeToc { at: body(k - 1, 0), depth: None, refresh: false })?;

    let out = m.save()?;
    let mut again = DocEngine::open(&out).map_err(|e| format!("다시 열기: {e:?}"))?;
    if again.page_count() != m.e.page_count() {
        return Err(format!("쪽 수가 다름: 화면 {}, 저장본 {}", m.e.page_count(), again.page_count()));
    }
    for p in 0..again.page_count() {
        let draw = |e: &mut DocEngine| e.render_svg(p).map_err(|e| format!("그리기: {e:?}"));
        // 한 쪽에 만든 표가 둘이면 뒤의 표가 다시 열 때 바깥 여백(3.8px)만큼 위에 놓인다. rhwp가 새로 만든 줄과 읽은 줄을 다르게 셈해서다.
        let by = apart(&draw(&mut again)?, &draw(&mut m.e)?);
        if by > 4.0 {
            return Err(format!("{}쪽은 다시 열면 {by:.1}px 다르게 그려진다", p + 1));
        }
    }
    Ok(out)
}

/// 두 그림에서 숫자가 가장 크게 다른 만큼. 숫자의 수가 다르면 무한대다. 그리는 차례로 붙는 이름의 번호(`cell-clip-6`)는 보지 않는다.
fn apart(a: &str, b: &str) -> f64 {
    let numbers = |x: &str| -> Vec<f64> {
        let x: String = x.split("clip-").map(|s| s.trim_start_matches(|c: char| c.is_ascii_digit())).collect();
        x.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|n| n.parse().ok()).collect()
    };
    let (a, b) = (numbers(a), numbers(b));
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

fn main() -> ExitCode {
    let Some(dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("사용: demo11_hancom <out_dir>");
        return ExitCode::from(2);
    };
    let write = || -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let put = |name: String, bytes: &[u8]| {
            let path = dir.join(name);
            println!("{}", path.display());
            std::fs::write(path, bytes).map_err(|e| e.to_string())
        };
        for (format, ext, other) in [(DocFormat::Hwp, "hwp", "hwpx"), (DocFormat::Hwpx, "hwpx", "hwp")] {
            let bytes = make(format).map_err(|e| format!("{ext}: {e}"))?;
            put(format!("확인용.{ext}"), &bytes)?;
            let to = exchange(&bytes, targets(format)[0]).map_err(|e| format!("{ext} 바꾸기: {e:?}"))?;
            println!("  {other}로 바꾸면 달라지는 것: {:?}", to.notes);
            put(format!("확인용 ({ext}를 바꾼 것).{other}"), &to.bytes)?;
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
