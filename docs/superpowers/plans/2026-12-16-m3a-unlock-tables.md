# 빛글 M3a "잠긴 표·개체 풀기(단위 안 세 갈래 병합)" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** rhwp가 표·개체의 머리만 원본과 다르게 다시 쓰는 문단 단위에서도 표 칸 글(과 개체를 품은 문단의 글)을 고칠 수 있게 한다. 머리는 원본 바이트 그대로 두고 고친 칸 문단만 바꿔 저장한다(고칠 수 없는 칸 글자: hwp 15.4%→약 1.0%, hwpx 36.6%→약 1.5%, 조사 A).

**Architecture:** 첫 고침 때 만드는 병합 기준(`PreserveBase`)이 단위마다 `UnitLock { Open, Locked, Inner }`을 갖는다. `Inner` 단위는 R0' 바이트와, rhwp 모형 순번(`TextPos.cell`)으로 찾는 칸 문단 지도(`ParaLock`)를 든다. 잠금 검사(`check_locks`)는 칸 경로까지 내려가 묻고, 편집 지도는 칸 목록마다 "지금 번호 → 원본 번호"를 적는다. 저장은 `Inner` 단위에서 O·R0'·R1 세 나무를 마디마다 맞대어(조사의 `필드` 정책) 고친 칸 문단만 R1 것을 쓰고, 새 `verify_units`가 구조와 "고친 곳 밖 바이트"를 한 번 더 본다.

**Tech Stack:** M2·M3b와 같다. Rust 2021, rhwp `=0.9.2`, `cfb`·`flate2`·`zip`(이미 있음), Playwright. 새 의존 없음.

**Spec:** `docs/PRD.md` 190행("표 고치기": 고치지 않은 칸의 크기와 테두리가 그대로다), `docs/기술문서.md` 156행("문단 단위 원본 보존 저장"), 조사 보고 `docs/dev/M3-조사-A-잠금-풀기.md`(사실로 쓴다. "짐작"·"시도하지 않았다"는 이 계획의 시험으로 확인한다), 조사 코드 `docs/dev/probes/unlock_spike.rs`(빌드에 넣지 않는 참고 코드, 아래 `spike:줄`), M2 잠금 기록 `docs/dev/M2-측정.md` 267~346행.

## 계획을 쓰며 확인한 사실 (2026-12-16, main `0914f70` 소스 읽기)

| 확인한 것 | 결과 |
|---|---|
| 잠김을 담는 곳 | `PreserveBase.locked: Vec<Vec<bool>>`(preserve/mod.rs:53), `is_locked`(:86), `all_locked`(:95). R0' 바이트는 버리고 해시만 둔다(:47). `capture(format, orig, r0)`는 모형을 받지 않는다(:73) |
| 잠김 판정 | hwp: 단위 전체 해시도 줄 배치 가린 해시도 다르면 잠김(hwp.rs:81). hwpx: 변경 추적 표지, `Fixer::fix` 실패, 정규화 토큰열 다름, 머리 참조·교차 참조 거절이면 잠김(hwpx.rs:803-818) |
| 병합의 거절 자리 | hwp.rs:270(`base.locked[oi]` → `Locked`), :285(쓰이지 않은 잠긴 단위). hwpx.rs:1189, :1219. 여기에 `Inner` 갈래를 낀다 |
| hwpx 접두어 맞추기 | 제품에 이미 있다: `Fixer::set_prefixes`·`fix`(hwpx.rs:849, :924), 뿌리 시작 태그를 끝까지 읽는 `root_namespaces`·`root_tag_end`(:217, :241). 조사가 고친 "2^18바이트 자르기" 문제(조사 6-3의 5)는 제품에 없다. 단위 안 병합도 R1 조각을 이 `Fixer`로 고친다 |
| hwpx 비교 | `norm_tokens`(hwpx.rs:496)는 지역 이름으로 견주고 문단 `id`와 `linesegarray`를 뺀다. 스파이크도 이것을 썼다(spike:1763) |
| 잠금 검사 | `check_locks`(engine/mod.rs:479) → `touched_paras`(:633, 칸 명령도 최상위 `para`만) → `pos_locked`(:502) → `is_locked`. `find`(engine/find.rs:187)와 조합(engine/compose.rs:78)이 같은 함수를 쓴다 |
| 편집 지도 | 구역마다 최상위 문단 지도뿐(engine/journal.rs:9). 칸 편집은 `touch`만 한다(cell.rs:81, journal.rs:4). 되돌리기는 `JournalSnapshot`(journal.rs:79)을 묶음 앞뒤로 되살린다(history.rs:197, :204, mod.rs:294·326) |
| 칸 지우기가 개체를 지움 | 칸 안 범위 지우기는 안쪽 표·그림을 지울 수 있다(`plan_protected_delete` edit.rs:407, cell.rs:321 `delete_protected`). 칸 합치기는 앞 문단 끝 개체를 옮긴다(cell.rs:200-212) |
| 저장 길 | `save_one`: `merge` → 임시 파일 → 다시 읽기 → `verify`(session/save.rs:714-741). `verify(preserved, r1, expected)`는 기준·지도를 받지 않는다(verify.rs:65). 새 검사는 `merge` 바로 뒤 `verify_units`로 넣는다(파일을 쓰기 전, 실패는 `SaveReason::VerifyFailed`) |
| hwp 캡션 | rhwp는 표 CTRL_HEADER의 직계 자식 가운데 직계 HWPTAG_TABLE(77) **앞**의 LIST_HEADER를 캡션, 뒤의 것을 칸으로 읽는다(rhwp parser/control.rs:189-262). 이 규칙을 그대로 쓴다 |
| hwpx 캡션 | `tbl > caption > subList`는 캡션, `tbl > tr > tc > subList`가 칸(rhwp parser/hwpx/section.rs:2509-2517, :2887-2933). 부모가 `tc`인 `subList`만 칸으로 짝짓는다 |
| LIST_HEADER 필드 | rhwp 읽기 기준 몸 0..2 문단 수(u16), 2..6 속성, 16..20 칸 너비, 20..24 칸 높이(rhwp parser/control.rs:351-389). 표 CTRL_HEADER 몸 20..24 = 높이(조사 `PATCH`, spike:945). PARA_HEADER 몸 16..18 = 줄 수(records.rs:18) |
| rhwp가 버리는 칸 속성 | 칸 LIST_HEADER 속성은 글 방향·줄바꿈·세로 정렬만으로 다시 짠다(rhwp serializer/control.rs:1067-1076). 다른 비트는 R0'에서 0이 된다 → 시험 문서를 "머리만 다른 표"로 만드는 손잡이 |
| 확장 컨트롤 덧붙은 값 | rhwp는 8단위 컨트롤 글자의 예약 4단위를 0으로 쓴다(rhwp serializer/body_text.rs:821-833) |
| 기존 잠긴 시험 문서 | `locked_hwp_fixture`(testkit.rs:308, 문단 PARA_HEADER 22바이트), `locked_hwpx_fixture`·`all_locked_hwpx_fixture`(:337, :343, 최상위 문단 `<hp:t charStyleIDRef>`)는 **최상위 문단 자기 부분**이 다르고 표가 없다 → 새 규칙에서도 `Locked`(열 칸 문단이 없음). `hwpx_missing_namespace_in_original_is_refused`(tests/hwpx_save.rs:442)의 그림 단위는 `Fixer` 실패 → 계속 `Locked`. 그래서 기존 "잠긴 곳" 시험·e2e(ui/e2e/edit.spec.ts:287-322, find.spec.ts)는 그대로 둔다 |
| 화면 코드 | 화면부는 잠김 단위를 가정하지 않는다(알림은 `PART_LOCKED` 코드, 찾기는 `FindMatch.locked`만 본다). 문단 단위 잠김은 가짜 백엔드(`backend.fake.ts:220-226, 457-460, 770`)의 흉내뿐이다 → 화면 Task 없음 |
| 한컴 꾸러미 | M2 것은 `examples/m2_hancom.rs`(받은 hwp 하나를 입력으로 받음). M3a 것은 testkit 문서만 쓰는 새 예제로 만든다 |

## Global Constraints

- M1·M2·M3b 것 그대로: rhwp `=0.9.2`, 화면 글·오류 문구 한국어와 코드 이름 영어, 네트워크 없음, 새 런타임 의존 없음, 남의 표본을 저장소·꾸러미에 넣지 않음(시험 문서는 `testkit`, 표본은 번호로만 적는다). 빌드 폴더·`cargo fmt`·`cargo clean`은 작업자 지침을 따른다.
- 작업 폴더와 커밋은 조율자가 주는 작업자 규칙이 정한다. 작업자는 자기 Files 밖 파일을 고치지 않는다. 표본 관문(`#[ignore]`)은 조율자가 돌린다.
- 받은 파일 보호는 M2 그대로다. 새 실패 경로를 만들지 않는다: 저장 때 거절은 모두 지금 있는 `SaveReason::MergeFailed`(병합)·`VerifyFailed`(검증)로 가고 받은 파일은 그대로다. 오류 코드·알림 글은 새로 만들지 않는다(`PART_LOCKED` 그대로).
- **고칠 때 미리 막는다.** `check_locks`는 보수적이다(모르면 잠김). 병합의 마디 규칙과 `verify_units`는 잠금 지도를 믿지 않고 나무만 보고 판단한다(지도가 틀려도 두 겹이 막는다).
- **원본에 더 가깝게.** 단위 안에서는 허용 필드 표("규약")의 필드만 R1 변화량을 O에 더하고, 그 밖의 머리 필드는 O 것을 둔다.
- **끌 수 있게.** `engine::INNER_UNITS`(단위 안 병합), `INNER_TOP_TEXT`(②), `INNER_EXT_PAYLOAD`(③) 상수 한 줄씩. 끄면 M2와 똑같이 동작한다. 개발 중에는 셋 다 `false`로 두고(main에서 저장이 깨진 채 놓이지 않게), ②는 T9, ③은 T10 자기 관문, 전체는 T11 관문을 통과한 뒤 조율자가 켠다. 시험은 `set_capture_options_for_test`로 켠다.
- 범위: 표 칸 문단 글(넣기·지우기·바꾸기·칸 안 나누기·합치기, `TextPos.cell`이 가리키는 모든 깊이), ② 개체를 품은 최상위 문단 자기 글, ③ hwp 확장 컨트롤 덧붙은 값만 다른 문단. 계속 잠기는 것: 개체 자체, 글상자·머리말·각주 안 글, 모양(자식 수)이 다른 단위, 순번 짝이 안 맞는 표, 그림 넣기·옮기기(M3c).
- 성능은 재서 `docs/dev/M3-측정.md`에 적고 막지 않는다.

## Review Focus

