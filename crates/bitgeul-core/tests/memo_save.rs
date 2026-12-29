//! hwpx 저장이 새 메모를 받는 규칙. 병합(`merge`)과 독립 검사(`verify_units`)를 따로 본다: 메모의 필드 번호는 받은 파일에 없던 참조라서,
//! 규칙에 맞는 새 메모만 골라 받고 나머지는 지금처럼 거절해야 한다. rhwp의 메모 넣기를 바로 부르고 R1과 병합본의 글을 망가뜨린다.
//! `cargo test -p bitgeul-core --all-features --test memo_save`
#![cfg(feature = "testkit")]

use std::io::{Cursor, Read, Write};

use bitgeul_core::engine::{DocEngine, SaveSnapshot};
use bitgeul_core::preserve::hwpx::top_units;
use bitgeul_core::preserve::{merge, open_core, verify_units, PreserveError, PreserveOptions, VerifyFailure};
use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::memo_link_fixture;
use rhwp::model::control::Control;

/// 한컴 저장본의 메모가 모두 쓰는 fieldid.
const FIELD_ID: u32 = 623_209_829;
/// 새 메모를 다는 문단(둘째 구역).
const HOST: usize = 1;

/// 구역 둘: 첫 구역에 받은 메모 둘(1·2번)과 링크 셋, 둘째 구역에 필드 없는 문단 셋.
fn received() -> Vec<u8> {
    let mut core = open_core(&memo_link_fixture(true)).expect("열기");
    let last = core.document().sections[0].paragraphs.len() - 1;
    for at in [4, 2] {
        core.split_paragraph_native(0, last, at, None).expect("나누기");
    }
    core.split_section_native(0, last, 0).expect("구역 나누기");
    core.document_mut().sections.iter_mut().for_each(|s| s.raw_stream = None);
    core.export_hwpx_native().expect("내보내기")
}

/// 둘째 구역의 문단 `HOST`에 메모 하나를 단 문서: (저장할 한 벌, 새 메모의 필드 번호). `more`면 그 뒤 문단에도 하나 단다.
fn made(o: &[u8], more: bool) -> (SaveSnapshot, u32) {
    let mut e = DocEngine::open(o).expect("열기");
    e.ensure_base_for_test().expect("기준");
    let core = e.core_mut_for_test();
    let json = core.insert_memo_at(1, HOST, 0, 1, "검토", "근거 확인\n둘째 줄").expect("메모 넣기");
    let v: serde_json::Value = serde_json::from_str(&json).expect("답");
    let (id, number) = (v["id"].as_u64().expect("id") as u32, v["index"].as_u64().expect("번호"));
    assert_eq!(number, 3);
    let p = &mut core.document_mut().sections[1].paragraphs[HOST];
    let Some(Control::Field(f)) = p.controls.last_mut() else { panic!("새 메모") };
    f.instance_id = Some(FIELD_ID);
    p.field_ranges.last_mut().expect("범위").end_field_id = FIELD_ID;
    if more {
        core.insert_memo_at(1, HOST + 1, 0, 1, "검토", "둘째 메모").expect("메모 넣기");
    }
    (e.export_for_save().expect("내보내기"), id)
}

fn read(b: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut out = String::new();
    z.by_name(name).expect("항목").read_to_string(&mut out).expect("읽기");
    out
}

/// 구역 `k`의 XML만 `f`로 바꾼 파일.
fn with_section(b: &[u8], k: usize, f: impl FnOnce(String) -> String) -> Vec<u8> {
    let path = format!("Contents/section{k}.xml");
    let was = read(b, &path);
    let now = f(was.clone());
    assert_ne!(now, was, "바뀐 것이 없음");
    let mut z = zip::ZipArchive::new(Cursor::new(b)).expect("zip");
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut e = z.by_index(i).expect("항목");
        let name = e.name().expect("이름").to_string();
        let mut data = Vec::new();
        e.read_to_end(&mut data).expect("읽기");
        w.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).expect("쓰기");
        w.write_all(if name == path { now.as_bytes() } else { &data }).expect("쓰기");
    }
    w.finish().expect("끝").into_inner()
}

/// `x`에서 `from`부터 `to`까지(둘 다 든다)의 자리.
fn span(x: &str, from: &str, to: &str) -> std::ops::Range<usize> {
    let a = x.find(from).unwrap_or_else(|| panic!("{from} 없음"));
    let b = a + x[a..].find(to).unwrap_or_else(|| panic!("{to} 없음")) + to.len();
    a..b
}

