# 빛글 M3b "찾기·바꾸기" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 입력 막대에 따옴표로 찾을 말을 적으면 종이 위에 찾은 곳이 빛나고, `"찾을 말" "바꿀 말"`이면 바뀔 모습을 종이 위에 미리 보여 준 뒤 Enter 한 번에 미리 본 곳만 바꾸고, Ctrl/Cmd+Z 한 번에 모두 되돌린다.

**Architecture:** 핵심부가 우리 글 걷기(`text_walk`와 같은 순서)로 본문·표 칸 문단을 훑어 찾은 곳을 `TextPos` 범위로 돌려준다(`doc_find`). 네모는 비싸므로(조사 F3, 큰 문서에서 한 곳 2~3ms) 화면이 보이는 쪽 둘레의 찾은 곳만 묶어 묻는다(`doc_find_rects`). 바꾸기는 새 편집 명령 `ReplaceRange`이고 모두 바꾸기는 `doc_edit` 한 번(뒤쪽부터)이라 되돌리기 한 번에 모두 돌아온다. 화면부는 탭마다 `FindSession`을 두고, 덧그림 층의 새 `FindOverlay`에 표시한다(종이 SVG는 건드리지 않는다).

**Tech Stack:** M2와 같다. Rust 2021, rhwp `=0.9.2`, `unicode-segmentation` 1(이미 있음), Svelte 5, TypeScript 5.9, Vitest, Playwright. 새 의존 없음.

**Spec:** `docs/PRD.md` 181행("찾기와 바꾸기": 미리 본 곳만 바뀐다, 한 번에 되돌린다)·148행(바꾸기 전에 보여 준다)·6번 절 화면 원칙, `docs/기술문서.md` 342행("종이 위 덧그림 층": 찾기 강조는 덧그림 층), 조사 보고 `docs/dev/M3-조사-B-그림-찾기.md`의 F1~F4(사실로 쓴다), M2 계획(`docs/superpowers/plans/2026-12-15-m2-edit-and-save.md`)의 편집 모형·명령 규약.

## 계획을 쓰며 확인한 사실 (2026-12-16, 소스 읽기)

| 확인한 것 | 결과 |
|---|---|
| 잠김 정보가 있는 곳 | `PreserveBase::is_locked(section, orig_para)`(preserve/mod.rs:86). 기준은 첫 고침 때 `ensure_base`(engine/mod.rs:430)가 R0'를 내보내 만든다. **고치기 전에는 잠김을 모른다.** 그래서 `doc_find`가 고칠 수 있는 문서에서 기준이 없으면 먼저 `ensure_base`를 부른다(첫 고침과 같은 비용·같은 결과: 못 만들면 보기만으로 바뀐다) |
| `check_locks` | 명령 → (구역, 최상위 문단들) → 편집 지도로 원본 번호 → `base.is_locked`(engine/mod.rs:475-501). 이 몸통을 `pos_locked` 하나로 옮기고 둘이 같이 쓴다 |
| 되돌리기 조각 상한 | `UNDO_MAX_FRAGMENTS = 32`(history.rs:35). 컨트롤이 있는 문단을 지우면 늘 조각 되돌리기(edit.rs:488-498). 바꾸기를 `DeleteRange+InsertText`로 하면 500곳 묶음이 조각 32개를 넘어 **묶음째 버려진다**(history.rs:132-139). `ReplaceRange`는 글·글자 모양만 들고 되돌린다(조각 없음) |
| 본문 바꾸기 rhwp 함수 | `replace_text_inheriting_char_shapes_native(sec, para, off, len, text)`(text_editing.rs:1844, 공개). 빈 글이면 지우기 |
| 칸 바꾸기 rhwp 함수 | 공개된 모양 잇는 칸 바꾸기가 없다(`replace_text_in_cell_native_deferred_pagination`은 IME용 :2150, `replace_text_in_cell_by_path`는 `pub(crate)` :6845). 칸은 지우기·넣기·`set_char_shape_runs_in_cell_by_path_native`로 같은 규칙(paragraph.rs:3726)을 우리가 만든다 |
| 글자 모양 구간 JSON | `get_char_shape_runs_native`·`..._in_cell_by_path_native`(formatting_runs.rs:54, :72)가 `Vec<CharShapeRun>`을 serde로 낸다. 같은 꼴을 `set_*`이 받는다(:86, 구간이 빈틈없이 이어져야 함) |
| 쪽 길잡이 | 문단→쪽 공개 함수는 `get_page_of_position_native`(search_query.rs:841, 부를 때마다 구역 전체 훑기)와 `pages_covering_paragraphs`(changed_pages.rs:18, 합집합만)뿐. 쪽마다 첫 문단을 주는 `get_position_of_page_native`(search_query.rs:787)로 수정 번호마다 표 하나를 만들어 이분 탐색한다. 문단은 여러 쪽에 걸칠 수 있어 `page`(첫 쪽 길잡이)와 `lastPage`(끝 쪽 길잡이)를 함께 준다 |
| 선택 네모 | `DocEngine::select(anchor, focus)`(caret.rs:456)는 범위 하나만. 찾은 곳마다 IPC·작업 스레드를 한 번씩 타지 않게 64개까지 묶는 `doc_find_rects`를 만든다(안에서 `select`를 부른다) |
| 컨트롤 자리 | `para.text`에는 컨트롤이 없다(edit.rs:318-323 `positions_of`). 찾은 범위 안쪽(`start < 자리 < end`)에 표·그림 등이 붙어 있으면 바꾸면 개체가 지워질 수 있다 → 그런 곳은 `locked: true`, `ReplaceRange`는 `BAD_POSITION` |
| 칸 깊이 | `engine/cell.rs`는 깊이 제한이 없다(표 안 표를 끝까지 따라간다). 찾기도 `text_walk`(preserve/verify.rs:36-58)처럼 끝까지 들어간다 |
| 편집 위치 기준 | 명령 위치는 "조합 임시 글이 없는 문서" 기준(M2 편집 모형). `doc_find`도 `apply`처럼 조합 칸을 먼저 비운다(engine/mod.rs:276) |
| 덧그림 층 | `Overlay`는 편집 세션이 있을 때만 그린다(DocView.svelte:369 `{#if editor}`), `pointer-events: none`(Overlay.svelte:63-67). 보기 전용 문서에도 표시해야 하고 찾은 곳을 눌러야 하므로 따로 `FindOverlay`를 둔다 |
| 입력 막대 글 | 앱 전체 하나(App.svelte:31 `barText`). 탭마다 따로 두려면 `DocTab`으로 옮긴다 |
| 새 명령 연결 | `dispatch`의 match에 더하면 Tauri·개발 서버에 함께 생긴다(commands.rs:2). 화면부는 `call(name, args)` 하나(backend.ts:100-147) |

## Global Constraints

- M1·M2 것 그대로: rhwp `=0.9.2`, 화면 글·오류 문구 한국어와 코드 이름 영어, 네트워크 없음, 남의 표본을 저장소에 넣지 않음(시험 문서는 `testkit`), 작업자는 `cargo fmt`·`cargo clean`을 돌리지 않는다. 새 런타임 의존 없음(핵심부·화면부 모두).
- 작업 폴더와 커밋: 조율자가 주는 작업자 규칙이 정한다(별도 작업 폴더에서 일하고 자기 가지에 한 번 커밋, main은 조율자가 확인한 뒤 올린다). 작업자는 자기 Files 밖 파일을 고치지 않는다.
- 핵심부 작업(T2 → T3)은 차례로 한다(같은 파일을 만진다). 화면부는 동시에 돈다.
- 찾는 곳: 본문 문단과 표 칸 문단. 글상자·캡션·머리말·꼬리말·각주·미주·메모·수식은 찾지 않는다(README "아직 안 되는 것"에 적는다). rhwp `search_*_native`는 쓰지 않는다(조사 F2).
- 찾는 방식: 문단 하나 안의 부분 문자열. 대소문자는 가리지 않는다(선택지 없음). 공백은 적은 그대로, 유니코드 정규화는 하지 않는다. 문단을 넘는 찾기 없음.
- 받은 파일 보호는 M2 그대로다: 바꾸기는 편집 명령이라 저장·잠김·보존 병합 규칙을 그대로 탄다. 잠긴 곳은 바꾸지 않는다(핵심부가 막고, 화면이 미리 거른다).
- 새 글귀는 "글귀" 표를 글자 그대로 쓴다. 높임말(`~습니다`), 짧게.
- 성능은 재서 `docs/dev/M3-측정.md`에 적고 막지 않는다.
- 이번에 넣지 않는 것: 대소문자·낱말 단위·정규식 선택지, 문단을 넘는 찾기, 글상자·머리말·각주 안 찾기, 하나씩 바꾸기 단추, 마크다운·ODT, 찾은 곳 목록 창.

## Review Focus

