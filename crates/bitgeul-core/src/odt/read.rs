//! ODT 읽기와 원문 지도(첫 바퀴 F1). `.odt` 묶음의 `content.xml`을 트리로 풀었다 다시 쓰지 않고, 바이트 범위로
//! 조각을 기억한다. 다음 과제(F2)가 고친 조각의 안쪽만 바꿔 끼우고 나머지 바이트와 다른 zip 항목은 그대로 둔다.
//!
//! 지도(`OdtMap::spans`):
//! - `office:body > office:text` **바로 아래 요소마다** 조각(`Span::Frag`) 하나. 그 사이의 공백·주석은 빈틈.
//! - `office:text` 여는 태그까지(문서 머리, 자동 스타일)와 닫는 태그부터(꼬리)는 통째로 빈틈.
//! - 구간을 차례로 이으면 `content.xml` 바이트와 정확히 같다. 열 때마다 검사하고 어긋나면 `CORRUPT`.
//!
//! 표(`table:table`)는 잠긴 조각 하나이고, 칸마다 그 안쪽만 덮는 작은 지도를 따로 짓는다(`table.rs`). 칸 안의 문단은 본문과 같은
//! 규칙(`Flow`)으로 조각이 된다.
//!
//! 조각 종류: `text:p` → `P`, `text:h` → `H{level}`(`text:outline-level`, 없거나 틀리면 1, 1~6으로 맞춤), 그 밖은 `Locked`.
//! `editable`은 `P`·`H`의 안쪽이 글·`text:span`(겹쳐도 됨)·`text:s`·`text:tab`·`text:line-break`·`text:soft-page-break`(넷은 빈 요소)뿐일 때만.
//! `text:soft-page-break`는 쓴 프로그램이 쪽이 바뀐 자리를 적어 둔 표시라 보이지 않고, 문단을 고쳐도 그 자리에 둔다.
//! 주석·처리 지시가 안쪽에 있어도 잠근다(바꿔 끼우면 사라지므로).
//!
//! 화면 글(`plain_text`) — ODF 1.2 6.1.2 "White Space Characters"를 따른다:
//! 1. 문단(`text:p`·`text:h`) 안 글의 공백 글자(공백·탭·CR·LF, 숫자 참조로 쓴 것 포함)가 이어지면 공백 하나로 본다.
//! 2. 문단 첫머리의 공백 글자와 끝의 공백 글자는 버린다.
//! 3. `text:s`는 `text:c`(없으면 1, `MAX_SPACE_RUN`까지) 수만큼 공백, `text:tab`은 탭, `text:line-break`는 줄바꿈이고
//!    이것들은 줄이거나 버리지 않는다(앞뒤 공백 글자는 1·2대로 따로 다룬다).
//! 4. 문단 밖의 글(요소 사이 들여쓰기)은 보이지 않는다. 각주(`text:note`)·메모(`office:annotation`)·그리기(`draw:*`)·
//!    변경 추적 묶음 안의 글은 넣지 않는다. 잠긴 조각은 안쪽 문단마다 줄바꿈, 표는 칸 사이 ` | `·줄 사이 줄바꿈(간단히. 표로 옮길
//!    수 없는 표만 이 글로 보인다).
//!
//! 묶음 한도: 입력 256MiB(`fsio::MAX_FILE_BYTES`), 항목 수 `MAX_ZIP_ENTRIES`, 풀린 `content.xml` `MAX_CONTENT_BYTES`
//! (넘으면 `TOO_LARGE`, 실제로 풀면서 세므로 거짓 크기를 적은 압축 폭탄도 막는다), `manifest.xml` `MAX_MANIFEST_BYTES`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Cursor, Read};
use std::ops::Range;
use std::sync::Arc;

use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive};

use super::lists::{ListAt, ListStyle, Lists};
use super::look::{Chain, Styles};
use super::object::{self, Picture};
use super::scan::{decode_text, local, Ev, EvKind, Walker};
use super::table::{self, OdtTable, Widths};
use crate::engine::looks::Looks;
use crate::engine::md_pic::PicTurn;
use crate::engine::BuildBlock;
use crate::protocol::ErrorCode;

/// ODT 글 문서의 `mimetype`.
pub const ODT_MIME: &str = "application/vnd.oasis.opendocument.text";
/// 묶음 항목 수 한도.
pub const MAX_ZIP_ENTRIES: usize = 10_000;
/// 풀린 `content.xml` 한도(파일 읽기 한도와 같다).
pub const MAX_CONTENT_BYTES: u64 = crate::fsio::MAX_FILE_BYTES;
/// 풀린 `META-INF/manifest.xml` 한도.
pub const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
/// `mimetype` 항목 한도.
const MAX_MIMETYPE_BYTES: u64 = 256;
/// `text:s`의 `text:c` 한도(넘으면 이 수로 맞춘다).
pub const MAX_SPACE_RUN: usize = 1_000;
/// 모든 조각의 화면 글을 합친 한도(`text:s`로 부풀리는 것을 막는다). 넘으면 `TOO_LARGE`.
pub const MAX_PLAIN_BYTES: usize = 256 * 1024 * 1024;

/// 한 문서에서 보이는 그림의 수와 바이트의 한도. 넘는 그림은 잠긴 빈 문단으로 보인다.
const MAX_PICTURES: usize = 300;
const MAX_PICTURE_BYTES: u64 = 100 << 20;

pub const CONTENT_XML: &str = "content.xml";
const STYLES_XML: &str = "styles.xml";
pub const MANIFEST_XML: &str = "META-INF/manifest.xml";
pub const MIMETYPE: &str = "mimetype";

/// 보일 글이 없는 선언 요소. 지도에는 조각으로 두되 블록으로 내보내지 않는다(종이에 빈 줄이 생기지 않게).
const DECLS: &[&str] = &[
    "office:forms",
    "text:tracked-changes",
    "text:variable-decls",
    "text:sequence-decls",
    "text:user-field-decls",
    "text:dde-connection-decls",
    "text:alphabetical-index-auto-mark-file",
    "text:soft-page-break",
    "table:calculation-settings",
    "table:content-validations",
    "table:label-ranges",
    "table:named-expressions",
    "table:database-ranges",
    "table:data-pilot-tables",
    "table:consolidation",
    "table:dde-links",
];

/// `editable` 문단 안에 와도 되는 요소.
const INLINE_OK: &[&str] = &["text:span", "text:s", "text:tab", "text:line-break", PAGE_MARK];
/// LibreOffice가 쪽이 바뀐 자리를 적어 둔 표시. 보이지 않고, 열 때마다 새로 정해진다.
const PAGE_MARK: &str = "text:soft-page-break";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FragKind {
    /// `text:p`.
    P,
    /// `text:h`. `level`은 1~6.
    H { level: u8 },
    /// 그 밖의 요소(목록·표·구역·그리기·선언 등). 보이기만 한다.
    Locked,
}