/// 새 메모의 시작 태그부터 그 필드가 끝나는 데까지.
fn begin(x: &str, id: u32) -> std::ops::Range<usize> {
    span(x, &format!("<hp:fieldBegin id=\"{id}\""), "</hp:fieldBegin>")
}

/// 새 메모의 끝 표지(품은 `ctrl`까지).
fn end(x: &str, id: u32) -> std::ops::Range<usize> {
    let at = x.find(&format!("<hp:fieldEnd beginIDRef=\"{id}\"")).expect("끝 표지");
    let from = x[..at].rfind("<hp:ctrl>").expect("ctrl");
    from..at + x[at..].find("</hp:ctrl>").expect("ctrl 끝") + "</hp:ctrl>".len()
}

fn cut(mut x: String, r: std::ops::Range<usize>) -> String {
    x.replace_range(r, "");
    x
}

/// 새 메모의 필드 안에서만 `a`를 `b`로 바꾼다.
fn inside(mut x: String, id: u32, a: &str, b: &str) -> String {
    let r = begin(&x, id);
    assert!(x[r.clone()].contains(a), "{a} 없음: {}", &x[r]);
    let now = x[r.clone()].replace(a, b);
    x.replace_range(r, &now);
    x
}

/// 새 메모의 번호 셋(명령, ID, Number)을 바꾼다.
fn renumber(x: String, id: u32, to: u32) -> String {
    let x = inside(x, id, "MEMO/65535/3/", &format!("MEMO/65535/{to}/"));
    let x = inside(x, id, ">memo3<", &format!(">memo{to}<"));
    inside(x, id, "\"Number\">3<", &format!("\"Number\">{to}<"))
}

/// 받은 링크 필드의 번호(첫 구역에 있고 둘째 구역에는 없다).
fn link_id(o: &[u8]) -> u32 {
    let x = read(o, "Contents/section0.xml");
    let at = x.match_indices("<hp:fieldBegin id=\"").find(|(i, _)| x[*i..].split('>').next().is_some_and(|t| t.contains("HYPERLINK"))).expect("링크").0;
    x[at..].split('"').nth(1).expect("번호").parse().expect("수")
}

type Harm = Box<dyn Fn(String) -> String>;

/// 둘째 구역의 글을 망가뜨리는 길들. 모두 새 메모의 조건 하나씩을 어긴다.
fn harms(o: &[u8], id: u32) -> Vec<(&'static str, Harm)> {
    let link = link_id(o);
    let to_link = move |x: String| x.replace(&format!("\"{id}\""), &format!("\"{link}\""));
    let empty_list = move |x: String| {
        let r = begin(&x, id);
        let list = span(&x[r.clone()], "<hp:p ", "</hp:subList>");
        cut(x, r.start + list.start..r.start + list.end - "</hp:subList>".len())
    };
    let link_in_text = "<hp:ctrl><hp:fieldBegin id=\"77\" type=\"CLICK_HERE\"/></hp:ctrl><hp:t>";
    let move_end = move |x: String| {
        let r = end(&x, id);
        let mark = x[r.clone()].to_string();
        let mut x = cut(x, r);
        let next = x.rfind("<hp:t>").expect("뒤 문단의 글");
        assert!(next > begin(&x, id).end, "끝 표지를 옮길 뒤 문단");
        x.insert_str(next, &mark);
        x
    };
    let end_first = move |x: String| {
        let r = end(&x, id);
        let mark = x[r.clone()].to_string();
        let mut x = cut(x, r);
        let at = x[..begin(&x, id).start].rfind("<hp:ctrl>").expect("ctrl");
        x.insert_str(at, &mark);
        x
    };
    let twice = move |mut x: String| {
        let r = end(&x, id);
        let mark = x[r.clone()].to_string();
        x.insert_str(r.end, &mark);
        x
    };
    vec![
        ("짝 끝이 없음", Box::new(move |x| { let r = end(&x, id); cut(x, r) })),
        ("끝이 다른 문단에 있음", Box::new(move_end)),
        ("끝이 시작보다 앞", Box::new(end_first)),
        ("끝이 둘", Box::new(twice)),
        ("받은 필드와 같은 번호", Box::new(to_link)),
        ("받은 메모와 메모 번호가 같음", Box::new(move |x| renumber(x, id, 1))),
        ("명령과 인자의 메모 번호가 다름", Box::new(move |x| inside(x, id, "MEMO/65535/3/", "MEMO/65535/4/"))),
        ("메모 번호가 없음", Box::new(move |x| inside(x, id, "\"Number\">3<", "\"Number\"><"))),
        ("빈 subList", Box::new(empty_list)),
        ("메모 글에 필드", Box::new(move |x| inside(x, id, "<hp:t>", link_in_text))),
        ("메모 글에 표", Box::new(move |x| inside(x, id, "<hp:t>", "<hp:tbl id=\"9\"></hp:tbl><hp:t>"))),
        ("메모인 척하는 링크", Box::new(move |x| inside(x, id, "type=\"MEMO\"", "type=\"HYPERLINK\""))),
        ("명령이 메모가 아님", Box::new(move |x| inside(x, id, "MEMO/65535/3/", "LINK/65535/3/"))),
    ]
}

