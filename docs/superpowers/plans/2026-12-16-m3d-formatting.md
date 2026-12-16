# 빛글 M3d "글자·문단 모양과 스타일" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 고른 글과 문단에 글자 모양(글꼴·크기·굵게·기울임·밑줄·색·자간·장평)과 문단 모양(정렬·줄 간격·들여쓰기·여백·문단 간격·번호·글머리표·수준)을 입히고, 문서에 있는 스타일을 적용한다. 길은 셋이다. 단축키, 입력 막대의 `/` 명령 목록, 글을 고르면 뜨는 글자 맥락 도구. 본문과 표 칸 모두, hwp와 hwpx 모두 원본 보존 저장을 지킨다.

**Architecture:** 핵심부에 편집 명령 셋을 더한다(`FormatChars`·`FormatParas`·`ApplyStyle`). 범위 규칙은 `DeleteRange`와 같고, 묶음 하나로 실행되며, 되돌리기는 한 번이다. 되돌리기는 문단마다 글자 모양 구간(runs)·문단 모양 id·스타일 id를 보관해 되살린다(조사 C2 길). 잠긴 문단은 건너뛰고 수를 돌려준다. 지금 값은 두 질의로 묻는다. `doc_format`(범위의 값, 섞이면 null)과 `doc_catalog`(스타일·글꼴 후보·쓰인 색·번호·글머리표 유무)다. 저장은 세 가지를 더한다. (1) 내보내기 앞뒤로 쓰이지 않는 꼬리 모양을 잠시 잘라 둔다. (2) hwp는 스타일이 바뀐 단위의 줄 배치를 버린다. (3) hwpx는 머리(header.xml) **덧붙이기 병합**을 한다. 검증은 풀어 낸 모양 값과 참조 범위를 본다. 화면은 단축키 해석, 명령 목록 틀(`chrome/CommandList`)과 모양 명령 내용(`format/`), M3c 맥락 도구 틀 위의 글자 도구를 만든다.

**Tech Stack:** M3c와 같다. Rust 2021, rhwp `=0.9.2`, Svelte 5, TypeScript 5.9, Vitest, Playwright. 새 의존은 없다.

**Spec:** 근거는 아래와 같다.
- `docs/PRD.md` 178-180행(글자 모양·문단 모양·스타일 적용), 184행(새 스타일은 다음 판), 376행(맥락 도구), 403-410행(버튼을 줄이는 방법)
- `docs/기술문서.md` 156-168행(원본 보존 저장), 392-396행(단축키)
- 조사 `docs/dev/M3-조사-C-글자-문단-모양.md` 전부. 사실로 쓴다. "짐작"·"한컴에서 볼 것"은 이 계획의 시험이나 꾸러미로 확인한다.
- 스파이크 `docs/dev/probes/format_spike.rs`(`hx_delta`·`hx_augment`·`fix_prefixes`·`shape_diff`)
- 앞 계획 `2026-12-16-m3a-unlock-tables.md`·`2026-12-16-m3c-pictures.md`의 "규약". 이름을 그대로 쓴다.

**전제:** M3a와 M3c가 끝난 main 위에서 실행한다. 그래서 다음을 있는 것으로 본다.
- M3a: `lock_queries`·`Need::{Text,Whole}`·`unit_open`·`UnitLock::Inner`·`merge_unit`·`verify_units`
- M3c: 오류 코드 27개, `EditResult.picture`, `chrome/ContextTool.svelte`·`contextTool.ts`, `chrome/commands.ts`의 `parseCommand`, 모르는 명령 글귀
- 아래 Task가 M3a·M3c가 만진 파일(`engine/{mod,edit,history,journal,save}.rs`, `preserve/{hwp,hwpx,mod,verify}.rs`, `session/save.rs`, `testkit.rs`, `App.svelte`, `EditSurface.svelte`, `chrome/*`)을 고칠 때는 그 Task에 **"M3a·M3c 뒤의 모양을 다시 읽고 맞출 것"**이라고 적었다.
- 줄 번호는 main `ef6592c` 것이므로 함수 이름으로 찾는다.

## 계획을 쓰며 확인한 사실 (2026-12-16, main `ef6592c`와 rhwp 0.9.2 소스 읽기)

| 확인한 것 | 결과 |
|---|---|
| 글자 모양 입히기 | `apply_char_format_native(sec, para, start, end, json)`(document_core/commands/formatting.rs:1243). 칸은 `apply_char_format_in_cell_by_path(sec, parent, path:&[(usize,usize,usize)], start, end, json)`(:1535)다. JSON 키는 `bold`·`italic`·`underline`(bool), `fontSize`(i32 HU), `fontName`, `textColor`, `spacings`·`ratios`(언어 7칸)다(document_core/helpers.rs:343-420). 줄 다시 나누기는 크기·글꼴·자간·장평 등이 바뀔 때만 한다(formatting.rs:18 `char_shape_mods_affect_text_flow`). 굵게·기울임·밑줄·색은 다시 나누지 않는다. 끝에서 `rebuild_paragraph_deferred_in_batch`를 부른다(배치 안에서는 미룬다) |
| 문단 모양 입히기 | 본문은 `apply_para_format_native(sec, para, json)`(:1752), 칸은 `apply_para_format_in_cell_by_path(sec, parent, path, json)`(paragraph_format_path.rs:52)다. 키는 `alignment`(`left/right/center/justify/distribute/split`), `lineSpacing`+`lineSpacingType`(`Percent/Fixed/…`), `indent`·`marginLeft`·`marginRight`·`spacingBefore`·`spacingAfter`(i32 HU), `headType`(`None/Outline/Number/Bullet`), `paraLevel`, `numberingId`다(helpers.rs:620-690). 여백·들여쓰기·줄 간격·머리 종류는 다시 나누고, 정렬·문단 간격은 나누지 않는다 |
| 읽기 | 본문은 `get_char_properties_at_native` :275, `get_para_properties_at_native` :316이다. 칸은 `get_cell_char_properties_at_by_path` :1611, `get_cell_para_properties_at_by_path`(paragraph_format_path.rs:32)다 |
| 구간 보관 | `get_char_shape_runs_native` / `set_char_shape_runs_native`(formatting_runs.rs:54, :86), 칸 by_path 판(:72, :140). M2 `Undo::Unreplace`가 이미 이 길을 쓴다(engine/edit.rs:291, :680-705). 문단 모양 id는 `set_para_shape_id_native(sec, para, u16)` :1902와 `set_cell_para_shape_id_by_path` :110으로 되돌린다 |
| 스타일 적용 | `apply_style_native(sec, para, style_id)` :2441. 문단 스타일이면 `para.style_id = style_id as u8`(:2513)다. 끝에 **`rebuild_section`을 바로** 부르고(:2489, :2526), 배치 안에서도 미루지 않는다. 글자 스타일(`style_type == 1`)은 문단 글 **전체**에 글자 모양을 입힌다(:2472-2493). 칸 판 `apply_cell_style_native`(:2535)는 **한 단계 칸만** 받고 미뤄 다시 짠다(:2595). by_path 판은 없다 |
| 글꼴 넣기 | `fontName`은 `find_or_register_font_ids`(document_core/commands/html_import/inline_content.rs:478)로 언어 칸마다 찾거나 넣는다. 조사 C가 적은 경로 `document_core/html_import/…`는 틀렸다 |
| 번호·글머리표 | 새 모양을 만들지 않는다. 문단 모양 키 `headType`·`numberingId`·`paraLevel`로 문서에 있는 것을 가리킨다(helpers.rs:663-676, model/style.rs:363-377). testkit 문서에는 글머리표가 0개다(조사 C) |
| 묶음 실행 | `apply`는 한 배치(`begin_batch_native`/`end_batch_native`)로 돈다. 차례는 precheck → is_noop(할 일 없으면 기록 없이 답함) → `ensure_base` → `exec_one` → `history.record` → `after_change`다(engine/mod.rs). 다시 하기는 앞 명령을 **다시 실행**한다(engine/history.rs) |
| 줄 배치 버리기 | `EditedLineSeg{Keep,Strip,ClearBit31}`은 병합 전체에 하나다(preserve/mod.rs:179-193, hwp.rs:274·:289·:301). hwpx 병합은 Keep이 아니면 `Unsupported`다(hwpx.rs:1000). M3a `merge_unit`도 Keep만 받는다(M3a 계획 607행) |
| 스타일의 쪽 수 문제 | hwp는 스타일 52/78 ok, 13건이 `verify:PageCount`다. 까닭은 vpos 0 + bit31이고, 그 단위를 Strip하면 5/5가 맞았다. hwpx 스타일은 66 ok, 15 na로 쪽 수 문제가 없다(조사 C3) |
| hwpx 머리 | R1 header.xml이 R0'와 다르면 바로 `HeaderChanged`다(hwpx.rs:1010). 스파이크 덧붙이기 병합의 결과는 굵게 69/69, 크기 77/77, 색 79/79, 가운데 76/76, 줄 간격 81/81, 새 글꼴 70/81이다(11건은 "표 구성 다름"). rhwp가 새로 쓴 요소는 O의 기준 요소와 표현이 다르다. 예: shadeColor `none`→`#FFFFFFFF`, 밑줄·외곽 `3D`→NONE, paraPr textDir 빠짐(조사 C3 끝). 그래서 **O의 기준 요소를 복사해 바뀐 속성만 고친다** |
| 되돌린 뒤 남는 모양 | 되돌려도 DocInfo 모양 수는 줄지 않는다(글자 모양 7→8 등, 조사 C2). 그대로 저장하면 원본과 같은 바이트가 아니다 |
| 단축키 자리 | `keyAction`에서 Mod+1~9는 n번째 탭, Mod+0은 확대 기본이다(ui/src/lib/keys.ts). App.svelte:340-350도 그렇게 처리하고, 기술문서 394행도 Ctrl+1~9를 탭으로 정했다. Ctrl+B/I/U, Ctrl+Shift+글자, Alt+Shift+글자, Alt+글자, F6은 비어 있다. `editIntent`는 altKey면 null이다(edit/editKeys.ts) |
| 결과 모양 | `EditResult { doc_id, revision, caret, page_count, picture }`(M3c), 오류 코드 27개(M3c) |

## Global Constraints

- M1~M3c의 것을 그대로 지킨다.
  - rhwp `=0.9.2`
  - 화면 글·오류 문구는 한국어, 코드 이름은 영어
  - 네트워크 없음
  - 남의 표본을 저장소·꾸러미에 넣지 않는다. 시험 문서는 `testkit`으로 만들고, 표본은 `BITGEUL_CORPUS_DIR` 아래 번호로만 적는다.
  - 작업자는 `cargo fmt`·`cargo clean`을 돌리지 않는다. 의존을 더하지 않는다.
- 작업자는 자기 Files 밖 파일을 고치지 않는다. 표본 관문(`#[ignore]`)은 조율자가 돌린다.
- **문서에 있는 것만 쓴다.**
  - 새 스타일·새 글머리표 모양·새 번호 모양을 만들지 않는다.
  - 글꼴은 문서 `font_faces`에 있거나 고정 목록(아래)에 있는 이름만 받는다.
  - 목록 밖 이름은 `FONT_NOT_FOUND`다.
- **저장 때 거절될 것은 편집 때 막는다.** 아래 둘은 `doc_catalog`가 미리 알리고, 명령은 오류 코드로 거절한다. 기준은 모두 `PreserveBase`를 만들 때 계산해 둔다.
  - 글꼴을 바꿀 수 없는 문서(hwpx에서 글꼴을 바꾸면 fontface 구성이 바뀌어 저장이 거절될 문서): `fontAddable == false`, 글꼴 바꾸기는 문서에 있는 글꼴이든 없는 글꼴이든 모두 `FONT_NOT_ALLOWED`
  - 글머리표·번호 모양이 없는 문서: 명령은 `NO_BULLET`·`NO_NUMBERING`
- **받은 파일 보호**는 M2 그대로다. 저장 거절은 `SaveReason::MergeFailed`·`VerifyFailed`로 간다.
- **글자 스타일(`style_type == 1`)은 목록에 넣지 않는다.** rhwp가 문단 전체에 입혀 한컴과 다르기 때문이다(formatting.rs:2472-2493). id가 255를 넘는 스타일도 넣지 않는다(`as u8`).
- 넣지 않는 것:
  - 새 스타일, 새 글머리표·번호 모양
  - 취소선·위첨자 등 그 밖의 글자 속성, 탭, 문단 테두리·배경, 쪽 나눔
  - 모양 복사, 머리말·꼬리말·각주 안 모양, 대화 상자
  - Ctrl+숫자 스타일 단축키(아래 "다른 점" 1)
- 새 글귀는 "글귀" 표를 글자 그대로 쓴다. 화면 모양은 지금 입력 막대·M3c 맥락 도구와 같은 재질(테마 토큰)이다.
- 성능은 재서 `docs/dev/M3-측정.md`에 적고 막지 않는다. 목표는 testkit 120쪽 문서에서 200문단에 굵게·가운데·스타일을 입히는 데 1초 안이다.

## Review Focus

