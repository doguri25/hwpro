//! 추리기의 표 시험. 문서는 `Doc`으로 짠다: 본문 줄과 표(이름표 칸, 병합 칸).

use super::*;

/// 시험용 문서. 문단마다 이름표(`#0`, `#1`…)는 넣은 차례다.
#[derive(Default)]
pub(super) struct Doc {
    paras: Vec<(String, u32, Option<CellAt>)>,
    lists: u32,
    tables: u32,
}

/// 칸 하나: (행, 열, 행 병합, 열 병합, 바탕색, 글). 글의 `\n`은 칸 안 문단 나눔.
pub(super) type C<'a> = (u32, u32, u32, u32, u32, &'a str);

impl Doc {
    pub(super) fn body(lines: &[&str]) -> Doc {
        Doc { lists: 1, ..Doc::default() }.lines(lines)
    }

    pub(super) fn lines(mut self, lines: &[&str]) -> Doc {
        self.paras.extend(lines.iter().map(|l| (l.to_string(), 0, None)));
        self
    }

    pub(super) fn table(mut self, cells: &[C]) -> Doc {
        let table = self.tables;
        self.tables += 1;
        for &(row, col, rows, cols, shade, text) in cells {
            let list = self.lists;
            self.lists += 1;
            let at = CellAt { table, row, col, rows, cols, shade };
            self.paras.extend(text.split('\n').map(|t| (t.to_string(), list, Some(at))));
        }
        self
    }

    /// 한 칸이 1×1인 표. 줄마다 `|`로 칸을 가른다.
    pub(super) fn grid(self, rows: &[&str]) -> Doc {
        self.headed(0, rows)
    }

    /// [`Doc::grid`]와 같고 첫 줄만 바탕색이 `shade`다.
    pub(super) fn headed(self, shade: u32, rows: &[&str]) -> Doc {
        let shade = |r: usize| if r == 0 { shade } else { 0 };
        let cells: Vec<C> = rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| row.split('|').enumerate().map(move |(c, t)| (r as u32, c as u32, 1, 1, shade(r), t.trim())))
            .collect();
        self.table(&cells)
    }

    fn pick(&self, request: &str) -> Result<Found, Miss> {
        self.pick_at(request, None, &[])
    }

    pub(super) fn pick_at(&self, request: &str, caret: Option<usize>, locked: &[usize]) -> Result<Found, Miss> {
        pick(request, &self.spots(), caret, &mut |i| locked.contains(&i))
    }

    fn spots(&self) -> Vec<Spot<'_>> {
        self.paras.iter().map(|(t, list, cell)| Spot { text: t, list: *list, cell: *cell }).collect()
    }

    /// 고칠 문단의 글. 이름표 칸은 앞에 `^`를 붙인다. 문서 차례.
    fn sent(&self, request: &str) -> Vec<String> {
        match self.pick(request) {
            Ok(f) => self.texts(&f),
            Err(m) => vec![format!("{m:?}")],
        }
    }

    pub(super) fn texts(&self, f: &Found) -> Vec<String> {
        let mut all: Vec<(usize, String)> = f.target.iter().map(|&i| (i, self.paras[i].0.clone())).collect();
        all.extend(f.label.iter().map(|&i| (i, format!("^{}", self.paras[i].0))));
        all.sort();
        all.into_iter().map(|(_, t)| t).collect()
    }
}

fn none(word: &str) -> impl Fn(&Result<Found, Miss>) -> bool + '_ {
    move |r| matches!(r, Err(Miss::None { word: w, .. }) if w == word)
}