1. **찾는 말에 특수 글자** — 정규식 글자(`.*(`), 이모지(겉 글자 둘 이상인 `👍🏽`), 결합 글자(`e`+U+0301), 분해된 한글 자모, 대소문자 바꾸면 길이가 바뀌는 글자(`İ`). 찾은 자리가 글자 묶음을 가르지 않고, 위치가 스칼라 단위로 맞아야 한다. → T3 `query_is_literal`, `matches_never_split_graphemes`, `case_fold_keeps_scalar_offsets`; T4 `quotes inside find text`.
2. **바꾸기 도중 문서가 바뀜** — 찾은 뒤 글을 고치거나 되돌리고 Enter를 누르면 낡은 자리를 바꾸면 안 된다. → T2 `replace_refuses_when_text_differs`(`expect` 검사, 문서 그대로), T6 `replace plan refuses when revision moved and re-finds`, T8 `batch waits behind queued typing`.
3. **2,000곳 넘음** — 수는 실제 수, 목록은 2,000곳, 바꾸기는 미리 본 2,000곳만. → T3 `caps_matches_and_counts_all`, T6 `truncated count text and replace only previewed`.
4. **잠긴 곳만 있음** — 바꿀 곳이 없으면 `doc_edit`을 보내지 않고 알린다. 보기 전용 문서는 찾기는 되고 바꾸기는 보기 전용 알림. → T3 `locked_and_view_only_marked`, T6 `plan with only locked matches is empty`, T10 e2e `view-only document finds but replace shows reason`, T10 e2e "잠긴 곳".
5. **찾은 곳이 쪽 경계에 걸침** — 한 문단이 두 쪽에 걸치고 찾은 곳이 그 경계를 넘으면 네모가 두 쪽에 나오고, 길잡이(`page`~`lastPage`)가 두 쪽을 덮어 어느 쪽을 보든 표시가 뜬다. → T3 `match_across_page_break`, T6 `want asks matches whose page span touches view`, T7 `boxes on two pages`.

---

## 찾기·바꾸기 모형 (핵심부)

- **걷기 순서**: 구역 → 최상위 문단 → (그 문단 글) → 그 문단 컨트롤 중 `Control::Table`의 칸 → 칸 문단(재귀). `preserve::text_walk`와 같은 순서다. 찾은 곳의 차례는 이 순서이고 화면의 "n / 전체"도 이 순서다.
- **맞추기**: 찾을 말과 문단 글을 글자(스칼라)마다 접는다. `fold(c)`: `c.to_lowercase()`가 글자 하나면 그것, 아니면 `c` 그대로(길이가 변하지 않으므로 접은 열의 번호 = 원래 스칼라 번호). 접은 문단 열에서 접은 찾을 말을 왼쪽부터 겹치지 않게 찾는다(찾으면 끝 다음부터 다시). 시작·끝이 글자 묶음 경계(`unicode-segmentation` 확장 묶음)가 아니면 버린다(세지도 않는다).
- **찾을 말 규칙**: 비면 결과 0곳. `\n`·`\r`이 들어 있으면 0곳(문단을 넘지 않는다). 256자(스칼라)를 넘으면 `BAD_ARGS`.
- **고칠 수 있는가(`locked`)**: 문서가 고칠 수 없으면 모두 true. 아니면 `pos_locked(base, start)` 또는 범위 안쪽에 컨트롤이 붙어 있으면 true. 기준이 없으면 `ensure_base`로 먼저 만든다(실패하면 문서가 보기만으로 바뀌고 모두 true, 결과는 그대로 준다).
- **조합 칸**: `find`는 `apply`처럼 조합 칸을 먼저 비운다(위치를 임시 글 없는 문서 기준으로 맞추려고). 비웠으면 수정 번호가 오른다.
- **상한**: `FIND_MAX_MATCHES = 2000`(넘으면 `truncated: true`, `total`은 실제 수, 걷기는 끝까지 센다), `FIND_RECTS_MAX = 64`, `FIND_QUERY_MAX_CHARS = 256`.
- **쪽 길잡이**: 수정 번호마다 한 번 `starts: Vec<(section, para)>`(쪽 i의 첫 최상위 문단, `get_position_of_page_native(i)`)를 만든다. 최상위 문단 p(칸이면 품은 문단)에 대해 `lastPage` = `starts[i] <= (s,p)`인 가장 큰 i, `page` = `starts[i] < (s,p)`인 가장 큰 i(없으면 `starts[i] == (s,p)`인 가장 작은 i). 표를 만들지 못하면 둘 다 `null`. 길잡이일 뿐이고 참은 `doc_find_rects`의 네모다.
- **바꾸기 `ReplaceRange{start,end,text,expect}`**: 한 문단(같은 컨테이너, 같은 가장 안쪽 문단) 안, `start.offset < end.offset`. 검사(`BAD_POSITION`): `text`에 `\t` 말고 제어 글자 없음, 지금 `[start,end)` 글 = `expect`(글자 그대로), 범위 안쪽에 컨트롤이 붙어 있지 않음. 잠김 검사는 `pos_locked(start)`(`PART_LOCKED`).
  - 본문: `replace_text_inheriting_char_shapes_native`.
  - 칸: 옛 구간(`get_char_shape_runs_in_cell_by_path_native`)을 글자마다 펼친 id 열 `ids`로 → `delete_text_in_cell_by_path` → `insert_text_in_cell_by_path` → 새 글자 i의 id = `ids[min(i, len-1)]`로 만든 구간을 `set_char_shape_runs_in_cell_by_path_native`. 빈 `text`면 지우기만.
  - 되돌리기 `Undo::Unreplace{ start, end /*새 글 끝*/, old: Piece }`: 새 글을 지우고 옛 글을 넣고 옛 구간을 입힌다(본문·칸 같음, 조각 없음). 다시 하기는 앞 명령을 새로 실행한다(M2 규칙).
  - 결과 커서: `start` + 새 글 길이. 편집 지도는 `touch`만(문단 수가 안 변한다).
- **모두 바꾸기**: 화면이 찾은 곳을 거꾸로(문서 뒤쪽부터) `ReplaceRange` 여러 개로 `doc_edit` 한 번. 한 문단 안 뒤쪽 자리를 먼저 바꾸므로 앞 자리 번호가 그대로다. 하나라도 잠겼거나 어긋나면 지금처럼 통째로 거절(문서 그대로)한다.

## 화면 모형

- **입력 막대 해석**(`parseFindQuery`): 따옴표 갈래 둘 — 큰따옴표(`"` `“` `”`)와 작은따옴표(`'` `‘` `’`). 연 갈래의 따옴표가 다시 나오면 닫는다(다른 갈래 따옴표는 글자다). 닫은 뒤 공백을 건너 따옴표가 또 열리면 바꾸기(둘째를 닫지 않아도 바꾸기), 그 밖의 글은 무시한다. 찾을 말이 닫히지 않았으면 끝까지가 찾을 말.
- **찾기 세션**(`FindSession`, 탭마다): 입력이 바뀌면 120ms 뒤 `doc_find`. 결과의 수정 번호가 세션이 아는 것보다 낡았으면 버린다. 문서가 바뀌면(편집·되돌리기·다시 하기·받은 원본으로 되돌리기) 곧바로 다시 찾는다. 첫 차례는 지금 커서 자리 이후 첫 곳(없으면 처음). 네모는 보이는 쪽 범위 ±1쪽에 길잡이(`page`~`lastPage`)가 닿는 찾은 곳 중 아직 모르는 것만 64개씩 묻는다.
- **차례 글**: 찾은 곳 있음 `3 / 12`(천 단위 쉼표, 넘침이면 `3 / 12,345`), 없음 `없음`, 찾는 중 `…`, 빈 말 ``.
- **표시**: 찾은 곳 `--find-match`, 지금 곳 `--find-current`(더 밝게, 나타날 때 한 번 반짝임. 움직임 줄이기·`data-effects` `calm`/`plain`에서는 반짝임 없음). 바꾸기 미리 보기: 옛 글 위에 줄(`--find-strike`), 마지막 네모 오른쪽에 새 글(종이 색 바탕, 커서 높이 0.75 글자 크기). 잠긴 곳은 흐리게 + 자물쇠 표(🔒 대신 SVG). 뺀 곳은 줄·새 글 없이 테두리만.
- **바꾸기 Enter**: 보기 전용이면 기존 보기 전용 알림. 세션 결과의 수정 번호 ≠ 편집 세션 수정 번호면 보내지 않고 다시 찾은 뒤 "문서가 바뀌어 다시 찾았습니다. 확인하고 Enter를 다시 눌러 주세요.". 바꿀 곳이 없으면 보내지 않는다. 아니면 편집 세션의 줄로 `doc_edit` 한 번 → 알림 → 막대 비우기 → 종이로 초점.

## 명령 규약 (동시에 일하는 작업자는 이 절만 보고 맞춘다)

### 명령 표 (`dispatch` 안)

| 이름 | 인자 | 결과 | 오류 code |
|---|---|---|---|
| `doc_find` | `{ docId, query }` | `FindResult` | `UNKNOWN_DOC`, `NOT_READY`, `BAD_ARGS`(256자 초과), `ENGINE_PANIC` |
| `doc_find_rects` | `{ docId, ranges: FindRange[] }` (0~64개) | `FindRects`(범위마다 네모 열, 맞지 않는 범위는 `[]`) | `UNKNOWN_DOC`, `NOT_READY`, `BAD_ARGS`(65개 이상), `ENGINE_PANIC` |
| `doc_edit` | M2 그대로, `EditCmd`에 `ReplaceRange`가 더해진다 | `EditResult` | M2 그대로(`BAD_POSITION`, `PART_LOCKED`, `NOT_EDITABLE`, `EDIT_FAILED` …) |

