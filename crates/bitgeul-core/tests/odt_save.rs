//! 첫 바퀴 F2: ODT 쓰기와 검증. 시험 문서는 모두 시험 코드가 짓는다(남의 문서 없음).

use std::io::{Cursor, Read, Write};

use bitgeul_core::odt::{self, OdtEdits, OdtMap, SaveError, Span};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::testkit::{make_odt, make_odt_with_content, odt_content_xml};

fn content_of(odt: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut v = String::new();
    z.by_name("content.xml").unwrap().read_to_string(&mut v).unwrap();
    v
}

/// 글 고치기만 든 고침.
fn edits(edited: &[(usize, String)]) -> OdtEdits {
    OdtEdits { edited: edited.to_vec(), ..Default::default() }
}

fn odt_body(body: &str) -> Vec<u8> {
    make_odt_with_content(&odt_content_xml(body))
}

/// 보이는 조각의 `spans` 자리.
fn shown(map: &OdtMap) -> Vec<usize> {
    map.spans
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s {
            Span::Frag(f) if f.shown => Some(i),
            _ => None,
        })
        .collect()
}

fn plain(map: &OdtMap, i: usize) -> String {
    map.frag(i).unwrap().plain_text.clone()
}

/// 원본 `content.xml`에서 `from`을 `to`로 한 번 바꾼 글(꼭 한 번 나와야 한다).
fn replaced(orig: &[u8], from: &str, to: &str) -> String {
    let c = content_of(orig);
    assert_eq!(c.matches(from).count(), 1, "{from}");
    c.replace(from, to)
}

/// 고친 뒤 저장 → 다시 읽어 고친 조각의 글을 본다.
fn save_one(orig: &[u8], at: usize, text: &str) -> Vec<u8> {
    let map = OdtMap::parse(orig).unwrap();
    let i = shown(&map)[at];
    assert!(odt::can_edit(&map, i, text));
    let out = odt::save(orig, &map, &edits(&[(i, text.to_owned())])).expect("저장");
    let back = OdtMap::parse(&out).expect("다시 열림");
    assert_eq!(plain(&back, shown(&back)[at]), text);
    out
}

#[test]
fn untouched_save_is_byte_identical() {
    let orig = make_odt(&["첫 문단", "둘째 & 문단"]);
    let map = OdtMap::parse(&orig).unwrap();
    assert_eq!(odt::write(&orig, &map, &edits(&[])).unwrap(), orig);
    assert_eq!(odt::save(&orig, &map, &edits(&[])).unwrap(), orig);
    // 글이 같은 "고침"은 고친 것이 아니다.
    let same: Vec<(usize, String)> = shown(&map).into_iter().map(|i| (i, plain(&map, i))).collect();
    assert_eq!(odt::save(&orig, &map, &edits(&same)).unwrap(), orig);
}

#[test]
fn edit_one_para_changes_only_its_inner() {
    let orig = odt_body(concat!(
        "<text:p text:style-name=\"P1\">하나</text:p>\n",
        "<text:p text:style-name=\"P2\">둘</text:p>\n",
        "<text:h text:style-name=\"H\" text:outline-level=\"2\"><text:span text:style-name=\"T1\">제목</text:span></text:h>",
        "<text:p text:style-name=\"P3\"/>",
        "<text:p text:style-name=\"P4\">셋</text:p>",
    ));
    let out = save_one(&orig, 1, "새 글");
    assert_eq!(
        content_of(&out),
        replaced(&orig, "<text:p text:style-name=\"P2\">둘</text:p>", "<text:p text:style-name=\"P2\">새 글</text:p>")
    );

    // span 하나가 감싼 제목: span은 그대로, 안쪽 글만.
    let out = save_one(&orig, 2, "다른 제목");
    assert_eq!(
        content_of(&out),
        replaced(&orig, ">제목</text:span>", ">다른 제목</text:span>")
    );

    // 빈 요소 문단은 여닫는 태그로 풀어 쓴다(속성 그대로).
    let out = save_one(&orig, 3, "채움");
    assert_eq!(
        content_of(&out),
        replaced(&orig, "<text:p text:style-name=\"P3\"/>", "<text:p text:style-name=\"P3\">채움</text:p>")
    );

    // 두 조각을 한꺼번에.
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let out = odt::save(&orig, &map, &edits(&[(ix[0], "일".into()), (ix[4], "삼".into())])).unwrap();
    let want = replaced(&orig, "\"P1\">하나<", "\"P1\">일<").replace("\"P4\">셋<", "\"P4\">삼<");
    assert_eq!(content_of(&out), want);
}