1. **칸 번호 지도가 어긋남** — 칸 안 나누기·합치기 뒤 되돌리기·다시 하기, 같은 글(빈 문단 여럿)이 이어진 칸, 이웃 최상위 문단을 나눠 표 문단 번호가 밀린 뒤. 지도는 원본 최상위 번호로 열쇠를 잡아야 하고, 병합은 글이 같은 문단끼리 맞추기(`align`)가 아니라 지도로 짝짓는다. → T4 `cell_split_undo_redo_restores_cell_map`, `cell_map_keyed_by_original_top_paragraph`; T5 `locks_follow_cell_map_after_split`; T6·T7 `split_undo_redo_then_save`, `empty_cell_paragraphs_split_and_save`.
2. **한 요청에 한 표의 여러 칸**(모두 바꾸기) — 잠긴 칸이 하나 섞이면 통째로 거절, 아니면 저장에서 한 단위 안 여러 칸이 함께 R1 것이 된다. → T5 `replace_all_with_one_locked_cell_refuses_batch`; T6·T7 `replace_all_across_cells_saves`.
3. **잠금 지도가 틀림** — 지도가 열었지만 O ≠ R0'인 칸을 고치면 병합이 거절하고, 병합을 지나 엉뚱한 바이트가 나와도 `verify_units`가 막는다. → T8 `wrong_map_is_refused_by_merge`, `corrupted_merge_is_caught_outside`, `wrong_map_save_is_merge_failed_and_file_kept`.
4. **표 안의 표** — 안쪽 칸 글은 열리고, 안쪽 표를 품은 칸 문단은 `whole`이 아니면 나누기·합치기가 막히며, 높이 변화량은 바깥 표까지 따진다. → T3 `nested_cell_is_open`; T5 `nested_holder_split_needs_whole`; T6·T7 `nested_cell_edit_saves`; T11 관문이 겹친 깊이를 반드시 시도.
5. **쪽을 넘는 표에서 줄이 늘어남** — 표 높이 변화량, 쪽 수 검사(`PageCount`)가 안전하게 막는지. → T6·T7 `page_spanning_table_long_insert`(통과거나 `PageCount`, `Structure`·`Outside`는 없음); T12 꾸러미 E·F.

---

## 잠금 지도와 병합 모형 (핵심부)

- **나무**(T2, 조사 "스파이크가 쓴 모형"): 단위 하나 = 문단 마디(자기 조각 + 자식 컨트롤), 컨트롤 마디(자기 조각 + 목록들), 목록 마디(머리 + 문단들). hwp는 레코드 level로(spike:150-228), hwpx는 요소로(`HOLES` spike:1637, spike:1642-1749) 가른다. 목록 마디에는 `caption: bool`을 둔다(위 "확인한 사실"의 캡션 규칙).
- **순번 짝**(T2): 한 문단 마디와 모형 문단(`ParaShape`)에서 ① 나무 컨트롤 가운데 표(hwp 라벨 `"tbl "`, hwpx `tbl`)와 모형 `Control::Table`을 나온 차례대로 짝짓는다(표 수가 다르면 그 문단의 모든 컨트롤이 짝 없음). ② 짝지은 표의 캡션 아닌 목록을 칸 차례대로 모형 `Table::cells`와 짝짓는다(수가 다르면 그 표 짝 없음). ③ 칸 목록의 문단 수 = 모형 칸 문단 수여야 한다(다르면 그 표 짝 없음). ④ 칸 문단마다 재귀. 짝 없는 컨트롤 안은 잠김. R0' 나무와 모형(= R0'를 만든 모형)으로 짝짓고, O 나무는 R0' 나무와 모양이 같아야 쓴다.
- **분류**(T3): 단위가 Open(M2 규칙)이 아니면 — `inner`가 꺼졌으면 Locked. hwpx는 M2의 잠김 까닭 가운데 "정규화 토큰열 다름" 말고 하나라도(변경 추적, `Fixer` 실패, 머리·교차 참조 거절) 있으면 Locked. 두 나무를 못 세우거나 모양(마디 종류·라벨·자식 수, 재귀)이 다르면 Locked. 아니면 `ParaLock`을 만들고, 열린 글(`text == true`)이 하나도 없으면 Locked, 있으면 `Inner`.
  - `text`: 자기 부분(자식 자리 빼고)이 줄 배치를 가리고 O = R0'. hwp는 PARA_LINE_SEG를 빼고 PARA_HEADER 16..18을 0으로 본다(spike:304-321 `masked_rec`). hwpx는 `norm_tokens`/`tok_eq`(spike:1763). 뿌리 문단은 `top_text`가 켜졌을 때만 참이 될 수 있다. ③이 켜지면 hwp `text`만 덧붙은 값을 가린다(spike:323).
  - `whole`: 하위 나무 전체가 위처럼 같다(덧붙은 값은 가리지 않는다). 뿌리는 늘 거짓(뿌리가 통째로 같으면 단위가 Open이다).