1. **선택이 문단 여럿에 걸침** — 글자 명령은 첫 문단 `start..끝`, 가운데 문단 전부, 끝 문단 `0..end`에 입힌다. 문단 명령은 걸친 문단 전부에 입힌다. 되돌리기는 한 번이다. → T2 `chars_over_three_paras_one_undo`, `paras_over_range_and_caret_only`.
2. **선택이 칸 경계에 걸침** — 화면은 M2 규칙대로 선택을 한 그릇 안으로 자른다. 핵심부는 그릇이 다른 범위를 `BAD_POSITION`으로 거절한다(`DeleteRange`와 같다). → T2 `cross_container_range_is_bad_position`; T14 `selection clamped to cell before format`.
3. **조합 중 Ctrl+B** — 조합을 먼저 확정하고(지금 확정 길) 그다음 굵게를 입힌다. 조합 글이 사라지거나 두 번 들어가지 않는다. → T14 `ctrl+b during composition commits then bolds`; e2e `ime then bold`.
4. **같은 값 다시 입힘** — 수정 번호와 되돌리기 기록이 늘지 않는다. → T2 `same_value_is_noop_no_revision`; T3 `same_style_is_noop`.
5. **모양 바꾼 뒤 나누기·합치기·지우기, 그리고 되돌리기 여러 번** — 모양이 글을 따라가고, 되돌리면 처음 runs·문단 모양 id·스타일 id와 바이트째 같다. → T2 `format_then_split_join_delete_undo_all`; T3 `style_then_split_then_undo_all`.
6. **되돌린 뒤 저장하면 원본과 같은 바이트** — 꼬리 모양을 잘라 내서 맞춘다(hwp·hwpx). → T5 `format_undo_save_equals_original_hwp`; T6 `format_undo_save_equals_original_hwpx`.
7. **문서 둘 번갈아** — 지금 값 저장소·다음 글 모양·명령 목록 후보가 문서마다 따로다. → T12 `catalog cache is per doc`; T15 `pending style dropped on tab switch`.
8. **아주 큰 범위** — 문서 전체 선택에 굵게(120쪽)를 입힌다. 시간을 재어 적고, 지금 값 묻기는 runs로 센다(글자마다 묻지 않는다). → T2 `bold_200_paras_timing`(측정); T4 `format_state_whole_doc_uses_runs`.
9. **섞인 값 켜고 끄기** — 범위 전체가 켜져 있을 때만 끄고, 섞이면 켠다. → T12 `toggle rule mixed turns on`; T2 `mixed_bold_then_bold_all_on`.
10. **서로게이트·결합 글자 가운데를 자르는 범위** — 핵심부는 오프셋을 UTF-16 단위로 받는다(M2와 같다). 범위 끝이 서로게이트 쌍 가운데면 `BAD_POSITION`이고, 결합 글자 가운데는 받는다(글자 모양은 글자 단위다). → T2 `range_splitting_surrogate_is_bad_position`, `range_inside_combining_sequence_ok`.
11. **잠긴 문단이 섞인 범위** — 열린 문단에만 입히고 `skipped`를 돌려준다. 모두 잠기면 `PART_LOCKED`이고 아무것도 바뀌지 않는다. → T2 `locked_mixed_skips_and_counts`, `all_locked_is_part_locked`.

---

## 모양 모형 (핵심부)

### 범위와 적용

- 범위 `start..end`는 `DeleteRange`와 같은 규칙이다(같은 그릇, `start ≤ end`, 칸은 `cell` 길). 걸친 문단은 `start.para..=end.para`(가장 안쪽 문단 번호)다.
- `FormatChars`는 문단마다 `[s, e)`를 정한다. 첫 문단은 `start.offset..len`, 끝 문단은 `0..end.offset`, 가운데는 전부다. 빈 구간(`s == e`)은 건너뛴다. 모든 구간이 비면 할 일이 없다(noop).
- 선택이 없을 때 화면은 `FormatChars`를 보내지 않는다. "다음 글 모양"으로 들고 있다가(T15), 글을 넣을 때 그 글 범위로 보낸다.
- `FormatParas`·`ApplyStyle`은 걸친 문단 전부에 입힌다. `start == end`(커서)면 그 문단 하나다.
- 본문은 `*_native`, 칸은 `*_by_path`를 쓴다. 칸 길은 `TextPos.cell`을 rhwp `(control, cell, para)` 튜플로 바꾼다(M3a `path_of`와 같다).
- `ApplyStyle`이 칸 길 2단계 이상이면 rhwp 길이 없다. 그 문단은 **건너뛰고 `skipped`에 센다**(잠김과 같은 취급, 글귀도 같다). 1단계 칸은 `apply_cell_style_native`를 쓴다.
- rhwp 호출 하나가 실패하면 그 명령 전체를 지금 M2 실패 되돌리기 길(묶음 실패 → 모형 복원)로 돌린다.

### 잠금

- 문단마다 묻는다. 글자·문단 명령은 그 문단 글 자리 `(TextPos{.., offset:0}, Need::Text)`로 묻는다(M3a 계획 64-70행: Inner 병합 규칙 3(나)가 문단 머리·글자 모양 구간을 통째로 가져온다).
- `ApplyStyle`은 스타일이 바뀐 단위의 줄 배치를 버려야 한다(hwp). Inner 단위 병합은 Keep만 받으므로, 최상위 문단 단위가 `unit_open`이 아니면(Inner·Locked) 잠김으로 본다. 칸 안 문단은 품은 최상위 문단으로 묻는다.
- `lock_queries`에 이 갈래를 더하되, 모양 명령은 **실패로 끝내지 않는다.** 잠긴 문단을 빼고 실행하고 그 수를 `EditResult.skipped`에 담는다. 열린 문단이 하나도 없으면 지금처럼 `part_locked(section, 첫 문단 원본 번호)`다.

### 되돌리기

| 명령 | 역연산(`Undo`) | 되돌리기 실행 | 다시 하기 |
|---|---|---|---|
| `FormatChars`·`FormatParas`·`ApplyStyle` | `Restyle { saves: Vec<ParaSave> }`. 실행 **전에** 고칠 문단마다 `ParaSave { at: TextPos(offset 0), runs: String(구간 JSON), para_shape: u16, style: u8 }`를 잡는다 | 거꾸로 차례로 `set_char_shape_runs*` → `set_*para_shape_id*` → 스타일 id는 모형을 직접 고친다(`core_mut` 문단 `style_id`). 바뀐 구역은 `rebuild_section` 한 번 | 앞 명령을 다시 실행한다(지금 history 규칙) |

- 기록 하나 = 명령 하나 = 되돌리기 한 번이다. 다른 명령과 한 `doc_edit`로 오면 지금처럼 묶음 하나다.
- **같은 값(noop)**: 실행 뒤 모든 `ParaSave`가 지금 값과 같으면(구간 JSON·문단 모양 id·스타일 id) 기록하지 않고 수정 번호를 올리지 않는다. 그 사이 rhwp가 모양을 덧붙였다면 꼬리 잘라 내기(저장)가 치운다. 이 판단은 `apply`의 is_noop 자리가 아니라 실행 뒤에 한다. `apply`에 `Executed::{Changed, Unchanged}`를 더한다.

### 지금 값 (`engine/format_state.rs`)

- 범위의 글자 값은 문단마다 `get_char_shape_runs*`로 구간의 모양 id 집합을 모으고, id마다 `CharShape`를 한 번 풀어 값으로 바꾼다. 값마다 모두 같으면 그 값, 다르면 null이다. 빈 범위(커서)는 커서 앞 글자(오프셋 0이면 그 글자)의 모양이다.
- 범위의 문단 값은 문단 모양 id 집합으로 같은 방법을 쓴다. 스타일은 id 집합이 하나면 그 id다.
- `first`(범위 첫 글자·첫 문단의 온전한 값)를 함께 준다. Alt+Shift+E/R처럼 지금 값에서 한 칸 옮기는 명령의 기준이 된다.
- `doc_catalog`는 수정 번호마다 한 번 계산해 엔진에 둔다.
  - 문단 스타일 목록(id, 이름 = `local_name`)
  - 글꼴 후보: 문서 한글 칸 `font_faces[0]` 이름 + 고정 목록, 겹침 없이
  - 쓰인 색: 본문 runs가 쓰는 글자 모양의 색, 많이 쓴 차례 최대 4개, 검정 제외
  - 글머리표·번호 모양 첫 id(없으면 null)
  - `fontAddable`

### 꼬리 모양 잘라 내기 (`preserve/shape_use.rs`)

- `ShapeUse { char_shapes: Vec<bool>, para_shapes: Vec<bool>, fonts: [Vec<bool>; 7], complete: bool }`를 모형 전체에서 센다.
  - 대상: 모든 문단(본문, 칸 재귀, 글상자, 머리말·꼬리말, 각주·미주, 캡션)의 글자 모양 구간·문단 모양 id
  - 대상: 스타일·번호·글머리표가 가리키는 모양, 쓰인 글자 모양이 가리키는 언어별 글꼴
  - 모르는 컨트롤을 만나면 `complete = false`다.
- `trim_tail(doc_info, use, o_counts)`: `complete`이면 O 개수보다 큰 id 가운데 **끝에서 이어져 쓰이지 않는 것만** 뗀다. 가운데 구멍은 두므로 번호가 바뀌지 않는다.
- `export_for_save`가 내보내기 바로 앞에서 떼고, 내보낸 뒤 **도로 붙인다**(`TrimGuard`). 되돌리기 기록이 그 id를 다시 쓸 수 있으므로 살아 있는 모형은 바꾸지 않는다. hwp·hwpx 모두 쓴다. `raw_stream` 더러움 표시는 떼기 전 상태로 되돌린다.

### 저장 모형

- **hwp** (T5)
  1. `merge_docinfo`: R0'↔R1 맞추기에서 **덧붙기만**인지 본다. 안 맞은 R1 레코드가 같은 태그 무리 끝에 끼인 것뿐이어야 한다. 예외는 `ID_MAPPINGS`(바뀜 허용)와 태그 16이다. 아니면 `HeaderChanged`다. 조사 C3의 굵게 2건(덧붙기만=false인데 통과)은 T5 Step 1이 까닭을 찾아 허용 규칙에 적는다.
  2. 스타일이 바뀐 단위는 줄 배치를 버린다. `restyled(o_unit, r_unit)`은 두 단위의 PARA_HEADER 스타일 id 열(최상위 + 칸 재귀, 문서 차례)이 다르면 참이다. 참인 Open 단위는 `opt.edited_lineseg` 대신 `Strip`을 쓴다. `PreserveOptions`에 `restyled_lineseg: EditedLineSeg`(기본 `Strip`)를 더한다. 새 단위(원본 없음)는 지금처럼 R1 그대로다.
  3. 꼬리 잘라 내기 덕분에 "되돌린 뒤 저장"은 O와 같은 바이트다.
- **hwpx** (T6, `preserve/hwpx_header.rs`)
  1. R1 header ≠ R0' header일 때 `augment(o, r0, r1, allow)`를 부른다. 지금은 여기서 바로 `HeaderChanged`다(hwpx.rs:1010).
     - 표마다(표 키 = 요소 이름, `fontface`는 `font#lang`) O·R0'의 id 열이 같아야 한다.
     - R0'→R1이 "같음" 또는 "끝에 덧붙기"여야 한다. 덧붙은 표가 `allow`에 있어야 한다.
     - 위를 어기면 `HeaderChanged`(까닭 문자열과 함께)다.
  2. 덧붙은 요소마다 R0' 같은 표에서 **가장 가까운 요소**(속성·자식 차이가 가장 적은 것, 같으면 작은 id)를 기준으로 고른다. O의 같은 id 요소를 복사하고, 기준→R1 사이 바뀐 속성(자식 요소 속성 포함, 같은 길)만 고치고 id를 새 것으로 둔다. 자식 구조가 다르면 `HeaderChanged`다.
  3. O 머리 글의 그 표 마지막 요소 바로 뒤에 끼운다. `itemCnt`(fontface는 `fontCnt`)를 올리고, 접두어는 O 것으로 맞춘다(스파이크 `fix_prefixes`). 나머지 바이트는 O 그대로다.
  4. R1 본문이 참조하지 않는 덧붙은 요소는 넣지 않는다. 넣지 않은 요소 뒤의 id가 쓰이면 `HeaderChanged`다(꼬리 잘라 내기 뒤에는 생기지 않아야 한다).
  5. 만든 O'를 출력 머리로 쓴다. 단위 병합의 `check_header_refs`·Inner 병합도 O' 기준으로 돈다.
  6. `allow`는 값이다. `pub const HEADER_APPEND_M3D: &[&str] = &["charPr", "paraPr", "font"]`. M3e가 `borderFill`을 더한다.
  7. `MergeReport.header_appended: Vec<(String, u32)>`(표, 개수)
- **편집 때 막기**: `PreserveBase`를 만들 때 hwpx면 `font_addable`을 정한다(hwp는 늘 참). T6이 확정한 조건: O·R0'의 fontface 언어 구성과 언어마다 글꼴 id 열이 같고, 일곱 언어가 다 있고, O fontface가 빈 꼴이 아니어야 참이다. 거짓이면 글꼴 바꾸기 전부를 `FONT_NOT_ALLOWED`로 막는다. 빈 언어 칸이 있으면 rhwp가 문서에 있는 글꼴 이름도 그 칸에 새로 넣어 R1에 fontface가 새로 생기고 머리 병합이 거절하기 때문이다.
- **검증** (T7)
  - 저장 스냅숏에 `format_walk(core)`를 담는다. 문단마다 글 차례로 다음을 적는다.
    - 구간마다 `글꼴(한글)|크기|굵게|기울임|밑줄|색|자간(한글)|장평(한글)`
    - 문단 `정렬|줄간격종류:값|들여쓰기|왼|오른|위|아래|머리종류:수준|스타일 이름`
  - 저장본을 다시 열어 같은 열인지 본다. 다르면 `VerifyFailure::Format { index }`다.
  - 모든 문단의 모양·스타일 id가 DocInfo 범위 안인지 본다. 아니면 `VerifyFailure::Refs`다.

### 단위

- 크기는 HWPUNIT(1pt = 100)이다. 화면·명령은 pt(소수 한 자리)이고, 바꿀 때 `Math.round(pt * 10) * 10`이다.
- 자간·장평·줄 간격(%)은 정수 %다. 줄 간격 고정은 HU다(`/줄간격 20pt` → `{kind:'fixed', value: 2000}`).
- 들여쓰기·여백·문단 간격은 화면 pt, 핵심부 HU다. rhwp `indent`는 음수가 내어쓰기다.
- 색은 `#rrggbb` 소문자다. rhwp `textColor`에 그대로 준다.
- 자간·장평은 7개 언어 칸에 같은 값을 넣고, 읽을 때는 한글 칸(0)을 본다.

| 값 | 범위 | 상수 |
|---|---|---|
| 크기 | 1~4096pt, 0.1pt 단위 | `SIZE_MIN_HU = 100`, `SIZE_MAX_HU = 409_600` |
| 자간 | −50~50% | `SPACING_MIN = -50`, `SPACING_MAX = 50` |
| 장평 | 50~200% | `RATIO_MIN = 50`, `RATIO_MAX = 200` |
| 줄 간격 % | 0~500% | `LINE_PCT_MAX = 500` |
| 줄 간격 고정 | 0~4096pt (이 계획이 정함) | `SIZE_MAX_HU` |
| 들여쓰기 | −200~200pt (이 계획이 정함) | `INDENT_MAX_HU = 20_000` |
| 왼·오른 여백, 문단 위·아래 | 0~200pt (이 계획이 정함) | `MARGIN_MAX_HU = 20_000` |
| 수준 | 1~7 (rhwp `paraLevel` 0~6) | `LEVEL_MAX = 7` |

