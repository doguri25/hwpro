//! 한컴 한글 확인 꾸러미(누름틀 비우기): 값이 든 틀을 비워 저장한 hwp와 hwpx를 두 벌씩 낸다. 다른 것은 안내문을 담은 문단의 줄 배치뿐이다.
//!
//! `cargo run -p bitgeul-core --features testkit --example slot_hancom -- <out_dir>`
//!
//! - `누름틀-비움`: 제품이 저장하는 꼴. 줄 배치를 뺐다(한/글이 스스로 나눈다).
//! - `누름틀-비움-줄 남김`: 안내문이 없는 글로 잰 줄 하나를 남겼다. 한/글이 이 줄을 믿으면 안내문이 한 줄에 겹친다.
//!
//! 남의 문서는 쓰지 않는다(testkit이 만든 문서뿐). 본문과 표 칸에 안내문이 긴 틀이 하나씩 있다. 파일마다 줄 수가 적은 대로인지,
//! 안내문이 글로 들었는지, 다시 열리는지 보고, 어긋나면 파일을 쓰지 않고 0이 아닌 코드로 끝난다.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::preserve::records::{cfb_streams, compressed, parse_recs, plain, TAG_PARA_HEADER, TAG_PARA_TEXT};
use bitgeul_core::protocol::{CellStep, EditCmd, TextPos};
use bitgeul_core::testkit::{edit_fixture, EditFixture};
use rhwp::model::control::Control;
use rhwp::model::paragraph::Paragraph;

const GUIDE: &str = "이 칸에는 신청하는 까닭과 바라는 점을 자세히 적습니다. 적을 것이 많으면 다른 종이에 이어 적고, 사진이나 자료가 있으면 뒤에 붙입니다. ";
const VALUE: &str = "교장 홍길동";

fn at(p: &TextPos, offset: usize) -> TextPos {
    TextPos { offset: offset as u32, ..p.clone() }
}

fn save(e: &mut DocEngine) -> Result<Vec<u8>, String> {
    let snap = e.export_for_save().map_err(|e| format!("내보내기: {e:?}"))?;
    let out = snap.merged().map_err(|e| format!("병합: {e}"))?;
    snap.check(&out).map_err(|e| format!("검증: {e}"))?;
    Ok(out)
}

fn open(o: &[u8]) -> Result<DocEngine, String> {
    DocEngine::open(o).map_err(|e| format!("열기: {e:?}"))
}

/// 한/글이 쓴 문서처럼 줄 배치에서 "rhwp가 잰 줄" 표지를 뗀다. 표지가 있으면 rhwp가 hwpx에 줄 배치를 적지 않는다.
fn as_stored(p: &mut Paragraph) {
    p.line_segs.iter_mut().for_each(|l| l.tag &= !(1 << 31));
    for c in &mut p.controls {
        if let Control::Table(t) = c {
            t.cells.iter_mut().flat_map(|c| &mut c.paragraphs).for_each(as_stored);
        }
    }
}

/// 본문 문단과 칸에 값이 든 틀이 있는 문서와 그 자리들, 틀 앞글의 길이.
fn given(guide: &str, hwpx: bool) -> Result<(Vec<u8>, [TextPos; 2], usize), String> {
    let mut e = open(&edit_fixture(EditFixture::Table))?;
    let cell = TextPos { section: 0, para: 1, offset: 0, cell: vec![CellStep { control: 0, cell: 1, para: 0 }] };
    let places = [TextPos { section: 0, para: 2, offset: 0, cell: vec![] }, cell];
    let core = e.core_mut_for_test();
    let start = "까닭: ".chars().count();
    for (p, name) in places.iter().zip(["본문", "칸"]) {
        let (para, path) = (p.para as usize, p.cell.iter().map(|c| (c.control as usize, c.cell as usize, c.para as usize)).collect::<Vec<_>>());
        let done = match path.is_empty() {
            true => core
                .insert_text_native(0, para, 0, "까닭: ")
                .and_then(|_| core.insert_click_here_field_at(0, para, start, guide, "", name, true)),
            false => core
                .insert_text_in_cell_by_path(0, para, &path, 0, "까닭: ")
                .and_then(|_| core.insert_click_here_field_at_by_path(0, para, &path, start, guide, "", name, true)),
        };
        done.map_err(|e| format!("틀 만들기: {e:?}"))?;
    }
    for s in &mut core.document_mut().sections {
        s.raw_stream = None;
        s.paragraphs.iter_mut().for_each(as_stored);
    }
    core.document_mut().extra_streams.retain(|(n, _)| n != "/RhwpLineSegTags");
    let out = if hwpx { core.export_hwpx_native() } else { core.export_hwp_native() };
    let mut e = open(&out.map_err(|e| format!("내보내기: {e:?}"))?)?;
    for p in &places {
        e.apply(&[EditCmd::InsertText { at: at(p, start), text: VALUE.into() }], 0).map_err(|e| format!("채우기: {e:?}"))?;
    }
    Ok((save(&mut e)?, places, start))
}

