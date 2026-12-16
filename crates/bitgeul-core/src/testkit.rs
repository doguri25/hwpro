//! rhwp만으로 시험 문서를 만든다. 남의 표본 파일을 저장소에 넣지 않기 위해서다.
//! 통합 시험·개발 서버는 feature `testkit`으로 켠다.

use std::path::{Path, PathBuf};

use rhwp::DocumentCore;

/// 한 쪽에 넣는 문단 수.
pub const LINES_PER_PAGE: u32 = 10;
/// `encrypted_hwpx_fixture`의 암호.
pub const ENCRYPTED_FIXTURE_PASSWORD: &[u8] = b"1234";

/// `pages`쪽 문서. 쪽마다 10문단, 문단마다 "빛글 시험 {쪽}-{줄}"(1부터), 쪽 사이는 강제 쪽 나눔.
fn build(pages: u32) -> DocumentCore {
    let pages = pages.max(1);
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서 만들기");
    // 넣을 때마다 다시 조판하지 않도록 묶는다(끝에 한 번 조판).
    doc.begin_batch_native().expect("묶음 시작");
    let mut para = 0usize;
    let mut prev_len = 0usize;
    for page in 1..=pages {
        for line in 1..=LINES_PER_PAGE {
            if page > 1 || line > 1 {
                if line == 1 {
                    doc.insert_page_break_native(0, para, prev_len).expect("쪽 나눔");
                } else {
                    doc.split_paragraph_native(0, para, prev_len, None).expect("문단 나누기");
                }
                para += 1;
            }
            let text = format!("빛글 시험 {page}-{line}");
            doc.insert_text_native(0, para, 0, &text).expect("글 넣기");
            prev_len = text.chars().count();
        }
    }
    doc.end_batch_native().expect("묶음 끝");
    doc
}

pub fn hwp_fixture(pages: u32) -> Vec<u8> {
    build(pages).export_hwp_native().expect("hwp 내보내기")
}

pub fn hwpx_fixture(pages: u32) -> Vec<u8> {
    build(pages).export_hwpx_native().expect("hwpx 내보내기")
}

/// 암호 "1234"가 걸린 1쪽 hwpx.
pub fn encrypted_hwpx_fixture() -> Vec<u8> {
    build(1)
        .export_hwpx_native_with_password(ENCRYPTED_FIXTURE_PASSWORD)
        .expect("암호 hwpx 내보내기")
}

/// 편집 시험 문서 종류. 문단·칸 번호는 만든 문서를 다시 열어 시험(`tests/engine_open.rs`
/// `edit_fixture_positions`)으로 확인한 값이다. hwp와 hwpx(`edit_fixture_hwpx`)가 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditFixture {
    /// `hwp_fixture(pages)`와 같은 문서. 구역 0, 쪽마다 10문단 "빛글 시험 {쪽}-{줄}".
    Plain { pages: u32 },
    /// 1쪽, 구역 0에 문단 2개.
    /// - 문단 0: "가나다라마바사아자차"×30(300자, 여러 줄). 구역·단 정의 컨트롤 2개(컨트롤 0·1).
    /// - 문단 1: "둘째 문단".
    LongParagraph,
    /// 1쪽, 구역 0에 최상위 문단 3개.
    /// - 문단 0: "표 앞 문단"(구역·단 정의 컨트롤 0·1).
    /// - 문단 1: 글 없음, 컨트롤 0 = 2×2 표. 칸 순번 0~3(왼쪽 위부터 행 순서).
    ///   - 칸 0: 칸 문단 0 "칸1", 칸 문단 1 = 안쪽 1×1 표 문단(글 없음, 그 문단의 컨트롤 0),
    ///     칸 문단 2 빈 문단(rhwp가 칸 안 표 뒤에 늘 새 문단을 만든다).
    ///     안쪽 표 칸 0의 문단 0 "안칸" → `cell: [{control:0, cell:0, para:1}, {control:0, cell:0, para:0}]`.
    ///   - 칸 1·2·3: 칸 문단 0 하나씩 "칸2"·"칸3"·"칸4" → `cell: [{control:0, cell:n, para:0}]`.
    /// - 문단 2: "표 뒤 문단".
    Table,
    /// 1쪽, 구역 0에 문단 3개.
    /// - 문단 0: "각주 앞"(구역·단 정의 컨트롤 0·1).
    /// - 문단 1: "각주가 있는 문단", 글자 3 자리("각주가" 바로 뒤)에 각주. 컨트롤 0 = 각주(글자 순번에는 들지 않는다).
    ///   각주 문단 0의 글은 "  각주 글"(rhwp가 각주 번호 뒤에 넣는 빈칸 2개 + "각주 글", 번호는 컨트롤).
    /// - 문단 2: "각주 뒤".
    Footnote,
    /// 1쪽, 구역 0에 문단 1개.
    /// - 문단 0: "본문 첫 문단". 컨트롤 0·1 = 구역·단 정의, 컨트롤 2 = 머리말(양 쪽), 머리말 문단 0 "머리말 글".
    HeaderFooter,
    /// 2쪽, 구역 2개(`split_section_native`로 나눔, 구역 1은 새 쪽에서 시작).
    /// - 구역 0: 문단 0 "첫 구역 문단", 문단 1 "첫 구역 끝 문단".
    /// - 구역 1: 문단 0 "둘째 구역 문단", 문단 1 "둘째 구역 끝 문단".
    ///
    /// 두 구역 모두 문단 0에 구역·단 정의 컨트롤 0·1이 있다.
    TwoSections,
}