/// 안쪽 전체를 감싼 첫 `text:span`의 여는·닫는 태그 범위.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OuterSpan {
    pub open: Range<usize>,
    pub close: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frag {
    /// 요소 전체(여는 태그부터 닫는 태그까지).
    pub range: Range<usize>,
    /// 여는 태그(빈 요소면 `/>`까지).
    pub open_tag: Range<usize>,
    /// 여는 태그 뒤부터 닫는 태그 앞까지. 빈 요소(`<text:p/>`)면 `range.end..range.end`인 빈 범위이고
    /// `empty_element`가 참이다 — 고쳐 쓸 때는 여는·닫는 태그로 풀어 써야 한다.
    pub inner_range: Range<usize>,
    pub empty_element: bool,
    /// 원문의 요소 이름(`text:p` 등, 접두어 그대로). 닫는 태그를 쓸 때 쓴다.
    pub qname: String,
    pub kind: FragKind,
    /// `range` 바이트의 SHA-256.
    pub hash: [u8; 32],
    pub plain_text: String,
    pub editable: bool,
    /// 안쪽 전체가 `text:span` 하나로 감싸였으면 그 태그들(쪽 자리 표시 말고 다른 것은 공백 하나도 없음).
    pub outer_span: Option<OuterSpan>,
    /// 종이에 블록으로 보이는가(선언 요소는 아님).
    pub shown: bool,
    /// 문단 스타일 이름(`text:style-name`, 푼 값). 없으면 `None`.
    pub style: Option<String>,
    /// 목록 안의 문단이면 그 자리.
    pub list: Option<ListAt>,
    /// 화면 글의 구간마다 (글자 수, 감싼 글자 스타일들). 문단·제목만 쓴다(화면의 모양, `look.rs`). 글이 없으면 빈 줄에 보이는 스타일이
    /// 있을 때만 길이 0인 구간 하나다.
    pub(super) runs: Vec<(u32, Chain)>,
}

impl Frag {
    /// 이 조각의 원문 `xml` 안에서 여는 태그 `<name`의 수.
    pub(crate) fn count_in(&self, xml: &[u8], name: &[u8]) -> u32 {
        let own = xml.get(self.range.clone()).unwrap_or(&[]);
        own.windows(name.len() + 1).filter(|w| w[0] == b'<' && w[1..] == *name).count() as u32
    }
}

// 구간은 거의 모두 조각이라 상자에 담아도 줄지 않는다.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// 그대로 둘 바이트(문서 머리·꼬리, 조각 사이 공백·주석).
    Gap(Range<usize>),
    Frag(Frag),
}

impl Span {
    pub fn range(&self) -> Range<usize> {
        match self {
            Span::Gap(r) => r.clone(),
            Span::Frag(f) => f.range.clone(),
        }
    }
}

/// zip 안의 `content.xml` 항목(F2가 이 자리에 새로 쓴다. 다른 항목은 원문 zip에서 그대로 베낀다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentEntry {
    /// 묶음 안 이름(그대로).
    pub name: String,
    /// 묶음 안 차례(0부터).
    pub index: usize,
    pub compression: CompressionMethod,
}

#[derive(Debug, Clone)]
pub struct OdtMap {
    pub spans: Vec<Span>,
    pub content: ContentEntry,
    /// `mimetype`이 첫 항목이고 압축하지 않았는가(표준이 정한 꼴. 읽기는 아니어도 받는다).
    pub mimetype_first_stored: bool,
    /// `content.xml` 글(칸 지도도 문서 전체를 함께 쓴다. 범위는 모두 여기 안의 자리다).
    xml: Arc<str>,
    blocks: Blocks,
    /// 표로 옮긴 표들(`spans` 안의 자리 → 표). 칸 지도에는 없다.
    tables: BTreeMap<usize, OdtTable>,
    /// 그림 하나만 든 문단들. 칸 지도에는 없다.
    pictures: BTreeMap<usize, Picture>,
    /// 푼 목록들. 칸 지도에는 없다.
    pub(super) lists: Arc<Lists>,
    /// 묶음의 목록(`manifest.xml`). 새 파일을 더할 수 있는 꼴일 때만.
    pub(super) manifest: Option<Arc<Manifest>>,
    /// 조각에 걸린 이름공간(접두어, URI).
    pub(super) ns: Namespaces,
    /// `office:text`가 빈 요소(`<office:text/>`)인가 — 본문을 넣을 자리가 없다.
    pub(super) no_body: bool,
    /// 쪽·단을 나누는 문단 자동 스타일.
    breaking: Breaking,
    /// `content.xml`만 바꾼 묶음을 다시 짓고 다른 항목이 그대로인지 열 때 해 보았는가. 거짓이면 고친 것을 저장할 수 없으므로
    /// `can_edit`·`can_write`가 늘 거절한다.
    pub(super) rewritable: bool,
    /// 화면에 짓지 않는 글(각주·미주·글상자, `styles.xml`의 머리글·바닥글)이 든 문단 수.
    unseen: usize,
    /// 글이나 쪽 번호가 든 머리말과 꼬리말의 수.
    head_foot: usize,
    styles: Arc<Styles>,
}

/// `META-INF/manifest.xml`과 새 파일의 줄을 더할 곳.
#[derive(Debug)]
pub(super) struct Manifest {
    /// 묶음 안 차례.
    pub index: usize,
    pub xml: String,
    /// 맨 끝 요소의 닫는 태그 자리.
    pub at: usize,
    /// `manifest:`의 접두어(콜론까지). 기본 이름공간이면 비었고, 그때는 속성에 쓸 접두어가 없어 더하지 못한다.
    pub prefix: String,
}

impl Manifest {
    fn read(index: usize, xml: String) -> Option<Manifest> {
        let mut w = Walker::new(&xml);
        let mut end = None;
        while let Some(ev) = w.next_ev().ok()? {
            if let (EvKind::Close { name, qname }, 0) = (&ev.kind, ev.depth) {
                let prefix = qname.strip_suffix("manifest").filter(|p| p.len() > 1 && name.ends_with(":manifest"))?;
                end = Some((ev.range.start, prefix.to_owned()));
            }
        }
        let (at, prefix) = end?;
        Some(Manifest { index, xml, at, prefix })
    }

    /// 적힌 파일들: (이름, 매체 종류).
    pub fn entries(xml: &str) -> Result<Vec<(String, String)>, ErrorCode> {
        let mut w = Walker::new(xml);
        let mut out = Vec::new();
        while let Some(ev) = w.next_ev()? {
            if let EvKind::Open { name, attrs, .. } = &ev.kind {
                if local(name) == "file-entry" {
                    let get = |k: &str| attrs.iter().find(|(n, _)| local(n) == k).map(|(_, v)| v.clone()).unwrap_or_default();
                    out.push((get("full-path"), get("media-type")));
                }
            }
        }
        Ok(out)
    }
}

