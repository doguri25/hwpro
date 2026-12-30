//! 첫 바퀴 C1: 마크다운 원문 지도. 구간을 이으면 원문 바이트와 같고, 고칠 수 있는 조각은 좁게 잡는다.
//! 예문은 `tests/md_samples/`(작업자가 직접 쓴 짧은 한국어 글)에 있다.

use std::path::PathBuf;

use bitgeul_core::markdown::{Block, Eol, FragKind, Mark, SourceMap, Span};
use bitgeul_core::protocol::ErrorCode;
use sha2::{Digest, Sha256};

fn samples() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/md_samples");
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .expect("예문 폴더")
        .map(|e| e.expect("예문").path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&p).expect("예문 읽기"),
            )
        })
        .collect();
    out.sort();
    assert!(
        out.len() >= 20,
        "예문이 스무 개 안팎이어야 한다: {}",
        out.len()
    );
    out
}

fn to_crlf(b: &[u8]) -> Vec<u8> {
    let s = std::str::from_utf8(b).unwrap();
    s.replace('\n', "\r\n").into_bytes()
}

fn with_bom(b: &[u8]) -> Vec<u8> {
    let mut v = vec![0xEF, 0xBB, 0xBF];
    v.extend_from_slice(b);
    v
}

fn without_final_newline(b: &[u8]) -> Vec<u8> {
    let mut v = b.to_vec();
    while matches!(v.last(), Some(b'\n' | b'\r')) {
        v.pop();
    }
    v
}

/// 줄마다 LF와 CRLF를 번갈아 쓴다.
fn mixed_eol(b: &[u8]) -> Vec<u8> {
    let s = std::str::from_utf8(b).unwrap();
    let mut out = String::new();
    for (i, line) in s.split_inclusive('\n').enumerate() {
        if i % 2 == 1 && line.ends_with('\n') {
            out.push_str(&line[..line.len() - 1]);
            out.push_str("\r\n");
        } else {
            out.push_str(line);
        }
    }
    out.into_bytes()
}

/// 지도가 지켜야 할 것을 모두 검사한다.
fn check_map(name: &str, bytes: &[u8], map: &SourceMap) {
    assert_eq!(
        map.concat(),
        bytes,
        "{name}: 구간을 이은 것이 원문과 다르다"
    );
    assert_eq!(map.bytes(), bytes, "{name}");
    let mut cursor = 0;
    for span in &map.spans {
        let r = span.range();
        assert_eq!(r.start, cursor, "{name}: 구간이 끊기거나 겹친다");
        assert!(r.end >= r.start);
        cursor = r.end;
        if let Span::Frag(f) = span {
            let slice = &bytes[f.range.clone()];
            let want: [u8; 32] = Sha256::digest(slice).into();
            assert_eq!(f.hash, want, "{name}: 해시");
            assert!(!f.range.is_empty(), "{name}: 빈 조각");
            assert!(
                !matches!(slice.last(), Some(b'\n' | b'\r')),
                "{name}: 조각이 줄바꿈으로 끝난다 {:?}",
                f
            );
            // 줄머리는 range 바로 앞, 같은 줄의 바이트다.
            let p = f.prefix.as_bytes();
            assert!(f.range.start >= p.len(), "{name}: 줄머리 길이");
            assert_eq!(
                &bytes[f.range.start - p.len()..f.range.start],
                p,
                "{name}: 줄머리 바이트"
            );
            assert!(!f.prefix.contains(['\n', '\r']), "{name}: 줄머리에 줄바꿈");
            if f.editable {
                assert!(
                    matches!(
                        f.kind,
                        FragKind::Heading { .. } | FragKind::Para | FragKind::ListItemPara { .. } | FragKind::Table
                    ),
                    "{name}: 고칠 수 없는 종류가 열렸다 {:?}",
                    f.kind
                );
            }
        }
    }
    assert_eq!(cursor, bytes.len(), "{name}: 끝까지 덮지 않는다");
    assert_eq!(
        map.bom,
        bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
        "{name}: BOM"
    );
    assert_eq!(
        map.final_newline,
        matches!(bytes.last(), Some(b'\n' | b'\r')),
        "{name}: 끝 줄바꿈"
    );
    for b in map.blocks() {
        let Some(Span::Frag(f)) = map.spans.get(b.frag) else {
            panic!("{name}: 블록이 조각을 가리키지 않는다 {b:?}");
        };
        assert_eq!(f.kind, b.kind, "{name}");
        assert!(!b.text.contains('\r'), "{name}: 화면 글에 CR");
        if f.editable && b.table.is_none() {
            // 고칠 수 있는 조각의 글에는 원문의 줄바꿈마다 그 자리를 아는 빈칸이나 줄 나눔이 하나 있다(W3). `<br>`은 줄바꿈 없이도 줄을 나눈다.
            let slice = std::str::from_utf8(&bytes[f.range.clone()]).unwrap();
            let slice = slice.replace("\r\n", "\n").replace('\r', "\n");
            let br = |s: &str| s.matches("<br").count();
            let joined = slice.split('\n').filter(|l| l.trim_end().ends_with("<br>") || l.trim_end().ends_with("<br/>")).count().min(slice.matches('\n').count());
            let rich = b.rich();
            assert!(rich.chars().all(|(c, m)| !m.soft || c == ' '), "{name}: {slice:?}");
            let breaks = rich.chars().filter(|(c, m)| m.soft || *c == '\n').count();
            assert_eq!(breaks, slice.matches('\n').count() + br(&slice) - joined, "{name}: {slice:?}");
        }
    }
}