새 오류 코드는 없다.

### Rust 타입 (`crates/bitgeul-core/src/protocol.rs`, camelCase)

```rust
// EditCmd에 변형 하나를 더한다
/// 한 문단 안 `[start, end)`를 `text`로 바꾼다. `expect`는 그 범위의 지금 글(어긋나면 BAD_POSITION).
#[serde(rename_all = "camelCase")]
ReplaceRange { start: TextPos, end: TextPos, text: String, expect: String },

pub const FIND_MAX_MATCHES: usize = 2000;
pub const FIND_RECTS_MAX: usize = 64;
pub const FIND_QUERY_MAX_CHARS: usize = 256;

pub struct FindArgs { pub doc_id: DocId, pub query: String }                         // Deserialize
pub struct FindMatch {
    pub start: TextPos, pub end: TextPos,
    /// 찾은 자리의 지금 글(찾을 말과 대소문자가 다를 수 있다). `ReplaceRange.expect`로 그대로 돌려보낸다.
    pub text: String,
    pub page: Option<u32>, pub last_page: Option<u32>,
    pub locked: bool,
}
pub struct FindResult { pub doc_id: DocId, pub revision: u64, pub total: u32, pub truncated: bool, pub matches: Vec<FindMatch> }
pub struct FindRange { pub start: TextPos, pub end: TextPos }                         // Serialize + Deserialize
pub struct FindRectsArgs { pub doc_id: DocId, pub ranges: Vec<FindRange> }           // Deserialize
pub struct FindRects { pub doc_id: DocId, pub revision: u64, pub rects: Vec<Vec<SelRect>> }
```

### TypeScript 타입 (`ui/src/lib/protocol.ts`, Rust와 한 글자도 다르지 않게)

```ts
export type EditCmd = /* M2 넷 */
  | { kind: 'ReplaceRange'; start: TextPos; end: TextPos; text: string; expect: string };
export const FIND_MAX_MATCHES = 2000;
export const FIND_RECTS_MAX = 64;
export const FIND_QUERY_MAX_CHARS = 256;
export interface FindMatch { start: TextPos; end: TextPos; text: string; page: number | null; lastPage: number | null; locked: boolean }
export interface FindResult { docId: DocId; revision: number; total: number; truncated: boolean; matches: FindMatch[] }
export interface FindRange { start: TextPos; end: TextPos }
export interface FindRects { docId: DocId; revision: number; rects: SelRect[][] }
export interface Backend { /* M2 것 + */
  docFind(docId: DocId, query: string): Promise<FindResult>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
}
// 가드: isFindResult, isFindRects. isEditCmd가 ReplaceRange를 받는다.
```

대표 JSON(`tests/contract/find_result.json`, `find_rects.json`, `edit_cmds.json`에 더함):

```json
{"docId":"d1","revision":3,"total":2501,"truncated":true,"matches":[
 {"start":{"section":0,"para":4,"offset":3,"cell":[]},"end":{"section":0,"para":4,"offset":5,"cell":[]},
  "text":"시험","page":0,"lastPage":0,"locked":false}]}
{"kind":"ReplaceRange","start":{…},"end":{…},"text":"검사","expect":"시험"}
```

### 글귀 (화면부 `ui/src/lib/find/findText.ts`, 글자 그대로)

| 쓰는 곳 | 글 |
|---|---|
| 차례(없음) | `없음` |
| 차례(찾는 중) | `…` |
| 바꾼 뒤 알림 | `{n}곳을 바꿨습니다.` + (잠긴 곳 k>0) ` 잠긴 {k}곳은 그대로입니다.` |
| 바꿀 곳 없음 | `바꿀 수 있는 곳이 없습니다.` + (k>0) ` 잠긴 {k}곳은 그대로입니다.` |
| 넘침 바꾸기 뒤 덧붙임 | ` 남은 곳은 다시 찾았습니다.` |
| 문서가 바뀜 | `문서가 바뀌어 다시 찾았습니다. 확인하고 Enter를 다시 눌러 주세요.` |
| 화면 읽기(aria-live) | `{total}곳을 찾았습니다.` / `찾은 곳이 없습니다.` / `{i}번째, 모두 {total}곳` |
| 막대 안내(찾기) | `따옴표 안의 말을 찾습니다. Enter 다음, Shift+Enter 앞, Esc 닫기.` |
| 막대 안내(바꾸기) | `둘째 따옴표의 말로 바꿉니다. 찾은 곳을 누르면 빼거나 넣습니다. Enter로 바꿉니다.` |
| 막대 이름표(바꾸기) | `바꾸기` |

## 파일 구조

```
crates/bitgeul-core/
  src/protocol.rs            ReplaceRange, Find* 타입 (T1)
  src/engine/edit.rs         ReplaceRange 검사·실행·Undo::Unreplace (T1 자리, T2 채움)
  src/engine/cell.rs         칸 바꾸기 (T1 자리, T2 채움)
  src/engine/mod.rs          pos_locked, check_locks 정리, touched_paras (T1 자리, T2 채움), find 모듈 등록 (T3)
  src/engine/find.rs         걷기·맞추기·길잡이·네모 (T3)
  src/session/{mod.rs,worker.rs}  Job::Find, Job::FindRects (T3)
  src/commands.rs            doc_find, doc_find_rects (T3)
  tests/replace.rs (T2)  tests/find.rs (T3)  tests/contract.rs·tests/contract/*.json (T1)
  examples/find_perf.rs (T10)  Cargo.toml [[test]] replace·find (T1), [[example]] find_perf (T10)
ui/src/lib/
  protocol.ts protocol.test.ts backend.ts backend.fake.ts(자리)   (T1)
  backend.fake.ts backend.fake.test.ts   가짜 찾기 모형 (T5)
  find/findQuery.ts(+test) find/findText.ts(+test)   (T4)   keys.ts(+test) 'find' (T4)
  find/findSession.svelte.ts(+test)       (T6)
  find/FindOverlay.svelte(+test) edit/geometry.ts(+test) theme/theme.ts(+theme.test.ts) view/DocView.svelte   (T7)
  edit/intentQueue.ts(+test) edit/editor.svelte.ts(+test)   (T8)
  chrome/InputBar.svelte chrome/inputMode.ts docs/docs.svelte.ts(+test) App.svelte   (T9)
ui/e2e/find.spec.ts  docs/dev/M3-측정.md  README.md   (T10)
```

## 작업 묶음과 순서

| 줄기 | 순서 (권장 모델) | 같이 돌릴 수 있는 것 |
|---|---|---|
| 처음 | T1 규약·뼈대 (sonnet) | 혼자 |
| 핵심부 (주 작업 폴더, 한 번에 하나) | T2 ReplaceRange (opus) → T3 찾기 엔진·명령 (opus) | 화면부 줄기 전부와 같이 |
| 화면부 A | T4 막대 해석·글귀·Ctrl+F (sonnet) | T1 뒤 아무 때나. T5·T8과 같이 |
| 화면부 B | T5 가짜 찾기 모형 (sonnet) → T6 찾기 세션 (opus) → T7 종이 위 표시 (sonnet) | T5는 T4·T8과 같이. T6은 T4 뒤(글귀·해석을 씀) |
| 화면부 C | T8 편집 세션의 묶음 바꾸기 (sonnet) | T1 뒤 아무 때나(`edit/`만 만진다) |
| 잇기 | T9 막대·앱 잇기 (opus) | T4·T6·T7·T8 뒤 |
| 마지막 | T10 e2e·측정·문서 (opus) | T2·T3·T9 뒤 |

| 작업 | 먼저 끝나야 하는 것 | 만지는 파일이 겹치는 작업 |
|---|---|---|
| T1 | — | T2(edit.rs·cell.rs·mod.rs 자리), T5(backend.fake.ts) |
| T2 | T1 | T3(mod.rs) |
| T3 | T2 | — |
| T4 | T1 | T9(inputMode는 T9) |
| T5 | T1 | — |
| T6 | T4, T5 | — |
| T7 | T6 | — |
| T8 | T1 | — |
| T9 | T4, T6, T7, T8 | — |
| T10 | T2, T3, T9 | — |

---

### Task 1: 규약 타입·계약 파일·컴파일 자리

**Files:**
- Modify: `crates/bitgeul-core/src/protocol.rs`, `crates/bitgeul-core/Cargo.toml`(`[[test]] name = "replace"`, `name = "find"`, 둘 다 `required-features = ["testkit"]`)
- Create: `crates/bitgeul-core/tests/replace.rs`, `tests/find.rs`(`//! T2가 채운다.` / `//! T3가 채운다.` 한 줄), `tests/contract/find_result.json`, `tests/contract/find_rects.json`
- Modify: `tests/contract.rs`, `tests/contract/edit_cmds.json`(ReplaceRange 하나 더함)
- Modify(컴파일 자리만): `src/engine/edit.rs`(`positions`·`start_pos`·`is_noop`·`precheck`에 `ReplaceRange` 갈래, `precheck`는 `Err(bad_position())`), `src/engine/cell.rs`(`exec`의 match에 `ReplaceRange => Err(EngineError::bad_position())`), `src/engine/mod.rs`(`touched_paras`에 `ReplaceRange { start, .. } => (start.section, vec![start.para])`), `src/engine/history.rs`는 고치지 않는다
- Modify: `ui/src/lib/protocol.ts`, `ui/src/lib/protocol.test.ts`, `ui/src/lib/backend.ts`, `ui/src/lib/backend.fake.ts`(새 메서드 둘은 `BackendError('NOT_READY')`로 거절 — T5가 채운다)