/// hwpx에서 안내문이 글로 든 문단들의 줄 수.
fn hwpx_lines_of_guides(o: &[u8], guide: &str) -> Result<Vec<u16>, String> {
    let mut xml = String::new();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(o)).map_err(|e| format!("zip: {e}"))?;
    z.by_name("Contents/section0.xml").map_err(|e| format!("구역: {e}"))?.read_to_string(&mut xml).map_err(|e| format!("구역: {e}"))?;
    let (mut open, mut out) = (Vec::new(), Vec::new());
    for tag in xml.split('<') {
        match open.last_mut() {
            _ if tag.starts_with("hp:p ") => open.push((false, 0)),
            Some((holds, lines)) if tag.starts_with("/hp:p>") => {
                out.extend(holds.then_some(*lines));
                open.pop();
            }
            Some(p) if tag.starts_with("hp:t") => p.0 |= tag.contains(guide.trim_end()),
            Some(p) if tag.starts_with("hp:lineseg ") => p.1 += 1,
            _ => {}
        }
    }
    Ok(out)
}

/// 안내문이 글로 든 문단들의 줄 수.
fn lines_of_guides(o: &[u8], guide: &str) -> Result<Vec<u16>, String> {
    let bad = |what: &str| format!("구역을 읽지 못함: {what}");
    let streams = cfb_streams(o).map_err(|_| bad("CFB"))?;
    let comp = compressed(&streams).map_err(|_| bad("압축"))?;
    let sec = plain(&streams, "/BodyText/Section0", comp).map_err(|_| bad("구역"))?;
    let (mut lines, mut out) = (0, Vec::new());
    for r in parse_recs(&sec).map_err(|_| bad("레코드"))? {
        let body = &sec[r.body..r.end];
        match r.tag {
            TAG_PARA_HEADER => lines = u16::from_le_bytes([body[16], body[17]]),
            TAG_PARA_TEXT => {
                let text: Vec<u16> = body.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                if String::from_utf16_lossy(&text).contains(guide) {
                    out.push(lines);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn make() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let guide = GUIDE.repeat(3);
    let (hwp, hwpx) = (given(&guide, false)?, given(&guide, true)?);
    let mut files = Vec::new();
    for (name, (received, places, start), keep, want) in [
        ("누름틀-비움.hwp", &hwp, false, [0, 0]),
        ("누름틀-비움-줄 남김.hwp", &hwp, true, [1, 1]),
        ("누름틀-비움.hwpx", &hwpx, false, [0, 0]),
        ("누름틀-비움-줄 남김.hwpx", &hwpx, true, [1, 1]),
    ] {
        let mut e = open(received)?;
        e.keep_guide_lines_for_test(keep);
        for p in places {
            let cmd = EditCmd::DeleteRange { from: at(p, *start), to: at(p, start + VALUE.chars().count()) };
            e.apply(&[cmd], 0).map_err(|e| format!("비우기: {e:?}"))?;
        }
        let saved = save(&mut e)?;
        let lines = if name.ends_with('x') { hwpx_lines_of_guides(&saved, &guide)? } else { lines_of_guides(&saved, &guide)? };
        if lines != want {
            return Err(format!("{name}: 안내문이 든 문단의 줄 수가 {lines:?}"));
        }
        open(&saved)?;
        files.push((name, saved));
    }
    Ok(files)
}

fn main() -> ExitCode {
    let Some(out) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("쓰는 법: slot_hancom <내보낼 폴더>");
        return ExitCode::from(2);
    };
    let written = make().and_then(|files| {
        std::fs::create_dir_all(&out).map_err(|e| format!("폴더: {e}"))?;
        for (name, bytes) in &files {
            std::fs::write(out.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
            println!("{name}: {}바이트", bytes.len());
        }
        Ok(())
    });
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("실패: {e}");
            ExitCode::FAILURE
        }
    }
}