fn parse_ok(name: &str, bytes: &[u8]) -> SourceMap {
    let map = SourceMap::parse(bytes).unwrap_or_else(|e| panic!("{name}: 지도 실패 {e:?}"));
    check_map(name, bytes, &map);
    map
}

fn frag_text<'a>(map: &'a SourceMap, b: &Block) -> &'a str {
    std::str::from_utf8(map.slice(&map.spans[b.frag])).unwrap()
}

fn frag_of<'a>(map: &'a SourceMap, b: &Block) -> &'a bitgeul_core::markdown::Frag {
    match &map.spans[b.frag] {
        Span::Frag(f) => f,
        Span::Gap(_) => panic!("빈틈"),
    }
}

fn block_by_text(map: &SourceMap, text: &str) -> Block {
    map.blocks()
        .into_iter()
        .find(|b| b.text == text)
        .unwrap_or_else(|| panic!("블록 {text:?} 없음: {:?}", map.blocks()))
}

#[test]
fn spans_concat_to_original() {
    for (name, bytes) in samples() {
        let m = parse_ok(&name, &bytes);
        assert_eq!(m.eol, Eol::Lf, "{name}");
        assert!(!m.bom && m.final_newline, "{name}");

        let crlf = to_crlf(&bytes);
        let m = parse_ok(&format!("{name} CRLF"), &crlf);
        assert_eq!(m.eol, Eol::Crlf, "{name}");
        assert_eq!(m.new_line(), "\r\n");

        let bom = with_bom(&bytes);
        let m = parse_ok(&format!("{name} BOM"), &bom);
        assert!(m.bom);
        assert!(
            matches!(m.spans.first(), Some(Span::Gap(r)) if r.start == 0 && r.end >= 3),
            "{name}: BOM은 빈틈에"
        );

        let bare = without_final_newline(&bytes);
        let m = parse_ok(&format!("{name} 끝 줄바꿈 없음"), &bare);
        assert!(!m.final_newline);

        let both = without_final_newline(&with_bom(&to_crlf(&bytes)));
        parse_ok(&format!("{name} BOM+CRLF+끝 없음"), &both);

        let mixed = mixed_eol(&bytes);
        let m = parse_ok(&format!("{name} 섞임"), &mixed);
        if mixed.windows(2).any(|w| w == b"\r\n") {
            assert_eq!(m.eol, Eol::Mixed, "{name}");
        }
    }
    let empty = SourceMap::parse(b"").expect("빈 파일");
    assert!(empty.spans.is_empty() && empty.blocks().is_empty());
    assert!(!empty.final_newline && !empty.bom);
    parse_ok("BOM만", &[0xEF, 0xBB, 0xBF]);
    parse_ok("빈 줄만", b"\n\n\r\n");
    parse_ok("CR만", "# 제목\r문단\r".as_bytes());
}

