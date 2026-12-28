//! 받은 공문의 기한(`doc_dues`, `/공문`). 읽기만 하며 문서를 바꾸지 않고, 키도 통신도 쓰지 않는다.
//! `cargo test -p bitgeul-core --all-features --test brief`
#![cfg(feature = "testkit")]

use std::time::Duration;

use bitgeul_core::commands::{dispatch, Core};
use bitgeul_core::engine::{check_document_for_test, dues_for_test, DocEngine};
use bitgeul_core::preserve::{merge, verify, verify_units, PreserveOptions};
use bitgeul_core::protocol::{CellStep, DocDues, EditCmd, ErrorCode, TextPos};
use bitgeul_core::testkit::{brief_fixture, due_case_fixture, make_odt, make_odt_with_styles, view_only_brief_fixture};
use serde_json::json;

fn body(para: u32, offset: u32) -> TextPos {
    TextPos { section: 0, para, offset, cell: vec![] }
}

fn save(e: &mut DocEngine) -> Vec<u8> {
    let snap = e.export_for_save().expect("내보내기");
    let (out, _) = merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).expect("병합");
    verify_units(&snap.base, &out, &snap.r1, &snap.journal).expect("단위 검사");
    verify(&out, &snap.r1, &snap.text, &snap.pictures, &snap.shapes).expect("검증");
    out
}

/// (날짜 글, 둘째 줄, 기간, 처음 자리의 문단과 칸)
fn rows(d: &DocDues) -> Vec<(&str, &str, bool, u32, Option<u32>)> {
    d.dues.iter().map(|x| (x.text.as_str(), x.label.as_str(), x.span, x.start.para, x.start.cell.first().map(|c| c.cell))).collect()
}

const WANT: [(&str, &str, bool, u32, Option<u32>); 3] = [
    ("2026. 12. 5.(토) 18:00", "1. 아래 자료를 2026. 12. 5.(토) 18:00까지 제출해 주시기 바랍니다.", false, 2, None),
    ("12. 1.(화) ~ 12. 9.(수)", "2. 신청 기간: 12. 1.(화) ~ 12. 9.(수)", true, 3, None),
    ("12월 11일", "제출 기한", false, 5, Some(1)),
];

#[test]
fn dues_come_in_order_with_their_place_and_follow_edits() {
    for hwpx in [false, true] {
        let o = brief_fixture(hwpx);
        let mut e = DocEngine::open(&o).expect("열기");
        let got = e.dues().expect("기한");
        assert_eq!(rows(&got), WANT, "hwpx={hwpx}");
        // 머리말과 각주의 글 문단은 살피지 않고 센다.
        assert_eq!((got.total, got.revision, got.outside), (3, 0, 2), "hwpx={hwpx}");
        let start = got.dues[2].start.clone();
        assert_eq!((got.dues[2].end.offset, &start.cell), (7, &vec![CellStep { control: 0, cell: 1, para: 0 }]));
        assert!(e.caret_at(&start, None).expect("커서").is_some(), "커서가 갈 수 있는 자리");
        e.apply(&[EditCmd::InsertText { at: body(2, 0), text: "○ ".into() }], 0).expect("넣기");
        let again = e.dues().expect("기한");
        assert_eq!((again.revision, again.dues[0].start.offset), (1, got.dues[0].start.offset + 2), "hwpx={hwpx}");
        e.undo(0).unwrap();
        assert!(save(&mut e) == o, "hwpx={hwpx}: 되돌린 저장본");
    }
}

/// 부르기 앞뒤로 수정 번호, 되돌리기 줄, 저장 바이트가 같다.
#[test]
fn asking_changes_nothing() {
    for hwpx in [false, true] {
        let o = brief_fixture(hwpx);
        let mut e = DocEngine::open(&o).expect("열기");
        e.dues().expect("기한");
        e.dues().expect("기한");
        assert_eq!(e.revision(), 0);
        assert!(e.undo(0).unwrap().is_none(), "hwpx={hwpx}");
        assert!(save(&mut e) == o, "hwpx={hwpx}");
    }
}

