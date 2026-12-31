//! 줄 배치를 하나도 받지 않은 문서(odt, 마크다운, 줄 정보 없는 hwpx)를 여러 번 고쳐도 쪽과 줄이 저장본을 새로 연 것과 같은지.
//! 아래를 고친 뒤 위에서 엔터를 치면 뒤의 글이 까닭 없이 다음 쪽으로 넘어갔다.
//! `cargo test -p bitgeul-core --all-features --test fresh_lines` (판 수 `LINES_ROUNDS`, 첫 씨앗 `LINES_SEED`)

mod odt_kit;

use bitgeul_core::engine::DocEngine;
use bitgeul_core::protocol::{CharProps, DocFormat, EditCmd, ErrorCode, Placement, TableRef};
use bitgeul_core::testkit::{hwp_fixture, hwpx_fixture, make_odt, png_bytes};
use odt_kit::{at, cell, lens, moved, rows, unlined, Bench, Rng};
use rhwp::model::control::Control;

const WORDS: [&str; 8] = ["첫째 문단", "둘째 문단", "셋째 문단", "넷째 문단", "다섯째 문단", "여섯째 문단", "일곱째 문단", "여덟째 문단"];

/// 짧은 문단 여덟 개짜리 문서들(모두 한 쪽).
fn docs() -> Vec<(&'static str, Vec<u8>)> {
    let b = Bench::new("새.hwpx", &hwpx_fixture(1));
    while b.now(|e| lens(e).len()) > 1 {
        let to = b.now(|e| lens(e)[1]);
        b.run(EditCmd::DeleteRange { from: at(0, 0), to: at(1, to) });
    }
    for (i, w) in WORDS.iter().enumerate() {
        b.run(EditCmd::InsertText { at: at(i, 0), text: (*w).into() });
        if i + 1 < WORDS.len() {
            b.run(EditCmd::SplitParagraph { at: at(i, w.chars().count()) });
        }
    }
    b.again(|_| ());
    let hwpx = unlined(&std::fs::read(&b.path).unwrap());
    vec![("글.odt", make_odt(&WORDS)), ("글.md", (WORDS.join("\n\n") + "\n").into_bytes()), ("글.hwpx", hwpx)]
}

/// 여러 쪽짜리.
fn long_docs() -> Vec<(&'static str, Vec<u8>)> {
    let paras: Vec<String> = (0..70).map(|i| format!("{}{}", WORDS[i % 8], " 그 뒤를 이어 쓴 글이다.".repeat(i * 7 % 9))).collect();
    let b = Bench::new("글.odt", &make_odt(&[""]));
    let hwpx = b.m.new_doc(DocFormat::Hwpx).unwrap().doc_id;
    b.m.wait_settled(&hwpx, std::time::Duration::from_secs(60)).unwrap();
    b.m.edit(&hwpx, paras.iter().enumerate().flat_map(|(i, w)| [EditCmd::SplitParagraph { at: at(i, 0) }, EditCmd::InsertText { at: at(i, 0), text: w.clone() }]).collect()).unwrap();
    let path = b.path.with_file_name("긴글.hwpx");
    b.m.save_as(&hwpx, &path).unwrap();
    let names: Vec<&str> = paras.iter().map(String::as_str).collect();
    vec![("긴글.odt", make_odt(&names)), ("긴글.md", (paras.join("\n\n") + "\n").into_bytes()), ("긴글.hwpx", unlined(&std::fs::read(&path).unwrap()))]
}

fn picture(b: &Bench, para: usize, offset: usize, placement: Placement) -> EditCmd {
    let name = b.m.put_picture_bytes(&b.id, png_bytes(100, 100)).unwrap().name;
    EditCmd::InsertPicture { at: at(para, offset), name, width: None, height: None, placement }
}

/// 문단 `a` 끝에서 하나 고치고 `b` 끝에서 엔터를 친다: 어디서 치든 한 쪽 그대로다.
#[test]
fn enter_above_an_edit_keeps_the_rest_on_the_page() {
    for (name, bytes) in &docs() {
        for what in ["엔터", "표", "그림"] {
            let (mut all, mut bad) = (0, Vec::new());
            for a in 1..8 {
                for above in 0..8 {
                    let b = Bench::new(name, bytes);
                    let end = |k: usize| b.now(move |e| lens(e)[k]);
                    let first = match what {
                        "엔터" => EditCmd::SplitParagraph { at: at(a, end(a)) },
                        "표" => EditCmd::TableCreate { at: at(a, end(a)), rows: 2, cols: 3 },
                        _ => picture(&b, a, end(a), Placement::Inline),
                    };
                    b.run(first);
                    let e = end(above);
                    if b.m.edit(&b.id, vec![EditCmd::SplitParagraph { at: at(above, e) }]).is_err() {
                        continue;
                    }
                    all += 1;
                    if b.now(|e| e.page_count()) != 1 {
                        bad.push((a, above));
                    }
                }
            }
            assert!(bad.is_empty(), "{name} {what} 뒤 엔터: {all}가지 가운데 {}가지에서 쪽이 갈렸다 {bad:?}", bad.len());
        }
    }
}