/// 찾을 말: 조사를 떼고, 빈칸을 무시하고, 긴 말부터.
#[test]
fn words_before_particles_longest_first() {
    let doc = Doc::body(&["1. 제출기한: 2026. 12. 20.(일)까지", "2. 접수 기한: 2026. 12. 10.까지", "3. 장소: 시청 3층", "4. 담당자: 김하나", "끝."]);
    let table: &[(&str, &[usize])] = &[
        ("제출 기한을 12월 23일로 바꿔 줘", &[0]),
        ("제출기한을 12월 23일로 바꿔줘", &[0]),
        // 제출 기한이 아니라도 긴 말이 없으면 짧은 말로.
        ("마감 기한을 12월 23일로 바꿔 줘", &[0, 1]),
        ("기한은 12월 23일로 해 줘", &[0, 1]),
        ("장소를 5층으로 바꿔 줘", &[2]),
        ("장소가 5층으로 바뀌었어", &[2]),
        ("담당자의 이름을 박두리로 바꿔 줘", &[3]),
        ("장소만 5층으로 고쳐 줘", &[2]),
        // 조사를 빼고 적었다.
        ("장소 5층으로 바꿔 줘", &[2]),
        ("제출 기한 12월 23일로", &[0]),
        // 대상이 둘.
        ("기한을 12월 23일로, 장소를 5층으로 바꿔 줘", &[0, 1, 2]),
        ("장소와 담당자를 비워 줘", &[2, 3]),
        ("장소, 담당자를 고쳐 줘", &[2, 3]),
        ("장소 및 담당자를 고쳐 줘", &[2, 3]),
    ];
    for (request, want) in table {
        let r = doc.pick(request).unwrap_or_else(|m| panic!("{request}: {m:?}"));
        assert_eq!((r.kind, r.target.as_slice(), r.label.len(), r.confirm), (Kind::Word, *want, 0, false), "{request}");
    }
}

/// 조사처럼 끝나는 이름씨는 통째로 본다.
#[test]
fn nouns_that_end_like_particles_stay_whole() {
    let doc = Doc::body(&["회의 장소는 본관이다", "회사 휴가 3일", "평가 결과를 알린다", "우리 마을 소개", "국가 기관"]);
    let table: &[(&str, &[usize])] = &[
        ("회의 장소를 별관으로 바꿔 줘", &[0]),
        ("회의를 모임으로 바꿔 줘", &[0]),
        ("휴가를 5일로 바꿔 줘", &[1]),
        ("평가 결과를 지워 줘", &[2]),
        ("평가를 심사로 바꿔 줘", &[2]),
        ("마을을 동네로 바꿔 줘", &[3]),
        ("마을 소개를 줄여 줘", &[3]),
        ("국가를 나라로 바꿔 줘", &[4]),
    ];
    for (request, want) in table {
        assert_eq!(doc.pick(request).map(|r| r.target), Ok(want.to_vec()), "{request}");
    }
}

/// 따옴표 안 글이 먼저이고, 새 값으로 적은 따옴표는 찾지 않는다. 찾지 못하면 다른 말로 넘어가지 않는다.
#[test]
fn quoted_words_win() {
    let doc = Doc::body(&["제목: 가을 운동회 안내", "가을 소풍", "봄 운동회", "담당자: 김하나"]);
    let table: &[(&str, &[usize])] = &[
        ("'가을 운동회'를 '봄 운동회'로 바꿔 줘", &[0]),
        ("“가을운동회”를 고쳐 줘", &[0]),
        ("제목을 \"봄 소풍 안내\"로 바꿔 줘", &[0]),
        ("「가을」을 모두 「겨울」로", &[0, 1]),
        ("'운동회'라는 말을 '체육 대회'로 바꿔 줘", &[0, 2]),
        ("'담당자' → '책임자'", &[3]),
    ];
    for (request, want) in table {
        assert_eq!(doc.pick(request).map(|r| r.target), Ok(want.to_vec()), "{request}");
    }
    assert!(none("겨울 방학")(&doc.pick("'겨울 방학' 제목을 고쳐 줘")));
}

