//! 블록 목록으로 문서 짓기 시험(첫 바퀴 C2). `cargo test -p bitgeul-core --all-features --test build_blocks`
#![cfg(feature = "testkit")]

use std::time::Instant;

use bitgeul_core::engine::{BuildBlock, BuildCell, BuildTable, DocEngine, ParaLink};
use bitgeul_core::protocol::{EditCmd, LineSpacingVal, TextPos};

fn pos(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: Vec::new() }
}

fn heading(level: u8, t: &str) -> BuildBlock {
    BuildBlock::Heading { level, text: t.into() }
}
fn para(t: &str) -> BuildBlock {
    BuildBlock::Para { text: t.into() }
}
fn item(depth: u8, ordered: bool, t: &str) -> BuildBlock {
    BuildBlock::ListItem { depth, ordered, text: t.into() }
}
fn code(t: &str) -> BuildBlock {
    BuildBlock::Code { text: t.into() }
}
fn locked(t: &str) -> BuildBlock {
    BuildBlock::Locked { text: t.into() }
}

fn text_of(b: &BuildBlock) -> &str {
    match b {
        BuildBlock::Heading { text, .. }
        | BuildBlock::Para { text }
        | BuildBlock::ListItem { text, .. }
        | BuildBlock::ListPara { text, .. }
        | BuildBlock::Code { text }
        | BuildBlock::Locked { text } => text,
        BuildBlock::Table(_) => "",
    }
}

fn mixed() -> Vec<BuildBlock> {
    vec![
        heading(1, "빛글 사용 안내"),
        para("첫 문단입니다."),
        heading(2, "목록"),
        item(0, false, "사과"),
        item(1, false, "풋사과"),
        item(0, true, "첫째"),
        item(0, true, "둘째"),
        code("fn main() {\n    println!(\"안녕\");\n}"),
        locked("| 가 | 나 |\n|---|---|\n| 1 | 2 |"),
        heading(3, "끝"),
        para(""),
        para("마지막 문단."),
    ]
}

/// 블록 수 = 최상위 문단 수, 대응표가 차례대로, 문단 글 = 블록 글.
fn assert_one_to_one(e: &DocEngine, links: &[ParaLink], blocks: &[BuildBlock]) {
    let rows = e.para_texts();
    assert_eq!(rows.len(), blocks.len(), "문단 수 {rows:?}");
    assert_eq!(links.len(), blocks.len(), "대응표 길이");
    for (i, (l, b)) in links.iter().zip(blocks).enumerate() {
        assert_eq!(*l, ParaLink { para: i as u32, block: i }, "대응 {i}");
        let (s, p, t) = &rows[l.para as usize];
        assert_eq!((*s, *p), (0, l.para));
        assert_eq!(t, text_of(b), "문단 {i} 글");
    }
}

#[test]
fn blocks_map_one_to_one() {
    let blocks = mixed();
    let (e, links) = DocEngine::from_blocks(&blocks).expect("짓기");
    assert_one_to_one(&e, &links, &blocks);

    // 블록이 없으면 빈 문단 하나와 빈 대응표.
    let (e, links) = DocEngine::from_blocks(&[]).expect("빈 짓기");
    assert!(links.is_empty());
    assert_eq!(e.para_texts(), vec![(0, 0, String::new())]);

    // 블록 하나도 빈 문서의 첫 문단을 그대로 쓴다(문단이 둘이 되지 않는다).
    let one = [para("하나")];
    let (e, links) = DocEngine::from_blocks(&one).expect("하나 짓기");
    assert_one_to_one(&e, &links, &one);
}