**Interfaces:**
- Produces: "명령 규약"의 Rust·TS 타입 전부, `isFindResult(v): v is FindResult`, `isFindRects(v): v is FindRects`, `Backend.docFind`, `Backend.docFindRects`.

- [ ] **Step 1: 시험 먼저**
```rust
// tests/contract.rs
#[test] fn find_result_matches_json() {
    let v: FindResult = serde_json::from_str(include_str!("contract/find_result.json")).unwrap();
    assert_eq!((v.total, v.truncated, v.matches.len()), (2501, true, 1));
    assert_eq!(v.matches[0].last_page, Some(0));
    assert_eq!(serde_json::to_value(&v).unwrap(), json_file("find_result.json"));
}
#[test] fn find_rects_matches_json() { /* rects[0].len()==2(두 쪽), rects[1].is_empty() */ }
#[test] fn edit_cmds_roundtrip() { /* 기존 + ReplaceRange: kind == "ReplaceRange", expect 키가 있음 */ }
#[test] fn find_args_shapes() {
    let a: FindRectsArgs = serde_json::from_str(r#"{"docId":"d1","ranges":[]}"#).unwrap();
    assert!(a.ranges.is_empty());
    assert!(serde_json::from_str::<FindArgs>(r#"{"docId":"d1"}"#).is_err());
}
```
```ts
// protocol.test.ts
test('find contract files pass guards', () => {
  expect(isFindResult(findResultJson)).toBe(true);
  expect(isFindRects(findRectsJson)).toBe(true);
  expect(isFindResult({ ...findResultJson, matches: [{ ...findResultJson.matches[0], lastPage: undefined }] })).toBe(false);
  expect(isEditCmd(editCmdsJson.find((c) => c.kind === 'ReplaceRange'))).toBe(true);
  expect(isEditCmd({ kind: 'ReplaceRange', start: P, end: P, text: 'a' })).toBe(false); // expect 없음
});
```
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test contract`, `pnpm -C ui test protocol` → 실패 확인.
- [ ] **Step 3: 구현.** 타입과 가드, 계약 파일, 컴파일 자리. `FindMatch`·`FindResult`·`FindRects`는 `Serialize + Deserialize`(계약 시험이 읽는다).
- [ ] **Step 4:** `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features --all-targets -- -D warnings`, `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `규약: 찾기·바꾸기 타입과 ReplaceRange`

---

### Task 2: `ReplaceRange` — 실행, 글자 모양 잇기, 되돌리기, 잠김 한 곳

**Files:**
- Modify: `src/engine/edit.rs`, `src/engine/cell.rs`, `src/engine/mod.rs`
- Test: `tests/replace.rs`

**Interfaces:**
- Consumes: rhwp `replace_text_inheriting_char_shapes_native`, `get_text_range_native`, `get_char_shape_runs_native`, `set_char_shape_runs_native`, `delete_text_native`, `insert_text_native`, `get_text_in_cell_by_path`, `get_char_shape_runs_in_cell_by_path_native`, `set_char_shape_runs_in_cell_by_path_native`, `insert_text_in_cell_by_path`, `delete_text_in_cell_by_path`, `rhwp::model::paragraph::CharShapeRun`.
- Produces:
```rust
// engine/edit.rs
pub(crate) enum Undo { /* M2 다섯 + */ Unreplace { start: TextPos, end: TextPos, old: Piece } }
/// `[start, end)` 안쪽(양 끝 제외)에 컨트롤이 붙어 있는가.
pub(crate) fn control_inside(p: &Paragraph, start: u32, end: u32) -> bool;
// precheck: ReplaceRange는 같은 컨테이너·같은 가장 안쪽 문단·start.offset < end.offset·text에 \t 말고 제어 글자 없음
// validate: 범위 안, 지금 글 == expect, !control_inside (본문은 여기서, 칸은 cell::validate)
// exec(ReplaceRange) → Applied { forward, undo: Unreplace{start, end: start+새 글 길이, old}, caret: start+새 글 길이 }
// exec_undo(Unreplace): 새 글 지우고 old.text 넣고 old.runs 입힘 → start + old 길이
// engine/cell.rs
pub(crate) fn exec_replace(core: &mut DocumentCore, journal: &mut EditJournal, start: &TextPos, end: &TextPos, text: &str) -> Result<Applied, EngineError>;
/// 옛 구간 JSON(오프셋 a 기준)을 새 글 길이 n에 맞춰 자리대로 이은 구간 JSON(오프셋 a 기준). 옛 구간이 비면 None.
pub(crate) fn inherit_runs(old_runs: &str, at: u32, new_len: u32) -> Result<Option<String>, EngineError>;
// engine/mod.rs
/// 자리 하나를 지금 고칠 수 없는가(잠긴 원본 단위). 칸 자리는 품은 최상위 문단으로 본다. 지도 밖 번호는 잠김.
/// 잠금 알갱이를 바꾸는 작업은 이 함수 속만 바꾼다.
pub(crate) fn pos_locked(&self, base: &PreserveBase, pos: &TextPos) -> bool;
// check_locks는 touched_paras의 문단마다 pos_locked를 부른다(오류 모양·문구는 지금 그대로: part_locked(section, 원본 번호)).
#[cfg(feature = "testkit")] pub fn pos_locked_for_test(&mut self, pos: &TextPos) -> Result<bool, EngineError>; // ensure_base 뒤 pos_locked
```
  `UndoView`에 `Unreplace { start: TextPos, end: TextPos, old: PieceView }`.

- [ ] **Step 1: 시험 먼저** — `tests/replace.rs`. 도움 함수: `body(p, o)`, `runs(e, p, a, b) -> String`(`get_char_shape_runs_native`), `bold(e, p, a, b)`(`apply_char_format_native(.., r#"{"bold":true}"#)`를 `core_for_test`가 아닌 시험 전용 `&mut` 접근으로 — 없으면 이 Task가 `#[cfg(feature="testkit")] pub fn core_mut_for_test(&mut self) -> &mut DocumentCore`를 더한다).
```rust
#[test] fn replace_in_body_changes_text_and_caret() {
    // Plain{pages:1} 문단 0 "빛글 시험 1-1"
    let r = e.apply(&[replace(body(0,3), body(0,5), "검사", "시험")], 0).unwrap();
    assert_eq!(text(&e, 0), "빛글 검사 1-1");
    assert_eq!(r.caret.pos, body(0, 5));
    assert_eq!(e.revision(), 1);
}
#[test] fn replace_matches_rhwp_rule_in_body() {
    // 두 엔진에 "가나다라마바" 넣고 0..3 굵게. 하나는 우리 ReplaceRange("다라"→"XYZ"), 하나는 rhwp replace_text_native.
    assert_eq!(runs(&ours, 1, 0, 7), runs(&theirs, 1, 0, 7));
}
#[test] fn replace_in_cell_follows_same_rule() {
    // Table 고정 문서 칸0 문단 글 "칸1" 뒤에 "가나다라마바"를 넣고 칸 안 0..3 굵게, "다라"→"XYZ".
    // 같은 글·같은 굵게를 본문 문단에도 만들어 본문 ReplaceRange 결과의 구간과 id 열이 같다.
    assert_eq!(cell_ids(&e), body_ids(&e));
}
#[test] fn undo_restores_text_and_char_shapes() {
    let before = runs(&e, 1, 0, 6);
    e.apply(&[replace(body(1,2), body(1,4), "XYZW", "다라")], 0).unwrap();
    e.undo(10).unwrap().unwrap();
    assert_eq!((text(&e, 1), runs(&e, 1, 0, 6)), ("가나다라마바".into(), before));
    e.redo(20).unwrap().unwrap();
    assert_eq!(text(&e, 1), "가나XYZW마바");
}
#[test] fn replace_all_is_one_undo_step_without_fragments() {
    // Plain{pages:60}: 600문단 모두 "시험"→"검사"를 뒤에서부터 한 요청. 문단 0은 구역 정의 컨트롤이 있다.
    e.apply(&cmds_reversed, 0).unwrap();
    assert!(all_texts(&e).iter().all(|t| !t.contains("시험")));
    assert!(e.last_applied_for_test().iter().all(|a| matches!(a.undo, UndoView::Unreplace { .. })));
    e.undo(10).unwrap().unwrap();
    assert!(all_texts(&e).iter().all(|t| t.contains("시험")));
    assert!(e.undo(20).unwrap().is_none(), "되돌리기 한 번에 모두");
}
#[test] fn replace_refuses_when_text_differs() {
    let bytes = e.core_for_test().export_hwp_native().unwrap();
    let err = e.apply(&[replace(body(0,3), body(0,5), "검사", "시엄")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadPosition);
    assert_eq!((e.revision(), e.core_for_test().export_hwp_native().unwrap()), (0, bytes));
}
#[test] fn replace_rejects_bad_shapes() {
    // 문단을 넘음, start == end, start > end, 칸·본문 섞임, text에 "\n" → 모두 BadPosition, 문서 그대로.
}
#[test] fn replace_refuses_range_over_control() {
    // object_fixture(ObjectKind::Table): 표가 붙은 문단에서 표 자리를 안쪽에 품는 범위 → BadPosition. 경계에 닿기만 하면 된다.
}
#[test] fn replace_with_empty_text_deletes() { /* "시험"→"" → "빛글  1-1", 되돌리면 복구 */ }
#[test] fn locked_paragraph_is_refused_and_pos_locked_agrees() {
    let mut e = DocEngine::open(&locked_hwp_fixture()).unwrap();
    assert!(e.pos_locked_for_test(&body(1, 0)).unwrap());
    assert!(!e.pos_locked_for_test(&body(0, 0)).unwrap());
    let err = e.apply(&[replace(body(0,3),body(0,5),"검사","시험"), replace(body(1,3),body(1,5),"검사","시험")], 0).unwrap_err();
    assert_eq!(err.code, ErrorCode::PartLocked);
    assert_eq!(text(&e, 0), "빛글 시험 1-1", "통째로 거절");
}
#[test] fn pos_locked_follows_journal() { /* 문단 0을 나눠 새 문단이 생긴 뒤 잠긴 원본 문단 1은 지금 문단 2: pos_locked(2)==true, pos_locked(1)==false(새 문단) */ }
```
  `inherit_runs` 단위 시험(`cell.rs` 안 `#[cfg(test)]`): 옛 `[(0,1,A),(1,2,B)]` at 0, n=3 → `[(0,1,A),(1,3,B)]`; n=1 → `[(0,1,A)]`; 옛 빈 열 → `None`.
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test replace` → 실패 확인.
- [ ] **Step 3: 구현.** 핵심 결정:
  - 옛 글·구간은 rhwp를 부르기 전에 잡는다(`capture`와 같은 길, 조각은 쓰지 않는다).
  - 칸의 `set_char_shape_runs_in_cell_by_path_native`는 새 글이 빌 때 부르지 않는다. 옛 구간이 빈 문단(글자 모양 없음)은 넣은 글을 그대로 둔다.
  - `history::record`의 묶기는 넣기만 묶으므로 손대지 않는다.
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features`, clippy 통과(기존 `edit_body`·`edit_cell`·`history` 시험이 그대로 통과해야 한다).
- [ ] **Step 5: 커밋** `핵심부: ReplaceRange(글자 모양 잇기·한 번에 되돌리기)와 자리 잠김 함수`

