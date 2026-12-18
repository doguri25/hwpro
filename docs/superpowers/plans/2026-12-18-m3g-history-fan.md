# 빛글 M3g "지난 모습과 기록 부채" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 받은 문서를 저장할 때마다 그 저장본을 "지난 모습" 하나로 앱 보관함에 남기고(닫았다 열어도, 파일을 옮겨도 이어진다), 종이 뒤에 겹친 종이로 보이는 **기록 부채**를 펼쳐 지난 모습을 보고, 지금과 다른 곳을 종이 바깥 여백의 빛 띠로 보고, 그 모습으로 돌아간다.

**Architecture:** 핵심부는 저장 스레드가 바꿔치기에 **성공한 뒤** 저장본 바이트를 내용 기준 조각으로 나눠 앞 모습들에 없던 조각만 그 모습의 묶음 파일 `history/<문서 번호>/packs/<n>.pack` 하나에 잇대어 쓰고(fsync 한 번) `versions.jsonl`에 구간 목록 한 줄을 덧붙인다(fsync 한 번, 실패해도 저장은 성공). 보기는 관리자마다 하나인 **미리 보기 스레드**가 지난 모습 바이트를 읽기 전용 `DocEngine`으로 열어 쪽 SVG와 문단 글을 주고, 견주기는 그 문단 글을 문서의 작업 스레드로 보내 지금 문서와 문단 단위로 견준 뒤 지금 문서의 자리(쪽·y)로 답한다. 돌아가기는 지금의 "받은 원본으로 되돌리기" 길(옛 작업 스레드 끝냄 → 단계 쓰기 → 같은 `docId`로 다시 열기)을 지난 모습 번호로 일반화한다. 화면은 탭마다 `HistoryFan` 상태를 두고, 쪽 보기(`DocView`)의 지금 쪽 뒤에 겹친 종이(최대 3장)와 펼친 부채(`role="listbox"`)·바깥 여백 빛 띠를 그린다.

**Tech Stack:** M3a~M3f와 같다. Rust 2021, rhwp `=0.9.2`, `sha2`(이미 있음), Tauri 2, Svelte 5, TypeScript 5.9, Vitest, Playwright. **새 의존 없음**(조각 나눔·견주기 모두 직접 쓴다).

**Spec/근거:** `docs/PRD.md` 204행(되돌리기와 지난 모습: 닫았다 열어도 남는다)·254행(탭마다 따로)·375행(화면 요소 "기록 부채")·397행(과감한 요소 3)·406행(저장 단추 없음, 고칠 때마다 쌓는다)·479행(기록은 사용자 계정만 읽음)·"버튼을 줄이는 방법"·두 테마 절, `docs/기술문서.md` "저장" 절(자동 저장 순서·덮어쓰지 않고 묻는 경우), "지난 모습 기록"(925행~), "이름 없는 새 문서"(905행~), "앱 데이터가 놓이는 곳", 문서 세션 표의 "기록 부채 손잡이"(464행)·탭을 내릴 때(476행), `docs/design/tokens.json`의 `fan*`(겹친 종이 3장의 채움·테두리 불투명도), 앞 계획 `2026-12-16-m3f-new-document.md`의 규약과 "T2·T3가 정한 것".

**전제:** M3a~M3f가 끝난 main(`08501b6`) 위에서 실행한다. 줄 번호는 그 커밋 것이므로 함수 이름으로 찾는다. `session/*`·`protocol.rs`·`commands.rs`·`App.svelte`·`DocView.svelte`·`docs.svelte.ts`를 고치는 Task는 **앞 Task 뒤의 모양을 다시 읽고 맞출 것**.

## 계획을 쓰며 확인한 사실 (2026-12-18, main `08501b6` 소스 읽기)

| 확인한 것 | 결과 |
|---|---|
| 보관함 | `Archive`(archive.rs): 번호 `archive_id(sha) = SHA-256 앞 32자`, `history/<번호>/original`, 색인 `history/index.json`(`{original, latest, savedAtMs}`), `lookup`은 **original·latest 둘 다**로 찾는다(archive.rs:97-105). `keep_original`·`note_saved`·`read_original`·`keep_before_revert`(`before-revert-<ms>` 통파일) |
| 열 때 번호 정하기 | 작업 스레드 `open`이 `ctx.archive_info(sha)`(save.rs:572-587)로 `ArchiveInfo{id, orig_sha}`와 보관 여부를 적는다. latest로 찾았으면 받은 원본 해시를 보관본에서 다시 잰다 → **다른 폴더로 옮긴 마지막 저장본도 이미 같은 번호로 이어진다**. 새 문서(`new_doc`)는 보관함을 보지 않는다(worker.rs:395-396) |
| 저장 길 | `save_one`(save.rs:782-895): 병합 → `verify_units` → `fsio::stage` → `read_back`(바이트 같음) → `preserve::verify` → 지문 확인 → (처음이면) `keep_original`(실패하면 `Problem(ArchiveFailed)`) → `commit` → `note_saved`. 저장본 바이트는 검증 뒤 `drop(back)`(save.rs:846)으로 버린다 → 기록에 쓰려면 commit 뒤까지 들고 있어야 한다. `commit`이 주는 `DiskStamp.sha256`이 저장본 해시다 |
| 결과 적기 | `apply_outcome`(save.rs:716-778)이 `SaveTicket::finish` 안에서 `SaveInner`를 고친다. 저장 스레드는 관리자에 하나 |
| 잠금 | 1 `inner` → 2 `sched` → 3 `SaveDoc` → 4 `phase`. `ARCHIVE_LOCK`·`VERIFY_SLOT`은 1~4를 쥐지 않은 채 잡는 끝 잠금(save.rs:10-18) |
| 되돌리기(받은 원본) | `revert_original`(session/mod.rs:554-615): `save_now` → 옛 항목을 새 `DocShared`·`SaveDoc`으로 바꿔 끼우고 `retire(save=false)` → `finished` 기다림 → `write_original`(지금 파일 `keep_before_revert` → `stage`→`commit(읽은 지문)` → `note_saved`) → 같은 `docId`로 `spawn_worker(Source::Path)`. **저장 상태(`NeedsLocation`·`Problem`)를 보지 않고**, 지문은 그 순간 다시 읽은 파일 것이라 바깥에서 바뀐 파일도 덮어쓴다(mod.rs:617-640) |
| 되돌리기 시험 | `revert_original_restores_bytes`(tests/save_session.rs:422)가 `before-revert-*` 하나·같은 `docId`·`Saved`·`original_kept: true`를 본다. `revert_without_original_is_refused`(:455), 새 문서 `NO_ORIGINAL`(tests/new_doc.rs) |
| 엔진 열기 | `DocEngine::open_owned(Arc<[u8]>)`(engine/mod.rs:143) — 형식 판별·조판·쪽 정보. 취소 없음. 크기 한도는 `fsio::MAX_FILE_BYTES = 256MB`(fsio.rs:10)뿐이고 **시간·메모리 한도는 없다**. 동시 열기 수는 `OpenGate`(`OPEN_SLOTS = 2`), 스택 64MiB(`WORKER_STACK_BYTES`), `catch_unwind` |
| 쪽 그림 | `DocEngine::render_svg(page) -> Arc<str>`, 명령 `page_svg` → `PageSvg{docId,page,svg,rev}` |
| 문단 글 | `preserve::text_walk`(preserve/verify.rs:59)는 문단·칸 문단을 한 줄로 펼친다(구역·자리 없음). 견주기는 자리가 있는 걷기가 따로 필요하다 |
| 글 위치 | `TextPos{section, para, offset, cell: Vec<CellStep>}`, `DocEngine::caret_rect(&TextPos) -> Option<CaretRect{page,x,y,height}>`(caret.rs:421) |
| 편집 종류 | 찾아 바꾸기만 `EditCmd::ReplaceRange`를 보낸다(ui `findSession.svelte.ts:185`). 일지(`EditJournal`)에는 편집 종류가 없다 → 출처는 작업 스레드가 `Job::Edit`의 명령으로 가른다 |
| 시계 | `CoreConfig.clock: Arc<dyn Clock>`(`ManualClock` 시험용). 개발 서버는 실제 시계 |
| fsio | `write_atomic`(stage+commit, fsync, 새 파일 0644), `ensure_private_dir`(0700), `read_plain`, `is_plain_file`, `move_aside`. **덧붙이기 함수는 없다** |
| 오류 코드 | `ErrorCode::ALL` 38개(protocol.rs:99) |
| 화면의 부채·빛 띠 | `ui/src/lib/stage/Paper.svelte`의 겹친 종이(`ANGLES=[3.4,6.1,8.6]`, `PIVOT=[11,24,36]`, `--fan-fill-{i}`·`--fan-stroke-{i}`)와 바깥 여백 빛 띠(`.mark`, `--mark-a/b`)는 **시연 화면(`ui/src/demo/DemoApp.svelte`)에서만 쓴다**. 실제 쪽 보기는 `ui/src/lib/view/DocView.svelte`(여러 쪽 스크롤)이고 겹친 종이·빛 띠가 없다 |
| 테마 값 | `theme.ts`가 `fanFill·fanFillOp[3]·fanStroke·fanStrokeOp[3]`로 `--fan-fill-0..2`·`--fan-stroke-0..2`, `mark`로 `--mark-a/b`를 낸다 |
| 알림 | `App.svelte`의 `say(msg, ms)`는 글만(단추 없음), `p.note[role=status]` |
| 되돌리기(화면) | `EditorSession`의 `undo`는 `docUndo`가 `null`이면 아무것도 하지 않는다(editor.svelte.ts:650-657) |
| 명령 목록 | `chrome/commands.ts`의 `parseCommand`·`BarCommand`, 문서 줄 `docCommandItems` |
| 글쇠 | `keys.ts`: Ctrl/Cmd+Tab·1~9·W·O·N·S·F·확대, Alt+N. 한컴 글쇠 표는 저장소에 없다 |

## Global Constraints

- M1~M3f 것 그대로: rhwp `=0.9.2`, 화면 글·오류 문구 한국어와 코드 이름 영어, 네트워크 없음, 남의 표본을 저장소·꾸러미·이 계획에 넣지 않음(시험 문서는 `testkit`과 `doc_new`가 만든 빈 문서뿐). 작업자는 `cargo fmt`·`cargo clean`을 돌리지 않는다. 새 의존 없음.
- 작업 폴더와 커밋은 조율자가 주는 작업자 규칙이 정한다. 작업자는 자기 Files 밖 파일을 고치지 않는다.
- **화면은 경로를 다루지 않는다.** 기록 명령은 `docId`와 모습 번호만 받는다. 문서 번호(`ArchiveId`)·폴더 경로는 응답·오류·알림에 나오지 않는다(개발 명령도 수·크기만 준다).
- **기록은 저장을 막지 않는다.** 지난 모습 남기기는 바꿔치기가 성공한 뒤에만 하고, 실패하면 로그 한 줄과 `historyFailed` 표시만 남긴다(저장 상태는 `Saved`). 받은 원본 보관 실패가 저장을 막는 지금 규칙(`ArchiveFailed`)은 그대로다.
- **잠금**: 기록 폴더 하나를 읽고 쓰는 일은 새 끝 잠금 `history::doc_guard(id)`(문서 번호마다 하나) 아래에서 한다. 1~4 잠금과 `ARCHIVE_LOCK`·`VERIFY_SLOT`을 쥔 채 잡지 않고, 쥔 채 그것들을 잡지 않는다. 잠금 1~4 아래에서 파일을 읽고 쓰지 않는다(기록 수는 `SaveInner`에 사본으로 둔다).
- **권한·쓰기**: 문서 폴더·`packs/`는 `fsio::ensure_private_dir`(유닉스 0700). 묶음 파일·고쳐 쓴 `versions.jsonl`은 `fsio::write_atomic`(모습 하나에 묶음 하나, fsync 한 번), 한 줄 덧붙이기는 새 `fsio::append_line`(0600, fsync). 경로 조각은 `archive::valid_id`를 거친 번호만 쓴다.
- **바이트가 같아야 모습이다**: `segs` 구간을 차례로 이은 바이트의 SHA-256이 줄의 `sha256`과 같을 때만 읽기에 성공한다. 다르면 그 모습만 "읽을 수 없음"이고 다른 모습은 그대로 쓴다.
- **새 문서**(M3f `new_doc`)는 그 세션에서 기록을 남기지 않는다. 이름을 정해 저장한 파일을 다음에 열면 받은 문서가 되어 그때 바이트가 받은 원본이 된다.
- 사용자에게 보이는 글은 아래 "규약 · 글귀"의 것만 쓴다. 종이 안(문서 모습)에는 효과를 쓰지 않는다.
- 성능은 재서 `docs/dev/M3-측정.md`에 적는다. 막지 않되, 아래 측정 Task의 멈춤 조건에 걸리면 고치지 말고 조율자에게 알린다.
- 이번에 넣지 않는 것: 갑자기 꺼졌을 때의 편집 일지 되살리기, AI·검사 출처의 실제 사용(값만 정의), 보관함 암호화, 모두 제거(지우개) 화면, 디스크 한도 설정 화면, 축소 그림 파일(`thumbs/`), Ctrl+A·접근성 부채 정리, 이 앱에서 만든 새 문서의 그 세션 기록, 모양만 바뀐 문단을 "바뀜"으로 잡기, 기록 부채 여는 글쇠(아래 "정해 둔 것").

## Review Focus

| 걱정 | 지켜야 할 것 | 시험 (Task) |
|---|---|---|
| 기록 쓰다 꺼짐 — `versions.jsonl` 마지막 줄이 반만 | 읽을 때 그 줄만 버리고 앞 줄은 모두 쓴다. 다음 덧붙이기는 줄바꿈을 먼저 넣어 새 줄이 붙지 않는다 | `torn_last_line_is_dropped`, `append_after_torn_line_starts_new_line` (T2) |
| 기록 쓰다 꺼짐 — 묶음은 있는데 줄이 없음 | 줄 없는 묶음은 무시하고, 같은 n을 다시 쓸 때 덮이거나 다음 솎아 내기가 지운다 | `orphan_pack_is_ignored_then_overwritten_or_collected` (T2, T4) |
| 묶음 파일이 사라지거나 잘리거나 바뀜 | 그 묶음을 `segs`로 쓰는 모습만 `readable: false`·읽기 `HISTORY_UNREADABLE`, 목록·다른 모습·저장은 그대로 | `missing_pack_marks_only_its_users`, `short_pack_is_unreadable`, `altered_pack_fails_sha` (T2), `history_list_marks_unreadable` (T5) |
| 솎아 낸 모습의 묶음을 뒤 모습이 씀 | 그 줄은 "묶음만" 줄로 남고(목록에 없음, 겹침 색인에는 있음) 뒤 모습은 읽힌다 | `pruned_version_pack_kept_as_pack_only_line` (T4) |
| 같은 문서 번호를 두 탭이 씀(복사본 둘) | 덧붙이기는 문서 번호 잠금으로 한 줄씩, 섞이지 않는다. 모습 번호는 겹치지 않는다(알려진 한계: 두 복사본의 모습이 한 부채에 섞인다) | `two_copies_append_distinct_numbers` (T3) |
| 솎아 내기와 저장이 겹침 | 같은 잠금 안에서 차례로. 솎아 낸 뒤 남은 줄이 쓰는 묶음을 지우지 않는다 | `prune_and_append_interleave_keep_all_kept_readable` (T4) |
| 디스크 가득·쓰기 실패 | 저장은 `Saved`, `historyFailed: true`, 반쯤 쓴 묶음은 줄이 없으니 무시. 다음 성공에 `false` | `history_write_failure_keeps_save` (T3) |
| 돌아가기 도중 실패 | 문서 파일은 그대로(단계 쓰기 commit 전 실패), 문서는 지금 파일로 다시 열리고 `WRITE_FAILED` | `restore_write_failure_keeps_file` (T7) |
| 돌아가기와 자동 저장이 겹침 | 돌아가기는 `save_now`·`in_flight == 0`을 기다리고 옛 작업 스레드를 저장 없이 끝낸 뒤 쓴다. 돌아간 뒤 옛 편집이 새 파일에 쓰이지 않는다 | `restore_waits_inflight_autosave` (T7) |
| 바깥에서 바뀐 파일·읽기 전용·자리 필요 | 저장 상태가 `NeedsLocation`·`Problem`이거나 지금 파일 지문이 마지막에 읽고 쓴 것과 다르면 덮어쓰지 않고 `RESTORE_BLOCKED` | `restore_refuses_changed_on_disk`, `restore_refuses_needs_location` (T7) |
| 200개 넘는 기록에서 펼치기 | 목록은 한 번에 오고(줄 수는 솎아 내기로 200 안팎), 화면은 5~9장만 그린다. 축소 그림은 보이는 것만 하나씩 | `list_of_250_lines_is_fast` (T5), `renders_only_window_and_scrolls` (T11) |
| 큰 문서의 견주기 시간 | 한도(`DIFF_TIME_MS`·`DIFF_MAX_D`)를 넘으면 `tooMany`로 답한다 | `diff_gives_up_with_too_many` (T6) |
| 미리 보기 엔진이 깨진 모습에서 패닉 | 그 요청만 `HISTORY_UNREADABLE`, 미리 보기 스레드와 문서 작업 스레드는 산다 | `preview_panic_is_isolated` (T5) |
| 부채가 펼쳐진 채 탭 닫기·앱 끄기 | 탭 닫기: 부채 상태를 버리고 `history_close`. 핵심부 `close`도 그 문서의 미리 보기를 내린다. 앱 끄기: 관리자 `Drop`이 미리 보기 스레드를 멈춘다 | `close_drops_preview` (T5), `closing_tab_with_open_fan_cleans_up` (T10) |
| 새 문서 | 그 세션은 빈 목록. 이름 정해 저장한 파일을 다시 열면 그 바이트가 0번 모습 | `new_doc_has_no_history_until_reopened` (T3) |

