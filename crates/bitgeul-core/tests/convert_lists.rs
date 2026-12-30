//! 마크다운과 odt를 hwpx로 저장해도 목록의 번호와 기호, 깊이가 화면에 보이던 것과 같은지 본다. 바꾼 파일을 rhwp로 다시 열어 견준다.
//! `cargo test -p bitgeul-core --all-features --test convert_lists`

mod odt_kit;

use bitgeul_core::protocol::{EditCmd, TextPos};
use bitgeul_core::testkit::{make_odt_with_content, odt_content_xml, outline};
use odt_kit::Bench;
use rhwp::model::style::HeadType;
use rhwp::DocumentCore;

/// 문단마다 "기호 글"(깊이마다 두 칸 들여 쓴다). 머리가 없는 문단은 글만이다.
fn lines(core: &DocumentCore) -> Vec<String> {
    let line = |(mark, text): (Option<(String, u8)>, String)| match mark.filter(|m| !m.0.is_empty()) {
        None => text,
        Some((m, d)) => format!("{}{m} {text}", "  ".repeat(usize::from(d))),
    };
    outline(core).into_iter().map(line).filter(|l| !l.is_empty()).collect()
}

/// 바꾼 파일과 알림. 알림은 화면에 가는 글 그대로다.
fn hwpx(b: &Bench) -> (DocumentCore, Vec<String>) {
    let r = b.m.convert(&b.id, None).unwrap();
    let path = b.path.with_file_name(format!("나간 것 {}.hwpx", r.ticket));
    b.m.save_converted(&b.id, r.ticket, &path).unwrap();
    let core = DocumentCore::from_bytes(&std::fs::read(path).unwrap()).unwrap();
    (core, r.notes.iter().map(|n| serde_json::to_string(n).unwrap()).collect())
}

/// 화면이 `want`이고, 바꾼 파일도 그렇고, 알릴 것이 없다.
#[track_caller]
fn same(b: &Bench, want: &[&str]) -> DocumentCore {
    let shown = b.now(|e| lines(e.core_for_test()));
    assert_eq!(shown, want, "화면");
    let (core, notes) = hwpx(b);
    assert_eq!(lines(&core), want, "바꾼 파일");
    assert_eq!(notes, [""; 0]);
    core
}

#[track_caller]
fn md(text: &str, want: &[&str]) -> DocumentCore {
    same(&Bench::new("글.md", text.as_bytes()), want)
}

/// 제목마다 새로 세는 목록, 1이 아닌 번호로 시작하는 목록, 번호 뒤 글자가 달라 따로인 목록.
#[test]
fn numbers_of_a_markdown_stay() {
    md(
        "# 준비물\n\n1. 도화지\n2. 색연필\n\n# 순서\n\n1. 밑그림을 그린다\n2. 색을 칠한다\n3. 이름을 적는다\n\n# 이어서\n\n4. 벽에 붙인다\n",
        &["준비물", "1. 도화지", "2. 색연필", "순서", "1. 밑그림을 그린다", "2. 색을 칠한다", "3. 이름을 적는다", "이어서", "4. 벽에 붙인다"],
    );
    md("3. 셋부터\n4. 넷\n\n글\n\n1. 새로\n2. 둘\n\n글\n\n1. 다시\n", &["3. 셋부터", "4. 넷", "글", "1. 새로", "2. 둘", "글", "1. 다시"]);
    md("1) 가\n2) 나\n\n1. 다\n2. 라\n", &["1. 가", "2. 나", "1. 다", "2. 라"]);
    md("0. 영\n1. 일\n\n글\n\n10. 열\n11. 열하나\n", &["1. 영", "2. 일", "글", "10. 열", "11. 열하나"]);
}

/// 겹친 목록: 안쪽이 바깥 항목마다 새로 세고, 바깥은 안쪽 뒤에 이어 센다. 글머리표 안의 번호와 딸린 글도 그렇다.
#[test]
fn nested_lists_of_a_markdown_stay() {
    md(
        "1. 하나\n   1. 가\n   2. 나\n2. 둘\n\n   5. 다섯부터\n   6. 여섯\n3. 셋\n   1. 다시\n4. 넷\n",
        &["1. 하나", "  1. 가", "  2. 나", "2. 둘", "  5. 다섯부터", "  6. 여섯", "3. 셋", "  1. 다시", "4. 넷"],
    );
    md(
        "- 가\n  1. 하나\n  2. 둘\n- 나\n  1. 셋\n\n     딸린 글\n  2. 넷\n\n1. 끝\n",
        &["• 가", "  1. 하나", "  2. 둘", "• 나", "  1. 셋", "딸린 글", "  2. 넷", "1. 끝"],
    );
}