/// 빈 문서에 문단 글을 차례로 넣는다(문단 0부터, 사이는 문단 나누기).
fn push_paragraphs(doc: &mut DocumentCore, texts: &[&str]) {
    for (i, text) in texts.iter().enumerate() {
        if i > 0 {
            let prev = texts[i - 1].chars().count();
            doc.split_paragraph_native(0, i - 1, prev, None).expect("문단 나누기");
        }
        doc.insert_text_native(0, i, 0, text).expect("글 넣기");
    }
}

fn blank() -> DocumentCore {
    let mut doc = DocumentCore::new_empty();
    doc.create_blank_document_native().expect("빈 문서 만들기");
    doc
}

fn build_edit(kind: EditFixture) -> DocumentCore {
    match kind {
        EditFixture::Plain { pages } => build(pages),
        EditFixture::LongParagraph => {
            let mut doc = blank();
            doc.begin_batch_native().expect("묶음 시작");
            let long = "가나다라마바사아자차".repeat(30);
            push_paragraphs(&mut doc, &[&long, "둘째 문단"]);
            doc.end_batch_native().expect("묶음 끝");
            doc
        }
        EditFixture::Table => {
            let mut doc = blank();
            push_paragraphs(&mut doc, &["표 앞 문단", ""]);
            // 빈 문단 1을 표 문단으로 바꾸고 그 아래 빈 문단을 하나 더 만든다.
            doc.create_table_native(0, 1, 0, 2, 2).expect("표 만들기");
            for (cell, text) in ["칸1", "칸2", "칸3", "칸4"].iter().enumerate() {
                doc.insert_text_in_cell_by_path(0, 1, &[(0, cell, 0)], 0, text).expect("칸 글");
            }
            // 칸 0 안, "칸1" 뒤에 1×1 표를 만든다.
            doc.create_table_in_cell_by_path_native(0, 1, &[(0, 0, 0)], 2, 1, 1, None, None, false)
                .expect("칸 안 표 만들기");
            doc.insert_text_in_cell_by_path(0, 1, &[(0, 0, 1), (0, 0, 0)], 0, "안칸")
                .expect("안쪽 칸 글");
            let after = doc.get_paragraph_count_native(0).expect("문단 수");
            doc.insert_text_native(0, after - 1, 0, "표 뒤 문단").expect("표 뒤 글");
            doc
        }
        EditFixture::Footnote => {
            let mut doc = blank();
            push_paragraphs(&mut doc, &["각주 앞", "각주가 있는 문단", "각주 뒤"]);
            doc.insert_footnote_native(0, 1, 3).expect("각주 넣기");
            // 새 각주 문단에는 번호 컨트롤과 빈칸이 있다. 그 뒤에 글을 넣는다.
            let len = doc.document().sections[0].paragraphs[1]
                .controls
                .iter()
                .find_map(|c| match c {
                    rhwp::model::control::Control::Footnote(f) => {
                        Some(f.paragraphs[0].text.chars().count())
                    }
                    _ => None,
                })
                .expect("각주 컨트롤");
            doc.insert_text_in_footnote_native(0, 1, 0, 0, len, "각주 글").expect("각주 글");
            doc
        }
        EditFixture::HeaderFooter => {
            let mut doc = blank();
            push_paragraphs(&mut doc, &["본문 첫 문단"]);
            doc.create_header_footer_native(0, true, 0).expect("머리말 만들기");
            doc.insert_text_in_header_footer_native(0, true, 0, 0, 0, "머리말 글").expect("머리말 글");
            doc
        }
        EditFixture::TwoSections => {
            let mut doc = blank();
            push_paragraphs(
                &mut doc,
                &["첫 구역 문단", "첫 구역 끝 문단", "둘째 구역 문단", "둘째 구역 끝 문단"],
            );
            doc.split_section_native(0, 2, 0).expect("구역 나누기");
            doc
        }
    }
}