## 규약

이 절의 이름·모양은 Task가 그대로 쓴다. 바꾸려면 조율자와 먼저 맞춘다.

### 명령

이름은 지금 규약(`page_svg`·`pic_put`처럼 대상_동작)에 맞췄다.

| 명령 | 인자 | 결과 | 오류 |
|---|---|---|---|
| `history_list` | `{ docId }` | `HistoryList` | 없는 문서 `UNKNOWN_DOC`, 여는 중 `NOT_READY`. 기록이 없으면(새 문서·처음 저장 전) 빈 목록 |
| `history_page_svg` | `{ docId, version, page }` | `HistorySvg` | 없는 모습 `BAD_ARGS`, 읽거나 열 수 없음 `HISTORY_UNREADABLE`, 쪽이 넘침 `PAGE_OUT_OF_RANGE`, 열기가 한도(`PREVIEW_WAIT`)를 넘음 `NOT_READY` |
| `history_diff` | `{ docId, version }` | `HistoryDiff` | 위와 같음 |
| `history_close` | `{ docId }` | `null` | 없는 문서도 `null`(내릴 것이 없을 뿐) |
| `history_restore` | `{ docId, version }` | `HistoryRestored` | 없는 모습 `BAD_ARGS`, 읽을 수 없음 `HISTORY_UNREADABLE`, 보기 전용 `NOT_EDITABLE`, 저장 상태가 자리 필요·문제이거나 바깥에서 바뀜 `RESTORE_BLOCKED`, 쓰기 실패 `WRITE_FAILED`(파일 그대로) |
| `doc_revert_original` (바뀜) | 그대로 | 그대로 | 그대로 + `RESTORE_BLOCKED`. 안에서 `history_restore(0)`과 같은 길이고 `before-revert-<ms>`도 그대로 남긴다 |
| `dev_history_files` (testkit) | `{ docId }` | `HistoryFilesReport` | — |
| `dev_history_shift` (testkit) | `{ docId, ms }` | `null` — 기록 줄 시각을 모두 `ms`만큼 앞당기고 곧바로 솎아 낸다 | — |
| `dev_rename_file` (testkit) | `{ path, to }` (둘 다 `work/` 아래) | `null` — 파일 옮기기(다른 이름) | `FORBIDDEN` |

모습 번호: `0` = 받은 원본(`original`), `1..` = `versions.jsonl` 줄의 `n`(늘기만 하고 다시 쓰지 않는다, 솎아 내면 빈 번호가 생긴다).

```rust
// protocol.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub enum HistorySource { Typed, Replace, Restore, Revert, Ai, Check } // Ai·Check는 아직 쓰지 않는다

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub version: u32,
    pub at_ms: u64,                    // 0번은 처음 보관한 때(original 파일의 수정 시각, 못 읽으면 0)
    pub size: u64,
    pub sources: Vec<HistorySource>,   // 정렬·중복 없음. 0번은 []
    pub original: bool,                // version == 0
    pub readable: bool,                // segs가 가리키는 묶음이 모두 있고 길이가 넉넉하다(해시 확인은 읽을 때)
    pub current: bool,                 // 지금 문서 파일과 같은 해시(맨 위 하나만)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryList { pub doc_id: DocId, pub entries: Vec<HistoryEntry> } // 새것부터, 맨 끝이 0번

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistorySvg { pub doc_id: DocId, pub version: u32, pub page: u32, pub page_count: u32, pub svg: String }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub enum DiffKind { Added, Changed, Removed }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct DiffMark { pub kind: DiffKind, pub at: TextPos, pub page: u32, pub y: f32, pub height: f32 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryDiff {
    pub doc_id: DocId, pub version: u32, pub revision: u64,  // 견준 때 지금 문서의 수정 번호
    pub too_many: bool,                                       // 한도를 넘어 줄여 답함(marks 빈 열, 수는 0)
    pub added: u32, pub changed: u32, pub removed: u32,
    pub marks: Vec<DiffMark>,                                 // 문서 차례, 최대 DIFF_MAX_MARKS
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryRestored {
    pub summary: DocSummary,   // 같은 docId, 보통 여는 중
    pub before: u32,           // 돌아가기 직전의 모습 번호(되돌리기 단추가 이 번호로 돌아간다)
    pub target_at_ms: u64,     // 돌아간 모습의 시각(알림 글)
}

#[derive(Debug, Clone, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryArgs { pub doc_id: DocId, pub version: u32 }
#[derive(Debug, Clone, Deserialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryPageArgs { pub doc_id: DocId, pub version: u32, pub page: u32 }

#[cfg(feature = "testkit")]
#[derive(Debug, Clone, Serialize)] #[serde(rename_all = "camelCase")]
pub struct HistoryFilesReport { pub lines: u32, pub packs: u32, pub pack_bytes: u64, pub has_original: bool } // lines = 목록에 나오는 줄 수
```

`DocStatus::Ready`에 두 칸을 더한다(계약 JSON 모두 갱신):

```rust
Ready { page_count, revision, editable, save, original_kept,
        /// 기록 부채에 놓일 모습 수(받은 원본 포함). 없으면 0.
        history_count: u32,
        /// 마지막 저장에서 지난 모습을 남기지 못했다(다음 성공에 false).
        history_failed: bool }
```

```ts
// ui/src/lib/protocol.ts — 위와 같은 모양(camelCase). isDocStatus의 ready 키에 'historyCount','historyFailed'를 더한다.
export type HistorySource = 'typed' | 'replace' | 'restore' | 'revert' | 'ai' | 'check';
export interface HistoryEntry { version: number; atMs: number; size: number; sources: HistorySource[]; original: boolean; readable: boolean; current: boolean }
export interface HistoryList { docId: DocId; entries: HistoryEntry[] }
export interface HistorySvg { docId: DocId; version: number; page: number; pageCount: number; svg: string }
export type DiffKind = 'added' | 'changed' | 'removed';
export interface DiffMark { kind: DiffKind; at: TextPos; page: number; y: number; height: number }
export interface HistoryDiff { docId: DocId; version: number; revision: number; tooMany: boolean; added: number; changed: number; removed: number; marks: DiffMark[] }
export interface HistoryRestored { summary: DocSummary; before: number; targetAtMs: number }
// Backend에 더함: historyList, historyPageSvg, historyDiff, historyClose, historyRestore
```

### 오류 코드 (38 → 40)

| 코드 | 문구 |
|---|---|
| `HISTORY_UNREADABLE` | `이 모습은 읽을 수 없습니다.` |
| `RESTORE_BLOCKED` | `저장할 수 없는 상태라 돌아가지 않았습니다. 저장 상태를 먼저 확인해 주세요.` |

`ErrorCode::ALL`·`tests/contract/error_codes.json`·TS `ERROR_CODES` 끝에 이 차례로 더한다.

### 자리·파일 형식

```text
<데이터 폴더>/history/<문서 번호>/      0700
  original                              받은 원본(지금 것 그대로)
  before-revert-<ms>                    받은 원본으로 되돌리기 직전 파일(지금 것 그대로)
  versions.jsonl                        0600, 모습마다 한 줄
  packs/<n>.pack                        0700 폴더. 모습 n이 새로 만든 조각을 차례로 이은 파일(새 조각이 없으면 만들지 않는다). 묶음 0 = `original`
```

`versions.jsonl` 줄(키 차례 고정, 줄 끝 `\n`). 줄은 세 가지다:

```json
{"v":1,"n":0,"sha256":"<원본 64자>","size":98304,"new":[["<64자>",40960],["<64자>",57344]]}
{"v":1,"n":3,"atMs":1765843200000,"sha256":"<64자>","size":123456,"sources":["typed"],"segs":[[0,0,40960],[3,0,8211],[0,49152,74345]],"new":[["<64자>",8211]]}
{"v":1,"n":2,"sha256":"<64자>","size":120000,"new":[["<64자>",9000]]}
```

- **원본 줄(`n:0`)**: 받은 원본(묶음 0)의 조각 표. 첫 덧붙이기 때 `original`을 한 번 나눠 모습 줄보다 먼저 쓴다(같은 덧붙이기 안, 같은 잠금). 그 뒤 저장마다 원본을 다시 나누지 않는다. 목록에 나오지 않는다. 줄이 없거나 깨졌으면 다음 덧붙이기가 다시 쓴다.
- **모습 줄**: `segs` = `[묶음 번호, 자리, 길이]` 열, 차례로 이으면 저장본. 같은 묶음에서 잇닿은 조각은 한 구간으로 합친다. `new` = 묶음 n에 든 조각의 `[해시, 길이]` 차례(자리는 앞 길이 합). 새 조각이 없으면 `new: []`이고 묶음 파일도 없다.
- **묶음만 줄**: `segs`·`atMs`·`sources`가 없다. 솎아 낸 모습 n의 묶음을 남은 모습이 아직 쓸 때 그 줄을 이 모양으로 줄여 남긴다. 목록에 나오지 않는다. **겹침 색인**: 조각 해시 → (묶음, 자리, 길이). 덧붙일 때 줄들의 `new`(원본 줄 포함)로 다시 만든다(메모리, 잠금 안에서만).
- 읽기: 줄마다 `serde_json`으로 읽고 `v == 1`, `n`이 앞 줄보다 커야 한다(원본 줄은 맨 앞). 마지막 줄이 `\n`으로 끝나지 않거나 읽히지 않으면 그 줄만 버린다. 가운데 줄이 깨졌으면 그 줄만 건너뛰고 로그 한 줄.
- 쓰는 차례: (첫 번이면 원본 줄 `append_line`) → 묶음 `packs/<n>.pack`을 `write_atomic`(fsync 한 번) → 모습 줄 `append_line`(fsync 한 번). 줄 없는 묶음(쓰다 꺼짐)은 무시되고, 같은 n을 다시 쓸 때 `write_atomic`이 덮거나 다음 솎아 내기가 지운다. 덧붙이기 함수 `fsio::append_line(path, line)`은 파일 끝이 `\n`이 아니면 `\n`을 먼저 쓰고, 한 번의 `write_all` 뒤 fsync. 같으면 남기지 않는다: 마지막 모습 줄(없으면 `original`)의 `sha256`이 새 저장본과 같으면 쓰지 않는다(`Appended::Same`).

```rust
// crates/bitgeul-core/src/history/chunk.rs — 내용 기준 나눔(기어 굴림 해시, FastCDC 꼴)
pub(crate) const CHUNK_MIN: usize = 2 * 1024;
pub(crate) const CHUNK_AVG_BITS: u32 = 13;       // 평균 약 8KiB(+최소)
pub(crate) const CHUNK_MAX: usize = 64 * 1024;
pub(crate) static GEAR: [u64; 256];              // splitmix64(씨앗 0x6269_7467_6575_6c00)로 만든 고정 표. 바꾸지 않는다
pub(crate) fn chunk_bounds(bytes: &[u8]) -> Vec<std::ops::Range<usize>>; // 빈 입력은 빈 열, 이으면 입력 전체

// crates/bitgeul-core/src/history/store.rs
pub(crate) struct Seg { pub pack: u32, pub offset: u64, pub len: u64 }  pub(crate) enum Appended { Added { n: u32 }, Same }
pub(crate) enum LineKind { Original, Version { at_ms: u64, sources: Vec<HistorySource>, segs: Vec<Seg> }, PackOnly }
pub(crate) struct VersionLine { pub n: u32, pub sha256: [u8; 32], pub size: u64, pub new: Vec<([u8; 32], u64)>, pub kind: LineKind }
pub(crate) struct HistoryStore { root: PathBuf } // <데이터 폴더>/history
impl HistoryStore {
    pub fn new(data_dir: &Path) -> HistoryStore;
    pub fn lines(&self, id: &ArchiveId) -> Vec<VersionLine>;   pub fn versions(&self, id: &ArchiveId) -> Vec<VersionLine>; // 세 가지 줄 모두 / 모습 줄만(목록·count용), 없으면 빈 열
    pub fn count(&self, id: &ArchiveId, has_original: bool) -> u32;            // has_original as u32 + 모습 줄 수
    pub fn append(&self, id: &ArchiveId, bytes: &[u8], sha: &[u8; 32], at_ms: u64, sources: &[HistorySource]) -> Result<Appended, ErrorCode>;
    pub fn read(&self, id: &ArchiveId, version: u32) -> Result<Vec<u8>, ErrorCode>; // 0 → original. 없음 BadArgs, 묶음 없음·짧음·해시 다름 HistoryUnreadable
    pub fn packs_present(&self, id: &ArchiveId, line: &VersionLine) -> bool;   // segs가 가리키는 묶음이 있고 끝까지 닿는가
    pub fn rewrite(&self, id: &ArchiveId, keep: &[VersionLine]) -> Result<(), ErrorCode>; // jsonl write_atomic
    pub fn collect_packs(&self, id: &ArchiveId) -> Result<u32, ErrorCode>;     // 어느 모습 줄의 segs도 가리키지 않는 묶음 지움, 지운 수
}
pub(crate) fn doc_guard(id: &ArchiveId) -> HistoryGuard; // 문서 번호마다 Mutex(전역 표). 끝 잠금

// crates/bitgeul-core/src/history/prune.rs
pub(crate) const KEEP_MAX: usize = 200;
pub(crate) const KEEP_DAYS: u64 = 30;
pub(crate) const DAY_MS: u64 = 86_400_000;
pub(crate) fn plan_keep(lines: &[VersionLine], now_ms: u64) -> Vec<u32>; // 남길 n(오름차순)

// crates/bitgeul-core/src/history/diff.rs
pub(crate) const DIFF_TIME_MS: u64 = 300;
pub(crate) const DIFF_MAX_D: usize = 2_000;
pub(crate) const DIFF_MAX_MARKS: usize = 500;
pub(crate) enum ParaChange { Added(usize), Changed(usize), Removed { before: usize } } // 지금 쪽 문단 차례
pub(crate) fn diff_paras(past: &[String], now: &[String], budget: Duration) -> Option<Vec<ParaChange>>; // None = 한도 넘음
```