fn open_in(core: &Core, name: &str) -> String {
    let sum = dispatch(core, "doc_open_path", json!({ "path": name })).unwrap();
    let id = sum["docId"].as_str().unwrap().to_string();
    core.docs.wait_settled(&id, Duration::from_secs(20)).unwrap();
    id
}

fn ask(core: &Core, id: &str) -> DocDues {
    serde_json::from_value(dispatch(core, "doc_dues", json!({ "docId": id })).unwrap()).unwrap()
}

/// 보기만 되는 문서에서도 답이 오고 파일은 그대로다. `/ai 끄기`인 문서도 같다.
#[test]
fn view_only_and_ai_off_documents_answer_too() {
    let dir = tempfile::tempdir().unwrap();
    let files = [("v.hwpx", view_only_brief_fixture()), ("a.hwp", brief_fixture(false))];
    for (name, bytes) in &files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let view = open_in(&core, "v.hwpx");
    // 답을 주는 것만으로는 병합 기준을 만들지 않으므로, 검사를 불러 보기만으로 바뀐 것을 확인한다.
    let want = [("12월 5일", "12월 5일까지 냅니다.", false, 0, None)];
    assert_eq!(rows(&ask(&core, &view)), want);
    dispatch(&core, "doc_check", json!({ "docId": view })).unwrap();
    assert_eq!(rows(&ask(&core, &view)), want);
    let state = dispatch(&core, "doc_list", json!(null)).unwrap();
    assert_eq!(state[0]["status"]["editable"]["editable"], json!(false), "{state}");
    let off = open_in(&core, "a.hwp");
    dispatch(&core, "ai_doc", json!({ "docId": off, "off": true })).unwrap();
    assert_eq!(rows(&ask(&core, &off)), WANT);
    for (name, bytes) in &files {
        assert!(std::fs::read(dir.path().join(name)).unwrap() == *bytes, "{name}");
    }
    assert_eq!(dispatch(&core, "doc_dues", json!({})).unwrap_err().code, ErrorCode::BadArgs);
    assert!(dispatch(&core, "doc_dues", json!({ "docId": "d999" })).is_err());
}

#[test]
fn markdown_and_odt_are_read_too() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "# 안내\n\n12월 5일까지 냅니다.\n\n- 제출기한: 12. 7.\n").unwrap();
    std::fs::write(dir.path().join("a.odt"), make_odt(&["안내", "12월 5일까지 냅니다."])).unwrap();
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let md = ask(&core, &open_in(&core, "a.md"));
    assert_eq!(md.dues.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["12월 5일", "12. 7."]);
    let odt = ask(&core, &open_in(&core, "a.odt"));
    assert_eq!(odt.dues.iter().map(|d| (d.text.as_str(), d.start.para)).collect::<Vec<_>>(), [("12월 5일", 1)]);
}

/// 답은 200곳까지이고 `total`은 실제 수다.
#[test]
fn answers_stop_at_two_hundred() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "12월 5일까지\n\n".repeat(230)).unwrap();
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let got = ask(&core, &open_in(&core, "a.md"));
    assert_eq!((got.dues.len(), got.total), (200, 230));
}