/// 표: 이름표 칸의 오른쪽과 아래 칸. 이름표 칸은 함께 보낸다(`^`).
#[test]
fn table_labels_pair_with_right_and_below() {
    let right = Doc::body(&["신청서"]).grid(&["제출 기한 | 2026. 12. 20.", "담당자 | 김하나", "비고 | "]);
    assert_eq!(right.sent("제출 기한을 12월 23일로 바꿔 줘"), ["^제출 기한", "2026. 12. 20."]);
    assert_eq!(right.sent("담당자를 박두리로 바꿔 줘"), ["^담당자", "김하나"]);
    // 옆이 비었으면 고칠 글이 없으므로 이름표뿐이다.
    assert_eq!(right.sent("비고를 없음으로 바꿔 줘"), ["비고"]);

    // 날짜가 아래에만 있으면 오른쪽이 비지 않아도 아래.
    let below = Doc::body(&[]).grid(&["행사 | 기간 | 장소", "운동회 | 2026. 5. 1. ~ 5. 3. | 운동장"]);
    assert_eq!(below.sent("기간을 5월 4일까지로 바꿔 줘"), ["^기간", "2026. 5. 1. ~ 5. 3."]);
    // 둘 다면 둘 다.
    let both = Doc::body(&[]).grid(&["기간 | 2026. 5. 1.", "2026. 6. 1. | 운동장"]);
    assert_eq!(both.sent("기간을 5월 4일로 바꿔 줘"), ["^기간", "2026. 5. 1.", "2026. 6. 1."]);

    // 바탕색이 같은 이름표 줄이면 아래, 옆 칸만 색이 다르면 옆.
    let head = Doc::body(&[]).table(&[(0, 0, 1, 1, 7, "이름"), (0, 1, 1, 1, 7, "소속"), (1, 0, 1, 1, 0, "김하나"), (1, 1, 1, 1, 0, "총무과")]);
    assert_eq!(head.sent("이름을 박두리로 바꿔 줘"), ["^이름", "김하나"]);
    let side = Doc::body(&[]).table(&[(0, 0, 1, 1, 7, "이름"), (0, 1, 1, 1, 0, "김하나"), (1, 0, 1, 1, 7, "소속"), (1, 1, 1, 1, 0, "총무과")]);
    assert_eq!(side.sent("이름을 박두리로 바꿔 줘"), ["^이름", "김하나"]);
}

/// 값마다 제 이름표를 준다: 같은 줄의 이름, 그다음 열의 이름표. 다른 사람의 이름은 붙지 않는다.
#[test]
fn every_value_knows_its_own_labels() {
    let named = |doc: &Doc, request: &str| -> Vec<String> {
        let f = doc.pick(request).unwrap();
        let text = |i: usize| doc.paras[i].0.clone();
        let spots = doc.spots();
        f.target.iter().map(|&i| [f.names(&spots, i).into_iter().map(text).collect::<Vec<_>>().join("·"), text(i)].join(": ")).collect()
    };
    let form = Doc::body(&["담당자는 추후 알림"]).grid(&["제출 기한 | 2026. 12. 20.", "담당자 | 김하나"]);
    assert_eq!(named(&form, "담당자를 박두리로 바꿔 줘").last().unwrap(), "담당자: 김하나");
    let list = Doc::body(&[]).grid(&["이름 | 소속 | 연락처", "김하나 | 총무과 | 02-111-1111", "이두리 | 기획과 | 02-222-2222"]);
    assert_eq!(named(&list, "이두리 연락처를 02-333-3333으로 바꿔 줘"), ["이두리·연락처: 02-222-2222"]);
    let both = named(&list, "김하나와 이두리 연락처를 모두 지워 줘");
    assert_eq!(both, ["김하나·연락처: 02-111-1111", "이두리·연락처: 02-222-2222"]);
}

/// 병합 칸: 이름표가 두 줄을 차지하면 오른쪽 두 칸, 두 열을 차지하면 아래 두 칸 가운데 그 꼴이 든 것.
#[test]
fn merged_cells_pair_by_span() {
    let tall = Doc::body(&[]).table(&[
        (0, 0, 2, 1, 0, "기간"),
        (0, 1, 1, 1, 0, "1차 2026. 5. 1."),
        (0, 2, 1, 1, 0, "2026. 9. 9."),
        (1, 1, 1, 1, 0, "2차 2026. 6. 1."),
        (2, 0, 1, 1, 0, "장소"),
    ]);
    assert_eq!(tall.sent("기간을 7월 1일로 바꿔 줘"), ["^기간", "1차 2026. 5. 1.", "2차 2026. 6. 1."]);
    let wide = Doc::body(&[]).table(&[(0, 0, 1, 2, 0, "일시"), (0, 2, 1, 1, 0, "비고"), (1, 0, 1, 1, 0, "12월 3일"), (1, 1, 1, 1, 0, "오전"), (1, 2, 1, 1, 0, "12월 4일")]);
    assert_eq!(wide.sent("일시를 12월 5일로 바꿔 줘"), ["^일시", "12월 3일"]);
}