- **잠금 검사**(T5): 명령 → (자리, 필요한 열림) 목록. 글만 바꾸는 명령(넣기, 바꾸기, 컨트롤이 `[a, b)`에 없는 한 문단 지우기, 조합)은 그 문단의 `text`, 그 밖(나누기, 합치기, 여러 문단 지우기, 컨트롤을 품은 지우기)은 걸린 문단 모두의 `whole`. Open 단위는 늘 열림, Locked·모르는 번호는 늘 잠김, 이번에 생긴 문단(지도 None)은 열림.
- **병합 마디 규칙**(T6·T7, spike:983-1148 `merge_node`·spike:2379-2570 `xm`을 따르되 아래가 다르다). 세 마디 O·B(R0')·R(R1)에 대해 차례로:
  1. R 하위 나무 = B 하위 나무 → O 그대로.
  2. 문단 마디이고, O와 B가 하위 나무째 같고(줄 배치 가림), R의 자식 모양이 B와 다르면(나눈·합친 문단) → R 통째.
  3. 자기 부분: (가) R = B(줄 배치 가림)면 O 자기 부분, 줄 배치만 다르면 O = B(가림)이고 레코드·요소 수가 같을 때 R 줄 배치 이식(`LayoutPolicy::Graft`일 때, 아니면 O). (나) O = B(가림)면 R 자기 부분. (다) 문단 아닌 마디에서 다른 것이 모두 허용 필드면 O + (R − B) 변화량(높이 규칙). (라) 그 밖은 거절(`InnerConflict`).
  4. 목록 마디: 편집 지도의 칸 목록 지도(없으면 항등, 이때 R과 B 문단 수가 같아야 함)로 R 문단 i ↔ 원본 o를 짓는다. `Some(o)` → 재귀, `None` → R 문단 통째. 지도에 없는 원본 문단(합치기·지우기로 사라짐)은 O = B 하위 나무째 같아야 한다(아니면 거절 "나눔·합침 자리"). 캡션 목록은 1을 따라야 한다(아니면 거절).
  5. 그 밖 마디: O·B·R 자식 수·종류·라벨이 같아야 하고(아니면 거절 "자식 모양") 차례로 재귀.
  6. 짜 맞추기: 자기 부분을 R에서 가져오면 R 틀, 아니면 O 틀에 자식 결과를 끼운다(spike:1124-1148).
  - 조사와 다른 점: 목록 맞추기를 `records::align`(spike:1066) 대신 편집 지도로 한다(같은 글 문단이 여럿이어도 짝이 정확하다). 2번은 조사의 "나눔 구간은 O = R0'일 때만 R1"(spike:1069-1080)을 지도 짝 위에서 다시 쓴 것이다.
- **높이 규칙**: 표 높이(hwp 표 CTRL_HEADER 몸 20..24, hwpx `tbl/sz@height`)는 그 표 안(모든 깊이)의 칸 목록 가운데 하나라도 R0'→R1에서 문단 수가 바뀌었거나 짝지은 문단의 줄 수(hwp PARA_HEADER 16..18, hwpx `lineseg` 요소 수)가 바뀌었을 때만 O + (R1 − R0'). 아니면 O 값. LIST_HEADER 문단 수(hwp)는 늘 O + (R1 − R0')(구조 필드).
- **hwpx 조각**: R1 단위는 먼저 `Fixer::fix`로 O 꼴로 고친 뒤 나무를 세운다(실패하면 거절). 기준의 R0' 단위도 capture 때 같은 `Fixer`로 O 꼴로 고쳐 둔다. 그래서 O·R0'·R1 세 나무가 같은 접두어·같은 항목 id를 쓴다. 병합한 단위는 M2처럼 `taken.rewritten`(병합본)·`taken.replaced`(O 단위)에 넣어 머리 참조·교차 참조 검사(hwpx.rs:1086-1097)를 받는다.

## 규약 (같이 일하는 작업자는 이 절만 보고 맞춘다)

### 새 타입 (`crates/bitgeul-core/src/preserve/locks.rs`, `preserve/mod.rs`에서 `pub use`)

```rust
/// 기준 만들기 선택지. `OFF`면 M2와 같다(rhwp가 다르게 쓰는 단위는 통째로 잠김).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureOptions {
    /// 단위 안 병합(M3a ①). 끄면 `Inner`를 만들지 않는다.
    pub inner: bool,
    /// ② 개체를 품은 최상위 문단 자기 글을 연다(`inner`일 때만).
    pub top_text: bool,
    /// ③ hwp 확장 컨트롤 글자의 덧붙은 값만 다른 문단 글을 연다(`inner`일 때만, hwpx는 무시).
    pub ext_payload: bool,
}
impl CaptureOptions { pub const OFF: CaptureOptions = CaptureOptions { inner: false, top_text: false, ext_payload: false }; }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitLock { Open, Locked, Inner(Box<InnerUnit>) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerUnit {
    /// R0' 단위. hwp: 풀린 구역 스트림의 그 단위 레코드 바이트. hwpx: 그 단위 XML을 `Fixer::fix`로 O 꼴로 고친 UTF-8.
    pub r0: Box<[u8]>,
    /// 최상위 문단(단위 뿌리)의 지도.
    pub root: ParaLock,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaLock {
    /// 자기 글을 고칠 수 있다(자기 부분 O = R0', 줄 배치 가림. ③이면 덧붙은 값도 가림). 뿌리는 `top_text`일 때만.
    pub text: bool,
    /// 통째로 바꿀 수 있다(하위 나무 전체 O = R0', 줄 배치 가림). 뿌리는 늘 false.
    pub whole: bool,
    /// 모형 `Paragraph::controls` 순번마다: 짝지은 표면 `Some`, 아니면 `None`(그 안은 잠김).
    pub controls: Vec<Option<TableLock>>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableLock {
    /// 나무에서 이 문단 마디의 몇째 컨트롤 마디인가.
    pub tree: u32,
    /// 모형 `Table::cells` 순번마다.
    pub cells: Vec<CellLock>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellLock {
    /// 그 컨트롤 마디의 몇째 목록 마디인가(캡션 목록도 센 순번).
    pub tree: u32,
    /// 원본 칸 문단 순번마다.
    pub paras: Vec<ParaLock>,
}

/// 잠금 검사가 묻는 열림.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need { Text, Whole }

/// R0'를 만든 rhwp 모형의 모양(순번 짝에 쓴다).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelShape { pub sections: Vec<Vec<ParaShape>> }
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaShape { pub controls: Vec<CtrlShape> }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CtrlShape { Table { cells: Vec<Vec<ParaShape>> }, Other }
impl ModelShape { pub fn of(core: &rhwp::DocumentCore) -> ModelShape; }

/// 병합·검사가 단위 하나를 다룰 때의 자리.
#[derive(Clone, Copy)]
pub(crate) struct UnitAt<'a> { pub section: u32, /** 원본 최상위 문단 */ pub para: u32, pub journal: &'a EditJournal }
```

### `PreserveBase` (`preserve/mod.rs`)

```rust
pub struct PreserveBase {
    // format, orig, orig_sha256, sections, docinfo_r0, paras: 그대로
    /// 구역마다 O 단위마다 잠금(`locked: Vec<Vec<bool>>`을 바꾼다).
    pub locks: Vec<Vec<UnitLock>>,
    /// 이 기준을 만든 선택지.
    pub options: CaptureOptions,
}
impl PreserveBase {
    /// M2와 같다: `capture_with(format, orig, r0, None, CaptureOptions::OFF)`.
    pub fn capture(format: BaseFormat, orig: Arc<[u8]>, r0: &[u8]) -> Result<PreserveBase, PreserveError>;
    /// `model`이 None이면 순번 짝을 못 지으므로 `Inner`가 생기지 않는다.
    pub fn capture_with(format: BaseFormat, orig: Arc<[u8]>, r0: &[u8], model: Option<&ModelShape>, opt: CaptureOptions)
        -> Result<PreserveBase, PreserveError>;
    /// 모르는 번호는 `&UnitLock::Locked`.
    pub fn unit_lock(&self, section: u32, para: u32) -> &UnitLock;
    /// 단위가 통째로 열려 있는가(M3c: 이 문단에 새 컨트롤을 넣어도 되는가).
    pub fn unit_open(&self, section: u32, para: u32) -> bool;
    /// 원본 자리 하나가 잠겼는가. `para`·`cell`은 원본 번호. Open → false, Locked·모르는 번호 → true,
    /// Inner → 지도를 따라 내려가 `text`/`whole`의 반대(길 중간 `None`이나 범위 밖은 true).
    pub fn lock_at(&self, section: u32, para: u32, cell: &[CellStep], need: Need) -> bool;
    /// 고칠 수 있는 곳이 하나도 없다(Open 단위 없음, Inner의 `text`도 모두 거짓).
    pub fn all_locked(&self) -> bool;
    /// `Inner` 단위가 들고 있는 R0' 바이트 합(측정).
    pub fn inner_r0_bytes(&self) -> usize;
}
// `is_locked`는 없앤다. 부르던 곳은 `!unit_open`(단위 통째) 또는 `lock_at`으로 바꾼다.
```

### 오류·결과 (`preserve/mod.rs`, `preserve/verify.rs`)

```rust
pub enum PreserveError { /* M2 것 + */
    /// 단위 안 병합의 마디 규칙이 받지 않음(저장은 MergeFailed). `why`는 고정 글: "자기 부분", "자식 모양",
    /// "나눔·합침 자리", "목록 지도", "캡션", "덧붙은 값", "조각 고치기", "나무".
    InnerConflict { section: u32, why: &'static str },
}
pub struct MergeReport { /* M2 것 + */ pub inner: u32 /* 단위 안 병합한 단위 수 */ }
pub enum VerifyFailure { /* M2 것 + */
    /// 병합한 단위의 나무 모양이 R1과 다름, hwp LIST_HEADER 문단 수 ≠ 실제 수, 레코드 level 열이 틀림.
    Structure { section: u32, unit: u32 },
    /// 고친 곳 밖의 바이트가 O와 다름(허용 필드·줄 배치 말고), 또는 잠긴 단위가 O가 아님.
    Outside { section: u32, unit: u32 },
}
/// 병합본의 단위 검사(파일을 쓰기 전에 부른다). `unit`은 R1(=병합본) 단위 순번.
pub fn verify_units(base: &PreserveBase, merged: &[u8], r1: &[u8], journal: &EditJournal) -> Result<(), VerifyFailure>;
```

### 편집 지도 (`engine/journal.rs`)

```rust
/// 칸 목록 하나(모두 원본 번호).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ListKey { pub section: u32, pub para: u32, pub outer: Vec<CellStep>, pub control: u32, pub cell: u32 }
/// 지금 자리의 원본.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin { Orig { para: u32, cell: Vec<CellStep> }, New, Unknown }
impl EditJournal {
    /// 지금 (최상위 문단, 칸 길) → 원본. 길 어디서든 새 문단이면 New, 지도 밖이면 Unknown.
    pub fn origin(&self, section: u32, para: u32, cell: &[CellStep]) -> Origin;
    /// 칸 목록 지도(지금 칸 문단 → 원본 칸 문단). 손대지 않은 목록은 None.
    pub fn cell_list(&self, key: &ListKey) -> Option<&[Option<u32>]>;
    /// 병합용: 지도가 있으면 그것, 없으면 `r0_len == r1_len`일 때 항등. 길이·순서가 맞지 않으면 None.
    pub fn list_map(&self, key: &ListKey, r0_len: u32, r1_len: u32) -> Option<Vec<Option<u32>>>;
    // 칸 명령만 부른다. `at`은 지금 자리(칸 길 마지막 단계가 그 목록). 품은 문단이 새 문단이면 아무것도 안 한다.
    pub(crate) fn cell_touch(&mut self, at: &TextPos, list_len: u32);
    pub(crate) fn cell_split(&mut self, at: &TextPos);               // at 다음 자리에 None
    pub(crate) fn cell_join(&mut self, at: &TextPos);                // at 자리를 지움
    pub(crate) fn cell_remove(&mut self, from: &TextPos, to_para: u32); // from+1 ..= to_para 자리를 지움
}
// JournalSnapshot은 그 구역의 칸 목록 지도까지 담는다(되돌리기·실패 되돌리기가 함께 되살린다).
```

### 엔진 (`engine/mod.rs`)

```rust
/// 단위 안 병합(M3a). 끄면 M2와 같다. T11 관문을 통과하면 true.
pub const INNER_UNITS: bool = false;
/// ② 개체를 품은 최상위 문단 글. T9에서 true(INNER_UNITS가 켜졌을 때만 뜻이 있다).
pub const INNER_TOP_TEXT: bool = false;
/// ③ hwp 확장 컨트롤 덧붙은 값. T10 자기 관문을 통과하면 true.
pub const INNER_EXT_PAYLOAD: bool = false;
pub fn capture_options() -> CaptureOptions; // 세 상수로
impl DocEngine {
    pub(crate) fn pos_locked(&self, base: &PreserveBase, pos: &TextPos, need: Need) -> bool; // journal.origin → base.lock_at
    #[cfg(feature = "testkit")] pub fn set_capture_options_for_test(&mut self, opt: CaptureOptions); // 기준을 만들기 전에만
    #[cfg(feature = "testkit")] pub fn pos_locked_for_test(&mut self, pos: &TextPos) -> Result<bool, EngineError>; // 그대로(Need::Text)
    #[cfg(feature = "testkit")] pub fn pos_need_locked_for_test(&mut self, pos: &TextPos, need: Need) -> Result<bool, EngineError>;
    #[cfg(feature = "testkit")] pub fn replace_base_for_test(&mut self, base: PreserveBase); // T8
}
/// 명령이 묻는 (지금 자리, 열림). check_locks가 하나씩 pos_locked로 묻는다. `touched_paras`를 바꾼다.
fn lock_queries(core: &DocumentCore, cmd: &EditCmd) -> Result<Vec<(TextPos, Need)>, EngineError>;
```

| 명령 | 묻는 자리 |
|---|---|
| `InsertText{at}`, 조합 | `(at, Text)` |
| `ReplaceRange{start, ..}` | `(start, Text)`(안쪽 컨트롤은 이미 `BAD_POSITION`) |
| `DeleteRange` 한 문단, `[a, b)`에 컨트롤 자리 없음 | `(from, Text)` |
| `DeleteRange` 한 문단, `[a, b)`에 컨트롤 자리 있음 | `(from, Whole)` |
| `DeleteRange` 여러 문단(본문이면 최상위 문단들, 칸이면 같은 목록의 칸 문단들) | 걸린 문단마다 `Whole` |
| `SplitParagraph{at}` | `(at, Whole)` |
| `JoinWithPrevious{at}` | 앞 문단 `Whole`, `(at, Whole)` |

오류는 지금처럼 `part_locked(section, 원본 최상위 번호)`.

### 허용 필드 표 (병합이 O에 변화량을 더하거나 R1 것을 이식하는 것. 그 밖의 O ≠ 병합본은 `Outside`)

| 형식 | 자리 | 레코드·요소 | 바이트·속성 | 규칙 |
|---|---|---|---|---|
| hwp | 모든 목록 머리 | LIST_HEADER(72) | 몸 0..2(u16 문단 수) | 늘 O + (R1 − R0'). 구조 필드 |
| hwp | 표 컨트롤 | CTRL_HEADER(71), 몸 0..4 = `"tbl "` 거꾸로 | 몸 20..24(u32 높이) | 높이 규칙 |
| hwp | 칸 목록 머리 | 칸 LIST_HEADER(72) | 몸 20..24(u32 칸 높이) | 높이 규칙. rhwp가 바꾸지 않아 지금은 쓰이지 않는다(조사 물음 4) |
| hwp | 문단 | PARA_LINE_SEG(69) 통째, PARA_HEADER(66) 몸 16..18 | 줄 배치 | 이식(병합 규칙 3가). `records::graft_layout`과 같은 바이트 |
| hwp ③ | 문단 | PARA_TEXT(67)의 8단위 컨트롤 글자(코드 1..=9, 11, 12, 14..=23) 둘째~일곱째 단위 | 덧붙은 값 | R1 자기 부분을 쓸 때 O 값을 같은 차례·같은 코드 자리에 되심는다. 코드 열이 O와 다르면 거절 |
| hwpx | 표 | `tbl` 자기 부분의 `sz@height` | 정수 | 높이 규칙 |
| hwpx | 칸 | `tc`의 `cellSz@height` | 정수 | 높이 규칙(지금 안 쓰임) |
| hwpx | 문단 | `linesegarray` 통째 | 줄 배치 | 이식(병합 규칙 3가) |

## 파일 구조

```
crates/bitgeul-core/
  src/preserve/locks.rs        타입·lock_at·ModelShape::of (T1), 지도 만들기 para_lock (T3)
  src/preserve/tree.rs         hwp·hwpx 나무, 캡션 표시, 모양 견주기, 순번 짝 pair (T2)
  src/preserve/inner_hwp.rs    hwp 단위 안 병합 merge_unit (T1 자리, T6), ③ 되심기 (T10)
  src/preserve/inner_hwpx.rs   hwpx 단위 안 병합 merge_unit (T1 자리, T7)
  src/preserve/unit_check.rs   verify_units 몸통 (T1 자리, T8), ③ 허용 (T10)
  src/preserve/{mod,hwp,hwpx,records,verify}.rs   (T1 바꿈, T3 capture, T10 hwp capture 가림)
  src/engine/journal.rs        칸 목록 지도 (T4)
  src/engine/cell.rs           칸 명령의 지도 갱신 (T4)
  src/engine/mod.rs            상수·pos_locked (T1), lock_queries·check_locks (T5), 시험 고리 (T8), 상수 켜기 (T9·T10·T11)
  src/engine/find.rs           Need::Text (T5)
  src/session/save.rs          verify_units 부르기 (T1)
  src/testkit.rs               캡션 표 (T2), Inner 시험 문서 (T3), 개체 Inner (T9), 덧붙은 값 (T10), e2e 목록 (T12)
  tests/inner_locks.rs (T2·T3) inner_edit.rs (T5·T9) inner_hwp.rs (T6·T10) inner_hwpx.rs (T7) inner_verify.rs (T8)
  tests/ext_payload_gate.rs (T10) unlock_gate.rs (T11) lock_measure.rs (T11)
  examples/m3a_hancom.rs (T12)
ui/e2e/edit.spec.ts (T12)  docs/dev/M3-측정.md (T11)  README.md docs/기술문서.md (T12)
```

## 작업 묶음과 순서

| 줄기 | 순서 (권장 모델) | 같이 돌릴 수 있는 것 |
|---|---|---|
| 처음 | T1 규약·뼈대 (sonnet) | 혼자 |
| 공통 틀 A | T2 나무·순번 짝 (opus) → T3 기준의 단위 안 지도 (opus) | T4와 같이 |
| 공통 틀 B | T4 칸 목록 편집 지도 (sonnet) | T2·T3과 같이 |
| 잠금 검사 | T5 칸 경로 잠금 검사 (opus) | T3·T4 뒤, 혼자 |
| 병합 | T6 hwp 단위 안 병합 (opus) ∥ T7 hwpx 단위 안 병합 (opus) | 서로 같이(다른 파일) |
| 검사 | T8 verify_units (opus) | T6·T7 뒤 |
| 넓히기 | T9 ② 최상위 문단 글 (sonnet) → T10 ③ 덧붙은 값 (opus) | 차례로(같은 파일) |
| 관문 | T11 표본 관문·측정·켜기 (opus) | T10 뒤 |
| 마지막 | T12 한컴 꾸러미·e2e·문서 (sonnet) | T11 뒤 |

| 작업 | 먼저 끝나야 하는 것 | 만지는 파일이 겹치는 작업 |
|---|---|---|
| T1 | — | 거의 모두(자리를 만든다) |
| T2 | T1 | T3(tree.rs를 씀) |
| T3 | T2 | T10(hwp.rs capture) |
| T4 | T1 | — (journal.rs·cell.rs·edit_cell.rs만) |
| T5 | T3, T4 | T8·T9(engine/mod.rs) |
| T6 | T5 | T10(inner_hwp.rs) |
| T7 | T5 | — |
| T8 | T6, T7 | T10(unit_check.rs) |
| T9 | T8 | T10(testkit.rs, engine/mod.rs) |
| T10 | T9 | — |
| T11 | T10 | — |
| T12 | T11 | — |

②(T9)와 ③(T10)은 따로 되돌릴 수 있다: 상수 하나와 그 Task의 시험·시험 문서만 걷으면 된다.

---

### Task 1: 규약 타입, 기준 모양 바꾸기, 컴파일 자리 (동작 그대로)

**Files:**
- Create: `src/preserve/locks.rs`(규약 타입 전부, `ModelShape::of`, `UnitLock`·`ParaLock`의 `lock_at` 내려가기), `src/preserve/inner_hwp.rs`·`inner_hwpx.rs`(`merge_unit`이 `Err(InnerConflict{why:"아직"})`), `src/preserve/unit_check.rs`(`verify_units` 몸통이 `Ok(())`)
- Create: `tests/inner_locks.rs`, `tests/inner_edit.rs`, `tests/inner_hwp.rs`, `tests/inner_hwpx.rs`, `tests/inner_verify.rs`(각 `//! T?가 채운다.` 한 줄), `Cargo.toml`에 `[[test]]` 다섯(`required-features = ["testkit"]`)
- Modify: `src/preserve/mod.rs`(필드 `locks`·`options`, 메서드, `capture_with`, `InnerConflict`, `MergeReport.inner`, `pub use`), `src/preserve/hwp.rs`·`hwpx.rs`(capture가 `UnitLock::{Open, Locked}`을 내고, 병합 거절 자리 hwp.rs:270·hwpx.rs:1189에 `Inner(u) => inner_*::merge_unit(..)` 갈래, 쓰임 검사 :285·:1219는 `!Open`), `src/preserve/records.rs`(상수 `TAG_PARA_TEXT=67`, `TAG_CTRL_HEADER=71`, `TAG_LIST_HEADER=72`, `TAG_TABLE=77`), `src/preserve/verify.rs`(`VerifyFailure` 두 갈래, `verify_units` 다시 내보내기)
- Modify: `src/preserve/hwpx.rs` 보임만 `pub(super)`로: `Tag`, `TagKind`, `scan_tags`, `attr_spans`, `local`, `prefix`, `Tok`, `norm_tokens`, `tok_eq`, `lineseg_spans`, `root_namespaces`, `para_prefix`, `Fixer`(필드 포함)와 `fix`·`set_prefixes`, `read_text`, `Taken`
- Modify: `src/engine/mod.rs`(세 상수, `capture_options()`, 필드 `capture_opts`, `build_base`가 `capture_with(.., Some(&ModelShape::of(&self.core)), self.capture_opts)`, `pos_locked(base, pos, need)`는 아직 최상위만: `lock_at(s, o, &[], Need::Text)`, `check_locks`는 `Need::Text`로 지금과 같이, 시험 고리 둘), `src/engine/find.rs`(`pos_locked(.., Need::Text)`), `src/session/save.rs`(`merge` 성공 뒤 `verify_units` 실패 → 로그 + `Problem(SaveReason::VerifyFailed)`, 임시 파일을 만들기 전)
- Modify(부르던 곳 옮기기): `tests/preserve.rs:726-727`, `tests/hwpx_save.rs:454-455`, `tests/lock_measure.rs:158, 247`, `tests/corpus_save.rs:125, 147, 167`(`is_locked`·`locked[..]` → `!unit_open`)

**Interfaces:**
- Produces: "규약"의 타입·시그니처 전부(몸통은 위의 자리). `ModelShape::of`: 구역 → 최상위 문단 → 컨트롤(표면 칸마다 칸 문단의 `ParaShape`, 재귀).

- [ ] **Step 1: 시험 먼저** — `tests/preserve.rs`에 더한다.
```rust
#[test] fn capture_with_off_equals_capture() {
    // hwp_fixture(2), locked_hwp_fixture(), locked_hwpx_fixture(): 두 기준의 locks·sections·paras가 같고
    // OFF의 locks는 M2 판정과 같다(잠긴 단위만 Locked).
    assert_eq!(a.locks, b.locks);
    assert!(matches!(lb.unit_lock(0, 1), UnitLock::Locked));
    assert_eq!(lb.inner_r0_bytes(), 0);
}
#[test] fn lock_at_on_open_and_locked_units() {
    assert!(!b.lock_at(0, 0, &[], Need::Text) && !b.lock_at(0, 0, &[], Need::Whole));
    assert!(!b.lock_at(0, 0, &[step(0, 0, 0)], Need::Text), "Open 단위 안은 어디든 열림");
    assert!(b.lock_at(0, 1, &[], Need::Text) && b.lock_at(9, 0, &[], Need::Text) && b.lock_at(0, 999, &[], Need::Text));
    assert!(b.unit_open(0, 0) && !b.unit_open(0, 1));
}
#[test] fn lock_at_walks_inner_map() {
    // 손으로 만든 Inner: root{text:false, controls:[None, Some(TableLock{tree:0, cells:[CellLock{tree:0, paras:[open, locked]}]})]}
    assert!(!b.lock_at(0, 0, &[step(1, 0, 0)], Need::Text));
    assert!(b.lock_at(0, 0, &[step(1, 0, 1)], Need::Text));
    assert!(b.lock_at(0, 0, &[step(0, 0, 0)], Need::Text), "짝 없는 컨트롤");
    assert!(b.lock_at(0, 0, &[step(1, 5, 0)], Need::Text), "범위 밖 칸");
    assert!(b.lock_at(0, 0, &[step(1, 0, 0)], Need::Whole), "open은 whole이 아님");
    assert!(!b.all_locked());
}
#[test] fn model_shape_of_table_fixture() {
    // edit_fixture(Table): sections[0][1].controls[0] = Table{cells: 4}, 칸 0은 문단 3, 칸 0 문단 1의 controls[0]도 Table.
}
#[test] fn inner_conflict_message_is_korean() { assert!(PreserveError::InnerConflict{section:0, why:"자식 모양"}.to_string().contains("자식 모양")); }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test preserve` → 실패 확인.
- [ ] **Step 3: 구현.** 동작은 바뀌지 않아야 한다(세 상수 false, `Inner`는 생기지 않는다). `all_locked`의 새 정의는 Inner가 없으면 M2 것과 같다.
- [ ] **Step 4:** `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features --all-targets -- -D warnings` 통과(기존 `preserve`·`hwpx_save`·`save_session`·`find`·`replace`가 그대로).
- [ ] **Step 5: 커밋** `규약: 단위 잠금 지도 타입과 단위 안 병합 자리`

---

### Task 2: 나무와 순번 짝

**Files:**
- Create: `src/preserve/tree.rs`(`#[doc(hidden)] pub mod tree`)
- Modify: `src/preserve/mod.rs`(모듈 한 줄), `src/testkit.rs`(`caption_table_fixture(hwpx: bool) -> Vec<u8>`)
- Test: `tests/inner_locks.rs`

**Interfaces:**
- Consumes: T1 `records::{parse_recs, Rec, TAG_*}`, hwpx `scan_tags`·`local`, `ParaShape`.
- Produces:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Kind { Para, Ctrl, List }
#[derive(Debug, Clone)] pub struct Node { pub kind: Kind, /** hwp 컨트롤 id 4글자, hwpx 요소 지역 이름, 그 밖 빈 글 */ pub label: String,
    pub items: Vec<Item>, /** 목록: 캡션 목록인가 */ pub caption: bool }
#[derive(Debug, Clone)] pub enum Item { Own(std::ops::Range<usize>), Child(Node) }
impl Node { pub fn children(&self) -> impl Iterator<Item = &Node>; pub fn own(&self) -> impl Iterator<Item = &std::ops::Range<usize>>;
            pub fn span(&self) -> std::ops::Range<usize>; pub fn is_table(&self) -> bool; }
/// hwp 단위(최상위 문단 레코드들) → 나무. 못 풀거나 다 쓰지 못하면 None(spike:150-228 + 캡션).
pub fn hwp_tree(unit: &[u8]) -> Option<Node>;
/// hwpx 단위 XML → 나무(spike:1637-1749 + 캡션). 접두어는 보지 않는다(지역 이름).
pub fn hwpx_tree(unit: &str) -> Option<Node>;
/// 마디 종류·라벨·자식 수가 재귀로 같은가.
pub fn same_shape(a: &Node, b: &Node) -> bool;
pub struct PairPara { pub controls: Vec<Option<PairTable>> }   // 모형 컨트롤 순번
pub struct PairTable { pub tree: u32, pub cells: Vec<PairCell> } // 모형 칸 순번
pub struct PairCell { pub tree: u32, pub paras: Vec<PairPara> }  // 칸 문단 순번
/// "모형" 절의 순번 짝 규칙 ①~④.
pub fn pair(para: &Node, model: &ParaShape) -> PairPara;
```
  캡션 표시: hwp는 표 컨트롤 마디의 자식 레코드 가운데 가장 낮은 level(직계)에서 직계 TABLE(77) 레코드보다 앞에 시작한 목록. hwpx는 `caption` 요소 안의 `subList`(목록 마디를 만들 때 바로 위 열린 요소가 `tc`가 아니면 `caption = true`).
  `caption_table_fixture`: `edit_fixture(Table)`을 열어 바깥 표에 `Caption { paragraphs: [글 "표 제목"인 문단] .. }`을 모형에서 직접 달고(`document_mut`, `raw_stream = None`) 내보낸다. rhwp가 캡션을 쓰지 않으면 시험 `caption_fixture_has_caption_list`가 실패하므로 그때는 이 시험 문서와 캡션 시험을 빼고 "캡션은 잠김으로 둔다"고 측정 문서에 적는다(T11).

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn hwp_tree_of_table_unit() {
    // edit_fixture(Table) 구역 0 단위 1: 뿌리 Para → 자식 Ctrl "tbl " 하나 → 목록 4개(캡션 아님), 문단 수 [3,1,1,1].
    // 칸 0 문단 1 → Ctrl "tbl " → 목록 1 → 문단 1. 모든 단위에서 span을 이어 붙이면 단위 바이트 그대로.
}
#[test] fn hwpx_tree_of_table_unit() { /* 같은 모양, 라벨 "tbl", 모든 단위 span 이음 = 원문 */ }
#[test] fn caption_fixture_has_caption_list() {
    // hwp·hwpx: 바깥 표 컨트롤의 목록 5개, 첫째(hwp) / caption 안(hwpx)만 caption == true
}
#[test] fn pair_matches_model() {
    let p = pair(&tree, &ModelShape::of(core).sections[0][1]);
    let t = p.controls[0].as_ref().unwrap();
    assert_eq!((t.tree, t.cells.iter().map(|c| c.tree).collect::<Vec<_>>()), (0, vec![0, 1, 2, 3]));
    assert!(t.cells[0].paras[1].controls[0].is_some(), "안쪽 표");
}
#[test] fn pair_skips_caption() { /* 캡션 시험 문서: 칸 tree 순번이 [1,2,3,4](hwp) */ }
#[test] fn pair_mismatch_is_none() {
    // 모형에 표를 하나 더 넣은 ParaShape → controls 모두 None. 칸 수가 하나 적은 표 → 그 표 None.
    // 칸 문단 수가 다른 표 → 그 표 None.
}
#[test] fn same_shape_detects_child_count() { /* 같은 단위 true, 칸 문단 하나 더 든 나무와 false */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_locks` → 실패 확인.
- [ ] **Step 3: 구현.** 나무를 만들지 못하는 단위(레코드 level이 튐, XML 짝이 안 맞음, 목록 밖 `p`)는 None. 패닉하지 않는다.
- [ ] **Step 4:** 위 시험, clippy 통과.
- [ ] **Step 5: 커밋** `보존: 단위 나무와 모형 순번 짝`

---

### Task 3: 기준의 단위 안 지도(`Inner`)와 시험 문서

**Files:**
- Modify: `src/preserve/locks.rs`(`para_lock`, `has_open_text`), `src/preserve/hwp.rs`(capture), `src/preserve/hwpx.rs`(capture, `unit_locked`를 까닭을 가르는 꼴로), `src/testkit.rs`
- Test: `tests/inner_locks.rs`

**Interfaces:**
- Consumes: T2 나무·`pair`·`same_shape`, T1 타입, hwpx `Fixer`·`norm_tokens`.
- Produces:
```rust
// locks.rs
/// 같은 모양인 O·R0' 문단 마디와 짝으로 지도를 만든다. `eq(o, b)` = (자기 부분 같음, 하위 나무째 같음).
pub(crate) fn para_lock(o: &Node, b: &Node, pair: &PairPara, eq: &mut dyn FnMut(&Node, &Node) -> (bool, bool)) -> ParaLock;
pub(crate) fn has_open_text(p: &ParaLock) -> bool;
// testkit.rs
/// edit_fixture(Table)에서 모든 칸 LIST_HEADER(안쪽 표 포함) 속성(몸 2..6)의 비트 25를 켜고(rhwp는 다시 쓸 때 버린다),
/// 칸 3 문단 0("칸4")의 PARA_HEADER를 22바이트로 줄인다(그 칸 문단만 참으로 잠김).
pub fn inner_hwp_fixture() -> Vec<u8>;
/// edit_fixture_hwpx(Table)에서 표 머리만 rhwp가 다르게 쓰게 하고, 칸 3 문단 0의 첫 `<hp:t>`에 `charStyleIDRef="0"`.
pub fn inner_hwpx_fixture() -> Vec<u8>;
/// 40행×2열 표(칸마다 "행{r}-{c}")가 쪽을 넘는 문서, 머리만 다르게(hwp는 위 비트, hwpx는 inner_hwpx와 같은 손잡이).
pub fn long_table_fixture(hwpx: bool) -> Vec<u8>;
```
  hwpx 표 머리 손잡이는 시험 `inner_hwpx_fixture_is_inner`가 정한다. 후보 차례: ① `tc` `cellMargin` 값을 0 아닌 값으로(조사 1-3 #13), ② `cellSz@width` 바꾸기(#12), ③ 위가 안 되면 `tc`에 rhwp가 읽지 않는 실제 OWPML 속성. 고른 것과 까닭을 doc 주석에 적는다(한컴 꾸러미 안내문 T12가 옮긴다).
  분류 순서와 `text`·`whole` 정의는 "모형" 절. hwpx `Inner.r0`은 `Fixer::fix`로 고친 R0' 단위. hwp `Inner.r0`은 풀린 R0' 단위 바이트.

- [ ] **Step 1: 시험 먼저**
```rust
fn on() -> CaptureOptions { CaptureOptions { inner: true, top_text: false, ext_payload: false } }
fn base_on(o: &[u8]) -> Arc<PreserveBase> { let mut e = DocEngine::open(o).unwrap(); e.set_capture_options_for_test(on()); e.ensure_base_for_test().unwrap() }
#[test] fn inner_hwp_fixture_is_inner() {
    let b = base_on(&inner_hwp_fixture());
    assert!(matches!(b.unit_lock(0, 1), UnitLock::Inner(_)));
    assert!(b.unit_open(0, 0) && b.unit_open(0, 2), "표 밖 문단은 Open");
    assert!(!b.lock_at(0, 1, &[step(0, 0, 0)], Need::Text));            // 칸1
    assert!(!b.lock_at(0, 1, &[step(0, 0, 0)], Need::Whole));
    assert!(b.lock_at(0, 1, &[step(0, 3, 0)], Need::Text), "칸4는 참으로 잠김");
    assert!(!b.lock_at(0, 1, &[step(0, 0, 1), step(0, 0, 0)], Need::Text), "안칸(겹친 표)");
    assert!(b.lock_at(0, 1, &[step(0, 0, 1)], Need::Whole), "안쪽 표 머리가 달라 통째는 아님");
    assert!(!b.lock_at(0, 1, &[step(0, 0, 1)], Need::Text));
    assert!(b.lock_at(0, 1, &[], Need::Text), "② 꺼짐");
    assert!(b.inner_r0_bytes() > 0);
}
#[test] fn inner_hwpx_fixture_is_inner() { /* 같은 단언 */ }
#[test] fn inner_off_is_m2() { /* 같은 문서를 OFF로: unit_lock(0,1) Locked, 모든 칸 lock_at true, inner_r0_bytes()==0 */ }
#[test] fn testkit_locked_fixtures_stay_locked() {
    // locked_hwp_fixture·locked_hwpx_fixture를 on()으로: unit_lock(0,1) == Locked. all_locked_hwpx_fixture → all_locked().
    // object_hwpx(Picture) 접두어 바꾼 문서(hwpx_save.rs:442와 같은 손질) → 그림 단위 Locked(Fixer 실패).
}
#[test] fn caption_table_cells_are_open() { /* caption_table_fixture를 머리만 다르게 하지 않아도: Open이면 통과, Inner면 칸 lock_at false */ }
#[test] fn open_units_are_unchanged_by_inner() { /* hwp_fixture(2)·hwpx_fixture(2): on()과 OFF의 locks가 같다(모두 Open) */ }
#[test] fn model_mismatch_locks_table() { /* capture_with에 표 칸 수를 하나 줄인 ModelShape → 단위 1 Locked(열린 글 없음) */ }
#[test] fn long_table_fixture_spans_pages() { /* 두 형식: page_count >= 2, 단위 1 Inner */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_locks` → 실패 확인.
- [ ] **Step 3: 구현.** capture 안에서 나무·짝을 만드는 데 실패하면 그 단위만 Locked(문서 전체를 거절하지 않는다).
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy 통과(상수가 false이므로 다른 시험은 그대로).
- [ ] **Step 5: 커밋** `보존: 기준에 단위 안 잠금 지도와 R0' 바이트`

---

### Task 4: 칸 목록 편집 지도

**Files:**
- Modify: `src/engine/journal.rs`, `src/engine/cell.rs`(`exec`의 넣기·지우기·바꾸기는 `cell_touch`, 나누기 `cell_split`, 합치기 `cell_join`, 여러 칸 문단 지우기 `cell_remove`. `exec_undo`도 본문 edit.rs:654-677처럼 같은 지도 연산을 한다)
- Test: `tests/edit_cell.rs`, `journal.rs` 안 `#[cfg(test)]`

**Interfaces:**
- Consumes: `protocol::{CellStep, TextPos}`.
- Produces: "규약 — 편집 지도" 전부. `cell_*`는 칸 명령에서 rhwp를 부르기 **전** 목록 길이로 `cell_touch`를 먼저 부른다. 열쇠는 `origin`으로 원본 번호를 구해 만든다(길 어디서든 New면 아무것도 안 함). `JournalSnapshot`은 구역 지도와 그 구역의 칸 목록 지도를 함께 담는다.

- [ ] **Step 1: 시험 먼저**
```rust
// journal.rs 단위 시험
#[test] fn origin_follows_top_and_cell_maps() {
    // 구역 0 지도 [Some(0), None, Some(1)], 열쇠 {0, para:1, outer:[], control:0, cell:0} → [Some(0), None, Some(1), Some(2)]
    assert_eq!(j.origin(0, 2, &[st(0, 0, 3)]), Origin::Orig { para: 1, cell: vec![st(0, 0, 2)] });
    assert_eq!(j.origin(0, 2, &[st(0, 0, 1)]), Origin::New);
    assert_eq!(j.origin(0, 1, &[st(0, 0, 0)]), Origin::New, "새 최상위 문단 안");
    assert_eq!(j.origin(0, 9, &[]), Origin::Unknown);
}
#[test] fn list_map_identity_and_mismatch() { /* 지도 없음 + 3,3 → 항등; 3,4 → None; 지도 있음 → 그것 */ }
// tests/edit_cell.rs
#[test] fn cell_split_join_update_cell_map() {
    let mut e = table();
    e.apply(&[split(cp(0, 0, 1))], 0).unwrap();
    assert_eq!(e.journal().cell_list(&key(1, 0)), Some(&[Some(0), None, Some(1), Some(2)][..]));
    e.apply(&[join(cp(0, 1, 0))], 0).unwrap();
    assert_eq!(e.journal().cell_list(&key(1, 0)), Some(&[Some(0), Some(1), Some(2)][..]));
}
#[test] fn cell_split_undo_redo_restores_cell_map() {
    // 나누기 → 지도 A, undo → 처음 지도(None이거나 항등), redo → A. 넣기3·undo1 섞어도 같다.
}
#[test] fn cell_delete_across_paragraphs_removes_entries() { /* 칸 0 문단 0..=1 걸친 지우기 → [Some(0), Some(2)] */ }
#[test] fn cell_map_keyed_by_original_top_paragraph() {
    // 문단 0을 나눠 표 문단이 지금 2가 된 뒤 칸 나누기 → 열쇠 para == 1(원본), origin(0, 2, ..)이 맞다.
}
#[test] fn nested_cell_split_uses_original_outer_path() { /* 안칸 나누기 → 열쇠 outer == [st(0,0,1)], control 0, cell 0 */ }
#[test] fn failed_batch_restores_cell_map() { /* fail_after_for_test(1)로 [split, insert] 실패 → cell_list 그대로 */ }
// 기존 journal_untouched_by_cell_edit(구역 지도는 항등)는 그대로 통과해야 한다.
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test edit_cell` → 실패 확인.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features`(특히 `edit_cell`·`history`·`compose`), clippy 통과.
- [ ] **Step 5: 커밋** `핵심부: 칸 목록마다 원본 번호 지도`

---

### Task 5: 칸 경로까지 보는 잠금 검사

**Files:**
- Modify: `src/engine/mod.rs`(`lock_queries`가 `touched_paras`를 바꾼다, `check_locks`, `pos_locked` 몸통, `pos_need_locked_for_test`), `src/engine/find.rs`(바뀌는 것 없으면 그대로)
- Test: `tests/inner_edit.rs`, `tests/find.rs`(칸 잠김 하나)

**Interfaces:**
- Consumes: T3 `lock_at`·`unit_open`, T4 `origin`, `edit::control_inside`·`positions_of`(컨트롤 자리, 필요하면 `pub(crate)`로).
- Produces: "규약 — 엔진"의 `lock_queries` 표대로. `pos_locked(base, pos, need)`: `journal.origin` → New면 false, Unknown이면 true, Orig면 `base.lock_at`. 화면부는 고치지 않는다(알림·찾기 표시는 그대로 칸 단위로 따라온다).

- [ ] **Step 1: 시험 먼저** — `tests/inner_edit.rs`(도움: `on(o) -> DocEngine`은 `set_capture_options_for_test(inner만)`, `cp(cell, para, off)`·`nested(off)`는 edit_cell.rs와 같은 꼴).
```rust
#[test] fn open_cell_takes_text_locked_cell_refuses() {
    for o in [inner_hwp_fixture(), inner_hwpx_fixture()] {
        let mut e = on(&o);
        e.apply(&[insert(cp(0, 0, 2), "가")], 0).unwrap();
        let err = e.apply(&[insert(cp(3, 0, 0), "가")], 0).unwrap_err();
        assert_eq!((err.code, err.detail.contains("원본 문단 1")), (ErrorCode::PartLocked, true));
        assert_eq!(cell_text(&e, 3, 0), "칸4");
    }
}
#[test] fn cell_structure_needs_whole() {
    // 칸1: 나누기·합치기·두 칸 문단 걸친 지우기·바꾸기·지우기 모두 됨.
    // 칸4: 넣기·바꾸기·지우기·나누기 모두 PartLocked.
}
#[test] fn nested_holder_split_needs_whole() {
    // 칸 0 문단 1(안쪽 표를 품음, whole 아님): 넣기 됨, 나누기·앞과 합치기 PartLocked, 안칸 넣기 됨.
}
#[test] fn top_paragraph_of_inner_unit_is_locked_without_top_text() {
    // 표 문단(최상위 1) 넣기·나누기 PartLocked, 문단 0과 합치기(문단 1에서) PartLocked, 문단 0~2 걸친 지우기 PartLocked.
}
#[test] fn compose_follows_cell_locks() { /* 칸1 조합 됨, 칸4 조합 PartLocked, is_composing false */ }
#[test] fn replace_all_with_one_locked_cell_refuses_batch() {
    // "칸" → "셀"을 칸 1~4에 뒤에서부터 ReplaceRange 네 개 한 요청 → PartLocked, 네 칸 글 그대로, revision 그대로.
}
#[test] fn locks_follow_cell_map_after_split() {
    // 칸 0 문단 0 나누기 → 문단 1은 새 문단(Whole도 열림), 안쪽 표를 품은 원본 1은 지금 2: Whole 잠김.
    assert!(!e.pos_need_locked_for_test(&cp(0, 1, 0), Need::Whole).unwrap());
    assert!(e.pos_need_locked_for_test(&cp(0, 2, 0), Need::Whole).unwrap());
    e.undo(10).unwrap(); assert!(e.pos_need_locked_for_test(&cp(0, 1, 0), Need::Whole).unwrap());
}
#[test] fn delete_over_control_needs_whole() { /* 칸 0 문단 1의 [0, 1)(안쪽 표 자리 0) 지우기 → PartLocked */ }
#[test] fn off_switch_restores_m2() { /* OFF: 칸1 넣기 → PartLocked(단위 통째 잠김) */ }
#[test] fn unit_open_for_m3c() { /* base.unit_open(0,1) == false, (0,0)·(0,2) true */ }
// tests/find.rs
#[test] fn find_marks_follow_cell_locks() {
    // inner_hwp_fixture + on: find("칸") → 칸1~3 locked false, 칸4 locked true.
}
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_edit` → 실패 확인.
- [ ] **Step 3: 구현.** 컨트롤 자리 판정은 rhwp 지우기 규칙(한 문단 `a <= at < b`)을 보수적으로 쓴다(edit.rs:398-404 주석). 이 Task 뒤에도 상수가 false라 제품 동작은 같다.
- [ ] **Step 4:** `cargo test --workspace --all-features`(특히 `preserve`의 잠긴 문단 시험, `replace`, `find`, `compose`), clippy 통과.
- [ ] **Step 5: 커밋** `핵심부: 칸 경로까지 보는 잠금 검사`

---

### Task 6: hwp 단위 안 세 갈래 병합

**Files:**
- Modify: `src/preserve/inner_hwp.rs`
- Test: `tests/inner_hwp.rs`

**Interfaces:**
- Consumes: T2 `hwp_tree`·`Node`, T4 `EditJournal::list_map`, T1 `UnitAt`·`InnerUnit`·`TableLock.tree`·`CellLock.tree`, `records::{parse_recs, graft_layout}`.
- Produces:
```rust
/// O 단위·기준의 Inner·R1 단위 → 병합한 단위 바이트. 마디 규칙("모형" 절)을 못 따르면 `InnerConflict`.
/// `opt.edited_lineseg`가 Keep이 아니면 `Unsupported`.
pub(crate) fn merge_unit(o: &[u8], inner: &InnerUnit, r1: &[u8], at: UnitAt<'_>, opt: &PreserveOptions) -> Result<Vec<u8>, PreserveError>;
```
  목록 열쇠: 뿌리 문단에서 `ParaLock.controls[c]`의 `tree`가 그 컨트롤 마디 순번, `cells[k].tree`가 목록 순번이다. 나무 컨트롤 마디 t에 맞는 c가 없으면(표 아닌 컨트롤·짝 없는 표) 그 마디는 규칙 1(R = R0')만 받는다. 겹친 표는 바깥 칸 문단의 **원본** 번호로 `outer`를 늘린다.
  높이 규칙의 "줄 수"는 짝지은 칸 문단의 PARA_HEADER 몸 16..18, "문단 수"는 목록 마디의 문단 자식 수.

- [ ] **Step 1: 시험 먼저** — 도움: `save(e) -> (SaveSnapshot, Vec<u8>)`(`export_for_save` → `merge` → `verify_units` → `verify`, 모두 `unwrap`), `unit(bytes, k) -> Vec<u8>`(구역 0 단위 k), `tree_of`, `rec_body(node, tag)`.
```rust
#[test] fn short_insert_keeps_table_header() {
    let o = inner_hwp_fixture(); let mut e = on(&o);
    e.apply(&[insert(cp(1, 0, 2), "가나")], 0).unwrap();
    let (snap, out) = save(&mut e);
    let (ot, xt) = (tree_of(&unit(&o, 1)), tree_of(&unit(&out, 1)));
    assert_eq!(ctrl_header(&xt), ctrl_header(&ot), "표 CTRL_HEADER는 O 그대로(줄 수가 그대로라 높이도)");
    assert_eq!(list_headers(&xt), list_headers(&ot), "칸 머리(비트 25 포함) O 그대로");
    assert_eq!(cell_own(&xt, 2), cell_own(&ot, 2), "다른 칸 문단은 O(줄 배치 이식만 허용)");
    assert!(reopen_text(&out).contains(&"칸2가나".to_string()));
    assert_eq!(merge(&snap.base, &snap.r1, &snap.journal, &PreserveOptions::default()).unwrap().1.inner, 1);
}
#[test] fn long_insert_adds_height_delta() { /* 80자: 칸 문단 줄 수 증가 → CTRL_HEADER 20..24 = O + (R1 − R0'), 나머지 바이트 O */ }
#[test] fn short_insert_with_rhwp_height_change_keeps_o_height() {
    // 조사 물음 4의 끝을 확인: R1 높이 ≠ R0' 높이인데 줄 수가 그대로면 O 높이. (testkit에서 안 생기면 R1을 손으로 높이만 바꿔 merge에 준다.)
}
#[test] fn split_and_join_patch_list_count() { /* 칸1 나누기 → 칸 0 LIST_HEADER 0..2 = O + 1, 그 밖 O. 다시 합치면 단위 = O(줄 배치 이식만) */ }
#[test] fn split_undo_redo_then_save() { /* 나누기, undo, redo, 넣기 → 저장 통과, 칸 문단 수 = 모형 */ }
#[test] fn delete_and_replace_in_cell() { /* 칸1 [0,1) 지우기 + "칸"→"셀" 바꾸기 → 저장 통과, 다른 칸 O */ }
#[test] fn replace_all_across_cells_saves() { /* 칸 1~3 "칸"→"셀" 한 요청 → merge inner == 1, 세 칸만 R1 */ }
#[test] fn nested_cell_edit_saves() { /* 안칸 넣기 → 안쪽 표 CTRL_HEADER·바깥 표 머리 O(줄 수 그대로) */ }
#[test] fn nested_long_insert_grows_both_heights() { /* 안칸 80자 → 안쪽·바깥 표 높이 둘 다 변화량 */ }
#[test] fn empty_cell_paragraphs_split_and_save() { /* 칸 0 문단 2(빈 문단)에서 나누기 두 번 → 빈 문단 셋, 지도 짝대로 저장 */ }
#[test] fn page_spanning_table_long_insert() {
    // long_table_fixture(false): 마지막 쪽 근처 칸에 80자 → merge Ok, verify_units Ok, verify는 Ok거나 PageCount.
}
#[test] fn keep_original_layout_policy() { /* LayoutPolicy::KeepOriginal: 고치지 않은 칸 문단 PARA_LINE_SEG = O */ }
#[test] fn edit_then_undo_saves_original() { /* 넣기 → undo → 저장 = O 바이트 */ }
#[test] fn locked_cell_change_is_refused() {
    // force_skip_locks_for_test로 칸4에 넣기 → merge Err(InnerConflict{why:"자기 부분", ..}).
}
#[test] fn caption_cells_edit_saves() { /* caption_table_fixture(false)에 inner 손잡이가 있으면 칸 넣기 저장 통과, 캡션 목록 = O */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_hwp` → 실패 확인.
- [ ] **Step 3: 구현.** 거절 `why`는 규약의 고정 글만 쓴다(T11이 센다). 패닉하지 않는다(`merge`가 잡지만 기대지 않는다).
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features`, clippy 통과.
- [ ] **Step 5: 커밋** `보존: hwp 단위 안 세 갈래 병합`

---

### Task 7: hwpx 단위 안 세 갈래 병합

**Files:**
- Modify: `src/preserve/inner_hwpx.rs`
- Test: `tests/inner_hwpx.rs`

**Interfaces:**
- Consumes: T2 `hwpx_tree`, T4 `list_map`, `norm_tokens`·`tok_eq`·`lineseg_spans`·`attr_spans`, T1 자리(hwpx.rs가 R1 단위를 `fx.fix`로 고쳐 넘기고, 결과를 `taken.rewritten`, O 단위를 `taken.replaced`에 넣는다 — 이 연결은 T1이 만든다).
- Produces:
```rust
/// `r1`은 이미 O 꼴로 고친 R1 단위. 돌려주는 것도 O 꼴.
pub(crate) fn merge_unit(o: &str, inner: &InnerUnit, r1: &str, at: UnitAt<'_>, opt: &PreserveOptions) -> Result<String, PreserveError>;
```
  같음 판정: "R1 = R0'"는 정규화 토큰열과 줄 배치 조각이 모두 같음(문단 `id`는 rhwp가 다시 매기므로 바이트로 보지 않는다). 자기 부분 비교는 spike:1751-1790(`xown_str`·`xown_toks`, 자식 자리는 표지로 바꿈). 높이 패치는 spike:2343 `patch_attr`처럼 O 조각의 그 요소 속성 값만 바꾼다(spike `XPATCH`는 모든 `sz`였지만 여기서는 `tbl` 마디의 자기 부분만). 줄 배치 이식은 그 문단 마디 자기 조각의 `linesegarray`만 바꾼다(제품 `graft` hwpx.rs:1231과 같은 방식). 새 문단(지도 None)·통째 문단은 R1 조각 그대로(이미 O 꼴).

- [ ] **Step 1: 시험 먼저** — T6과 같은 이름의 시험을 hwpx 문서(`inner_hwpx_fixture`, `long_table_fixture(true)`, `caption_table_fixture(true)`)로. 단언은 요소 단위로: 표 머리(`tbl` 자기 조각)·고치지 않은 칸 문단 조각이 O 원문 그대로, `tbl/sz@height`만 높이 규칙대로. 더해서:
```rust
#[test] fn merged_unit_uses_o_prefixes() { /* O 구역 접두어를 ns1로 바꾼 문서(hwpx_save.rs의 손질과 같게): 결과 단위에 "<hp:" 없음 */ }
#[test] fn other_units_in_section_are_original() { /* 칸 넣기 저장 → 구역 XML의 단위 0·2는 O 원문 그대로, 단위 사이 원문도 O */ }
#[test] fn new_split_paragraph_with_unknown_item_is_refused() {
    // 칸 문단에 그림 참조를 손으로 붙여 R1 조각의 binaryItemIDRef가 O 항목과 맞지 않게 → Err(Unsupported 또는 InnerConflict{why:"조각 고치기"})
}
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_hwpx` → 실패 확인.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features`(특히 `hwpx_save`·`hwpx_fidelity`), clippy 통과.
- [ ] **Step 5: 커밋** `보존: hwpx 단위 안 세 갈래 병합`