/// 목록이 하나면 번호 정의를 늘리지 않는다. 이어지는 항목은 앞 항목과 같은 정의를 쓴다.
#[test]
fn only_a_new_start_makes_a_definition() {
    let used = |core: &DocumentCore| {
        let info = &core.document().doc_info;
        let ids: std::collections::BTreeSet<u16> = core.document().sections[0].paragraphs.iter().map(|p| &info.para_shapes[usize::from(p.para_shape_id)]).filter(|s| s.head_type == HeadType::Number).map(|s| s.numbering_id).collect();
        (ids.len(), info.numberings.len())
    };
    let one = used(&md("1. 하나\n   1. 가\n2. 둘\n   1. 나\n3. 셋\n", &["1. 하나", "  1. 가", "2. 둘", "  1. 나", "3. 셋"]));
    assert_eq!(one.0, 1);
    let three = used(&md("1. 하나\n2. 둘\n\n글\n\n1. 가\n2. 나\n\n글\n\n7. 일곱\n", &["1. 하나", "2. 둘", "글", "1. 가", "2. 나", "글", "7. 일곱"]));
    assert_eq!(three, (3, one.1 + 2));
}

/// 고친 뒤의 화면 번호로 간다.
#[test]
fn numbers_after_an_edit_go_along() {
    let b = Bench::new("글.md", "1. 하나\n2. 둘\n\n글\n\n1. 가\n2. 나\n".as_bytes());
    b.run(EditCmd::SplitParagraph { at: TextPos { section: 0, para: 0, offset: 1, cell: vec![] } });
    same(&b, &["1. 하", "2. 나", "3. 둘", "글", "1. 가", "2. 나"]);
}

const NUMBER: &str = "<text:list-level-style-number text:level=\"{n}\" style:num-suffix=\"{s}\" style:num-format=\"{f}\" text:display-levels=\"{d}\"{more}/>";

/// 목록 스타일 하나. 수준마다 (숫자 모양, 뒤 글자, 함께 보일 수준 수, 첫 번호)이고 숫자 모양이 비면 글머리표다.
fn list_style(name: &str, levels: &[(&str, &str, u8, u8)]) -> String {
    let each = (1..).zip(levels).map(|(n, (f, s, d, first))| match *f {
        "" => format!("<text:list-level-style-bullet text:level=\"{n}\" text:bullet-char=\"{s}\"/>"),
        f => NUMBER.replace("{n}", &n.to_string()).replace("{s}", s).replace("{f}", f).replace("{d}", &d.to_string()).replace("{more}", &format!(" text:start-value=\"{first}\"")),
    });
    format!("<text:list-style style:name=\"{name}\">{}</text:list-style>", each.collect::<String>())
}

fn odt(styles: &str, body: &str) -> Bench {
    let xml = odt_content_xml(body).replace("<office:automatic-styles/>", &format!("<office:automatic-styles>{styles}</office:automatic-styles>"));
    assert!(xml.contains(styles));
    Bench::new("글.odt", &make_odt_with_content(&xml))
}

/// `items`는 (깊이, 글). 목록 하나의 XML.
fn list(style: &str, more: &str, items: &[(usize, &str)]) -> String {
    let mut out = String::new();
    let mut open = 0;
    for (n, (depth, text)) in items.iter().enumerate() {
        while open > depth + 1 {
            out += "</text:list-item></text:list>";
            open -= 1;
        }
        if n > 0 && open == depth + 1 {
            out += "</text:list-item><text:list-item>";
        }
        while open < depth + 1 {
            out += &if open == 0 { format!("<text:list text:style-name=\"{style}\"{more}><text:list-item>") } else { "<text:list><text:list-item>".to_owned() };
            open += 1;
        }
        out += &format!("<text:p>{text}</text:p>");
    }
    out + &"</text:list-item></text:list>".repeat(open)
}

/// 겹친 번호의 깊이와 모양이 남고 바깥 번호가 밀리지 않는다. 제 번호로 시작하는 목록과 글머리표도 그렇다.
#[test]
fn nested_lists_of_an_odt_stay() {
    let n = list_style("N", &[("1", ".", 1, 1), ("a", ".", 1, 1), ("", "▪", 1, 1)]);
    let four = list_style("F", &[("1", ".", 1, 4)]);
    let body = [
        list("N", "", &[(0, "하나"), (1, "가지"), (1, "나지"), (2, "점"), (0, "둘"), (1, "다지"), (0, "셋")]),
        "<text:p>사이 글</text:p>".into(),
        list("F", "", &[(0, "넷"), (0, "다섯")]),
        "<text:p>사이 글</text:p>".into(),
        list("N", "", &[(0, "새로"), (1, "안"), (0, "끝")]),
    ]
    .concat();
    let core = same(
        &odt(&(n + &four), &body),
        &["1. 하나", "  a. 가지", "  b. 나지", "    ▪ 점", "2. 둘", "  a. 다지", "3. 셋", "사이 글", "4. 넷", "5. 다섯", "사이 글", "1. 새로", "  a. 안", "2. 끝"],
    );
    // 앱만 아는 꼬리표는 남지 않는다.
    assert!(core.document().doc_info.para_shapes.iter().all(|s| s.para_level < 10));
}

