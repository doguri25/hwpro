//! 규칙마다 맞는 글·틀린 글·헷갈리는 글. 글은 모두 지어낸 것이다.

use super::*;

fn body(text: &str) -> Para<'_> {
    Para { text, place: 0, auto: false, table: false, shape: 0 }
}

fn check(lines: &[&str]) -> Vec<Finding> {
    run(&lines.iter().map(|t| body(t)).collect::<Vec<_>>())
}

/// (지금 글, 고친 글, 확실한가)
fn seen(lines: &[&str]) -> Vec<(String, Option<String>, bool)> {
    check(lines)
        .into_iter()
        .map(|f| {
            let old = lines[f.para].chars().skip(f.range.start as usize).take(f.range.len()).collect();
            (old, f.fix, f.sure)
        })
        .collect()
}

fn none(lines: &[&str]) {
    assert_eq!(seen(lines), Vec::new(), "{lines:?}");
}

/// 고치기가 있는 것을 `pick`대로 골라 뒤에서부터 바꾼 글.
fn apply(lines: &[String], pick: impl Fn(&Finding) -> bool) -> Vec<String> {
    let found = run(&lines.iter().map(|t| body(t)).collect::<Vec<_>>());
    let mut out: Vec<Vec<char>> = lines.iter().map(|l| l.chars().collect()).collect();
    for f in found.iter().rev().filter(|f| pick(f)) {
        if let Some(fix) = &f.fix {
            assert!(!f.range.is_empty(), "빈 범위: {f:?}");
            out[f.para].splice(f.range.start as usize..f.range.end as usize, fix.chars());
        }
    }
    out.into_iter().map(|l| l.into_iter().collect()).collect()
}

/// 확실한 것만 한 번에 고친 글.
fn fixed(line: &str) -> String {
    apply(&[line.to_string()], |f| f.sure).remove(0)
}

/// 고치기가 있는 것이 없어질 때까지 고친다. 끝나지 않으면 실패.
fn settle(lines: &[&str]) -> Vec<String> {
    let mut now: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    for _ in 0..8 {
        let next = apply(&now, |_| true);
        if next == now {
            return now;
        }
        now = next;
    }
    panic!("고쳐도 끝나지 않는다: {now:?}");
}

// ---- 날짜 ----

#[test]
fn date_wrong_forms_become_one_form() {
    for (old, new) in [
        ("일시: 2026.12.1", "일시: 2026. 12. 1."),
        ("일시: 2026.12.1.", "일시: 2026. 12. 1."),
        ("일시: 2026. 12. 01.", "일시: 2026. 12. 1."),
        ("일시: 2026. 03. 05. 14:00", "일시: 2026. 3. 5. 14:00"),
        ("일시: 2026년 12월 1일", "일시: 2026. 12. 1."),
        ("일시: 2026년12월1일(화)", "일시: 2026. 12. 1.(화)"),
        ("2026. 12. 1(화) 개최", "2026. 12. 1.(화) 개최"),
        ("2026년 12월 1일까지 냅니다.", "2026. 12. 1.까지 냅니다."),
        ("초등교육과-1234(2026.3.2.)호와 관련입니다.", "초등교육과-1234(2026. 3. 2.)호와 관련입니다."),
        ("기간: 2026.12.1.~2026.12.5.", "기간: 2026. 12. 1.~2026. 12. 5."),
        ("기간: 2026.12.1.-2026.12.5.", "기간: 2026. 12. 1.-2026. 12. 5."),
        ("기간: 2026.12.1 ~ 12.5", "기간: 2026. 12. 1. ~ 12. 5."),
        ("기간: 2026년 12월 1일(화) ~ 12월 4일(금)", "기간: 2026. 12. 1.(화) ~ 12. 4.(금)"),
        ("기간: 2026년 12월 1일 ~ 5일", "기간: 2026. 12. 1. ~ 12. 5."),
        ("2026년 12월 1일부터 12월 5일까지", "2026. 12. 1.부터 12. 5.까지"),
        ("2026.  12.  1.", "2026. 12. 1."),
        ("2026. 12. 1일부터 시행한다.", "2026. 12. 1.부터 시행한다."),
        ("2026.12.1 일부 개정", "2026. 12. 1. 일부 개정"),
        ("(2026.12.1일부개정)", "(2026. 12. 1.일부개정)"),
        ("2024.2.29.", "2024. 2. 29."),
    ] {
        assert_eq!(fixed(old), new);
        none(&[new]);
    }
}

