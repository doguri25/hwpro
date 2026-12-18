//! 첫 바퀴 F1: ODT 읽기와 원문 지도. 시험 문서는 모두 시험 코드가 짓는다(남의 문서 없음).

use std::io::{Cursor, Read};

use bitgeul_core::engine::BuildBlock;
use bitgeul_core::odt::{FragKind, OdtMap, Span, MAX_XML_DEPTH, ODT_MIME};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::testkit::{make_odt, make_odt_parts, make_odt_with_content, odt_content_xml, ODT_MANIFEST};

fn content_of(odt: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut v = Vec::new();
    z.by_name("content.xml").unwrap().read_to_end(&mut v).unwrap();
    v
}

fn map_body(body: &str) -> OdtMap {
    OdtMap::parse(&make_odt_with_content(&odt_content_xml(body))).expect("열림")
}

/// 보이는 조각(선언 빼고)의 차례.
fn shown(map: &OdtMap) -> Vec<&bitgeul_core::odt::Frag> {
    map.spans
        .iter()
        .filter_map(|s| match s {
            Span::Frag(f) if f.shown => Some(f),
            _ => None,
        })
        .collect()
}

fn assert_covers(map: &OdtMap, content: &[u8]) {
    assert_eq!(map.concat(), content);
    assert_eq!(map.content_xml(), content);
    let mut cur = 0;
    for s in &map.spans {
        assert_eq!(s.range().start, cur);
        cur = s.range().end;
    }
    assert_eq!(cur, content.len());
}

#[test]
fn testkit_odt_opens_with_paras() {
    let odt = make_odt(&["첫 문단", "둘째 & <셋>"]);
    let map = OdtMap::parse(&odt).unwrap();
    assert!(map.mimetype_first_stored);
    assert_eq!(map.content.name, "content.xml");
    assert_eq!(map.content.index, 2);
    assert_eq!(map.content.compression, zip::CompressionMethod::Deflated);
    let blocks: Vec<BuildBlock> = map.blocks().into_iter().map(|(_, b)| b).collect();
    assert_eq!(
        blocks,
        [
            BuildBlock::Para { text: "첫 문단".into() },
            BuildBlock::Para { text: "둘째 & <셋>".into() },
        ]
    );
    for (at, _) in map.blocks() {
        let f = map.frag(at).expect("조각 자리");
        assert_eq!(f.kind, FragKind::P);
        assert!(f.editable);
        assert_eq!(f.qname, "text:p");
    }
}

#[test]
fn heading_level_read() {
    let map = map_body(concat!(
        "<text:h text:outline-level=\"2\">둘</text:h>",
        "<text:h>없음</text:h>",
        "<text:h text:outline-level=\"9\">아홉</text:h>",
        "<text:h text:outline-level=\"x\">틀림</text:h>",
    ));
    let kinds: Vec<FragKind> = shown(&map).iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [
            FragKind::H { level: 2 },
            FragKind::H { level: 1 },
            FragKind::H { level: 6 },
            FragKind::H { level: 1 },
        ]
    );
    assert_eq!(
        map.blocks()[0].1,
        BuildBlock::Heading { level: 2, text: "둘".into() }
    );
    assert!(shown(&map).iter().all(|f| f.editable));
}

#[test]
fn span_and_space_text_flattened() {
    let map = map_body(concat!(
        "<text:p>가<text:s text:c=\"3\"/>나<text:span text:style-name=\"T1\">다<text:span>라</text:span></text:span>",
        "<text:tab/>마<text:line-break/>바<text:s/></text:p>",
        // XML 공백 규칙: 이어진 공백은 하나, 앞뒤 공백은 버림.
        "<text:p>  앞  \n\t 뒤  </text:p>",
        "<text:p><text:span>  가 </text:span> <text:span> 나  </text:span>\n</text:p>",
        "<text:p><text:s/>  가</text:p>",
    ));
    let f = shown(&map);
    assert_eq!(f[0].plain_text, "가   나다라\t마\n바 ");
    // `text:line-break`가 든 조각은 잠근다(첫 바퀴 F2 조율자 결정 1).
    assert!(!f[0].editable);
    assert_eq!(f[1].plain_text, "앞 뒤");
    assert_eq!(f[2].plain_text, "가 나");
    assert_eq!(f[3].plain_text, "  가");
}