#[test]
fn list_and_quote_leaves_have_prefix() {
    let doc = "- 항목\n  - 안쪽\n\n> 인용 글\n\n1. 번호 글\n2) 괄호 글\n\n## 제목 글 ##\n";
    for (label, bytes) in [
        ("LF", doc.as_bytes().to_vec()),
        ("CRLF", to_crlf(doc.as_bytes())),
    ] {
        let map = parse_ok(label, &bytes);

        let b = block_by_text(&map, "항목");
        let f = frag_of(&map, &b);
        assert_eq!(f.kind, FragKind::ListItemPara { marker: "-".into() });
        assert_eq!(f.prefix, "- ");
        assert_eq!(
            frag_text(&map, &b),
            "항목",
            "range는 줄머리를 포함하지 않는다"
        );
        assert!(f.editable);
        assert_eq!(b.depth, 1);

        let b = block_by_text(&map, "안쪽");
        let f = frag_of(&map, &b);
        assert_eq!(f.prefix, "  - ");
        assert_eq!(b.depth, 2);
        assert!(f.editable);

        let b = block_by_text(&map, "인용 글");
        let f = frag_of(&map, &b);
        assert_eq!(f.kind, FragKind::Para);
        assert_eq!(f.prefix, "> ");
        assert!(!f.editable, "인용 안은 잠근다");

        let b = block_by_text(&map, "번호 글");
        let f = frag_of(&map, &b);
        assert_eq!(
            f.kind,
            FragKind::ListItemPara {
                marker: "1.".into()
            }
        );
        assert_eq!(f.prefix, "1. ");
        let b = block_by_text(&map, "괄호 글");
        assert_eq!(
            frag_of(&map, &b).kind,
            FragKind::ListItemPara {
                marker: "2)".into()
            }
        );

        let b = block_by_text(&map, "제목 글");
        let f = frag_of(&map, &b);
        assert_eq!(
            f.kind,
            FragKind::Heading {
                level: 2,
                setext: false
            }
        );
        assert_eq!(f.prefix, "## ");
        assert_eq!(frag_text(&map, &b), "제목 글", "닫는 #은 빈틈에");
        assert!(f.editable);
    }

    // 예문의 깊은 겹: 세 겹 넘는 목록 안은 잠긴다.
    let (_, nested) = samples()
        .into_iter()
        .find(|(n, _)| n.starts_with("09-"))
        .unwrap();
    let map = parse_ok("09", &nested);
    assert!(frag_of(&map, &block_by_text(&map, "더 안쪽")).editable);
    let deepest = block_by_text(&map, "가장 안쪽");
    assert_eq!(deepest.depth, 4);
    assert!(!frag_of(&map, &deepest).editable);
    assert_eq!(
        frag_of(&map, &block_by_text(&map, "별표 기호 항목")).kind,
        FragKind::ListItemPara { marker: "*".into() }
    );

    // 인용 안 인용과 목록 안 인용.
    let (_, q) = samples()
        .into_iter()
        .find(|(n, _)| n.starts_with("21-"))
        .unwrap();
    let map = parse_ok("21", &q);
    let inner = frag_of(&map, &block_by_text(&map, "안쪽 글"));
    assert_eq!(inner.prefix, "  > ");
    assert!(!inner.editable);
    assert!(map
        .blocks()
        .iter()
        .all(|b| !frag_of(&map, b).editable || b.text == "목록 안 인용"));
}

