//! 글 사이의 표지(필드, 형광펜, 각주, 표)를 글자로 적은 문단들. 문서로 만들고([`build`]), 화면의 모형([`shown`])과 hwpx 파일([`written`])을
//! 다시 같은 말로 적는다. 고친 뒤에 표지가 어디에 놓였는지를 글 한 줄로 견준다([`Trial`]). 화면과 저장본이 똑같이 틀리면 저장 검증은 알아채지
//! 못하므로 바랄 모습을 적어 둔다.
//!
//! | 적기 | 뜻 |
//! |---|---|
//! | `{L가}` | 링크. 종류는 `L` 링크, `M` 메모, `S` 값이 든 누름틀, `B` 채우지 않은 누름틀(글이 안내문), `D` 날짜, `R` 상호 참조, `C` 차례, `P` 경로, `K` 책갈피, `F` 계산식, `U` 문서 요약 |
//! | `①`, `③`, `②` | 노란 형광펜의 시작, 초록 형광펜의 시작, 끝(hwpx만) |
//! | `¹`, `ⁱ`, `▦`, `№`, `⚑` | 각주, 미주, 글자처럼 놓인 표, 쪽 번호를 새로 매기는 자리, 한 자리에 놓인 책갈피 |
//!
//! 필드는 여러 문단에 걸쳐도 된다. 되적을 때 누름틀은 모두 `S`이고, 채우지 않은 것은 안내문이 그 글이다.

use std::io::{Cursor, Read, Write};

use rhwp::model::control::{Control, FieldType};
use rhwp::model::paragraph::Paragraph;
use rhwp::DocumentCore;

use super::{paragraph_of, put_margin};
use crate::engine::DocEngine;
use crate::preserve::open_core;
use crate::protocol::{CellStep, EditCmd, TextPos};

/// 값이 든 누름틀의 안내문.
pub const GUIDE: &str = "값을 적으세요";
const SECTION: &str = "Contents/section0.xml";

/// 문단들이 놓이는 곳. 본문이 아니면 구역의 첫 문단은 "머리"이고, 문단들은 그다음 문단에 달린 그릇에 든다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Body,
    Cell,
    /// 각주. 그 첫 문단은 "주"다.
    Note,
    /// 양쪽 머리말.
    Header,
}

impl Place {
    /// `para`번 문단의 글 자리.
    pub fn at(self, para: usize, offset: usize) -> TextPos {
        let inside = |host: u32, control: u32, para: usize| {
            let cell = vec![CellStep { control, cell: 0, para: para as u32 }];
            TextPos { section: 0, para: host, offset: offset as u32, cell }
        };
        match self {
            Place::Body => TextPos { section: 0, para: para as u32, offset: offset as u32, cell: vec![] },
            Place::Cell => inside(1, 0, para),
            Place::Note => inside(1, 0, para + 1),
            // 구역 정의와 단 정의가 앞에 있다.
            Place::Header => inside(0, 2, para),
        }
    }
}

const BEGIN: u32 = 0xE000;
const END: u32 = 0xE100;
const NOTE: u32 = 0xE200;
const TABLE: u32 = 0xE300;
const ENDNOTE: u32 = 0xE400;
const RENUMBER: u32 = 0xE500;
const FLAG: u32 = 0xE600;

fn spot(base: u32, k: usize) -> char {
    char::from_u32(base + k as u32).expect("자리 글자")
}

fn is_pen(c: char) -> bool {
    matches!(c, '①' | '②' | '③')
}

/// 표지마다 자리 글자를 둔 글, 필드의 (종류, 글).
fn parse(paras: &[&str]) -> (Vec<String>, Vec<(char, String)>) {
    let (mut out, mut fields, mut open) = (Vec::new(), Vec::<(char, String)>::new(), Vec::new());
    let mut objects = 0;
    for p in paras {
        let mut text = String::new();
        let mut it = p.chars();
        while let Some(c) = it.next() {
            match c {
                '{' => {
                    text.push(spot(BEGIN, fields.len()));
                    open.push(fields.len());
                    fields.push((it.next().expect("필드의 종류"), String::new()));
                }
                '}' => text.push(spot(END, open.pop().expect("열린 필드"))),
                '¹' | 'ⁱ' | '▦' | '№' | '⚑' => {
                    let base = match c {
                        '¹' => NOTE,
                        'ⁱ' => ENDNOTE,
                        '▦' => TABLE,
                        '⚑' => FLAG,
                        _ => RENUMBER,
                    };
                    text.push(spot(base, objects));
                    objects += 1;
                }
                _ => {
                    text.push(c);
                    if !is_pen(c) {
                        open.iter().for_each(|&k: &usize| fields[k].1.push(c));
                    }
                }
            }
        }
        out.push(text);
    }
    assert!(open.is_empty(), "닫히지 않은 필드");
    (out, fields)
}