/// 편집 시험 문서(hwp).
pub fn edit_fixture(kind: EditFixture) -> Vec<u8> {
    build_edit(kind).export_hwp_native().expect("hwp 내보내기")
}

/// 편집 시험 문서(hwpx). 내용과 번호는 `edit_fixture`와 같다.
pub fn edit_fixture_hwpx(kind: EditFixture) -> Vec<u8> {
    build_edit(kind).export_hwpx_native().expect("hwpx 내보내기")
}

/// 시험 폴더를 만든다(이름 고정, T8·T15가 쓴다). 쓴 파일 경로를 아래 순서로 돌려준다.
pub fn write_fixture_dir(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let four_hwp = hwp_fixture(4);
    let truncated = four_hwp[..four_hwp.len() / 2].to_vec();
    let mut drm = b"SCDSA002".to_vec();
    drm.extend_from_slice(&[0u8; 24]);
    let mut fake_zip = b"PK\x03\x04".to_vec();
    fake_zip.extend_from_slice(&[0u8; 8]);

    let files: Vec<(&str, Vec<u8>)> = vec![
        ("four-pages.hwp", four_hwp),
        ("four-pages.hwpx", hwpx_fixture(4)),
        ("long-120.hwpx", hwpx_fixture(120)),
        ("encrypted.hwpx", encrypted_hwpx_fixture()),
        ("empty.hwp", Vec::new()),
        ("garbage.hwp", b"hello".to_vec()),
        ("truncated.hwp", truncated),
        ("drm.hwp", drm),
        ("fake-zip.hwpx", fake_zip),
        ("한글 이름 문서.hwpx", hwpx_fixture(1)),
        ("edit-long.hwp", edit_fixture(EditFixture::LongParagraph)),
        ("edit-table.hwp", edit_fixture(EditFixture::Table)),
        ("edit-table.hwpx", edit_fixture_hwpx(EditFixture::Table)),
        ("edit-footnote.hwp", edit_fixture(EditFixture::Footnote)),
        ("edit-header.hwp", edit_fixture(EditFixture::HeaderFooter)),
    ];
    let mut written = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        written.push(path);
    }
    Ok(written)
}

// ---- 개체를 지키는 지우기(T2b) 시험 문서 ----

/// `object_fixture`가 문단에 붙이는 개체 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    /// 1×1 표(글자처럼 취급 아님).
    Table,
    /// 1×1 픽셀 PNG 그림(글자처럼 취급 아님).
    Picture,
}

/// 1×1 픽셀 PNG.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0A, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9C, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0D, 0x0A, 0x2D, 0xB4, 0, 0, 0, 0, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn put_picture(doc: &mut DocumentCore, para: usize, offset: usize, cell: &[(usize, usize, usize)]) {
    let r = if cell.is_empty() {
        doc.insert_picture_native(
            0, para, offset, cell, TINY_PNG, 1000, 1000, 1, 1, "png", "", None, None,
        )
    } else {
        doc.insert_picture_in_cell_native(
            0, para, offset, cell, TINY_PNG, 1000, 1000, 1, 1, "png", "", None, None,
        )
    };
    r.expect("그림 넣기");
}