/// 걸린 이름공간(접두어, URI).
pub(super) type Namespaces = Arc<[(String, String)]>;
type Breaking = Arc<HashMap<String, Break>>;

/// 쪽·단을 나누는 자동 스타일 하나.
#[derive(Debug)]
struct Break {
    parent: Option<String>,
    /// `style:style` 요소가 시작하는 자리.
    at: usize,
}

/// 본문 스타일을 모를 때 쓰는 스타일(ODF의 기본 문단 스타일).
pub(crate) const STANDARD: &str = "Standard";

impl OdtMap {
    /// `.odt` 묶음 바이트로 지도를 만든다.
    /// - 깨진 zip, `content.xml` 없음, 잘못된 XML·UTF-8, 너무 깊은 겹침 → `CORRUPT`.
    /// - 묶음·`content.xml`·`manifest.xml`이 한도를 넘음 → `TOO_LARGE`.
    /// - `mimetype`이 없거나 ODT 글 문서가 아님(다른 ODF 종류·서식 파일) → `UNSUPPORTED_FORMAT`.
    /// - `manifest.xml`에 `manifest:encryption-data`가 있음 → `ODT_ENCRYPTED`.
    pub fn parse(bytes: &[u8]) -> Result<OdtMap, ErrorCode> {
        let mut map = OdtMap::read(bytes, table::MAX_CELL_PARAS, &BTreeSet::new())?;
        map.rewritable = super::write::probe(bytes, &map);
        for t in map.tables.values_mut() {
            t.set_rewritable(map.rewritable);
        }
        Ok(map)
    }

    /// 칸 하나의 지도: `spans`가 칸 안쪽(`inner`)을 빈틈없이 덮는다. 나머지는 문서 지도의 것을 함께 쓴다.
    pub(super) fn cell(doc: &Head, ns: Namespaces, flow: Flow, inner_end: usize) -> OdtMap {
        let (spans, blocks, _) = flow.finish(inner_end);
        OdtMap {
            spans,
            content: doc.content.clone(),
            mimetype_first_stored: doc.mimetype_first_stored,
            xml: doc.xml.clone(),
            blocks,
            tables: BTreeMap::new(),
            pictures: BTreeMap::new(),
            lists: Arc::default(),
            manifest: None,
            ns,
            no_body: false,
            breaking: doc.breaking.clone(),
            rewritable: false,
            unseen: 0,
            head_foot: 0,
            styles: Arc::default(),
        }
    }

    /// 표 하나만 든 지도: `src`는 조각 `frag`의 자리에 놓을 표 요소다. 표로 읽을 수 없으면 `None`.
    pub(super) fn table_alone(&self, frag: usize, src: &str) -> Result<Option<OdtMap>, ErrorCode> {
        debug_assert!(self.table(frag).is_some());
        let mut w = Walker::with_ns(src, &self.ns);
        let mut flow = Flow::new(0, 0);
        while let Some(ev) = w.next_ev()? {
            flow.take(src, &ev)?;
        }
        let head = Head {
            xml: src.into(),
            content: self.content.clone(),
            mimetype_first_stored: self.mimetype_first_stored,
            breaking: self.breaking.clone(),
        };
        let mut map = OdtMap::cell(&head, self.ns.clone(), flow, src.len());
        let Some(i) = map.spans.iter().position(|s| matches!(s, Span::Frag(_))) else { return Ok(None) };
        let table = table::read(&head, &self.ns, 0..src.len(), &Widths::default(), &mut usize::MAX.clone())?;
        Ok(table.map(|t| {
            map.tables.insert(i, t);
            map
        }))
    }

    /// 글이나 쪽 번호가 든 머리말과 꼬리말의 수(화면에 보이지 않는다).
    pub(crate) fn head_foot(&self) -> usize {
        self.head_foot
    }

    /// 화면에 짓지 않는 글이 든 문단 수. `/공문`이 살피지 않은 글이 있다고 말할지 가린다.
    pub fn unseen(&self) -> usize {
        self.unseen
    }

    pub(super) fn set_rewritable(&mut self, yes: bool) {
        self.rewritable = yes;
    }

    /// 새 문단이 스타일 `name`을 이어받을 때 쓸 이름. 쪽·단을 나누는 자동 스타일이면 부모 스타일로 내린다(그대로 이어받으면
    /// 새 문단마다 새 쪽이 시작한다).
    pub(super) fn flowing_style(&self, name: &str) -> String {
        let mut name = name;
        // 부모가 서로를 가리키는 잘못된 문서에서도 끝난다.
        for _ in 0..=self.breaking.len() {
            match self.breaking.get(name).map(|b| &b.parent) {
                Some(Some(parent)) => name = parent,
                Some(None) => return STANDARD.to_owned(),
                None => return name.to_owned(),
            }
        }
        STANDARD.to_owned()
    }

    /// 쪽·단을 나누는 자동 스타일 `name`의 요소가 시작하는 자리. 그 부모까지 쪽을 나누는 드문 스타일은 `None`.
    pub(super) fn break_at(&self, name: &str) -> Option<usize> {
        let b = self.breaking.get(name)?;
        b.parent.as_ref().is_none_or(|p| !self.breaking.contains_key(p)).then_some(b.at)
    }