#[test]
fn date_right_forms_are_quiet() {
    none(&["일시: 2026. 12. 1.(화) 14:00"]);
    none(&["기간: 2026. 12. 1.(화) ~ 12. 4.(금)"]);
    none(&["2026. 12. 1. 시행"]);
    none(&["2026\u{a0}. 12. 1."]);
}

#[test]
fn date_lookalikes_are_quiet() {
    for text in [
        // 문서 번호·전화번호·금액·소수·버전·주소
        "초등교육과-1234호",
        "초등교육과-2026.12.1 문서",
        "전화 02-2026-1234, 010-2026-1201",
        "전화 02.2026.1234",
        "예산 2,026.12원과 1,2026.12.1",
        "평균 2026.12",
        "버전 2026.12.1",
        "버전: 2026.12.1을 씁니다",
        "v2026.12.1과 Ver 2026.1.2",
        "2026.12.1.3 판",
        "주소 10.2026.12.1",
        "https://example.com/2026.12.1/a",
        // 법령·글 이름과 파일 이름
        "「2026.12.1 시행 규칙」에 따라",
        "『2026년 12월 1일의 기록』을 읽고",
        "“2026.12.1”이라는 글",
        "회의록_2026.12.1.hwp",
        "회의록 2026.12.1.hwpx를 엽니다",
        "회의록(2026.12.1) 최종.hwp",
        // 날짜가 아닌 달력 밖의 수
        "2026.13.1",
        "2026.2.30.",
        "2026.0.1.",
        "1234.12.1",
        "2026.12.123",
        "2026.12.1호",
        "2026.12.1개",
        // 길이를 말하는 것과 날이 이어지는 것
        "2026년 12월 1일간의 기록",
        "2026년 12월 1일차",
        "2026.12.1일간",
        "2026년 12월 1일, 3일에 모입니다",
        "2026년 12월 1일과 3일",
        "2026년 12월",
        "2026년 12월 1일부터 27년 1월 5일까지",
        "2026년 12월 1일 ~ 27년 1월 5일",
        "2026년 12월 1일(×), 2026.12.1. (X)",
        "2026학년도 12월 1일",
        // 계획에 없는 꼴
        "2026-12-01",
        "'26. 12. 1.",
        "12월 1일",
        "제2026.12.1.",
    ] {
        none(&[text]);
    }
}

#[test]
fn date_doubtful_ranges_are_not_sure() {
    // 해를 넘기는 범위와, 뒤가 날인지 알 수 없는 범위.
    assert_eq!(
        seen(&["2026. 12. 28. ~ 1.5"]),
        vec![("1.5".into(), Some("1. 5.".into()), false)]
    );
    assert_eq!(seen(&["2026.12.1~5"]), vec![("2026.12.1".into(), Some("2026. 12. 1.".into()), false)]);
    // `부터 5일 이내`는 날이 아니라 길이다.
    assert_eq!(fixed("2026년 12월 1일부터 5일 이내"), "2026. 12. 1.부터 5일 이내");
}

#[test]
fn date_message_names_the_fault() {
    let of = |t: &str| check(&[t]).remove(0).message;
    assert!(of("2026. 12. 01.").contains("0을"));
    assert!(of("2026년 12월 1일").contains("글자를 빼고"));
    assert!(of("2026. 12. 1").contains("일 뒤에도"));
    assert!(of("2026.12.1.").contains("한 칸씩"));
}