/// 1쪽, 구역 0에 문단 6개. 개체(`kind`)는 모두 컨트롤 0이고 글자처럼 취급하지 않는다.
/// 개체 위치는 `Paragraph::control_text_positions()` 값이다.
/// - 문단 0: "첫 문단"(구역·단 정의 컨트롤 0·1).
/// - 문단 1: "가나다라", 개체가 글 끝(4).
/// - 문단 2: "마바사아", 개체가 글 처음(0).
/// - 문단 3: "자차카타", 개체가 글 가운데(2).
/// - 문단 4: 글 없음, 개체 하나(0).
/// - 문단 5: "파하"(개체 없음).
pub fn object_fixture(kind: ObjectKind) -> Vec<u8> {
    let mut doc = blank();
    doc.insert_text_native(0, 0, 0, "첫 문단").expect("글 넣기");
    doc.split_paragraph_native(0, 0, 4, None).expect("문단 나누기");
    for (before, after) in [("가나다라", ""), ("", "마바사아"), ("자차", "카타"), ("", "")] {
        // 끝의 빈 문단을 둘로 나눠 앞 것에 개체 문단을 만든다(뒤 것은 다음 차례의 빈 문단).
        let p = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
        doc.split_paragraph_native(0, p, 0, None).expect("문단 나누기");
        match kind {
            ObjectKind::Table => {
                // 빈 문단에 표를 만들면 표 문단 + 빈 문단이 된다. 뒤 글은 빈 문단에 넣고 합쳐
                // 표 뒤에 붙이고, 앞 글은 같은 자리의 개체 앞에 들어가는 넣기로 붙인다.
                doc.create_table_native(0, p, 0, 1, 1).expect("표 만들기");
                doc.insert_text_native(0, p + 1, 0, after).expect("뒤 글");
                doc.merge_paragraph_native(0, p + 1).expect("합치기");
                doc.insert_text_native(0, p, 0, before).expect("앞 글");
            }
            ObjectKind::Picture => {
                doc.insert_text_native(0, p, 0, &format!("{before}{after}")).expect("글 넣기");
                put_picture(&mut doc, p, before.chars().count(), &[]);
            }
        }
    }
    let last = doc.get_paragraph_count_native(0).expect("문단 수") - 1;
    doc.insert_text_native(0, last, 0, "파하").expect("글 넣기");
    doc.export_hwp_native().expect("hwp 내보내기")
}

/// `EditFixture::Table`에서 칸 문단에 개체를 붙인 문서. 최상위 문단 3개(문단 1 = 2×2 표, 컨트롤 0).
/// - 칸 0: 칸 문단 0 "칸1" + 안쪽 1×1 표가 글 끝(2, 컨트롤 0, 안쪽 칸 글 "안칸"), 칸 문단 1 빈 문단.
/// - 칸 1: "칸2", 그림이 글 처음(0).
/// - 칸 2: "칸3", 그림이 글 가운데(1).
/// - 칸 3: "칸4", 그림이 글 끝(2).
pub fn cell_object_fixture() -> Vec<u8> {
    let mut doc = build_edit(EditFixture::Table);
    doc.merge_paragraph_in_cell_by_path(0, 1, &[(0, 0, 1)]).expect("칸 문단 합치기");
    put_picture(&mut doc, 1, 0, &[(0, 1, 0)]);
    put_picture(&mut doc, 1, 1, &[(0, 2, 0)]);
    put_picture(&mut doc, 1, 2, &[(0, 3, 0)]);
    doc.export_hwp_native().expect("hwp 내보내기")
}