---

### Task 3: 찾기 엔진과 명령

**Files:**
- Create: `src/engine/find.rs`
- Modify: `src/engine/mod.rs`(`pub mod find;`, `page_index` 칸 하나), `src/session/mod.rs`, `src/session/worker.rs`, `src/commands.rs`
- Test: `tests/find.rs`, `tests/commands.rs`(두 명령 연결)

**Interfaces:**
- Consumes: T2 `pos_locked`, `edit::control_inside`, `DocEngine::select`, `ensure_base`, `clear_composition`, rhwp `get_position_of_page_native`.
- Produces:
```rust
// engine/find.rs
pub(crate) fn fold(c: char) -> char;
/// 접은 찾을 말이 `text`에 나오는 겹치지 않는 [시작, 끝) 스칼라 범위. 글자 묶음을 가르는 것은 뺀다.
pub(crate) fn matches_in(text: &str, folded_query: &[char]) -> Vec<(u32, u32)>;
impl DocEngine {
    pub fn find(&mut self, query: &str) -> Result<FindResult, EngineError>;          // doc_id는 비워 둔다
    pub fn find_rects(&mut self, ranges: &[FindRange]) -> Result<FindRects, EngineError>;
}
// session/mod.rs
pub fn find(&self, id: &str, query: String) -> Result<FindResult, ErrorCode>;
pub fn find_rects(&self, id: &str, ranges: Vec<FindRange>) -> Result<FindRects, ErrorCode>;
// worker.rs
Job::Find { query: String, reply: Reply<FindResult> }, Job::FindRects { ranges: Vec<FindRange>, reply: Reply<FindRects> }
```
  `Job::refuse`에 두 갈래를 더한다. `Find`는 기준을 만들거나 조합을 비워 상태가 바뀔 수 있으므로 `Edit`처럼 `publish`를 부른다. 길이 검사(`FIND_QUERY_MAX_CHARS`, `FIND_RECTS_MAX`)는 `commands.rs`에서 `BAD_ARGS`.

- [ ] **Step 1: 시험 먼저** — `tests/find.rs`
```rust
#[test] fn finds_in_body_and_cells_in_walk_order() {
    // Table 고정 문서, "칸" → 본문 0곳 + 칸 "칸1".."칸4" + 안칸 "안칸"
    let r = e.find("칸").unwrap();
    assert_eq!(r.total as usize, r.matches.len());
    let order: Vec<_> = r.matches.iter().map(|m| (m.start.para, m.start.cell.clone())).collect();
    assert_eq!(order, walk_order_expected); // text_walk 차례(칸0 문단 → 칸0 안 표 → 칸1 …)
    assert!(r.matches.iter().all(|m| m.text == "칸"));
}
#[test] fn query_is_literal() { /* 문단에 "a.*(b" 넣고 ".*(" → 1곳, "a.b" → 0곳 */ }
#[test] fn case_fold_keeps_scalar_offsets() {
    // "İstanbul Hello" 넣고 "hello" → start.offset == 9 (İ가 접혀도 번호가 밀리지 않는다), text == "Hello"
}
#[test] fn matches_never_split_graphemes() {
    // "e\u{301}x 👍🏽 한" 넣고 "e" → 0곳, "👍" → 0곳, "👍🏽" → 1곳, "\u{1112}"(분해 ㅎ) → 0곳
}
#[test] fn query_with_newline_or_empty_finds_nothing() { /* "" 와 "시\n험" → total 0 */ }
#[test] fn caps_matches_and_counts_all() {
    // Plain{pages:250} "시험" = 2500곳
    let r = e.find("시험").unwrap();
    assert_eq!((r.total, r.truncated, r.matches.len()), (2500, true, FIND_MAX_MATCHES));
}
#[test] fn locked_and_view_only_marked() {
    let r = DocEngine::open(&locked_hwp_fixture()).unwrap().find("시험").unwrap();
    assert_eq!(r.matches.iter().filter(|m| m.locked).count(), 1);
    assert!(r.matches[1].locked);
    let mut all = DocEngine::open(&all_locked_hwpx_fixture()).unwrap();
    // 기준을 만들다 보기만으로 바뀐다: 모두 locked, 그 뒤 editability().editable == false, 다시 찾아도 모두 locked
    assert!(all.find("시험").unwrap().matches.iter().all(|m| m.locked));
    assert!(!all.editability().editable);
    assert!(all.find("시험").unwrap().matches.iter().all(|m| m.locked));
}
#[test] fn match_over_control_is_locked() { /* object_fixture(Table): 표 자리를 품는 곳 locked, 문서는 고칠 수 있음 */ }
#[test] fn page_hints_cover_true_pages() {
    // Plain{pages:5} 각 찾은 곳의 find_rects 네모 쪽이 [page, lastPage] 안
}
#[test] fn match_across_page_break() {
    // Plain{pages:2} 1쪽 마지막 문단(9) 끝에 "가"×N(1쪽을 넘쳐 2쪽으로 이어질 만큼, 시험이 N을 정해 page_count 그대로·문단 9가 두 쪽임을 확인)과 "경계말"을
    // 쪽 끝에 걸치게 넣는다. "경계말" 찾기 → page == 0, lastPage == 1, find_rects 네모의 쪽이 {0, 1} 둘 다.
}
#[test] fn rects_for_stale_range_are_empty() {
    let r = e.find_rects(&[good, FindRange { start: body(99, 0), end: body(99, 1) }]).unwrap();
    assert!(!r.rects[0].is_empty() && r.rects[1].is_empty());
}
#[test] fn find_clears_composition_first() {
    e.compose(&body(0, 0), "임시").unwrap();
    let r = e.find("빛글").unwrap();
    assert!(!e.is_composing());
    assert_eq!(r.matches[0].start, body(0, 0)); // 임시 글이 없는 문서 기준
    assert_eq!(r.revision, e.revision());
}
#[test] fn find_builds_base_once() { /* 고치기 전 find 뒤 base_for_test().is_some(), 다음 apply가 base를 다시 만들지 않는다(Arc::ptr_eq) */ }
```
  `tests/commands.rs`: `doc_find_roundtrip`(JSON 키 `lastPage`·`truncated`), `doc_find_rejects_long_query`(257자 → `BAD_ARGS`), `doc_find_rects_rejects_65`(→ `BAD_ARGS`), `doc_find_status_after_view_only_switch`(all-locked hwpx: `doc_find` 뒤 `doc_status`의 `editable.editable == false`).
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test find --test commands` → 실패 확인.
- [ ] **Step 3: 구현.** 핵심 결정:
  - `find` 순서: 조합 비우기 → (고칠 수 있으면) 기준 확보(`ensure_base`, 실패면 보기만으로 바뀌고 계속) → 쪽 길잡이 표(수정 번호가 같으면 재사용) → 걷기.
  - 문단마다 `para.text`를 한 번 접는다(`Vec<char>`). 맞추기는 단순 앞에서부터 비교(찾을 말 ≤ 256자, 조사 F2에서 우리 걷기 34만 자 7.9ms).
  - 글자 묶음 경계는 문단 글에서 `grapheme_indices`로 한 번 모은 스칼라 경계 집합으로 본다(맞은 것이 있을 때만 모은다).
  - 2,000곳 뒤로는 자리를 만들지 않고 수만 센다.
  - `find_rects`: 범위마다 `select(start, end)`. `BAD_POSITION`이면 `[]`, 다른 오류는 그대로 올린다.
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features`, clippy 통과.
- [ ] **Step 5: 커밋** `핵심부: 찾기(doc_find)와 찾은 곳 네모(doc_find_rects)`