#[test]
fn special_chars_escaped() {
    let orig = make_odt(&["보통"]);
    let text = "a<b>&\"c' ]]> &amp;";
    let out = save_one(&orig, 0, text);
    assert!(content_of(&out).contains(">a&lt;b&gt;&amp;\"c' ]]&gt; &amp;amp;</text:p>"));
    // XML에 쓸 수 없는 글자는 거절한다.
    let map = OdtMap::parse(&orig).unwrap();
    let i = shown(&map)[0];
    for bad in ["a\u{1}b", "a\rb", "a\u{ffff}"] {
        assert!(!odt::can_edit(&map, i, bad));
        assert_eq!(odt::write(&orig, &map, &edits(&[(i, bad.into())])), Err(ErrorCode::OdtEditUnsupported));
    }
}

#[test]
fn spaces_and_tabs_encoded() {
    let orig = make_odt(&["보통"]);
    let out = save_one(&orig, 0, "  앞  뒤\t끝 가 나 ");
    assert!(content_of(&out).contains(concat!(
        ">",
        "<text:s text:c=\"2\"/>앞<text:s text:c=\"2\"/>뒤<text:tab/>끝 가 나<text:s/>",
        "</text:p>"
    )));
    // 줄바꿈은 `text:line-break`(다시 열면 그 문단은 잠긴다).
    let out = save_one(&orig, 0, "윗줄\n아랫줄");
    assert!(content_of(&out).contains(">윗줄<text:line-break/>아랫줄</text:p>"));
    let back = OdtMap::parse(&out).unwrap();
    assert!(!back.frag(shown(&back)[0]).unwrap().editable);
}

#[test]
fn mimetype_first_stored() {
    let orig = make_odt(&["하나", "둘"]);
    let out = save_one(&orig, 1, "바뀐 둘");
    let mut a = zip::ZipArchive::new(Cursor::new(orig.as_slice())).unwrap();
    let mut b = zip::ZipArchive::new(Cursor::new(out.as_slice())).unwrap();
    assert_eq!(a.len(), b.len());
    {
        let m = b.by_index_raw(0).unwrap();
        assert_eq!(m.name_raw(), b"mimetype");
        assert_eq!(m.compression(), zip::CompressionMethod::Stored);
    }
    assert!(OdtMap::parse(&out).unwrap().mimetype_first_stored);
    for i in 0..a.len() {
        let mut fa = a.by_index_raw(i).unwrap();
        let mut fb = b.by_index_raw(i).unwrap();
        assert_eq!(fa.name_raw(), fb.name_raw(), "차례");
        assert_eq!(fa.compression(), fb.compression());
        assert_eq!(fa.last_modified(), fb.last_modified());
        if fa.name_raw() == b"content.xml" {
            continue;
        }
        let (mut ra, mut rb) = (Vec::new(), Vec::new());
        fa.read_to_end(&mut ra).unwrap();
        fb.read_to_end(&mut rb).unwrap();
        assert_eq!(ra, rb, "압축된 바이트 그대로: {:?}", fa.name_raw());
    }
}

/// 원본 묶음을 다시 짜되 `name` 항목만 `body`로 바꾼다(검증이 잡아야 할 저장본).
fn with_entry(odt: &[u8], name: &str, body: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).unwrap();
        if f.name_raw() == name.as_bytes() {
            let opts = f.options();
            drop(f);
            w.start_file(name, opts).unwrap();
            w.write_all(body).unwrap();
        } else {
            w.raw_copy_file(f).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn verify_failure_keeps_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("문서.odt");
    let orig = make_odt(&["하나", "둘", "셋"]);
    std::fs::write(&path, &orig).unwrap();
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    let expect = edits(&[(ix[1], "바뀐 둘".to_owned())]);
    let good = odt::save(&orig, &map, &expect).unwrap();

    // 검증이 잡아야 하는 저장본들.
    let other_frag = odt::write(&orig, &map, &edits(&[(ix[1], "바뀐 둘".into()), (ix[2], "몰래".into())])).unwrap();
    let styles = with_entry(&good, "styles.xml", b"<x/>");
    let content = content_of(&good).replace("하나", "하나!");
    let gap = with_entry(&good, "content.xml", content_of(&good).replace("?>\n", "?>\n ").as_bytes());
    let frag0 = with_entry(&good, "content.xml", content.as_bytes());
    for (what, bad) in [
        ("다른 조각", other_frag),
        ("다른 항목", styles),
        ("빈틈", gap),
        ("안 고친 조각", frag0),
        ("깨진 묶음", good[..good.len() / 2].to_vec()),
    ] {
        assert!(odt::verify(&map, &orig, &bad, &expect).is_err(), "{what}");
    }
    assert!(odt::verify(&map, &orig, &good, &edits(&[(ix[1], "다른 기대".into())])).is_err());
    assert!(odt::verify(&map, &orig, &good, &expect).is_ok());

    // 지도가 다른 문서의 것이면 쓰기 전에 거절 — 바이트를 돌려주지 않으므로 파일을 쓰지 않는다.
    let other = make_odt(&["하나", "둘", "넷"]);
    let other_map = OdtMap::parse(&other).unwrap();
    let r = odt::save(&orig, &other_map, &expect);
    assert_eq!(r, Err(SaveError::Refused(ErrorCode::Corrupt)));
    if let Ok(bytes) = r {
        std::fs::write(&path, bytes).unwrap();
    }
    assert_eq!(std::fs::read(&path).unwrap(), orig);
}