#[test]
fn line_break_para_is_locked() {
    // 공용 블록 짓기가 줄바꿈을 공백으로 바꿔 보이므로, 줄바꿈이 든 조각은 고치지 못하게 잠근다(글은 보인다).
    let map = map_body(concat!(
        "<text:p>윗줄<text:line-break/>아랫줄</text:p>",
        "<text:h text:outline-level=\"1\"><text:span text:style-name=\"T1\">가<text:line-break/></text:span>나</text:h>",
        "<text:p>줄바꿈 없음</text:p>",
    ));
    let f = shown(&map);
    let editable: Vec<bool> = f.iter().map(|f| f.editable).collect();
    assert_eq!(editable, [false, false, true]);
    assert_eq!(f[0].kind, FragKind::P);
    assert_eq!(f[0].plain_text, "윗줄\n아랫줄");
    assert_eq!(f[1].kind, FragKind::H { level: 1 });
}

#[test]
fn frame_para_is_locked() {
    let map = map_body(concat!(
        "<text:p>그림<draw:frame draw:name=\"a\"><draw:image xlink:href=\"Pictures/a.png\"/></draw:frame>뒤</text:p>",
        "<text:p>각주<text:note text:note-class=\"footnote\"><text:note-citation>1</text:note-citation>",
        "<text:note-body><text:p>안</text:p></text:note-body></text:note>끝</text:p>",
        "<text:p>링크 <text:a xlink:href=\"http://example.invalid\">여기</text:a></text:p>",
        "<text:p>책갈피<text:bookmark text:name=\"b\"/></text:p>",
        "<text:p>주석<!-- c --></text:p>",
        "<text:p>보통</text:p>",
    ));
    let f = shown(&map);
    let editable: Vec<bool> = f.iter().map(|f| f.editable).collect();
    assert_eq!(editable, [false, false, false, false, false, true]);
    assert_eq!(f[0].kind, FragKind::P);
    assert_eq!(f[0].plain_text, "그림뒤");
    assert_eq!(f[1].plain_text, "각주끝");
    assert_eq!(f[2].plain_text, "링크 여기");
}

#[test]
fn encrypted_manifest_refused() {
    let manifest = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\">",
        "<manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>",
        "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\">",
        "<manifest:encryption-data manifest:checksum-type=\"SHA1/1K\" manifest:checksum=\"AAAA\">",
        "<manifest:algorithm manifest:algorithm-name=\"Blowfish CFB\" manifest:initialisation-vector=\"AAAA\"/>",
        "</manifest:encryption-data></manifest:file-entry></manifest:manifest>"
    );
    // 암호화된 content.xml은 XML이 아니다. 그래도 암호 오류가 먼저 나와야 한다.
    let odt = make_odt_parts(ODT_MIME, manifest, "\u{1}\u{2}not xml");
    assert_eq!(OdtMap::parse(&odt).unwrap_err(), ErrorCode::OdtEncrypted);
}