/// 바꿀 값이 날짜면 날짜가 곁에 있는 곳만: 같은 문단 → 옆·아래 칸 → 바로 다음 문단.
#[test]
fn a_date_value_prefers_places_with_dates() {
    let same = Doc::body(&["기한을 꼭 지켜 주세요", "기한: 2026. 12. 20.", "기한이 지나면 받지 않습니다"]);
    assert_eq!(same.sent("기한을 12월 23일로 바꿔 줘"), ["기한: 2026. 12. 20."]);
    assert_eq!(same.sent("기한을 다음 주 수요일로 바꿔 줘"), ["기한: 2026. 12. 20."]);
    // 날짜가 아닌 값이면 가리지 않는다.
    assert_eq!(same.sent("기한을 마감으로 바꿔 줘").len(), 3);
    // 이름표 줄 바로 다음 문단.
    let next = Doc::body(&["1. 제출 기한", "2026. 12. 20.(일) 18:00", "2. 장소", "시청"]);
    assert_eq!(next.sent("제출 기한을 12월 23일로 바꿔 줘"), ["1. 제출 기한", "2026. 12. 20.(일) 18:00"]);
    // 곁에 날짜가 없으면 그 말이 있는 곳.
    let far = Doc::body(&["제출 기한 엄수", "안내", "2026. 12. 20."]);
    assert_eq!(far.sent("제출 기한을 12월 23일로 바꿔 줘"), ["제출 기한 엄수"]);
    // 긴 말의 곁에 날짜가 없고 짧은 말의 곁에 있으면 그곳.
    let short = Doc::body(&["제출 기한 엄수"]).grid(&["기한 | 2026. 12. 20."]);
    assert_eq!(short.sent("제출 기한을 12월 23일로 바꿔 줘"), ["^기한", "2026. 12. 20."]);
    // 시각과 금액도 같다.
    let time = Doc::body(&["회의는 짧게 합니다", "회의: 14:00 본관"]);
    assert_eq!(time.sent("회의를 15시로 바꿔 줘"), ["회의: 14:00 본관"]);
    let won = Doc::body(&["참가비 안내"]).grid(&["참가비 | 12,000원"]);
    assert_eq!(won.sent("참가비를 15,000원으로 바꿔 줘"), ["^참가비", "12,000원"]);
}

/// 갈래 낱말: 그 꼴이 든 문단. 이름표로도 있으면 이름표가 먼저이되, 모두라고 하면 갈래가 먼저.
#[test]
fn sort_words_find_every_shape() {
    let lines = ["행사일 2026. 5. 1.", "문의: 02-123-4567", "참가비 12,000원", "시작 14:00", "버전 1.2.3"];
    let doc = Doc::body(&lines);
    let table: &[(&str, Sort, usize)] = &[
        ("날짜를 다음 주로 바꿔 줘", Sort::Date, 0),
        ("일자를 모두 하루 미뤄 줘", Sort::Date, 0),
        ("전화번호를 바꿔 줘", Sort::Phone, 1),
        ("금액을 두 배로 올려 줘", Sort::Money, 2),
        ("시간을 30분씩 늦춰 줘", Sort::Time, 3),
        ("시각을 전부 30분 늦춰 줘", Sort::Time, 3),
    ];
    for (request, sort, want) in table {
        assert_eq!(doc.pick(request).map(|r| (r.kind, r.target)), Ok((Kind::Sort(*sort), vec![*want])), "{request}");
    }
    let label = Doc::body(&["행사일 2026. 5. 1."]).grid(&["날짜 | 2026. 6. 1."]);
    assert_eq!(label.sent("날짜를 6월 3일로 바꿔 줘"), ["^날짜", "2026. 6. 1."]);
    assert_eq!(label.sent("날짜를 모두 다음 주로 바꿔 줘"), ["행사일 2026. 5. 1.", "2026. 6. 1."]);
    assert_eq!(label.sent("날짜를 다 다음 주로 바꿔 줘").len(), 2);
    // 꾸미는 말이 있으면 그 말 곁의 날짜.
    let two = Doc::body(&["회의: 2026. 5. 1.", "소풍: 2026. 5. 9."]);
    assert_eq!(two.sent("회의 날짜를 5월 2일로 바꿔 줘"), ["회의: 2026. 5. 1."]);
    // 앞말이 문서에 없고 날짜가 여럿이면 어느 것인지 묻는다.
    assert_eq!(two.pick("행사 날짜를 5월 2일로 바꿔 줘"), Err(Miss::Many { word: "날짜".into(), count: 2 }));
    assert!(none("날짜")(&Doc::body(&["안녕하세요"]).pick("날짜를 바꿔 줘")));
}