/// 표본에서 재기: `BITGEUL_SAMPLES=<폴더> cargo test --test brief -- --ignored samples --nocapture`.
/// 찍는 것은 수와 시간뿐이다. `BITGEUL_DUMP`를 주면 눈으로 볼 찾은 곳을 그 파일(저장소 밖)에 적는다. 볼 뒤 지운다.
#[test]
#[ignore = "표본 측정: BITGEUL_SAMPLES가 있을 때 --ignored로 돌린다"]
fn samples() {
    use std::hash::{Hash, Hasher};
    let Some(root) = std::env::var_os("BITGEUL_SAMPLES") else { return };
    let mut dirs = vec![std::path::PathBuf::from(root)];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(dir).expect("표본 폴더").flatten() {
            if e.path().is_dir() {
                dirs.push(e.path());
            } else {
                files.push(e.path());
            }
        }
    }
    files.sort();
    let mut dump = String::new();
    for ext in ["hwp", "hwpx"] {
        let (mut read, mut failed, mut panics, mut docs, mut found, mut spans, mut looks) = (0, 0, 0, 0, 0, 0, 0);
        let mut seen = std::collections::HashSet::new();
        let mut times = Vec::new();
        for path in files.iter().filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext))) {
            let bytes = std::fs::read(path).expect("읽기");
            let got = std::panic::catch_unwind(|| {
                let doc = rhwp::parser::parse_document(&bytes).ok()?;
                let (dues, took) = dues_for_test(&doc);
                Some((check_document_for_test(&doc).0, dues, took))
            });
            let (texts, dues, took) = match got {
                Ok(Some(x)) => x,
                Ok(None) => {
                    failed += 1;
                    continue;
                }
                Err(_) => {
                    panics += 1;
                    continue;
                }
            };
            let mut h = std::collections::hash_map::DefaultHasher::new();
            texts.hash(&mut h);
            if !seen.insert(h.finish()) {
                continue;
            }
            read += 1;
            times.push(took);
            docs += u32::from(!dues.is_empty());
            found += dues.len();
            spans += dues.iter().filter(|(_, d)| d.span).count();
            looks += dues.iter().filter(|(_, d)| !d.sure).count();
            for (text, d) in dues {
                let (span, sure, line) = (u8::from(d.span), u8::from(d.sure), text.replace(['\t', '\n'], " "));
                dump.push_str(&format!("{ext}\t{span}\t{}\t{}\t{line}\t{sure}\n", d.text, d.label));
            }
        }
        times.sort();
        let at = |i: usize| times.get(i).copied().unwrap_or_default();
        println!(
            "{ext}: 읽은 문서 {read}(못 읽음 {failed}, 패닉 {panics}), 기한이 있는 문서 {docs}, 기한 {found}(기간 {spans}, 살펴볼 {looks}), 걸린 시간 가운데 {:?} 최대 {:?}",
            at(times.len() / 2),
            at(times.len().saturating_sub(1)),
        );
    }
    if let Some(path) = std::env::var_os("BITGEUL_DUMP") {
        std::fs::write(path, dump).expect("적기");
    }
}

#[test]
fn odt_counts_text_it_does_not_show_only_when_there_is_some() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::with_fixture_root(dir.path().to_path_buf());
    let outside = |name: &str, body: &str, styles: &str| {
        std::fs::write(dir.path().join(name), make_odt_with_styles(body, styles)).unwrap();
        let id = open_in(&core, name);
        ask(&core, &id).outside
    };
    let plain = "<text:p>제출기한: 12. 5.</text:p>";
    let note = "<text:p>본문<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>각주 글</text:p></text:note-body></text:note></text:p>";
    let boxed = "<text:p><draw:frame><draw:text-box><text:p>상자 글</text:p></draw:text-box></draw:frame></text:p>";
    let picture = "<text:p><draw:frame><draw:image/></draw:frame></text:p>";
    let master = |inner: &str| format!("<office:master-styles><style:master-page style:name=\"Standard\">{inner}</style:master-page></office:master-styles>");
    let header = master("<style:header><text:p>머리글</text:p></style:header>");
    let numbers = master("<style:footer><text:p><text:page-number>1</text:page-number></text:p></style:footer><style:header><text:p/></style:header>");
    assert_eq!(outside("a.odt", plain, ""), 0);
    assert_eq!(outside("b.odt", note, ""), 1);
    assert_eq!(outside("c.odt", boxed, ""), 1);
    assert_eq!(outside("d.odt", picture, &numbers), 0);
    assert_eq!(outside("e.odt", plain, &header), 1);
    assert_eq!(outside("f.odt", &format!("{note}{boxed}"), &header), 3);
}

