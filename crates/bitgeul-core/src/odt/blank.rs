//! 빈 새 ODT 문서(O1). 파일을 읽지 않고 코드에서 짓는다. 시각·만든 사람·컴퓨터 정보를 넣지 않아 늘 같은 바이트다.
//!
//! 모양은 새 hwpx(rhwp 빈 문서, `blank.rs`)와 같은 결이다: A4 세로, 함초롬바탕 10pt, 줄 간격 160%, 양쪽 정렬. 한글의 본문은
//! 위·아래 여백 안쪽에 머리말·꼬리말 자리(15mm)를 더 비우므로, 머리말이 없는 ODT에서는 그 합(위 35mm, 아래 30mm)을 여백으로 적어
//! 본문 넓이를 맞춘다. 글꼴은 이름만 적는다(기술문서 "글꼴 이름은 바꾸지 않는다"). 제목 크기는 앱의 기본 스타일 시트와 같다.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::read::{CONTENT_XML, MANIFEST_XML, MIMETYPE, ODT_MIME};
use crate::protocol::ErrorCode;

/// 본문 글꼴 이름.
const BODY_FONT: &str = "함초롬바탕";
/// 제목 1~6 글자 크기(pt). 앱의 기본 스타일 시트(`engine/build.rs`의 `HEADING_SIZES`)와 같게 둔다.
const HEADING_PT: [u32; 6] = [24, 20, 16, 14, 12, 11];
/// 목록 수준 수와 한 수준의 들여쓰기(mm).
const LIST_LEVELS: usize = 10;
const LIST_STEP: f32 = 6.0;

const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const NS: &str = concat!(
    " xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"",
    " xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\"",
    " xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"",
    " xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"",
    " xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\"",
    " xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\"",
    " xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"",
    " xmlns:xlink=\"http://www.w3.org/1999/xlink\"",
    " office:version=\"1.3\"",
);

/// 빈 문단 하나가 든 `.odt` 바이트.
pub fn new_doc() -> Result<Vec<u8>, ErrorCode> {
    let fonts = format!(
        "<office:font-face-decls><style:font-face style:name=\"{BODY_FONT}\" svg:font-family=\"{BODY_FONT}\" \
         style:font-family-generic=\"roman\" style:font-pitch=\"variable\"/></office:font-face-decls>"
    );
    let content = format!(
        "{XML_HEAD}<office:document-content{NS}>{fonts}<office:automatic-styles/><office:body><office:text>\
         <text:p text:style-name=\"Standard\"/></office:text></office:body></office:document-content>"
    );
    let meta = format!(
        "{XML_HEAD}<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" office:version=\"1.3\">\
         <office:meta><meta:generator>Bitgeul</meta:generator></office:meta></office:document-meta>"
    );
    let entry = |path: &str, mime: &str| {
        format!("<manifest:file-entry manifest:full-path=\"{path}\" manifest:media-type=\"{mime}\"/>")
    };
    let manifest = format!(
        "{XML_HEAD}<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" \
         manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" \
         manifest:media-type=\"{ODT_MIME}\"/>{}{}{}</manifest:manifest>",
        entry(CONTENT_XML, "text/xml"),
        entry("styles.xml", "text/xml"),
        entry("meta.xml", "text/xml"),
    );
    let entries = [
        (MIMETYPE, ODT_MIME.to_owned()),
        (CONTENT_XML, content),
        ("styles.xml", styles(&fonts)),
        ("meta.xml", meta),
        (MANIFEST_XML, manifest),
    ];
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in entries {
        // `mimetype`은 첫 항목이고 압축하지 않는다(표준이 정한 꼴).
        let method = if name == MIMETYPE { CompressionMethod::Stored } else { CompressionMethod::Deflated };
        let opts = SimpleFileOptions::default().compression_method(method).last_modified_time(DateTime::default());
        w.start_file(name, opts).map_err(|_| ErrorCode::WriteFailed)?;
        w.write_all(body.as_bytes()).map_err(|_| ErrorCode::WriteFailed)?;
    }
    Ok(w.finish().map_err(|_| ErrorCode::WriteFailed)?.into_inner())
}