/// 문서 전체: 글이 있는 문단 전부. 갈래 낱말이나 따옴표 글이 함께 있으면 필요한 곳만.
#[test]
fn whole_document_when_asked() {
    let doc = Doc::body(&["첫째", "", "  ", "둘째 2026. 5. 1."]).grid(&["셋째 | "]);
    for request in ["문서 전체를 더 공손하게 고쳐 줘", "전체 글을 다듬어 줘", "모든 문단을 존댓말로", "문서전체 맞춤법을 고쳐 줘", "글 전체를 줄여 줘"] {
        let r = doc.pick(request).unwrap();
        assert_eq!((r.kind, r.target), (Kind::Whole, vec![0, 3, 4]), "{request}");
    }
    assert_eq!(doc.pick("문서 전체에서 날짜를 하루 미뤄 줘").unwrap().target, [3]);
    assert_eq!(doc.pick("문서 전체에서 '셋째'를 '넷째'로").unwrap().target, [4]);
}

/// 대상이 없는 요청은 커서가 있는 문단. 커서가 없거나 빈 문단이면 어디인지 모른다.
#[test]
fn no_target_means_the_caret_paragraph() {
    let doc = Doc::body(&["첫 문단입니다. 날짜 2026. 5. 1.", "", "셋째 문단입니다."]);
    let asks = [
        "더 공손하게 고쳐 줘",
        "더 공손하게",
        "두 줄로 줄여 줘",
        "영어로 번역해 줘",
        "이 문단을 존댓말로 바꿔 줘",
        "이 문단의 날짜를 바꿔 줘",
        "여기 날짜를 하루 미뤄 줘",
        "오타를 고쳐 줘",
        "맞춤법을 고쳐 줘",
        "문장을 다듬어 줘",
        "어색한 부분을 고쳐 줘",
        "초등학생이 이해하기 쉽게 고쳐 줘",
        "요약해 줘",
        "표현을 부드럽게 바꿔 줘",
    ];
    for request in asks {
        let r = doc.pick_at(request, Some(2), &[]).unwrap_or_else(|m| panic!("{request}: {m:?}"));
        assert_eq!((r.kind, r.target), (Kind::Caret, vec![2]), "{request}");
        assert_eq!(doc.pick_at(request, None, &[]), Err(Miss::NoTarget), "{request}");
        assert_eq!(doc.pick_at(request, Some(1), &[]), Err(Miss::NoTarget), "{request}");
        assert_eq!(doc.pick_at(request, Some(2), &[2]), Err(Miss::Locked { word: None }), "{request}");
    }
    // 커서 자리가 아닌 곳을 말했다.
    for request in ["위 문단을 고쳐 줘", "다음 줄을 지워 줘", "마지막 문장을 줄여 줘"] {
        assert_eq!(doc.pick_at(request, Some(2), &[]), Err(Miss::NoTarget), "{request}");
    }
    // 아직 다 적지 않았다: 커서 문단으로 넘겨짚지 않는다.
    for request in ["", " ", "제", "제출", "제출 기", "안녕"] {
        assert_eq!(doc.pick_at(request, Some(2), &[]), Err(Miss::NoTarget), "{request:?}");
    }
}