#[test]
fn unknown_syntax_is_raw_and_locked() {
    // 링크 참조 정의는 파서가 이벤트를 주지 않는다 → 맨 위 빈틈의 글은 Raw 조각.
    // 각주는 켜지 않았다. 글이 붙은 각주 정의는 보통 문단이 되고, 뜻 있는 글자가 들어 잠긴다.
    let doc = "[안내]: https://example.invalid/a\n[^2]: 짧은각주\n\n본문 글\n\n[^1]: 각주 정의 글\n\n문단\n\n---\nk: v\n---\n";
    let map = parse_ok("모르는 문법", doc.as_bytes());
    let raws: Vec<Block> = map
        .blocks()
        .into_iter()
        .filter(|b| b.kind == FragKind::Raw)
        .collect();
    let texts: Vec<&str> = raws.iter().map(|b| b.text.as_str()).collect();
    assert!(
        texts.contains(&"[안내]: https://example.invalid/a"),
        "{texts:?}"
    );
    assert!(texts.contains(&"[^2]: 짧은각주"), "{texts:?}");
    assert!(
        texts.contains(&"---\nk: v\n---"),
        "문서 가운데 --- 덩어리는 머리말이 아니다: {texts:?}"
    );
    for b in &raws {
        let f = frag_of(&map, b);
        assert!(!f.editable);
        assert_eq!(frag_text(&map, b), b.text, "원문 조각은 글자 그대로 보인다");
    }
    let foot = block_by_text(&map, "[^1]: 각주 정의 글");
    assert!(!frag_of(&map, &foot).editable, "꺼 둔 각주 문법은 잠긴다");
    assert_eq!(frag_text(&map, &foot), foot.text);
    assert!(frag_of(&map, &block_by_text(&map, "본문 글")).editable);

    // 예문의 참조 정의도 Raw, 각주 정의는 잠긴 문단.
    let (_, refs) = samples()
        .into_iter()
        .find(|(n, _)| n.starts_with("12-"))
        .unwrap();
    let map = parse_ok("12", &refs);
    assert!(map
        .blocks()
        .iter()
        .any(|b| b.kind == FragKind::Raw && b.text.starts_with("[안내]:")));
    let foot = map
        .blocks()
        .into_iter()
        .find(|b| b.text.starts_with("[^1]:"))
        .expect("각주 정의");
    assert!(!frag_of(&map, &foot).editable);
    let used = block_by_text(&map, "각주를 다는 글[^1]이다.");
    assert!(!frag_of(&map, &used).editable);

    // HTML·코드·표·가로줄은 잠금.
    for (n, bytes) in samples() {
        let map = parse_ok(&n, &bytes);
        for b in map.blocks() {
            if matches!(
                b.kind,
                FragKind::Html
                    | FragKind::CodeBlock
                    | FragKind::TableRow
                    | FragKind::Rule
                    | FragKind::FrontMatter
                    | FragKind::Raw
            ) {
                assert!(!frag_of(&map, &b).editable, "{n}: {b:?}");
            }
        }
    }
}

#[test]
fn non_utf8_refused() {
    let cases: Vec<Vec<u8>> = vec![
        vec![0xFF, 0xFE, b'#', 0x00],
        vec![0xC7, 0xD1, 0xB1, 0xDB], // EUC-KR "한글"
        {
            let mut v = "# 제목\n".as_bytes().to_vec();
            v.extend_from_slice(&"한".as_bytes()[..2]); // 잘린 UTF-8
            v
        },
        vec![0xED, 0xA0, 0x80], // 대리 쌍 자리
    ];
    for c in cases {
        assert_eq!(
            SourceMap::parse(&c).err(),
            Some(ErrorCode::NotUtf8),
            "{c:?}"
        );
    }
}

#[test]
fn front_matter_is_one_frag() {
    let all = samples();
    for prefix in ["06-", "07-"] {
        let (name, bytes) = all.iter().find(|(n, _)| n.starts_with(prefix)).unwrap();
        for (label, b) in [
            ("", bytes.clone()),
            (" BOM", with_bom(bytes)),
            (" CRLF", to_crlf(bytes)),
        ] {
            let map = parse_ok(&format!("{name}{label}"), &b);
            let fronts: Vec<Block> = map
                .blocks()
                .into_iter()
                .filter(|x| x.kind == FragKind::FrontMatter)
                .collect();
            assert_eq!(fronts.len(), 1, "{name}{label}");
            let f = frag_of(&map, &fronts[0]);
            assert!(!f.editable);
            let start = if label == " BOM" { 3 } else { 0 };
            assert_eq!(f.range.start, start, "머리말은 문서 맨 앞에서 시작");
            let slice = frag_text(&map, &fronts[0]);
            let fence = &slice[..3];
            assert!(fence == "---" || fence == "+++");
            assert!(slice.ends_with(fence), "닫는 줄까지 한 조각: {slice:?}");
            assert_eq!(fronts[0].frag, if label == " BOM" { 1 } else { 0 });
            assert!(fronts[0].text.contains("title"));
        }
    }
}