/// 글을 고치고 나누고 합치고 표와 그림을 넣고 되돌리는 일을 섞어도 쪽과 줄이 저장본을 새로 연 것과 같고, 모두 되돌리면 받은 바이트다.
///
/// 빈 문단은 마크다운에 적을 데가 없으므로 그런 때의 마크다운은 견주지 않는다. odt의 글자 크기와 칸은 `odt_look.rs`와 `odt_whole.rs`가 본다.
#[test]
fn mixed_edits_look_like_the_saved_file() {
    let get = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    let start = get("LINES_SEED").unwrap_or(1);
    let mut bad = Vec::new();
    let mut seen = 0;
    for (name, bytes) in &docs().into_iter().chain(long_docs()).collect::<Vec<_>>() {
        for seed in start..start + get("LINES_ROUNDS").unwrap_or(4) {
            let b = Bench::new(name, bytes);
            let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (seed * 7919));
            let mut log = Vec::new();
            for _ in 0..10 {
                let len = b.now(lens);
                let k = rng.below(len.len());
                let o = rng.below(len[k] + 1);
                let far = (k + 1 + rng.below(2)).min(len.len() - 1);
                let text = ["가".to_string(), "새 글이다 ".into(), "길게 이어지는 글이라 줄이 바뀐다. ".repeat(4)][rng.below(3)].clone();
                let cmd = match rng.below(if name.ends_with("hwpx") { 18 } else { 14 }) {
                    0..=3 => EditCmd::SplitParagraph { at: at(k, if rng.below(2) == 0 { len[k] } else { o }) },
                    4 | 5 => EditCmd::InsertText { at: at(k, o), text },
                    6 => EditCmd::JoinWithPrevious { at: at(k.max(1), 0) },
                    7 => EditCmd::DeleteRange { from: at(k, o), to: at(far, if far == k { len[k] } else { rng.below(len[far] + 1) }) },
                    8 => EditCmd::TableCreate { at: at(k, o), rows: 1 + rng.below(2) as u16, cols: 2 },
                    9 => picture(&b, k, o, Placement::Inline),
                    10 => picture(&b, k, o, Placement::Wrap),
                    11 => EditCmd::PageBreak { at: at(k, 0), on: rng.below(3) > 0 },
                    12 | 13 => {
                        b.m.undo(&b.id).unwrap();
                        EditCmd::InsertText { at: at(0, 0), text: "가".into() }
                    }
                    14 | 15 => EditCmd::FormatChars { start: at(0, 0), end: at(far, len[far]), props: CharProps { size: Some([900, 1400][rng.below(2)]), ..CharProps::default() } },
                    _ => {
                        let Some(t) = b.now(tables).first().copied() else { continue };
                        match rng.below(3) {
                            0 => EditCmd::SplitParagraph { at: cell(t, 0, 0, 0) },
                            _ => EditCmd::InsertText { at: cell(t, 0, 0, 0), text },
                        }
                    }
                };
                match b.m.edit(&b.id, vec![cmd.clone()]) {
                    Ok(_) => log.push(format!("{cmd:?}")),
                    Err(ErrorCode::BadPosition | ErrorCode::OdtEditUnsupported | ErrorCode::MdEditUnsupported | ErrorCode::PartLocked | ErrorCode::BadArgs | ErrorCode::NotEditable) => continue,
                    Err(e) => panic!("{name} {seed} {e:?}\n{}\n{cmd:?}", log.join("\n")),
                }
                if name.ends_with("md") && b.now(holds_empty) {
                    continue;
                }
                seen += 1;
                if let Some(why) = moved(&b.now(rows), &b.again(rows)) {
                    bad.push(format!("{name} 씨앗 {seed} {}째: {why}\n  {}", log.len(), log.join("\n  ")));
                    break;
                }
            }
            b.back();
        }
    }
    println!("{seen}번 고쳐 보았다");
    assert!(bad.is_empty(), "{seen}번 가운데 {}번 어긋났다\n{}", bad.len(), bad.join("\n"));
}