/// 시각을 뗀 날짜 글. 기간이면 끝 날짜만 본다.
fn due_date(text: &str) -> String {
    let end = text.rsplit(['~', '∼', '～', '〜']).next().unwrap_or(text);
    let end = end.rsplit("부터").next().unwrap_or(end).trim();
    let clock = |last: &str| {
        last.contains(':') || (last.ends_with(['시', '분', '초']) && last.starts_with(|c: char| c.is_ascii_digit()))
    };
    let mut date = end;
    while let Some((rest, _)) = date.rsplit_once(' ').filter(|(_, last)| clock(last)) {
        date = rest.trim();
    }
    date.to_string()
}

/// 기한 찾기 재기. `BITGEUL_DUE_SET`(정답이 붙은 글의 json, 저장소 밖)의 글마다 문서를 지어 `/공문`과 같은 길로 찾는다.
/// `BITGEUL_DUE_DETAILS`가 있으면 어긋난 글을 적는다. `sure`가 거짓인 것은 살펴볼 날짜다.
/// 같은 날짜가 여러 줄에 있으면 정답(`dues`)은 줄마다 한 번씩 적는다(찾은 것은 줄마다 하나씩 나온다).
#[test]
#[ignore]
fn due_set() {
    let Some(path) = std::env::var_os("BITGEUL_DUE_SET") else { return };
    let cases: serde_json::Value = serde_json::from_slice(&std::fs::read(path).expect("읽기")).expect("json");
    let root = tempfile::tempdir().unwrap();
    let core = Core::with_fixture_root(root.path().into());
    let (mut texts, mut wanted, mut found, mut missed, mut wrong) = (0, 0, 0, 0, 0);
    // 살펴볼 날짜: 정답인 것과 아닌 것.
    let (mut look_right, mut look_other) = (0, 0);
    for (n, case) in cases.as_array().expect("목록").iter().enumerate() {
        if case["unsure"].as_bool() == Some(true) {
            continue;
        }
        texts += 1;
        let text = case["text"].as_str().expect("text");
        let name = format!("{n}.hwpx");
        std::fs::write(root.path().join(&name), due_case_fixture(text, case["table"] == true)).unwrap();
        let id = open_in(&core, &name);
        let answer = serde_json::to_value(ask(&core, &id)).unwrap();
        let mut sure = Vec::new();
        let mut look = Vec::new();
        for d in answer["dues"].as_array().unwrap() {
            let date = due_date(d["text"].as_str().unwrap());
            if d["sure"].as_bool().unwrap_or(true) { sure.push(date) } else { look.push(date) }
        }
        let mut want: Vec<String> =
            case["dues"].as_array().unwrap().iter().map(|d| due_date(d.as_str().unwrap())).collect();
        wanted += want.len();
        let mut bad = Vec::new();
        for date in &sure {
            match want.iter().position(|w| w == date) {
                Some(i) => {
                    want.remove(i);
                    found += 1;
                }
                None => bad.push(date.clone()),
            }
        }
        missed += want.len();
        wrong += bad.len();
        let mut rest = want.clone();
        for date in &look {
            match rest.iter().position(|w| w == date) {
                Some(i) => {
                    rest.remove(i);
                    look_right += 1;
                }
                None => look_other += 1,
            }
        }
        if std::env::var_os("BITGEUL_DUE_DETAILS").is_some() && (!want.is_empty() || !bad.is_empty() || !look.is_empty()) {
            println!("[{n}] 놓침 {want:?} 틀림 {bad:?} 살펴볼 {look:?} | {text:?}");
        }
    }
    println!(
        "글 {texts} · 정답 {wanted} · 찾음 {found} · 놓침 {missed}(그중 살펴볼 날짜에 {look_right}) · 틀림 {wrong} · 살펴볼 날짜 {}(정답 {look_right}, 아닌 것 {look_other})",
        look_right + look_other
    );
}