### 정렬·줄 간격과 rhwp 값

| `Align` | rhwp `alignment` | 명령 | 단축키 |
|---|---|---|---|
| `Left` | `left` | `/왼쪽` | Ctrl+Shift+L |
| `Center` | `center` | `/가운데` | Ctrl+Shift+C |
| `Right` | `right` | `/오른쪽` | Ctrl+Shift+R |
| `Justify` | `justify` | `/양쪽` | Ctrl+Shift+M |
| `Distribute` | `distribute` | `/배분` | (한컴에서 확인할 것: Ctrl+Shift+T) |
| `Split` | `split` | `/나눔` | (한컴에서 확인할 것: Ctrl+Shift+V) |

- `LineSpacing::Percent(n)`은 `{"lineSpacing": n, "lineSpacingType": "Percent"}`다.
- `LineSpacing::Fixed(hu)`는 `{"lineSpacing": hu, "lineSpacingType": "Fixed"}`다.
- 읽을 때 `Minimum`·`SpaceOnly`는 `other`로 보이고(값 없음), 명령으로는 만들지 않는다.
- 배분·나눔이 저장에서 받아지는지는 T8 관문이 하나씩 센다. 안 되면 명령 목록에서 뺀다.

### 번호·글머리표

| 명령 | 지금 값(걸친 문단) | 보내는 `ParaProps.head` |
|---|---|---|
| `/글머리표` | 모두 `Bullet` | `HeadSet::Off` (`headType: "None"`) |
| `/글머리표` | 그 밖 | `HeadSet::Bullet(catalog.bullet)` (`headType: "Bullet"`, `numberingId: id`) |
| `/번호` | 모두 `Number` | `HeadSet::Off` |
| `/번호` | 그 밖 | `HeadSet::Number(catalog.numbering)` |
| `/수준 n` | — | `HeadSet::Level(n-1)` (`paraLevel`). 머리가 없는 문단은 건너뛰되 `skipped`에 세지 않는다 |

- `numberingId`가 글머리표 id인지, 1부터인지는 T3 Step 1의 길 찾기 시험이 정한다. testkit은 모형에 `Bullet`·`Numbering`을 하나씩 직접 넣어 만든다. 시험 결과대로 이 표를 고친다.
- 카탈로그 id가 null이면 `NO_BULLET`·`NO_NUMBERING`이다.

## 명령 규약 (같이 일하는 작업자는 이 절만 보고 맞춘다)

### 명령 표

| 이름 | 길 | 인자 | 결과 | 오류 code |
|---|---|---|---|---|
| `doc_edit` | `dispatch` | M3c 그대로 + 모양 명령 셋(다른 명령과 섞일 수 있다) | `EditResult`(+`skipped`) | M3c 그대로 + `FONT_NOT_FOUND`, `FONT_NOT_ALLOWED`, `NO_BULLET`, `NO_NUMBERING`, `STYLE_NOT_FOUND`. 값 범위 밖·빈 props는 `BAD_ARGS` |
| `doc_format` | `dispatch` | `{ docId, start: TextPos, end: TextPos }` | `FormatState` | `UNKNOWN_DOC`, `NOT_READY`, `BAD_POSITION`, `ENGINE_PANIC` |
| `doc_catalog` | `dispatch` | `{ docId }` | `DocCatalog` | `UNKNOWN_DOC`, `NOT_READY`, `ENGINE_PANIC` |

새 오류 코드는 다섯이다(`ErrorCode::ALL` 32개, 계약 파일 갱신). 보기 전용 문서에서 `doc_format`·`doc_catalog`는 답하고(값 보기), `doc_edit`는 지금처럼 `NOT_EDITABLE`이다.

### Rust 타입 (`crates/bitgeul-core/src/protocol.rs`, camelCase)

```rust
pub const SIZE_MIN_HU: u32 = 100;
pub const SIZE_MAX_HU: u32 = 409_600;
pub const SPACING_MIN: i32 = -50;
pub const SPACING_MAX: i32 = 50;
pub const RATIO_MIN: u32 = 50;
pub const RATIO_MAX: u32 = 200;
pub const LINE_PCT_MAX: u32 = 500;
pub const INDENT_MAX_HU: i32 = 20_000;
pub const MARGIN_MAX_HU: i32 = 20_000;
pub const LEVEL_MAX: u8 = 7;
pub const USED_COLORS_MAX: usize = 4;
pub const FIXED_FONTS: [&str; 10] = ["함초롬바탕", "함초롬돋움", "맑은 고딕", "바탕", "돋움", "굴림", "궁서", "휴먼명조", "HY헤드라인M", "HY견고딕"];

/// 바꿀 값만 Some. 모두 None이면 BAD_ARGS.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharProps {
    pub font: Option<String>, pub size: Option<u32>, pub bold: Option<bool>, pub italic: Option<bool>,
    pub underline: Option<bool>, pub color: Option<String>, pub spacing: Option<i32>, pub ratio: Option<u32>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Align { Left, Center, Right, Justify, Distribute, Split }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum LineSpacing { Percent(u32), Fixed(u32) }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum HeadSet { Off, Bullet(u16), Number(u16), Level(u8) }
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParaProps {
    pub align: Option<Align>, pub line_spacing: Option<LineSpacing>, pub indent: Option<i32>,
    pub margin_left: Option<i32>, pub margin_right: Option<i32>,
    pub space_before: Option<i32>, pub space_after: Option<i32>, pub head: Option<HeadSet>,
}

// EditCmd에 셋을 더한다
#[serde(rename_all = "camelCase")] FormatChars { start: TextPos, end: TextPos, props: CharProps },
#[serde(rename_all = "camelCase")] FormatParas { start: TextPos, end: TextPos, props: ParaProps },
#[serde(rename_all = "camelCase")] ApplyStyle { start: TextPos, end: TextPos, style: u32 },

// EditResult에 하나를 더한다(늘 키가 있다)
pub skipped: u32,

/// 섞이면 None(JSON null).
pub struct CharMix { pub font: Option<String>, pub size: Option<u32>, pub bold: Option<bool>, pub italic: Option<bool>,
    pub underline: Option<bool>, pub color: Option<String>, pub spacing: Option<i32>, pub ratio: Option<u32> }
pub struct CharVals { pub font: String, pub size: u32, pub bold: bool, pub italic: bool,
    pub underline: bool, pub color: String, pub spacing: i32, pub ratio: u32 }
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum LineSpacingVal { Percent(u32), Fixed(u32), Other }
#[serde(rename_all = "camelCase")]
pub enum HeadKind { None, Bullet, Number, Outline }
pub struct ParaMix { pub align: Option<Align>, pub line_spacing: Option<LineSpacingVal>, pub indent: Option<i32>,
    pub margin_left: Option<i32>, pub margin_right: Option<i32>, pub space_before: Option<i32>, pub space_after: Option<i32>,
    pub head: Option<HeadKind>, pub level: Option<u8> }
pub struct ParaVals { /* ParaMix와 같은 이름, Option 없음 */ }
pub struct FormatState {
    pub doc_id: DocId, pub revision: u64,
    pub chars: CharMix, pub chars_first: CharVals,
    pub paras: ParaMix, pub paras_first: ParaVals,
    pub style: Option<u32>,
    /// 범위의 문단이 모두 잠김(또는 보기 전용).
    pub locked: bool,
}
pub struct StyleItem { pub id: u32, pub name: String }
pub struct DocCatalog {
    pub doc_id: DocId, pub revision: u64,
    pub styles: Vec<StyleItem>, pub fonts: Vec<String>, pub colors: Vec<String>,
    pub bullet: Option<u16>, pub numbering: Option<u16>, pub font_addable: bool,
}
pub struct FormatArgs { pub doc_id: DocId, pub start: TextPos, pub end: TextPos }   // Deserialize
pub struct CatalogArgs { pub doc_id: DocId }                                        // Deserialize

// 오류 문구(CmdError::new)
ErrorCode::FontNotFound => "그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.",
ErrorCode::FontNotAllowed => "이 문서에서는 글꼴을 바꿀 수 없습니다. 글꼴을 바꾸면 원본 서식대로 저장할 수 없기 때문입니다.",
ErrorCode::NoBullet => "이 문서에는 글머리표 모양이 없습니다.",
ErrorCode::NoNumbering => "이 문서에는 번호 모양이 없습니다.",
ErrorCode::StyleNotFound => "그런 스타일이 없습니다. 목록에서 골라 주세요.",
```

엔진·저장 쪽(T2~T7이 만든다):

```rust
// engine
pub(crate) struct ParaSave { pub at: TextPos, pub runs: String, pub para_shape: u16, pub style: u8 }
pub(crate) enum Undo { /* M2·M3c 것 + */ Restyle { saves: Vec<ParaSave> } }
pub(crate) enum Executed { Changed, Unchanged }
pub(crate) fn check_char_props(p: &CharProps) -> Result<(), ErrorCode>;   // engine::format, 범위·빈 props → BadArgs
pub(crate) fn check_para_props(p: &ParaProps) -> Result<(), ErrorCode>;
impl DocEngine {
    pub fn format_state(&mut self, start: &TextPos, end: &TextPos) -> Result<FormatState, EngineError>;
    pub fn catalog(&mut self) -> Result<DocCatalog, EngineError>;   // 수정 번호마다 한 번 계산
}
// session
impl DocManager {
    pub fn format_state(&self, id: &str, start: TextPos, end: TextPos) -> Result<FormatState, ErrorCode>;
    pub fn catalog(&self, id: &str) -> Result<DocCatalog, ErrorCode>;
}
// preserve
pub struct ShapeUse { pub char_shapes: Vec<bool>, pub para_shapes: Vec<bool>, pub fonts: [Vec<bool>; 7], pub complete: bool }
pub fn shape_use(core: &DocumentCore) -> ShapeUse;
pub struct OCounts { pub char_shapes: usize, pub para_shapes: usize, pub fonts: [usize; 7] }   // PreserveBase에 담는다
pub(crate) struct TrimGuard<'a> { /* Drop에서 도로 붙인다 */ }
pub(crate) fn trim_tail<'a>(core: &'a mut DocumentCore, o: &OCounts) -> TrimGuard<'a>;
pub struct PreserveBase { /* + */ pub o_counts: OCounts, pub font_addable: bool }
pub struct PreserveOptions { /* + */ pub restyled_lineseg: EditedLineSeg }
pub const HEADER_APPEND_M3D: &[&str] = &["charPr", "paraPr", "font"];
pub fn augment_header(o: &[u8], r0: &[u8], r1: &[u8], allow: &[&str]) -> Result<Vec<u8>, PreserveError>; // preserve::hwpx_header
pub struct MergeReport { /* + */ pub header_appended: Vec<(String, u32)> }
pub fn format_walk(core: &DocumentCore) -> Vec<String>;
pub enum VerifyFailure { /* + */ Format { index: usize }, Refs }
pub struct SaveSnapshot { /* + */ pub shapes: Vec<String> }
```

### TypeScript 타입 (`ui/src/lib/protocol.ts`, Rust와 한 글자도 다르지 않게)

```ts
export const SIZE_MIN_HU = 100, SIZE_MAX_HU = 409_600, SPACING_MIN = -50, SPACING_MAX = 50,
  RATIO_MIN = 50, RATIO_MAX = 200, LINE_PCT_MAX = 500, INDENT_MAX_HU = 20_000, MARGIN_MAX_HU = 20_000, LEVEL_MAX = 7;
export const FIXED_FONTS = ['함초롬바탕', '함초롬돋움', '맑은 고딕', '바탕', '돋움', '굴림', '궁서', '휴먼명조', 'HY헤드라인M', 'HY견고딕'] as const;
export interface CharProps { font?: string | null; size?: number | null; bold?: boolean | null; italic?: boolean | null;
  underline?: boolean | null; color?: string | null; spacing?: number | null; ratio?: number | null }
export type Align = 'left' | 'center' | 'right' | 'justify' | 'distribute' | 'split';
export type LineSpacing = { kind: 'percent'; value: number } | { kind: 'fixed'; value: number };
export type HeadSet = { kind: 'off' } | { kind: 'bullet'; value: number } | { kind: 'number'; value: number } | { kind: 'level'; value: number };
export interface ParaProps { align?: Align | null; lineSpacing?: LineSpacing | null; indent?: number | null;
  marginLeft?: number | null; marginRight?: number | null; spaceBefore?: number | null; spaceAfter?: number | null; head?: HeadSet | null }
export type EditCmd = /* M3c 것 */
  | { kind: 'FormatChars'; start: TextPos; end: TextPos; props: CharProps }
  | { kind: 'FormatParas'; start: TextPos; end: TextPos; props: ParaProps }
  | { kind: 'ApplyStyle'; start: TextPos; end: TextPos; style: number };
export interface EditResult { /* M3c 것 + */ skipped: number }
export type LineSpacingVal = LineSpacing | { kind: 'other' };
export type HeadKind = 'none' | 'bullet' | 'number' | 'outline';
export interface CharVals { font: string; size: number; bold: boolean; italic: boolean; underline: boolean; color: string; spacing: number; ratio: number }
export type CharMix = { [K in keyof CharVals]: CharVals[K] | null };
export interface ParaVals { align: Align; lineSpacing: LineSpacingVal; indent: number; marginLeft: number; marginRight: number;
  spaceBefore: number; spaceAfter: number; head: HeadKind; level: number }
export type ParaMix = { [K in keyof ParaVals]: ParaVals[K] | null };
export interface FormatState { docId: DocId; revision: number; chars: CharMix; charsFirst: CharVals;
  paras: ParaMix; parasFirst: ParaVals; style: number | null; locked: boolean }
export interface DocCatalog { docId: DocId; revision: number; styles: { id: number; name: string }[]; fonts: string[];
  colors: string[]; bullet: number | null; numbering: number | null; fontAddable: boolean }
export interface Backend { /* M3c 것 + */
  docFormat(docId: DocId, start: TextPos, end: TextPos): Promise<FormatState>;
  docCatalog(docId: DocId): Promise<DocCatalog>;
}
// 가드: isFormatState, isDocCatalog. isEditCmd·isEditResult가 새 모양을 받는다.
```