// ---- 요일 ----

#[test]
fn weekday_is_told_but_never_sure() {
    // 2026. 12. 1.은 화요일이다.
    assert_eq!(seen(&["2026. 12. 1.(수)"]), vec![("수".into(), Some("화".into()), false)]);
    assert_eq!(seen(&["2026. 12. 1.(수요일)"]), vec![("수".into(), Some("화".into()), false)]);
    assert_eq!(seen(&["2026. 12. 1.(화) ~ 12. 3.(금)"]), vec![("금".into(), Some("목".into()), false)]);
    assert_eq!(seen(&["2026. 12. 28.(월) ~ 1. 5.(월)"]), vec![("월".into(), Some("화".into()), false)]);
    let f = check(&["2026. 12. 1.(수)"]).remove(0);
    assert_eq!(f.rule, Rule::Weekday);
    assert!(f.message.contains("화요일"));
}

#[test]
fn weekday_right_or_unclear_is_quiet() {
    none(&["2026. 12. 1.(화)"]);
    none(&["2026. 12. 1. (화요일)"]);
    none(&["2026. 12. 1.(일 8시간)"]);
    none(&["2026. 12. 1.(월 1회)"]);
    none(&["12. 1.(수)"]);
    for (y, m, d, w) in [(2000, 2, 29, '화'), (1999, 12, 31, '금'), (2024, 1, 1, '월'), (2026, 3, 1, '일'), (2026, 12, 25, '금')] {
        none(&[&format!("{y}. {m}. {d}.({w})")]);
    }
}

// ---- 시각 ----

#[test]
fn time_becomes_24_hour() {
    for (old, new) in [
        ("오후 3시 20분에 시작", "15:20에 시작"),
        ("오후 3시", "15:00"),
        ("오전 9시", "09:00"),
        ("오전 7시 9분", "07:09"),
        ("오후 3:20", "15:20"),
        ("오전9시30분", "09:30"),
        ("오전 9시~오후 6시", "09:00~18:00"),
        ("오전 9시부터 오후 4시 30분까지", "09:00부터 16:30까지"),
        ("오후 15시", "15:00"),
        ("오전 0시", "00:00"),
    ] {
        assert_eq!(fixed(old), new);
        none(&[new]);
    }
}

#[test]
fn time_ranges_that_inherit_noon_are_not_sure() {
    for (old, new) in [
        ("오후 3시~5시", "15:00~17:00"),
        ("오후 3시 ~ 4시 30분", "15:00 ~ 16:30"),
        ("오전 9시부터 12시까지", "09:00부터 12:00까지"),
    ] {
        assert_eq!(seen(&[old]).len(), 1, "{old}");
        assert_eq!(fixed(old), old);
        assert_eq!(settle(&[old]), [new]);
    }
    assert_eq!(seen(&["오후 12시"]), vec![("오후 12시".into(), Some("12:00".into()), false)]);
}

#[test]
fn time_lookalikes_are_quiet() {
    for text in [
        "오후 3시간 동안",
        "오전 12시",
        "오전 9시 반",
        "오전 10시~2시",
        "오후 3시, 5시",
        "오전·오후 3시",
        "오전, 오후 2시",
        "오후 25시",
        "오후 3시 75분",
        "오후 3시내",
        "오후 3:20:15",
        "오후 3시 20분 15초",
        "오후 3시 20분(×)",
        "오후 3명",
        "오후 일정",
        "15시 20분",
        "“오후 3시의 약속”을 읽고",
        "오후 3:2",
    ] {
        none(&[text]);
    }
}

// ---- 항목 번호 ----

#[test]
fn item_order_in_full_is_quiet() {
    none(&["1. 목적", "가. 배경", "1) 하나", "가) 둘", "(1) 셋", "(가) 넷", "① 다섯", "㉮ 여섯", "㉯ 일곱", "2. 방침"]);
    none(&["1. 목적", "  가. 배경", "  나. 내용", "2. 방침", "  가. 하나", "  나. 둘", "  다. 셋"]);
    // 기호 항목과 번호 없는 이음 문단
    none(&["1. 목적", "이어지는 글", "□ 기호", "- 붙임표", "2. 방침"]);
    // 새 목록
    none(&["1. 하나", "2. 둘", "1. 다시 하나", "2. 다시 둘"]);
}