/// 병합: 새 메모는 받고, 걸린 문단 말고는 모두 받은 바이트다. 조건을 하나라도 어기면 지금처럼 `Unsupported`다.
#[test]
fn merge_takes_only_a_sound_new_memo() {
    let o = received();
    let (snap, id) = made(&o, false);
    let run = |r1: &[u8]| merge(&snap.base, r1, &snap.journal, &PreserveOptions::default()).map(|x| x.0);
    let mut bad = Vec::new();
    match run(&snap.r1) {
        Err(e) => bad.push(format!("온전한 새 메모: {e:?}")),
        Ok(out) => {
            assert_eq!(read(&out, "Contents/section0.xml"), read(&o, "Contents/section0.xml"));
            assert_eq!(read(&out, "Contents/header.xml"), read(&o, "Contents/header.xml"));
            let units = |b: &[u8]| {
                let x = read(b, "Contents/section1.xml");
                top_units(&x, "hp").expect("단위").into_iter().map(|r| x[r].to_string()).collect::<Vec<_>>()
            };
            let (a, b) = (units(&out), units(&o));
            assert_eq!(a.len(), b.len());
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                assert_eq!(a == b, i != HOST, "단위 {i}");
            }
            assert!(a[HOST].contains(&format!("id=\"{id}\"")));
        }
    }
    for (what, harm) in harms(&o, id) {
        match run(&with_section(&snap.r1, 1, harm)) {
            Err(PreserveError::Unsupported) => {}
            Err(e) => bad.push(format!("{what}: {e:?}")),
            Ok(_) => bad.push(format!("{what}: 받음")),
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 받은 둘째 구역을 R1의 것으로 바꾼 파일. 병합을 부르지 않고 만든 병합본이다(견주는 토큰은 문단 번호와 줄 배치를 가린다).
fn by_hand(o: &[u8], r1: &[u8]) -> Vec<u8> {
    let units = |b: &[u8]| {
        let x = read(b, "Contents/section1.xml");
        let u = top_units(&x, "hp").expect("단위")[HOST].clone();
        (x[u.clone()].to_string(), u)
    };
    let (now, _) = units(r1);
    with_section(o, 1, |mut x| {
        x.replace_range(units(o).1, &now);
        x
    })
}

/// 독립 검사: 병합본과 R1이 똑같이 망가져 있어도(병합이 놓친 것) 거절한다.
#[test]
fn the_unit_check_judges_new_memos_by_itself() {
    let o = received();
    let (snap, id) = made(&o, false);
    let out = by_hand(&o, &snap.r1);
    let run = |merged: &[u8], r1: &[u8]| verify_units(&snap.base, merged, r1, &snap.journal);
    let mut bad = Vec::new();
    let mut want = |what: &str, got: Result<(), VerifyFailure>, ok: bool| {
        if got.is_ok() != ok {
            bad.push(format!("{what}: {got:?}"));
        }
    };
    want("온전한 새 메모", run(&out, &snap.r1), true);
    for (what, harm) in harms(&o, id) {
        want(what, run(&with_section(&out, 1, &harm), &with_section(&snap.r1, 1, &harm)), false);
    }
    // 새 메모가 R1에는 있는데 병합본에 없거나(고침을 놓침), 내용이 다르다.
    let (two, _) = made(&o, true);
    want("새 메모 하나가 병합본에 없음", verify_units(&two.base, &by_hand(&o, &two.r1), &two.r1, &two.journal), false);
    want("새 메모의 글이 R1과 다름", run(&with_section(&out, 1, |x| inside(x, id, "근거", "근기")), &snap.r1), false);
    want("새 메모의 이름이 R1과 다름", run(&with_section(&out, 1, |x| inside(x, id, "검토", "검수")), &snap.r1), false);
    // 메모가 아닌 새 필드(칸을 복사하면 생기는 누름틀 따위)는 온전하고 R1에도 똑같이 있을 때만 받는다. R1에만 있는 것은 다시 연 뒤의
    // 견줌(`slot_walk`, `field_walk`)이 찾는다.
    let field = |id: &'static str, end: bool| {
        move |mut x: String| {
            let begin = format!("<hp:ctrl><hp:fieldBegin id=\"{id}\" type=\"CLICK_HERE\" name=\"\" editable=\"1\" dirty=\"0\"/></hp:ctrl>");
            let end = if end { format!("<hp:ctrl><hp:fieldEnd beginIDRef=\"{id}\"/></hp:ctrl>") } else { String::new() };
            let at = x.rfind("<hp:t>").expect("글");
            x.insert_str(at, &(begin + &end));
            x
        }
    };
    let both = |f: &dyn Fn(String) -> String| run(&with_section(&out, 1, f), &with_section(&snap.r1, 1, f));
    want("온전한 새 누름틀", both(&field("88", true)), true);
    want("끝이 없는 새 누름틀", both(&field("88", false)), false);
    want("새 누름틀이 R1에 없음", run(&with_section(&out, 1, field("88", true)), &snap.r1), false);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 받은 메모는 R1에서도 없어졌을 때만 사라질 수 있다. 걸린 글을 지워 메모가 함께 없어진 저장은 지금처럼 된다.
#[test]
fn a_received_memo_leaves_only_with_r1() {
    let o = received();
    let mut e = DocEngine::open(&o).expect("열기");
    e.ensure_base_for_test().expect("기준");
    let at = |offset| bitgeul_core::protocol::TextPos { section: 0, para: 0, offset, cell: vec![] };
    e.apply(&[bitgeul_core::protocol::EditCmd::DeleteRange { from: at(0), to: at(2) }], 0).expect("지우기");
    let snap = e.export_for_save().expect("내보내기");
    let out = snap.merged().expect("병합");
    assert!(!read(&out, "Contents/section0.xml").contains("홍길동"));
    // R1에는 메모가 남아 있는데 병합본에서만 없어졌다.
    let mut kept = DocEngine::open(&o).expect("열기");
    kept.ensure_base_for_test().expect("기준");
    let r1 = kept.export_for_save().expect("내보내기").r1;
    let got = verify_units(&snap.base, &out, &r1, &snap.journal);
    assert!(got.is_err(), "{got:?}");
}

/// 받은 메모의 번호를 rhwp가 읽지 못해 R1에 다른 번호로 적히는 문서도 다른 곳은 전처럼 고쳐 저장한다.
#[test]
fn received_memos_with_odd_ids_do_not_stop_a_save() {
    let o = received();
    let x = read(&o, "Contents/section0.xml");
    let at = x.match_indices("<hp:fieldBegin id=\"").find(|(i, _)| x[*i..].split('>').next().is_some_and(|t| t.contains("MEMO"))).expect("메모").0;
    let id = x[at..].split('"').nth(1).expect("번호").to_string();
    for (what, own, to) in [("음수", "id=\"-5\"", "-5"), ("없음", "", "0"), ("큰 수", "id=\"99999999999\"", "99999999999"), ("앞의 0", "id=\"007\"", "007")] {
        let odd = with_section(&o, 0, |x| {
            x.replace(&format!("<hp:fieldBegin id=\"{id}\""), &format!("<hp:fieldBegin {own}")).replace(&format!("beginIDRef=\"{id}\""), &format!("beginIDRef=\"{to}\""))
        });
        let mut e = DocEngine::open(&odd).expect("열기");
        let at = TextPos { section: 1, para: HOST as u32, offset: 0, cell: vec![] };
        e.apply(&[EditCmd::InsertText { at, text: "새".into() }], 0).unwrap_or_else(|x| panic!("{what}: 고치기 {x:?}"));
        let snap = e.export_for_save().expect("내보내기");
        let out = snap.merged().unwrap_or_else(|x| panic!("{what}: 저장이 거절됨 {x:?}"));
        assert_eq!(read(&out, "Contents/section0.xml"), read(&odd, "Contents/section0.xml"), "{what}");
    }
}