---

### Task 8: `verify_units` — 구조 검사와 밖 바이트 검사

**Files:**
- Modify: `src/preserve/unit_check.rs`, `src/engine/mod.rs`(`replace_base_for_test`)
- Test: `tests/inner_verify.rs`, `tests/save_session.rs`(하나)

**Interfaces:**
- Consumes: T2 나무, T4 `list_map`·편집 지도, 기준의 `locks`(병합과 같은 지도 열쇠), hwp `records`, hwpx `Fixer`(R1 단위를 O 꼴로)·`norm_tokens`.
- Produces: `verify_units`(규약). 다시 짠 구역만 본다(병합본 구역 = O 구역이면 건너뜀). 병합본 단위 i ↔ R1 단위 i ↔ 원본 o = 구역 지도[i]:
  - o가 Locked → 병합본 단위가 O 단위와 줄 배치 가려 같다(아니면 `Outside`).
  - o가 Open이거나 새 단위 → 병합본 단위가 O 또는 R1(hwpx는 O 꼴로 고친 것)과 줄 배치 가려 같다(아니면 `Outside`). hwpx는 이것으로 "같은 구역의 다른 단위"까지 본다.
  - o가 Inner → **구조**: 병합본 나무 모양 = R1 나무 모양(`same_shape`), hwp는 모든 LIST_HEADER 몸 0..2 = 그 목록 문단 수, 레코드 level이 0에서 시작해 한 번에 1보다 크게 오르지 않는다. **밖**: O·R0'·R1·병합본 나무를 편집 지도로 함께 걷는다. R1 자기 부분이 R0'와 줄 배치 가려 같은 마디(안 고침)에서 병합본 자기 부분 = O 자기 부분(허용 필드 표의 필드·줄 배치만 다를 수 있다). 고친 마디(R1 ≠ R0')와 새 문단·통째 문단에서 병합본 = R1(줄 배치 가림. ③ 되심기는 T10이 더한다). 지도에 없는 원본 문단은 O = R0' 하위 나무째여야 한다.
  - 병합본 단위 수 ≠ R1 단위 수 → `Structure { section, unit: 둘 중 작은 수 }`.
  이 검사는 잠금 지도의 `text`·`whole`을 보지 않는다(지도가 틀려도 독립).

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn verify_units_accepts_real_merges() { /* T6·T7 시나리오(짧게·길게·나누기·합치기·지우기·바꾸기·겹친 표), 두 형식 모두 Ok */ }
#[test] fn verify_units_accepts_m2_merges() { /* hwp_fixture·hwpx_fixture·locked_*_fixture의 M2 시나리오(넣기·나누기·합치기) Ok */ }
#[test] fn corrupted_merge_is_caught_outside() {
    // hwp: 병합본 단위 1에서 고치지 않은 칸 2 PARA_TEXT 한 바이트 바꿈 → Outside{section:0, unit:1}
    // hwp: 표 CTRL_HEADER 몸 16..20(너비) 바꿈 → Outside. hwpx: 칸 2 글 바꿈 → Outside.
}
#[test] fn list_count_or_level_error_is_structure() { /* LIST_HEADER 0..2 + 1 → Structure, 레코드 level +2 → Structure */ }
#[test] fn locked_unit_must_stay_original() { /* hwpx: 같은 구역 잠긴 단위를 R1 것으로 바꾼 병합본 → Outside */ }
#[test] fn layout_only_differences_pass() { /* 고치지 않은 칸 문단에 R1 PARA_LINE_SEG만 이식한 병합본 → Ok */ }
#[test] fn wrong_map_is_refused_by_merge() {
    // replace_base_for_test로 칸4 ParaLock.text = true인 기준을 넣는다 → 칸4 넣기는 고칠 때 통과 →
    // merge → Err(InnerConflict{why:"자기 부분", ..}). 두 형식.
}
#[test] fn wrong_tree_index_is_refused() { /* TableLock.tree를 1로 바꾼 기준 → merge가 InnerConflict(목록 지도 또는 자식 모양) */ }
// tests/save_session.rs
#[test] fn wrong_map_save_is_merge_failed_and_file_kept() {
    // 세션 길: 위와 같은 틀린 기준 + 칸4 넣기 → doc_save → SaveReason::MergeFailed, 파일 sha256 그대로.
}
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_verify` → 실패 확인.
- [ ] **Step 3: 구현.** 같은 구역을 다시 풀고 나무를 세우는 비용은 T11이 잰다(저장 한 번의 병합+검사 시간).
- [ ] **Step 4:** `cargo test --workspace --all-features`(특히 `save_session`·`preserve`·`hwpx_save`: `verify_units`가 M2 저장을 거절하지 않아야 한다), clippy 통과.
- [ ] **Step 5: 커밋** `보존: 병합본 단위 검사(구조·밖 바이트)`

---

### Task 9: ② 개체를 품은 최상위 문단의 글

**Files:**
- Modify: `src/engine/mod.rs`(`INNER_TOP_TEXT = true`), `src/testkit.rs`(아래 두 문서), 필요하면 `src/preserve/inner_hwp.rs`·`inner_hwpx.rs`·`unit_check.rs`(뿌리 자기 부분 처리만)
- Test: `tests/inner_edit.rs`(② 절)

**Interfaces:**
- Consumes: T3 `top_text`, T5 잠금 표(뿌리의 `whole`은 늘 거짓이라 나누기·합치기·컨트롤을 품은 지우기는 그대로 잠김), T6·T7 병합(뿌리 자기 부분 규칙 3나), T8 검사.
- Produces:
```rust
/// object_fixture(Picture)에서 그림 컨트롤 머리만 rhwp가 다르게 쓰게 한다(후보: gso CTRL_HEADER 몸을 rhwp가 늘려 쓰기 전 길이로, 조사 1-2 #5).
pub fn inner_object_fixture(hwpx: bool) -> Vec<u8>; // hwpx 후보: pic 안 img·imgRect 차례 바꾸기(조사 1-3 #3)
```
  손잡이는 시험 `inner_object_fixture_is_inner`가 정한다(안 되면 다음 후보, 고른 것을 doc 주석에).

- [ ] **Step 1: 시험 먼저**
```rust
fn on_top(o) -> DocEngine // inner + top_text
#[test] fn inner_object_fixture_is_inner() { /* 두 형식: 그림 문단 1 Inner, lock_at(0,1,&[],Text) false, Whole true */ }
#[test] fn top_text_opens_object_paragraph_text() {
    // 문단 1 "가나다라"+그림(글 끝 4): [0] 넣기 → 저장 → 그림 컨트롤 바이트(hwp CTRL_HEADER 하위 나무, hwpx pic 요소) = O, 글 "앞가나다라".
}
#[test] fn top_structure_and_control_delete_stay_locked() {
    // 나누기, 문단 2에서 앞과 합치기, [3,5) 지우기(그림 자리 4) → PartLocked. [0,2) 지우기·바꾸기 → 됨.
}
#[test] fn table_paragraph_top_text_saves() { /* inner_hwp_fixture + top_text: 표 문단(1) [0] 넣기 → 표 머리·칸 O, 저장 통과 */ }
#[test] fn top_text_off_keeps_object_unit_locked() { /* inner만: 그림 단위 Locked, 넣기 PartLocked */ }
#[test] fn find_in_object_paragraph_is_open() { /* find("가나") → locked false */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_edit` → 실패 확인.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy 통과.
- [ ] **Step 5: 커밋** `핵심부: 개체를 품은 문단 글 열기(②)`