#[test]
fn frags_cover_body_bytes() {
    let body = concat!(
        "\n  <text:sequence-decls><text:sequence-decl text:name=\"Table\"/></text:sequence-decls>\n",
        "  <!-- 사이 주석 -->\n  <text:p>하나</text:p>\n",
        "<text:h text:outline-level=\"1\">제목</text:h><text:p/>",
        "<table:table><table:table-row><table:table-cell><text:p>칸</text:p></table:table-cell></table:table-row></table:table>\n"
    );
    let xml = odt_content_xml(body);
    let odt = make_odt_with_content(&xml);
    assert_eq!(content_of(&odt), xml.as_bytes());
    let map = OdtMap::parse(&odt).unwrap();
    assert_covers(&map, xml.as_bytes());

    // 머리 빈틈은 `office:text` 여는 태그로 끝나고 꼬리 빈틈은 닫는 태그로 시작한다.
    let head = map.slice(&map.spans[0]);
    assert!(head.ends_with(b"<office:text>"));
    let tail = map.slice(map.spans.last().unwrap());
    assert!(tail.starts_with(b"\n</office:text>") || tail.starts_with(b"</office:text>"));

    let frags: Vec<_> = map
        .spans
        .iter()
        .filter_map(|s| if let Span::Frag(f) = s { Some(f) } else { None })
        .collect();
    assert_eq!(frags.len(), 5);
    for f in &frags {
        let bytes = &xml.as_bytes()[f.range.clone()];
        assert!(bytes.starts_with(b"<"));
        assert!(bytes.ends_with(b">"));
        let h: [u8; 32] = sha2_digest(bytes);
        assert_eq!(f.hash, h);
        assert!(f.range.start <= f.inner_range.start && f.inner_range.end <= f.range.end);
    }
    let p = frags[1];
    assert_eq!(&xml.as_bytes()[p.inner_range.clone()], "하나".as_bytes());
    assert_eq!(&xml.as_bytes()[p.open_tag.clone()], b"<text:p>");
    // 사이 주석·공백은 빈틈.
    let gaps: Vec<String> = map
        .spans
        .iter()
        .filter_map(|s| if let Span::Gap(r) = s { Some(xml[r.clone()].to_owned()) } else { None })
        .collect();
    assert!(gaps.iter().any(|g| g.contains("<!-- 사이 주석 -->")));
}

fn sha2_digest(b: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).into()
}

#[test]
fn table_and_list_are_locked_with_text() {
    let map = map_body(concat!(
        "<table:table table:name=\"표1\"><table:table-column/>",
        "<table:table-row><table:table-cell><text:p>가</text:p></table:table-cell>",
        "<table:table-cell><text:p>나</text:p><text:p>다</text:p></table:table-cell></table:table-row>",
        "<table:table-row><table:table-cell><text:p>라</text:p></table:table-cell>",
        "<table:covered-table-cell/></table:table-row></table:table>",
        "<text:list><text:list-item><text:p>하나</text:p></text:list-item>",
        "<text:list-item><text:p>둘</text:p><text:list><text:list-item><text:p>둘-가</text:p></text:list-item></text:list>",
        "</text:list-item></text:list>",
        "<text:section text:name=\"s\"><text:p>구역 글</text:p></text:section>",
    ));
    let f = shown(&map);
    assert_eq!(f.len(), 3);
    assert!(f.iter().all(|f| f.kind == FragKind::Locked && !f.editable));
    assert_eq!(f[0].plain_text, "가 | 나 다\n라 | ");
    assert_eq!(f[1].plain_text, "하나\n둘\n둘-가");
    assert_eq!(f[2].plain_text, "구역 글");
    assert_eq!(
        map.blocks()[1].1,
        BuildBlock::Locked { text: "하나\n둘\n둘-가".into() }
    );
}

#[test]
fn declarations_do_not_become_blocks() {
    let map = map_body(concat!(
        "<office:forms form:automatic-focus=\"false\" xmlns:form=\"urn:oasis:names:tc:opendocument:xmlns:form:1.0\"/>",
        "<text:tracked-changes><text:changed-region text:id=\"c1\"><text:deletion><text:p>지운 글</text:p></text:deletion>",
        "</text:changed-region></text:tracked-changes>",
        "<text:sequence-decls><text:sequence-decl text:name=\"Text\"/></text:sequence-decls>",
        "<text:p>본문</text:p><text:soft-page-break/><text:p>다음</text:p>",
    ));
    let blocks = map.blocks();
    assert_eq!(
        blocks.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
        [
            BuildBlock::Para { text: "본문".into() },
            BuildBlock::Para { text: "다음".into() },
        ]
    );
    let n_frags = map.spans.iter().filter(|s| matches!(s, Span::Frag(_))).count();
    assert_eq!(n_frags, 6);
    // 블록 → 조각 자리 대응이 맞다.
    for (at, b) in &blocks {
        let f = map.frag(*at).unwrap();
        assert_eq!(BuildBlock::Para { text: f.plain_text.clone() }, *b);
    }
}