- **솎아 내기 규칙(`plan_keep`)**: 가장 최근 줄은 늘 남긴다. 최근 `KEEP_MAX`개 안이고 `now - atMs < KEEP_DAYS*DAY_MS`인 줄은 모두 남긴다. 그 밖의 줄은 날(`atMs / DAY_MS`, UTC)마다 마지막 하나만 남긴다. 그래도 `KEEP_MAX`를 넘으면 가장 오래된 것부터 뺀다. `original`은 줄이 아니라 건드리지 않는다.
- **견주는 글**: 구역마다 최상위 문단 하나 = 그 문단 글 + 그 문단 표 칸 문단 글들(`text_walk` 차례, 구분 `\u{1F}`). 구역 경계는 `\u{1E}` 한 줄로 넣어 한 열로 견준다. `DocEngine::para_texts(&self) -> Vec<(u32 /*section*/, u32 /*para*/, String)>`.
- **견줌 → 자리**: `Added`·`Changed`는 그 문단 처음(`offset 0, cell []`)과 끝의 `caret_rect`로 `page`·`y`·`height`(같은 쪽이 아니면 처음 쪽의 한 줄 높이). `Removed`는 바로 뒤 지금 문단(없으면 마지막 문단)의 처음 자리, 높이 0(화면이 짧은 점으로 그린다). 이웃한 같은 종류는 한 띠로 합친다(수는 문단 수로 센다).

### 미리 보기

```rust
// crates/bitgeul-core/src/session/preview.rs
pub(crate) const PREVIEW_WAIT: Duration = Duration::from_secs(20);
pub(crate) struct Preview { /* 스레드 하나("history-preview", 스택 WORKER_STACK_BYTES), 일 줄, 캐시 하나 */ }
impl Preview {
    pub fn start(gate: OpenGate) -> Preview;
    pub fn page_svg(&self, key: PreviewKey, bytes: impl FnOnce() -> Result<Vec<u8>, ErrorCode>, page: u32) -> Result<(String, u32), ErrorCode>;
    pub fn para_texts(&self, key: PreviewKey, bytes: impl FnOnce() -> Result<Vec<u8>, ErrorCode>) -> Result<Arc<Vec<String>>, ErrorCode>;
    pub fn drop_doc(&self, doc_id: &str);  // 그 문서 것이면 엔진을 내린다
}
pub(crate) struct PreviewKey { pub doc_id: DocId, pub archive: ArchiveId, pub version: u32 }
```

- 캐시는 **엔진 하나**(마지막에 연 `PreviewKey`)와 그 문단 글. 다른 열쇠가 오면 옛 엔진을 버리고 연다. 열기는 `OpenGate` 자리를 받아 하고 `catch_unwind`로 감싼다(패닉·열기 실패 → `HISTORY_UNREADABLE`, 엔진 버림). 부른 쪽은 `PREVIEW_WAIT`까지 기다리고 넘으면 `NOT_READY`(스레드는 하던 열기를 끝내고 캐시에 둔다).
- 바이트 읽기(`HistoryStore::read`)는 부른 쪽 스레드에서 `doc_guard` 아래 한다(잠금 1~4 밖).

### 출처

- 작업 스레드가 `Job::Edit`을 마친 뒤 수정 번호가 바뀌었으면: 명령에 `ReplaceRange`가 하나라도 있으면 `Replace`, 아니면 `Typed`를 `SaveInner.sources`(작은 정렬 집합)에 더한다. `Undo`·`Redo`·`Compose`는 `Typed`.
- `export_job`이 내보낼 때 `std::mem::take`로 집합을 `SaveTask.sources`에 옮기고, 저장이 실패하면(`Saved`가 아니면) `apply_outcome`이 집합을 되돌려 합친다. 저장 성공 뒤 그 집합으로 줄을 쓴다(빈 집합이면 `["typed"]`).
- 돌아가기는 `Restore`, 받은 원본으로 되돌리기는 `Revert` 한 가지로 관리자가 직접 줄을 쓴다.

### 화면 · 상태

```ts
// ui/src/lib/history/historyFan.svelte.ts — 탭마다 하나(DocsStore가 docId로 들고 있다)
export class HistoryFan {
  open: boolean; entries: HistoryEntry[]; selected: number | null /* version */;
  diff: HistoryDiff | null; diffState: 'idle' | 'busy' | 'unreadable';
  thumbs: Map<number, string | 'unreadable'>;    // version → 정리한 SVG
  lastRestore: { before: number; atMs: number } | null;
  constructor(backend: AppBackend, docId: DocId, opts: { page: () => number; onNotice: (n: FanNotice) => void });
  openFan(): Promise<void>;          // 목록 받고 가장 최근 모습에 초점, 축소 그림 줄 시작
  close(): Promise<void>;            // 상태 비우고 history_close
  select(version: number): Promise<void>;
  move(key: 'ArrowLeft' | 'ArrowRight' | 'ArrowUp' | 'ArrowDown' | 'Home' | 'End'): void;
  restoreSelected(): Promise<HistoryRestored | null>;
  undoRestore(): Promise<HistoryRestored | null>; // lastRestore.before로 돌아간다
  edited(): void;                    // 편집이 생기면 lastRestore를 지운다
}
export type FanNotice = { kind: 'restored'; text: string; undo: true } | { kind: 'text'; text: string };

// ui/src/lib/history/fanLayout.ts — 순수 함수
export const STACK_ANGLES = [3.4, 6.1, 8.6]; export const STACK_PIVOT = [11, 24, 36]; // Paper.svelte에서 옮긴 값
export function visibleCount(width: number): number;               // 5~9
export function fanWindow(n: number, focus: number, count: number): { first: number; last: number };
export function sheetPose(i: number, count: number): { angle: number; dx: number; dy: number }; // 0 = 종이에 가장 가까움
export function fanOpacity(i: number): number;                      // 0..2는 --fan-*-i, 그 뒤는 2번 값
```

- 겹친 종이(닫힌 부채)는 `DocView`의 **지금 쪽**(`curIndex`) 뒤에 `min(historyCount, 3)`장. `historyCount == 0`이면 그리지 않는다.
- 부채가 펼쳐진 동안 편집 글쇠는 부채가 받는다(`EditSurface`에 막음 표시). 글자를 넣는 길·붙여넣기·끌어 놓기도 막는다.
- 빛 띠는 `DocView`의 새 `ChangeMarks` 층이 `places`(쪽 자리)와 `DiffMark`의 `page`·`y`·`height`로 쪽 왼쪽 바깥 여백에 그린다(`Paper.svelte` `.mark`와 같은 모양·색). `diff.revision`이 지금 수정 번호와 다르면 그리지 않는다.

### 글귀 (`ui/src/lib/history/historyText.ts`)

```ts
export const HISTORY_TEXT = {
  fanName: '지난 모습',
  originalSheet: '받은 그대로',
  empty: '아직 지난 모습이 없습니다.',
  diffCount: (n: number) => `다른 곳 ${n}`,
  same: '지금과 같습니다.',
  tooMany: '다른 곳이 많습니다.',
  restore: '이 모습으로 돌아가기',
  close: '닫기',
  restored: (label: string) => `${label} 모습으로 돌아갔습니다.`,
  undo: '되돌리기',
  unreadable: '이 모습은 읽을 수 없습니다.',
  saveFailed: '지난 모습을 남기지 못했습니다. 문서는 저장됐습니다.',
  commandName: '기록',
  commandHint: '지난 모습 펼치기',
  source: { typed: '직접 고침', replace: '찾아 바꾸기', restore: '돌아감', revert: '받은 그대로 되돌림', ai: '제안', check: '검사' },
} as const;

/** 시각 글. now·at은 ms, 지역 시간으로 읽는다. */
export function timeLabel(atMs: number, nowMs: number): string;
// 1분 안 '방금' · 1시간 안 'N분 전' · 같은 날 '오늘 HH:MM' · 어제 '어제 HH:MM' · 같은 해 'M월 D일' · 다른 해 'YYYY년 M월 D일'
// 0번(받은 원본)의 종이 이름은 시각이 아니라 '받은 그대로'.
```

화면 읽기 이름: 부채 `role="listbox"` `aria-label="지난 모습"`, 종이 `role="option"` 이름 = `시각 글 + ', ' + 출처 이름들(', '로)`(0번은 `받은 그대로`), 읽을 수 없는 종이는 이름 끝에 `, 이 모습은 읽을 수 없습니다.`.

### 글쇠

- 부채가 펼쳐진 동안: `←`·`→`(또는 `↑`·`↓`) 옮기기, `Home`(가장 최근)·`End`(받은 그대로), `Enter` 고르기(이미 고른 종이면 `이 모습으로 돌아가기` 단추로 초점), `Esc` 닫기. 고른 뒤 `Tab`은 `이 모습으로 돌아가기` → `닫기` → 부채로 돈다(초점 가둠은 `chrome/focusTrap.ts`).
- 여는 글쇠는 두지 않는다(아래 "정해 둔 것").
- 돌아간 뒤 Ctrl/Cmd+Z: 핵심부 되돌리기가 `null`이고 그 탭의 `lastRestore`가 있으면 알림의 `되돌리기`와 같은 일을 한다.

## 정해 둔 것과 알려진 한계

- **한 모습 = 성공한 저장 하나**. 자동 저장·지금 저장·닫기 저장·다른 곳에 저장 모두. 다른 곳에 저장은 같은 문서 번호에 쌓인다(새 자리 파일의 바이트가 그 모습).
- **모양만 바뀐 문단**은 견주기에서 "바뀜"으로 잡지 못한다(문단 글 기준). README "아직 안 되는 것"에 적는다.
- **두 복사본이 같은 문서 번호**: 둘의 모습이 한 `versions.jsonl`에 차례로 섞인다(잠금으로 줄은 온전). 파일마다 기록을 가르는 일은 다음 단계.
- **솎아 내기의 하루**는 UTC 날짜다(핵심부에 지역 시간대가 없다). 한국 시간으로는 오전 9시에 날이 바뀐다 — 기술문서에 적는다.
- **기록 부채 여는 글쇠**: 한컴과 겹치지 않음을 확인할 표가 저장소에 없어 두지 않는다. 펼치기는 종이 가장자리 끌기·누르기와 `/기록`. 사용자에게 물을 것으로 남긴다.
- **`before-revert-<ms>`**는 지금 시험·동작을 지키려 받은 원본으로 되돌리기에서만 그대로 남긴다. 일반 돌아가기는 남기지 않는다(직전 모습이 이미 기록에 있다).
- **축소 그림**은 펼칠 때 핵심부가 그 모습의 쪽 SVG를 그려 주고 화면이 줄여 보인다. 모습마다 문서를 한 번 여므로 큰 문서는 늦게 채워진다(빈 종이 → 그림). `thumbs/`는 만들지 않는다.
- **모습 하나 = 묶음 파일 하나**(새 조각이 있을 때만)이고 남기기 한 번에 fsync는 두 번(묶음·줄)이다. 일부 구간만 남은 묶음은 솎아 낸 뒤에도 통째로 남는다(쓰지 않는 구간의 자리는 되찾지 않는다 — 알려진 한계).

## Task 목록과 차례

| Task | 이름 | 앞선 Task | 같이 돌 수 있음 | 난도 |
|---|---|---|---|---|
| T1 | 규약·뼈대(프로토콜·오류 코드·계약·TS 규약·글귀·시각 글) | — | — | 보통 |
| T2 | 기록 저장소(조각 나눔·묶음 파일·jsonl·읽기·덧붙이기·`fsio::append_line`) | T1 | T9, T10 | 높음 |
| T3 | 저장 길에 잇기(성공 뒤 남기기·출처·기록 수·찾기·새 문서·측정) | T2 | T9, T10 | 높음 |
| T4 | 솎아 내기 | T3 | T5, T9~T11 | 보통 |
| T5 | 미리 보기 스레드·`history_list`·`history_page_svg`·`history_close` | T3 | T4, T9~T11 | 높음 |
| T6 | 견주기(`para_texts`·문단 견주기·`history_diff`) | T5 | T4, T9~T11 | 높음 |
| T7 | 돌아가기(`history_restore`, 받은 원본 되돌리기 합치기) | T4, T6 | T9~T11 | 높음 |
| T8 | 개발 명령·개발 서버 | T7 | T12 | 보통 |
| T9 | 가짜 백엔드 기록 모형 | T1 | T2~T8, T10 | 보통 |
| T10 | 부채 상태(`HistoryFan`·탭 저장소·`fanLayout`) | T9 | T2~T8 | 높음 |
| T11 | 부채 화면(겹친 종이·펼친 부채·빛 띠·움직임·접근성) | T10 | T4~T8 | 높음 |
| T12 | 잇기(`App`·`/기록`·알림 단추·Ctrl+Z·편집 막기) | T11 (T8 있으면 개발 서버로 손 확인) | T8 | 높음 |
| T13 | e2e·한컴 꾸러미·README·기술문서 | T8, T12 | — | 높음 |

핵심부 줄기(T2→T3→{T4,T5}→T6→T7→T8)와 화면 줄기(T9→T10→T11→T12)는 T1 뒤 나란히 돈다. 화면은 가짜 백엔드로 먼저 끝내고 T13에서 실제 핵심부와 만난다. T4(`history/prune.rs`·`history/store.rs`·`session/save.rs`)와 T5(`session/preview.rs`·`session/mod.rs`·`commands.rs`)는 만지는 파일이 겹치지 않아 같이 돌 수 있다. T5·T6·T7은 모두 `session/mod.rs`를 고치므로 차례로 한다.

---

## Task 1: 규약·뼈대

**Files:**
- 고침: `crates/bitgeul-core/src/protocol.rs`(위 타입, `ErrorCode` 둘과 문구, `DocStatus::Ready` 두 칸), `crates/bitgeul-core/src/session/mod.rs`(`Entry::summary`가 `history_count: 0`, `history_failed: false`), `crates/bitgeul-core/src/lib.rs`(모듈 `history` 선언 — 빈 `history/mod.rs`)
- 새로: `crates/bitgeul-core/src/history/mod.rs`, `crates/bitgeul-core/tests/contract/history_list.json`, `history_svg.json`, `history_diff.json`, `history_restored.json`
- 고침: `crates/bitgeul-core/tests/contract/*.json` 중 `Ready` 상태를 담은 것(`doc_summary_ready.json`·`doc_summary_existing.json`·`doc_list.json`·`doc_summary_new_untitled.json` 등 `originalKept`가 든 모든 것)과 `error_codes.json`, 계약 시험 `tests/contract.rs`
- 고침: `ui/src/lib/protocol.ts`(타입·가드·`ERROR_CODES`·`Backend`에 다섯 메서드 선언), `ui/src/lib/protocol.test.ts`
- 새로: `ui/src/lib/history/historyText.ts`, `ui/src/lib/history/historyText.test.ts`

**Interfaces:**
- Consumes: 없음
- Produces: 규약 절의 Rust·TS 타입 전부, `HISTORY_TEXT`, `timeLabel`, TS 가드 `isHistoryList`·`isHistorySvg`·`isHistoryDiff`·`isHistoryRestored`

- [ ] **실패하는 시험을 쓴다.**

```rust
// tests/contract.rs
#[test] fn ready_status_has_history_fields() { /* doc_summary_ready.json에 "historyCount": 0, "historyFailed": false */ }
#[test] fn history_list_matches_contract() { /* HistoryList{entries: [v3 typed+replace current, v0 original]} 직렬화 == JSON */ }
#[test] fn history_diff_matches_contract() { /* tooMany false, marks 1개(Changed, at cell []) */ }
#[test] fn history_restored_matches_contract() {}
#[test] fn error_codes_has_40_in_order() {
    assert_eq!(ErrorCode::ALL.len(), 40);
    assert_eq!(ErrorCode::ALL[38], ErrorCode::HistoryUnreadable);
    assert_eq!(ErrorCode::ALL[39], ErrorCode::RestoreBlocked);
}
#[test] fn history_source_serializes_lowercase() {
    assert_eq!(serde_json::to_string(&HistorySource::Replace).unwrap(), "\"replace\"");
}
```