const MIXED: &str = concat!(
    "<text:p text:style-name=\"P1\">앞 글 <text:span text:style-name=\"T1\">굵은 글</text:span>",
    " 뒤 <text:span text:style-name=\"T2\">기울</text:span> 끝</text:p>",
);

#[test]
fn mixed_span_edit_keeps_other_spans() {
    let orig = odt_body(MIXED);
    assert_eq!(plain(&OdtMap::parse(&orig).unwrap(), shown(&OdtMap::parse(&orig).unwrap())[0]), "앞 글 굵은 글 뒤 기울 끝");

    // span 안 글 노드 하나만.
    let out = save_one(&orig, 0, "앞 글 굵은 말 뒤 기울 끝");
    assert_eq!(content_of(&out), replaced(&orig, ">굵은 글<", ">굵은 말<"));

    // span 사이 글 노드.
    let out = save_one(&orig, 0, "앞 글 굵은 글 그리고 뒤 기울 끝");
    assert_eq!(content_of(&out), replaced(&orig, "</text:span> 뒤 <", "</text:span> 그리고 뒤 <"));

    // 맞닿은 자리에 끼워 넣기는 왼쪽 노드에 붙는다(span 밖).
    let out = save_one(&orig, 0, "앞 글 X굵은 글 뒤 기울 끝");
    assert_eq!(content_of(&out), replaced(&orig, "앞 글 <text:span", "앞 글 X<text:span"));

    // 끝 글 노드.
    let out = save_one(&orig, 0, "앞 글 굵은 글 뒤 기울 마침");
    assert_eq!(content_of(&out), replaced(&orig, "</text:span> 끝</text:p>", "</text:span> 마침</text:p>"));
}

#[test]
fn mixed_span_cross_edit_refused() {
    let orig = odt_body(concat!(
        "<text:p text:style-name=\"P1\">앞 글 <text:span text:style-name=\"T1\">굵은 글</text:span>",
        " 뒤 <text:span text:style-name=\"T2\">기울</text:span> 끝</text:p>",
        "<text:p>그림<draw:frame draw:name=\"a\"/>뒤</text:p>",
    ));
    let map = OdtMap::parse(&orig).unwrap();
    let ix = shown(&map);
    // "글 굵"(span 밖과 안)을 한꺼번에 바꿈.
    let cross = "앞 X은 글 뒤 기울 끝";
    assert!(!odt::can_edit(&map, ix[0], cross));
    assert_eq!(odt::write(&orig, &map, &edits(&[(ix[0], cross.into())])), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(
        odt::save(&orig, &map, &edits(&[(ix[0], cross.into())])),
        Err(SaveError::Refused(ErrorCode::OdtEditUnsupported))
    );
    // 모두 지우기도 여러 노드에 걸친다.
    assert!(!odt::can_edit(&map, ix[0], ""));
    // 잠긴 조각.
    assert!(!odt::can_edit(&map, ix[1], "바꿈"));
    assert_eq!(odt::write(&orig, &map, &edits(&[(ix[1], "바꿈".into())])), Err(ErrorCode::PartLocked));
    // 조각이 아닌 자리·같은 자리 두 번.
    assert_eq!(odt::write(&orig, &map, &edits(&[(0, "x".into())])), Err(ErrorCode::OdtEditUnsupported));
    assert_eq!(
        odt::write(&orig, &map, &edits(&[(ix[0], "a".into()), (ix[0], "b".into())])),
        Err(ErrorCode::OdtEditUnsupported)
    );
}