대표 JSON은 `tests/contract/`에 둔다. `format_state.json`·`doc_catalog.json`은 새로 만들고, `edit_cmds.json`·`edit_result.json`·`error_codes.json`은 갱신한다.

```json
{"kind":"FormatParas","start":{"section":0,"para":2,"offset":0,"cell":[]},"end":{"section":0,"para":4,"offset":3,"cell":[]},
 "props":{"align":"center","lineSpacing":{"kind":"fixed","value":2000},"head":{"kind":"bullet","value":1}}}
{"docId":"d1","revision":7,"chars":{"font":"함초롬바탕","size":1000,"bold":null,"italic":false,"underline":false,"color":"#000000","spacing":0,"ratio":100},
 "charsFirst":{"font":"함초롬바탕","size":1000,"bold":true,"italic":false,"underline":false,"color":"#000000","spacing":0,"ratio":100},
 "paras":{"align":"justify","lineSpacing":{"kind":"percent","value":160},"indent":0,"marginLeft":0,"marginRight":0,"spaceBefore":0,"spaceAfter":0,"head":"none","level":0},
 "parasFirst":{"align":"justify","lineSpacing":{"kind":"percent","value":160},"indent":0,"marginLeft":0,"marginRight":0,"spaceBefore":0,"spaceAfter":0,"head":"none","level":0},
 "style":0,"locked":false}
```

### 단축키 표 (`ui/src/lib/format/shortcuts.ts`)

Win/Linux는 Ctrl·Alt이고, mac은 Ctrl 자리에 Cmd, Alt 자리에 Option이다. Alt/Option+Shift 조합과 Alt+글자는 **`event.code`로만** 가린다. mac Option은 `key`를 다른 글자로 바꾸기 때문이다. Ctrl/Cmd 조합은 `keys.ts`의 `shortcutLetter`(key가 ASCII면 key, 아니면 code)를 쓴다. 모두 `preventDefault`한다(mac Option 글자가 편집면에 들어가지 않게, 브라우저 Ctrl+U·Ctrl+Shift+R 막기). 아래 한컴 대응은 모두 "한컴에서 확인할 것"이다(조사 C 단축키 표, 기억에 기댄 것).

| 동작 | Win/Linux | mac | 가림 | `FormatAction` |
|---|---|---|---|---|
| 굵게 | Ctrl+B, Alt+Shift+B | Cmd+B, Option+Shift+B | `b` / `KeyB` | `{t:'toggle', key:'bold'}` |
| 기울임 | Ctrl+I, Alt+Shift+I | Cmd+I, Option+Shift+I | `i` / `KeyI` | `{t:'toggle', key:'italic'}` |
| 밑줄 | Ctrl+U, Alt+Shift+U | Cmd+U, Option+Shift+U | `u` / `KeyU` | `{t:'toggle', key:'underline'}` |
| 크기 크게 / 작게 (1pt) | Alt+Shift+E / Alt+Shift+R | Option+Shift+E / R | `KeyE` / `KeyR` | `{t:'step', key:'size', by:+100 / -100}` |
| 자간 넓게 / 좁게 (1%p) | Alt+Shift+W / Alt+Shift+N | Option+Shift+W / N | `KeyW` / `KeyN` | `{t:'step', key:'spacing', by:+1 / -1}` |
| 장평 넓게 / 좁게 (1%p) | Alt+Shift+K / Alt+Shift+J | Option+Shift+K / J | `KeyK` / `KeyJ` | `{t:'step', key:'ratio', by:+1 / -1}` |
| 줄 간격 늘리기 / 줄이기 (10%p, 고정이면 1pt) | Alt+Shift+Z / Alt+Shift+A | Option+Shift+Z / A | `KeyZ` / `KeyA` | `{t:'step', key:'line', by:+1 / -1}` |
| 왼쪽·가운데·오른쪽·양쪽 | Ctrl+Shift+L/C/R/M | Cmd+Shift+L/C/R/M | code | `{t:'align', value}` |
| 글자 도구로 들어가기 | Alt+L | Option+L | `KeyL` | `{t:'tool'}` |
| 문단 명령 목록 | Alt+T | Option+T | `KeyT` | `{t:'bar', text:'/'}`(문단 명령만 거른 목록) |
| 스타일 | F6 | F6 | `F6` | `{t:'bar', text:'/스타일 '}` |

- 단계 명령(`step`)은 `FormatState.charsFirst`·`parasFirst`에서 한 칸 옮긴 값을 범위 전체에 입힌다. 범위를 벗어나면 끝값에서 멈추고 알리지 않는다.
- Ctrl+숫자 스타일 단축키는 넣지 않는다. Ctrl/Cmd+1~9는 탭 바꾸기, Ctrl/Cmd+0은 확대 기본으로 이미 쓰인다(keys.ts, App.svelte:340-350, 기술문서 394행). 기술문서 396행("한컴 Ctrl+숫자와 겹치면 한컴 쪽을 두고 이쪽을 바꾼다")과 부딪히므로 사용자가 정할 물음으로 남긴다. 기술문서 단축키 절에 적는다.
- 편집면에 초점이 있고 편집 가능 문서일 때만 듣는다. 보기 전용이면 지금 보기 전용 알림을 띄운다. 입력 막대·맥락 도구 안에서는 듣지 않는다.

### 명령 표 (`ui/src/lib/format/formatCmds.ts`)

| 명령 | 인자 안내 | 단축키 표시 | 지금 값 | 만드는 `EditCmd` |
|---|---|---|---|---|
| `/굵게` `/기울임` `/밑줄` | — | Ctrl+B 등 | `켬`/`끔`/`여러 값` | `FormatChars{bold: 켜고 끄기 규칙}` |
| `/크기` | `1~4096pt` | Alt+Shift+E·R | `12pt` | `FormatChars{size}` |
| `/글꼴` | `이름` (후보 목록) | — | 이름 | `FormatChars{font}` |
| `/색` | `이름 또는 #rrggbb` (후보 목록) | — | `빨강` 또는 `#c00000` | `FormatChars{color}` |
| `/자간` | `−50~50%` | Alt+Shift+W·N | `0%` | `FormatChars{spacing}` |
| `/장평` | `50~200%` | Alt+Shift+K·J | `100%` | `FormatChars{ratio}` |
| `/왼쪽` `/가운데` `/오른쪽` `/양쪽` `/배분` `/나눔` | — | Ctrl+Shift+L 등 | 고른 정렬이면 `켬` | `FormatParas{align}` |
| `/줄간격` | `0~500%` 또는 `20pt` | Alt+Shift+Z·A | `160%` | `FormatParas{lineSpacing}` |
| `/들여쓰기` | `pt, 음수는 내어쓰기` | — | `10pt` | `FormatParas{indent}` |
| `/왼여백` `/오른여백` `/문단위` `/문단아래` | `0~200pt` | — | `0pt` | `FormatParas{marginLeft…}` |
| `/글머리표` `/번호` | — | — | `켬`/`끔` | `FormatParas{head}`("번호·글머리표" 표) |
| `/수준` | `1~7` | — | `2` | `FormatParas{head: level}` |
| `/스타일` | `이름` (후보 목록) | F6 | 스타일 이름 | `ApplyStyle{style}` |

- 켜고 끄기 규칙: 범위 전체가 켜져 있으면(`chars.bold === true`) 끄고, 아니면(`false`·`null`) 켠다.
- 색 이름은 `검정 #000000`, `빨강 #ff0000`, `파랑 #0000ff`, `초록 #008000`, `회색 #808080`, `흰색 #ffffff`이다. `#rgb`는 받지 않는다.
- 인자를 풀 때 공백은 앞뒤만 지우고, 글꼴·스타일 이름은 가운데 공백을 지킨다(`/글꼴 맑은 고딕`). 이름은 정확히 같은 것을 먼저 찾고, 없으면 대소문자·공백을 무시하고 하나만 맞을 때 받는다.
- 명령 목록 한 줄은 `이름 · 인자 안내 · 단축키 · 지금 값`이다. `/글꼴 `·`/스타일 `·`/색 `까지 치면 목록이 후보로 바뀐다(카탈로그). Enter는 고른 후보로 실행한다.

### 글귀 (화면부 `ui/src/lib/format/formatText.ts`, 핵심부 문구는 위 `CmdError`와 글자 그대로)

| 쓰는 곳 | 글 |
|---|---|
| 크기 범위 밖 | `크기는 1pt부터 4096pt까지 넣을 수 있습니다.` |
| 자간 범위 밖 | `자간은 -50%부터 50%까지 넣을 수 있습니다.` |
| 장평 범위 밖 | `장평은 50%부터 200%까지 넣을 수 있습니다.` |
| 줄 간격 범위 밖 | `줄 간격은 0%부터 500%까지 넣을 수 있습니다.` |
| 들여쓰기 범위 밖 | `들여쓰기는 -200pt부터 200pt까지 넣을 수 있습니다.` |
| 여백·문단 간격 범위 밖 | `{왼쪽 여백·오른쪽 여백·문단 위 간격·문단 아래 간격}은 0pt부터 200pt까지 넣을 수 있습니다.` |
| 수준 범위 밖 | `수준은 1부터 7까지 넣을 수 있습니다.` |
| 색을 못 읽음 | `색은 이름(검정·빨강·파랑·초록·회색·흰색)이나 #rrggbb로 넣을 수 있습니다.` |
| 글꼴 없음 / 못 넣음 / 글머리표 / 번호 / 스타일 | 위 핵심부 문구 그대로 |
| 일부 잠김 | `잠긴 문단 {N}개는 그대로 두었습니다.` |
| 모두 잠김 | 기존 `PART_LOCKED` 문구 |
| 모르는 명령 | M3c `아직 없는 명령입니다: /{이름}` |
| 읽어 주기(aria-live) | `굵게 켬`, `굵게 끔`, `기울임 켬`…, `가운데 정렬`, `크기 12pt`, `스타일 본문` |
| 명령 목록 이름(aria-label) | `명령 목록` |
| 섞인 값 | `여러 값` |
| 글자 도구 이름 | `글자 도구` |
| 글자 도구 항목 | `굵게`, `기울임`, `밑줄`, `작게`, `크게`, `색`, 견본 이름(`검정`…, 문서 색은 `#rrggbb`), `돌아가기` |
| 막대 placeholder | `명령을 적으세요 (/굵게 /크기 /스타일 /그림 …)` |

## 화면 모형

- **지금 값** (`format/formatSession.svelte.ts`, 탭마다)
  - 선택(앵커·포커스)이나 편집 세션 수정 번호가 바뀌면 150ms 뒤 `doc_format` 하나를 묻는다. 묻는 사이 또 바뀌면 앞 답은 버린다(수정 번호와 범위로 맞춘다).
  - `doc_catalog`는 수정 번호가 바뀌었고 명령 목록·글자 도구가 그것을 쓸 때만 묻는다.
- **명령 목록** (`chrome/CommandList.svelte` + `chrome/commandList.ts`)
  - 틀은 걸러 내기·고른 줄·↑↓·Home/End·Enter·Esc·`role="listbox"`·`aria-activedescendant`·자리 잡기(막대 위, 높이 최대 8줄 + 스크롤)·테마 토큰이다.
  - 내용은 항목 배열(`CommandItem { id, name, hint, keys, value, disabled? }`)로 받는다.
  - 입력 막대가 명령 방식(`/`)일 때 뜨고, 초점은 막대 입력칸에 남는다.
  - 걸러 내기는 이름 앞부분 맞춤이 먼저이고, 다음이 가운데 포함이다. 초성 맞춤은 하지 않는다.
- **글자 도구** (`format/charTools.ts` 내용 + M3c `ContextTool` 틀)
  - 항목은 `굵게`·`기울임`·`밑줄`(눌림 = `aria-pressed`, 섞이면 `mixed`), `작게`, 지금 크기(꺼진 항목, 섞이면 `여러 값`), `크게`, `색`이다.
  - `색`을 누르면 둘째 줄(`ContextTool`의 `sub` 줄)이 열린다. 견본은 검정·빨강·파랑·초록 + 카탈로그 쓰인 색 최대 4개(겹침 없음) + `돌아가기`다.
  - 띄우는 때: 편집 가능 문서에서 선택이 생기고, 마우스를 뗐거나 글쇠 선택이 0.3초 멈췄을 때. `FormatState.locked`면 띄우지 않는다.
  - 숨기는 때: 끄는 중, 치는 중, 선택이 없어짐, 스크롤로 닻이 화면 밖으로 나감.
  - 초점을 가져가지 않는다(`keepFocus`). 누르기는 `pointerdown`에서 기본 동작을 막아 편집면 초점과 선택을 지킨다. Alt+L로 들어가고 Esc로 나와 편집면으로 돌아간다.
- **`ContextTool` 틀 넓히기**(최소, T13)
  - `ToolItem`에 `swatch?: string`(견본 색), `mixed?: boolean`(`aria-pressed="mixed"`)을 더한다.
  - props에 `sub?: ToolItem[]`(둘째 줄, ↓/↑로 오간다), `keepFocus?: boolean`을 더한다.
  - 그림 도구 시험은 그대로 통과해야 한다.
- **다음 글 모양** (T15, 떼어 낼 수 있음)
  - 선택이 없을 때 글자 명령(단축키·목록·도구)은 `pending: CharProps`에 겹쳐 쌓고, `굵게 켬` 등을 읽어 준다.
  - 다음에 글을 넣는 의도(`type`, 조합 확정)는 `[...erase, InsertText{at,text}, FormatChars{start: at, end: at+len, props: pending}]` 하나로 보낸다. 묶음 하나, 되돌리기 한 번이다.
  - 우리가 친 글로 커서가 옮겨 가는 동안 `pending`은 남는다. 다른 커서 이동·클릭·선택·문서 바꾸기·되돌리기면 풀린다.
  - 핵심부 `history.rs`의 이어 친 글 묶기(`all_inserts`)는 "`InsertText` + 그 글만 덮는 `FormatChars`"도 이어 친 글로 본다.
  - 조합 중인 글은 임시 글이라 모양 없이 보인다(한계로 적는다).