```ts
// protocol.test.ts
it('ready 상태는 historyCount·historyFailed를 꼭 가진다', () => {
  expect(isDocSummary(withReady({ historyCount: 2, historyFailed: false }))).toBe(true);
  expect(isDocSummary(withReady({ historyCount: 2 }))).toBe(false);
  expect(isDocSummary(withReady({ historyCount: '2', historyFailed: false }))).toBe(false);
});
it('isHistoryList는 모르는 출처를 거른다', () => { /* sources: ['typed','x'] → false */ });

// historyText.test.ts — 시각은 지역 시간 생성자(new Date(y, m, d, h, mi))로 만들어 시간대와 상관없이 돈다
const now = new Date(2026, 11, 18, 15, 0).getTime();
it('시각 글', () => {
  expect(timeLabel(now - 20_000, now)).toBe('방금');
  expect(timeLabel(now - 12 * 60_000, now)).toBe('12분 전');
  expect(timeLabel(new Date(2026, 11, 18, 13, 2).getTime(), now)).toBe('오늘 13:02');
  expect(timeLabel(new Date(2026, 11, 17, 9, 30).getTime(), now)).toBe('어제 09:30');
  expect(timeLabel(new Date(2026, 11, 3, 14, 2).getTime(), now)).toBe('12월 3일');
  expect(timeLabel(new Date(2025, 11, 3, 14, 2).getTime(), now)).toBe('2025년 12월 3일');
});
it('미래 시각(시계 어긋남)은 방금', () => { expect(timeLabel(now + 5000, now)).toBe('방금'); });
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --test contract`, `pnpm -C ui vitest run src/lib/protocol.test.ts src/lib/history`
- [ ] **구현한다.** 타입·문구·가드만. `history/mod.rs`는 빈 모듈(T2가 채운다). 가짜 백엔드(`backend.fake.ts`)가 `Backend`를 구현하므로 다섯 메서드는 `throw new BackendError('UNKNOWN_COMMAND')`로 자리만 둔다(T9가 채운다). 실제 `backend.ts`에도 `call('history_*', …)` 다섯 줄을 더한다.
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`(계약 깨짐 없음), `pnpm -C ui check`, `pnpm -C ui vitest run`
- [ ] **커밋한다.** `M3g T1: 지난 모습 규약과 글귀`

---

## Task 2: 기록 저장소

**Files:**
- 새로: `crates/bitgeul-core/src/history/chunk.rs`, `crates/bitgeul-core/src/history/store.rs`
- 고침: `crates/bitgeul-core/src/history/mod.rs`(모듈·`doc_guard`), `crates/bitgeul-core/src/fsio.rs`(`append_line`), `crates/bitgeul-core/src/archive.rs`(`valid_id`·`hex`를 `pub(crate)`로)
- 새로: `crates/bitgeul-core/tests/history_store.rs`, `Cargo.toml`에 `[[test]] name = "history_store" required-features = ["testkit"]`

**Interfaces:**
- Consumes: T1 `HistorySource`, `ErrorCode::HistoryUnreadable`
- Produces: `chunk_bounds`, `Seg`·`LineKind`·`VersionLine`, `HistoryStore::{new, lines, versions, count, append, read, packs_present, rewrite, collect_packs}`, `doc_guard`, `fsio::append_line(path: &Path, line: &[u8]) -> Result<(), ErrorCode>`

- [ ] **실패하는 시험을 쓴다.**

```rust
// history/chunk.rs #[cfg(test)]
#[test] fn bounds_cover_input_exactly() {
    for len in [0, 1, CHUNK_MIN - 1, CHUNK_MIN, 100_000, 1_000_003] {
        let b = noise(len); let r = chunk_bounds(&b);
        assert_eq!(r.iter().map(|x| x.len()).sum::<usize>(), len);
        assert!(r.windows(2).all(|w| w[0].end == w[1].start));
        assert!(r.iter().all(|x| x.len() <= CHUNK_MAX));
        assert!(r.iter().rev().skip(1).all(|x| x.len() >= CHUNK_MIN)); // 마지막 조각만 짧을 수 있다
    }
}
#[test] fn insert_in_middle_shares_most_chunks() {
    let a = noise(1 << 20); let mut b = a.clone(); b.splice(500_000..500_000, *b"\x01\x02\x03");
    assert!(shared_ratio(&a, &b) > 0.9); // 고정 크기 나눔이면 절반 가까이 깨진다
}
#[test] fn gear_table_is_stable() { assert_eq!(GEAR[0], /* 첫 값 고정 */ 0); /* 작업자가 생성 뒤 값을 박는다 */ }

// tests/history_store.rs
#[test] fn append_then_read_round_trips() {
    let s = store(); let id = id_of(b"orig"); keep_original(&s, &id, b"orig");
    let v1 = big_doc(1); assert_eq!(s.append(&id, &v1, &sha(&v1), 1000, &[Typed]).unwrap(), Appended::Added { n: 1 });
    assert_eq!(s.read(&id, 1).unwrap(), v1);
    assert_eq!(s.read(&id, 0).unwrap(), b"orig");
    assert_eq!(s.count(&id, true), 2);
}
#[test] fn first_append_writes_original_line_once() { /* 첫 append → lines()[0]이 n:0 원본 줄(new 길이 합 == original 크기), 두 번째 append는 원본 줄을 더 쓰지 않는다 */ }
#[test] fn small_edit_writes_small_pack_and_merged_segs() { /* 원본과 한 곳만 다른 v1 → packs/1.pack 크기 < 원본의 20%, segs 길이 <= 3(잇닿은 구간 합침); v1과 같은 조각만 쓰는 v2(원본으로 되돌린 바이트 등) → packs/2.pack 없음, new == [] */ }
#[test] fn same_hash_as_last_is_not_appended() { /* v1 두 번 → 두 번째 Same, 줄 1개. original과 같은 바이트도 Same */ }
#[test] fn numbers_only_grow() { /* append 3 → rewrite로 n=2 빼기 → append → n=4 */ }
#[test] fn torn_last_line_is_dropped() { /* 줄 두 개 쓰고 셋째 줄 반("{\"v\":1,\"n\":3,") 덧붙여 둠 → lines() 2개, read(3) == BadArgs */ }
#[test] fn append_after_torn_line_starts_new_line() { /* 반 줄 뒤 append → lines() 3개(n=3이 새 줄), 깨진 반 줄은 무시 */ }
#[test] fn bad_middle_line_is_skipped() {}
#[test] fn missing_pack_marks_only_its_users() { /* v1·v2·v3(v3이 묶음 2를 씀) → packs/2.pack 지움 → packs_present(v2·v3) false, read(2)·read(3) == HistoryUnreadable, read(1) 성공 */ }
#[test] fn short_pack_is_unreadable() { /* packs/1.pack 끝을 자름 → read(1) == HistoryUnreadable, 패닉 없음 */ }
#[test] fn altered_pack_fails_sha() { /* 묶음 한 바이트 바꿈 → read == HistoryUnreadable */ }
#[test] fn orphan_pack_is_ignored_then_overwritten_or_collected() { /* packs/3.pack만 있고 줄 없음(append 도중 꺼짐 흉내) → versions 그대로, 다음 append가 n=3을 다시 쓰며 덮음(read(3) 성공); 또는 collect_packs == 1, 쓰는 묶음은 남음 */ }
#[test] fn dedup_index_is_rebuilt_from_new_lists() { /* 관리자 새로(메모리 없음) → append가 앞 묶음 조각을 다시 쓰지 않는다(새 묶음 크기 작음) */ }
#[test] fn bad_id_is_bad_args() { /* "../x" → BadArgs, 아무것도 만들지 않음 */ }
#[cfg(unix)] #[test] fn folders_are_private_and_jsonl_is_0600() {}
#[test] fn append_line_fsyncs_and_adds_newline() { /* fsio_write.rs 쪽에 둬도 된다 */ }
#[test] fn guard_is_per_id() { /* 다른 id 잠금은 서로 막지 않는다, 같은 id는 막는다(try_lock로) */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --lib history`, `cargo test -p bitgeul-core --features testkit --test history_store`
- [ ] **구현한다.** 기어 굴림 해시: `h = (h << 1).wrapping_add(GEAR[b])`, 최소 길이 전에는 보지 않고 `h & mask == 0`이면 자른다(평균 앞뒤로 마스크를 바꾸는 FastCDC 정규화는 선택). `append`: 줄들의 `new`로 겹침 색인을 만들고(원본 줄이 없으면 `original`을 나눠 먼저 쓴다) → 저장본을 나눠 색인에 있는 조각은 그 자리를, 없는 조각은 새 묶음에 잇대며 `segs`를 만든다(잇닿은 구간 합침) → 새 조각이 있으면 `packs/<n>.pack` `write_atomic` → `append_line`. 번호 = 마지막 줄 `n` + 1(줄이 없으면 1). 같음 판정은 마지막 줄 해시, 줄이 없으면 `original`의 해시(읽어서 잰다). `read`: 모습 줄을 찾고 `segs`대로 묶음(0은 `original`)을 열어 읽어 이은 뒤 SHA-256과 `size`를 본다. 묶음이 짧으면 `HistoryUnreadable`. 모든 IO는 `doc_guard` 밖에서 부르는 쪽이 잠근다(저장소 함수는 잠그지 않는다 — 문서에 적는다).
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit --test fsio_write`
- [ ] **커밋한다.** `M3g T2: 지난 모습 저장소(조각 나눔과 묶음 파일)`

---

## Task 3: 저장 길에 잇기

**Files:**
- 고침: `crates/bitgeul-core/src/session/save.rs`(`SaveInner`에 `sources`·`history_count`·`history_failed`, `SaveTask.sources`, `export_job`, `save_one`이 저장본을 commit 뒤까지 들고 기록, `apply_outcome`), `crates/bitgeul-core/src/session/worker.rs`(`open` 뒤 기록 수 읽기, `Job::Edit`·`Undo`·`Redo`·`Compose` 뒤 출처), `crates/bitgeul-core/src/session/mod.rs`(`Entry::summary`가 두 칸 채움), `SaveCtx`에 `history: HistoryStore`
- 새로: `crates/bitgeul-core/tests/history_save.rs`(+`Cargo.toml` `[[test]]`), 측정 예제 `crates/bitgeul-core/examples/history_perf.rs`(+`[[example]] required-features = ["testkit"]`)
- 고침: `docs/dev/M3-측정.md`(측정 결과 절)

**Interfaces:**
- Consumes: T2
- Produces: 저장 성공마다 지난 모습 한 줄, `DocStatus::Ready.history_count`·`history_failed`, `SaveInner.sources`(T7이 씀), `SaveCtx::history`

- [ ] **실패하는 시험을 쓴다.** (`tests/save_session.rs`의 `env()`·`t.insert`·`t.quiet_save`·`history(...)` 도우미 모양을 따른다)

```rust
#[test] fn each_save_appends_one_version() {
    let t = env(); let path = t.copy("a.hwp"); let id = t.open(&path);
    for w in ["하나", "둘", "셋"] { t.insert(&id, 0, 0, w); assert_eq!(t.quiet_save(&id), SaveState::Saved); }
    let r = ready(&t.m, &id);
    assert!(matches!(r.status, DocStatus::Ready { history_count: 4, history_failed: false, .. }));
    // 줄의 sha == 그때 파일 sha, 마지막 줄 == 지금 파일
}
#[test] fn version_bytes_equal_saved_file() { /* 저장마다 파일 바이트를 모아 두고 store.read(n)과 같다(hwp·hwpx) */ }
#[test] fn sources_follow_edits() {
    // 글 넣기 → 저장(["typed"]) / ReplaceRange만 → 저장(["replace"]) / 둘 다 → ["replace","typed"]
}
#[test] fn failed_save_keeps_sources_for_next() {
    // ReplaceRange → force_verify_failure_for_test로 저장 실패 → clear → 글 넣기 → 저장 → ["replace","typed"]
}
#[test] fn history_write_failure_keeps_save() {
    // packs 폴더 자리에 보통 파일을 만들어 둠(유닉스) → 저장 Saved, 파일 바뀜, history_failed true, 줄 없음
    // 그 파일 치우고 다시 고쳐 저장 → history_failed false, 줄 생김
}
#[test] fn archive_failure_still_blocks_save() { /* 기존 archive_failure_writes_nothing 그대로 통과(손대지 않음 확인) */ }
#[test] fn count_survives_reopen() { /* 세 번 저장 → 관리자 새로(같은 데이터 폴더) → 다시 열기 → history_count 4 */ }
#[test] fn moved_last_saved_file_continues_history() {
    // 저장 두 번 → 파일을 다른 폴더로 옮겨 열기 → history_count 3, 저장 → 같은 history/<번호>에 n=3
}
#[test] fn moved_original_file_continues_history() { /* 손대지 않은 받은 원본 복사본을 다른 곳에서 열기 → 같은 번호, count 그대로 */ }
#[test] fn intermediate_version_bytes_are_not_looked_up() {
    // n=1 바이트를 다른 이름으로 써 두고 열기 → 새 번호(archive_id(그 sha)), history_count 0
}
#[test] fn save_as_appends_to_same_history() {}
#[test] fn two_copies_append_distinct_numbers() {
    // 같은 바이트 두 복사본을 두 탭으로 → 번갈아 고쳐 저장 4번 → 줄 4개, n 1..=4, 각 줄 sha == 그때 그 복사본 파일
}
#[test] fn new_doc_has_no_history_until_reopened() {
    // doc_new → 고쳐 저장 → dev 이름 정하기(save_as) → history_count 0, history/ 없음
    // 닫고 그 파일을 open_path → 고쳐 저장 → original == 그 파일의 열 때 바이트, history_count 2
}
#[test] fn unchanged_save_adds_nothing() { /* 고쳤다가 같은 글로 되돌려 저장(바이트가 같으면) → 줄 늘지 않음 */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test history_save`
- [ ] **구현한다.**
  - `save_one`: `drop(back)` 대신 `back`(검증한 바이트 = 쓴 바이트)을 들고 있다가 `commit` 성공 뒤, 새 문서가 아니면 `doc_guard(id)` 아래 `history.append(id, &back, &stamp.sha256, ctx.now(), &sources)`. 결과를 `SaveOutcome::Saved`에 `history: Option<Result<Appended, ErrorCode>>`로 실어 `apply_outcome`이 `history_count += 1`(Added)·`history_failed`를 적는다. 받은 원본을 이번에 처음 보관했으면 `history_count`에 원본 1도 더한다.
  - `export_job`: 내보내기 직전에 `SaveInner.sources`를 `take`해 `SaveTask`로. 실패 갈래(`NeedsLocation`·`Problem`·`fail_export`·보내지 못함)는 되돌려 합친다.
  - 작업 스레드: `open`이 `archive_info` 뒤 잠금 밖에서 `history.count(&id, kept)`를 읽어 `history_count`를 적는다. 편집 작업 뒤 수정 번호가 바뀌었으면 출처를 더한다(`publish` 옆, `SaveDoc` 잠금 아래 메모리만).
  - 잠금: `doc_guard`는 `ARCHIVE_LOCK`을 놓은 뒤 잡는다(`note_saved` 다음).