/// 없는 말은 없다고 한다. 커서 문단을 대신 보내지 않는다.
#[test]
fn missing_words_are_told() {
    let doc = Doc::body(&["안녕하세요", "감사합니다"]);
    let table = [
        ("제출 기한을 12월 23일로 바꿔 줘", "제출 기한"),
        ("이 문서의 제출 기한을 12월 23일로 바꿔 줘", "제출 기한"),
        ("기한은 12월 23일로 해 줘", "기한"),
        ("인사말을 더 공손하게 고쳐 줘", "인사말"),
        ("결론 부분을 줄여 줘", "결론"),
    ];
    for (request, word) in table {
        let r = doc.pick_at(request, Some(0), &[]);
        assert!(none(word)(&r), "{request}: {r:?}");
    }
}

/// 여러 곳이면 묻고, 모두라고 하면 보낸다. 한도를 넘으면 자르지 않고 보내지 않는다.
#[test]
fn limits_ask_instead_of_cutting() {
    let many = |n: usize| Doc { paras: (0..n).map(|i| (format!("{i} 기한 안내"), 0, None)).collect(), lists: 1, tables: 0 };
    let ask = "기한을 마감으로 바꿔 줘";
    let all = "기한을 모두 마감으로 바꿔 줘";
    assert_eq!(many(12).pick(ask).map(|r| (r.target.len(), r.confirm)), Ok((12, false)));
    assert_eq!(many(13).pick(ask), Err(Miss::Many { word: "기한".into(), count: 13 }));
    assert_eq!(many(12).pick(all).map(|r| r.confirm), Ok(false));
    assert_eq!(many(13).pick(all).map(|r| (r.target.len(), r.confirm)), Ok((13, true)));
    assert_eq!(many(60).pick(all).map(|r| (r.target.len(), r.confirm)), Ok((60, true)));
    assert_eq!(many(61).pick(all), Err(Miss::TooMany { count: 61 }));
    assert_eq!(many(61).pick("문서 전체를 공손하게"), Err(Miss::TooMany { count: 61 }));
    // 글자 수.
    let long = |chars: usize| Doc::body(&[&format!("기한{}", "가".repeat(chars - 2))]);
    assert_eq!(long(4000).pick(ask).map(|r| r.confirm), Ok(false));
    assert_eq!(long(4001).pick(ask).map(|r| r.confirm), Ok(true));
    assert_eq!(long(20_000).pick(ask).map(|r| r.confirm), Ok(true));
    assert_eq!(long(20_001).pick(ask), Err(Miss::TooMany { count: 1 }));
    // 여러 곳이라도 날짜가 곁에 있는 곳이 적으면 그곳만.
    let mut mixed = many(40);
    mixed.paras.push(("기한: 2026. 12. 20.".into(), 0, None));
    assert_eq!(mixed.sent("기한을 12월 23일로 바꿔 줘"), ["기한: 2026. 12. 20."]);
}

/// 잠긴 문단은 고칠 곳이 아니다. 이름표 칸은 잠겨 있어도 함께 보인다.
#[test]
fn locked_places_are_never_targets() {
    let doc = Doc::body(&["기한: 5월 1일", "기한: 5월 2일"]);
    let r = doc.pick_at("기한을 5월 3일로", None, &[0]).unwrap();
    assert_eq!((r.target, r.locked), (vec![1], 1));
    assert_eq!(doc.pick_at("기한을 5월 3일로", None, &[0, 1]), Err(Miss::Locked { word: Some("기한".into()) }));
    let cells = Doc::body(&[]).grid(&["기한 | 5월 1일"]);
    let r = cells.pick_at("기한을 5월 3일로", None, &[0]).unwrap();
    assert_eq!((r.target, r.label, r.locked), (vec![1], vec![0], 0));
    assert_eq!(cells.pick_at("기한을 5월 3일로", None, &[1]), Err(Miss::Locked { word: Some("기한".into()) }));
}

/// 넣어 달라는 말은 넣을 곳을 본다.
#[test]
fn adding_looks_at_where_to_add() {
    let doc = Doc::body(&["붙임 1. 신청서", "계획서는 따로 보냅니다"]);
    assert_eq!(doc.sent("붙임에 계획서를 추가해 줘"), ["붙임 1. 신청서"]);
}