fn styles(fonts: &str) -> String {
    let mut s = format!("{XML_HEAD}<office:document-styles{NS}>{fonts}<office:styles>");
    s.push_str(&format!(
        "<style:default-style style:family=\"paragraph\">\
         <style:paragraph-properties fo:text-align=\"justify\" fo:line-height=\"160%\" fo:orphans=\"2\" fo:widows=\"2\" \
         style:tab-stop-distance=\"14mm\" style:writing-mode=\"page\"/>\
         <style:text-properties style:font-name=\"{BODY_FONT}\" fo:font-size=\"10pt\" fo:language=\"ko\" fo:country=\"KR\" \
         style:font-name-asian=\"{BODY_FONT}\" style:font-size-asian=\"10pt\" style:language-asian=\"ko\" \
         style:country-asian=\"KR\" style:font-name-complex=\"{BODY_FONT}\" style:font-size-complex=\"10pt\"/>\
         </style:default-style>\
         <style:style style:name=\"Standard\" style:family=\"paragraph\" style:class=\"text\"/>\
         <style:style style:name=\"Heading\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" \
         style:next-style-name=\"Standard\" style:class=\"text\"><style:paragraph-properties fo:margin-top=\"4mm\" \
         fo:margin-bottom=\"2mm\" fo:text-align=\"start\" fo:keep-with-next=\"always\"/><style:text-properties \
         fo:font-weight=\"bold\" style:font-weight-asian=\"bold\" style:font-weight-complex=\"bold\"/></style:style>"
    ));
    for (i, pt) in HEADING_PT.iter().enumerate() {
        let n = i + 1;
        s.push_str(&format!(
            "<style:style style:name=\"Heading_20_{n}\" style:display-name=\"Heading {n}\" style:family=\"paragraph\" \
             style:parent-style-name=\"Heading\" style:next-style-name=\"Standard\" style:default-outline-level=\"{n}\" \
             style:class=\"text\"><style:text-properties fo:font-size=\"{pt}pt\" style:font-size-asian=\"{pt}pt\" \
             style:font-size-complex=\"{pt}pt\"/></style:style>"
        ));
    }
    let list = |name: &str, shown: &str, level: &dyn Fn(usize) -> String| {
        let levels: String = (1..=LIST_LEVELS).map(level).collect();
        format!("<text:list-style style:name=\"{name}\" style:display-name=\"{shown}\">{levels}</text:list-style>")
    };
    let indent = |n: usize| {
        let left = LIST_STEP * n as f32;
        format!(
            "<style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\">\
             <style:list-level-label-alignment text:label-followed-by=\"listtab\" text:list-tab-stop-position=\"{left}mm\" \
             fo:text-indent=\"-{LIST_STEP}mm\" fo:margin-left=\"{left}mm\"/></style:list-level-properties>"
        )
    };
    s.push_str(&list("List_20_1", "List 1", &|n| {
        let mark = ["•", "◦", "▪"][(n - 1) % 3];
        format!(
            "<text:list-level-style-bullet text:level=\"{n}\" text:bullet-char=\"{mark}\">{}</text:list-level-style-bullet>",
            indent(n)
        )
    }));
    s.push_str(&list("Numbering_20_123", "Numbering 123", &|n| {
        format!(
            "<text:list-level-style-number text:level=\"{n}\" style:num-suffix=\".\" style:num-format=\"1\">{}\
             </text:list-level-style-number>",
            indent(n)
        )
    }));
    s.push_str(
        "</office:styles><office:automatic-styles><style:page-layout style:name=\"A4\"><style:page-layout-properties \
         fo:page-width=\"210mm\" fo:page-height=\"297mm\" style:print-orientation=\"portrait\" fo:margin-top=\"35mm\" \
         fo:margin-bottom=\"30mm\" fo:margin-left=\"30mm\" fo:margin-right=\"30mm\" style:writing-mode=\"lr-tb\"/>\
         </style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name=\"Standard\" \
         style:page-layout-name=\"A4\"/></office:master-styles></office:document-styles>",
    );
    s
}