fn field_id(k: usize) -> usize {
    1_000_000_007 + k * 1000
}

fn begin_xml(k: usize, kind: char, text: &str, memo: &str) -> String {
    let command = |s: &str| {
        format!("<hp:parameters cnt=\"2\" name=\"\"><hp:integerParam name=\"Prop\">0</hp:integerParam><hp:stringParam name=\"Command\">{s}</hp:stringParam></hp:parameters>")
    };
    let (kind, name, params) = match kind {
        'M' => {
            return memo
                .replacen("id=\"1\"", &format!("id=\"{}\"", field_id(k)), 1)
                .replace(">memo1<", &format!(">memo{}<", k + 1))
                .replace("MEMO/65535/1/", &format!("MEMO/65535/{}/", k + 1))
                .replace("name=\"Number\">1<", &format!("name=\"Number\">{}<", k + 1))
        }
        'L' => ("HYPERLINK", String::new(), command(&format!("https\\://example.com/{k};1;0;0;"))),
        'D' => ("DATE", String::new(), command("$year-%m-%d")),
        'R' => ("CROSSREF", String::new(), command("?#1;0;0;0;1;")),
        'C' => ("TABLEOFCONTENTS", String::new(), command("TableOfContents:set:1:1")),
        'P' => ("PATH", String::new(), command("$F")),
        'F' => ("FORMULA", String::new(), command("=SUM(A1:A2)??%g,;;0")),
        'U' => ("SUMMERY", String::new(), command("$title")),
        'K' => ("BOOKMARK", format!("책갈피{k}"), "<hp:parameters cnt=\"1\" name=\"\"><hp:integerParam name=\"Prop\">0</hp:integerParam></hp:parameters>".into()),
        'S' | 'B' => {
            let guide = if kind == 'S' { GUIDE } else { text };
            let command = rhwp::model::control::Field::build_clickhere_command(guide, "");
            let params = format!("<hp:parameters cnt=\"3\" name=\"\"><hp:integerParam name=\"Prop\">9</hp:integerParam><hp:stringParam name=\"Command\" xml:space=\"preserve\">{command}</hp:stringParam><hp:stringParam name=\"Direction\">{guide}</hp:stringParam></hp:parameters>");
            ("CLICK_HERE", String::new(), params)
        }
        _ => panic!("모르는 필드 {kind}"),
    };
    let dirty = u8::from(text != GUIDE && !params.contains(&format!(">{text}<")));
    format!("<hp:ctrl><hp:fieldBegin id=\"{}\" type=\"{kind}\" name=\"{name}\" editable=\"0\" dirty=\"{dirty}\" zorder=\"-1\" fieldid=\"{}\">{params}</hp:fieldBegin></hp:ctrl>", field_id(k), 627_000_000 + k)
}

fn end_xml(k: usize, kind: char) -> String {
    let id = if kind == 'M' { String::new() } else { format!(" fieldid=\"{}\"", 627_000_000 + k) };
    format!("<hp:ctrl><hp:fieldEnd beginIDRef=\"{}\"{id}/></hp:ctrl>", field_id(k))
}

/// `open`이 처음 나온 곳부터 `close`까지.
fn part(x: &str, open: &str, close: &str) -> String {
    let a = x.find(open).expect("시작");
    x[a..a + x[a..].find(close).expect("끝") + close.len()].to_string()
}