/// 실제로 적을 법한 요청들.
#[test]
fn everyday_requests() {
    let doc = Doc::body(&[
        "2026년 가을 체험 학습 안내",
        "1. 관련: 총무과-123(2026. 9. 1.)",
        "2. 홍길동 과장이 인솔합니다.",
        "3. 학부모님께서는 아래 날짜를 확인해 주시기 바람",
        "붙임 1. 신청서 1부. 끝.",
    ])
    .grid(&["일시 | 2026. 10. 2.(금) 09:00", "장소 | 시민 공원", "준비물 | 도시락, 물"]);
    let table: &[(&str, &[&str])] = &[
        ("홍길동을 김철수로 바꿔 줘", &["2. 홍길동 과장이 인솔합니다."]),
        ("홍길동 과장을 김철수 부장으로 바꿔 줘", &["2. 홍길동 과장이 인솔합니다."]),
        ("2026년을 2027년으로 모두 바꿔 줘", &["2026년 가을 체험 학습 안내"]),
        ("표에서 장소를 도립 공원으로 바꿔 줘", &["^장소", "시민 공원"]),
        ("준비물에 돗자리를 추가해 줘", &["^준비물", "도시락, 물"]),
        ("일시를 10월 9일 오전 10시로 바꿔 줘", &["^일시", "2026. 10. 2.(금) 09:00"]),
        ("'바람'을 '바랍니다'로 고쳐 줘", &["3. 학부모님께서는 아래 날짜를 확인해 주시기 바람"]),
        ("체험 학습을 현장 학습으로 모두 바꿔줘", &["2026년 가을 체험 학습 안내"]),
        ("날짜를 전부 일주일 미뤄 줘", &["1. 관련: 총무과-123(2026. 9. 1.)", "2026. 10. 2.(금) 09:00"]),
        ("장소랑 준비물을 지워 줘", &["^장소", "시민 공원", "^준비물", "도시락, 물"]),
        ("신청서 1부를 2부로 고쳐줘", &["붙임 1. 신청서 1부. 끝."]),
        ("총무과를 교무부로 바꿔 줘", &["1. 관련: 총무과-123(2026. 9. 1.)"]),
    ];
    for (request, want) in table {
        assert_eq!(doc.sent(request), *want, "{request}");
    }
    // 문서에 적힌 꼴과 다른 날짜는 뒤만 떼어 다른 날짜를 찾지 않는다.
    assert!(none("9월 2일")(&doc.pick("9월 2일을 9월 9일로 바꿔 줘")));
}

/// 갈래의 꼴.
#[test]
fn shapes() {
    use Sort::*;
    let yes = [
        (Date, "2026. 12. 1."), (Date, "2026.12.1"), (Date, "2026-12-01"), (Date, "2026/12/01"), (Date, "2026년 12월 1일"),
        (Date, "12월 1일(화)"), (Date, "’26. 12. 1.까지"), (Date, "26.12.1."), (Date, "2026년 12월까지"), (Date, "~ 12. 5.(토)"),
        (Phone, "문의 010-1234-5678"), (Phone, "☎ 031-123-4567"), (Money, "12,000원"), (Money, "3만 원"), (Money, "1,200,000"),
        (Money, "일금 삼백만원정"), (Money, "₩5000"), (Time, "14:00"), (Time, "오후 3시"), (Time, "9시 30분까지"), (Time, "3시부터"),
    ];
    let no = [
        (Date, "버전 1.2.3"), (Date, "제12조 3항"), (Date, "02-12-3456"), (Date, "2026학년도"), (Date, "13월 1일"), (Date, "1. 2. 항목"),
        (Phone, "2026-12-01"), (Money, "3원칙"), (Money, "12명"), (Money, "2026"), (Time, "3시간"), (Time, "비율 3:4"), (Time, "12시도"),
    ];
    for (sort, text) in yes {
        assert!(sort.has(text), "{sort:?} {text}");
    }
    for (sort, text) in no {
        assert!(!sort.has(text), "{sort:?} {text}");
    }
}