    /// `parse`에서 다시 짓기 시험만 뺀 것(저장본을 다시 읽을 때 쓴다). `room`은 진짜 표로 읽을 칸 문단 수의 한도다. 저장본은 고치며
    /// 늘어난 문단 때문에 표를 놓치지 않게 한도 없이 읽는다. 바이트(의 해시)가 `shut`에 든 목록은 풀지 않는다: 받은 문서에서 잠긴 목록은 앞의 목록을
    /// 고쳐 풀 수 있게 되었어도 저장본을 볼 때는 잠긴 조각이다(`shut_lists`).
    pub(super) fn read(bytes: &[u8], mut room: usize, shut: &BTreeSet<[u8; 32]>) -> Result<OdtMap, ErrorCode> {
        if bytes.len() as u64 > crate::fsio::MAX_FILE_BYTES {
            return Err(ErrorCode::TooLarge);
        }
        let mut z = ZipArchive::new(Cursor::new(bytes)).map_err(|_| ErrorCode::Corrupt)?;
        if z.len() > MAX_ZIP_ENTRIES {
            return Err(ErrorCode::Corrupt);
        }

        let mi = z.index_for_name(MIMETYPE).ok_or(ErrorCode::UnsupportedFormat)?;
        let (mime, mime_method) =
            read_entry(&mut z, mi, MAX_MIMETYPE_BYTES, ErrorCode::UnsupportedFormat)?;
        if mime.trim_ascii() != ODT_MIME.as_bytes() {
            return Err(ErrorCode::UnsupportedFormat);
        }
        let mimetype_first_stored = mi == 0 && mime_method == CompressionMethod::Stored;

        let mut manifest = None;
        if let Some(i) = z.index_for_name(MANIFEST_XML) {
            let (m, _) = read_entry(&mut z, i, MAX_MANIFEST_BYTES, ErrorCode::TooLarge)?;
            let m = String::from_utf8(m).map_err(|_| ErrorCode::Corrupt)?;
            if manifest_encrypted(&m)? {
                return Err(ErrorCode::OdtEncrypted);
            }
            manifest = Manifest::read(i, m).map(Arc::new);
        }

        let ci = z.index_for_name(CONTENT_XML).ok_or(ErrorCode::Corrupt)?;
        let (xml, compression) = read_entry(&mut z, ci, MAX_CONTENT_BYTES, ErrorCode::TooLarge)?;
        let xml = String::from_utf8(xml).map_err(|_| ErrorCode::Corrupt)?;
        let content = ContentEntry {
            name: CONTENT_XML.to_owned(),
            index: ci,
            compression,
        };
        // 알림 한 줄에 쓰는 수라, `styles.xml`을 읽지 못해도 문서는 연다.
        let styles = z.index_for_name(STYLES_XML).and_then(|i| read_entry(&mut z, i, MAX_CONTENT_BYTES, ErrorCode::TooLarge).ok());
        let styles = styles.and_then(|(v, _)| String::from_utf8(v).ok());
        let mut looks = Styles::default();
        styles.iter().for_each(|s| looks.read(s));
        looks.read(&xml);
        let Built { spans, mut blocks, tables: at, ns, no_body, breaking, widths, lists } = build(&xml, &looks, shut)?;
        let head = Head { xml: xml.into(), content, mimetype_first_stored, breaking: Arc::new(breaking) };
        let ns: Namespaces = ns.into();
        // 표로 옮길 수 있는 표는 글 블록 대신 표 블록으로 내보낸다.
        let mut tables = BTreeMap::new();
        for i in at {
            let Some(Span::Frag(f)) = spans.get(i) else { continue };
            let Some(t) = table::read(&head, &ns, f.range.clone(), &widths, &mut room)? else { continue };
            if let Ok(k) = blocks.binary_search_by_key(&i, |b| b.0) {
                blocks[k].1 = BuildBlock::Table(t.build());
            }
            tables.insert(i, t);
        }
        let pictures = spans.iter().enumerate().filter_map(|(i, s)| match s {
            Span::Frag(f) if f.kind == FragKind::P && f.list.is_none() => Some((i, object::read_pic(&head.xml, &ns, f)?)),
            _ => None,
        });
        let pictures = pictures.collect();
        let Head { xml, content, mimetype_first_stored, breaking } = head;
        let unseen = unseen_paras(&xml, |n| n == "text:note" || n.starts_with("draw:"))
            + styles.as_deref().map_or(0, |s| unseen_paras(s, |n| n.starts_with("style:header") || n.starts_with("style:footer")));
        let head_foot = styles.as_deref().map_or(0, filled_head_foot);
        let styles = Arc::new(looks);
        for c in tables.values_mut().flat_map(|t: &mut OdtTable| &mut t.cells) {
            Arc::make_mut(&mut c.map).styles = styles.clone();
        }
        let map = OdtMap { spans, content, mimetype_first_stored, xml, blocks, tables, pictures, lists: Arc::new(lists), manifest, ns, no_body, breaking, rewritable: false, unseen, head_foot, styles };
        if !map.covers_exactly() {
            return Err(ErrorCode::Corrupt);
        }
        Ok(map)
    }

    /// 풀지 않은 목록들의 바이트 해시.
    pub(super) fn shut_lists(&self) -> BTreeSet<[u8; 32]> {
        let shut = |f: &&Frag| self.lists.shut.contains_key(&f.range.start);
        self.spans.iter().filter_map(|s| if let Span::Frag(f) = s { Some(f) } else { None }).filter(shut).map(|f| f.hash).collect()
    }

    /// 화면에 입힐 모양. 블록 차례는 `blocks`와 같다.
    pub(crate) fn looks(&self) -> (Looks, Vec<super::look::Root>) {
        super::look::looks(self, &self.styles)
    }

    pub(super) fn styles(&self) -> &Styles {
        &self.styles
    }

    /// `content.xml` 원래 바이트.
    pub fn content_xml(&self) -> &[u8] {
        self.xml.as_bytes()
    }

    /// `content.xml` 글.
    pub(super) fn xml(&self) -> &str {
        &self.xml
    }

    /// `spans[i]`가 표로 옮긴 표면 그 표. 표로 옮길 수 없는 표(칸이 어긋남, 너무 큼)는 `None`이고 글로만 보인다.
    pub fn table(&self, i: usize) -> Option<&OdtTable> {
        self.tables.get(&i)
    }

    /// `spans[i]`가 그림 하나만 든 문단이면 그 그림.
    pub fn picture(&self, i: usize) -> Option<&Picture> {
        self.pictures.get(&i)
    }

    /// 그 그림이 잘리고 돌아간 모양. 바르게 옮길 수 없는 꼴이면 `None`이다.
    pub(crate) fn picture_turn(&self, i: usize) -> Option<PicTurn> {
        object::turn_of(&self.styles, self.picture(i)?)
    }

    /// 화면에 보일 그림들의 바이트(조각 → 바이트). `bytes`는 이 지도를 만든 묶음이다. 읽지 못한 것과 한도를 넘는 것은 들지 않는다.
    pub(crate) fn picture_bytes(&self, bytes: &[u8]) -> BTreeMap<usize, Arc<[u8]>> {
        let mut out = BTreeMap::new();
        let Ok(mut z) = ZipArchive::new(Cursor::new(bytes)) else { return out };
        let mut known: HashMap<&str, Arc<[u8]>> = HashMap::new();
        let mut room = MAX_PICTURE_BYTES;
        for (i, p) in self.pictures.iter().take(MAX_PICTURES) {
            let got = match known.get(p.file.as_str()) {
                Some(b) => b.clone(),
                None => {
                    let Some(k) = z.index_for_name(&p.file) else { continue };
                    let Ok((b, _)) = read_entry(&mut z, k, room, ErrorCode::TooLarge) else { continue };
                    room -= b.len() as u64;
                    let b: Arc<[u8]> = b.into();
                    known.insert(&p.file, b.clone());
                    b
                }
            };
            out.insert(*i, got);
        }
        out
    }