- **잇기** (T14)
  - App `onkeydown`: 조합 중이면 모양 단축키가 지금 조합을 확정하는 길(`imeMachine` 확정 → 편집 세션 `commit`)을 먼저 부르고, 그다음 실행한다.
  - 입력 막대 `onsubmit`은 `parseCommand` → 모양 명령이면 실행하고, 막대를 비우고 편집면으로 초점을 돌린다.
  - 결과 `skipped > 0`이면 `잠긴 문단 N개는 그대로 두었습니다.`를 알린다.

## 파일 구조

```
crates/bitgeul-core/
  Cargo.toml                    [[test]] format_edit·format_style·format_state·format_save_hwp·format_save_hwpx·format_verify, [[test]] format_gate, [[example]] m3d_hancom (T1·T8·T16)
  src/protocol.rs               타입·상수·오류 코드·문구 (T1)
  src/engine/format.rs          명령 검사·실행·Restyle 보관·되살리기·잠금 건너뛰기 (T1 자리, T2)
  src/engine/style.rs           스타일·번호·글머리표 (T3)
  src/engine/format_state.rs    doc_format·doc_catalog (T4)
  src/engine/{mod,edit,history,cell}.rs   모양 갈래, Executed, Undo::Restyle, skipped (T1 자리, T2), all_inserts 넓히기 (T15)
  src/engine/save.rs            TrimGuard 부르기 (T5), SaveSnapshot.shapes (T7)
  src/session/{mod,worker}.rs, src/commands.rs   doc_format·doc_catalog (T4)
  src/preserve/shape_use.rs     ShapeUse·trim_tail·OCounts (T5)
  src/preserve/hwp.rs           덧붙기만 검사, restyled 단위 Strip (T5)
  src/preserve/hwpx_header.rs   augment_header (T6)
  src/preserve/hwpx.rs          augment 부르기, O' 기준 참조 검사, font_addable (T6)
  src/preserve/{mod,verify}.rs  OCounts·font_addable·restyled_lineseg·header_appended (T5·T6), format_walk·VerifyFailure (T7)
  src/session/save.rs           모양 검증 부르기 (T7)
  src/testkit.rs                format_fixture(hwpx)·글머리표/번호 넣기 (T2), 꾸러미용 (T16)
  tests/format_*.rs, tests/format_gate.rs(#[ignore]), tests/contract/*.json
  examples/m3d_hancom.rs (T16)
ui/src/lib/
  protocol.ts(+test) backend.ts backend.fake.ts(자리)               (T1)
  backend.fake.ts(+test)                                              가짜 모양 모형 (T9)
  format/shortcuts.ts(+test) keys.ts(+test)                           (T10)
  chrome/CommandList.svelte(+test) chrome/commandList.ts(+test)       (T11)
  format/formatText.ts(+test) format/units.ts(+test) format/formatCmds.ts(+test) format/formatSession.svelte.ts(+test) chrome/commands.ts(+test)   (T12)
  format/charTools.ts(+test) chrome/ContextTool.svelte(+test) chrome/contextTool.ts(+test) format/CharTool.svelte(+test)   (T13)
  App.svelte chrome/InputBar.svelte chrome/inputMode.ts edit/EditSurface.svelte edit/editor.svelte.ts(+test)   (T14)
  edit/intentQueue.ts(+test) format/pending.ts(+test)                (T15)
ui/e2e/format.spec.ts ui/e2e/fixtures.ts  docs/dev/M3-측정.md  README.md  docs/기술문서.md   (T8·T16)
```

## 작업 묶음과 순서

| 줄기 | 순서 (권장 모델) | 같이 돌릴 수 있는 것 |
|---|---|---|
| 처음 | T1 규약·뼈대 (sonnet) | 혼자 |
| 핵심부 A (명령) | T2 글자·문단 명령 (opus) → T3 스타일·번호·글머리표 (opus) | T4~T7·화면부 전부와 같이 |
| 핵심부 B (값) | T4 지금 값 묻기 (sonnet) | T1 뒤. T2와 같이(새 파일, session·commands만) |
| 핵심부 C (저장) | T5 hwp 저장·꼬리 잘라 내기 (opus) ∥ T6 hwpx 머리 덧붙이기 (opus) → T7 검증 (sonnet) | T1 뒤. 시험은 `core_mut_for_test`로 rhwp를 바로 불러 모양을 바꾸므로 T2를 기다리지 않는다 |
| 관문 | T8 표본 관문·측정 (opus) | T3·T5·T6·T7 뒤 |
| 화면부 A | T9 가짜 모양 모형 (sonnet) | T1 뒤 |
| 화면부 B | T10 단축키 (sonnet) ∥ T11 명령 목록 틀 (sonnet) ∥ T13 글자 도구·틀 넓히기 (sonnet) | T1 뒤, 서로 같이 |
| 화면부 C | T12 모양 명령 내용·지금 값 세션 (sonnet) | T9·T11 뒤 |
| 잇기 | T14 화면 잇기 (opus) | T10·T12·T13 뒤 |
| 떼어 낼 수 있음 | T15 다음 글 모양 (opus) | T2·T14 뒤 |
| 마지막 | T16 e2e·한컴 꾸러미·문서 (opus) | T8·T14(·T15) 뒤 |

| 작업 | 먼저 끝나야 하는 것 | 만지는 파일이 겹치는 작업 |
|---|---|---|
| T1 | M3a·M3c 끝 | 거의 모두(자리를 만든다) |
| T2 | T1 | T3(engine/format.rs 공용 함수), T4(engine/mod.rs 모듈 한 줄), T15(history.rs) |
| T3 | T2 | — |
| T4 | T1 | T2(mod.rs 한 줄) |
| T5 | T1 | T6·T7(preserve/mod.rs), T7(engine/save.rs) |
| T6 | T1 | T5(preserve/mod.rs) |
| T7 | T5, T6 | — |
| T8 | T3, T5, T6, T7 | — |
| T9 | T1 | — |
| T10 | T1 | T14(keys.ts는 T10만) |
| T11 | T1 | — |
| T12 | T9, T11 | T14(commands.ts는 T12만) |
| T13 | T1 | — |
| T14 | T10, T12, T13 | T15(editor·intentQueue) |
| T15 | T2, T14 | — |
| T16 | T8, T14 (T15가 들어가면 그 뒤) | — |

---

### Task 1: 규약 타입·계약 파일·컴파일 자리

M3a·M3c 뒤의 모양을 다시 읽고 맞출 것(`engine/mod.rs`의 `lock_queries`·`apply`, `EditResult`, `ErrorCode::ALL`).

**Files:**
- Modify: `crates/bitgeul-core/src/protocol.rs`(규약 타입·상수 전부, 오류 코드 다섯과 `ALL`·`ordinal`·문구, `EditResult.skipped`)
- Modify: `crates/bitgeul-core/Cargo.toml`. `[[test]]` `format_edit`·`format_style`·`format_state`·`format_save_hwp`·`format_save_hwpx`·`format_verify`를 더하고, 모두 `required-features = ["testkit"]`이다.
- Create: 위 시험 파일 여섯(`//! T?가 채운다.` 한 줄), `tests/contract/format_state.json`, `doc_catalog.json`
- Modify: `tests/contract.rs`, `tests/contract/{edit_cmds,edit_result,error_codes}.json`
- Modify(컴파일 자리만):
  - `src/engine/edit.rs`: `positions`·`start_pos`·`is_noop`·`precheck`에 모양 갈래를 더한다. `precheck`는 모양 명령이면 `Err(bad_position())`, `positions`는 `start`·`end`를 돌려준다.
  - `src/engine/format.rs`: 빈 모듈
  - `src/engine/mod.rs`: `EditResult.skipped: 0`
  - `src/engine/cell.rs`: `exec` match에 갈래를 더하고 `Err(bad_position())`를 돌려준다.
- Modify(화면):
  - `ui/src/lib/protocol.ts`, `protocol.test.ts`
  - `ui/src/lib/backend.ts`: `docFormat`·`docCatalog`
  - `ui/src/lib/backend.fake.ts`: 새 메서드는 `BackendError('NOT_READY')`를 낸다. T9가 채운다.

**Interfaces:**
- Produces: "명령 규약"의 Rust·TS 타입·상수 전부, 오류 코드 다섯과 문구, 가드 `isFormatState`·`isDocCatalog`, `Backend.docFormat/docCatalog`.

- [ ] **Step 1: 시험 먼저**
```rust
// tests/contract.rs
#[test] fn format_cmds_roundtrip() {
    let cmds: Vec<EditCmd> = serde_json::from_value(json_file("edit_cmds.json")).unwrap();
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::FormatChars { props: CharProps { bold: Some(true), size: None, .. }, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::FormatParas { props: ParaProps { line_spacing: Some(LineSpacing::Fixed(2000)), head: Some(HeadSet::Bullet(1)), .. }, .. })));
    assert!(cmds.iter().any(|c| matches!(c, EditCmd::ApplyStyle { style: 2, .. })));
    assert_eq!(serde_json::to_value(&cmds).unwrap(), json_file("edit_cmds.json"));
}
#[test] fn format_state_matches_json() { /* chars.bold == None, charsFirst.bold == true, paras.lineSpacing == Percent(160), 다시 쓰면 같은 JSON */ }
#[test] fn doc_catalog_matches_json() { /* fontAddable 키, bullet null */ }
#[test] fn edit_result_has_skipped_key() { /* "skipped": 0 없으면 풀기 실패 */ }
#[test] fn error_codes_include_format() {
    assert_eq!(ErrorCode::ALL.len(), 32);
    assert_eq!(CmdError::new(ErrorCode::StyleNotFound).message, "그런 스타일이 없습니다. 목록에서 골라 주세요.");
}
```
```ts
// protocol.test.ts
test('format contract files pass guards', () => {
  expect(isFormatState(formatStateJson)).toBe(true);
  expect(isDocCatalog(docCatalogJson)).toBe(true);
  expect(isEditCmd({ kind: 'ApplyStyle', start: P, end: P })).toBe(false);          // style 없음
  expect(isEditCmd({ kind: 'FormatParas', start: P, end: P, props: { align: 'middle' } })).toBe(false);
  expect(isEditResult({ ...editResultJson, skipped: undefined })).toBe(false);
});
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test contract`, `pnpm -C ui test protocol` → 실패를 확인한다.
- [ ] **Step 3: 구현.** 타입·가드·계약 파일·컴파일 자리를 만든다. 모양 명령은 아직 `BAD_POSITION`으로 거절된다.
- [ ] **Step 4:** `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features --all-targets -- -D warnings`, `pnpm -C ui check && pnpm -C ui test`가 통과한다.
- [ ] **Step 5: 커밋** `규약: 글자·문단 모양과 스타일 명령, 지금 값 질의, 오류 코드`

---

### Task 2: 글자·문단 명령 — 실행, 되돌리기, 잠금 건너뛰기, 같은 값

M3a·M3c 뒤의 모양을 다시 읽고 맞출 것(`apply`·`lock_queries`·`check_locks`, `engine/cell.rs`의 `path_of`, `history.rs`의 `record`·`discard`).

**Files:**
- Modify: `src/engine/format.rs`
  - `check_char_props`·`check_para_props`
  - `exec_format`: 문단 나누기·잠금 걸러 내기·`ParaSave` 잡기·rhwp 부르기
  - `undo_restyle`, `Executed`
  - 글꼴 이름 검사(T2): `font_addable`이 거짓이면 글꼴 바꾸기 전부(문서에 있는 이름이어도)가 `FONT_NOT_ALLOWED`, 참이면 카탈로그 글꼴 후보에 없을 때 `FONT_NOT_FOUND`. `font_addable`은 그 문서의 `PreserveBase.font_addable`이다(T4가 `base_font_addable(base)`로 이었다).
- Modify: `src/engine/edit.rs`(`precheck`·`exec`·`exec_undo`·`discard_undo`·`undo_pos`·`AppliedView`의 모양 갈래)
- Modify: `src/engine/mod.rs`(`exec_one` 모양 갈래, `Executed::Unchanged`면 기록·수정 번호·`after_change` 없음, `skipped` 모으기)
- Modify: `src/engine/cell.rs`(칸 갈래는 format.rs로 보냄)
- Modify: `src/testkit.rs`
  - `format_fixture(hwpx: bool)`: 본문 문단 6개(그중 하나는 `"가\u{0301}나😀다"`), 2×2 표(칸 하나에 문단 셋, 칸 하나에 겹친 표), 스타일 셋(바탕글·본문·개요 1)과 글자 스타일 하나
  - `locked_format_fixture(hwpx: bool)`: M3a `locked_hwp_fixture` 위에 열린·잠긴 문단을 번갈아 둔다.
- Test: `tests/format_edit.rs`, `format.rs` 안 `#[cfg(test)]`