/// `EditFixture::Table`의 바깥 표(구역 0 문단 1, 컨트롤 0)에 캡션(문단 하나, 글 "표 제목")을 단 문서.
/// 칸·칸 문단 번호는 `EditFixture::Table`과 같다(캡션은 칸 순번에 들지 않는다). `hwpx`면 hwpx로 내보낸다.
///
/// rhwp 편집 명령에는 표 캡션 붙이기가 없어 모형에서 직접 단다(그 구역의 `raw_stream`을 비워 다시 쓰게 한다).
/// rhwp는 hwp에서 캡션 LIST_HEADER를 표 CTRL_HEADER 바로 뒤(HWPTAG_TABLE 앞)에, hwpx에서 `tbl > caption > subList`로 쓴다.
pub fn caption_table_fixture(hwpx: bool) -> Vec<u8> {
    use rhwp::model::control::Control;
    use rhwp::model::paragraph::Paragraph;
    use rhwp::model::shape::Caption;

    let mut doc = build_edit(EditFixture::Table);
    let section = &mut doc.document_mut().sections[0];
    let Some(Control::Table(table)) = section.paragraphs[1].controls.get_mut(0) else {
        panic!("문단 1 컨트롤 0이 표가 아님");
    };
    let mut para = Paragraph::new_empty_like(&table.cells[1].paragraphs[0]);
    para.insert_text_at(0, "표 제목");
    table.caption = Some(Caption { paragraphs: vec![para], ..Default::default() });
    table.common.attr |= 1 << 29;
    section.raw_stream = None;
    if hwpx {
        doc.export_hwpx_native().expect("hwpx 내보내기")
    } else {
        doc.export_hwp_native().expect("hwp 내보내기")
    }
}

// ---- 잠긴 단위가 든 시험 문서(T10b) ----

/// 구역 0 문단 1이 잠긴 1쪽 hwp(`hwp_fixture(1)`과 글이 같다).
///
/// 잠기는 까닭: 그 문단의 PARA_HEADER 몸을 옛 판 길이(22바이트, 끝의 2바이트 없음)로 줄였다. rhwp는 읽은 뒤
/// 24바이트로 다시 쓰므로 O 단위와 R0' 단위가 전체 해시로도 줄 배치를 뺀 해시로도 다르다(표본에서 본 22→24 차이).
pub fn locked_hwp_fixture() -> Vec<u8> {
    use std::io::{Cursor, Write};

    use crate::preserve::records::{cfb_streams, compressed, deflate, parse_recs, plain, units, TAG_PARA_HEADER};

    let o = hwp_fixture(1);
    let s = cfb_streams(&o).expect("시험 문서 CFB");
    let comp = compressed(&s).expect("압축 플래그");
    let sec = plain(&s, "/BodyText/Section0", comp).expect("Section0");
    let recs = parse_recs(&sec).expect("레코드");
    let u = units(&recs)[1];
    let r = recs.iter().find(|r| r.start == u.start).expect("단위 1 첫 레코드");
    assert!(r.tag == TAG_PARA_HEADER && r.end - r.body == 24, "PARA_HEADER 24바이트");
    let head = u32::from(r.tag) | (u32::from(r.level) << 10) | (22 << 20);
    let mut out = sec[..r.start].to_vec();
    out.extend_from_slice(&head.to_le_bytes());
    out.extend_from_slice(&sec[r.body..r.body + 22]);
    out.extend_from_slice(&sec[r.end..]);
    let data = if comp { deflate(&out) } else { out };
    let mut c = cfb::CompoundFile::open(Cursor::new(o)).expect("CFB 열기");
    c.create_stream("/BodyText/Section0").expect("Section0 쓰기").write_all(&data).expect("Section0 쓰기");
    c.flush().expect("CFB 쓰기");
    c.into_inner().into_inner()
}

/// 구역 0 문단 1이 잠긴 1쪽 hwpx(`hwpx_fixture(1)`과 글이 같다).
///
/// 잠기는 까닭: 그 문단의 글 조각 `<hp:t>`에 글자 스타일 참조 `charStyleIDRef="0"`을 붙였다. rhwp는 이 속성을
/// 읽지 않고 다시 쓸 때 빼므로 O 단위와 R0' 단위의 정규화 토큰열이 다르다(표본에서 본 차이).
pub fn locked_hwpx_fixture() -> Vec<u8> {
    lock_hwpx_paras(&hwpx_fixture(1), |i| i == 1)
}