    /// `spans[i]`가 쪽을 나누거나 쪽 모양을 정하는 표인가.
    pub(super) fn breaking_table(&self, i: usize) -> bool {
        let Some(f) = self.frag(i).filter(|_| self.tables.contains_key(&i)) else { return false };
        let mut w = Walker::with_ns(&self.xml[f.open_tag.clone()], &self.ns);
        let Ok(Some(Ev { kind: EvKind::Open { attrs, .. }, .. })) = w.next_ev() else { return false };
        attrs.iter().any(|(n, v)| n == "table:style-name" && self.breaking.contains_key(&table_key(v)))
    }

    /// 구간 하나의 원문 바이트.
    pub fn slice(&self, span: &Span) -> &[u8] {
        self.xml.as_bytes().get(span.range()).unwrap_or(&[])
    }

    /// 구간을 차례로 이은 바이트. 늘 `content.xml`과 같다.
    pub fn concat(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.xml.len());
        for span in &self.spans {
            out.extend_from_slice(self.slice(span));
        }
        out
    }

    /// `spans[i]`가 조각이면 그 조각.
    pub fn frag(&self, i: usize) -> Option<&Frag> {
        match self.spans.get(i) {
            Some(Span::Frag(f)) => Some(f),
            _ => None,
        }
    }

    /// 종이에 보일 블록(C2가 받는다). 앞 수는 `spans` 안의 조각 자리다. 선언 요소는 내보내지 않으므로
    /// 블록 번호와 조각 번호는 1:1이 아니다 — 블록 번호 → 조각 자리는 이 짝으로 찾는다.
    pub fn blocks(&self) -> Vec<(usize, BuildBlock)> {
        self.blocks.clone()
    }

    fn covers_exactly(&self) -> bool {
        let mut cursor = 0;
        for span in &self.spans {
            let r = span.range();
            if r.start != cursor || r.end < r.start || self.xml.get(r.clone()).is_none() {
                return false;
            }
            if let Span::Frag(f) = span {
                let inside = |x: &Range<usize>| r.start <= x.start && x.start <= x.end && x.end <= r.end;
                if !inside(&f.inner_range) || !inside(&f.open_tag) {
                    return false;
                }
            }
            cursor = r.end;
        }
        cursor == self.xml.len()
    }
}

/// 항목 하나를 한도 안에서 푼다. 한도를 넘으면 `over`, zip 오류는 `CORRUPT`. zip 단위 암호는 `ODT_ENCRYPTED`.
fn read_entry(
    z: &mut ZipArchive<Cursor<&[u8]>>,
    i: usize,
    limit: u64,
    over: ErrorCode,
) -> Result<(Vec<u8>, CompressionMethod), ErrorCode> {
    if z.by_index_raw(i).map_err(|_| ErrorCode::Corrupt)?.encrypted() {
        return Err(ErrorCode::OdtEncrypted);
    }
    let f = z.by_index(i).map_err(|_| ErrorCode::Corrupt)?;
    if f.size() > limit {
        return Err(over);
    }
    let method = f.compression();
    let mut v = Vec::new();
    f.take(limit + 1).read_to_end(&mut v).map_err(|_| ErrorCode::Corrupt)?;
    if v.len() as u64 > limit {
        return Err(over);
    }
    Ok((v, method))
}

/// 글이나 칸(쪽 번호 따위)이 든 머리말과 꼬리말의 수.
fn filled_head_foot(xml: &str) -> usize {
    let part = |n: &str| matches!(n, "style:header" | "style:header-left" | "style:header-first" | "style:footer" | "style:footer-left" | "style:footer-first");
    let mut w = Walker::new(xml);
    // 열린 머리말이나 꼬리말의 깊이와, 무엇이 들었는가.
    let (mut open, mut count) = (None, 0);
    while let Ok(Some(ev)) = w.next_ev() {
        match &ev.kind {
            EvKind::Open { name, empty: false, .. } if open.is_none() && part(name) => open = Some((ev.depth, false)),
            EvKind::Open { name, .. } => {
                if let Some(o) = &mut open {
                    o.1 |= name.starts_with("draw:") || name.starts_with("text:page-");
                }
            }
            EvKind::Close { .. } if open.is_some_and(|o| o.0 == ev.depth) => count += usize::from(open.take().is_some_and(|o| o.1)),
            EvKind::Text | EvKind::CData { .. } => {
                if let Some(o) = &mut open {
                    o.1 |= xml.get(ev.range.clone()).is_some_and(|t| !t.trim().is_empty());
                }
            }
            _ => {}
        }
    }
    count
}

/// `hidden`인 요소 안에서 보이는 글이 든 문단 수. 쪽 번호·날짜 칸, 메모, 지운 글은 글로 치지 않는다.
fn unseen_paras(xml: &str, hidden: fn(&str) -> bool) -> usize {
    let dropped = |n: &str| {
        matches!(n, "office:annotation" | "text:tracked-changes" | "text:page-number" | "text:page-count" | "text:date" | "text:time")
    };
    let mut w = Walker::new(xml);
    // 열린 요소마다: (숨은 요소, 버리는 요소, 문단, 이미 셈).
    let mut open: Vec<(bool, bool, bool, bool)> = Vec::new();
    let mut count = 0;
    while let Ok(Some(ev)) = w.next_ev() {
        match ev.kind {
            EvKind::Open { name, empty: false, .. } => {
                let para = matches!(name.as_str(), "text:p" | "text:h");
                open.push((hidden(&name), dropped(&name), para, false));
            }
            EvKind::Close { .. } => {
                open.pop();
            }
            EvKind::Text | EvKind::CData { .. } => {
                if xml.get(ev.range.clone()).is_none_or(|t| t.trim().is_empty()) || open.iter().any(|e| e.1) {
                    continue;
                }
                let Some(from) = open.iter().position(|e| e.0) else { continue };
                let Some(para) = open[from..].iter_mut().rev().find(|e| e.2) else { continue };
                count += usize::from(!std::mem::replace(&mut para.3, true));
            }
            _ => {}
        }
    }
    count
}

/// `manifest.xml`에 `manifest:encryption-data`가 있는가. XML이 깨졌으면 `CORRUPT`.
fn manifest_encrypted(xml: &str) -> Result<bool, ErrorCode> {
    let mut w = Walker::new(xml);
    let mut found = false;
    while let Some(ev) = w.next_ev()? {
        if let EvKind::Open { name, .. } = &ev.kind {
            if local(name) == "encryption-data" {
                found = true;
            }
        }
    }
    Ok(found)
}