---

### Task 10: ③ hwp 확장 컨트롤 덧붙은 값 (자기 관문)

**Files:**
- Modify: `src/preserve/records.rs`(덧붙은 값 자리), `src/preserve/hwp.rs`(capture의 `text` 비교에서 가림), `src/preserve/inner_hwp.rs`(되심기), `src/preserve/unit_check.rs`(허용), `src/testkit.rs`, `Cargo.toml`(`[[test]] name = "ext_payload_gate"`, testkit)
- Test: `tests/inner_hwp.rs`(③ 절), Create `tests/ext_payload_gate.rs`

**Interfaces:**
- Consumes: T3·T6·T8.
- Produces:
```rust
// records.rs
/// PARA_TEXT 몸에서 8단위 컨트롤 글자(코드 1..=9, 11, 12, 14..=23)마다 (코드, 덧붙은 값 바이트 자리 = 둘째~일곱째 단위).
/// 차례대로. 몸이 짝수 길이가 아니거나 8단위가 잘리면 None.
pub fn ext_payloads(body: &[u8]) -> Option<Vec<(u16, std::ops::Range<usize>)>>;
// testkit.rs
/// inner_hwp_fixture에서 칸 0 문단 1(안쪽 표를 품음)의 PARA_TEXT 안 표 컨트롤 글자(코드 11) 예약 단위를 0 아닌 값으로.
/// rhwp는 0으로 다시 쓰므로 그 칸 문단은 덧붙은 값만 다르다.
pub fn ext_payload_fixture() -> Vec<u8>;
```
  규칙: `ext_payload`가 켜지면 hwp `text` 비교에서만 이 자리를 가린다(`whole`은 가리지 않는다 → 그 문단 나누기·합치기는 잠긴 채). 병합 규칙 3나에서 R1 자기 부분을 쓸 때, O PARA_TEXT의 코드 열과 R1의 코드 열이 같으면 R1의 각 자리에 O 값을 복사하고, 다르면 `InnerConflict{why:"덧붙은 값"}`. `verify_units`는 그 마디에서 "병합본 = R1(덧붙은 값 가림), 덧붙은 값 = O"를 받는다.
  `INNER_EXT_PAYLOAD`는 false로 둔다. 조율자가 자기 관문을 돌려 기준을 넘으면 한 줄로 켠다.