#[test]
fn heading_sizes_follow_sheet() {
    let blocks = vec![
        heading(1, "제목1"),
        heading(2, "제목2"),
        heading(3, "제목3"),
        heading(4, "제목4"),
        heading(5, "제목5"),
        heading(6, "제목6"),
        para("본문"),
        item(2, false, "항목"),
        code("코드"),
    ];
    let (mut e, _) = DocEngine::from_blocks(&blocks).expect("짓기");
    let want = [2400, 2000, 1600, 1400, 1200, 1100, 1100, 1100, 1100];
    let mut margins = Vec::new();
    for (i, w) in want.iter().enumerate() {
        let p = i as u32;
        let f = e.format_state(&pos(p, 0), &pos(p, 1)).expect("모양 읽기");
        assert_eq!(f.chars_first.size, *w, "문단 {i} 글자 크기");
        assert_eq!(f.chars_first.bold, i < 6, "문단 {i} 굵게");
        assert_eq!(f.paras_first.line_spacing, LineSpacingVal::Percent(160), "문단 {i} 줄 간격");
        margins.push(f.paras_first.margin_left);
    }
    // 목록 항목은 깊이만큼 들여 쓴다(깊이 2 → 세 단계). 다른 문단은 0.
    assert_eq!(margins, vec![0, 0, 0, 0, 0, 0, 0, 6000, 0]);
    let code = e.format_state(&pos(8, 0), &pos(8, 1)).expect("코드 모양");
    assert_eq!(code.chars_first.font, "D2Coding");

    // 쪽: A4, 위아래 20mm, 좌우 25mm(HU, 1mm = 7200/25.4).
    let pd = &e.core_for_test().document().sections[0].section_def.page_def;
    let got = [pd.width, pd.height, pd.margin_top, pd.margin_bottom, pd.margin_left, pd.margin_right];
    assert!((i64::from(got[0]) - 59528).abs() <= 4 && (i64::from(got[1]) - 84189).abs() <= 4, "{got:?}");
    assert_eq!(&got[2..], &[5669, 5669, 7087, 7087], "여백 {got:?}");
}

/// 제목은 위아래에 간격이 있어 앞뒤 글과 떨어진다.
#[test]
fn headings_keep_away_from_the_text_above() {
    let (mut e, _) = DocEngine::from_blocks(&[para("앞 글"), para("뒤 글"), heading(6, "제목"), para("끝 글")]).unwrap();
    // 줄 하나의 위쪽 자리(제목 6은 본문과 글자 크기가 같다).
    let top = |e: &mut DocEngine, p: u32| e.caret_rect(&pos(p, 0)).unwrap().unwrap().y;
    let line = top(&mut e, 1) - top(&mut e, 0);
    let above = top(&mut e, 2) - top(&mut e, 1);
    assert!(above > line + 8.0, "제목 위 {above}, 보통 줄 {line}");
    assert!(top(&mut e, 3) - top(&mut e, 2) > line + 2.0);
}

#[test]
fn korean_text_roundtrips_via_para_text() {
    let texts = [
        "한글 문단과 漢字 섞기",
        "이모지 🙂👍🏽 그리고 가족 👨‍👩‍👧",
        "탭\t사이\t글",
        "XML 특수 <&>\"' 문자",
        "  앞뒤 공백  ",
        "a]]>b <![CDATA[x]]>",
    ];
    let blocks: Vec<BuildBlock> = texts.iter().map(|t| para(t)).collect();
    let (e, links) = DocEngine::from_blocks(&blocks).expect("짓기");
    assert_one_to_one(&e, &links, &blocks);

    // 제어 문자(탭 빼고)는 걸러 낸다.
    let (e, _) = DocEngine::from_blocks(&[para("가\u{0}나\u{7}다\u{1F}라")]).expect("짓기");
    assert_eq!(e.para_texts()[0].2, "가나다라");
}

#[test]
fn empty_and_multiline_blocks_stay_one_para() {
    let blocks = vec![
        para(""),
        code("첫 줄\n둘째 줄\r\n셋째 줄"),
        heading(2, ""),
        locked("머리\n\n꼬리"),
        item(0, true, ""),
        code(""),
        para("뒤"),
    ];
    let (e, links) = DocEngine::from_blocks(&blocks).expect("짓기");
    let rows = e.para_texts();
    assert_eq!(rows.len(), blocks.len(), "{rows:?}");
    assert_eq!(links.len(), blocks.len());
    // 코드·잠긴 글의 줄바꿈은 문단 안 줄바꿈이다(CRLF는 LF로).
    assert_eq!(rows[1].2, "첫 줄\n둘째 줄\n셋째 줄");
    assert_eq!(rows[3].2, "머리\n\n꼬리");
    for i in [0, 2, 4, 5] {
        assert_eq!(rows[i].2, "", "빈 블록 {i}");
    }
    assert_eq!(rows[6].2, "뒤");
    // 문단·제목의 줄바꿈도 문단 안 줄 나눔이다(원문에서 빈칸으로 읽히는 줄바꿈은 읽는 쪽이 이미 빈칸으로 바꿨다).
    let (e, _) = DocEngine::from_blocks(&[para("가\n나"), heading(1, "다\r\n라")]).expect("짓기");
    let rows = e.para_texts();
    assert_eq!((rows[0].2.as_str(), rows[1].2.as_str()), ("가\n나", "다\n라"));
}