fn sha256(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

/// 지금 짓는 조각.
struct Building {
    start: usize,
    open_tag: Range<usize>,
    qname: String,
    name: String,
    kind: FragKind,
    style: Option<String>,
    editable: bool,
    text: Collect,
    /// 조각 바로 안의 낱말 수(닫는 태그 빼고).
    direct: usize,
    /// 첫 바로 안 낱말이 `text:span` 여는 태그면 그 범위, 닫히면 닫는 태그 범위.
    first_span: Option<(Range<usize>, Option<Range<usize>>)>,
}

/// 블록과 그 조각 자리(`spans` 안).
type Blocks = Vec<(usize, BuildBlock)>;

/// 문서 지도와 칸 지도가 함께 쓰는 것(`OdtMap`의 같은 이름 칸).
pub(super) struct Head {
    pub xml: Arc<str>,
    content: ContentEntry,
    mimetype_first_stored: bool,
    breaking: Breaking,
}

/// `build`가 읽은 것(`OdtMap`의 같은 이름 칸).
#[derive(Default)]
struct Built {
    spans: Vec<Span>,
    blocks: Blocks,
    /// `table:table` 조각들의 자리.
    tables: Vec<usize>,
    ns: Vec<(String, String)>,
    no_body: bool,
    breaking: HashMap<String, Break>,
    widths: Widths,
    lists: Lists,
}

/// `Breaking`에서 표 스타일의 열쇠. 스타일 이름에는 `/`가 올 수 없어 문단 스타일과 섞이지 않는다.
fn table_key(name: &str) -> String {
    format!("table/{name}")
}

/// 자동 스타일 묶음에서 쪽·단을 나누는 문단 스타일을 모은다(문서 머리의 여는 태그마다 부른다).
/// `at`은 그 태그의 자리, `open`은 지금 열린 문단 스타일 (이름, 부모, 자리).
fn note_break(
    name: &str,
    attrs: &[(String, String)],
    at: usize,
    open: &mut Option<(String, Option<String>, usize)>,
    breaking: &mut HashMap<String, Break>,
) {
    let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.trim());
    let breaks = match name {
        "style:style" => {
            *open = match (get("style:family"), get("style:name")) {
                (Some("paragraph"), Some(n)) => Some((n.to_owned(), get("style:parent-style-name").map(str::to_owned), at)),
                (Some("table"), Some(n)) => Some((table_key(n), None, at)),
                _ => None,
            };
            get("style:master-page-name").is_some_and(|m| !m.is_empty())
        }
        "style:paragraph-properties" | "style:table-properties" => {
            ["fo:break-before", "fo:break-after"].iter().any(|k| get(k).is_some_and(|v| v != "auto"))
        }
        _ => false,
    };
    if let (true, Some((n, parent, at))) = (breaks, open.as_ref()) {
        breaking.insert(n.clone(), Break { parent: parent.clone(), at: *at });
    }
}

/// 원문 지도 짓기: `content.xml` 글 → 구간·블록과 쓰기에 쓸 것.
fn build(xml: &str, styles: &Styles, shut: &BTreeSet<[u8; 32]>) -> Result<Built, ErrorCode> {
    let mut w = Walker::new(xml);
    let mut built = Built::default();
    let mut open_style = None;
    // 이름 스택(뿌리부터, 본문 안은 빼고). `office:text`의 부모가 `office:body`인지 보려고 둔다.
    let mut names: Vec<String> = Vec::new();
    // 열린 `office:text`의 안쪽.
    let mut flow: Option<Flow> = None;
    let mut done: Option<Flow> = None;

    while let Some(ev) = w.next_ev()? {
        if let Some(f) = flow.as_mut() {
            if ev.depth >= f.depth {
                f.take(xml, &ev)?;
                continue;
            }
            // `office:text`가 닫혔다. 꼬리는 끝에서 한꺼번에 빈틈으로.
            done = flow.take();
        }
        match &ev.kind {
            EvKind::Open { name, attrs, empty, .. } => {
                let before = done.is_none() && !built.no_body;
                if before && name == "office:text" && names.last().is_some_and(|n| n == "office:body") {
                    built.no_body = *empty;
                    if !*empty {
                        built.ns = w.ns_in_scope().to_vec();
                        // 머리 빈틈: 문서 처음부터 `office:text` 여는 태그 끝까지.
                        let mut f = Flow::new(ev.range.end, ev.depth + 1);
                        f.spans.push(Span::Gap(0..ev.range.end));
                        f.styles = Some(&styles.lists);
                        f.shut = Some(shut).filter(|s| !s.is_empty());
                        flow = Some(f);
                    }
                }
                if before && names.iter().any(|n| n == "office:automatic-styles") {
                    note_break(name, attrs, ev.range.start, &mut open_style, &mut built.breaking);
                    built.widths.note(name, attrs);
                }
                if !*empty {
                    names.push(name.clone());
                }
            }
            EvKind::Close { .. } => {
                names.pop();
            }
            _ => {}
        }
    }
    let flow = match done {
        Some(f) => f,
        None if built.no_body => Flow::new(0, 0),
        None => return Err(ErrorCode::Corrupt),
    };
    let mut flow = flow;
    built.lists = std::mem::take(&mut flow.lists);
    let (spans, blocks, tables) = flow.finish(xml.len());
    Ok(Built { spans, blocks, tables, ..built })
}

/// 한 묶음(본문, 표 칸)의 안쪽을 조각과 빈틈으로 나눈다: 바로 아래 요소마다 조각 하나.
pub(super) struct Flow<'s> {
    spans: Vec<Span>,
    blocks: Blocks,
    /// `table:table` 조각들의 자리.
    tables: Vec<usize>,
    /// 바로 아래 요소들의 `Ev::depth`.
    depth: usize,
    /// 여기까지 구간으로 덮었다.
    cursor: usize,
    cur: Option<Building>,
    plain_total: usize,
    /// 목록을 풀 때 볼 목록 스타일들. 칸 안에서는 풀지 않는다.
    styles: Option<&'s BTreeMap<String, ListStyle>>,
    /// 풀지 않을 목록들의 바이트 해시.
    shut: Option<&'s BTreeSet<[u8; 32]>>,
    /// 열린 맨 위 목록의 낱말들.
    held: Vec<Ev>,
    lists: Lists,
    /// 지금 푸는 목록 문단의 자리.
    at: Option<ListAt>,
}