/// 메모의 시작, 각주, 미주, 글자처럼 놓인 표의 XML.
fn pieces() -> [String; 4] {
    let mut d = super::blank();
    d.insert_text_native(0, 0, 0, "가나다").expect("글");
    d.insert_memo_at(0, 0, 0, 1, "홍길동", "확인").expect("메모");
    d.insert_footnote_native(0, 0, 2).expect("각주");
    d.insert_endnote_native(0, 0, 3).expect("미주");
    d.create_table_ex_native(0, 0, 3, 1, 1, true, None, None).expect("표");
    let x = section_xml(&d.export_hwpx_native().expect("내보내기"));
    let memo = format!("<hp:ctrl>{}</hp:ctrl>", part(&x, "<hp:fieldBegin", "</hp:fieldBegin>"));
    let note = format!("<hp:ctrl>{}</hp:ctrl>", part(&x, "<hp:footNote ", "</hp:footNote>"));
    let endnote = format!("<hp:ctrl>{}</hp:ctrl>", part(&x, "<hp:endNote ", "</hp:endNote>"));
    [memo, note, endnote, part(&x, "<hp:tbl ", "</hp:tbl>")]
}

/// 구역 0의 XML.
pub fn section_xml(b: &[u8]) -> String {
    let mut out = String::new();
    zip::ZipArchive::new(Cursor::new(b)).expect("zip").by_name(SECTION).expect("구역").read_to_string(&mut out).expect("읽기");
    out
}

/// 구역 0의 XML을 바꾼 파일. 다른 항목은 그대로 옮긴다.
pub fn with_section(o: &[u8], change: impl FnOnce(String) -> String) -> Vec<u8> {
    let new = change(section_xml(o));
    let mut z = zip::ZipArchive::new(Cursor::new(o)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).expect("항목");
        if f.name().expect("이름") == SECTION {
            drop(f);
            w.start_file(SECTION, zip::write::SimpleFileOptions::default()).expect("항목");
            w.write_all(new.as_bytes()).expect("쓰기");
        } else {
            w.raw_copy_file(f).expect("옮기기");
        }
    }
    w.finish().expect("닫기").into_inner()
}

/// 글만 든 문단들을 `place`에 둔 문서.
fn texts(place: Place, paras: &[String]) -> DocumentCore {
    let mut d = super::blank();
    let len = |i: usize| paras[i].chars().count();
    if place != Place::Body {
        d.insert_text_native(0, 0, 0, "머리").expect("글");
        d.split_paragraph_native(0, 0, 2, None).expect("나누기");
        d.insert_text_native(0, 1, 0, "품은 글").expect("글");
        d.split_paragraph_native(0, 1, 4, None).expect("나누기");
        d.insert_text_native(0, 2, 0, "꼬리").expect("글");
    }
    match place {
        Place::Body => {}
        Place::Cell => {
            d.delete_text_native(0, 1, 0, 4).expect("지우기");
            d.create_table_native(0, 1, 0, 1, 1).expect("표");
        }
        Place::Note => {
            d.insert_footnote_native(0, 1, 2).expect("각주");
            d.insert_text_in_footnote_native(0, 1, 0, 0, 2, "주").expect("각주 글");
            d.split_paragraph_in_footnote_native(0, 1, 0, 0, 3, None).expect("나누기");
        }
        Place::Header => put_margin(&mut d, 0, true, 0, &paras[0]),
    }
    for (i, p) in paras.iter().enumerate() {
        let before = i.checked_sub(1);
        match place {
            Place::Body => {
                before.map(|k| d.split_paragraph_native(0, k, len(k), None).expect("나누기"));
                d.insert_text_native(0, i, 0, p).expect("글");
            }
            Place::Cell => {
                before.map(|k| d.split_paragraph_in_cell_by_path(0, 1, &[(0, 0, k)], len(k), None).expect("나누기"));
                d.insert_text_in_cell_by_path(0, 1, &[(0, 0, i)], 0, p).expect("글");
            }
            Place::Note => {
                before.map(|k| d.split_paragraph_in_footnote_native(0, 1, 0, k + 1, len(k), None).expect("나누기"));
                d.insert_text_in_footnote_native(0, 1, 0, i + 1, 0, p).expect("글");
            }
            Place::Header => {
                if let Some(k) = before {
                    d.split_paragraph_in_header_footer_native(0, true, 0, k, len(k), None).expect("나누기");
                    d.insert_text_in_header_footer_native(0, true, 0, i, 0, p).expect("글");
                }
            }
        }
    }
    d
}