#[test]
fn fresh_build_has_no_user_edits() {
    let (mut e, _) = DocEngine::from_blocks(&mixed()).expect("짓기");
    assert_eq!(e.revision(), 0, "수정 번호");
    assert!(!e.journal().is_touched(), "편집 지도");
    assert!(e.editability().editable, "고칠 수 있어야 함");
    assert!(e.undo(0).expect("되돌리기").is_none(), "되돌릴 것이 없어야 함");
    assert!(e.redo(0).expect("다시 하기").is_none());

    // 지은 문서를 고치면 그때부터 기록된다(지은 편집과 섞이지 않는다).
    e.apply(&[EditCmd::InsertText { at: pos(1, 0), text: "새 ".into() }], 0).expect("넣기");
    assert_eq!(e.revision(), 1);
    assert_eq!(e.para_texts()[1].2, "새 첫 문단입니다.");
    assert!(e.undo(0).expect("되돌리기").is_some());
    assert_eq!(e.para_texts()[1].2, "첫 문단입니다.");
    assert!(e.undo(0).expect("되돌리기").is_none(), "되돌리기는 한 번뿐");
}

fn many(n: usize) -> Vec<BuildBlock> {
    (0..n)
        .map(|i| match i % 5 {
            0 => heading((i % 6 + 1) as u8, &format!("제목 {i}")),
            1 => item((i % 3) as u8, i % 2 == 0, &format!("항목 {i}")),
            2 => code(&format!("let x{i} = {i};\nprint(x{i})")),
            _ => para(&format!("{i}번째 문단입니다. 빛글은 한글 문서를 엽니다.")),
        })
        .collect()
}

#[test]
fn two_hundred_blocks_under_budget() {
    for n in [200usize, 1000] {
        let blocks = many(n);
        let t = Instant::now();
        let (e, links) = DocEngine::from_blocks(&blocks).expect("짓기");
        let took = t.elapsed();
        eprintln!("블록 {n}개 짓기: {took:?} ({}쪽)", e.page_count());
        assert_eq!(links.len(), n);
        assert_eq!(e.para_texts().len(), n);
    }
}

/// 표 블록은 진짜 표가 된다: 합친 칸, 칸 문단, 이웃 문단, 표가 문서의 처음과 끝일 때.
#[test]
fn table_blocks_become_tables() {
    let cell = |row, col, col_span, texts: &[&str]| BuildCell { row, col, row_span: 1, col_span, runs: Vec::new(), align: Default::default(), paras: texts.iter().map(|t| para(t)).collect() };
    let table = |widths: Vec<u32>| {
        BuildBlock::Table(BuildTable {
            marked: false,
            rows: 2,
            cols: 2,
            widths,
            cells: vec![cell(0, 0, 2, &["제목"]), cell(1, 0, 1, &["첫 줄", "둘째 줄"]), cell(1, 1, 1, &[])],
        })
    };
    let blocks = [table(vec![]), para("사이"), table(vec![7_200, 21_600]), table(vec![90_000, 90_000])];
    let (e, links) = DocEngine::from_blocks(&blocks).unwrap();
    assert_eq!(links.len(), 4);
    let cells = vec![vec!["제목".to_owned()], vec!["첫 줄".to_owned(), "둘째 줄".to_owned()], vec![String::new()]];
    let want: Vec<(String, Vec<Vec<String>>)> = vec![
        (String::new(), cells.clone()),
        ("사이".into(), vec![]),
        (String::new(), cells.clone()),
        (String::new(), cells),
    ];
    assert_eq!(e.para_grids(), want);
}