#[test]
fn item_fix_needs_both_neighbours() {
    assert_eq!(seen(&["1. 가나", "2. 다라", "2. 마바", "4. 사아"]), vec![("2".into(), Some("3".into()), true)]);
    assert_eq!(seen(&["1. 가나", "3. 다라", "3. 마바"]), vec![("3".into(), Some("2".into()), true)]);
    assert_eq!(seen(&["가. 하나", "나. 둘", "나. 셋", "라. 넷"]), vec![("나".into(), Some("다".into()), true)]);
    assert_eq!(seen(&["① 하나", "② 둘", "② 셋", "④ 넷"]), vec![("②".into(), Some("③".into()), true)]);
    // 뒤가 확인해 주지 않으면 확실하지 않다.
    assert_eq!(seen(&["1. 가나", "2. 다라", "2. 마바"]), vec![("2".into(), Some("3".into()), false)]);
    // 사이에 아래 단계가 있어도 같은 단계끼리 견준다.
    assert_eq!(
        seen(&["1. 가나", "가. 하나", "나. 둘", "2. 다라", "가. 하나", "2. 마바", "4. 사아"]),
        vec![("2".into(), Some("3".into()), true)]
    );
}

#[test]
fn item_gap_is_only_told() {
    let f = check(&["1. 가나", "2. 다라", "4. 마바", "5. 사아"]);
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].rule, &f[0].fix, f[0].sure), (Rule::Item, &None, false));
    assert!(f[0].message.contains("3."));
}

#[test]
fn item_lookalikes_are_quiet() {
    // 날짜·소수로 시작하는 문단, 회사·단체 표시, 멀리 떨어진 수
    none(&["1. 하나", "2. 둘", "12. 1.(화) 모임", "3. 셋"]);
    none(&["1. 하나", "3.5점 이상", "2. 둘"]);
    none(&["1. 하나", "2. 5.18 민주화 운동", "3. 셋"]);
    none(&["(사)한국독서회", "(주)빛글", "(가칭) 모임"]);
    none(&["1. 하나", "2. 둘", "15. 다른 목록", "16. 이어짐"]);
    none(&["2) 앞 문서에서 이어짐", "3) 다음"]);
    none(&["1. 하나", "2. 둘", "3. 셋", "2. 다른 데", "3. 이어짐"]);
    none(&["다. 라는 말", "가.", "나."]);
    // 여러 항목을 한 줄로 줄인 신구 대조표
    none(&["1.ㆍ2. (생략)", "3. 셋"]);
    none(&["1. ∼ 3. (앞과 같다)", "4. 넷", "5. 다섯"]);
    none(&["가.~다. (생략)", "라. 넷"]);
    none(&["① 하나", "② ∼ ④ (생략)", "⑤ 다섯"]);
    // 장·절·조가 바뀌면 새 목록이다.
    none(&["1. 하나", "2. 둘", "제2장 다음 장", "2. 둘", "제3조(목적) 글", "4. 넷", "Ⅱ. 방침", "5. 다섯"]);
    // 앞의 항목을 가리키는 말
    none(&["(1) 하나", "(2) 둘", "(2)의 방법은 쉽다."]);
    none(&["① 하나", "② 둘", "②는 어렵다."]);
    // 표지에 글이 붙은 항목과 소수
    none(&["1. 하나", "2.English", "3. 셋"]);
    none(&["1. 하나", "2.3일 동안", "3. 셋"]);
    none(&["1. 하나", "2.5점 이상", "2. 둘"]);
    // 글이 비어 있는 항목도 차례를 잇는다.
    none(&["(1) 하나", "(2) ", "(3) 셋"]);
    // 한 줄에 여럿 적은 보기
    none(&["① 하나  ② 둘  ③ 셋", "④ 넷", "⑤ 다섯"]);
    none(&["① 하나②둘", "③ 셋\t④ 넷", "⑤ 다섯"]);
    none(&["1) 하나  2) 둘", "3) 셋"]);
    none(&["1. 하나  2. 둘", "3. 셋"]);
    // 글 속의 날짜(` 2.`)를 다음 번호로 잘못 읽지 않는다.
    assert_eq!(seen(&["1. 2026. 3. 2. 모임", "2. 둘", "2. 셋", "4. 넷"]), vec![("2".into(), Some("3".into()), true)]);
}