/// `paras`를 `place`에 둔 문서.
pub fn build(place: Place, hwpx: bool, paras: &[&str]) -> Vec<u8> {
    let (texts_, fields) = parse(paras);
    assert!(hwpx || !paras.iter().any(|p| p.contains(is_pen)), "형광펜은 hwpx만");
    let mut d = texts(place, &texts_);
    d.document_mut().sections[0].raw_stream = None;
    d.refresh_section_native(0).expect("조판");
    let [memo, note, endnote, table] = pieces();
    let o = with_section(&d.export_hwpx_native().expect("내보내기"), |mut x| {
        let mut put = |c: char, xml: &str| {
            assert_eq!(x.matches(c).count(), 1, "자리 글자");
            x = x.replace(c, &format!("</hp:t>{xml}<hp:t>"));
        };
        for (k, (kind, text)) in fields.iter().enumerate() {
            put(spot(BEGIN, k), &begin_xml(k, *kind, text, &memo));
            put(spot(END, k), &end_xml(k, *kind));
        }
        let all: String = texts_.concat();
        let mut notes = u32::from(place == Place::Note);
        let mut endnotes = 0;
        for c in all.chars() {
            let k = c as u32;
            if (NOTE..NOTE + 0x100).contains(&k) {
                notes += 1;
                put(c, &note.replacen("number=\"1\"", &format!("number=\"{notes}\""), 1));
            } else if (ENDNOTE..ENDNOTE + 0x100).contains(&k) {
                endnotes += 1;
                put(c, &endnote.replacen("number=\"1\"", &format!("number=\"{endnotes}\""), 1));
            } else if (TABLE..TABLE + 0x100).contains(&k) {
                put(c, &table.replacen("id=\"2\"", &format!("id=\"{}\"", 2_000_000_000 + k), 1));
            } else if (RENUMBER..RENUMBER + 0x100).contains(&k) {
                put(c, "<hp:ctrl><hp:newNum num=\"1\" numType=\"PAGE\"/></hp:ctrl>");
            } else if (FLAG..FLAG + 0x100).contains(&k) {
                put(c, &format!("<hp:ctrl><hp:bookmark name=\"자리{}\"/></hp:ctrl>", k - FLAG));
            }
        }
        x.replace("<hp:t></hp:t>", "")
    });
    if !hwpx {
        let mut d = DocumentCore::from_bytes(&o).expect("열기");
        d.document_mut().sections[0].raw_stream = None;
        d.refresh_section_native(0).expect("조판");
        return d.export_hwp_native().expect("hwp 내보내기");
    }
    // 빛글이 내보내는 꼴로 한 번 고르게 한다. 다른 꼴이면 문단이 잠긴다.
    let mut e = DocEngine::open(&o).expect("열기");
    e.keep_r0_for_test();
    e.ensure_base_for_test().expect("기준");
    let o = e.r0_for_test().expect("내보낸 것").to_vec();
    with_section(&o, |x| {
        x.replace('①', "<hp:markpenBegin color=\"#FFFF00\"/>")
            .replace('③', "<hp:markpenBegin color=\"#0F0\"/>")
            .replace('②', "<hp:markpenEnd/>")
            .replace("<hp:t></hp:t>", "")
    })
}

fn letter(t: FieldType) -> char {
    match t {
        FieldType::Hyperlink => 'L',
        FieldType::Memo => 'M',
        FieldType::ClickHere => 'S',
        FieldType::Date => 'D',
        FieldType::CrossRef => 'R',
        FieldType::TableOfContents => 'C',
        FieldType::Path => 'P',
        FieldType::Bookmark => 'K',
        FieldType::Formula => 'F',
        FieldType::Summary => 'U',
        _ => '?',
    }
}