impl<'s> Flow<'s> {
    pub fn new(start: usize, depth: usize) -> Flow<'s> {
        Flow { spans: Vec::new(), blocks: Vec::new(), tables: Vec::new(), depth, cursor: start, cur: None, plain_total: 0, styles: None, shut: None, held: Vec::new(), lists: Lists::default(), at: None }
    }

    /// 묶음 안의 낱말 하나(묶음 자신의 여는·닫는 태그는 오지 않는다).
    pub fn take(&mut self, xml: &str, ev: &Ev) -> Result<(), ErrorCode> {
        let Some(styles) = self.styles.filter(|_| self.cur.is_none()) else { return self.one(xml, ev) };
        let opens = matches!(&ev.kind, EvKind::Open { name, empty: false, .. } if name == "text:list");
        if self.held.is_empty() && !opens {
            return self.one(xml, ev);
        }
        self.held.push(ev.clone());
        if !(matches!(ev.kind, EvKind::Close { .. }) && ev.depth == self.depth) {
            return Ok(());
        }
        let (evs, depth) = (std::mem::take(&mut self.held), self.depth);
        self.styles = None;
        let bytes = || evs.first().zip(evs.last()).and_then(|(a, b)| xml.as_bytes().get(a.range.start..b.range.end));
        let shut = self.shut.is_some_and(|s| bytes().is_some_and(|b| s.contains(&sha256(b))));
        match self.lists.explode(styles, xml, &evs, shut) {
            None => evs.iter().try_for_each(|ev| self.one(xml, ev))?,
            Some(items) => {
                for item in items {
                    self.depth = evs[item.evs.start].depth;
                    self.at = Some(item.at);
                    evs[item.evs].iter().try_for_each(|ev| self.one(xml, ev))?;
                }
                (self.depth, self.at) = (depth, None);
            }
        }
        self.styles = Some(styles);
        Ok(())
    }

    /// `take`와 같고 목록을 풀지 않는다.
    fn one(&mut self, xml: &str, ev: &Ev) -> Result<(), ErrorCode> {
        if let Some(b) = self.cur.as_mut() {
            if !(matches!(ev.kind, EvKind::Close { .. }) && ev.depth == self.depth) {
                return feed(b, ev, xml, self.depth);
            }
            let Some(b) = self.cur.take() else { return Err(ErrorCode::Corrupt) };
            let outer_span = match &b.first_span {
                Some((open, Some(close))) if b.direct == 1 && close.end == ev.range.start => {
                    Some(OuterSpan { open: open.clone(), close: close.clone() })
                }
                _ => None,
            };
            let inner = b.open_tag.end..ev.range.start;
            return self.push(xml, b.start..ev.range.end, inner, false, b, outer_span);
        }
        let EvKind::Open { qname, name, attrs, empty } = &ev.kind else { return Ok(()) };
        let kind = match name.as_str() {
            "text:p" => FragKind::P,
            "text:h" => FragKind::H { level: outline_level(attrs) },
            _ => FragKind::Locked,
        };
        let mut b = Building {
            start: ev.range.start,
            open_tag: ev.range.clone(),
            qname: qname.clone(),
            name: name.clone(),
            kind,
            style: attrs.iter().find(|(n, _)| n == "text:style-name").map(|(_, v)| v.clone()),
            editable: kind != FragKind::Locked,
            text: Collect::default(),
            direct: 0,
            first_span: None,
        };
        b.text.open(name, attrs, *empty);
        if *empty {
            let r = ev.range.clone();
            return self.push(xml, r.clone(), r.end..r.end, true, b, None);
        }
        self.cur = Some(b);
        Ok(())
    }

    /// 다 읽은 조각 하나를 앞 빈틈과 함께 놓는다.
    fn push(
        &mut self,
        xml: &str,
        range: Range<usize>,
        inner_range: Range<usize>,
        empty_element: bool,
        mut b: Building,
        outer_span: Option<OuterSpan>,
    ) -> Result<(), ErrorCode> {
        let (plain_text, runs) = b.text.finish();
        self.plain_total = self.plain_total.saturating_add(plain_text.len());
        if self.plain_total > MAX_PLAIN_BYTES {
            return Err(ErrorCode::TooLarge);
        }
        if range.start > self.cursor {
            self.spans.push(Span::Gap(self.cursor..range.start));
        }
        let hash = sha256(xml.as_bytes().get(range.clone()).unwrap_or(&[]));
        let shown = !DECLS.contains(&b.name.as_str());
        let at = self.spans.len();
        if shown {
            let text = plain_text.clone();
            let block = match b.kind {
                FragKind::P => match self.at.as_ref().map(|a| a.spot) {
                    None => BuildBlock::Para { text },
                    Some(s) if s.follow => BuildBlock::ListPara { depth: s.depth, text },
                    Some(s) => BuildBlock::ListItem { depth: s.depth, ordered: s.ordered, text },
                },
                FragKind::H { level } => BuildBlock::Heading { level, text },
                FragKind::Locked => BuildBlock::Locked { text },
            };
            self.blocks.push((at, block));
        }
        if b.name == "table:table" {
            self.tables.push(at);
        }
        self.cursor = range.end;
        self.spans.push(Span::Frag(Frag {
            range,
            open_tag: b.open_tag,
            inner_range,
            empty_element,
            qname: b.qname,
            kind: b.kind,
            hash,
            plain_text,
            editable: b.editable,
            outer_span,
            shown,
            style: b.style,
            list: self.at.clone(),
            runs,
        }));
        Ok(())
    }

    /// `end`까지 마지막 빈틈으로 덮는다. 조각이 없는 묶음에도 (빈) 구간 하나는 둔다: 새 문단이 놓일 자리다.
    fn finish(mut self, end: usize) -> (Vec<Span>, Blocks, Vec<usize>) {
        if self.cursor < end || self.spans.is_empty() {
            self.spans.push(Span::Gap(self.cursor..end));
        }
        (self.spans, self.blocks, self.tables)
    }
}

fn outline_level(attrs: &[(String, String)]) -> u8 {
    attrs
        .iter()
        .find(|(n, _)| n == "text:outline-level")
        .and_then(|(_, v)| v.trim().parse::<u32>().ok())
        .map_or(1, |n| n.clamp(1, 6) as u8)
}

/// 조각 안 낱말 하나를 받는다: 고칠 수 있는지 따지고, 화면 글을 모으고, 감싼 span을 찾는다.
fn feed(b: &mut Building, ev: &Ev, xml: &str, body_depth: usize) -> Result<(), ErrorCode> {
    let mark = matches!(&ev.kind, EvKind::Open { name, .. } | EvKind::Close { name, .. } if name == PAGE_MARK);
    let direct = ev.depth == body_depth + 1 && !mark;
    if direct && !matches!(ev.kind, EvKind::Close { .. }) {
        b.direct += 1;
        if b.direct == 1 {
            if let EvKind::Open { name, empty: false, .. } = &ev.kind {
                if name == "text:span" {
                    b.first_span = Some((ev.range.clone(), None));
                }
            }
        }
    }
    match &ev.kind {
        EvKind::Open { name, attrs, empty, .. } => {
            let inline_leaf = matches!(name.as_str(), "text:s" | "text:tab" | "text:line-break" | PAGE_MARK);
            if !INLINE_OK.contains(&name.as_str()) || (inline_leaf && !*empty) {
                b.editable = false;
            }
            b.text.open(name, attrs, *empty);
        }
        EvKind::Close { name, .. } => {
            if direct && b.direct == 1 {
                if let Some((_, close @ None)) = b.first_span.as_mut() {
                    *close = Some(ev.range.clone());
                }
            }
            b.text.close(name);
        }
        EvKind::Text => {
            let raw = xml.get(ev.range.clone()).ok_or(ErrorCode::Corrupt)?;
            let mut s = String::new();
            decode_text(raw, &mut s)?;
            b.text.chars(&s);
        }
        EvKind::CData { inner } => {
            let raw = xml.get(inner.clone()).ok_or(ErrorCode::Corrupt)?;
            b.text.chars(raw);
        }
        EvKind::Comment | EvKind::Pi | EvKind::Doctype => b.editable = false,
    }
    Ok(())
}