#[test]
fn item_other_shape_auto_and_cells_do_not_mix() {
    let mut p: Vec<Para> = ["1. 하나", "2. 둘", "2. 모양이 다른 줄"].iter().map(|t| body(t)).collect();
    p[2].shape = 7;
    assert_eq!(run(&p), Vec::new());
    // 자동 번호 문단은 보지 않고, 거기서 목록이 끊긴다.
    let mut p: Vec<Para> = ["1. 하나", "2. 둘", "자동 번호", "2. 셋"].iter().map(|t| body(t)).collect();
    p[2].auto = true;
    assert_eq!(run(&p), Vec::new());
    let mut p: Vec<Para> = ["1. 하나", "2. 둘", "2. 셋"].iter().map(|t| body(t)).collect();
    p[2].auto = true;
    assert_eq!(run(&p), Vec::new());
    // 칸마다 따로 잇는다.
    let mut p: Vec<Para> = ["1. 하나", "2. 칸", "2. 둘", "3. 칸"].iter().map(|t| body(t)).collect();
    (p[1].place, p[3].place) = (1, 1);
    assert_eq!(run(&p), Vec::new());
}

#[test]
fn item_level_order_only_in_official_text() {
    let lines = ["1. 목적", "1) 하나", "2) 둘", "2. 방침", "1) 하나", "붙임  계획서 1부.  끝."];
    let f = check(&lines);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!((f[0].para, &f[0].fix, f[0].sure), (1, &None, false));
    assert!(f[0].message.contains("가."));
    none(&lines[..5]);
}

// ---- 붙임 ----

#[test]
fn attach_head_and_copies() {
    for (old, new) in [
        ("붙임: 계획서 1부.  끝.", "붙임  계획서 1부.  끝."),
        ("붙 임  계획서 1부.  끝.", "붙임  계획서 1부.  끝."),
        ("첨부 : 계획서 1부.  끝.", "붙임  계획서 1부.  끝."),
        ("붙임 계획서 1부.  끝.", "붙임  계획서 1부.  끝."),
        ("붙임  계획서 1부  끝.", "붙임  계획서 1부.  끝."),
        ("붙임1. 계획서 1부.  끝.", "붙임  1. 계획서 1부.  끝."),
        ("붙임:계획서 각 1부", "붙임  계획서 각 1부.  끝."),
    ] {
        assert_eq!(fixed(old), new);
        none(&[new]);
    }
}

#[test]
fn attach_many_need_numbers() {
    let old = ["붙임  계획서 1부.", "      명단 1부.  끝."];
    let f = check(&old);
    assert_eq!(f.len(), 2, "{f:?}");
    assert!(f.iter().all(|f| f.rule == Rule::Attach && !f.sure));
    assert_eq!(settle(&old), ["붙임  1. 계획서 1부.", "      2. 명단 1부.  끝."]);
    none(&["붙임  1. 계획서 1부.", "      2. 명단 1부.", "      3. 서식 1부.  끝."]);
    // 첫 줄만 고친 뒤에도 나머지 줄의 번호를 계속 짚는다.
    let old = ["붙임  1. 계획서 1부.", "      명단 1부.", "      3. 서식 1부.  끝."];
    let f = check(&old);
    assert_eq!((f[0].rule, &f[0].fix), (Rule::Attach, &Some("2. 명단".to_string())));
    assert_eq!(settle(&old)[1], "      2. 명단 1부.");
    // 번호가 겹치면 항목 규칙이 잡는다.
    let f = check(&["붙임  1. 계획서 1부.", "      2. 명단 1부.", "      2. 서식 1부.", "      4. 지도 1부.  끝."]);
    assert_eq!(f.iter().map(|f| (f.rule, f.sure)).collect::<Vec<_>>(), [(Rule::Item, true)]);
}