/// 모형 문단 하나. 표지는 rhwp가 적는 차례로 늘어놓고, 글자의 칸(`char_offsets`)이 표지의 수와 맞지 않으면 그 자리에 `!`를 적는다.
pub fn drawn(p: &Paragraph) -> String {
    let chars: Vec<char> = p.text.chars().collect();
    let len = chars.len();
    let spots = p.control_text_positions();
    let range = |c: usize| p.field_ranges.iter().find(|r| r.control_idx == c);
    let mut pens = p.markpen_marks.iter().peekable();
    let mut out = String::new();
    let mut raw = 0;
    for i in 0..=len {
        let mut marks: Vec<String> = p.orphan_field_ends.iter().filter(|e| e.char_idx.min(len) == i).map(|_| "}".into()).collect();
        marks.extend(p.title_marks.iter().filter(|t| t.char_idx == i).map(|_| "†".into()));
        marks.extend(p.field_ranges.iter().filter(|r| r.end_char_idx == i && r.start_char_idx < i).map(|_| "}".into()));
        for (c, x) in p.controls.iter().enumerate() {
            let at = range(c).map_or_else(|| spots.get(c).copied().unwrap_or(len).min(len), |r| r.start_char_idx);
            if at == i {
                marks.push(match x {
                    Control::Field(f) => {
                        let guide = f.guide_residue.as_ref().filter(|_| range(c).is_some_and(|r| r.end_char_idx == i)).map_or("", |g| &g.text);
                        format!("{{{}{guide}", letter(f.field_type))
                    }
                    Control::Footnote(_) => "¹".into(),
                    Control::Endnote(_) => "ⁱ".into(),
                    Control::Table(_) => "▦".into(),
                    Control::NewNumber(_) => "№".into(),
                    Control::Bookmark(_) => "⚑".into(),
                    _ => String::new(),
                });
            }
            let closes = |r: &&rhwp::model::paragraph::FieldRange| r.start_char_idx == i && r.end_char_idx == i && r.control_idx + r.inner_slot_count == c;
            marks.extend(p.field_ranges.iter().filter(closes).map(|_| "}".into()));
        }
        let mut pen = |out: &mut String, upto: u32| {
            while let Some(m) = pens.next_if(|m| m.utf16_pos.map_or(m.char_idx <= i, |u| u <= upto)) {
                out.push(match m.color.as_deref() {
                    Some("#0F0") => '③',
                    Some(_) => '①',
                    None => '②',
                });
            }
        };
        for m in marks {
            pen(&mut out, raw);
            out += &m;
            raw += 8;
        }
        let next = p.char_offsets.get(i).copied().unwrap_or(p.char_count.saturating_sub(1));
        if next != raw {
            out.push('!');
            raw = next;
        }
        pen(&mut out, if i == len { u32::MAX } else { raw });
        if let Some(&c) = chars.get(i) {
            out.push(c);
            raw += if c == '\t' { 8 } else { c.len_utf16() as u32 };
        }
    }
    out
}

/// 모형에서 `n`개 문단.
pub fn shown(core: &DocumentCore, place: Place, n: usize) -> Vec<String> {
    (0..n).map(|i| drawn(paragraph_of(core, &place.at(i, 0)))).collect()
}