- [ ] **Step 1: 시험 먼저**
```rust
// tests/inner_hwp.rs
#[test] fn ext_payload_paragraph_opens_only_with_option() {
    // ext_payload_fixture: inner만 → lock_at(칸 0 문단 1, Text) true; ext_payload도 → false, Whole은 true.
}
#[test] fn ext_payload_is_reinjected_on_save() {
    // 칸 0 문단 1 [0]에 "가" → 저장 → 병합본 그 문단 PARA_TEXT의 코드 11 자리 값 = O 값(0 아님), 글 = R1. verify_units·verify 통과.
}
#[test] fn ext_payload_code_order_mismatch_is_refused() { /* R1 PARA_TEXT 코드 열을 손으로 바꾼 R1 → InnerConflict{why:"덧붙은 값"} */ }
#[test] fn ext_payloads_parses_and_rejects_cut() { /* 코드 4 하나·탭 하나·보통 글자 섞은 몸 → 두 자리; 잘린 몸 → None */ }
// tests/ext_payload_gate.rs  #[ignore] — BITGEUL_CORPUS_DIR·BITGEUL_CORPUS_SHARD, 남의 문서는 번호로만.
// hwp 표본에서 "inner만이면 잠기고 ext_payload면 열리는" 칸 문단을 문서마다 3개까지 골라 짧게·길게·지우기·바꾸기를
// 제품 길(apply → export_for_save → merge → verify_units → verify → 다시 열기)로. 기준: 안 열림·글 다름·Structure·Outside·패닉 0.
// 시나리오별 통과·병합 거절(why)·PageCount를 찍는다.
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test inner_hwp ext_payload` → 실패 확인.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy 통과. 자기 관문(`--release -- --ignored ext_payload_gate`)은 조율자가 돌려 결과를 T11의 측정 문서에 넘긴다. 기준을 넘으면 조율자가 `INNER_EXT_PAYLOAD = true`(커밋 `핵심부: ③ 켬`), 아니면 false로 두고 까닭을 측정 문서에 적는다.
- [ ] **Step 5: 커밋** `보존: hwp 확장 컨트롤 덧붙은 값 되심기(③, 꺼 둠)`