- [ ] **측정한다.** `cargo run --release -p bitgeul-core --features testkit --example history_perf`: ① testkit 문서(그림을 넣어 약 1MB·약 10MB, hwp·hwpx)에서 저장 한 번에 기록이 덧붙이는 시간(처음 남길 때·한 글자 고친 뒤) ② 한 글자 고침을 20번 저장했을 때 `packs/` 전체 크기 ÷ 저장본 20개 합. `M3-측정.md`에 표로 적는다. 시험 `packs_are_shared_across_small_edits`(`history_save.rs`, 1MB 안팎 hwpx, 20번)는 비율 `< 0.5`만 단언한다. **알림 조건**: 남기기가 저장 하나에 300ms 넘게 더하면 수치와 함께 조율자에게 알린다(구현은 그대로 둔다).
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`(save_session·new_doc 등 깨짐 없음)
- [ ] **커밋한다.** `M3g T3: 저장할 때마다 지난 모습 남기기`

---

## Task 4: 솎아 내기

**Files:**
- 새로: `crates/bitgeul-core/src/history/prune.rs`
- 고침: `crates/bitgeul-core/src/history/store.rs`(`HistoryStore::prune(&self, id, now_ms) -> Result<PruneReport, ErrorCode>` — `versions` → `plan_keep` → 빠진 모습 줄 가운데 그 묶음을 남은 모습이 쓰면 묶음만 줄로, 아니면 줄을 뺌 → 줄었으면 `rewrite` → `collect_packs`), `crates/bitgeul-core/src/session/save.rs`(덧붙인 직후 같은 `doc_guard` 안에서 `prune`, 실패는 로그만), `crates/bitgeul-core/tests/history_store.rs`

**Interfaces:**
- Consumes: T3
- Produces: `plan_keep`, `HistoryStore::prune`, `PruneReport { removed_lines: u32, removed_packs: u32 }`, 저장 뒤 솎아 내기(기록 수는 `history.count`로 다시 읽어 `apply_outcome`이 적는다)

- [ ] **실패하는 시험을 쓴다.**

```rust
// prune.rs #[cfg(test)]
fn line(n: u32, at: u64) -> VersionLine { /* 나머지 빈 값 */ }
#[test] fn keeps_all_under_limits() { let l: Vec<_> = (1..=50).map(|n| line(n, NOW - n as u64 * 60_000)).collect(); assert_eq!(plan_keep(&l, NOW).len(), 50); }
#[test] fn old_lines_thin_to_last_of_each_day() { /* 40일 전 하루에 5줄 → 그날 마지막 1줄만, 최근 것은 모두 */ }
#[test] fn over_200_recent_thins_beyond_200() { /* 오늘 250줄 → 최근 200 모두 + 나머지는 하루 하나(= 그날 마지막은 이미 최근 200 안이면 추가 없음) → 200 */ }
#[test] fn latest_is_always_kept() { /* 줄 하나가 60일 전 → 남음 */ }
#[test] fn still_over_200_drops_oldest_days() { /* 400일 각 1줄 → 200 */ }
#[test] fn day_is_utc() { /* 23:59:59.999Z 와 다음 00:00Z는 다른 날 */ }

// tests/history_store.rs
#[test] fn prune_rewrites_and_collects_unused_packs() { /* ManualClock: 40일 전 날짜로 10줄(하루), 오늘 3줄 → prune → 모습 4, 남은 모습 모두 read 성공, 아무도 안 쓰는 묶음 파일 없음 */ }
#[test] fn pruned_version_pack_kept_as_pack_only_line() { /* 묶음 2를 v5가 씀 → v2 솎아 냄 → n=2 줄이 묶음만 줄(목록·count에 없음), packs/2.pack 남음, read(5) 성공 */ }
#[test] fn prune_never_touches_original() {}
#[test] fn prune_and_append_interleave_keep_all_kept_readable() { /* 스레드 둘: 하나는 append 50번, 하나는 시계를 밀며 prune 50번(둘 다 doc_guard) → 끝에 모든 모습 read 성공, 고아 묶음 0 */ }
#[test] fn prune_after_save_uses_config_clock() { /* DocManager + ManualClock: 저장 → clock.advance(31일) → 하루에 여러 번 저장한 옛 날이 하나로 줄어든다 */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --lib history::prune`, `cargo test -p bitgeul-core --features testkit --test history_store`
- [ ] **구현한다.** 위 규칙. `rewrite`는 남길 줄만 다시 직렬화해 `write_atomic`(덧붙이는 사람은 같은 잠금 안에 있으므로 끼어들지 못한다). `collect_packs`는 남은 모습 줄의 `segs`가 가리키지 않고 이름이 `<숫자>.pack`인 보통 파일만 지우고, 그 n의 묶음만 줄도 뺀다(다른 이름·폴더·링크는 그대로). 일부만 쓰이는 묶음은 그대로 둔다. 저장 뒤 솎아 내기는 줄 수가 `KEEP_MAX`를 넘었거나 가장 오래된 줄이 `KEEP_DAYS`를 넘었을 때만 돈다.
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit --test history_save`
- [ ] **커밋한다.** `M3g T4: 지난 모습 솎아 내기`

---

## Task 5: 미리 보기 스레드와 목록·쪽 그림

**Files:**
- 새로: `crates/bitgeul-core/src/session/preview.rs`
- 고침: `crates/bitgeul-core/src/session/mod.rs`(`DocManager`에 `preview: Preview`, `history_list`·`history_page_svg`·`history_close`, `close`·`revert_original`·`Drop`에서 `preview.drop_doc`), `crates/bitgeul-core/src/commands.rs`(명령 셋)
- 새로: `crates/bitgeul-core/tests/history_view.rs`(+`[[test]]`)

**Interfaces:**
- Consumes: T3(`SaveInner.archive`, `HistoryStore`)
- Produces: `DocManager::history_list(&self, id: &str) -> Result<HistoryList, ErrorCode>`, `history_page_svg(&self, id: &str, version: u32, page: u32) -> Result<HistorySvg, ErrorCode>`, `history_close(&self, id: &str)`, `Preview::para_texts`(T6이 씀), 명령 `history_list`·`history_page_svg`·`history_close`

- [ ] **실패하는 시험을 쓴다.**

```rust
#[test] fn list_is_newest_first_with_original_last() {
    // 세 번 저장 → entries.version == [3,2,1,0], [0].original, entries[0].current, 나머지 current false
    // sources·size·at_ms가 줄과 같다
}
#[test] fn list_is_empty_before_first_save_and_for_new_doc() {}
#[test] fn history_list_marks_unreadable() { /* n=2만 쓰는 묶음 지움 → entries[v2].readable == false, 나머지 true */ }
#[test] fn list_of_250_lines_is_fast() { /* 모습 줄 250개(묶음 공유) → 목록 < 200ms(느슨하게, release 아님은 1s) */ }
#[test] fn page_svg_of_past_version() {
    // 저장 1: 첫 문단 "하나" → 저장 2: "둘" → history_page_svg(v1, 0)의 svg에 "하나"의 글리프/글이 있다(testkit svg 글 도우미),
    // page_count == 그 모습 쪽 수, 문서의 지금 쪽 그림은 그대로
}
#[test] fn page_out_of_range() { assert_eq!(err(t.m.history_page_svg(&id, 1, 99)), ErrorCode::PageOutOfRange); }
#[test] fn unknown_version_is_bad_args() {}
#[test] fn preview_keeps_one_engine() { /* v1 쪽 → v2 쪽 → v1 쪽: 열기 횟수 시험 계기(preview_opens_for_test) == 3, 같은 것 두 번이면 늘지 않음 */ }
#[test] fn preview_panic_is_isolated() {
    // sha가 맞는 깨진 바이트는 만들 수 없으므로: 시험 고리 Preview::panic_next_for_test()
    // → HISTORY_UNREADABLE, 다음 요청(다른 모습)은 성공, 문서 편집은 그대로 된다
}
#[test] fn corrupt_past_bytes_are_unreadable() { /* 읽기는 성공하지만 rhwp가 못 여는 바이트(시험 고리로 줄 하나를 잘린 hwp로) → HISTORY_UNREADABLE */ }
#[test] fn close_drops_preview() { /* history_page_svg 뒤 doc close → preview_engine_doc_for_test() == None */ }
#[test] fn history_close_drops_only_that_doc() {}
#[test] fn slow_open_answers_not_ready() { /* 열기 고리로 붙잡음 → PREVIEW_WAIT를 시험용으로 짧게 → NOT_READY, 고리 풀고 다시 → 성공 */ }
#[test] fn preview_does_not_touch_doc_session() { /* 미리 보기 뒤 문서 revision·save state 그대로, 일정 스레드 내보내기 수 그대로 */ }
#[test] fn commands_round_trip() { /* dispatch("history_list"…)가 HistoryList JSON, 인자 틀리면 BAD_ARGS */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test history_view`
- [ ] **구현한다.**
  - `history_list`: `inner` 잠금 아래에서 `SaveDoc`의 `archive`·`original_kept`·현재 파일 지문 sha(`expect`)를 복사 → 잠금 밖에서 `doc_guard` 아래 `versions`·`packs_present`, `original` 크기·수정 시각 → 목록. `current`는 지금 파일 sha와 같은 가장 새 줄(받은 원본만 있으면 0번).
  - `history_page_svg`: 잠금 밖에서 `doc_guard` 아래 `read(version)`(바이트를 미리 보기로 넘기는 닫힘으로) → `Preview::page_svg`. 열쇠가 캐시와 같으면 바이트를 읽지 않는다.
  - `Preview`: 스레드 하나, `Job` 줄, 답은 `sync_channel(1)`에 `recv_timeout(PREVIEW_WAIT)`. 엔진은 `DocEngine::open_owned`, 쪽 그림은 `render_svg`. 패닉·열기 실패는 그 열쇠를 "못 엶"으로 캐시해 같은 열쇠를 다시 열지 않는다.
  - 시험 고리(`#[cfg(any(test, feature = "testkit"))]`): `preview_opens_for_test`, `preview_engine_doc_for_test`, `Preview::panic_next_for_test`, `set_preview_wait_for_test`, 열기 고리는 지금 `OpenHook`을 같이 쓴다(이름 `history:v{n}`).
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`, `cargo clippy --workspace --all-features -- -D warnings`
- [ ] **커밋한다.** `M3g T5: 지난 모습 목록과 쪽 그림`

---

## Task 6: 견주기

**Files:**
- 새로: `crates/bitgeul-core/src/history/diff.rs`, `crates/bitgeul-core/src/engine/para_text.rs`
- 고침: `crates/bitgeul-core/src/engine/mod.rs`(모듈·`pub fn para_texts`), `crates/bitgeul-core/src/session/worker.rs`(`Job::HistoryDiff { past: Arc<Vec<String>>, reply }`: 지금 문단 글로 견주고 `caret_rect`로 자리), `crates/bitgeul-core/src/session/mod.rs`(`history_diff`), `crates/bitgeul-core/src/session/preview.rs`(문단 글 캐시), `crates/bitgeul-core/src/commands.rs`
- 고침: `crates/bitgeul-core/tests/history_view.rs`

**Interfaces:**
- Consumes: T5
- Produces: `DocEngine::para_texts(&self) -> Vec<(u32, u32, String)>`, `diff_paras`, `DocManager::history_diff(&self, id: &str, version: u32) -> Result<HistoryDiff, ErrorCode>`, 명령 `history_diff`

- [ ] **실패하는 시험을 쓴다.**

```rust
// history/diff.rs #[cfg(test)]
fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }
#[test] fn same_is_empty() { assert_eq!(diff_paras(&s(&["가","나"]), &s(&["가","나"]), MS).unwrap(), vec![]); }
#[test] fn added_changed_removed() {
    let d = diff_paras(&s(&["가","나","다"]), &s(&["가","나!","라","다"]), MS).unwrap();
    // 지금 쪽 1 Changed(나→나!는 지움+더함 짝이 같은 자리면 Changed로 묶는다), 2 Added
}
#[test] fn removed_points_to_next_now_para() { /* past [가,나,다] now [가,다] → Removed{before:1} */ }
#[test] fn removed_at_end_points_to_last() {}
#[test] fn diff_gives_up_with_too_many() {
    let a: Vec<String> = (0..20_000).map(|i| format!("{i}")).collect();
    let b: Vec<String> = (0..20_000).map(|i| format!("x{i}")).collect();
    assert!(diff_paras(&a, &b, Duration::from_millis(50)).is_none());
}
#[test] fn section_break_rows_never_match_text() {}

// engine/para_text.rs #[cfg(test)]
#[test] fn table_cells_fold_into_their_paragraph() { /* testkit 표 문서: 표가 든 문단 한 줄에 칸 글이 \u{1F}로 이어짐, 칸 문단은 따로 줄이 없다 */ }