/// 모든 문단이 잠긴 1쪽 hwpx. 잠기는 까닭은 `locked_hwpx_fixture`와 같다(모든 문단의 첫 `<hp:t>`).
/// 첫 고침에서 보기만(`NOT_PRESERVABLE`)으로 바뀐다.
pub fn all_locked_hwpx_fixture() -> Vec<u8> {
    lock_hwpx_paras(&hwpx_fixture(1), |_| true)
}

/// 구역 0에서 `which(문단 번호)`인 최상위 문단의 첫 `<hp:t>`에 `charStyleIDRef="0"`을 붙인다.
fn lock_hwpx_paras(o: &[u8], which: impl Fn(usize) -> bool) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};

    use crate::preserve::hwpx::{section_paths, section_prefix, top_units};

    let path = section_paths(o).expect("구역 경로").remove(0);
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip 열기");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let name = z.by_index_raw(i).expect("항목").name().expect("이름").into_owned();
        if name != path.trim_start_matches('/') {
            w.raw_copy_file(z.by_index_raw(i).expect("항목")).expect("항목 옮기기");
            continue;
        }
        let mut x = String::new();
        z.by_index(i).expect("구역").read_to_string(&mut x).expect("구역 읽기");
        let pfx = section_prefix(&x).expect("접두어");
        let open = format!("<{pfx}:t>");
        let units = top_units(&x, &pfx).expect("단위");
        // 뒤에서부터 고쳐 앞 단위의 자리가 밀리지 않게 한다.
        for (k, u) in units.iter().enumerate().rev() {
            if !which(k) {
                continue;
            }
            let at = u.start + x[u.clone()].find(&open).expect("문단의 글 조각");
            x.replace_range(at..at + open.len(), &format!("<{pfx}:t charStyleIDRef=\"0\">"));
        }
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file(name, opts).expect("구역 쓰기");
        w.write_all(x.as_bytes()).expect("구역 쓰기");
    }
    w.finish().expect("zip 쓰기").into_inner()
}

/// `object_fixture(ObjectKind::Table)`의 문단 2(글 "마바사아", 표가 글 처음)의 글자 2 자리에 각주를 더한 문서.
/// 끝에 표가 있는 문단 1의 끝(4)부터 문단 3의 글자 1까지 지우면 경계의 표를 지켜야 하는데 사이 문단에
/// 각주가 있어 고침이 거절된다(`EDIT_FAILED`, 문서 그대로. `tests/edit_body.rs`
/// `unsupported_protected_range_is_rejected_without_change`와 같은 문서).
pub fn refuse_fixture() -> Vec<u8> {
    let mut core = DocumentCore::from_bytes(&object_fixture(ObjectKind::Table)).expect("열기");
    core.insert_footnote_native(0, 2, 2).expect("각주 넣기");
    core.export_hwp_native().expect("hwp 내보내기")
}

/// 브라우저 길 시험(e2e)만 쓰는 시험 문서를 더한다(`write_fixture_dir`의 목록과 수는 그대로 둔다).
/// - `edit-objects.hwp`: `object_fixture(ObjectKind::Table)` — 표를 지키는 지우기 장면.
/// - `edit-refuse.hwp`: `refuse_fixture()` — 고침 거절 알림 장면.
/// - `edit-locked.hwp`·`edit-locked.hwpx`: 문단 1이 잠긴 문서 — 잠긴 부분 알림 장면.
/// - `edit-all-locked.hwpx`: 문단이 모두 잠긴 문서 — 첫 고침에서 보기만으로 바뀌는 장면.
pub fn write_e2e_fixtures(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let files = [
        ("edit-objects.hwp", object_fixture(ObjectKind::Table)),
        ("edit-refuse.hwp", refuse_fixture()),
        ("edit-locked.hwp", locked_hwp_fixture()),
        ("edit-locked.hwpx", locked_hwpx_fixture()),
        ("edit-all-locked.hwpx", all_locked_hwpx_fixture()),
    ];
    let mut written = Vec::with_capacity(files.len());
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        written.push(path);
    }
    Ok(written)
}