#[test]
fn entities_and_numeric_refs_decoded() {
    let map = map_body(
        "<text:p>&lt;a&gt; &amp; &quot;b&quot; &apos;c&apos; &#44032;&#xAC01;&#x20;&#32; 끝<![CDATA[<x>&amp;]]></text:p>",
    );
    assert_eq!(shown(&map)[0].plain_text, "<a> & \"b\" 'c' 가각 끝<x>&amp;");
    for bad in ["<text:p>&nbsp;</text:p>", "<text:p>&#xZZ;</text:p>", "<text:p>a & b</text:p>"] {
        let odt = make_odt_with_content(&odt_content_xml(bad));
        assert_eq!(OdtMap::parse(&odt).unwrap_err(), ErrorCode::Corrupt, "{bad}");
    }
}

#[test]
fn truncated_and_garbage_input_never_panics() {
    let odt = make_odt(&["가나다", "라마바"]);
    // 잘린 zip.
    for cut in [0, 1, 4, 30, odt.len() / 2, odt.len() - 1] {
        assert!(OdtMap::parse(&odt[..cut]).is_err(), "잘린 zip {cut}");
    }
    // 바이트 몇 개를 바꾼 zip(패닉만 없으면 된다).
    let mut seed: u32 = 0x1234_5678;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..200 {
        let mut v = odt.clone();
        for _ in 0..4 {
            let i = rnd() as usize % v.len();
            v[i] = rnd() as u8;
        }
        let _ = OdtMap::parse(&v);
    }
    // 임의 바이트.
    for n in [0usize, 1, 22, 100, 1000] {
        let v: Vec<u8> = (0..n).map(|_| rnd() as u8).collect();
        assert!(OdtMap::parse(&v).is_err());
    }
    // 잘린 XML, 깨진 XML, 잘못된 UTF-8, content.xml 없음.
    let xml = odt_content_xml("<text:p>가<text:span>나</text:span></text:p><!-- c --><text:p><![CDATA[x]]></text:p>");
    for cut in (0..xml.len()).step_by(7) {
        if !xml.is_char_boundary(cut) {
            continue;
        }
        let r = OdtMap::parse(&make_odt_with_content(&xml[..cut]));
        assert_eq!(r.unwrap_err(), ErrorCode::Corrupt, "잘린 XML {cut}");
    }
    for bad in [
        odt_content_xml("<text:p>가</text:span>"),
        odt_content_xml("<text:p>가<!-- 끝나지 않음</text:p>"),
        odt_content_xml("<text:p><![CDATA[끝나지 않음</text:p>"),
        "<?xml version=\"1.0\"?><office:document-content/>".to_owned(),
        "<office:document-content><office:body><office:spreadsheet/></office:body></office:document-content>".to_owned(),
    ] {
        assert_eq!(OdtMap::parse(&make_odt_with_content(&bad)).unwrap_err(), ErrorCode::Corrupt, "{bad}");
    }
    let mut not_utf8 = odt_content_xml("<text:p>X</text:p>").into_bytes();
    let x = not_utf8.iter().position(|&c| c == b'X').unwrap();
    not_utf8[x] = 0xFF;
    let odt_bad = {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let st = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.start_file("mimetype", st).unwrap();
        w.write_all(ODT_MIME.as_bytes()).unwrap();
        w.start_file("content.xml", st).unwrap();
        w.write_all(&not_utf8).unwrap();
        w.finish().unwrap().into_inner()
    };
    assert_eq!(OdtMap::parse(&odt_bad).unwrap_err(), ErrorCode::Corrupt);
    let no_content = {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let st = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.start_file("mimetype", st).unwrap();
        w.write_all(ODT_MIME.as_bytes()).unwrap();
        w.finish().unwrap().into_inner()
    };
    assert_eq!(OdtMap::parse(&no_content).unwrap_err(), ErrorCode::Corrupt);
}