// tests/history_view.rs
#[test] fn diff_counts_and_marks_point_at_now() {
    // 문단 셋 저장(v1) → 둘째 문단 고침·넷째 문단 더함 → 저장(v2)
    // history_diff(v1): changed 1, added 1, removed 0, marks[0].at == pos(1,0), page 0, y > 0, revision == 지금
}
#[test] fn diff_with_current_version_is_same() { /* history_diff(맨 위) → 셋 다 0, marks 빈 열, too_many false */ }
#[test] fn cell_edit_marks_table_paragraph() { /* 표 칸 글 고침 → Changed 하나, at.cell == [] (표가 든 문단) */ }
#[test] fn format_only_change_is_not_detected() { /* 굵게만 → 셋 다 0 (알려진 한계를 못 박음) */ }
#[test] fn diff_of_unreadable_version() { /* HISTORY_UNREADABLE */ }
#[test] fn big_doc_diff_is_bounded() { /* 긴 문서(testkit long_table 또는 문단 5000) 거의 모두 바꿈 → too_many true, 전체 < 2초 */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --lib history::diff engine::para_text`, `cargo test -p bitgeul-core --features testkit --test history_view diff`
- [ ] **구현한다.** Myers O((N+M)D)를 앞뒤 같은 줄을 먼저 떼고 돌린다. `D > DIFF_MAX_D`이거나 `budget`이 지나면 `None`. 같은 자리의 지움 하나+더함 하나는 `Changed`로 묶는다(지움·더함 수가 다르면 짝지은 만큼만). 관리자: 잠금 밖에서 `read` → `Preview::para_texts`(캐시) → 문서 작업 스레드에 `Job::HistoryDiff`(지금 엔진 `para_texts`로 견주고, `marks`는 `DIFF_MAX_MARKS`까지 `caret_rect`, 수는 끝까지 센다, `revision`은 지금 엔진 것). 조합 중이면 조합 칸을 비우지 않고 그대로 견준다(조합 글이 "바뀜"으로 보일 수 있다 — 부채가 펼쳐진 동안 화면이 편집을 막으므로 드물다).
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`
- [ ] **커밋한다.** `M3g T6: 지난 모습과 지금 견주기`

---

## Task 7: 돌아가기

**Files:**
- 고침: `crates/bitgeul-core/src/session/mod.rs`(`history_restore`, `revert_original`을 그 위로, `write_original` → `write_version`), `crates/bitgeul-core/src/session/save.rs`(필요하면 `SaveInner` 읽기 도우미), `crates/bitgeul-core/src/commands.rs`(`history_restore`)
- 새로: `crates/bitgeul-core/tests/history_restore.rs`(+`[[test]]`)

**Interfaces:**
- Consumes: T4, T6
- Produces: `DocManager::history_restore(&self, id: &str, version: u32) -> Result<HistoryRestored, ErrorCode>`, 바뀐 `revert_original`(같은 시그니처), 명령 `history_restore`

- [ ] **실패하는 시험을 쓴다.**

```rust
#[test] fn restore_writes_version_bytes_and_reopens_same_doc() {
    // v1 "하나" v2 "둘" v3 "셋" → restore(1) → 파일 == read(1), 같은 docId, ready 뒤 글 == "하나…"
    // 줄 하나 더(n=4, sources ["restore"], sha == v1 sha), before == 3, target_at_ms == v1.at_ms, history_count 5
}
#[test] fn restore_saves_pending_edits_first() {
    // 저장 안 된 고침 "넷" → restore(1) → 기록에 "넷"이 든 줄이 생긴 뒤 돌아감, before == 그 줄
}
#[test] fn restore_then_restore_before_is_undo() { /* restore(1) → restore(before) → 파일 == v3 바이트 */ }
#[test] fn restore_clears_memory_undo() { /* 돌아간 뒤 undo == None */ }
#[test] fn restore_to_original_is_version_zero() { /* restore(0) → 파일 == original, sources ["restore"] */ }
#[test] fn revert_original_is_restore_zero_with_revert_source() {
    // 기존 revert_original_restores_bytes 그대로 통과 + 줄 sources ["revert"], before-revert 하나
}
#[test] fn restore_refuses_changed_on_disk() {
    // 바깥 프로그램이 파일을 바꿈(dev alter) → restore(1) == RestoreBlocked, 파일 그대로, 문서 그대로 열림
}
#[test] fn restore_refuses_needs_location() { /* 임시 폴더 문서(NeedsLocation) → RestoreBlocked */ }
#[test] fn restore_refuses_read_only() {}
#[test] fn restore_unreadable_version() { /* 그 모습의 묶음 지움 → HistoryUnreadable, 아무것도 바뀌지 않음 */ }
#[test] fn restore_write_failure_keeps_file() {
    // 시험 고리 fail_next_version_write_for_test → WriteFailed, 파일 == 돌아가기 전, 같은 docId로 다시 열림, 편집 가능
}
#[test] fn restore_waits_inflight_autosave() {
    // 자동 저장을 작업 스레드 걸쇠로 붙잡은 채 restore를 다른 스레드에서 부름 → 걸쇠 풂
    // 결과: 그 자동 저장 줄이 먼저, 그다음 restore 줄. 파일 == 목표 바이트. 돌아간 뒤 옛 편집이 다시 쓰이지 않음
}
#[test] fn restore_on_view_only_is_not_editable() {}
#[test] fn restore_on_new_doc_is_bad_args() {}
#[test] fn restored_file_is_found_again_after_reopen() { /* 돌아간 파일을 관리자 새로 열기 → 같은 번호(latest로 찾음), count 그대로 */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test history_restore`, `cargo test -p bitgeul-core --features testkit --test save_session revert`
- [ ] **구현한다.**
  - 차례: 핸들 → 새 문서면 `BAD_ARGS`, 보기 전용 `NOT_EDITABLE` → `save_now`(실패해도 계속하지 않는다: `NeedsLocation`·`Problem`이면 `RESTORE_BLOCKED`) → 잠금 밖 `doc_guard` 아래 `read(version)`(실패면 그 코드, 아무것도 바꾸지 않음) → 지금 파일을 읽어 그 sha가 `SaveInner.expect`와 다르면 `RESTORE_BLOCKED`, `fsio::check_place`가 `Ok`가 아니면 `RESTORE_BLOCKED` → 지금 파일 sha가 기록 맨 위와 다르면(남기기 실패했던 것) 먼저 `append(…, [Typed])`, 그 번호가 `before` → 받은 원본 되돌리기면 `keep_before_revert` → 옛 작업 스레드 바꿔 끼우기·`retire(save=false)`·`finished` 기다림(지금 `revert_original` 그대로) → `stage` → `read_back == bytes` → `commit(읽은 지문)` → `note_saved` → `append(…, [Restore 또는 Revert])` → 같은 `docId`로 `spawn_worker` → `preview.drop_doc`.
  - 쓰기가 실패하면 파일은 그대로이고 지금 파일로 다시 열어 `WRITE_FAILED`(지금 `revert_original`과 같은 규칙). 기록 줄은 쓰기가 성공한 뒤에만 쓴다.
  - `revert_original`은 `history_restore_inner(id, 0, HistorySource::Revert)`를 부르고 `HistoryRestored.summary`만 준다. `NO_ORIGINAL` 규칙(보관 안 됨·새 문서)은 앞에서 그대로 본다.
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`(save_session·new_doc·commands 깨짐 없음)
- [ ] **커밋한다.** `M3g T7: 지난 모습으로 돌아가기`

---

## Task 8: 개발 명령·개발 서버

**Files:**
- 고침: `crates/bitgeul-core/src/commands.rs`(`dev_history_files`·`dev_history_shift`·`dev_rename_file`), `crates/bitgeul-core/src/session/mod.rs`(testkit 도우미: `history_files_for_dev`, `history_shift_for_dev`), `crates/bitgeul-core/tests/commands.rs`
- 고침(필요하면): `crates/bitgeul-devserver/src/main.rs`(새 것이 없으면 손대지 않음 — 명령은 `dispatch` 하나로 생긴다)

**Interfaces:**
- Consumes: T7
- Produces: 개발 명령 셋(규약 표), e2e가 쓰는 길

- [ ] **실패하는 시험을 쓴다.**

```rust
#[test] fn dev_history_files_reports_counts_only() { /* 세 번 저장 → lines 3, packs 1~3, pack_bytes > 0, has_original true, JSON에 경로·번호 글자 없음 */ }
#[test] fn dev_history_shift_then_prunes() { /* 하루에 5번 저장 → shift(40일) → lines 1, 남은 모습 읽기 성공 */ }
#[test] fn dev_rename_file_stays_in_work() { /* work/a.hwp → work/b.hwp 성공, ../ 나 fixture 원본은 FORBIDDEN */ }
#[test] fn dev_history_needs_fixture_root() { /* 픽스처 폴더 없으면 FORBIDDEN */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test commands dev_history dev_rename`
- [ ] **구현한다.** `dev_history_shift`는 `doc_guard` 아래 모든 줄의 `atMs`에서 `ms`를 빼 `rewrite`한 뒤 그 자리에서 `prune(now)`, `history_count`를 다시 읽어 `SaveInner`에 적는다. `dev_rename_file`은 `writable(root, …, &["work"])` 둘 다 거친 뒤 `std::fs::rename`.
- [ ] **통과를 확인한다.** 위 명령 + `cargo clippy --workspace --all-features -- -D warnings`
- [ ] **커밋한다.** `M3g T8: 지난 모습 개발 명령`

---

## Task 9: 가짜 백엔드 기록 모형

**Files:**
- 고침: `ui/src/lib/backend.fake.ts`, `ui/src/lib/backend.fake.test.ts`

**Interfaces:**
- Consumes: T1 TS 규약
- Produces: 가짜 `historyList`·`historyPageSvg`·`historyDiff`·`historyClose`·`historyRestore`, `docRevertOriginal`이 0번 돌아가기와 같은 기록을 남김, 요약의 `historyCount`·`historyFailed`, 시험 도우미 `fake.failNextHistory()`·`fake.markUnreadable(docId, version)`·`fake.setHistoryClock(ms)`·`fake.slowThumbs(ms)`

- [ ] **실패하는 시험을 쓴다.**

```ts
it('받은 문서를 고쳐 저장할 때마다 모습이 하나씩 는다', async () => {
  // 열기(historyCount 0) → 고침·저장 → 2(받은 원본 + 1) → 또 → 3. 목록은 새것부터, 끝이 original
});
it('찾아 바꾸기 고침은 replace 출처', async () => {});
it('historyDiff는 문단 글로 견주고 지금 문서 자리를 준다', async () => { /* 가짜 쪽 좌표: 문단 i → y = 40 + 24*i */ });
it('historyRestore는 그 글로 바꾸고 before를 준다, 다시 before로 가면 되돌아온다', async () => {});
it('새 문서는 빈 목록이고 historyRestore는 BAD_ARGS', async () => {});
it('읽을 수 없는 모습은 readable false, 쪽 그림·견주기·돌아가기 모두 HISTORY_UNREADABLE', async () => {});
it('failNextHistory 뒤 저장은 saved이고 historyFailed true, 다음 저장에 false', async () => {});
it('저장 상태가 needsLocation이면 historyRestore는 RESTORE_BLOCKED', async () => {});
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/backend.fake.test.ts`
- [ ] **구현한다.** 가짜 문서마다 `versions: { version, atMs, paras: string[], sources }[]`. 쪽 그림은 문단 글을 `<text>`로 늘어놓은 작은 SVG(지금 가짜 `pageSvg` 모양을 따른다). 견주기는 같은 규칙(문단 글, 같은 자리 짝은 바뀜)의 단순 LCS.
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3g T9: 가짜 백엔드에 지난 모습`

---

## Task 10: 부채 상태

**Files:**
- 새로: `ui/src/lib/history/historyFan.svelte.ts`, `ui/src/lib/history/historyFan.svelte.test.ts`, `ui/src/lib/history/fanLayout.ts`, `ui/src/lib/history/fanLayout.test.ts`
- 고침: `ui/src/lib/docs/docs.svelte.ts`(+시험: 탭마다 `HistoryFan`, 탭 바꾸기·닫기에서 접기, `historyFailed` 오르는 때 알림 한 번, 돌아간 뒤 요약 갱신), `ui/src/lib/stage/Paper.svelte`(겹친 종이 각도 상수를 `fanLayout`에서 가져옴 — 모양 그대로)

**Interfaces:**
- Consumes: T9
- Produces: 규약 절의 `HistoryFan`·`fanLayout`, `DocsStore.fan(docId): HistoryFan | null`, `DocsStore`가 `historyFailed` 상승 때 `onNotice(HISTORY_TEXT.saveFailed)`(탭마다 한 번, `false`로 내려간 뒤 다시 오르면 또 한 번), `DocsStore.restoreTo(docId, version, settle)`·`undoRestore(docId, settle)`

- [ ] **실패하는 시험을 쓴다.**

```ts
// fanLayout.test.ts
it('보이는 장수는 너비에 따라 5~9', () => {
  expect(visibleCount(400)).toBe(5); expect(visibleCount(1440)).toBe(9); expect(visibleCount(10_000)).toBe(9);
});
it('fanWindow는 초점을 안에 두고 끝에서 멈춘다', () => {
  expect(fanWindow(20, 0, 7)).toEqual({ first: 0, last: 6 });
  expect(fanWindow(20, 19, 7)).toEqual({ first: 13, last: 19 });
  expect(fanWindow(3, 1, 7)).toEqual({ first: 0, last: 2 });
});
it('겹친 종이 각도는 시연 값 그대로', () => { expect(STACK_ANGLES).toEqual([3.4, 6.1, 8.6]); });

// historyFan.svelte.test.ts (가짜 백엔드)
it('펼치면 목록을 받고 가장 최근 모습에 초점', async () => {});
it('빈 목록이면 empty 상태', async () => {});
it('축소 그림은 보이는 창 안의 것만, 가까운 것부터 하나씩', async () => {
  // slowThumbs → 요청 차례 기록이 [최근, 둘째, …], 동시에 하나
});
it('지금 쪽이 그 모습 쪽 수보다 크면 마지막 쪽을 그린다', async () => {});
it('고르면 견주기를 묻고, 다른 것을 고르면 앞 답은 버린다', async () => { /* 늦게 온 앞 답이 diff를 덮지 않는다 */ });
it('읽을 수 없는 모습을 고르면 unreadable', async () => {});
it('돌아가면 접히고 lastRestore가 생기고, undoRestore는 before로 간다', async () => {});
it('편집이 생기면 lastRestore가 사라진다', async () => {});
it('닫으면 history_close를 한 번 부른다', async () => {});
// docs.svelte.test.ts
it('탭을 바꾸면 앞 탭의 부채가 접힌다', async () => {});
it('closing_tab_with_open_fan_cleans_up', async () => { /* 펼친 채 닫기 → historyClose 불림, fan(docId) null */ });
it('historyFailed가 처음 오를 때만 알린다', async () => {});
it('restoreTo 실패(RESTORE_BLOCKED)는 던지고 부채는 열린 채', async () => {});
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/history src/lib/docs`
- [ ] **구현한다.** `HistoryFan`은 순수 상태 + 백엔드 호출만(DOM 없음). 축소 그림 줄은 창(`fanWindow`) 안에서 초점에 가까운 차례로 하나씩 묻고, 탭이 바뀌거나 닫히면 멈춘다. SVG는 `view/sanitize.ts`의 `sanitizeSvg`를 거친다. 돌아가기 전에 `settle`(남은 화면 고침 보내기)을 기다린다(지금 `revertOriginal`과 같다).
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3g T10: 기록 부채 상태`

---

## Task 11: 부채 화면

**Files:**
- 새로: `ui/src/lib/history/FanStack.svelte`(닫힌 부채: 겹친 종이와 끌기·누르기 손잡이), `ui/src/lib/history/HistoryFanView.svelte`(펼친 부채. 계획 때 이름은 `HistoryFan.svelte`였으나 `historyFan.svelte.ts`와 대소문자만 달라 바꿨다), `ui/src/lib/history/ChangeMarks.svelte`(바깥 여백 빛 띠), 각 시험(`*.svelte.test.ts`)
- 고침: `ui/src/lib/view/DocView.svelte`(지금 쪽 뒤에 `FanStack`, 쪽 층 위에 `ChangeMarks`, 새 props `historyCount`·`fan`·`onfanopen`)

**Interfaces:**
- Consumes: T10
- Produces: 컴포넌트 셋. `FanStack` props `{ count: number; onopen: () => void }`, `HistoryFan` props `{ fan: HistoryFan; nowMs: number; onrestore: () => void; onclose: () => void }`, `ChangeMarks` props `{ marks: DiffMark[]; places: PagePlace[]; zoom: number }`

- [ ] **실패하는 시험을 쓴다.**