/// hwpx 파일에 적힌 문단들. 안쪽보다 먼저 닫힌 필드의 끝은 `}×`로 적는다.
pub fn written(b: &[u8], place: Place) -> Vec<String> {
    let x = section_xml(b);
    let list = "<hp:subList";
    let from = |open: &str| x.find(open).and_then(|i| Some(i + x[i..].find(list)? + list.len())).expect("그릇");
    let mut rest = match place {
        Place::Body => &x[..],
        Place::Cell => &x[from("<hp:tbl ")..],
        Place::Note => &x[from("<hp:footNote ")..],
        Place::Header => &x[from("<hp:header ")..],
    };
    let (mut out, mut line, mut text) = (Vec::new(), String::new(), false);
    let mut open: Vec<&str> = Vec::new();
    let id = |tag: &str, name: &str| -> Option<(usize, usize)> {
        let a = tag.find(name)? + name.len();
        Some((a, a + tag[a..].find('"')?))
    };
    while let Some(i) = rest.find('<') {
        if text {
            line += &rest[..i];
        }
        let end = i + rest[i..].find('>').expect(">") + 1;
        let tag = &rest[i..end];
        let name = tag[1..].split([' ', '>']).next().unwrap_or_default().trim_end_matches('/');
        let mut skip = None;
        match name {
            "hp:t" => text = !tag.ends_with("/>"),
            "/hp:t" => text = false,
            "/hp:p" => out.push(std::mem::take(&mut line)),
            "/hp:subList" => break,
            "hp:secPr" => skip = Some("</hp:secPr>"),
            "hp:header" => skip = Some("</hp:header>"),
            "hp:fieldEnd" => {
                line.push('}');
                let (a, b) = id(tag, "beginIDRef=\"").expect("짝");
                match open.iter().rposition(|x| *x == &tag[a..b]) {
                    Some(k) if k + 1 == open.len() => drop(open.pop()),
                    Some(k) => {
                        open.remove(k);
                        line.push('×');
                    }
                    None => line.push('×'),
                }
            }
            "hp:markpenBegin" => line.push(if tag.contains("#0F0") { '③' } else { '①' }),
            "hp:markpenEnd" => line.push('②'),
            "hp:footNote" => (line.push('¹'), skip = Some("</hp:footNote>")).0,
            "hp:endNote" => (line.push('ⁱ'), skip = Some("</hp:endNote>")).0,
            "hp:tbl" => (line.push('▦'), skip = Some("</hp:tbl>")).0,
            "hp:newNum" => line.push('№'),
            "hp:bookmark" => line.push('⚑'),
            "hp:fieldBegin" => {
                let (a, b) = id(tag, " id=\"").expect("번호");
                open.push(&tag[a..b]);
                let kind = tag.split("type=\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or_default();
                line.push('{');
                line.push(match kind {
                    "HYPERLINK" => 'L',
                    "MEMO" => 'M',
                    "CLICK_HERE" => 'S',
                    "DATE" => 'D',
                    "CROSSREF" => 'R',
                    "TABLEOFCONTENTS" => 'C',
                    "PATH" => 'P',
                    "BOOKMARK" => 'K',
                    "FORMULA" => 'F',
                    "SUMMERY" => 'U',
                    _ => '?',
                });
                skip = (!tag.ends_with("/>")).then_some("</hp:fieldBegin>");
            }
            _ => {}
        }
        rest = match skip {
            Some(close) => &rest[i + rest[i..].find(close).expect("닫는 표시") + close.len()..],
            None => &rest[end..],
        };
    }
    if place == Place::Note {
        out.remove(0);
    }
    out
}

/// 필드의 글 `B`(안내문)를 되적은 꼴(`S`)로.
pub fn plain(paras: &[&str]) -> Vec<String> {
    paras.iter().map(|p| p.replace("{B", "{S")).collect()
}

// ---- 고치고, 저장하고, 되돌리기 ----

/// 시험이 쓰는 시각.
pub const NOW: u64 = 1_800_000_000_123;

/// 제품의 저장 길: 병합, 단위 검사, 다시 열어 견주기.
pub fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|x| format!("{x:?}"))?;
    let out = snap.merged().map_err(|x| format!("{x:?}"))?;
    snap.check(&out).map_err(|x| format!("{x:?}"))?;
    Ok(out)
}

/// 문서를 고치는 한 가지 길.
pub type Way = Box<dyn Fn(&mut DocEngine) -> Result<(), String>>;

/// 명령들을 한 요청씩 하는 길.
pub fn steps(cmds: Vec<EditCmd>) -> Way {
    Box::new(move |e| cmds.iter().try_for_each(|c| e.apply(std::slice::from_ref(c), NOW).map(drop)).map_err(|x| format!("{x:?}")))
}

/// `para`번 문단의 `at`에 "새글"을 치는 길들: 한 번에, 글자마다, 조합으로, 조합을 그만두고 나서.
pub fn typings(place: Place, para: usize, at: usize) -> Vec<(&'static str, Way)> {
    let put = move |at: usize, text: &str| EditCmd::InsertText { at: place.at(para, at), text: text.into() };
    let compose = move |e: &mut DocEngine, at: usize, texts: &[&str]| {
        texts.iter().try_for_each(|t| e.compose(&place.at(para, at), t).map(drop)).map_err(|x| format!("{x:?}"))
    };
    vec![
        ("한 번에", steps(vec![put(at, "새글")])),
        ("글자마다", steps(vec![put(at, "새"), put(at + 1, "글")])),
        ("조합", Box::new(move |e| {
            compose(e, at, &["ㅅ", "사", "새"])?;
            steps(vec![put(at, "새")])(e)?;
            compose(e, at + 1, &["ㄱ", "그", "글"])?;
            steps(vec![put(at + 1, "글")])(e)
        })),
        ("조합하다 그만두고", Box::new(move |e| {
            compose(e, at, &["ㅅ", "사", "새", ""])?;
            steps(vec![put(at, "새글")])(e)
        })),
    ]
}

/// 문서 하나를 고쳐 보는 일.
#[derive(Clone, Copy)]
pub struct Trial<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
    pub place: Place,
    pub hwpx: bool,
    /// 고친 뒤의 문단들.
    pub want: &'a [&'a str],
}