#[test]
fn deep_nesting_is_refused_not_overflowed() {
    let n = 100_000;
    let body = format!("<text:p>{}가{}</text:p>", "<text:span>".repeat(n), "</text:span>".repeat(n));
    let odt = make_odt_with_content(&odt_content_xml(&body));
    assert_eq!(OdtMap::parse(&odt).unwrap_err(), ErrorCode::Corrupt);
    // 한도 안은 열린다.
    let ok = MAX_XML_DEPTH - 10;
    let body = format!("<text:p>{}가{}</text:p>", "<text:span>".repeat(ok), "</text:span>".repeat(ok));
    let map = OdtMap::parse(&make_odt_with_content(&odt_content_xml(&body))).unwrap();
    assert_eq!(shown(&map)[0].plain_text, "가");
    assert!(shown(&map)[0].editable);
}

#[test]
fn doctype_entity_refused() {
    let xml = odt_content_xml("<text:p>&xxe;</text:p>").replacen(
        "<office:document-content",
        "<!DOCTYPE office:document-content [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]>\n<office:document-content",
        1,
    );
    assert_eq!(OdtMap::parse(&make_odt_with_content(&xml)).unwrap_err(), ErrorCode::Corrupt);
    // 내부 부분 집합 없는 DOCTYPE은 읽되 바깥 것을 풀지 않는다.
    let xml = odt_content_xml("<text:p>가</text:p>").replacen(
        "<office:document-content",
        "<!DOCTYPE office:document-content SYSTEM \"http://example.invalid/x.dtd\">\n<office:document-content",
        1,
    );
    let map = OdtMap::parse(&make_odt_with_content(&xml)).unwrap();
    assert_eq!(shown(&map)[0].plain_text, "가");
    assert_covers(&map, xml.as_bytes());
}

#[test]
fn wrong_mimetype_refused() {
    let content = odt_content_xml("<text:p>가</text:p>");
    for mime in [
        "application/vnd.oasis.opendocument.spreadsheet",
        "application/vnd.oasis.opendocument.text-template",
        "application/vnd.oasis.opendocument.text-master",
        "",
    ] {
        let odt = make_odt_parts(mime, ODT_MANIFEST, &content);
        assert_eq!(OdtMap::parse(&odt).unwrap_err(), ErrorCode::UnsupportedFormat, "{mime}");
    }
    // mimetype 항목이 없음.
    let no_mime = {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let st = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.start_file("content.xml", st).unwrap();
        w.write_all(content.as_bytes()).unwrap();
        w.finish().unwrap().into_inner()
    };
    assert_eq!(OdtMap::parse(&no_mime).unwrap_err(), ErrorCode::UnsupportedFormat);
}

#[test]
fn empty_paragraph_element_has_empty_inner() {
    let xml = odt_content_xml("<text:p text:style-name=\"P1\" /><text:p></text:p><text:p><text:span>감쌈</text:span></text:p><text:p> <text:span>아님</text:span></text:p>");
    let map = OdtMap::parse(&make_odt_with_content(&xml)).unwrap();
    let f = shown(&map);
    assert!(f[0].empty_element);
    assert!(f[0].inner_range.is_empty());
    assert_eq!(f[0].inner_range.start, f[0].range.end);
    assert_eq!(&xml[f[0].open_tag.clone()], "<text:p text:style-name=\"P1\" />");
    assert!(f[0].editable);
    assert_eq!(f[0].plain_text, "");
    assert!(!f[1].empty_element);
    assert!(f[1].inner_range.is_empty());
    assert_eq!(map.blocks()[0].1, BuildBlock::Para { text: String::new() });
    // 첫 span이 안쪽 전체를 감쌌는지.
    let outer = f[2].outer_span.as_ref().expect("감싼 span");
    assert_eq!(&xml[outer.open.clone()], "<text:span>");
    assert_eq!(&xml[outer.close.clone()], "</text:span>");
    assert!(f[3].outer_span.is_none());
    assert!(f[1].outer_span.is_none());
}