**Interfaces:**
- Consumes: T1 타입, rhwp `apply_char_format_native`·`apply_char_format_in_cell_by_path`·`apply_para_format_native`·`apply_para_format_in_cell_by_path`·`get_char_shape_runs*`·`set_char_shape_runs*`·`set_para_shape_id_native`·`set_cell_para_shape_id_by_path`, M3a `lock_queries`·`Need::Text`.
- Produces: `FormatChars`·`FormatParas`(번호·글머리표 제외, `head`가 Some이면 T3 전까지 `BAD_ARGS`), `Undo::Restyle`, `ParaSave`, `Executed`, `EditResult.skipped`, `paras_in_range(core, start, end) -> Vec<TextPos>`(T3·T4가 쓴다), `font_known(core, name) -> bool`.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn bold_body_range_and_reopen() {
    // format_fixture(false): FormatChars{0:1@2..0:1@5, bold} → 모형 get_char_properties_at(1,3).bold == true, (1,1)은 false.
    // 저장 없이 export_hwp → 다시 열어 같은 값.
}
#[test] fn chars_over_three_paras_one_undo() {
    // 1@2..3@1에 굵게 → 1은 2..끝, 2 전부, 3은 0..1. history 묶음 1개. undo → 세 문단 runs JSON이 처음과 같다.
}
#[test] fn paras_over_range_and_caret_only() { /* 커서(start==end)면 그 문단 하나만 가운데. 1@2..3@0이면 1·2·3 */ }
#[test] fn cell_and_nested_cell_format() { /* 칸 길 1단계·2단계에서 굵게·가운데 → by_path 값 */ }
#[test] fn cross_container_range_is_bad_position() { /* start 본문, end 칸 → BadPosition, 수정 번호 그대로 */ }
#[test] fn same_value_is_noop_no_revision() {
    // 굵게 두 번: 두 번째 결과 revision == 첫 결과 revision, undo 깊이 1. 가운데 두 번도 같다.
}
#[test] fn mixed_bold_then_bold_all_on() { /* 반만 굵게 → 전체 bold:true → 전부 굵게 */ }
#[test] fn range_splitting_surrogate_is_bad_position() { /* 😀 가운데 끝 → BadPosition */ }
#[test] fn range_inside_combining_sequence_ok() { /* "가\u{0301}" 가운데까지 → 받음 */ }
#[test] fn out_of_range_props_are_bad_args() {
    for p in [CharProps { size: Some(99), ..Default::default() }, CharProps { spacing: Some(51), ..Default::default() },
              CharProps { ratio: Some(49), ..Default::default() }, CharProps { color: Some("#ff00".into()), ..Default::default() },
              CharProps::default()] { assert_eq!(apply_err(p), ErrorCode::BadArgs); }
    // ParaProps lineSpacing Percent(501), indent 20001, marginLeft -1 → BadArgs
}
#[test] fn unknown_font_is_font_not_found() { /* "없는글꼴" → FontNotFound. FIXED_FONTS의 "궁서"(문서에 없음) → 받음, font_faces에 7칸 덧붙음 */ }
#[test] fn locked_mixed_skips_and_counts() {
    // locked_format_fixture: 열림·잠김·열림 세 문단에 굵게 → skipped == 1, 잠긴 문단 runs 그대로. undo 한 번에 둘 다 돌아옴.
}
#[test] fn all_locked_is_part_locked() { /* 잠긴 문단만 → PartLocked, 수정 번호 그대로 */ }
#[test] fn format_then_split_join_delete_undo_all() {
    // 굵게 → 굵은 글 가운데 나누기 → 합치기 → 범위 지우기 → undo 4번 → 문단 수·글·runs·para_shape_id 모두 처음과 같다.
}
#[test] fn relayout_happens_for_size_not_for_bold() {
    // 길 찾기: 크기 20pt → 그 문단 line_segs 수가 늘거나 쪽 수 변화. 굵게 → line_segs 그대로. 결과를 조사 C에 견주어 적는다.
}
#[test] fn typed_after_format_inherits_or_not() {
    // 길 찾기: 굵게 입힌 글 끝에 InsertText → 새 글자 bold 값을 적는다(T15가 이 결과에 기댄다). 단언은 결과를 고정한다.
}
#[test] #[ignore] fn bold_200_paras_timing() { /* hwp_fixture(120): 200문단 굵게·가운데 각각 시간을 eprintln. 1초 넘으면 측정에 적는다 */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test format_edit` → 실패를 확인한다.
- [ ] **Step 3: 구현.** 순서는 이렇다.
  1. `precheck`로 범위 규칙과 값을 본다.
  2. 문단을 나누고 잠금으로 걸러 낸다. 모두 잠겼으면 `PART_LOCKED`다.
  3. `ParaSave`를 잡고 `touch`한 뒤 rhwp를 문단마다 부른다. 자간·장평은 7칸 배열로 준다.
  4. 저장해 둔 것과 견주어 `Executed`를 정한다.
  5. 되살리기는 거꾸로 차례로 하고, 구역 `rebuild_section`은 한 번이다.
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy가 통과한다. `--ignored bold_200_paras_timing`을 한 번 돌려 값을 커밋 글에 적는다.
- [ ] **Step 5: 커밋** `핵심부: 글자·문단 모양 명령과 되돌리기`

---

### Task 3: 스타일·번호·글머리표·수준

M3a·M3c 뒤의 모양을 다시 읽고 맞출 것(`lock_queries`, `unit_open`).

**Files:**
- Create: `src/engine/style.rs`
  - `ApplyStyle` 실행: 문단 스타일만 받는다. 글자 스타일·없는 id·255 넘는 id는 `STYLE_NOT_FOUND`다.
  - 본문은 `apply_style_native`, 칸 1단계는 `apply_cell_style_native`를 쓴다. 칸 2단계 이상은 건너뛰고 `skipped`에 센다.
  - 잠금은 품은 최상위 문단 `unit_open`으로 본다.
  - `HeadSet` 실행: 카탈로그 id가 없으면 `NO_BULLET`·`NO_NUMBERING`이다.
- Modify: `src/engine/format.rs`(`head` 갈래를 style.rs로 보냄, `ParaSave.style`)
- Modify: `src/testkit.rs`(`format_fixture`에 글머리표·번호 모양을 하나씩 모형에 직접 넣는 `with_heads: bool` 판)
- Test: `tests/format_style.rs`

**Interfaces:**
- Consumes: T2 `paras_in_range`·`ParaSave`·`Executed`, rhwp `apply_style_native`·`apply_cell_style_native`, 모형 `doc_info.styles`·`bullets`·`numberings`.
- Produces: `ApplyStyle`, `FormatParas{head}`, `para_styles(core) -> Vec<StyleItem>`(T4가 쓴다), 번호·글머리표 표의 확정된 rhwp 값(이 계획의 "번호·글머리표" 절을 시험 결과대로 고친다).

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn head_path_probe() {
    // 길 찾기: with_heads 문서에서 headType Bullet + numberingId {0,1} 각각 → 모형 para_shape.numbering_id·head_type,
    // export → 다시 열어 남는지. 어느 값이 "첫 글머리표"인지 고정한다.
}
#[test] fn apply_style_body_and_continue_after_split() {
    // 문단 2에 "개요 1" → style_id, para_shape가 스타일 것. 끝에서 나누기 → 새 문단 style이 스타일의 next_style_id(또는 같은 스타일)인지 고정.
    // ("나누기 뒤 이어짐": rhwp 결과를 단언으로 박는다.)
}
#[test] fn apply_style_cell_one_level() {}
#[test] fn nested_cell_style_is_skipped() { /* 칸 2단계 → skipped 1, 바뀌지 않음. 2단계만이면 PartLocked */ }
#[test] fn char_style_is_not_found() { /* 글자 스타일 id → StyleNotFound */ }
#[test] fn same_style_is_noop() {}
#[test] fn style_then_split_then_undo_all() { /* 스타일 → 나누기 → undo 2번 → style_id·para_shape·runs 처음과 같다 */ }
#[test] fn inner_unit_root_style_is_locked() { /* M3a Inner 단위 최상위 문단에 스타일 → PartLocked. 같은 문단 굵게는 받음 */ }
#[test] fn bullet_toggle_and_level() { /* Bullet(id) → head Bullet; Level(1) → para_level 1; Off → None */ }
#[test] fn no_bullet_doc_refuses() { /* with_heads=false → NoBullet, NoNumbering */ }
#[test] #[ignore] fn style_200_paras_timing() { /* hwp_fixture(120) 200문단 스타일. rebuild_section 문단마다(formatting.rs:2489) 비용을 적는다 */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test format_style` → 실패를 확인한다.
- [ ] **Step 3: 구현.** 다음을 따른다.
  - 스타일 되살리기의 스타일 id는 모형을 직접 고친다(T2 `undo_restyle`).
  - 200문단 시간이 1초를 넘으면 계획을 바꾸지 말고 측정에 적고 보고한다.
- [ ] **Step 4:** 전체 시험과 clippy가 통과한다.
- [ ] **Step 5: 커밋** `핵심부: 스타일 적용과 번호·글머리표·수준`

---

### Task 4: 지금 값 묻기 (`doc_format`, `doc_catalog`)

**Files:**
- Create: `src/engine/format_state.rs`
- Modify: `src/engine/mod.rs`(`format_state`, `catalog`, 수정 번호마다의 카탈로그 캐시)
- Modify: `src/session/{mod,worker}.rs`(`Job::FormatState`·`Job::Catalog`)
- Modify: `src/commands.rs`(`doc_format`·`doc_catalog`)
- Test: `tests/format_state.rs`

**Interfaces:**
- Consumes: T1 타입, rhwp 모형 `doc_info.char_shapes`·`para_shapes`·`font_faces`·`styles`, `get_char_shape_runs*`. T2 `paras_in_range`와 T3 `para_styles`가 없으면 이 Task 안에 같은 이름의 자리 함수를 두고, 뒤에 들어온 쪽이 하나로 합친다.
- Produces: `DocEngine::format_state/catalog`, `DocManager::format_state/catalog`, `doc_format`·`doc_catalog` 명령, `font_addable`은 `PreserveBase`가 있으면 그 값, 없으면 기준을 만들 때의 계산 함수(T6이 채움, 그전에는 `true`).

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn state_mixed_and_first() {
    // rhwp로 1@2..1@4만 굵게(core_mut_for_test) → 1@0..1@6 state: chars.bold None, charsFirst.bold false; 1@2..1@4: bold Some(true).
}
#[test] fn state_caret_uses_previous_char() { /* 1@4(굵은 글 바로 뒤) → bold true, 1@0 → 첫 글자 값 */ }
#[test] fn state_paras_and_style() { /* 가운데 문단 + 양쪽 문단 → align None, style Some(0) */ }
#[test] fn state_cell_by_path() {}
#[test] fn format_state_whole_doc_uses_runs() { /* hwp_fixture(120) 전체 범위 < 200ms(eprintln), 값 맞음 */ }
#[test] fn state_locked_flag() { /* 잠긴 문단만 → locked true, 보기 전용 문서 → locked true, 질의는 성공 */ }
#[test] fn catalog_lists() {
    // styles: 문단 스타일만(글자 스타일 없음), fonts: 문서 것 + FIXED_FONTS 겹침 없음, colors: 쓴 색 많은 차례 ≤4, 검정 없음,
    // bullet/numbering: with_heads면 Some.
}
#[test] fn catalog_cached_per_revision() { /* 같은 수정 번호 두 번 → 계산 1번(시험 고리 카운터) */ }
#[test] fn dispatch_doc_format_bad_position() {}
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test format_state` → 실패를 확인한다.
- [ ] **Step 3: 구현.** 글자 값은 모양 id 집합에서 푼다(글자마다 rhwp 질의 없음). 색은 `#rrggbb` 소문자다.
- [ ] **Step 4:** 전체 시험과 clippy가 통과한다.
- [ ] **Step 5: 커밋** `핵심부: 지금 모양 값과 문서 목록 질의`

---

### Task 5: hwp 저장 — 꼬리 잘라 내기, 덧붙기만 검사, 스타일 단위 줄 배치 버리기

M3a 뒤의 모양을 다시 읽고 맞출 것(`PreserveBase` 만들기, `merge_section`, `merge_unit`).

**Files:**
- Create: `src/preserve/shape_use.rs`(`ShapeUse`, `shape_use`, `OCounts`, `trim_tail`, `TrimGuard`)
- Modify: `src/preserve/mod.rs`(`PreserveBase.o_counts`, `PreserveOptions.restyled_lineseg` 기본 `Strip`)
- Modify: `src/preserve/hwp.rs`(`merge_docinfo` 덧붙기만 검사, `restyled(o_unit, r_unit)`, Open 단위에서 restyled면 `restyled_lineseg`)
- Modify: `src/engine/save.rs`(`export_for_save`가 `trim_tail` 아래에서 내보냄, 기준 만들 때 `OCounts`)
- Test: `tests/format_save_hwp.rs`, `shape_use.rs` 안 `#[cfg(test)]`

**Interfaces:**
- Consumes: T1, rhwp 모형(`DocInfo`, 문단 `char_shapes`·`para_shape_id`·컨트롤), 지금 `merge_docinfo`·`align`·`edited`.
- Produces: `ShapeUse`·`shape_use`·`trim_tail`·`TrimGuard`·`OCounts`(T6이 hwpx 내보내기에 같이 쓴다), `restyled`, `PreserveOptions.restyled_lineseg`.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn shape_use_counts_cells_styles_heads() { /* 칸 안에서만 쓰는 모양, 스타일만 쓰는 모양 → 쓰임 true */ }
#[test] fn unknown_control_makes_incomplete() {}
#[test] fn trim_only_trailing_unused_and_restores() {
    // 모양 3개 덧붙이고 가운데 것만 씀 → 떼기 뒤 개수 = O+2, guard drop 뒤 O+3, 살아 있는 runs 그대로.
}
#[test] fn format_undo_save_equals_original_hwp() {
    // format_fixture(false)를 받은 파일로: 굵게·크기·새 글꼴·가운데 각각 → undo → 저장 바이트 == 받은 바이트.
}
#[test] fn format_save_keeps_values_hwp() { /* 굵게·색·줄간격 고정 → 저장 → 다시 열어 값, DocInfo는 덧붙기만 */ }
#[test] fn docinfo_non_append_change_is_header_changed() { /* R1 DocInfo의 있던 CHAR_SHAPE 바이트를 고친 가짜 → HeaderChanged */ }
#[test] fn docinfo_append_only_probe() {
    // 길 찾기: 조사 C3 "덧붙기만=false" 굵게 2건과 같은 모양을 testkit에서 만들 수 있는지 본다. 결과를 허용 규칙 주석에 적는다.
}
#[test] fn restyled_unit_strips_lineseg() {
    // 스타일 적용 단위 → 저장본 그 단위 PARA_LINE_SEG 없음, 다른 고친 단위(굵게)는 R1 줄 배치 그대로.
}
#[test] fn inner_unit_keeps_format_of_edited_cell() {
    // M3a Inner 단위(잠긴 개체 + 열린 칸)에서 칸 문단 굵게·가운데 → 저장 → 다시 열어 값 남음(규칙 3(나)가 머리·구간을 가져옴 확인).
}
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test format_save_hwp` → 실패를 확인한다.
- [ ] **Step 3: 구현.** `TrimGuard`는 떼기 전 `DocInfo`의 모양 벡터 길이와 `raw_stream` 상태를 들고 있다가 `Drop`에서 되붙인다. 내보내기가 실패해도 되붙는다.
- [ ] **Step 4:** 전체 시험과 clippy가 통과한다. M2·M3a 저장 시험이 그대로 통과해야 한다.
- [ ] **Step 5: 커밋** `보존 저장: 꼬리 모양 잘라 내기와 hwp 모양 저장 조이기`

---

### Task 6: hwpx 머리 덧붙이기 병합

M3a 뒤의 모양을 다시 읽고 맞출 것(`hwpx::merge`, `check_header_refs`, `capture`의 `header_refs_ok`, `inner_hwpx`).

**Files:**
- Create: `src/preserve/hwpx_header.rs`(`augment_header`: 표 키, id 열 견주기, 덧붙기 가리기, 기준 요소 고르기, 속성 차이 입히기, 접두어 맞추기, itemCnt·fontCnt). 스파이크 `docs/dev/probes/format_spike.rs`의 `hx_delta`·`hx_augment`·`fix_prefixes`를 옮겨 다듬는다.
- Modify: `src/preserve/hwpx.rs`(`merge`: 머리가 다르면 `augment_header` → O'로 출력·참조 검사, `MergeReport.header_appended`. `PreserveBase` 만들 때 `font_addable`)
- Modify: `src/preserve/mod.rs`(`HEADER_APPEND_M3D`, `PreserveBase.font_addable`, `MergeReport.header_appended`)
- Modify: `src/engine/save.rs`(hwpx 내보내기도 `trim_tail` 아래. T5와 같은 줄이면 T5 것을 쓴다)
- Test: `tests/format_save_hwpx.rs`, `hwpx_header.rs` 안 `#[cfg(test)]`(작은 XML 조각)