```ts
// FanStack
it('count 0이면 아무것도 그리지 않는다', () => {});
it('count만큼(최대 3) 종이를 그리고 --fan-fill-i를 쓴다', () => {});
it('가장자리를 누르거나 24px 넘게 끌면 onopen', () => {});
// HistoryFan
it('listbox 이름은 지난 모습, 종이는 option이고 이름은 시각 글과 출처', () => {
  // 0번 종이 이름 '받은 그대로', 읽을 수 없는 종이 이름 끝 ', 이 모습은 읽을 수 없습니다.'
});
it('빈 목록이면 아직 지난 모습이 없습니다.', () => {});
it('화살표·Home·End로 옮기고 Enter로 고른다, Esc는 onclose', () => {});
it('고르면 그 종이 아래에 이 모습으로 돌아가기·닫기 두 단추만', () => {});
it('다른 곳 수 글: 다른 곳 N / 지금과 같습니다. / 다른 곳이 많습니다.', () => {});
it('지금 파일과 같은 모습(current)은 돌아가기 단추가 꺼져 있다', () => {});
it('renders_only_window_and_scrolls', () => { /* 30장 → DOM option은 visibleCount개, End 누르면 창이 끝으로 */ });
it('축소 그림이 오기 전에는 빈 종이', () => {});
it('출처 점은 출처마다 하나, 색은 테마 변수', () => {});
it('reduced-motion이면 옮김 효과가 없다(소스)', () => { /* CommandList 시험과 같은 방식으로 CSS 검사 */ });
it('펼칠 때 초점은 가장 최근 종이, 닫으면 onclose 뒤 초점은 부른 쪽이 돌린다', () => {});
// ChangeMarks
it('표시는 쪽 자리 + y*zoom에 놓이고 removed는 짧은 점', () => {});
it('보이는 쪽의 표시만 DOM에 둔다', () => {});
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/history src/lib/view`
- [ ] **구현한다.**
  - 겹친 종이는 `Paper.svelte`의 `.sheet` 모양(오른쪽 아래 축, `STACK_ANGLES`·`STACK_PIVOT`)을 그대로 쓰되 크기는 그 쪽 상자(`places[curIndex]`)에 맞춘다. 끌기·누르기 손잡이는 겹친 종이가 삐져나온 오른쪽·아래 가장자리 띠(종이 밖)이고 `button`(이름 `지난 모습`)이다.
  - 펼친 부채는 지금 종이 오른쪽으로 부채꼴(`sheetPose`, 가장 최근이 종이에 가깝고 끝이 `받은 그대로`). 종이 안은 정리한 SVG를 `object-fit: contain`처럼 줄여 넣는다(종이 안에 효과 없음). 종이 아래 시각 글·출처 점. 고른 종이 아래에 단추 둘. 다시 끌어 종이 쪽으로 40px 넘게 밀면 `onclose`.
  - 움직임: 펼침·접힘 `transform` 0.3초 한 번, `@media (prefers-reduced-motion: reduce)`와 `[data-effects='plain']`에서 없음. 색은 `--fan-fill-*`·`--fan-stroke-*`(3장 넘는 종이는 2번 값), 출처 점은 `typed`=`--mark-b`, `replace`=`--mark-a`, `restore`·`revert`=`--fan-stroke-0` 테두리의 속 빈 점(시안과 견줄 것).
  - 빛 띠는 `Paper.svelte` `.mark`와 같은 모양(8px 폭, 둥근 끝, `--mark-a`→`--mark-b`, plain이면 그림자 없음), 쪽 왼쪽 바깥 24px.
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3g T11: 기록 부채 화면`

---

## Task 12: 잇기

**Files:**
- 고침: `ui/src/App.svelte`(부채 열기·닫기·돌아가기·알림 단추·초점), `ui/src/lib/chrome/commands.ts`(+시험: `{ kind: 'history' }`, `historyCommandItems`), `ui/src/lib/edit/editor.svelte.ts`(+시험: `onUndoEmpty` 갈래), `ui/src/lib/edit/EditSurface.svelte`(부채가 펼쳐진 동안 입력 막음 prop `blocked`)
- 새로: `ui/src/lib/chrome/ActionNote.svelte`(글 + 단추 하나 알림, +시험)

**Interfaces:**
- Consumes: T11, T10
- Produces: `/기록` → 지금 탭 부채 펼치기, 명령 목록 줄 `{ id: 'history', name: '기록', hint: '지난 모습 펼치기' }`(보기 전용·잠긴 문서에서도 켜짐, 기록이 0이어도 켜짐 — 빈 상태를 보인다), 돌아간 뒤 알림 `{시각 글} 모습으로 돌아갔습니다.` + `되돌리기`(8초), Ctrl/Cmd+Z 이어 받기, 저장 카드 `받은 원본으로 되돌리기` 줄은 그대로

- [ ] **실패하는 시험을 쓴다.**

```ts
// commands.test.ts
it('기록 명령', () => {
  expect(parseCommand('/기록')).toEqual({ kind: 'history' });
  expect(parseCommand('기록 무엇')).toEqual({ kind: 'unknown', name: '기록 무엇' });
});
it('명령 목록에 기록 줄이 있다', () => {});
// editor.svelte.test.ts
it('되돌릴 것이 없고 onUndoEmpty가 true를 주면 그것만 한다', async () => {});
it('되돌릴 것이 있으면 onUndoEmpty를 부르지 않는다', async () => {});
// EditSurface.test.ts
it('blocked면 글자 넣기·붙여넣기·끌어 놓기를 보내지 않는다', () => {});
// ActionNote.svelte.test.ts
it('글과 단추 하나, 단추를 누르면 onaction 뒤 사라진다, role=status', () => {});
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/chrome src/lib/edit`
- [ ] **구현한다.** 부채가 펼쳐진 탭은 `EditSurface.blocked = true`이고 창 글쇠 처리(`keyAction`)보다 앞에서 부채가 화살표·Home·End·Enter·Esc를 받는다(입력 막대에 초점이 있으면 막대가 받는다). `/기록`은 막대를 비우고 펼친다. 돌아가기는 `store.restoreTo` → 성공하면 부채 접기, 종이에 초점, 알림. 알림 `되돌리기`와 Ctrl+Z 이어 받기는 같은 `store.undoRestore`. `RESTORE_BLOCKED`면 부채를 열어 둔 채 오류 문구를 알리고 그 탭 저장 카드를 연다. `HISTORY_UNREADABLE`이면 `HISTORY_TEXT.unreadable`.
- [ ] **통과를 확인한다.** `pnpm -C ui vitest run`, `pnpm -C ui check`, 개발 서버(T8 뒤)로 손 확인 한 번(두 테마)
- [ ] **커밋한다.** `M3g T12: 기록 부채 잇기와 /기록`

---

## Task 13: e2e·한컴 꾸러미·README·기술문서

**Files:**
- 새로: `ui/e2e/history.spec.ts`
- 고침: `ui/e2e/fixtures.ts`(`historyFiles`·`historyShift`·`renameFile` 도우미)
- 새로: `crates/bitgeul-core/examples/m3g_hancom.rs`, `Cargo.toml` `[[example]]`(`m3f_hancom` 모양)
- 고침: `README.md`, `docs/기술문서.md`

**Interfaces:**
- Consumes: T8, T12
- Produces: e2e 장면, 한컴 확인 꾸러미, 문서

- [ ] **e2e 장면을 쓴다.** (`for (const f of ['hwpx', 'hwp'])`, 실제 핵심부·개발 서버)

| 장면 | 확인 |
|---|---|
| 고치고 저장 세 번 | 종이 뒤 겹친 종이 3장, `/기록` → `listbox` `지난 모습`에 `option` 넷, 끝이 `받은 그대로` |
| Esc로 닫기 | 부채 사라짐, 초점이 종이 |
| 종이 고르기 | `다른 곳 N`(N ≥ 1), 바깥 여백 빛 띠 N곳 이하·1곳 이상 |
| 돌아가기 | `이 모습으로 돌아가기` → 부채 접힘, 글이 그 시점과 같음(`inspectFile`), 알림 `… 모습으로 돌아갔습니다.` |
| 되돌리기 | 알림 `되돌리기` → 글이 최신, 모습 수 +2 |
| Ctrl+Z로 되돌리기 | 돌아간 뒤 Ctrl/Cmd+Z → 최신 |
| 닫았다 다시 열기 | 문서 닫고 같은 파일 다시 열기 → 모습 수 그대로 |
| 옮긴 파일 | `renameFile`로 다른 이름 → 열기 → 모습 이어짐 |
| 새 문서 | `+`로 만들고 고쳐 저장 → 겹친 종이 없음, `/기록` → `아직 지난 모습이 없습니다.` |
| 글쇠만으로 | 막대 열기·`/기록`·Enter → 화살표·Enter·Tab·Enter(돌아가기) → 알림 단추까지 마우스 없이 |
| 솎아 내기 | 한 문서에 저장 다섯 번 → `historyShift(40일)` → 다시 펼치면 모습 둘(받은 그대로 + 하나) |
| 테마 | aurora·holo 둘 다 펼친 부채 화면을 찍어 첨부(시안과 견줄 것) |

- [ ] **한컴 꾸러미.** `cargo run -p bitgeul-core --features testkit --example m3g_hancom -- <내보낼 폴더>`가 testkit 문서(hwp·hwpx)로 `DocManager`를 써서 고쳐 저장 세 번 → ① 둘째 모습으로 돌아간 파일 ② 받은 그대로로 돌아간 파일을 내보낸다. 예제가 스스로 ①이 둘째 저장본과, ②가 받은 원본과 **바이트까지 같은지** 검사하고(다르면 멈춤) `볼 것.txt`에 "한컴에서 경고 없이 열리는지"만 적는다. 남의 문서는 넣지 않는다.
- [ ] **README.** 기록 부채(겹친 종이 끌기·누르기, `/기록`), 저장할 때마다 지난 모습이 쌓인다는 것, 돌아간 뒤 `되돌리기`·Ctrl+Z, "아직 안 되는 것"에 모양만 바뀐 문단·이 앱에서 만든 문서의 첫 세션 기록.
- [ ] **기술문서.** "지난 모습 기록" 절을 구현에 맞춘다: 한 모습 = 성공한 저장 하나(편집 묶음마다가 아니다), 조각 나눔 상수·`versions.jsonl` 세 가지 줄 모양·`chunks/` 대신 모습마다 묶음 `packs/<n>.pack`(묶음 0 = 원본, 묶음만 줄, 일부만 쓰이는 묶음의 남는 자리), `thumbs/`는 미룸(펼칠 때 그린다), 출처 값(`typed`·`replace`·`restore`·`revert`, `ai`·`check`는 자리만), 새 문서 규칙, 솎아 내기 규칙(UTC 하루), 기록 실패는 저장을 막지 않음, 두 복사본이 한 기록에 섞이는 한계, 미리 보기 스레드(한 번에 엔진 하나), `before-revert-<ms>`는 받은 원본 되돌리기에서만. 372·537행의 "기록 부채의 축소 그림은 핵심부가 Skia로 만든다"는 "지금은 SVG를 화면이 줄인다"로 고친다. 지우개 단계가 `history/`를 다뤄야 함을 한 줄.
- [ ] **돌린다.** `pnpm -C ui exec playwright test e2e/history.spec.ts`, 이어 e2e 전체, `cargo test --workspace --all-features`, `pnpm -C ui check`, `pnpm -C ui vitest run`
- [ ] **커밋한다.** `M3g T13: 지난 모습 e2e·한컴 꾸러미·문서`

---

## 끝낸 뒤 조율자가 할 것

- **시안과 견줄 것**: Penpot '펼친 기록 부채'(테마별 한 장)와 T13이 찍은 두 테마 화면을 견준다 — 부채꼴 각도·장수, 종이 채움·테두리(`fan*`), 시각 글 자리, 출처 점 색, 고른 종이 아래 단추 자리, 빛 띠. 다르면 T11 값만 고친다.
- 한컴 꾸러미를 사람이 한컴에서 연다(경고 없이 열리는지).
- 맥에서 10MB 문서 첫 기록 시간(묶음·줄 `F_FULLFSYNC` 두 번)을 한 번 잰다(T3 측정은 리눅스).

---

## 조율자가 검토하며 정한 것 (2026-12-18)

- 펼친 부채 컴포넌트 파일 이름은 `HistoryFanView.svelte`다. 본문 T11·T12에서 "`HistoryFan` 컴포넌트"라고 한 것은 모두 이 파일을 가리킨다(상태 클래스 `HistoryFan`은 `historyFan.svelte.ts` 그대로).
- 펼친 부채는 창 전체를 덮는 층 위, 오른쪽 받침판(`--glass-bar`)에 그린다. 받침판이 지금 종이의 오른쪽 일부를 덮는 것을 받아들였다(밝은 배경에서 시각 글이 읽히지 않아서). 바뀐 곳 빛 띠는 왼쪽 여백이라 가려지지 않는다.
- 가짜 백엔드의 `docRevertOriginal`에는 `RESTORE_BLOCKED`가 없다(기존 시험이 `problem` 상태에서 되돌리기 성공을 기대한다). 실제 핵심부(T7)의 동작이 정해진 뒤 T13이 가짜를 맞춘다.
- e2e에서 쪽 그림을 한 번만 읽는 자리(`edit.spec.ts`, `picture.spec.ts`)는 T13이 `paperText`·`paperHas`로 바꾼다.
- 개발 서버는 직접 만든 작은 HTTP 서버(`crates/bitgeul-devserver/src/http.rs`)로 바뀌었다. T8은 그 위에서 `handle`에 명령을 더한다.

## T2가 정한 것 (기록 저장소)

- `history::chunk`·`history::store`와 그 안의 타입·함수, `history::doc_guard`, `fsio::append_line`은 `pub`이다(계획은 `pub(crate)`. 통합 시험이 써야 하고, 쓰는 곳이 생기기 전에는 dead_code가 된다).
- 더한 것: `history::try_doc_guard(id) -> Option<HistoryGuard>`, `store::MAX_JSONL_BYTES`(64MiB. 넘으면 `lines()`는 빈 열, `append`·`collect_packs`는 오류를 내고 아무것도 지우지 않는다).
- **저장소 함수는 스스로 잠그지 않는다.** 부르는 쪽이 `history::doc_guard(&id)`를 쥔 채 `append`·`rewrite`·`collect_packs`·`read`·`lines`·`count`를 부른다. 끝 잠금이므로 세션 잠금 1~4와 `ARCHIVE_LOCK`을 놓은 뒤 잡는다.
- `append(id, bytes, &sha, at_ms, &sources)`: 원본 줄을 먼저 쓴다. 마지막 모습 줄(없으면 `original`)과 해시가 같으면 `Appended::Same`. 원본 줄이 없는데 다른 줄이 이미 있으면 jsonl 전체를 원자적으로 고쳐 써 원본 줄을 맨 앞에 끼운다. 출처는 정렬하고 중복을 없앤다.
- 오류: 번호 잘못 `BadArgs`, jsonl 한도 초과·읽기 실패 `HistoryUnreadable`, 쓰기 실패·번호 넘침 `WriteFailed`. `read(id, 0)`은 `original`이 없으면 `BadArgs`.
- 다음 번호는 파일의 가장 큰 `n` + 1이다(묶음만 줄 포함). 솎아 내기는 가장 최근 줄을 늘 남긴다.
- `rewrite(id, keep)`는 `keep`을 그대로 쓴다(원본 줄을 남기려면 `keep`에 넣는다). `collect_packs`는 쓰이지 않는 묶음만 줄도 빼고, 이름이 정확히 `<n>.pack`(n ≥ 1)인 보통 파일만 지운다.
- `fsio::append_line`: 줄 끝에 `\n`이 없으면 붙인다. `write_all` 한 번 뒤 fsync. (파일 끝이 `\n`이 아닐 때의 규칙은 바뀌었다 — 아래 "기록 저장소 꺼짐 대비 고침이 정한 것".)

## T9가 정한 것 (가짜 백엔드)

- 시험 훅: `failNextHistory()`, `markUnreadable(docId, version)`, `setHistoryClock(ms)`, `slowThumbs(ms)`.
- 모습은 `docFlush`가 고친 것을 `saved`로 바꿀 때만 생긴다. 첫 저장에서 받은 원본(0번)이 먼저 생긴다(열기 직후 `historyCount` 0, 첫 저장 뒤 2). 마지막 모습과 글이 같으면 남기지 않는다.
- `historyRestore` 검사 차례: 없는 모습 `BAD_ARGS` → `HISTORY_UNREADABLE` → 보기 전용 `NOT_EDITABLE` → 저장 상태 `needsLocation`·`problem`이면 `RESTORE_BLOCKED`.
- 견주기 띠 좌표(`y = 40 + 24*(i%20)`)는 가짜 `rectOf` 좌표와 다르다. 시험은 좌표 값에 기대지 않는다.

## T10이 정한 것 (부채 상태)

- `HistoryFan`에 더한 칸: `docId`, `loading`, `focus`, `empty`, `focusIndex`, `window`, `visible`(기본 7), `thumbPage`, `thumbsBusy`, 메서드 `restoreTo(version)`. 생성자 opts `now?: () => number`.
- `DocsStore` 생성자 opts `onFanNotice?: (docId, FanNotice) => void`(없으면 글만 `onNotice`로). 돌아가기 알림은 `HistoryFan`이 `{kind:'restored', text, undo:true}`로 낸다.
- `DocsStore.activeId`는 getter/setter다(탭이 바뀌는 모든 길에서 앞 탭 부채를 접으려고).
- `fanOpacity(i)`는 불투명도가 아니라 테마 변수 번호(`min(i, 2)`)를 준다. `visibleCount`는 `floor(너비/160)`을 5~9 안에 둔다.
- 축소 그림은 한 번에 하나씩. 지금 쪽이 그 모습 쪽 수를 넘으면 `PAGE_OUT_OF_RANGE` 뒤 0쪽으로 쪽 수를 알아내 마지막 쪽을 다시 묻는다.

## T11이 정한 것 (부채 화면)

- `sheetPose`: 각도 10°→22°, `dx = FAN_STEP_X(0.56)·i`, `dy = 0.035·i`. `fanGeometry(w, h, count, aspect)`를 `HistoryFanView.svelte`의 module script가 내보낸다.
- 종이 틀의 비는 초점에 가장 가까운 축소 그림의 viewBox에서 읽는다(`svgAspect`, 0.4~2.5로 자름. 오기 전에는 A4 세로). 한 부채 안의 틀은 모두 같은 비다.
- 고른 종이·초점 종이의 틀은 뒤가 비치지 않는다(`--glass-solid` 위에 채움).
- `HistoryFanView`가 내보내는 메서드: `handleKey(e): boolean`, `focusSheet()`. 닫은 뒤 초점은 부른 쪽이 돌린다. 창 크기로 `fan.visible`을 스스로 정한다.
- 빈 목록일 때 `닫기` 단추 하나를 둔다. Tab 돌기는 컴포넌트 안에서 직접 한다(돌아가기 → 닫기 → 종이).
- `DocView`의 빛 띠는 `max(editor.revision, tab.status.revision)`이 견준 때의 수정 번호와 같을 때만 그린다.

## T3이 정한 것 (저장 길에 잇기)

- 출처 차례는 계약(`tests/contract`)대로 `["typed","replace"]`다(계획 주석의 차례와 반대). `SaveInner.sources`는 `BTreeSet<HistorySource>`라 차례가 늘 같다.
- 남기기(`keep_version`)는 `note_saved` 뒤, `ARCHIVE_LOCK` 밖에서 `history::doc_guard` 아래 한 번 돈다. 실패는 `history_failed = true`만 남기고 저장 결과(`Saved`)는 그대로다.
- 문서를 열 때 기록 수를 한 번 읽어 `Ready.historyCount`에 싣는다. 새 문서는 만든 그 세션에서 0이다.
- 남기기 추가 시간(이 기계, release): 1MB 문서 처음 3.9~9.0ms·그 뒤 1.5~1.9ms, 10MB 문서 처음 56.7~59.5ms·그 뒤 18.9~19.9ms. 묶음 크기 ÷ 저장본 20개 합 0.001~0.020. `docs/dev/M3-측정.md` 끝 절.
- 알려진 것(T7에서 고침): `keep_version` 호출이 따로 `catch_unwind`로 싸여 있지 않다. 기록 쪽에서 패닉하면 성공한 저장이 `Problem(WriteFailed)`로 보일 수 있다. T7이 싸고(로그 + `history_failed = true`, 저장은 `Saved`) 시험을 붙인다.

## T4가 정한 것 (솎아 내기)

- "도는 조건"(`needs_prune`)은 `save.rs`가 아니라 `HistoryStore::prune` 안에 있다. 부르는 쪽은 덧붙인 뒤 같은 `doc_guard` 안에서 늘 `prune(id, ctx.now())`를 부르면 된다.
- `SaveOutcome::Saved { history: Option<HistoryKept> }`, `HistoryKept { appended: Result<Appended, ErrorCode>, count: Option<u32> }`. `apply_outcome`은 `count`가 `Some`이면 그 값으로 바꾼다(더하기가 아니다).
- 솎아 낸 모습의 묶음을 남은 모습이 쓰면 그 줄은 "묶음만 줄"로 남는다. 그래서 **모습 번호는 듬성듬성해질 수 있다**(목록·부채는 번호가 이어진다고 가정하지 않는다).
- 차례: jsonl을 원자적으로 고쳐 쓴 뒤에 묶음 파일을 지운다.

## T5가 정한 것 (미리 보기 스레드)

- 스레드 이름 `history-preview`, 엔진은 한 번에 하나(`PreviewKey { doc_id, archive, version }`). 열기·그리기는 `catch_unwind`. 패닉·열기 실패는 그 열쇠를 "못 엶"으로 기억한다. 스레드가 죽었으면 다음 요청이 새로 띄운다. 기다림 `PREVIEW_WAIT` 20초 → `NOT_READY`.
- `Preview::run<T>(key, bytes, f)`는 먼저 바이트 없이 묻고 "없음"일 때만 `bytes()`를 부른 쪽 스레드에서 부른다(`doc_guard`는 그 읽기 동안만).
- `history_list`의 0번(받은 원본)은 `readable`이 늘 true, `at_ms`는 보관한 원본 파일의 수정 시각이다. `current`는 줄 sha가 지금 파일 지문 sha와 같은 가장 새 것 하나.
- `close`·`revert_original`·`Drop`에서 `preview.drop_doc`. `Drop`은 `preview.stop()`도 부른다.
- 문단 글 뽑기(`para_texts`)는 T6 몫으로 넘겼다.
- 확인 못 한 것: 큰 문서 여는 시간, 그리기 도중 패닉 길의 시험(코드만 있다).

## T12가 정한 것 (잇기)

- `/기록`은 `chrome/commands.ts`의 `{kind:'history'}`. 부채가 열려 있으면 `fanView.handleKey`가 `keyAction`보다 먼저 받는다. 편집 면은 `EditSurface`의 `blocked`(= `fan.open`)로 막는다.
- 돌아간 뒤 알림은 `ActionNote`(`role=status`, `data-testid="action-note"`, 8초, "되돌리기" 단추). Ctrl/Cmd+Z는 편집기의 되돌릴 것이 비었을 때 `ed.onUndoEmpty`로 이어져 `store.undoRestore`를 부른다.
- `RESTORE_BLOCKED`면 부채는 열린 채 알림을 띄우고 `DocPills.openCard(id)`로 저장 카드를 연다.
- 알려진 것(T13에서 고침): `EditSurface`의 pointerdown 예외가 스크롤 상자 안 모든 `button`에 걸린다 → 부채 손잡이로 좁힌다. 종이에서 Tab으로 알림 단추에 닿는 길, `barCommand('기록')`이 그림 길로 흐를 수 있는 것, 오류 알림과 받침판 아래 끝의 겹침.

## T4·T5를 합치며 본 것 (2026-12-18)

- 미리 보기 캐시의 열쇠는 (문서, 보관 번호, 모습 번호)뿐이다. 솎아 낸 모습이 캐시에 남아 있으면 탭을 닫거나 다른 모습을 열 때까지 그대로 그려진다. 모습 번호는 다시 쓰이지 않으므로 다른 내용이 나오지는 않는다. 알려진 한계로 둔다(목록에는 더 나오지 않고, 돌아가기는 읽기에서 `HISTORY_UNREADABLE`로 끝난다).
- `original_meta`는 보관한 원본 파일의 시각을 `doc_guard` 없이 읽는다. 그 파일은 바뀌지 않으므로 그대로 둔다.
- `doc_guard`를 쥔 채 미리 보기 스레드의 답을 기다리는 길은 없다. 저장 쪽 `keep_version`이 미리 보기 때문에 막히는 시간은 지난 모습 하나를 읽는 동안뿐이다.

## 기록 저장소 꺼짐 대비 고침이 정한 것 (2026-12-18, `0ec36cd`)

- **규칙: 줄은 끝의 `\n`까지 쓰여야 쓰인 것이다.** `versions.jsonl`의 끝이 `\n`이 아니면 그 꼬리는 JSON이 온전해 보여도 없는 것으로 본다. 읽을 때는 버리고, `fsio::append_line`은 덧붙이기 전에 마지막 `\n` 바로 뒤까지 잘라 낸다(`\n`이 하나도 없으면 길이 0). 계획 본문("Review Focus" 표의 "줄바꿈을 먼저 넣어", "자리·파일 형식"의 "`\n`을 먼저 쓰고")은 옛 규칙이다.
- 까닭: 옛 규칙에서는 JSON은 다 쓰였는데 `\n`만 빠진 채 꺼진 줄이 다음 덧붙이기로 되살아나 같은 번호 줄이 둘이 됐다. 새 모습은 조용히 사라지고 옛 줄은 `HistoryUnreadable`이 됐다.
- 유닉스에서 `append_line`은 `O_NOFOLLOW`로 연다(심볼릭 링크면 `WriteFailed`, 가리키는 파일은 그대로).
- 솎아 낼 것이 없어 jsonl을 고쳐 쓰지 않는 솎아 내기에서는 꼬리가 파일에 남지만, 읽을 때 무시되고 다음 덧붙이기가 자른다.
- 확인 못 한 것: 맥에서 돌려 보지 않았다.

## 되돌린 뒤 저장 고침이 정한 것 (2026-12-18, `14cf25e`)

- 편집 지도가 손대지 않은 구역(`EditJournal::section_untouched`: 구역 지도 `None`이고 그 구역의 칸 목록 지도도 없음)에서는 "줄 배치만 다른 단위"에 R1 줄 배치를 이식하지 않고 받은 그대로 둔다(`preserve::untouched_layout`). 넣고 되돌린 뒤 저장하면 받은 바이트다.
- 이 규칙은 masked 해시가 같은 단위에만 걸린다. 글이 다른 단위는 예전 갈래 그대로다.
- **새 편집 명령을 만들 때**: rhwp를 부르기 전에 그 구역(칸이면 구역과 칸 목록 둘 다)을 `touch`해야 한다. 안 하면 이 규칙이 그 구역의 줄 배치를 받은 것으로 되돌린다(글은 잃지 않지만 쪽 수 검증에서 저장이 거절될 수 있다).
- 남은 것(따로 조사): 칸에 넣고 되돌린 뒤 칸 스타일을 입히면 표본 둘에서 쪽 수 검증 실패, 되돌리기 자체가 `EDIT_FAILED`인 표본 셋. `docs/dev/M3-측정.md`.

## T6이 정한 것 (견주기)

- 문단 글(`DocEngine::para_texts`): 구역마다 최상위 문단 하나가 한 줄이다. 줄 = 자기 글 + 표 칸 문단마다 `\u{1F}` + 칸 글(칸 안 표는 재귀, `text_walk`와 같은 차례). 구역 사이에 `"\u{1E}"` 한 줄. 글 안의 `\u{1E}`·`\u{1F}`는 `\u{FFFD}`로 바꾼다. 그림·글상자·머리말 글은 넣지 않는다.
- 한도: `DIFF_TIME_MS` 300, `DIFF_MAX_D` 2000, `DIFF_MAX_MARKS` 500. 넘으면 오류가 아니라 `too_many: true`(수 0, `marks` 빈 열)로 답한다.
- `marks` 좌표는 지금 문서의 문단 처음 위치(쪽 좌표)다. 지움은 바로 뒤 지금 문단의 처음 위치·높이 0. 이웃한 같은 종류는 한 띠로 합치고 수는 문단 수로 센다.
- `Job::HistoryDiff`는 문서를 바꾸지 않는다(수정 번호·저장 상태·되돌리기 기록 그대로).
- 문단 글 캐시는 부른 쪽 `Preview.texts`에 마지막 열쇠 하나. `drop_doc`·`stop`에서 비운다.
- 알려진 한계: 모양만 바뀐 문단·그림만 바꾼 것은 못 잡는다. 표가 든 문단의 띠 높이는 보통 한 줄이다. 300ms 한도는 견주기(Myers)만 덮고 자리 재기(띠 500개까지)는 덮지 않는다 — 큰 문서에서 그동안 편집 입력이 밀릴 수 있다(뒷정리 과제).

## T7이 정한 것 (돌아가기)

- 차례: 새 문서 `BAD_ARGS`(받은 원본 되돌리기는 `NO_ORIGINAL`)·보기 전용 `NOT_EDITABLE` → `save_now` → 저장 상태가 `NeedsLocation`·`Problem`이거나 고친 것이 남았으면 `RESTORE_BLOCKED` → 모습 읽기(없음 `BAD_ARGS`, 못 읽음 `HISTORY_UNREADABLE`) → 자리가 읽기 전용·없음이거나 지문이 `expect`와 다르면 `RESTORE_BLOCKED` → `before` 남김 → (받은 원본 되돌리기면 `before-revert-<ms>`) → 옛 스레드 끝냄 → 쓰기 → 다시 읽어 견줌 → 기록 줄 → 같은 `docId`로 다시 엶 → `preview.drop_doc`.
- 계획과 달리한 것: 임시 폴더 자리는 막지 않는다(읽기 전용·없음만 막는다. 임시 폴더에서 고친 문서는 저장 상태가 `NeedsLocation`이라 앞에서 막힌다). `save_now` 뒤에도 고친 것이 남으면 거절한다. `before`를 못 남기면 돌아가지 않고 `WRITE_FAILED`다. 0번(받은 원본) 바이트도 해시를 본다.
- `before`는 돌아가기 직전 파일과 바이트가 같은 모습 번호다. `restore(before)`가 "되돌리기"다.
- 돌아간 뒤: `Ready`면 `save: saved`, `revision` 0, 되돌리기 기록 빔. `historyCount`는 보통 +1(남기지 못했던 `before`를 먼저 남겼으면 +2). `history_list`의 `current`는 새 줄(출처 restore/revert) 하나다.
- 기록 쪽 패닉: `keep_version` → `keep_locked`(`catch_unwind`) → 몸통. 잡히면 `history_failed = true`, 저장은 `Saved`. `doc_guard`는 오염돼도 풀어 쓴다.
- 실제 핵심부의 검사 차례는 가짜 백엔드(T9)와 다르다: 실제는 `NOT_EDITABLE`·저장 상태 거절이 모습 읽기보다 먼저다. e2e 작업자가 가짜를 실제에 맞춘다.

## 화면 다듬기(T13 앞부분)가 정한 것

- 편집 면의 클릭 예외는 부채 손잡이(`data-fan-handle`)에만 걸린다.
- 가짜 `docRevertOriginal`도 `NO_ORIGINAL` → `RESTORE_BLOCKED` 차례로 거절한다(`refuseBlockedRestore`). 화면은 `blockedNotice`로 알리고 저장 카드를 다시 연다.
- 돌아간 뒤 알림이 떠 있는 동안 종이에서 **Shift+Tab**을 누르면 `되돌리기` 단추로 간다(Tab은 탭 글자 입력이라 건드리지 않는다). 알림이 사라질 때 초점이 알림 안에 있었으면 편집 면으로 돌려준다.
- 부채가 열린 동안 알림은 위쪽에 뜬다(`.note.onfan`).
- `/기록`은 `App.svelte`의 `runCommand`가 `barCommand`보다 먼저 가른다(고칠 것 없었음).

## T8이 정한 것 (개발 명령)

- 세 명령 모두 기존 `dev_*`와 같은 문 뒤에 있다(`testkit` 기능 + 픽스처 폴더가 없으면 `FORBIDDEN`). 인자 구조체는 `commands.rs`의 `dev` 모듈 안에 둔다(`protocol.rs`에 넣지 않는다).
- `dev_history_files {docId}` → `{lines, packs, packBytes, hasOriginal}`. 수와 참거짓뿐이고 경로·번호·파일 이름은 없다. `lines`는 받은 원본을 뺀 모습 줄 수.
- `dev_history_shift {docId, ms}` → `null`. 모든 모습 줄의 시각을 `ms`만큼 앞당기고(0 밑으로 내려가지 않음) 같은 자리에서 솎아 낸 뒤 `history_count`를 새로 적고 미리 보기 캐시를 비운다. 줄이 비었거나 읽을 수 없으면 아무것도 고치지 않는다. 화면은 `Ready`를 다시 받지 않으므로 e2e는 `docStatus`를 다시 부르거나 부채를 접었다 편다.
- `dev_rename_file {path, to}` → `null`. 두 경로 모두 `work/` 안만. 덮어쓰기는 `FORBIDDEN`, 원본이 없거나 보통 파일이 아니면 `NOT_FOUND`.

## T7을 합치며 본 것

- 받은 원본 되돌리기도 이제 저장 상태가 `Problem`·`NeedsLocation`이면 `RESTORE_BLOCKED`로 거절한다(전에는 저장 실패를 넘기고 되돌렸다). 가짜 백엔드의 `docRevertOriginal`도 같은 차례로 맞춘다.
- 알려진 틈: `restore_inner`에서 `save_now`가 끝난 뒤 옛 작업 스레드를 물릴 때까지 들어온 편집은 말없이 버려질 수 있었다. 화면이 부채가 펼쳐진 동안 편집을 막아 드물지만, 핵심부가 스스로 막도록 따로 고친다(물리기 직전에 수정 번호를 다시 견줘 다르면 `RESTORE_BLOCKED`).

## 방향 바꿈 (2026-12-18)

사용자가 "기능 하나를 완벽하게 하기보다 전체를 어느 정도 완성하고 기능을 더한다"로 방향을 정했다. 그래서 이 계획의 남은 일은 얇게 마무리한다: T13의 화면 시험은 핵심 장면 몇 개만 쓰고, 뒷정리 조사(견주기 자리 재기의 시간 예산, 칸에 넣고 되돌린 뒤 칸 스타일을 주면 쪽 수 검증이 실패하는 문서, 되돌리기 자체가 실패하는 문서)는 두 번째 바퀴로 넘긴다. 다음 계획: `2026-12-18-breadth-first-pass.md`.