/// 줄 안 서식이 든 문단은 서식을 알고 연다(W3). 똑같이 다시 적는다고 증명할 수 없는 것은 잠근다.
#[test]
fn inline_markup_para_is_locked() {
    let all = samples();
    let get = |p: &str| {
        all.iter()
            .find(|(n, _)| n.starts_with(p))
            .unwrap()
            .1
            .clone()
    };

    let map = parse_ok("16", &get("16-"));
    const NONE: Mark = Mark { bold: 0, italic: 0, strike: 0, code: 0, link: 0, soft: false };
    for (t, runs) in [
        ("이 문단은 굵게와 기울임을 쓴다.", vec![(6, NONE), (2, Mark { bold: 1, ..NONE }), (2, NONE), (3, Mark { italic: 1, ..NONE }), (5, NONE)]),
        ("이 문단은 코드와 링크를 쓴다.", vec![(6, NONE), (2, Mark { code: 1, ..NONE }), (2, NONE), (2, Mark { link: 1, ..NONE }), (5, NONE)]),
        ("지운 글도 있다.", vec![(4, Mark { strike: 1, ..NONE }), (5, NONE)]),
    ] {
        let b = block_by_text(&map, t);
        assert!(frag_of(&map, &b).editable, "{t}");
        assert_eq!(b.runs, runs, "{t}");
    }
    assert_eq!(map.links(), ["](https://example.invalid)"]);
    assert!(frag_of(&map, &block_by_text(&map, "꾸밈 없는 문단.")).editable);

    let map = parse_ok("18", &get("18-"));
    for (t, why) in [("별표 *하나*는 기울임이 아니다.", "이스케이프"), ("<태그>처럼 보이는 글.", "문자 참조")] {
        let b = block_by_text(&map, t);
        assert!(frag_of(&map, &b).editable && b.rich().is_plain(), "{why}");
    }
    assert!(frag_of(&map, &block_by_text(&map, "보통 문단.")).editable);

    let map = parse_ok("10", &get("10-"));
    assert!(
        !frag_of(
            &map,
            &block_by_text(&map, "글 안에 <kbd>Ctrl</kbd> 글쇠가 있다.")
        )
        .editable,
        "줄 안 HTML"
    );

    let map = parse_ok("19", &get("19-"));
    let b = block_by_text(&map, "이 문단은 여든 칸에서 줄을 접어 썼다. 다음 줄로 이어지는 글이 한 문단을 이룬다. 마지막 줄은 여기까지다.");
    assert!(frag_of(&map, &b).editable, "접어 쓴 문단");
    let hard = map.blocks().into_iter().find(|b| b.text.starts_with("줄 끝 공백 두 개로")).unwrap();
    assert!(frag_of(&map, &hard).editable, "굳은 줄바꿈은 줄 나눔이다");

    let map = parse_ok("빽빽한 항목", "- 가 **굵**\n- 꾸밈 없음\n".as_bytes());
    let b = block_by_text(&map, "가 굵");
    assert!(frag_of(&map, &b).editable);
    assert_eq!(b.runs, [(2, NONE), (1, Mark { bold: 1, ..NONE })]);
    assert!(frag_of(&map, &block_by_text(&map, "꾸밈 없음")).editable);

    let map = parse_ok("03", &get("03-"));
    let task = block_by_text(&map, "☐ 자료 모으기");
    assert!(frag_of(&map, &task).editable, "할 일의 상자는 글 앞의 두 글자다");
}

#[test]
fn plain_para_text_equals_source_slice() {
    let mut total = 0;
    let mut open = 0;
    let mut plain = 0;
    for (name, bytes) in samples() {
        let map = parse_ok(&name, &bytes);
        for b in map.blocks() {
            total += 1;
            if frag_of(&map, &b).editable {
                open += 1;
                // 서식도 막은 글자도 여러 줄도 아닌 조각은 원문 글 그대로다.
                // 할 일의 상자와 그림은 화면에서 다른 모습이다.
                let other = b.pic.is_some() || b.text.starts_with(['☐', '☑']);
                if !other && b.rich().is_plain() && !frag_text(&map, &b).contains(['\\', '&', '\n', '\r']) {
                    plain += 1;
                    assert_eq!(frag_text(&map, &b), b.text, "{name}: 고칠 수 있는 조각은 원문 글 = 화면 글");
                }
            }
        }
    }
    eprintln!("예문 고칠 수 있는 조각: {open}/{total}");
    assert!(open * 3 >= total && plain * 3 >= total, "너무 많이 잠갔다: {open}, {plain}/{total}");

    let all = samples();
    let get = |p: &str| {
        all.iter()
            .find(|(n, _)| n.starts_with(p))
            .unwrap()
            .1
            .clone()
    };
    let map = parse_ok("11", &get("11-"));
    let b = block_by_text(&map, "큰 제목");
    let f = frag_of(&map, &b);
    assert_eq!(
        f.kind,
        FragKind::Heading {
            level: 1,
            setext: true
        }
    );
    assert_eq!(f.prefix, "");
    assert!(f.editable);
    assert_eq!(
        frag_of(&map, &block_by_text(&map, "작은 제목")).kind,
        FragKind::Heading {
            level: 2,
            setext: true
        }
    );

    let map = parse_ok("02", &get("02-"));
    let b = block_by_text(&map, "주간 회의록");
    assert_eq!(frag_of(&map, &b).prefix, "# ");
    assert!(frag_of(&map, &b).editable);

    let map = parse_ok("04", &get("04-"));
    let table = map.blocks().into_iter().find(|b| b.kind == FragKind::Table).unwrap();
    assert!(frag_of(&map, &table).editable);
    let rows = &table.table.as_ref().unwrap().rows;
    let texts = |r: usize| rows[r].cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>();
    assert_eq!(texts(0), ["날짜", "과정", "장소"]);
    assert_eq!(texts(1), ["3월 2일", "기초", "1층 강의실"]);

    let map = parse_ok("05", &get("05-"));
    let code = block_by_text(&map, "cargo build --release\n./target/release/app --help");
    assert_eq!(code.kind, FragKind::CodeBlock);
}