#[test]
fn attach_lookalikes_are_quiet() {
    for text in [
        "첨부 파일을 참고하세요.",
        "붙임 참고",
        "붙임과 같이 냅니다.",
        "붙임 1",
        "붙임 1. 사업 개요",
        "붙임 3 : 심의 결과서 6부",
        "붙임 2 심의 결과서 6부",
        "[붙임 2] 서식",
        "첨부서류 목록",
        "붙임성이 좋은 아이",
        "붙임\t계획서 1부.  끝.",
    ] {
        none(&[text]);
    }
}

// ---- 끝 ----

#[test]
fn end_mark_is_added_after_attach_or_body() {
    assert_eq!(fixed("붙임  계획서 1부."), "붙임  계획서 1부.  끝.");
    assert_eq!(fixed("붙임  계획서 1부"), "붙임  계획서 1부.  끝.");
    let old = ["수신  관내 학교장", "제목  독서 행사 안내", "1. 독서 행사를 알립니다."];
    assert_eq!(seen(&old), vec![("알립니다.".into(), Some("알립니다.  끝.".into()), true)]);
    // 발신 명의가 뒤에 있으면 하나씩 보고 고치게 한다.
    let old = ["수신  관내 학교장", "1. 독서 행사를 알립니다.", "", "빛글초등학교장"];
    assert_eq!(seen(&old), vec![("알립니다.".into(), Some("알립니다.  끝.".into()), false)]);
    // 항목으로 끝나는 본문. 앞 문장 뒤에 잘못 붙이지 않는다.
    let old = ["수신  관내 학교장", "1. 다음과 같이 엽니다.", "  가. 때: 2026. 12. 1.", "  나. 곳: 도서관"];
    let f = check(&old);
    assert_eq!(f.iter().map(|f| (f.para, f.sure)).collect::<Vec<_>>(), [(3, false)]);
}

#[test]
fn end_mark_spacing_and_dot() {
    for (old, new) in [
        ("붙임  계획서 1부. 끝.", "붙임  계획서 1부.  끝."),
        ("붙임  계획서 1부.끝.", "붙임  계획서 1부.  끝."),
        ("붙임  계획서 1부.  끝", "붙임  계획서 1부.  끝."),
        ("붙임  계획서 1부.    끝.", "붙임  계획서 1부.  끝."),
    ] {
        assert_eq!(fixed(old), new);
    }
    none(&["붙임  계획서 1부.", "끝."]);
    none(&["붙임  계획서 1부.", "  끝."]);
    none(&["수신  관내 학교장", "1. 알립니다.  끝.", "", "빛글초등학교장"]);
}

#[test]
fn end_after_table_is_only_told() {
    let mut p: Vec<Para> = ["수신  관내 학교장", "1. 다음과 같습니다.", "", "칸 글", ""].iter().map(|t| body(t)).collect();
    p[2].table = true;
    p[3].place = 1;
    let f = run(&p);
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].rule, f[0].para, &f[0].fix, f[0].sure), (Rule::End, 1, &None, false));
    assert!(f[0].message.contains("표"));
}