---

### Task 11: 표본 관문(제품 길), 측정, 켜기

**Files:**
- Create: `tests/unlock_gate.rs`(`#[ignore]`), `Cargo.toml`(`[[test]] name = "unlock_gate"`, testkit)
- Modify: `tests/lock_measure.rs`(`inner_ratios`, `first_edit_latency`에 단위 안 지도 시간), `docs/dev/M3-측정.md`("잠긴 표 풀기 (M3a)" 절), `src/engine/mod.rs`(관문 통과 뒤 `INNER_UNITS = true` — 조율자 커밋)

**Interfaces:**
- Consumes: 전부. 표본 목록·조각·시간 한도는 `corpus_save.rs`·`lock_measure.rs`와 같은 환경 변수(`BITGEUL_CORPUS_DIR`, `BITGEUL_CORPUS_SHARD`, `BITGEUL_CORPUS_DOC_SECS`, `BITGEUL_LATENCY_PICK`). 도움 함수는 파일 안에 둔다(다른 시험 파일을 고치지 않는다).

- [ ] **Step 1: 관문 시험 쓰기** — `unlock_gate.rs`, 문서마다 별 스레드·시간 한도(corpus_save.rs와 같은 틀).
  - 엔진: `set_capture_options_for_test(capture_options()의 inner·top_text를 켠 것, ext_payload는 지금 상수)`. **잠금 검사는 켠 채**(조사와 다름).
  - 고르기: 기준의 Inner 단위에서 `lock_at(.., Text) == false`인 칸 문단(모든 깊이)을 문서마다 3개까지, 서로 다른 단위 먼저, 겹친 깊이(칸 길 2 이상)가 있으면 그것을 하나 넣는다. ②는 `top_text`로 열린 뿌리 하나.
  - 시나리오(칸 문단마다 새 엔진): Short(끝에 "가나"), Long(끝에 80자), Split(가운데), Delete(앞 두 글자, 2자 이상일 때), Join(칸 문단 번호 1 이상일 때 앞과), Replace(앞 두 글자 → "검사"), 그리고 ② Top(뿌리 [0]에 "가").
  - 한 시도: `apply` → (PART_LOCKED면 "고칠 때 막음"으로 세고 끝) → `export_for_save` → `merge`(시간 잼) → `verify_units` → `verify` → 병합본을 `DocEngine::open`으로 다시 열어 `text_walk` = 스냅숏 글. 병합본의 다른 스트림·zip 항목이 O와 같은지(새 항목 없음)도 본다.
  - 찍는 것(번호와 숫자만): 시나리오별 시도 / 고칠 때 막음 / 통과 / `MergeFailed`(why별) / `PageCount` / `Structure` / `Outside` / 안 열림 / 글 다름 / 다른 스트림 다름 / 패닉. 조사의 "대응 실패"(hwp 94, hwpx 105)에 해당하는 칸 문단이 이번에 몇이나 열렸는지(조사 방식의 단순 순번으로는 짝이 안 맞는데 `lock_at`이 연 것)도 센다.
  - **기준**(하나라도 어기면 실패): 안 열림 0, 글 다름 0, `Structure` 0, `Outside` 0, 다른 스트림 다름 0, 패닉 0, Short·Long·Replace·Top의 "고칠 때 막음" 0(골랐으면 열려 있어야 한다). `MergeFailed`·`PageCount`는 비율로 적고 막지 않는다.