/// 화면 글 모으기(머리 주석의 공백 규칙).
#[derive(Default)]
pub(super) struct Collect {
    out: String,
    /// 열린 문단(`text:p`·`text:h`) 수.
    para: usize,
    /// 건너뛰는 요소 안 깊이(0이면 건너뛰지 않음).
    skip: usize,
    /// 지금 문단에서 보일 것을 하나라도 냈는가.
    started: bool,
    /// 내지 않은 공백 글자(다음 보일 것 앞에 공백 하나로 낸다).
    pending: bool,
    /// 다음 보일 것 앞에 넣을 가름(문단 끝 뒤).
    sep: Option<&'static str>,
    /// 열린 표 칸 수.
    cell: usize,
    /// 열린 표 줄마다 칸이 이미 있었는가.
    rows: Vec<bool>,
    /// 지금 감싼 글자 스타일들과, 낸 글의 구간. 문단·제목 조각의 것만 쓴다(목록·표 덩어리의 가름은 세지 않는다).
    chain: Chain,
    /// `pending`인 공백이 든 스타일들.
    pending_chain: Chain,
    runs: Vec<(u32, Chain)>,
    /// 마지막에 열린 span의 스타일들. 글이 없는 문단은 빈 줄이 이 모양이다(LibreOffice도 그렇게 읽고 쓴다).
    hollow: Option<Chain>,
}

impl Collect {
    /// 화면 글에 나오지 않는 요소인가.
    pub(super) fn skipped(name: &str) -> bool {
        name.starts_with("draw:")
            || name.starts_with("svg:")
            || name.starts_with("dr3d:")
            || matches!(
                name,
                "text:note"
                    | "office:annotation"
                    | "text:tracked-changes"
                    | "text:ruby-text"
                    | "office:forms"
                    | "text:sequence-decls"
                    | "text:variable-decls"
                    | "text:user-field-decls"
            )
    }

    pub(super) fn open(&mut self, name: &str, attrs: &[(String, String)], empty: bool) {
        if self.skip > 0 {
            if !empty {
                self.skip += 1;
            }
            return;
        }
        if Self::skipped(name) {
            if !empty {
                self.skip = 1;
            }
            return;
        }
        match name {
            "text:p" | "text:h" => {
                self.para += 1;
                self.started = false;
                self.pending = false;
                if empty {
                    self.end_para();
                }
            }
            // 스타일이 없는 것도 넣는다: 닫힐 때 하나를 뺀다.
            "text:span" | "text:a" if !empty || (name == "text:span" && self.out.is_empty()) => {
                let style = attrs.iter().find(|(k, _)| k == "text:style-name").map_or("", |(_, v)| v).to_owned();
                let chain: Chain = self.chain.iter().cloned().chain([style]).collect();
                if name == "text:span" && self.out.is_empty() {
                    self.hollow = Some(chain.clone());
                }
                if !empty {
                    self.chain = chain;
                }
            }
            "text:s" if self.para > 0 => {
                let n = attrs
                    .iter()
                    .find(|(k, _)| k == "text:c")
                    .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, MAX_SPACE_RUN);
                for _ in 0..n {
                    self.emit(' ');
                }
            }
            "text:tab" if self.para > 0 => self.emit('\t'),
            "text:line-break" if self.para > 0 => self.emit('\n'),
            "table:table-row" => {
                if !self.out.is_empty() {
                    self.out.push('\n');
                }
                self.sep = None;
                if !empty {
                    self.rows.push(false);
                }
            }
            "table:table-cell" | "table:covered-table-cell" => {
                if let Some(seen) = self.rows.last_mut() {
                    if *seen {
                        self.out.push_str(" | ");
                        self.sep = None;
                    }
                    *seen = true;
                }
                if !empty {
                    self.cell += 1;
                }
            }
            _ => {}
        }
    }

    pub(super) fn close(&mut self, name: &str) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        match name {
            "text:p" | "text:h" => self.end_para(),
            "text:span" | "text:a" => self.chain = self.chain.iter().take(self.chain.len().saturating_sub(1)).cloned().collect(),
            "table:table-row" => {
                self.rows.pop();
            }
            "table:table-cell" | "table:covered-table-cell" => self.cell = self.cell.saturating_sub(1),
            _ => {}
        }
    }

    fn end_para(&mut self) {
        self.para = self.para.saturating_sub(1);
        self.pending = false;
        self.started = false;
        self.sep = Some(if self.cell > 0 { " " } else { "\n" });
    }

    pub(super) fn chars(&mut self, s: &str) {
        if self.skip > 0 || self.para == 0 {
            return;
        }
        for c in s.chars() {
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                if self.started {
                    if !self.pending {
                        self.pending_chain = self.chain.clone();
                    }
                    self.pending = true;
                }
            } else {
                self.emit(c);
            }
        }
    }

    /// 지금 보이지 않는 것 안인가.
    pub(super) fn hides(&self) -> bool {
        self.skip > 0
    }

    /// 다음에 보일 글자의 자리(앞에 밀린 가름과 공백까지 센다).
    pub(super) fn at(&self) -> usize {
        let apart = self.sep.filter(|_| !self.out.is_empty() && !self.out.ends_with('\n')).map_or(0, |s| s.chars().count());
        self.out.chars().count() + apart + usize::from(self.pending)
    }

    /// 보일 글자 하나를 낸다(앞에 밀린 가름·공백을 먼저).
    fn emit(&mut self, c: char) {
        if let Some(sep) = self.sep.take() {
            if !self.out.is_empty() && !self.out.ends_with('\n') {
                self.out.push_str(sep);
            }
        }
        if self.pending {
            self.out.push(' ');
            let chain = std::mem::take(&mut self.pending_chain);
            self.note(chain);
            self.pending = false;
        }
        self.started = true;
        self.out.push(c);
        self.note(self.chain.clone());
    }

    fn finish(&mut self) -> (String, Vec<(u32, Chain)>) {
        if self.out.is_empty() {
            self.runs = self.hollow.take().map(|c| (0, c)).into_iter().collect();
        }
        (std::mem::take(&mut self.out), std::mem::take(&mut self.runs))
    }

    /// 낸 글자 하나를 지금 감싼 스타일의 구간에 넣는다.
    fn note(&mut self, chain: Chain) {
        match self.runs.last_mut() {
            Some((n, c)) if *c == chain => *n += 1,
            _ => self.runs.push((1, chain)),
        }
    }
}