#[test]
fn end_is_off_outside_official_text() {
    none(&["오늘은 도서관에 갔다.", "책을 세 권 읽었다."]);
    none(&["제목: 여름 방학 이야기", "바다에 갔다."]);
    none(&["수신호를 배웠다.", "제목을 정했다."]);
    none(&["드디어 수업 끝"]);
    // 머리에서 먼 `수신처`는 두문이 아니다.
    let mut long = vec!["책을 읽었다."; 40];
    long.push("수신처 : 도서관");
    none(&long);
    // 끝 표시 뒤에 같은 문단으로 다른 글이 이어진다.
    none(&["붙임  계획서 1부.  끝.\n담당 부서"]);
    // 붙임 뒤에 번호만 이어지는 글은 첨부물이 아니다.
    none(&["붙임  1. 계획서 1부.  끝.", "2. 다른 글"]);
    // 공문이어도 문장 속의 '끝'은 끝 표시가 아니다.
    none(&["붙임  계획서 1부.  끝.", "여름의 끝", "복도 끝"]);
}

// ---- 함께 ----

#[test]
fn messy_letter_settles_to_nothing() {
    let old = [
        "수신: 관내 학교장",
        "제목  독서 행사 안내",
        "1. 초등교육과-1234(2026.3.2.)호와 관련입니다.",
        "2. 다음과 같이 엽니다.",
        "  가. 때: 2026년 12월 1일(수) 오후 3시 20분 ~ 오후 5시",
        "  나. 곳: 도서관",
        "  나. 대상: 5학년 23명",
        "  라. 예산: 1,200,000원",
        "2. 자세한 것은 붙임을 보십시오.",
        "",
        "첨부: 계획서 1부",
        "      명단 1부",
    ];
    let new = settle(&old);
    assert_eq!(new[4], "  가. 때: 2026. 12. 1.(화) 15:20 ~ 17:00");
    assert_eq!(new[6], "  다. 대상: 5학년 23명");
    assert_eq!(new[8], "3. 자세한 것은 붙임을 보십시오.");
    assert_eq!(new[10], "붙임  1. 계획서 1부.");
    assert_eq!(new[11], "      2. 명단 1부.  끝.");
    let lines: Vec<&str> = new.iter().map(String::as_str).collect();
    none(&lines);
}

#[test]
fn findings_are_ordered_numbered_and_apart() {
    let f = check(&["오후 3시, 2026.12.1과 2026년 12월 2일(월)", "2026.1.1"]);
    assert_eq!(f.iter().map(|f| f.id).collect::<Vec<_>>(), (0..f.len() as u32).collect::<Vec<_>>());
    assert!(f.windows(2).all(|w| w[0].para < w[1].para || w[0].range.end <= w[1].range.start));
    assert_eq!(f.len(), 5);
}

/// 1만 문단을 0.5초 안에 살핀다(문서에서 글을 꺼내는 시간은 빼고). 시험 빌드에서도 지킨다.
#[test]
fn ten_thousand_paragraphs_stay_under_half_a_second() {
    let lines: Vec<String> = (0..10_000)
        .map(|i| match i % 5 {
            0 => format!("{}. 2026. 12. {}. 도서관에서 모이고 오후 3시에 마칩니다.", i % 99 + 1, i % 28 + 1),
            1 => format!("  가. 예산은 {},200원이고 2026.3.{}부터 씁니다.", i, i % 28 + 1),
            _ => "학생들이 책을 읽고 이야기를 나누었습니다. 다음 주에도 이어 갑니다.".to_string(),
        })
        .collect();
    let paras: Vec<Para> = lines.iter().map(|t| body(t)).collect();
    // 다른 시험과 나란히 돌 때는 차례를 빼앗긴 시간까지 재어지므로, 열 번까지 재어 한 번이라도 들면 된다.
    let mut fastest = std::time::Duration::MAX;
    for _ in 0..10 {
        let t = std::time::Instant::now();
        let n = run(&paras).len();
        fastest = fastest.min(t.elapsed());
        assert!(n > 1000);
        if fastest.as_millis() < 500 {
            break;
        }
    }
    println!("1만 문단 {fastest:?}");
    assert!(fastest.as_millis() < 500, "{fastest:?}");
}