/// 작은 의사 난수(시험이 늘 같게 돈다).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn check_any(label: &str, bytes: &[u8]) {
    match SourceMap::parse(bytes) {
        Ok(map) => check_map(label, bytes, &map),
        Err(e) => {
            assert_eq!(e, ErrorCode::NotUtf8, "{label}");
            assert!(
                std::str::from_utf8(bytes).is_err(),
                "{label}: UTF-8인데 거절"
            );
        }
    }
}

#[test]
fn garbage_bytes_never_panic() {
    let pieces: &[&str] = &[
        "#", "# ", "-", "- ", "* ", "+ ", "1. ", "2) ", ">", "> ", "|", "---", "***", "___", "```",
        "~~~", "    ", "\t", "\n", "\r\n", "\r", "[", "]", "(", ")", "!", "*", "_", "`", "\\",
        "&amp;", "&#", "<div>", "</div>", "<!--", "-->", "[^1]:", "[a]:", "+++", "=", "$", "^",
        "~", "가", "한글", " ", "\0", "\u{1}", "\u{feff}", "\u{2028}", "[ ] ", "[x] ", ":", "-->",
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let all = samples();
    for i in 0..200 {
        let bytes: Vec<u8> = match i % 4 {
            // 아무 바이트.
            0 => (0..rng.below(300)).map(|_| rng.next() as u8).collect(),
            // 마크다운 낱말 섞기.
            1 | 2 => {
                let mut s = String::new();
                for _ in 0..rng.below(120) {
                    s.push_str(pieces[rng.below(pieces.len())]);
                }
                s.into_bytes()
            }
            // 예문을 아무 자리에서 자르거나 바이트 하나를 바꾼다(잘린 UTF-8).
            _ => {
                let mut v = all[rng.below(all.len())].1.clone();
                if rng.below(2) == 0 {
                    v.truncate(rng.below(v.len() + 1));
                } else if !v.is_empty() {
                    let at = rng.below(v.len());
                    v[at] = rng.next() as u8;
                }
                v
            }
        };
        check_any(&format!("무작위 {i}"), &bytes);
    }

    // 깊은 겹과 긴 줄.
    check_any("깊은 인용", ">".repeat(100_000).as_bytes());
    check_any(
        "깊은 인용 글",
        format!("{}글\n", "> ".repeat(20_000)).as_bytes(),
    );
    check_any("깊은 목록 한 줄", "- ".repeat(50_000).as_bytes());
    let mut nested = String::new();
    for i in 0..1_000 {
        nested.push_str(&" ".repeat(i * 2));
        nested.push_str("- 항목\n");
    }
    check_any("깊은 목록 줄들", nested.as_bytes());
    check_any("괄호", "[".repeat(100_000).as_bytes());
    check_any("별표", "*가".repeat(50_000).as_bytes());

    // 아주 큰 파일(20MB): 멈추지 않고 이은 것이 원문과 같다.
    let unit = all
        .iter()
        .map(|(_, b)| std::str::from_utf8(b).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let mut big = String::with_capacity(20_100_000);
    while big.len() < 20_000_000 {
        big.push_str(&unit);
        big.push('\n');
    }
    let map = SourceMap::parse(big.as_bytes()).expect("20MB");
    assert_eq!(map.concat(), big.as_bytes());
}