/// 표 둘레와 칸의 잰 줄을 비우는 것은 원문을 따로 두는 문서(odt와 마크다운)뿐이다. 줄 정보 없는 hwpx에서는 잰 줄이 그대로 남아, 표를 넣고 지운 뒤에도
/// 앞뒤 문단의 줄 자리가 이어진다.
#[test]
fn only_built_documents_drop_the_lines_around_a_table() {
    for (name, bytes) in docs().iter().filter(|(n, _)| n.ends_with("hwpx")) {
        let b = Bench::new(name, bytes);
        b.run(EditCmd::SplitParagraph { at: at(2, 5) });
        b.run(EditCmd::TableCreate { at: at(3, 0), rows: 3, cols: 2 });
        let host = b.now(|e| tables(e)[0]);
        for c in 0..6 {
            b.run(EditCmd::InsertText { at: cell(host, c, 0, 0), text: "칸".into() });
        }
        b.run(EditCmd::TableInsertRow { table: TableRef { section: 0, para: host as u32, cell: vec![], control: 0 }, row: 0, below: true });
        let (above, cells) = b.now(move |e| {
            let paras = &e.core_for_test().document().sections[0].paragraphs;
            let Control::Table(t) = &paras[host].controls[0] else { panic!("표가 없다") };
            let lined = t.cells.iter().filter(|c| !c.paragraphs[0].text.is_empty() && !c.paragraphs[0].line_segs.is_empty()).count();
            (paras[host - 1].line_segs.len(), lined)
        });
        assert_eq!((above, cells), (1, 6));
    }
}

/// 줄 배치를 받은 보통 문서는 위의 고침이 건드리지 않는다: 같은 일을 섞어도 쪽 수가 저장본을 새로 연 것과 같고, 되돌리면 받은 바이트다.
/// `LINES_HASH`를 켜면 걸음마다 저장된 바이트의 지문을 적는다(고침 앞뒤의 저장본을 견줄 때).
#[test]
fn documents_with_lines_stay_as_they_were() {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let hash = std::env::var("LINES_HASH").is_ok();
    let rounds = std::env::var("LINES_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let mut bad = Vec::new();
    let mut seen = 0;
    for (name, bytes) in [("줄.hwpx", hwpx_fixture(5)), ("줄.hwp", hwp_fixture(5))] {
        for seed in 1..=rounds {
            let b = Bench::new(name, &bytes);
            assert!(b.now(|e| e.core_for_test().document().sections[0].paragraphs.iter().any(|p| !p.line_segs.is_empty())), "{name}");
            let mut rng = Rng(0x51ed_270b ^ (seed * 104_729));
            let mut log = Vec::new();
            for _ in 0..10 {
                let len = b.now(lens);
                let k = rng.below(len.len());
                let o = rng.below(len[k] + 1);
                let cmd = match rng.below(9) {
                    0..=2 => EditCmd::SplitParagraph { at: at(k, o) },
                    3 | 4 => EditCmd::InsertText { at: at(k, o), text: ["가", "새 글이다. 줄이 바뀔 만큼 이어서 적는다. "][rng.below(2)].into() },
                    5 => EditCmd::JoinWithPrevious { at: at(k.max(1), 0) },
                    6 => EditCmd::TableCreate { at: at(k, o), rows: 2, cols: 2 },
                    7 => picture(&b, k, o, Placement::Inline),
                    _ => picture(&b, k, o, Placement::Wrap),
                };
                match b.m.edit(&b.id, vec![cmd.clone()]) {
                    Ok(_) => log.push(format!("{cmd:?}")),
                    Err(ErrorCode::BadPosition | ErrorCode::PartLocked | ErrorCode::BadArgs | ErrorCode::NotEditable) => continue,
                    Err(e) => panic!("{name} {seed} {e:?}\n{}\n{cmd:?}", log.join("\n")),
                }
                seen += 1;
                let (now, then) = (b.now(rows), b.again(rows));
                if hash {
                    let mut h = DefaultHasher::new();
                    std::fs::read(&b.path).unwrap().hash(&mut h);
                    format!("{now:?}").hash(&mut h);
                    println!("지문 {name} {seed} {} {:016x} {:?}", log.len(), h.finish(), moved(&now, &then));
                }
                if now.len() != then.len() {
                    bad.push(format!("{name} 씨앗 {seed} {}째: 쪽 수 화면 {} 저장본 {}\n  {}", log.len(), now.len(), then.len(), log.join("\n  ")));
                    break;
                }
            }
            b.back();
        }
    }
    println!("{seen}번 고쳐 보았다");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 표를 품은 본문 문단들.
fn tables(e: &mut DocEngine) -> Vec<usize> {
    let paras = &e.core_for_test().document().sections[0].paragraphs;
    (0..paras.len()).filter(|i| paras[*i].controls.iter().any(|c| matches!(c, Control::Table(_)))).collect()
}

fn holds_empty(e: &mut DocEngine) -> bool {
    e.core_for_test().document().sections[0].paragraphs.iter().any(|p| p.text.is_empty() && p.controls.is_empty())
}