---

### Task 4: 막대 해석, 글귀, Ctrl/Cmd+F

**Files:**
- Create: `ui/src/lib/find/findQuery.ts`, `findQuery.test.ts`, `ui/src/lib/find/findText.ts`, `findText.test.ts`
- Modify: `ui/src/lib/keys.ts`, `keys.test.ts`

**Interfaces:**
- Produces:
```ts
// findQuery.ts
export interface FindQuery { find: string; replace: string | null }
/** 찾기 방식이 아니면 null. 찾을 말이 비면 { find: '', replace: null }. */
export function parseFindQuery(raw: string): FindQuery | null;
/** Ctrl/Cmd+F가 막대에 넣을 값: '"' + (한 문단 안 선택 글이면 그 글). 줄바꿈이 든 글·null은 버린다. */
export function findBarValue(selected: string | null): string;
// findText.ts
export function countText(current: number, total: number, state: 'idle' | 'searching' | 'ready'): string; // '3 / 12' '없음' '…' ''
export function liveText(current: number, total: number, stepped: boolean): string;
export function replacedNotice(replaced: number, locked: number, more: boolean): string;
export function nothingToReplaceNotice(locked: number): string;
export const STALE_NOTICE: string;
// keys.ts
export type KeyAction = /* 기존 */ | 'find';   // Mod+F (Shift 없이)
```
- [ ] **Step 1: 시험 먼저**
```ts
test.each([
  ['"시험', { find: '시험', replace: null }],
  ['"시험"', { find: '시험', replace: null }],
  ['“시험” “검사”', { find: '시험', replace: '검사' }],
  ['"시험" "', { find: '시험', replace: '' }],
  ['"시험" ""', { find: '시험', replace: '' }],
  ['"시험" 나머지', { find: '시험', replace: null }],
  [`'그가 "왔다"' '갔다'`, { find: '그가 "왔다"', replace: '갔다' }], // quotes inside find text
  ['"a.*(b"', { find: 'a.*(b', replace: null }],
  ['  "앞 공백', { find: '앞 공백', replace: null }],
  ['"', { find: '', replace: null }],
])('parse %s', (raw, want) => expect(parseFindQuery(raw)).toEqual(want));
test('not find mode', () => expect(parseFindQuery('/인쇄')).toBeNull());
test('bar value', () => {
  expect(findBarValue('빛글')).toBe('"빛글');
  expect(findBarValue('둘\n줄')).toBe('"');
  expect(findBarValue(null)).toBe('"');
});
test('count text', () => {
  expect(countText(2, 12, 'ready')).toBe('3 / 12');
  expect(countText(0, 12345, 'ready')).toBe('1 / 12,345');
  expect(countText(-1, 0, 'ready')).toBe('없음');
  expect(countText(-1, 0, 'searching')).toBe('…');
});
test('notices', () => {
  expect(replacedNotice(10, 2, false)).toBe('10곳을 바꿨습니다. 잠긴 2곳은 그대로입니다.');
  expect(replacedNotice(10, 0, false)).toBe('10곳을 바꿨습니다.');
  expect(replacedNotice(2000, 0, true)).toBe('2,000곳을 바꿨습니다. 남은 곳은 다시 찾았습니다.');
  expect(nothingToReplaceNotice(3)).toBe('바꿀 수 있는 곳이 없습니다. 잠긴 3곳은 그대로입니다.');
});
// keys.test.ts
test('Mod+F is find, also in Korean input', () => {
  expect(keyAction({ key: 'f', ctrlKey: true, metaKey: false, shiftKey: false, isComposing: false }, false)).toBe('find');
  expect(keyAction({ key: 'ㄹ', code: 'KeyF', ctrlKey: false, metaKey: true, shiftKey: false, isComposing: false }, true)).toBe('find');
  expect(keyAction({ key: 'F', ctrlKey: true, metaKey: false, shiftKey: true, isComposing: false }, false)).toBeNull();
});
```
- [ ] **Step 2:** `pnpm -C ui test find keys` → 실패 확인.
- [ ] **Step 3: 구현.** 따옴표 갈래 표는 `inputMode.ts`의 `QUOTES`와 같은 여섯 글자.
- [ ] **Step 4:** `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 찾기 막대 해석·글귀·Ctrl+F`

---

### Task 5: 가짜 백엔드의 찾기 모형

**Files:**
- Modify: `ui/src/lib/backend.fake.ts`, `ui/src/lib/backend.fake.test.ts`

**Interfaces:**
- Consumes: T1 타입.
- Produces: `FakeBackend.docFind`, `docFindRects`, `applyCmd`의 `ReplaceRange`(본문 문단만, `expect` 어긋나면 `BAD_POSITION`), 시험 손잡이 `lockParagraph(docId, para)`(그 문단을 지나는 찾은 곳은 `locked`, 그 문단을 건드리는 편집은 `PART_LOCKED`), `findCalls(docId): number`(`doc_find` 부른 수). 대소문자 접기·글자 묶음 규칙은 핵심부와 같게(`Intl.Segmenter`). 쪽 길잡이: `page = lastPage = floor(para / parasPerPage)`. 네모: 한 줄 문단 모형(`FAKE_MODEL`)으로 `x = originX + offset*charWidth`.
- [ ] **Step 1: 시험 먼저**
```ts
test('find counts, caps and marks locked', async () => {
  // 문단 2500개 "빛글 시험 n"
  const r = await fake.docFind(id, '시험');
  expect([r.total, r.truncated, r.matches.length]).toEqual([2500, true, 2000]);
  fake.lockParagraph(id, 1);
  expect((await fake.docFind(id, '시험')).matches[1].locked).toBe(true);
});
test('replace range follows expect and undoes in one step', async () => {
  await fake.docEdit(id, [rr(0, 3, 5, '검사', '시험'), rr(1, 3, 5, '검사', '시험')].reverse());
  expect(await paraTexts()).toEqual(['빛글 검사 0', '빛글 검사 1', …]);
  await fake.docUndo(id);
  expect((await fake.docFind(id, '시험')).total).toBe(2500);
  await expect(fake.docEdit(id, [rr(0, 3, 5, '검사', '시엄')])).rejects.toMatchObject({ code: 'BAD_POSITION' });
});
test('find rects per range, stale range empty', async () => { /* rects[0].length 1, page 0; 없는 문단 → [] */ });
```
- [ ] **Step 2–4:** `pnpm -C ui test backend.fake` 실패 → 구현 → `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 가짜 백엔드 찾기·바꾸기 모형`

---

### Task 6: 찾기 세션 (탭마다)

**Files:**
- Create: `ui/src/lib/find/findSession.svelte.ts`, `findSession.svelte.test.ts`

**Interfaces:**
- Consumes: T4 `parseFindQuery`, `countText`, `liveText`; T5 가짜.
- Produces:
```ts
export const FIND_DEBOUNCE_MS = 120;
/** 핵심부 doc_key(caret.rs:117)와 같은 문서 순서. */
export function docOrder(a: TextPos, b: TextPos): number;
export interface Timers { set(fn: () => void, ms: number): unknown; clear(h: unknown): void }
export type ReplacePlan =
  | { kind: 'replace'; cmds: EditCmd[]; replaced: number; locked: number; more: boolean; revision: number }
  | { kind: 'nothing'; locked: number }
  | { kind: 'stale' };
export class FindSession {
  query = $state.raw<FindQuery | null>(null);
  result = $state.raw<FindResult | null>(null);
  state = $state<'idle' | 'searching' | 'ready'>('idle');
  current = $state(-1);
  excluded = $state.raw<ReadonlySet<number>>(new Set());
  rects = $state.raw<ReadonlyMap<number, SelRect[]>>(new Map());
  live = $state('');                       // aria-live 글
  get countText(): string;
  get replacing(): boolean;                // query.replace !== null
  constructor(backend: Backend, docId: DocId, caret: () => TextPos | null, timers?: Timers);
  setInput(raw: string): void;             // 찾을 말이 바뀌면 120ms 뒤 찾기. 바꿀 말만 바뀌면 다시 찾지 않는다
  docChanged(revision: number): void;      // 결과보다 새 수정 번호면 곧바로 다시 찾기(지금 차례 번호는 범위 안이면 유지)
  step(dir: 1 | -1): number | null;        // 돌아 감기, live 갱신
  want(firstPage: number, lastPage: number): void;   // [first-1, last+1]에 길잡이가 닿고 네모를 모르는 곳, 64개씩
  rectsFor(i: number): Promise<SelRect[]>;           // 모르면 그 하나만 묻는다
  toggle(i: number): void;                 // 바꾸기 중, 잠기지 않은 곳만
  plan(editorRevision: number): ReplacePlan;         // stale이면 다시 찾기를 건다
  clear(): void;
  dispose(): void;
}
```
  길잡이가 `null`인 곳은 늘 `want` 대상(64개 한도 안에서 차례대로).