- [ ] **Step 2: 측정 시험** — `lock_measure.rs`
  - `inner_ratios`: 문서마다 같은 R0'로 `capture_with`를 OFF와 inner+top_text(+지금 ③)로 두 번(`keep_r0_for_test`, `ModelShape::of`). 모형을 걸어 칸 글자 수(모든 깊이)와 고칠 수 없는 칸 글자(`lock_at(.., Text)`), 문단(모든 깊이) 잠김, 문서 모두/일부/보기만(`all_locked`), `inner_r0_bytes` 최댓값을 찍는다. 조사 2-2 표와 같은 꼴.
  - `first_edit_latency`: `BITGEUL_LATENCY_PICK=hwp:297,hwp:1043,hwp:144,hwpx:194,hwpx:1106,hwpx:0`과 testkit 120쪽에서 `capture`(OFF)와 `capture_with`(켬) 가운데 값.
- [ ] **Step 3: 조율자가 돌린다** — `cargo test --release -p bitgeul-core --all-features --test unlock_gate -- --ignored --nocapture`(조각으로), `--test lock_measure -- --ignored inner_ratios first_edit_latency`, 그리고 기존 `corpus_save`(켬 상태). 기준을 넘으면 `INNER_UNITS = true`로 커밋하고 `cargo test --workspace --all-features`, clippy, `pnpm -C ui check && pnpm -C ui test && pnpm -C ui e2e`를 다시 돌린다.
- [ ] **Step 4: 측정 문서** — `docs/dev/M3-측정.md`에 "잠긴 표 풀기 (M3a)" 절:

  | 형식 | 고칠 수 없는 칸 글자(전 → 후) | 문단(모든 깊이) 잠김(전 → 후) | 문서 모두/일부/보기만(전 → 후) | R0' 보관(최악 문서) |
  |---|---|---|---|---|

  | 형식 | 시나리오 | 시도 | 고칠 때 막음 | 통과 | 병합 거절(why) | 쪽 수 다름 | 저장 한 번 병합+검사(가운데) |
  |---|---|---|---|---|---|---|---|

  | 문서 | 쪽 | capture(끔) | capture_with(켬) | 늘어난 비율 |
  |---|---|---|---|---|

  조사 값(2-2, 3-2, 5)과 1%p 넘게 다르면 까닭을 적는다. ③ 자기 관문 결과와 켰는지, 캡션 시험 문서를 뺐다면 그 사실, 한컴에서 확인하지 못한 것(6-6)도 적는다.
- [ ] **Step 5: 커밋** `관문: 잠긴 표 풀기 표본 회귀와 측정`(+ 조율자 `핵심부: 단위 안 병합 켬`)

---

### Task 12: 한컴 확인 꾸러미, e2e, 문서

**Files:**
- Create: `examples/m3a_hancom.rs`, `Cargo.toml`(`[[example]] name = "m3a_hancom"`, testkit)
- Modify: `src/testkit.rs`(`write_e2e_fixtures`에 `edit-inner.hwp`·`edit-inner.hwpx` = `inner_hwp_fixture()`·`inner_hwpx_fixture()`, doc 주석 목록), `ui/e2e/edit.spec.ts`, `README.md`, `docs/기술문서.md`(156행 절에 단위 안 병합 한 문단)

**Interfaces:**
- Consumes: 전부. 꾸러미는 제품 길(`DocEngine::apply` → `export_for_save` → `merge` → `verify_units` → `verify`)로 만든다. **testkit 문서만** 쓴다(입력 인자 없음, 출력 폴더 하나).

- [ ] **Step 1: 꾸러미** — `cargo run -p bitgeul-core --features testkit --example m3a_hancom -- <out_dir>`. 형식마다(`hwp_`·`hwpx_` 앞붙이):
  - `A_orig` 원본(`inner_*_fixture`), `B_short` 칸1 끝에 "가나", `C_long` 칸1 끝에 80자(칸 높이 옛 값, 표 높이 + 변화량), `D_split` 칸1 가운데 나누기(LIST_HEADER 문단 수만 고침), `E_longtable_orig`·`F_longtable_long` 쪽을 넘는 표 원본과 끝 쪽 칸에 80자.
  - `읽어 보기.txt`: 파일마다 한 줄로 볼 것(조사 6-6 ①~④와 짝): "B: 표 테두리·칸 크기가 A와 같은가", "C: 표가 늘어난 글을 덮지 않고 아래 글과 겹치지 않는가(표 높이만 늘고 칸 높이는 옛 값)", "C·F: 여러 줄로 늘어난 칸을 제대로 그리는가", "B·C: 이웃 칸·표 아래 문단 줄 간격이 A와 같은가(줄 배치 이식)", "D: 나눈 칸의 두 문단 모양이 같은가, 열 때 오류가 없는가". 시험 문서를 머리만 다르게 만든 손잡이(hwp 칸 속성 비트 25, hwpx T3에서 고른 것)를 적고 "이 손잡이 자체를 한컴이 받아들이는지도 A에서 본다"를 적는다. ⑤(쪽 수 다름 표본 문서)는 남의 문서라 넣지 않았다고 적는다. 각 파일의 `verify` 결과(쪽 수)도 적는다.
- [ ] **Step 2: e2e** — `edit.spec.ts`의 잠긴 부분 절 뒤에:
```ts
// ---- 전에는 잠겼던 표(edit-inner.*: 문단 1 = 2×2 표, 칸 머리만 rhwp가 다르게 씀, 칸4만 참으로 잠김) ----
for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: a cell in a table that used to be locked takes text and saves`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-inner.${ext}`, `inner-${ext}`);
    await openForEdit(page, theme, path);
    await clickGlyph(page, '2');          // "칸2" 끝
    await page.keyboard.type('가');
    await expect.poll(async () => (await fileParas(request, path)).includes('칸2가')).toBe(true);
    await expect(pillState(page)).toHaveText('저장됨');
    // 다시 열면 고친 글이 있다(새 탭으로 같은 파일).
  });
  test(`${ext}: a truly locked cell still shows the locked notice`, async ({ page, request, theme }) => {
    // 칸4 클릭 → 'x' → notice == LOCKED, 파일 sha256 그대로, 알약 저장됨.
  });
}
```
- [ ] **Step 3: 문서** — README "지금 되는 것"의 자동 저장 줄을 `- 자동 저장. 고치지 않은 부분은 원본 그대로 두고 저장합니다. 표나 그림의 머리를 원본대로 다시 쓸 수 없는 문단에서도 표 칸의 글과 문단 글은 고칠 수 있고, 표의 머리는 원본 그대로 남깁니다. 그래도 원본대로 다시 쓸 수 없는 부분은 잠겨서 고쳐지지 않습니다.`로, "아직 안 되는 것"에 `글상자·머리말·각주 안의 글 고치기`를 더하고 측정 문서 줄에 `docs/dev/M3-측정.md`를 더한다. 기술문서 156행 절에 "표·개체를 품은 문단은 머리를 원본 그대로 두고 칸 문단만 바꾼다(허용 필드: 목록 문단 수, 표 높이, 줄 배치), 저장 뒤 구조·밖 바이트를 다시 본다" 한 문단.
- [ ] **Step 4:** `pnpm -C ui e2e edit`, `cargo test --workspace --all-features`, clippy, `pnpm -C ui check && pnpm -C ui test` 통과(조율자가 돌린다). 꾸러미는 조율자가 만들어 사용자에게 건넨다.
- [ ] **Step 5: 커밋** `잠긴 표 풀기: 한컴 확인 꾸러미, e2e 장면, 문서`