**Interfaces:**
- Consumes: T1, T5 `trim_tail`(T5가 아직이면 자리 없이 시험 `format_undo_save_equals_original_hwpx`만 `#[ignore]`로 두고, T7 시작 전에 푼다), 지금 `Fixer`·`write_zip`·`check_header_refs`.
- Produces: `augment_header`, `HEADER_APPEND_M3D`, `PreserveBase.font_addable`(T2·T4가 읽는다).

- [ ] **Step 1: 시험 먼저**
```rust
// hwpx_header.rs 단위 시험
#[test] fn appended_charpr_copies_o_base_and_changes_only_diff() {
    // O charPr id=0 shadeColor="none", R0' 같은 id "#FFFFFFFF"(rhwp 표현), R1 id=1 = R0' 0 + bold.
    // → O' id=1은 O 0의 글 그대로(shadeColor="none") + <hh:bold/>(또는 속성) + id="1", itemCnt 2.
}
#[test] fn prefix_follows_o() { /* O ns0:, R1 hh: → 끼운 요소 ns0: */ }
#[test] fn table_shape_change_refused() { /* R1 borderFill 덧붙음(allow 밖) → HeaderChanged("borderFill") */ }
#[test] fn changed_existing_element_refused() {}
#[test] fn font_appended_per_lang_and_fontcnt() {}
#[test] fn unreferenced_appended_dropped() {}
// tests/format_save_hwpx.rs
#[test] fn bold_size_color_center_line_save_hwpx() { /* 각각 저장 ok, 다시 열어 값, 바뀐 zip 항목은 header.xml과 구역 하나 */ }
#[test] fn new_font_save_hwpx_or_refused_at_edit() { /* font_addable이면 저장 ok, 아니면 FormatChars가 FontNotAllowed */ }
#[test] fn new_font_table_shape_probe() {
    // 길 찾기: 새 글꼴에서 "표 구성 다름"이 나는 조건(빠진 언어 fontface, fontCnt 0 등)을 testkit hwpx로 만들어 본다.
    // 찾은 조건으로 font_addable을 정하고, 계획 "편집 때 막기" 줄을 고친다.
}
#[test] fn format_undo_save_equals_original_hwpx() { /* 굵게 → undo → 저장 바이트 == 받은 바이트 */ }
#[test] fn header_refs_checked_against_augmented() { /* 덧붙인 id를 참조하는 문단 → ok; 범위 밖 id → 거절 */ }
#[test] fn inner_unit_with_augmented_header() { /* M3a Inner 단위 칸 굵게 → 저장 ok */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test format_save_hwpx` → 실패를 확인한다.
- [ ] **Step 3: 구현.** 다음을 지킨다.
  - O 머리 글은 바이트로 다룬다. 끼우는 자리 밖 바이트가 바뀌지 않아야 한다(시험이 끼운 곳 밖을 견준다).
  - 속성 차이는 기준 요소(R0')→R1 요소에서 구한다. 같은 길의 자식 요소 속성까지 본다. 자식 수가 다르면 거절한다.
- [ ] **Step 4:** 전체 시험과 clippy가 통과한다. M2 hwpx 저장 시험이 그대로 통과해야 한다.
- [ ] **Step 5: 커밋** `보존 저장: hwpx 머리 덧붙이기 병합`

---

### Task 7: 저장 검증에 모양 값과 참조 범위

**Files:**
- Modify: `src/preserve/verify.rs`(`format_walk`, `VerifyFailure::{Format, Refs}`, `verify`에 열 하나 더)
- Modify: `src/engine/save.rs`(`SaveSnapshot.shapes`)
- Modify: `src/session/save.rs`(검증 부르기, 실패 → `VerifyFailed`)
- Test: `tests/format_verify.rs`

**Interfaces:**
- Consumes: T5·T6 저장, 모형 `DocInfo`.
- Produces: `format_walk`, 새 검증 실패 둘.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn walk_lists_runs_and_para_values_in_text_order() { /* 굵게 한 구간 → 그 문단 줄에 "…|true|…", 칸 문단 포함 */ }
#[test] fn verify_catches_lost_bold() { /* 저장본에서 그 CHAR_SHAPE 속성을 지운 가짜 → Format{index} */ }
#[test] fn verify_catches_out_of_range_ref() { /* para_shape_id를 개수 이상으로 고친 가짜 → Refs */ }
#[test] fn verify_passes_for_all_format_saves() { /* T5·T6 저장 시험 문서 전부(hwp·hwpx) → 통과 */ }
#[test] fn style_name_survives() { /* 스타일 적용 → 저장 → walk 스타일 이름 같음 */ }
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test format_verify` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** 전체 시험과 clippy가 통과한다.
- [ ] **Step 5: 커밋** `보존 저장: 모양 값 검증`

---

### Task 8: 표본 관문과 측정

**Files:**
- Create: `tests/format_gate.rs`(`#[ignore]`, `BITGEUL_CORPUS_DIR`, `BITGEUL_CORPUS_SHARD`)
- Modify: `Cargo.toml`(`[[test]] format_gate`)
- Modify: `docs/dev/M3-측정.md`(M3d 절)

**Interfaces:**
- Consumes: T2~T7 전부.
- Produces: 표본마다 다음을 돌린다.
  - 고침: 굵게·크기·색·있는 글꼴·새 글꼴·가운데·배분·나눔·줄 간격·들여쓰기·스타일·글머리표(있는 문서)·되돌린 뒤 저장
  - 대상: 잠기지 않은 첫 본문 문단의 앞 4글자, 그리고 첫 열린 칸 문단
  - 결과를 까닭별로 센다(ok·HeaderChanged·Locked·PageCount·Format·Refs·편집 때 거절 코드·na).

- [ ] **Step 1: 관문 시험을 쓴다.** 문턱은 다음과 같다.
```rust
// hwp (조사 C3 이상): 굵게·크기·색·새 글꼴·가운데·줄 간격 각 ≥ 76, 있는 글꼴 ≥ 74, 스타일 ≥ 52 이고 PageCount == 0 을 목표로 적는다.
// hwpx (스파이크 이상): 굵게 ≥ 69, 크기 ≥ 77, 색 ≥ 79, 가운데 ≥ 76, 줄 간격 ≥ 81, 새 글꼴 ≥ 70(나머지는 편집 때 FontNotAllowed여야 함, 저장 거절 0).
// 되돌린 뒤 저장: 받은 바이트와 같음 == 고친 문서 수.
// 모든 줄: 저장 ok면 verify(모양 값) 통과, 받은 파일 그대로.
```
- [ ] **Step 2:** testkit 문서로 관문 몸통이 돈다(`BITGEUL_CORPUS_DIR`가 없으면 건너뜀). 시험 이름과 열 머리를 정한다.
- [ ] **Step 3:** 조율자가 표본으로 돌린다. 작업자는 결과 표를 받아 `M3-측정.md`에 까닭별로 적는다. 시간 표(200문단 굵게·가운데·스타일, 120쪽 전체 굵게, `doc_format` 전체 범위)도 적는다. 배분·나눔이 저장에서 거절되면 명령 목록에서 빼도록 보고한다.
- [ ] **Step 4:** 전체 시험과 clippy가 통과한다.
- [ ] **Step 5: 커밋** `측정: M3d 모양 저장 관문`

---

### Task 9: 가짜 백엔드의 모양 모형

**Files:**
- Modify: `ui/src/lib/backend.fake.ts`(+test)
  - 글자마다 `CharVals`, 문단마다 `ParaVals`·스타일 id
  - `FormatChars`·`FormatParas`·`ApplyStyle`, 되돌리기(묶음 한 번)
  - 잠긴 문단 건너뛰기와 `skipped`, 범위 밖 `BAD_ARGS`, 없는 글꼴·스타일 오류
  - `docFormat`·`docCatalog`
  - 시험 문서 하나에 스타일 셋·글머리표 하나·쓴 색 둘·잠긴 문단 하나를 둔다.

**Interfaces:**
- Consumes: T1 TS 타입.
- Produces: e2e·화면 시험이 쓰는 가짜 모양 모형. 규칙은 핵심부 "모양 모형"과 같다(같은 값이면 수정 번호 그대로).

- [ ] **Step 1: 시험 먼저**
```ts
test('bold range then undo', async () => { /* 1@2..1@5 bold → docFormat bold true; undo → false; revision 두 번 오름 */ });
test('same value keeps revision', async () => {});
test('locked paragraph skipped', async () => { /* skipped 1 */ });
test('catalog lists styles fonts colors', async () => { /* FIXED_FONTS 포함, colors ≤ 4 */ });
test('apply unknown style -> STYLE_NOT_FOUND', async () => {});
test('size out of range -> BAD_ARGS', async () => {});
```
- [ ] **Step 2:** `pnpm -C ui test backend.fake` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test`가 통과한다.
- [ ] **Step 5: 커밋** `화면: 가짜 백엔드 모양 모형`

---

### Task 10: 단축키 해석

**Files:**
- Create: `ui/src/lib/format/shortcuts.ts`(+test). `formatKey(e: KeyboardEvent, mac: boolean): FormatAction | null`, `FORMAT_KEYS`(표 그대로, 꾸러미·기술문서가 쓴다).
- Modify: `ui/src/lib/keys.ts`(+test). `keyAction`이 모양 조합을 가로채지 않는지 확인하는 시험만 더한다. 코드는 바꾸지 않는 것이 목표다.

**Interfaces:**
- Consumes: T1 `Align`.
- Produces: `FormatAction = {t:'toggle',key:'bold'|'italic'|'underline'} | {t:'step',key:'size'|'spacing'|'ratio'|'line',by:number} | {t:'align',value:Align} | {t:'tool'} | {t:'bar',text:string}`, `formatKey`, `FORMAT_KEYS: {action, win: string, mac: string, code: string, hancom: string}[]`.

- [ ] **Step 1: 시험 먼저**
```ts
test.each(FORMAT_KEYS)('$win maps', (k) => { /* 합성 KeyboardEvent → 같은 action, mac 판도 */ });
test('mac option uses code not key', () => { /* {altKey, shiftKey, key:'ı', code:'KeyB'} → bold */ });
test('ctrl+1 and ctrl+0 are not format', () => { expect(formatKey(ev('1', {ctrl:true}), false)).toBeNull(); });
test('ctrl+shift+c is center, ctrl+c is not', () => {});
test('keyAction leaves format keys alone', () => { /* keyAction(ctrl+b) === null, keyAction(alt+shift+e) === null */ });
test('altgr is not alt+shift', () => { /* ctrlKey && altKey (AltGr) → null */ });
```
- [ ] **Step 2:** `pnpm -C ui test shortcuts keys` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test`가 통과한다.
- [ ] **Step 5: 커밋** `화면: 모양 단축키 해석`

---

### Task 11: 명령 목록 틀

**Files:**
- Create: `ui/src/lib/chrome/commandList.ts`(+test)
  - `filterItems(items, query)`: 앞부분 맞춤이 먼저이고, 다음이 포함
  - `moveActive(i, n, key)`
  - `placeList(barRect, view, rows)`
- Create: `ui/src/lib/chrome/CommandList.svelte`(+test)
  - props `{ items: CommandItem[], query: string, anchor: DOMRect, view, label, onpick(item), onclose }`
  - `role="listbox"`, 항목 `role="option"`·`id`, 막대 입력칸에 걸 `aria-activedescendant`·`aria-controls` 값을 내보낸다(`activeId`).
  - 테마 토큰 `--glass-card`·`--stroke-*`·`--sub`·`--accent`·`--keycap`을 쓴다.

**Interfaces:**
- Consumes: 테마 토큰.
- Produces: `CommandItem { id: string; name: string; hint?: string; keys?: string; value?: string; disabled?: boolean }`, `CommandList`, 막대가 부를 `handleKey(e): boolean`(↑↓·Enter·Esc·Home·End를 먹으면 참).

- [ ] **Step 1: 시험 먼저**
```ts
test('filter prefix before contains', () => { /* "/가" → 가운데, 그다음 "줄간격"은 없음; "간격" → 줄간격·…(포함) */ });
test('arrow wraps and skips disabled', () => {});
test('listbox aria', () => { /* role, aria-selected, activeId가 바뀜 */ });
test('enter picks, esc closes', () => {});
test('row shows name hint keys value', () => {});
test('places above bar, below when no room', () => {});
```
- [ ] **Step 2:** `pnpm -C ui test commandList CommandList` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test`가 통과한다.
- [ ] **Step 5: 커밋** `화면: 명령 목록 틀`

---

### Task 12: 모양 명령 내용·글귀·지금 값 세션

M3c 뒤의 모양을 다시 읽고 맞출 것(`chrome/commands.ts`의 `BarCommand`·`parseCommand`).

**Files:**
- Create: `ui/src/lib/format/formatText.ts`(+test): "글귀" 표 그대로
- Create: `ui/src/lib/format/units.ts`(+test): pt↔HU, 범위 검사, 색 풀기
- Create: `ui/src/lib/format/formatCmds.ts`(+test)
  - 명령 표, `commandItems(state, catalog, query)`
  - `buildCmd(name, arg, sel, state, catalog) -> {cmd: EditCmd} | {error: string} | {pending: CharProps}`
  - 켜고 끄기 규칙, 단계 명령
- Create: `ui/src/lib/format/formatSession.svelte.ts`(+test): 탭마다 지금 값·카탈로그, 150ms 미루기, 낡은 답 버리기
- Modify: `ui/src/lib/chrome/commands.ts`(+test): `BarCommand`에 `{kind:'format', name, arg}`를 더한다. 명령 이름은 `formatCmds`의 이름 표로 가린다.

**Interfaces:**
- Consumes: T1 타입, T9 가짜 백엔드(시험), T11 `CommandItem`.
- Produces: `buildCmd`, `commandItems`, `FormatSession { state, catalog, refresh(sel, revision), say(result): string | null }`, `formatText`, `parseCommand` 넓힘.

- [ ] **Step 1: 시험 먼저**
```ts
test('size parse and range text', () => { /* "/크기 12.5" → size 1250; "/크기 0" → error "크기는 1pt부터 4096pt까지 넣을 수 있습니다." */ });
test('font name with spaces', () => { /* "/글꼴 맑은 고딕" → font "맑은 고딕"; "/글꼴 없는것" → FONT_NOT_FOUND 문구 */ });
test('color names and hex', () => { /* 빨강 → #ff0000, #C00000 → #c00000, #abc → error */ });
test('line spacing pt is fixed', () => { /* "/줄간격 20pt" → {kind:'fixed', value:2000}, "/줄간격 160" → percent */ });
test('indent negative is hanging', () => {});
test('toggle rule mixed turns on', () => { /* state.chars.bold null → bold:true; true → false */ });
test('bullet toggle uses catalog id', () => { /* catalog.bullet null → NO_BULLET 문구 */ });
test('style by name', () => { /* "/스타일 본문" → ApplyStyle{style: id} */ });
test('step uses first value and clamps', () => { /* charsFirst.size 409600 + 100 → 409600 */ });
test('catalog cache is per doc', () => { /* 탭 둘 → 서로 다른 catalog */ });
test('stale format answer dropped', () => {});
test('parseCommand keeps picture and unknown', () => { /* "/그림" → picture, "/없음" → unknown */ });
test('items show 여러 값 for mixed', () => {});
```
- [ ] **Step 2:** `pnpm -C ui test format commands` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test`가 통과한다.
- [ ] **Step 5: 커밋** `화면: 모양 명령 내용과 지금 값`

---

### Task 13: 글자 맥락 도구와 틀 넓히기

M3c 뒤의 모양을 다시 읽고 맞출 것(`ContextTool.svelte`·`contextTool.ts`, `picture/pictureTools.ts` 시험).

**Files:**
- Modify: `ui/src/lib/chrome/contextTool.ts`(+test): `ToolItem.swatch?`·`mixed?`, 둘째 줄 오가기 `nextIndex2`
- Modify: `ui/src/lib/chrome/ContextTool.svelte`(+test): props `sub?`·`keepFocus?`, 견본 그리기, `aria-pressed="mixed"`
- Create: `ui/src/lib/format/charTools.ts`(+test): `charItems(state, catalog, open: 'main'|'color'): {items, sub}`, `pickTool(id, state) -> CharProps | 'openColor' | 'closeColor'`
- Create: `ui/src/lib/format/CharTool.svelte`(+test): 띄우기·숨기기 규칙(0.3초, 끄는 중·치는 중, 잠김), 닻은 선택 끝 네모

**Interfaces:**
- Consumes: T1 타입, M3c `ContextTool`.
- Produces: `CharTool` props `{ state, catalog, anchor, view, dragging, typing, onformat(props: CharProps), onexit }` + `focusFirst()`, `charItems`.

- [ ] **Step 1: 시험 먼저**
```ts
test('items and pressed', () => { /* bold true → 굵게 aria-pressed true; null → "mixed"; 크기 "12pt", 섞이면 "여러 값", disabled */ });
test('color row: 4 base + doc colors (dedupe, max 4) + 돌아가기', () => {});
test('keepFocus: pointerdown does not steal focus', () => { /* 편집면 focus 유지, onformat 불림 */ });
test('alt+l focusFirst, esc onexit', () => {});
test('hidden while dragging or typing, shows after 300ms idle', () => { /* fake timers */ });
test('not shown when locked or view-only', () => {});
test('picture tool tests unchanged', () => { /* 기존 pictureTools·ContextTool 시험이 그대로 통과(이 Task는 지우지 않는다) */ });
test('arrow down enters sub row, up returns', () => {});
```
- [ ] **Step 2:** `pnpm -C ui test contextTool ContextTool charTools CharTool` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test`가 통과한다.
- [ ] **Step 5: 커밋** `화면: 글자 맥락 도구`

---

### Task 14: 화면 잇기

M3a·M3c 뒤의 모양을 다시 읽고 맞출 것(`App.svelte`의 `onkeydown`·`onbar`·막대 `onsubmit`, `EditSurface.svelte`, `editor.svelte.ts`의 `applyBatch`·`selRange`, `InputBar.svelte`).

**Files:**
- Modify: `ui/src/App.svelte`
  - 단축키: `formatKey` → 실행
  - 조합 중이면 확정 먼저
  - 막대 명령 실행, 결과 알림(`skipped`, 오류 문구, 읽어 주기)
  - F6·Alt+T로 막대 열기, Alt+L로 도구
  - 글자 도구 얹기
- Modify: `ui/src/lib/chrome/InputBar.svelte`(+test): 명령 방식일 때 `CommandList`를 띄우고 ↑↓·Enter를 넘기며 `aria-activedescendant`를 단다. 걸러 낸 목록이 문단 명령만이 되는 `scope` prop(Alt+T)을 받는다.
- Modify: `ui/src/lib/chrome/inputMode.ts`(placeholder)
- Modify: `ui/src/lib/edit/editor.svelte.ts`(+test)
  - `format(cmd)`: 지금 선택을 한 그릇으로 자르고(M2 규칙) 보낸다.
  - `commitComposition()`: 지금 확정 길을 밖에서 부를 수 있게 한다.
- Modify: `ui/src/lib/edit/EditSurface.svelte`: 선택 끝 네모를 내보내고, 끄는 중·치는 중 표시를 둔다.

**Interfaces:**
- Consumes: T10 `formatKey`, T12 `buildCmd`·`FormatSession`·`parseCommand`, T13 `CharTool`, T11 `CommandList`.
- Produces: 단축키·명령 목록·글자 도구가 실제로 문서를 바꾸는 앱.

- [ ] **Step 1: 시험 먼저**
```ts
// editor.svelte.test.ts
test('format sends clamped selection', () => { /* 선택이 칸 밖까지 → 보낸 end가 칸 안 끝 */ });
test('selection clamped to cell before format', () => {});
test('ctrl+b during composition commits then bolds', () => { /* 조합 "한" → Ctrl+B → InsertText("한") 다음 FormatChars, 글 한 번만 */ });
// InputBar.test.ts
test('slash opens list, typing filters, enter runs picked', () => {});
test('alt+t scope shows paragraph commands only', () => {});
test('esc closes list first, second esc leaves bar', () => {});
// App 시험(지금 App 시험 파일이 있으면 거기, 없으면 e2e로 미룸)
test('skipped result shows locked count', () => { /* 가짜 백엔드 잠긴 문단 섞임 → "잠긴 문단 1개는 그대로 두었습니다." */ });
test('view-only doc: shortcut shows view-only notice', () => {});
```
- [ ] **Step 2:** `pnpm -C ui test` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test`가 통과하고, 기존 e2e(`pnpm -C ui e2e`)가 그대로 통과한다.
- [ ] **Step 5: 커밋** `화면: 모양 단축키·명령 목록·글자 도구 잇기`

---

### Task 15: 다음 글 모양 (떼어 낼 수 있음)

이 Task를 빼도 나머지가 돈다. 빼면 선택 없이 내린 글자 명령은 알림 없이 아무것도 하지 않는다. T14가 그렇게 두고, 이 Task가 바꾼다.

**Files:**
- Create: `ui/src/lib/format/pending.ts`(+test): 쌓기·풀기 규칙, 읽어 주기 글
- Modify: `ui/src/lib/edit/intentQueue.ts`(+test): `type`·확정 의도에 `pending`이 있으면 `FormatChars`를 덧붙인 묶음을 보낸다.
- Modify: `ui/src/lib/edit/editor.svelte.ts`(+test): 커서 이동 까닭(우리 입력·그 밖)을 구별하고, 그 밖이면 풀기
- Modify: `crates/bitgeul-core/src/engine/history.rs`: `all_inserts`가 `[InsertText, FormatChars(그 글만)]`도 이어 친 글로 본다
- Test: `tests/history.rs`에 하나, 화면 시험

**Interfaces:**
- Consumes: T2(`typed_after_format_inherits_or_not` 결과), T14.
- Produces: 선택 없이 굵게 켜고 치기.

- [ ] **Step 1: 시험 먼저**
```rust
#[test] fn insert_with_format_coalesces() { /* 굵게 붙은 넣기 세 번(1초 안) → undo 한 번에 셋 다 사라짐 */ }
#[test] fn format_not_covering_insert_does_not_coalesce() {}
```
```ts
test('ctrl+b with caret then type', () => { /* 보낸 묶음 = [InsertText, FormatChars(at..at+1, bold)] */ });
test('pending survives own typing, dropped on click', () => {});
test('pending dropped on tab switch and undo', () => {});
test('ime commit carries pending', () => {});
test('pending toggles twice -> off, says 굵게 끔', () => {});
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test history`, `pnpm -C ui test pending intentQueue editor` → 실패를 확인한다.
- [ ] **Step 3: 구현.**
- [ ] **Step 4:** 전체 시험(Rust·화면)이 통과한다.
- [ ] **Step 5: 커밋** `편집: 선택 없이 켠 글자 모양을 다음 글에 입히기`

---

### Task 16: e2e, 한컴 확인 꾸러미, 문서

**Files:**
- Create: `ui/e2e/format.spec.ts`
- Modify: `ui/e2e/fixtures.ts`, `crates/bitgeul-core/src/testkit.rs`(`write_e2e_fixtures`에 `format_fixture` hwp·hwpx와 잠긴 판)
- Create: `crates/bitgeul-core/examples/m3d_hancom.rs`
  - 항목마다 testkit 문서에 한 가지를 입혀 저장한 파일과 `볼 것.txt`를 만든다.
  - 항목: 굵게·기울임·밑줄·크기·새 글꼴·색·자간·장평·정렬 여섯·줄 간격 %·고정·들여쓰기·내어쓰기·여백·문단 간격·글머리표·번호·수준·스타일·칸 안·되돌린 뒤 저장
  - 조사 C "한컴에서 꼭 볼 것" 전부를 넣는다.
  - 단축키 표(`FORMAT_KEYS` 그대로, 한컴 대응 열)를 넣는다.
- Modify: `README.md`(할 수 있는 것, 단축키)
- Modify: `docs/기술문서.md`
  - 단축키 절: 모양 단축키 표, Ctrl+숫자 물음
  - 원본 보존 저장 4·5: 꼬리 잘라 내기, hwpx 머리 덧붙이기, 스타일 단위 줄 배치
  - 맥락 도구: 글자 도구

**Interfaces:**
- Consumes: 모두.
- Produces: 끝.

- [ ] **Step 1: e2e 먼저** (가짜 백엔드 + 개발 서버 길 둘 다, hwp·hwpx 시험 문서)
```ts
test('shortcuts bold italic underline size align', async () => {});
test('command list filter and run /크기 14', async () => {});
test('char tool appears after mouse select, color swatch, alt+l / esc', async () => {});
test('style via F6 list', async () => {});
test('multi paragraph center and one undo', async () => {});
test('inside table cell', async () => {});
test('locked mixed shows skipped notice', async () => {});
test('caret bold then type', async () => {});   // T15가 없으면 skip
test('ime then bold', async () => {});
test('undo redo format', async () => {});
test('save and reopen keeps values (hwp, hwpx)', async () => {});
```
- [ ] **Step 2:** `pnpm -C ui e2e format` → 실패를 확인한다.
- [ ] **Step 3: 구현.** fixtures, 꾸러미 예제, 문서를 쓴다. `cargo run -p bitgeul-core --example m3d_hancom --features testkit -- <폴더>`가 꾸러미를 만든다.
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy, `pnpm -C ui check && pnpm -C ui test && pnpm -C ui e2e`가 통과한다.
- [ ] **Step 5: 커밋** `M3d: e2e, 한컴 확인 꾸러미, 문서`

---

## 지시와 다르게 정한 것 (조율자 확인용)

1. **Ctrl+1…0 스타일 단축키를 넣지 않았다.** 열 개 모두 앱 글쇠와 겹친다(keys.ts `keyAction`, App.svelte:340-350, 기술문서 394행). 기술문서 396행과 부딪히므로 사용자 결정으로 남긴다.
2. **글자 스타일(style_type 1)은 목록에서 뺐다.** rhwp가 문단 글 전체에 입힌다(formatting.rs:2472-2493).
3. **칸 길 2단계 이상의 스타일 적용은 건너뛴다.** rhwp에 by_path 판이 없다(formatting.rs:2535는 한 단계만).
4. **스타일 적용 비용이 크다.** `apply_style_native`는 문단마다 `rebuild_section`을 바로 부른다(formatting.rs:2489, :2526). 1초 목표는 재서 적기만 한다.
5. **"스타일 문단에만 Strip"은 편집 지도 표시 대신 저장 때 O·R 단위의 스타일 id 열을 견주어 정한다.** `EditedLineSeg`가 병합 전체에 하나뿐이라서다(preserve/mod.rs:179-193). Inner 뿌리 문단의 스타일 적용은 잠근다(hwpx.rs:1000, M3a 계획 607행).
6. **스타일 id는 255까지만 받는다**(formatting.rs:2513 `as u8`).
7. **화면 범위 검사 글귀를 항목마다 더 만들었다.** 들여쓰기·여백·수준·색의 범위는 지시에 없어 이 계획이 정했다.
8. **조사 C의 `inline_content.rs` 경로를 바로잡았다**(`document_core/commands/html_import/inline_content.rs:478`).