- [ ] **Step 1: 시험 먼저** (가짜 시계 `Timers`, `FakeBackend`)
```ts
test('debounces typing and finds once', async () => {
  s.setInput('"시'); s.setInput('"시험'); timers.advance(119);
  expect(fake.findCalls(id)).toBe(0);
  timers.advance(1); await settle();
  expect(fake.findCalls(id)).toBe(1);
  expect(s.countText).toBe('1 / 10');
});
test('first current is at or after caret', async () => { caret = P(4, 0); … expect(s.current).toBe(4); });
test('step wraps both ways and updates live text', () => {
  s.step(-1); expect(s.countText).toBe('10 / 10');
  s.step(1); expect(s.countText).toBe('1 / 10');
  expect(s.live).toBe('1번째, 모두 10곳');
});
test('drops results older than the revision it knows', async () => { /* 느린 첫 응답이 docChanged 뒤에 와도 버린다 */ });
test('docChanged re-finds immediately', async () => { s.docChanged(5); await settle(); expect(fake.findCalls(id)).toBe(2); });
test('changing only the replacement does not re-find', async () => { s.setInput('"시험" "검'); … findCalls 그대로 });
test('want asks matches whose page span touches view', async () => {
  // 길잡이 page 3~lastPage 4인 곳은 보이는 쪽 5~6에서도(±1) 묻는다. 64개 넘으면 두 번에 나눈다. 이미 아는 곳은 다시 묻지 않는다.
});
test('toggle ignores locked and works only in replace mode', () => { … });
test('plan builds reversed ReplaceRange with expect and skips excluded/locked', () => {
  const p = s.plan(rev);
  expect(p).toMatchObject({ kind: 'replace', replaced: 8, locked: 1 });
  expect(p.cmds[0]).toMatchObject({ kind: 'ReplaceRange', expect: '시험', text: '검사' });
  expect(docOrder(p.cmds[0].start, p.cmds[1].start)).toBeGreaterThan(0);
});
test('plan with only locked matches is empty', () => { expect(s.plan(rev)).toEqual({ kind: 'nothing', locked: 10 }); });
test('replace plan refuses when revision moved and re-finds', async () => {
  expect(s.plan(rev + 1)).toEqual({ kind: 'stale' }); await settle(); expect(fake.findCalls(id)).toBe(2);
});
test('truncated count text and replace only previewed', () => { /* total 2500 → '1 / 2,500', plan.replaced 2000, more true */ });
test('clear stops timers and forgets results', () => { … });
```
- [ ] **Step 2–4:** `pnpm -C ui test findSession` 실패 → 구현 → `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 찾기 세션(늦춰 찾기·차례·네모 묻기·바꾸기 계획)`

---

### Task 7: 종이 위 표시

**Files:**
- Create: `ui/src/lib/find/FindOverlay.svelte`, `FindOverlay.test.ts`, `ui/src/lib/theme/theme.test.ts`
- Modify: `ui/src/lib/edit/geometry.ts`, `geometry.test.ts`, `ui/src/lib/theme/theme.ts`, `ui/src/lib/view/DocView.svelte`

**Interfaces:**
- Consumes: T6 `FindSession`.
- Produces:
```ts
// geometry.ts
export interface Box { left: number; top: number; width: number; height: number }
/** 찾은 곳 하나의 화면 네모들과, 바뀔 글을 붙일 자리(마지막 네모 오른쪽 끝). 보이는 쪽이 없으면 boxes 빈 열. */
export function matchBoxes(places: PagePlace[], rects: SelRect[]): { boxes: Box[]; tail: { left: number; top: number; height: number } | null };
// theme.ts: build()가 '--find-match', '--find-current', '--find-strike'를 낸다(mark 토큰에서. tokens.json은 바꾸지 않는다). export function cssVars(key: ThemeKey): Record<string, string>
// FindOverlay.svelte props: { places: PagePlace[]; session: FindSession }
//   .find-mark(찾은 곳) .current .locked .excluded, .find-strike, .find-new(새 글), data-testid="find-mark"
//   바꾸기 중에만 잠기지 않은 .find-mark가 pointer-events: auto. pointerdown에서 stopPropagation(편집면이 커서를 옮기지 않게),
//   mousedown에서 preventDefault(막대 초점 유지), click에서 session.toggle(i).
// DocView.svelte: prop find?: FindSession | null. <FindOverlay>를 {#if editor} 밖에 둔다.
//   보이는 범위가 바뀌면 find.want(first, last). export function revealMatch(i: number): Promise<void>(rectsFor → scrollToReveal).
```
- [ ] **Step 1: 시험 먼저**
```ts
// geometry.test.ts
test('boxes on two pages', () => {
  const r = matchBoxes(places2, [{ page: 0, x: 500, y: 1080, width: 40, height: 20 }, { page: 1, x: 72, y: 72, width: 30, height: 20 }]);
  expect(r.boxes).toHaveLength(2);
  expect(r.tail).toEqual({ left: r.boxes[1].left + r.boxes[1].width, top: r.boxes[1].top, height: r.boxes[1].height });
});
test('boxes skip pages not laid out', () => { /* places에 없는 쪽 네모는 빠지고 tail은 남은 마지막 */ });
// FindOverlay.test.ts (mount, FakeBackend로 만든 세션)
test('draws current brighter and locked dim', () => { /* .current 하나, .locked 하나 */ });
test('replace preview shows strike and new text, excluded shows neither', () => { … '.find-new' 텍스트 '검사' });
test('clicking a match toggles it without moving the caret', () => {
  // pointerdown이 부모로 올라가지 않는다(부모 리스너 호출 0), click 뒤 session.excluded.has(i)
});
test('marks are not clickable in find mode', () => { /* getComputedStyle pointer-events none */ });
// theme.test.ts
test('find colors come from theme tokens', () => {
  for (const k of themeKeys) expect(Object.keys(cssVars(k))).toEqual(expect.arrayContaining(['--find-match', '--find-current', '--find-strike']));
});
```
  반짝임은 CSS `@keyframes`로, `@media (prefers-reduced-motion: reduce)`와 `:global([data-effects='plain'|'calm'])`에서 `animation: none`(M2 커서와 같은 꼴). theme.ts는 지금 변수 만드는 `build`를 내보내지 않으므로 `export function cssVars(key: ThemeKey): Record<string, string>`(= `build(tokens[key])`)를 더한다.
- [ ] **Step 2–4:** `pnpm -C ui test geometry FindOverlay theme` 실패 → 구현 → `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 찾은 곳 덧그림(지금 곳·잠김·바꾸기 미리 보기)`

---

### Task 8: 편집 세션의 묶음 바꾸기

**Files:**
- Modify: `ui/src/lib/edit/intentQueue.ts`, `intentQueue.test.ts`, `ui/src/lib/edit/editor.svelte.ts`, `editor.svelte.test.ts`

**Interfaces:**
- Produces:
```ts
// intentQueue.ts: Intent에 더함
| { kind: 'batch'; cmds: EditCmd[]; done: (r: EditResult | null, e: BackendError | null) => void }
// editor.svelte.ts
/** 명령 묶음을 줄 순서대로 한 요청으로 보낸다(선택은 지우지 않는다). 거절이면 지금처럼 recover + onRejected, done(null, e). */
applyBatch(cmds: EditCmd[]): Promise<EditResult | null>;
get revision(): number;   // 이미 있음: 마지막으로 받은 수정 번호
```
  `clear()`가 버리는 `batch`는 `done(null, null)`. 내려간(dispose) 세션은 `batch`를 받지 않는다(`null`).
- [ ] **Step 1: 시험 먼저**
```ts
test('batch is one docEdit and one onRevision(edited)', async () => { … fake.calls('doc_edit') 1, revs.at(-1).edited true });
test('batch waits behind queued typing', async () => {
  s.dispatch({ kind: 'type', text: '가' }); const p = s.applyBatch([rr]); await p;
  expect(calls.map((c) => c.cmds[0].kind)).toEqual(['InsertText', 'ReplaceRange']);
});
test('rejected batch resolves null and reports once', async () => { fake.rejectNextEdit('PART_LOCKED'); expect(await s.applyBatch([rr])).toBeNull(); expect(rejected).toHaveLength(1); });
test('batch does not erase the selection first', async () => { /* 선택이 있어도 DeleteRange가 앞에 붙지 않는다 */ });
test('cleared queue answers pending batch with null', () => { … });
```
- [ ] **Step 2–4:** `pnpm -C ui test intentQueue editor` 실패 → 구현 → `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 편집 세션 묶음 명령(모두 바꾸기용)`