/// 바깥 번호를 함께 보이는 스타일. 다시 시작한 안쪽 목록이 제 바깥 번호를 보이고, 바깥은 이어 센다.
#[test]
fn numbers_that_show_the_outer_one_stay() {
    let n = list_style("N", &[("1", ".", 1, 3), ("1", ".", 2, 1), ("가, 나, 다, ...", ")", 3, 2)]);
    let start = |text: &str| format!("<text:list text:style-name=\"N\"><text:list-item text:start-value=\"7\"><text:p>{text}</text:p><text:list><text:list-item text:start-value=\"5\"><text:p>안</text:p></text:list-item><text:list-item><text:p>안둘</text:p></text:list-item></text:list></text:list-item><text:list-item><text:p>밖</text:p><text:list><text:list-item><text:p>또 안</text:p></text:list-item></text:list></text:list-item></text:list>");
    let body = list("N", "", &[(0, "셋"), (1, "하나"), (2, "가지"), (2, "나지"), (1, "둘"), (0, "넷"), (1, "하나")]) + "<text:p>글</text:p>" + &start("일곱") + "<text:p>글</text:p>" + &list("N", "", &[(0, "다시"), (1, "안")]);
    let b = odt(&n, &body);
    let shown = b.now(|e| lines(e.core_for_test()));
    assert_eq!(shown[..3], ["3. 셋", "  3.1. 하나", "    3.1.나) 가지"], "{shown:?}");
    assert!(shown.contains(&"  7.5. 안".to_owned()) && shown.contains(&"  8.1. 또 안".to_owned()), "{shown:?}");
    same(&b, &shown.iter().map(String::as_str).collect::<Vec<_>>());
}

/// 그대로 적을 수 없는 번호는 세어 알린다: 바깥 번호를 함께 보이는 목록이, 더 길게 센 다른 목록 뒤에서 안쪽만 새로 셀 때.
#[test]
fn numbers_that_cannot_go_are_told() {
    let n = list_style("N", &[("1", ".", 1, 1), ("1", ".", 2, 1)]) + &list_style("F", &[("1", ".", 1, 1)]);
    let body = list("N", " xml:id=\"a\"", &[(0, "하나"), (0, "둘")])
        + &list("F", "", &[(0, "가"), (0, "나"), (0, "다"), (0, "라")])
        + "<text:list text:style-name=\"N\" text:continue-list=\"a\"><text:list-item><text:list><text:list-item text:start-value=\"7\"><text:p>일곱</text:p></text:list-item></text:list></text:list-item></text:list>";
    let b = odt(&n, &body);
    let shown = b.now(|e| lines(e.core_for_test()));
    let (core, notes) = hwpx(&b);
    let got = lines(&core);
    assert_eq!((&got[..6], got.len()), (&shown[..6], shown.len()));
    assert_ne!(got[6], shown[6], "이 번호를 적을 수 있게 되었으면 이 시험을 고친다");
    assert_eq!(notes, [r#"{"kind":"moved","what":"listing","count":1}"#]);
}

/// 아무렇게나 겹치고 끊기고 새로 세는 목록들.
#[test]
fn any_list_keeps_its_numbers() {
    let mut seed = 20_261_230_u32;
    let mut dice = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % n
    };
    for round in 0..12 {
        let mut text = String::new();
        for _ in 0..14 {
            // 목록 하나: 깊이마다 연 항목의 들여쓰기와 다음 번호(글머리표면 없음).
            let mut open: Vec<(usize, Option<u32>)> = Vec::new();
            for n in 0..1 + dice(7) {
                let depth = (dice(3) as usize).min(open.len());
                open.truncate(depth + 1);
                if open.len() == depth {
                    let pad = open.last().map_or(0, |o| o.0);
                    let ordered = dice(4) > 0;
                    let width = if ordered { 4 } else { 2 };
                    open.push((pad + width, ordered.then(|| if dice(3) == 0 { 1 + dice(12) } else { 1 })));
                }
                let (pad, number) = open.last_mut().unwrap();
                match number {
                    Some(k) => {
                        let mark = format!("{k}.");
                        text += &format!("{}{mark:<4}항목 {n}\n\n", " ".repeat(*pad - 4));
                        *k += 1;
                    }
                    None => text += &format!("{}- 항목 {n}\n\n", " ".repeat(*pad - 2)),
                }
                if dice(6) == 0 {
                    text += &format!("{}딸린 글\n\n", " ".repeat(*pad));
                }
            }
            text += if dice(2) == 0 { "사이 글\n\n" } else { "## 제목\n\n" };
        }
        let b = Bench::new("글.md", text.as_bytes());
        let shown = b.now(|e| lines(e.core_for_test()));
        assert!(shown.iter().filter(|l| l.contains(". 항목")).count() > 10, "{text}");
        let (core, notes) = hwpx(&b);
        assert_eq!(lines(&core), shown, "{round}: {text}");
        assert_eq!(notes, [""; 0], "{round}: {text}");
    }
}

/// LibreOffice가 적은 목록 문서도 화면 그대로다.
#[test]
fn lists_written_by_libreoffice_stay() {
    let b = Bench::new("글.odt", include_bytes!("odt_samples/lists.odt"));
    let shown = b.now(|e| lines(e.core_for_test()));
    let (core, notes) = hwpx(&b);
    assert_eq!(lines(&core), shown);
    assert!(!notes.iter().any(|n| n.contains("listing")), "{notes:?}");
}