impl Trial<'_> {
    /// `edit`를 한 뒤의 화면·저장본·파일이 `want`인가, 이어서 다른 문단을 고쳐도 저장되는가, 모두 되돌린 저장본이 받은 바이트인가, 그 뒤 다른 문단만
    /// 고친 저장본이 받은 것과 같은가. 어긋난 것을 적어 준다. 비운 누름틀의 안내문은 저장본에만 적히므로 빼고 견준다.
    pub fn run(self, edit: impl FnOnce(&mut DocEngine) -> Result<(), String>) -> Vec<String> {
        let mut bad = Vec::new();
        let tag = format!("{} {:?} {}", self.name, self.place, if self.hwpx { "hwpx" } else { "hwp" });
        let mut e = DocEngine::open(self.bytes).expect("열기");
        let was = shown(e.core_for_test(), self.place, count(e.core_for_test(), self.place));
        if let Err(x) = edit(&mut e) {
            return vec![format!("{tag} 고치기: {x}")];
        }
        let want: Vec<String> = self.want.iter().map(|p| p.to_string()).collect();
        self.see(&mut bad, &format!("{tag} 고친 뒤"), &mut e, &want);
        let other = |e: &mut DocEngine| {
            let (at, text) = (self.away(e.core_for_test()), "딴 ".into());
            e.apply(&[EditCmd::InsertText { at, text }], NOW).map(drop).expect("다른 문단");
        };
        other(&mut e);
        if let Err(x) = save(&mut e) {
            bad.push(format!("{tag} 다른 문단도 고친 저장: {x}"));
        }
        while e.undo(NOW).expect("되돌리기").is_some() {}
        if !save(&mut e).is_ok_and(|x| x == self.bytes) {
            bad.push(format!("{tag} 되돌린 저장본이 받은 것과 다름: {:?}", shown(e.core_for_test(), self.place, was.len())));
        }
        other(&mut e);
        let mut rest = was;
        if self.place == Place::Body {
            rest.pop();
        }
        self.see(&mut bad, &format!("{tag} 되돌리고 다른 문단만 고친 뒤"), &mut e, &rest);
        bad
    }

    /// 시험하는 문단이 아닌 곳: 본문의 마지막 문단.
    fn away(&self, core: &DocumentCore) -> TextPos {
        Place::Body.at(core.document().sections[0].paragraphs.len() - 1, 0)
    }

    fn see(&self, bad: &mut Vec<String>, tag: &str, e: &mut DocEngine, want: &[String]) {
        let bare = |v: Vec<String>| v.into_iter().map(|p| p.replace(GUIDE, "")).collect::<Vec<_>>();
        let want = bare(want.to_vec());
        let now = bare(shown(e.core_for_test(), self.place, want.len()));
        // 비운 틀에 접힌 형광펜은 저장본에서 틀 바로 뒤에 선다.
        if now.iter().map(|p| p.replace("{S①②}", "{S}①②")).ne(want.iter().cloned()) {
            bad.push(format!("{tag} 화면: {now:?}"));
        }
        match save(e) {
            Err(x) => bad.push(format!("{tag} 저장: {x}")),
            Ok(x) => {
                let again = bare(shown(&open_core(&x).expect("다시 열기"), self.place, want.len()));
                if again != want {
                    bad.push(format!("{tag} 저장본: {again:?}"));
                }
                if self.hwpx && bare(written(&x, self.place))[..want.len()] != want {
                    bad.push(format!("{tag} 파일: {:?}", written(&x, self.place)));
                }
            }
        }
    }
}

/// `place`의 문단 수.
fn count(core: &DocumentCore, place: Place) -> usize {
    let p = &core.document().sections[0].paragraphs;
    match (place, p.get(1).and_then(|p| p.controls.first()), p[0].controls.get(2)) {
        (Place::Body, ..) => p.len(),
        (Place::Cell, Some(Control::Table(t)), _) => t.cells[0].paragraphs.len(),
        (Place::Note, Some(Control::Footnote(n)), _) => n.paragraphs.len() - 1,
        (Place::Header, _, Some(Control::Header(h))) => h.paragraphs.len(),
        _ => panic!("그릇이 없음"),
    }
}