---

### Task 9: 입력 막대와 앱 잇기

**Files:**
- Modify: `ui/src/lib/chrome/InputBar.svelte`, `ui/src/lib/chrome/inputMode.ts`, `ui/src/lib/docs/docs.svelte.ts`, `docs.svelte.test.ts`, `ui/src/App.svelte`
- Test: `ui/src/lib/chrome/InputBar.test.ts`(새), `docs.svelte.test.ts`

**Interfaces:**
- Consumes: T4, T6, T7(`DocView.revealMatch`, `find` prop), T8(`applyBatch`).
- Produces:
```ts
// docs.svelte.ts: DocTab.view에 bar: string ('' 시작)
// inputMode.ts: modeInfo.find.guide = 글귀 표의 찾기 안내. export const replaceInfo = { label: '바꾸기', guide: … }
// InputBar.svelte 새 props
count?: string;                          // 찾기 방식에서 이름표 대신 보인다(data-testid="find-count")
live?: string;                           // <span class="sr-only" aria-live="polite" data-testid="find-live">
onstep?: (dir: 1 | -1) => void;          // 찾기 방식(바꾸기 아님)의 Enter / Shift+Enter
onescape?: () => void;                   // Esc
export function focus(selectAll?: boolean): void;
// App.svelte
//  - InputBar bind:value={tab.view.bar}. 탭마다 FindSession(Map<DocId, FindSession>, 탭이 닫히면 dispose).
//  - value가 바뀌면 session.setInput. 찾기 방식이 아니면 session.clear.
//  - DocView에 find={session}, onEdited(rev) → session.docChanged(rev). tab.pages가 새로 오면(되돌려 다시 열기) docChanged.
//  - run('find'): 막대 초점. 찾기 방식이 아니면 값 = findBarValue(editSession()?.selectionText ?? null), 이미 찾기 방식이면 글 전체 선택.
//  - onstep: i = session.step(dir) → docView.revealMatch(i).
//  - 바꾸기 Enter: 보기 전용이면 onbar(). plan → stale: say(STALE_NOTICE) / nothing: say(nothingToReplaceNotice) / replace: applyBatch →
//    성공이면 say(replacedNotice), more면 막대를 남기고 다시 찾기, 아니면 막대 비우고 focusViewSoon(). 거절은 onEditRejected가 알린다.
//  - onescape: 막대 비우기 → session.clear → focusViewSoon.
```
- [ ] **Step 1: 시험 먼저**
```ts
// InputBar.test.ts (mount)
test('find mode shows count instead of label and live text', () => { … getByTestId('find-count').textContent === '3 / 12' });
test('Enter steps forward, Shift+Enter back, composing Enter does nothing', () => { … onstep 호출 [1, -1] });
test('replace mode Enter submits, Esc calls onescape', () => { … onsubmit 1, onescape 1 });
test('replace mode shows the 바꾸기 label and guide', () => { … });
// docs.svelte.test.ts
test('each tab keeps its own bar text', () => { t1.view.bar = '"가'; store.activate(t2.docId); expect(t2.view.bar).toBe(''); });
// App 잇기는 단위 시험 대신 T10 e2e가 본다.
```
- [ ] **Step 2–4:** `pnpm -C ui test InputBar docs` 실패 → 구현 → `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `화면: 입력 막대 찾기·바꾸기 잇기(탭마다, Ctrl+F, Esc)`

---

### Task 10: e2e 장면, 측정, 문서

**Files:**
- Create: `ui/e2e/find.spec.ts`, `crates/bitgeul-core/examples/find_perf.rs`
- Modify: `crates/bitgeul-core/Cargo.toml`(`[[example]] name = "find_perf"`, `required-features = ["testkit"]`), `docs/dev/M3-측정.md`(없으면 만들고, 있으면 "찾기·바꾸기" 절을 더한다), `README.md`

**Interfaces:**
- Consumes: 전부. e2e 도움 함수는 `ui/e2e/fixtures.ts`의 `openForEdit`, `workCopy`, `inspectFile`, `notice`, `settled`를 쓴다(fixtures.ts는 고치지 않는다. 필요한 작은 도움 함수는 spec 파일 안에 둔다).

- [ ] **Step 1: e2e** — `find.spec.ts`. 막대는 `page.getByRole('textbox', { name: '입력 막대' })`.
```ts
for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: find counts, steps and wraps`, async ({ page, request, theme }) => {
    // edit-locked.{ext}: 1쪽 10문단 "빛글 시험 1-k", 문단 1 잠김
    await bar.fill('"시험');
    await expect(count).toHaveText('1 / 10');
    await expect(page.getByTestId('find-mark')).toHaveCount(10);
    await bar.press('Enter'); await expect(count).toHaveText('2 / 10');
    await bar.press('Shift+Enter'); await bar.press('Shift+Enter'); await expect(count).toHaveText('10 / 10');
    await expect(page.getByTestId('find-live')).toHaveText('10번째, 모두 10곳');
    await bar.fill('"없는말'); await expect(count).toHaveText('없음');
    await bar.press('Escape');
    await expect(bar).toHaveValue(''); await expect(page.getByTestId('find-mark')).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
  });
  test(`${ext}: replace all skips locked and excluded, one undo brings all back`, async ({ page, request, theme }) => {
    await bar.fill('"시험" "검사"');
    await expect(page.locator('.find-mark.locked')).toHaveCount(1);
    await page.locator('[data-testid="find-mark"]:not(.locked)').nth(1).click();   // 문단 2를 뺀다
    await expect(page.locator('.find-mark.excluded')).toHaveCount(1);
    await expect(bar).toBeFocused();
    await bar.press('Enter');
    await expect(notice(page)).toHaveText('8곳을 바꿨습니다. 잠긴 1곳은 그대로입니다.');
    await expect(bar).toHaveValue('');
    await expect.poll(() => fileParas(request, path)).toEqual([P('검사',1,1), P('시험',1,2), P('시험',1,3), P('검사',1,4), …]);
    await page.keyboard.press(`${mod}+z`);
    await expect.poll(() => fileParas(request, path)).toEqual(original);
  });
}
test('Ctrl/Cmd+F puts the selection in the bar', async (…) => { /* "시험" 선택 → Mod+F → 막대 값 '"시험', 다시 Mod+F → 글 전체 선택 */ });
test('a match far away scrolls into view', async (…) => { /* long-120.hwpx: '"120-10' → 1 / 1, 마지막 쪽 슬롯이 보인다 */ });
test('tabs keep their own find', async (…) => { /* 두 문서, 탭마다 다른 막대 글과 차례 */ });
test('view-only document finds but replace shows reason', async (…) => {
  // edit-all-locked.hwpx: '"시험' → 찾은 곳 10, 모두 .locked(찾기가 기준을 만들며 보기만으로 바뀐다).
  // '"시험" "검사"' Enter → 알림 = NOT_EDITABLE_TEXT.NOT_PRESERVABLE, 파일 sha256 그대로.
});
```
- [ ] **Step 2: 측정** — `examples/find_perf.rs`: `hwp_fixture(120)`·`hwpx_fixture(120)`(1,200문단)를 열고, 각 5번 재서 가운뎃값을 찍는다: `find("시험")`(1,200곳), `find_rects` 64곳, 앞 500곳 `ReplaceRange` 한 요청(`apply`), `undo`, `redo`. release, testkit. 실행은 조율자가 한다(작업자는 돌리지 않는다).
  `docs/dev/M3-측정.md`에 넣을 표:

  | 문서 | 찾기 1,200곳 | 네모 64곳 | 500곳 바꾸기(apply 1회) | 되돌리기 | 다시 하기 | 메모 |
  |---|---|---|---|---|---|---|
  | testkit hwp 120쪽 |  |  |  |  |  |  |
  | testkit hwpx 120쪽 |  |  |  |  |  |  |

  비교 기준(조사 F3·F4): `select` 500건 hwp 175ms·hwpx 153ms, 삭제+넣기 1,000명령 hwp 39ms·hwpx 61ms, 되돌리기 92/99ms. 한계 문단도 적는다: 찾지 않는 곳(글상자·머리말·꼬리말·각주·미주·메모·수식), 문단을 넘지 않음, 정규화 안 함, 2,000곳 상한, 표·그림이 안쪽에 붙은 곳은 바꾸지 않음.
- [ ] **Step 3: README** "지금 되는 것"에 한 줄: `- 찾기와 바꾸기: 입력 막대에 따옴표로 찾고, "찾을 말" "바꿀 말"로 바꿀 곳을 종이 위에 미리 본 뒤 한 번에 바꿉니다. 되돌리기 한 번에 모두 돌아옵니다.` "아직 안 되는 것"에 `글상자·머리말·각주 안 찾기`를 더한다.
- [ ] **Step 4:** `pnpm -C ui e2e find`, `cargo test --workspace --all-features`, `pnpm -C ui check && pnpm -C ui test` 통과(조율자가 돌린다).
- [ ] **Step 5: 커밋** `찾기·바꾸기: e2e 장면, 측정, README`
