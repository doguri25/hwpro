# 빛글 M2 "고쳐서 저장한다" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 받은 hwp 공문의 본문과 표 칸 글을 커서·선택·한글 조합·되돌리기·복사·붙여넣기로 고치면, 저장 단추 없이 그 자리에 자동 저장되고(고치지 않은 문단은 원본 바이트 그대로), 처음 받은 원본은 보관되어 언제든 되돌릴 수 있게 한다. hwpx는 관문을 통과할 때만 같은 길로 연다.

**Architecture:** 편집은 핵심부가 한다. `DocEngine`이 rhwp `DocumentCore`의 하위 편집 함수를 `begin_batch_native`/`end_batch_native`로 감싸 요청 하나를 조판 한 번으로 처리하고, 우리 명령 기록(역연산)으로 되돌리며, 편집 지도(`EditJournal`)를 들고 있다. 저장은 문서 작업 스레드에서 R1을 내보낸 뒤, 따로 도는 저장 스레드가 원본·R0'·R1 세 벌을 병합하고, 임시 파일을 다시 열어 검증한 다음 원자적으로 바꿔 넣는다. 화면부는 숨은 `<textarea>`로 입력을 받아 순수 TS 상태 기계로 의도를 만들고, 문서마다 요청 하나만 날리는 의도 줄로 보낸다. 종이(SVG)는 건드리지 않고 덧그림 층에 커서·선택·미리 보이는 글을 그린다.

**Tech Stack:** Rust 2021, rhwp `=0.9.2`, cfb 0.16, flate2 1, zip 9, sha2 0.11, unicode-segmentation 1(모두 이미 `Cargo.lock`에 있음), Tauri 2.13(+ dialog), webkit2gtk 3.1.0(리눅스만), Svelte 5, TypeScript 5.9, Vitest, Playwright(Chromium CDP).

**Spec:** `docs/PRD.md`(자동 저장 2초, 덧그림 50ms, 알약의 저장 상태, 원본 보관·되돌리기), `docs/기술문서.md`(일부 낡음), **`docs/dev/M2-조사.md`(작업자가 사실로 쓰는 것. 기술 문서와 다르면 이것이 이긴다)**, `docs/dev/rhwp-확인.md`, M1 계획(`docs/superpowers/plans/2026-12-15-m1-open-and-view.md`)의 명령 규약.

## 계획을 쓰며 새로 확인한 사실 (2026-12-15, 소스 읽기)

스파이크 결과는 `docs/dev/M2-조사.md`에 모았다. 아래는 계획을 쓰며 소스를 다시 읽어 더한 것이다.

| 확인한 것 | 결과 |
|---|---|
| `native_hit_test`의 지원 검사 | **한다.** 스파이크 보고의 "안 한다"는 틀렸다. 글상자 안·안쪽 컨트롤·글자처럼 취급하는 개체가 든 문단을 누르면 `Unsupported`. 물러설 곳은 `hit_test_native` JSON(조사 4.3) |
| 공개되지 않은 위치 함수 | `move_vertical_native`, `get_selection_rects_native`, `get_line_info_native`, `get_cursor_rect_by_path_native` 등은 `pub(crate)`. `Unsupported`일 때 위아래 이동·선택 사각형·줄 처음/끝은 공개 함수로 우리가 만든다(T4) |
| 줄 처음·끝 API | 타입 있는 판에도 없다. T4가 히트 시험으로 만든다 |
| 시험 문서 재료 | rhwp 공개 함수로 표(`create_table_native(sec, para, offset, rows, cols)`), 칸 안 표(`create_table_in_cell_by_path_native`), 각주(`insert_footnote_native(sec, para, offset)`), 머리말(`create_header_footer_native`)을 만들 수 있다. 만든 뒤의 문단 번호·칸 번호는 T1이 시험으로 확인해 `testkit` 주석에 적는다 |
| 해시 크레이트 | `sha2` 0.11.3이 이미 잠금 파일에 있다(rhwp). 스파이크의 0.10 대신 0.11을 쓴다. `unicode-segmentation` 1.14.0도 있다 |
| tauri | `app.path().app_data_dir()`, `RunEvent::ExitRequested{api}` + `api.prevent_exit()`, dialog 플러그인 `blocking_save_file`·`set_file_name`·`set_directory`가 있다 |
| 맥 fsync | `File::sync_all`이 맥에서 `F_FULLFSYNC`를 쓰는지 소스로 확인하지 못했다. 그래서 맥에서는 `libc::fcntl(fd, F_FULLFSYNC)`를 직접 부른다(T8) |

## Global Constraints

- M1 것 그대로: rhwp `=0.9.2`(기능 플래그 없음), 우분투 24.04·macOS, 이름(빛글, `kr.bitgeul.editor`, 크레이트 이름), 화면 글·오류 문구 한국어와 코드 이름 영어, 네트워크 없음, 배포 앱에서 화면부가 경로를 보내는 명령 없음, 남의 표본을 저장소에 넣지 않음(시험 문서는 `testkit`). 작업자는 `cargo fmt`와 `cargo clean`을 돌리지 않는다(다른 작업자의 파일과 함께 쓰는 빌드 캐시를 건드린다).
- 새 런타임 의존: 핵심부 `cfb = "0.16"`, `flate2 = "1"`, `zip = { version = "9", default-features = false, features = ["deflate"] }`, `sha2 = "0.11"`, `unicode-segmentation = "1"`, 유닉스 전용 `libc = "0.2"`(`F_FULLFSYNC`, `access`); src-tauri 리눅스 전용 `webkit2gtk = { version = "=3.1.0", features = ["v2_38"] }`. 이 밖에 늘리지 않는다. 화면부 새 런타임 패키지 없음.
- **받은 파일은 검증을 통과한 바꿔 넣기로만 바뀐다.** 병합·검증·디스크 확인 중 하나라도 실패하면 받은 파일을 건드리지 않고 상태를 "문제"나 "저장할 곳 필요"로 둔다. rhwp 자체 저장(R1)으로 물러서는 길은 없다.
- 파일 쓰기는 `fsio.rs`(원자적 쓰기·디스크 확인)와 `archive.rs`(보관함, `fsio` 함수만 씀) 두 곳에서만 한다. 다른 모듈은 `std::fs`로 쓰지 않는다.
- 새 오류 코드·이유 코드와 문구는 "명령 규약" 표를 글자 그대로 쓴다.
- `dev_*` 명령과 시험 훅(`*_for_test`)은 `testkit` 기능이 켜졌을 때만 컴파일한다(`#[cfg(feature = "testkit")]`). 배포 앱(`src-tauri`의 일반 의존)은 `testkit`을 켜지 않으므로 그 코드가 아예 들어가지 않는다. T9가 `scripts/check-deb.sh`에 "배포 실행 파일에 `dev_alter_file` 문자열이 없다"를 보는 한 줄을 더해 지킨다.
- 커밋: **작업자는 `git add`·`commit`·`stash`·`checkout`·`reset`을 하지 않는다.** 조율자가 작업의 Files만 골라 커밋한다. 작업자는 자기 Files 밖 파일을 고치지 않는다. 각 작업의 "커밋" 단계는 조율자 몫이다.
- M2에 넣지 않는 것: 글자·문단 서식, 표 구조·그림 편집, 찾기, 기록 부채·편집 일지(충돌 복구), 바깥 변경 감시, 머리말·각주·글상자 편집, 모두 선택, 낱말·문단 선택(두·세 번 누르기), 화면 낭독용 숨은 글, 새 문서, 마크다운, AI, 녹음, ODT, 인쇄·PDF.
- 성능은 재서 보고만 한다(T18 `docs/dev/M2-측정.md`). 막지 않는다.

## Review Focus

1. **받은 파일이 망가지거나 덮이는 일** — 검증 실패, 저장 직전 다른 프로그램이 바꾼 파일, 읽기 전용, 임시 폴더, 병합 실패에서 받은 파일이 바이트까지 그대로여야 한다. → T8 `swap_refuses_when_disk_changed`, T9 `verify_failure_leaves_original_untouched`, T9 `changed_on_disk_needs_location`, T7 `merge_refuses_new_section_stream`.
2. **고치지 않은 문단의 바이트 보존** — 여러 명령을 쌓고, 되돌리고, 표 칸을 고친 뒤 저장해도 손대지 않은 최상위 문단 단위는 원본과 같아야 한다(줄 배치 이식만 예외). → T7 `untouched_units_are_byte_identical`, T7 `undo_to_clean_saves_original_bytes`, T7 `corpus_save_scenarios`(표본 관문).
3. **한글 조합이 빠지거나 두 번 들어가지 않음** — ibus의 빈 `compositionend`, 조합 중 Enter·클릭·Ctrl+Z, 빠르게 치기. → T13 `ibus empty compositionend then commit`, T6 `commit_clears_slot_and_is_one_undo_step`, T15 `compose followed by type drops the compose`, T18 `ime.spec.ts`.
4. **빠르게 치는 동안 순서와 묶음** — 요청은 문서마다 하나만 날고, 그동안 친 글자는 한 요청으로 합쳐지며, 낡은 수정 번호의 쪽 그림이 새것을 덮지 않아야 한다. → T15 `merges type intents while one is in flight`, T15 `drops svg older than drawn revision`, T18 `edit.spec.ts` "빠르게 치기".
5. **닫기·종료와 조합·저장의 만남** — 조합 중이거나 저장 대기 중에 탭을 닫거나 앱을 끝내도 임시 조합 글은 저장되지 않고, 고친 내용은 저장을 마친 뒤 닫혀야 한다. → T6 `composition_is_not_in_export`, T9 `close_flushes_pending_save`, T9 `save_is_deferred_while_composing`.

---

## 편집 모형 (핵심부)

- **위치** `TextPos { section, para, offset, cell }`. `para`는 최상위 문단, `offset`은 컨트롤을 뺀 `para.text`의 스칼라 순번. 표 칸 안이면 `cell`이 바깥부터 `CellStep { control, cell, para }` 열이고, 이때 `offset`은 가장 안쪽 칸 문단의 순번이다(rhwp `NativeTextPosition`과 같은 뜻). 화면부는 위치를 해석하지 않고 그대로 돌려보낸다.
- **컨테이너**: 본문 구역 하나, 또는 칸 하나(= `section`, `para`, `cell`에서 마지막 `para`를 뺀 열). **선택**은 컨테이너를 넘지 않는다. **이동**은 칸 안에서는 그 칸을 넘지 않고, 본문에서는 구역을 넘는다(구역 끝에서 →·↓는 다음 구역 첫 문단 처음, 구역 처음에서 ←·↑는 앞 구역 마지막 문단 끝. Shift로 선택을 넓히는 중이면 구역 끝에서 멈춘다 — `doc_select`가 자른다). Ctrl+Home/End는 문서 처음(구역 0 본문 처음)·끝(마지막 구역 본문 끝)으로 간다.
- **명령** `EditCmd`: `InsertText{at,text}`(text에 `\n`·`\r` 금지, `\t` 허용), `DeleteRange{from,to}`(같은 컨테이너, from ≤ to), `SplitParagraph{at}`, `JoinWithPrevious{at}`(at.offset은 0이어야 함. 컨테이너 첫 문단이면 아무것도 안 함). 핵심부는 `DeleteRange`가 "문단 p의 끝 → p+1의 처음"뿐이면 `JoinWithPrevious{p+1}`로 바꿔 실행한다(되돌리기가 정확해지도록).
- **요청 하나 = 배치 하나**: `apply(cmds)`는 조합 칸을 먼저 비우고 → 모든 위치를 검사하고 → `begin_batch_native` → 명령을 차례로 실행(앞 명령 결과 위에 다음 명령 위치를 해석) → `end_batch_native`(조판 1회). 중간 rhwp 호출이 실패하면 이미 실행한 명령의 역연산을 거꾸로 실행하고 `end_batch` 뒤 `EDIT_FAILED`.
- **수정 번호** `revision: u64`: 열 때 0, `apply`·`undo`·`redo`·`compose`가 문서를 바꾸면 +1. `page_svg`의 `rev`는 그 쪽을 그릴 때의 수정 번호다(같은 수). 문서가 바뀌면 SVG 캐시와 rhwp 쪽 캐시를 모두 버린다.
- **결과 커서**: InsertText → at + 글자 수, DeleteRange → from, Split → (para+1, 0), Join → (앞 문단, 합치기 전 앞 문단 길이). 칸 안이면 마지막 `CellStep.para`가 바뀐다.
- **편집 지도** `EditJournal`: 구역마다 "지금 최상위 문단 → 원본 최상위 문단 번호(None = 새 문단)". 처음 손댈 때 항등 지도로 만들고, 우리 명령으로만 갱신한다(나누기: 뒤 반쪽 None 끼움, 합치기·여러 문단 지우기: 사라진 문단 지움, 칸 편집: 바꾸지 않음). rhwp 이벤트 기록은 쓰지 않는다(스파이크에서 둘이 100% 같았다).
- **원본 기준 R0'**: 처음 문서를 바꾸기 직전(첫 `apply`/`compose`) 한 번 만든다(hwp: raw 스트림을 떼고 export, hwpx: `export_hwpx_native`). 첫 저장 때 `PreserveBase`(단위 해시)로 바꾸고 바이트는 버린다.
- **되돌리기**: 우리 명령 기록. 역연산은 넣기↔지우기, 나누기↔합치기(`ParaMeta` 보관). 지우기는 지울 글과 글자 모양 구간(`get_char_shape_runs_*`)을 미리 받는다. 지울 범위의 문단에 컨트롤이 하나라도 있으면 `capture_delete_range_native`로 문단 조각을 잡는다(복원은 전체 재조판이라 비싸다). 묶음마다 고친 구역의 편집 지도 사본을 둔다. 연달아 친 글자는 1초 안이고 이어진 자리면 한 묶음. 한도 `UNDO_MAX_GROUPS = 200`, 조각 `UNDO_MAX_FRAGMENTS = 32`(넘으면 오래된 묶음부터 버리고 조각은 `discard_delete_fragment_native`).
- **조합 칸**: 문서마다 하나 `(at, len)`. `compose(at, text)`는 배치 하나에서 옛 임시 글을 지우고 새 임시 글을 넣는다. 임시 글은 되돌리기 기록·편집 지도에 들어가지 않고, 저장은 조합 중이면 미룬다. `apply`·`undo`·`redo`·닫기는 칸을 먼저 비운다. 질의(`hit`, `caret`, `select`, `move`, `text`)는 임시 글이 있는 지금 문서를 본다. **명령과 `compose`의 위치는 임시 글이 없는 문서 기준이다.**
- **고칠 수 없는 문서**: `editable: false` + 이유. 배포용(`DISTRIBUTION`, 지금은 열지도 않음), HWP 3.0·HML(`OLD_FORMAT`), hwpx(`HWPX_NOT_READY`, T10 관문을 통과하면 풂). 편집 명령은 `NOT_EDITABLE`.

## 저장 설계

1. **언제**: 고친 뒤 1.5초 조용하면(`SaveTiming.quiet_ms = 1500`), 계속 치는 중이면 처음 고친 때부터 30초마다(`max_interval_ms = 30000`). 조합 중이면 미룬다. 탭 닫기·앱 종료는 묻지 않고 남은 저장을 끝낸 뒤 닫는다. 닫는 중인 문서의 파일을 다시 열면, 그 닫기의 저장이 끝난 뒤에 읽는다(안 그러면 새 탭이 옛 내용을 읽고 첫 저장에서 '바깥에서 바뀜'이 된다). 고친 문서가 하나도 없으면 저장 일정 스레드는 잠든다(주기적으로 깨지 않는다).
2. **내보내기**(문서 작업 스레드): `export_for_save()` → `SaveSnapshot { revision, base, r1, journal, text }`. text는 검증용 문단 글(`text_walk`: 최상위 문단 글과 칸 글을 문서 순서로).
3. **병합**(저장 스레드, 앱에 하나): 구역마다 R1 단위 i의 원본 o = journal[i]. o가 있고 R1[i]의 해시 = R0'[o].full → O[o]; masked 해시가 같으면 O[o]에 R1의 PARA_LINE_SEG와 PARA_HEADER 줄 수만 이식; 아니면 R1[i]. o가 None → R1[i]. DocInfo: R1이 O와 태그 16만 다르면 O, 아니면 R0'↔R1 레코드 맞추기(같으면 O, 다르면 R1, 태그 16은 늘 O). O의 CFB에 바뀐 스트림만 갈아 쓰고, R1 전용 스트림은 `/BinData/*`만 더하고 `/RhwpLineSegTags` 등은 뺀다. 새 구역 스트림이 생기면 거부.
4. **쓰기**(같은 저장 스레드): 같은 폴더 임시 파일(`.{이름}.bitgeul-{pid}-{n}.tmp`, 원본 권한) → 쓰기 → fsync(맥 `F_FULLFSYNC`) → 다시 읽어 **검증**: 열린다 / 쪽 수 = R1을 다시 연 쪽 수 / 문단 글 = `SaveSnapshot.text`. 검증용 다시 열기는 앱 전체에서 한 번에 하나(`VERIFY_SLOT`), 보존본을 열어 재고 닫은 뒤 R1을 연다(둘을 같이 들지 않는다). → 바꿔 넣기 직전 디스크 파일이 마지막으로 읽거나 쓴 것과 같은지(크기·mtime ns·SHA-256) → 처음 저장이면 받은 원본을 보관함에 복사 → `rename` → (리눅스) 폴더 fsync → 같은 파일 식별자 갱신. 저장 자리는 여는 순간 `canonicalize`한 실제 경로다(심볼릭 링크로 열었어도 링크를 파일로 바꿔치지 않고 링크가 가리키는 파일을 바꾼다).
5. **그 자리에 못 쓰는 경우**: 읽기 전용(파일 권한에 쓰기 비트가 하나도 없거나 `access(W_OK)`가 실패하거나 폴더에 임시 파일을 못 만듦. 이름 바꾸기는 파일 권한 없이도 되므로 **권한 비트로 판정**해야 읽기 전용 파일을 덮지 않는다. root로 돌아도 0444 파일은 읽기 전용이다), 바깥에서 바뀜, 임시 폴더(메일 첨부), 파일이 사라짐, 경로 없음(바이트로 연 문서) → `저장할 곳 필요(이유)`. "다른 곳에 저장"으로 고른 곳이 그 문서의 저장 자리가 된다.
6. **보관함**: `<데이터 폴더>/history/<문서 번호>/original`(폴더 권한 0700). 문서 번호 = 받은 원본 SHA-256 앞 32자(16진). 색인 `<데이터 폴더>/history/index.json` `{"version":1,"docs":{"<번호>":{"original":"<sha>","latest":"<sha>","savedAtMs":0}}}`를 원자적으로 쓴다. 열 때 파일 해시가 어떤 번호의 original이나 latest와 같으면 그 번호를 쓴다(옮기거나 다시 시작해도 원본을 찾는다).
7. **받은 원본으로 되돌리기**: 저장 대기분을 먼저 끝내고, 지금 파일을 `history/<번호>/before-revert-<ms>`로 보관한 뒤 원본을 같은 원자적 쓰기로 넣고, 같은 문서 번호(`docId`)로 다시 연다.
8. **데이터 폴더**: Tauri는 `app.path().app_data_dir()`(우분투 `~/.local/share/kr.bitgeul.editor/`, 맥 `~/Library/Application Support/kr.bitgeul.editor/`). 개발 서버는 `BITGEUL_DATA_DIR`, 없으면 `<임시 폴더>/bitgeul-dev-data-<pid>`. 시험은 `tempfile`.
9. **임시 폴더 규칙**(`fsio::default_temp_roots()`, 정규화한 앞부분 비교): 리눅스 `std::env::temp_dir()`, `/tmp`, `/var/tmp`, `$XDG_RUNTIME_DIR`, `$XDG_CACHE_HOME`(없으면 `~/.cache`); 맥 `std::env::temp_dir()`, `/private/var/folders`, `/private/tmp`, `~/Library/Caches`, `~/Library/Containers/com.apple.mail/Data/Library/Mail Downloads`, 그리고 경로에 `/Library/Containers/`가 있으면서 그 뒤에 `/Data/tmp/`나 `/Data/Library/Caches/`가 있는 곳(맥 규칙은 [확인할 것]). 개발 서버(디버그)는 `BITGEUL_FIXTURE_DIR`이 있으면 `[<픽스처>/mail-tmp]`만 쓴다(e2e가 규칙을 시험).

## 입력 설계 (화면부)

- **숨은 `<textarea>`** 하나(문서 보기 안, 2px 너비·투명, 높이 = 커서 높이, 커서가 움직일 때마다 커서 자리로 옮김). 이벤트 규칙은 `docs/dev/M2-조사.md` 7.3을 그대로 순수 TS 상태 기계(`imeMachine.ts`)로 만든다.
- **의도 줄**(`intentQueue.ts`): 문서마다 요청 하나만 난다. 그동안 온 글자(`type`)는 하나로 합치고, `compose`는 마지막 것만 남기며, `compose` 뒤에 `type`이 오면 그 `compose`는 버린다(편집이 조합 칸을 비우므로). 끌기 중 `extendTo`는 마지막 것만 남긴다. 나머지는 온 순서대로. 의도는 **보낼 때** 최신 커서·선택으로 명령이 된다.
- **조합 갱신을 핵심부에 보내는 조건**: 그 문서의 직전 편집 요청(`doc_edit`·`doc_compose`) 왕복 시간이 `COMPOSE_LIVE_MAX_MS = 40` 이하일 때만 `compose` 의도를 `docCompose`로 보낸다. 넘으면 조합 중에는 미리 보이기만 하고(핵심부에 보내지 않음) 확정 글만 `type`으로 보낸다. 조합 칸이 이미 차 있는 채로 느려지면 다음 `type`이 칸을 비우므로 따로 취소를 보내지 않는다. 열고 나서 첫 조합은 보낸다(왕복 시간 기록이 없으면 0으로 본다).
- **미리 보이기**: 아직 종이에 없는 글(줄에 있는 `type`·날고 있는 `type`·조합 중 글)을 커서 자리에 커서 높이 글자로, 종이 색 바탕을 깔아 그린다. 그 글을 담은 수정 번호의 커서 쪽 그림이 그려지면 지운다.
- **덧그림 층**: 커서(깜박임은 CSS animation이라 움직임 줄이기·`data-effects='plain'`·`'calm'`에서 자동으로 멈춘다. 멈춘 상태는 보임), 선택 사각형, 미리 보이는 글. 종이 SVG는 건드리지 않는다. 다시 그릴 때 새 그림이 올 때까지 옛 그림을 둔다(오르기·흐려지기 효과 없음). 이미 더 새 수정 번호를 그린 쪽의 낡은 응답은 버린다. 커서가 화면 밖이면 따라 넘긴다. `page_count`가 바뀌면 `doc_pages`를 다시 받는다.
- **글쇠**(맥은 Cmd): 글자, Enter(나누기), Backspace(선택 지우기 / 문단 처음이면 앞 문단과 합치기 / 아니면 한 글자 묶음), Delete(선택 지우기 / 끝이면 뒤 문단 합치기 / 아니면 한 글자 묶음), Tab(탭 글자), ←→↑↓ Home End Ctrl+Home Ctrl+End(+Shift는 선택 넓히기), Shift+누르기, 끌기, Ctrl+Z, Ctrl+Shift+Z·Ctrl+Y, Ctrl+C/X/V(일반 글, 붙인 줄바꿈은 나누기, 요청 하나).
- **복사**: 선택이 바뀌면(비지 않았으면) `doc_text`로 선택 글을 미리 받아 둔다(1MiB까지). `copy`/`cut` 이벤트에서 그 글을 `clipboardData.setData('text/plain')`로 동기적으로 넣는다. 미리 받은 글이 지금 선택·수정 번호 것이 아니면 받은 뒤 `navigator.clipboard.writeText`.

## 명령 규약 (동시에 일하는 작업자는 이 절만 보고 맞춘다)

### 명령 표 (`dispatch` 안, M1 명령에 더함)

| 이름 | 인자 | 결과 | 오류 code |
|---|---|---|---|
| `doc_edit` | `{ docId, cmds: EditCmd[] }` (1개 이상) | `EditResult` | `UNKNOWN_DOC`, `NOT_READY`, `NOT_EDITABLE`, `BAD_POSITION`, `EDIT_FAILED`, `ENGINE_PANIC` |
| `doc_undo` / `doc_redo` | `{ docId }` | `EditResult \| null`(할 것 없음) | 같음 |
| `doc_compose` | `{ docId, at: TextPos, text }` (`""` = 조합 취소) | `EditResult` | 같음 |
| `doc_hit` | `{ docId, page, x, y }` (쪽 px@96dpi) | `Caret \| null`(머리말·꼬리말·각주·글상자·빈 곳) | `UNKNOWN_DOC`, `NOT_READY`, `PAGE_OUT_OF_RANGE` |
| `doc_caret` | `{ docId, pos }` | `CaretRect \| null` | `BAD_POSITION` 외 위와 같음 |
| `doc_select` | `{ docId, anchor, focus }` | `Selection`(focus는 컨테이너 안으로 잘림) | 같음 |
| `doc_move` | `{ docId, pos, motion, preferredX: number \| null }` | `Moved` | 같음 |
| `doc_text` | `{ docId, from, to }` | `string`(문단 사이 `\n`, 탭 `\t`) | 같음 |
| `doc_revert_original` | `{ docId }` | `DocSummary`(같은 docId, 다시 여는 중) | `UNKNOWN_DOC`, `NO_ORIGINAL`, `WRITE_FAILED` |
| `dev_copy_fixture` | `{ src, dst }` (둘 다 픽스처 폴더 기준, dst는 `work/` 또는 `mail-tmp/` 아래) | `null` | `FORBIDDEN` |
| `dev_inspect_file` | `{ path }` (픽스처 기준) | `FileReport` | `FORBIDDEN`, `NOT_FOUND` |
| `dev_alter_file` | `{ path, op: 'makeReadOnly' \| 'appendByte' \| 'remove' }` | `null` | `FORBIDDEN` |
| `dev_save_as` | `{ docId, path }` (픽스처 기준, `work/` 아래) | `DocSummary` | `FORBIDDEN`, `WRITE_FAILED` |

`dev_*`는 `testkit` 기능에서만 컴파일되고(배포 앱에는 없음, `UNKNOWN_COMMAND`), 켜져 있어도 `fixture_root`가 없으면 `FORBIDDEN`. Tauri 전용(`src-tauri/src/open.rs`, `dispatch` 밖): `save_as_dialog { docId }` → `DocSummary | null`(취소).

### Rust 타입 (`crates/bitgeul-core/src/protocol.rs`, 모두 camelCase, 태그 enum은 지금 `DocStatus`처럼 변형마다 `#[serde(rename_all = "camelCase")]`)

```rust
pub struct CellStep { pub control: u32, pub cell: u32, pub para: u32 }
pub struct TextPos { pub section: u32, pub para: u32, pub offset: u32, pub cell: Vec<CellStep> }
#[serde(tag = "kind")]
pub enum EditCmd {
    InsertText { at: TextPos, text: String },
    DeleteRange { from: TextPos, to: TextPos },
    SplitParagraph { at: TextPos },
    JoinWithPrevious { at: TextPos },
}
pub struct CaretRect { pub page: u32, pub x: f32, pub y: f32, pub height: f32 }
pub struct Caret { pub pos: TextPos, pub rect: Option<CaretRect> }
pub struct EditResult { pub doc_id: DocId, pub revision: u64, pub caret: Caret, pub page_count: u32 }
pub struct SelRect { pub page: u32, pub x: f32, pub y: f32, pub width: f32, pub height: f32 }
pub struct Selection { pub anchor: TextPos, pub focus: TextPos, pub rects: Vec<SelRect> }
pub enum Motion { Left, Right, Up, Down, LineStart, LineEnd, DocStart, DocEnd } // camelCase
pub struct Moved { pub pos: TextPos, pub rect: Option<CaretRect>, pub preferred_x: Option<f32> } // Up/Down만 Some
pub struct Editability { pub editable: bool, pub reason: Option<NotEditableReason> }
pub enum NotEditableReason { Distribution, OldFormat, HwpxNotReady } // SCREAMING_SNAKE_CASE
#[serde(tag = "state")]
pub enum SaveState { Saved, Pending, Saving, NeedsLocation { reason: SaveReason }, Problem { reason: SaveReason } }
pub enum SaveReason { ReadOnly, ChangedOnDisk, TempFolder, Missing, NoLocation, VerifyFailed, MergeFailed, WriteFailed, ArchiveFailed } // SCREAMING_SNAKE_CASE
// DocStatus::Ready를 넓힌다
Ready { page_count: u32, revision: u64, editable: Editability, save: SaveState, original_kept: bool },
pub struct FileReport { pub size: u64, pub sha256: String, pub page_count: u32, pub paragraphs: Vec<String> } // 개발 전용
// 인자
pub struct EditArgs { pub doc_id: DocId, pub cmds: Vec<EditCmd> }
pub struct ComposeArgs { pub doc_id: DocId, pub at: TextPos, pub text: String }
pub struct HitArgs { pub doc_id: DocId, pub page: u32, pub x: f32, pub y: f32 }
pub struct PosArgs { pub doc_id: DocId, pub pos: TextPos }
pub struct SelectArgs { pub doc_id: DocId, pub anchor: TextPos, pub focus: TextPos }
pub struct MoveArgs { pub doc_id: DocId, pub pos: TextPos, pub motion: Motion, pub preferred_x: Option<f32> }
pub struct RangeArgs { pub doc_id: DocId, pub from: TextPos, pub to: TextPos }
pub struct DevCopyArgs { pub src: String, pub dst: String }
pub struct DevPathArgs { pub path: String }
pub struct DevAlterArgs { pub path: String, pub op: AlterOp } // AlterOp { MakeReadOnly, AppendByte, Remove } camelCase
pub struct DevSaveAsArgs { pub doc_id: DocId, pub path: String }
```

`SaveState` 뜻: `Saved` 저장됨(고친 것 없음 포함), `Pending` 고치는 중(저장 대기), `Saving` 저장 중, `NeedsLocation` 저장할 곳 필요, `Problem` 문제. `original_kept`는 이 문서의 받은 원본이 보관함에 있으면 true.

### 새 오류 코드 (`ErrorCode`에 더하고 `ALL`·순서 검사도 고친다)

| code | message |
|---|---|
| `NOT_EDITABLE` | 이 문서는 아직 고칠 수 없습니다. |
| `BAD_POSITION` | 커서 위치가 맞지 않습니다. 문서를 다시 눌러 주세요. |
| `EDIT_FAILED` | 이 고침을 적용하지 못했습니다. 문서는 고치기 전 그대로입니다. |
| `NO_ORIGINAL` | 받은 원본을 보관함에서 찾을 수 없습니다. |
| `WRITE_FAILED` | 파일을 쓰지 못했습니다. 디스크 공간과 권한을 확인해 주세요. |

### 이유 문구 (`protocol::not_editable_message(r)`, `protocol::save_reason_message(r)`. 화면부는 같은 표를 `protocol.ts`에 둔다)

| 이유 | 문구 |
|---|---|
| `DISTRIBUTION` | 배포용 문서라 고칠 수 없습니다. |
| `OLD_FORMAT` | 이 형식(hwp 3.0·hml)은 아직 고칠 수 없습니다. 보기만 됩니다. |
| `HWPX_NOT_READY` | hwpx 문서 고치기는 다음 판에 들어갑니다. 지금은 보기만 됩니다. |
| `READ_ONLY` | 읽기 전용이라 그 자리에 저장할 수 없습니다. 다른 곳에 저장해 주세요. |
| `CHANGED_ON_DISK` | 다른 프로그램이 이 파일을 바꿨습니다. 덮어쓰지 않았습니다. 다른 곳에 저장해 주세요. |
| `TEMP_FOLDER` | 메일 첨부 같은 임시 폴더의 파일입니다. 남겨 둘 곳에 저장해 주세요. |
| `MISSING` | 파일이 옮겨졌거나 지워졌습니다. 다른 곳에 저장해 주세요. |
| `NO_LOCATION` | 저장할 곳이 정해지지 않은 문서입니다. 다른 곳에 저장해 주세요. |
| `VERIFY_FAILED` | 저장본을 확인하다 차이를 찾아 저장하지 않았습니다. 받은 파일은 그대로입니다. |
| `MERGE_FAILED` | 원본을 보존하며 저장할 수 없는 변경입니다. 받은 파일은 그대로입니다. |
| `WRITE_FAILED` | 파일을 쓰지 못했습니다. 받은 파일은 그대로입니다. |
| `ARCHIVE_FAILED` | 받은 원본을 보관하지 못해 저장하지 않았습니다. |

알약 상태 글: `Saved` "저장됨", `Pending` "고치는 중", `Saving` "저장 중", `NeedsLocation` "저장할 곳 필요", `Problem` "문제".

### TypeScript 타입 (`ui/src/lib/protocol.ts`, Rust와 한 글자도 다르지 않게)

```ts
export interface CellStep { control: number; cell: number; para: number }
export interface TextPos { section: number; para: number; offset: number; cell: CellStep[] }
export type EditCmd =
  | { kind: 'InsertText'; at: TextPos; text: string }
  | { kind: 'DeleteRange'; from: TextPos; to: TextPos }
  | { kind: 'SplitParagraph'; at: TextPos }
  | { kind: 'JoinWithPrevious'; at: TextPos };
export interface CaretRect { page: number; x: number; y: number; height: number }
export interface Caret { pos: TextPos; rect: CaretRect | null }
export interface EditResult { docId: DocId; revision: number; caret: Caret; pageCount: number }
export interface SelRect { page: number; x: number; y: number; width: number; height: number }
export interface Selection { anchor: TextPos; focus: TextPos; rects: SelRect[] }
export type Motion = 'left' | 'right' | 'up' | 'down' | 'lineStart' | 'lineEnd' | 'docStart' | 'docEnd';
export interface Moved { pos: TextPos; rect: CaretRect | null; preferredX: number | null }
export type NotEditableReason = 'DISTRIBUTION' | 'OLD_FORMAT' | 'HWPX_NOT_READY';
export interface Editability { editable: boolean; reason: NotEditableReason | null }
export type SaveReason = 'READ_ONLY' | 'CHANGED_ON_DISK' | 'TEMP_FOLDER' | 'MISSING' | 'NO_LOCATION'
  | 'VERIFY_FAILED' | 'MERGE_FAILED' | 'WRITE_FAILED' | 'ARCHIVE_FAILED';
export type SaveState =
  | { state: 'saved' } | { state: 'pending' } | { state: 'saving' }
  | { state: 'needsLocation'; reason: SaveReason } | { state: 'problem'; reason: SaveReason };
// DocStatus의 ready를 넓힌다
  | { state: 'ready'; pageCount: number; revision: number; editable: Editability; save: SaveState; originalKept: boolean }
export interface FileReport { size: number; sha256: string; pageCount: number; paragraphs: string[] }
export type AlterOp = 'makeReadOnly' | 'appendByte' | 'remove';

export interface Backend { /* M1 것 + */
  docEdit(docId: DocId, cmds: EditCmd[]): Promise<EditResult>;
  docUndo(docId: DocId): Promise<EditResult | null>;
  docRedo(docId: DocId): Promise<EditResult | null>;
  docCompose(docId: DocId, at: TextPos, text: string): Promise<EditResult>;
  docHit(docId: DocId, page: number, x: number, y: number): Promise<Caret | null>;
  docCaret(docId: DocId, pos: TextPos): Promise<CaretRect | null>;
  docSelect(docId: DocId, anchor: TextPos, focus: TextPos): Promise<Selection>;
  docMove(docId: DocId, pos: TextPos, motion: Motion, preferredX: number | null): Promise<Moved>;
  docText(docId: DocId, from: TextPos, to: TextPos): Promise<string>;
  docRevertOriginal(docId: DocId): Promise<DocSummary>;
  saveAsDialog(docId: DocId): Promise<DocSummary | null>;   // 브라우저에서는 null
  devCopyFixture(src: string, dst: string): Promise<void>;   // Tauri에서는 FORBIDDEN
  devInspectFile(path: string): Promise<FileReport>;
  devAlterFile(path: string, op: AlterOp): Promise<void>;
  devSaveAs(docId: DocId, path: string): Promise<DocSummary>;
}
```

이름 대응은 M1처럼 camelCase ↔ snake_case(`docEdit`↔`doc_edit`, `saveAsDialog`↔Tauri `save_as_dialog`). 규약 시험: `tests/contract.rs`가 대표 값을 `tests/contract/*.json`과 비교하고, `protocol.test.ts`가 같은 파일을 타입 가드로 통과시킨다.

## 파일 구조 (새 파일과 크게 바뀌는 파일)

```
crates/bitgeul-core/
  Cargo.toml                 + cfb, flate2, zip, sha2, unicode-segmentation, [[test]] 새 항목 (T1)
  src/config.rs              CoreConfig, SaveTiming, default_temp_roots 사용 (T1 만듦, T9 연결)
  src/clock.rs               Clock, SystemClock, ManualClock (T1)
  src/protocol.rs            위 타입 (T1)
  src/engine/mod.rs          DocEngine에 편집 상태·API (T2)
  src/engine/edit.rs         apply, 위치 검사, 본문 명령 실행·역연산 캡처 (T2)
  src/engine/journal.rs      EditJournal (T2)
  src/engine/base.rs         capture_r0 (T2)
  src/engine/cell.rs         칸 명령 실행 (T2 자리만, T3 채움)
  src/engine/caret.rs        hit, caret_rect, select, move_caret, text (T2 자리만, T4 채움)
  src/engine/history.rs      UndoStack (T2 자리만, T5 채움)
  src/engine/compose.rs      조합 칸 (T2 자리만, T6 채움)
  src/engine/save.rs         export_for_save, SaveSnapshot (T2 자리만, T7 채움)
  src/preserve/{mod.rs, records.rs, hwp.rs, verify.rs}   보존 병합·검증 (T7)
  src/preserve/hwpx.rs       (T10)
  src/fsio.rs                원자적 쓰기, DiskStamp, 임시 폴더·읽기 전용 판정 (T8)
  src/archive.rs             보관함·색인 (T8)
  src/session/{mod.rs, worker.rs}   편집 Job (T2), 저장 Job·닫기 (T9)
  src/session/save.rs        SaveScheduler, 저장 스레드 (T9)
  src/commands.rs            편집·질의 명령 (T2), 저장·dev 명령·Core::with_config (T9)
  src/testkit.rs             edit_fixture (T1)
  tests/edit_body.rs tests/edit_cell.rs tests/caret.rs tests/history.rs tests/compose.rs
  tests/preserve.rs tests/fsio_write.rs tests/save_session.rs tests/hwpx_save.rs
  tests/corpus_save.rs       #[ignore], BITGEUL_CORPUS_DIR (T7, hwpx는 T10이 더함)
  examples/m2_hancom.rs      한컴 확인 꾸러미 A~F (T7)   examples/edit_perf.rs (T18)
crates/bitgeul-devserver/src/main.rs    CoreConfig, BITGEUL_DATA_DIR, 저장 시간 시험 값 (T9)
src-tauri/src/lib.rs         데이터 폴더·종료 흐름 (T9), 미리보기 켜기 한 줄 (T11)
src-tauri/src/ime.rs         enable_preedit (T11)        src-tauri/src/open.rs  save_as_dialog (T9)
ui/src/lib/protocol.ts backend.ts backend.fake.ts        (T1, 가짜 편집 모형은 T12)
ui/src/lib/edit/imeMachine.ts(+test)                     (T13)
ui/src/lib/edit/geometry.ts(+test) pointer.ts(+test) Overlay.svelte   (T14)
ui/src/lib/edit/intentQueue.ts(+test) textCmds.ts(+test) editor.svelte.ts(+test)   (T15)
ui/src/lib/view/renderQueue.ts DocView.svelte            (T15 수정)
ui/src/lib/edit/editKeys.ts(+test) clipboard.ts(+test) EditSurface.svelte   (T16)
ui/src/lib/chrome/SaveCard.svelte DocPills.svelte, docs/docs.svelte.ts, App.svelte   (T17)
ui/e2e/edit.spec.ts ime.spec.ts save.spec.ts             (T18)
scripts/check-ime.sh (T11)   scripts/measure-edit.mjs (T18)
docs/dev/M2-측정.md (T18)
```

## 작업 묶음과 순서

핵심부 작업은 모두 한 크레이트(`bitgeul-core`)라서, 한 작업이 고치는 중에 컴파일이 깨지면 다른 작업의 시험도 멈춘다. 그래서 **주 작업 폴더에서 Rust를 고치는 작업은 한 번에 하나만** 돌린다. 화면부 작업은 Rust를 컴파일하지 않으므로 핵심부 줄기와 동시에 돈다.

| 줄기 | 순서 (권장 모델) | 조건 |
|---|---|---|
| 처음 | T1 규약·뼈대 (opus) | 혼자 돈다(핵심부와 화면부 규약을 함께 고친다) |
| 핵심부 (주 작업 폴더, 한 번에 하나) | T2 편집 골격 (opus) → T3 표 칸 (sonnet) → T4 커서·이동 (opus) → T5 되돌리기 (opus) → T6 조합 칸 (sonnet) → T7 HWP 보존 병합·관문 (opus) → T9 자동 저장 (opus) → T10 HWPX (opus) | T9는 T8·T11이 주 폴더에 들어온 뒤. `engine/mod.rs`·`edit.rs`는 T2 뒤 아무도 안 고친다(T10의 상수 한 줄 예외) |
| 따로 만든 작업 폴더(worktree) | T8 쓰기·보관함 (sonnet), T11 우분투 미리보기 (sonnet) | T1 뒤 아무 때나. 끝나면 조율자가 그 작업의 Files만 주 폴더로 옮긴다. T8은 `fsio.rs`·`archive.rs`·`tests/fsio_write.rs`만, T11은 `src-tauri/`·`scripts/check-ime.sh`·`examples/doc_text.rs`와 `Cargo.lock`만 |
| 화면부 (주 작업 폴더, 핵심부 줄기와 동시에) | T12 가짜 편집 모형 (sonnet) → T13 입력 상태 기계 (sonnet) ‖ T14 덧그림·좌표 (sonnet) → T15 편집 세션 (opus) → T16 글쇠·복사·입력칸 (sonnet). T17 저장 상태 표시 (sonnet)는 T12 뒤 아무 때나 | T15·T16은 `view/`와 `edit/`, T17은 `chrome/`·`docs/`·`App.svelte`라 겹치지 않는다 |
| 마지막 | T18 e2e·측정·문서 맞추기 (opus) | 전부 끝난 뒤 |

화면부 작업(T12~T17)은 `FakeBackend`로 시험하고, 핵심부 작업과 같은 파일을 건드리지 않는다.

---

### Task 1: 규약 타입, 오류 코드, 뼈대, 시험 문서

**Files:**
- Modify: `crates/bitgeul-core/Cargo.toml` (Global Constraints의 핵심부 의존 전부(유닉스 전용 `libc` 포함), `[dev-dependencies] tempfile = "3"`, `[[test]] required-features = ["testkit"]` 항목: `edit_body`, `edit_cell`, `caret`, `history`, `compose`, `preserve`, `fsio_write`, `save_session`, `hwpx_save`, `corpus_save`; `[[example]] name = "m2_hancom"`, `name = "edit_perf"` required-features testkit)
- Create: 위 시험 파일 10개와 예제 2개를 `//! T<n>이 채운다.` 한 줄짜리로(예제는 `fn main() {}`), `src/config.rs`, `src/clock.rs`, `src/archive.rs`·`src/preserve/mod.rs`(설명 주석 한 줄)
- Modify: `src/lib.rs` (`pub mod config; pub mod clock; pub mod archive; pub mod preserve;`), `src/protocol.rs`, `src/session/mod.rs`(Ready 만드는 한 곳만: `revision: 0, editable: Editability { editable: false, reason: None }, save: SaveState::Saved, original_kept: false`), `src/testkit.rs`, `tests/contract.rs`, `tests/contract/doc_summary_ready.json`, `tests/contract/error_codes.json`
- Create: `tests/contract/{edit_cmds,edit_result,selection,moved,save_states,file_report,text_pos_cell}.json`
- Modify: `ui/src/lib/protocol.ts`, `ui/src/lib/protocol.test.ts`, `ui/src/lib/backend.ts`, `ui/src/lib/backend.fake.ts`(새 메서드는 `BackendError('NOT_EDITABLE')`로 거절, `saveAsDialog`는 null, 준비된 문서 상태에 새 필드: `editable {false, null}`, `save {state:'saved'}`, `revision 0`, `originalKept false`)

**Interfaces:**
- Produces: "명령 규약"의 Rust·TS 타입 전부, `CmdError::new`의 새 문구, `protocol::not_editable_message(NotEditableReason) -> &'static str`, `protocol::save_reason_message(SaveReason) -> &'static str`, TS `NOT_EDITABLE_TEXT: Record<NotEditableReason,string>`, `SAVE_REASON_TEXT: Record<SaveReason,string>`, `SAVE_STATE_LABEL: Record<SaveState['state'],string>`, 가드 `isEditResult`, `isCaret`, `isSelection`, `isMoved`, `isSaveState`, `isFileReport`.
```rust
// clock.rs
pub trait Clock: Send + Sync { fn now_ms(&self) -> u64; }
pub struct SystemClock;                           // UNIX 기준 ms
pub struct ManualClock(std::sync::atomic::AtomicU64);
impl ManualClock { pub fn new(start: u64) -> Self; pub fn advance(&self, ms: u64); pub fn set(&self, ms: u64); }
// config.rs
pub struct SaveTiming { pub quiet_ms: u64, pub max_interval_ms: u64 } // Default 1500, 30000
pub struct CoreConfig { pub data_dir: PathBuf, pub fixture_root: Option<PathBuf>, pub temp_roots: Vec<PathBuf>, pub clock: Arc<dyn Clock>, pub save: SaveTiming }
impl CoreConfig { pub fn new(data_dir: PathBuf) -> Self /* temp_roots = fsio::default_temp_roots()는 T8 뒤 T9가 채움, 지금은 빈 Vec */; }
// testkit.rs
pub enum EditFixture { Plain { pages: u32 }, LongParagraph, Table, Footnote, HeaderFooter, TwoSections /* 만들 수 있을 때만 */ }
pub fn edit_fixture(kind: EditFixture) -> Vec<u8>;       // hwp
pub fn edit_fixture_hwpx(kind: EditFixture) -> Vec<u8>;  // hwpx
```
  `edit_fixture` 내용(시험이 이 글을 믿는다): `LongParagraph` 문단0 = "가나다라마바사아자차"×30(300자, 여러 줄), 문단1 "둘째 문단". `Table` 문단0 "표 앞 문단", 문단1에 2×2 표(칸 글 "칸1"~"칸4", 칸0 안에 1×1 표 "안칸"), 그 다음 문단 "표 뒤 문단". `Footnote` 문단0 "각주 앞", 문단1 "각주가 있는 문단"(3번 자리에 각주, 각주 글 "각주 글"), 문단2 "각주 뒤". `HeaderFooter` 머리말 "머리말 글", 본문 "본문 첫 문단". 실제 문단·칸 번호는 만든 뒤 시험으로 확인해 각 변형의 문서 주석에 적는다. `write_fixture_dir`가 `edit-long.hwp`, `edit-table.hwp`, `edit-table.hwpx`, `edit-footnote.hwp`, `edit-header.hwp`를 더 쓴다.

- [ ] **Step 1: 시험 먼저**
  - `tests/contract.rs`: `edit_cmds_roundtrip`(네 변형 하나씩 + 칸 위치 하나를 JSON 파일과 비교하고 다시 읽어 같음), `ready_summary_has_edit_fields`, `save_states_match_json`(다섯 상태와 이유 하나씩), `error_codes_json_lists_all`(새 코드 5개 포함, 순서 = `ALL`).
  - `protocol.test.ts`: 새 JSON마다 가드 통과, `isDocStatus`가 옛 ready(`{state,pageCount}`)를 **거절**, `SAVE_REASON_TEXT` 키 = `SaveReason` 9개, `NOT_EDITABLE_TEXT` 키 3개.
  - `tests/engine_open.rs`에 `edit_fixtures_open`: 다섯 변형 hwp·hwpx가 열리고 `Table` 문서에서 `get_cell_paragraph_count_native`로 칸이 4개 이상, `LongParagraph` 0번 문단 길이 300.
  - `clock` 단위 시험 `manual_clock_advances`.
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test contract --test engine_open`, `pnpm -C ui test protocol` → 실패 확인.
- [ ] **Step 3: 구현.** `ErrorCode::ALL` 배열과 순서 검사에 새 코드를 끝에 더한다(옛 코드 순서 유지). `DocStatus::Ready`를 넓히고 `session/mod.rs`에서 위 값으로 채운다. 화면부 `docs.svelte.ts`는 `pageCount`만 읽으므로 고치지 않는다.
- [ ] **Step 4:** `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features --all-targets -- -D warnings`, `pnpm -C ui check && pnpm -C ui test` 통과.
- [ ] **Step 5: 커밋** `git commit -m "규약: M2 편집·저장 타입과 오류 코드, 시험 문서"`

---

### Task 2: 편집 골격 — 본문 명령, 수정 번호, 편집 지도, 명령 연결

**Files:**
- Modify: `src/engine/mod.rs`, `src/session/mod.rs`, `src/session/worker.rs`, `src/commands.rs`
- Create: `src/engine/{edit.rs, journal.rs, base.rs}`, 자리만: `src/engine/{cell.rs, caret.rs, history.rs, compose.rs, save.rs}`
- Test: `tests/edit_body.rs`, `tests/commands.rs`(편집 명령 연결 몇 개)

**Interfaces:**
- Consumes: rhwp `insert_text_native`, `delete_range_native`, `split_paragraph_native`, `merge_paragraph_native`, `get_text_range_native`, `get_paragraph_count_native`, `get_paragraph_length_native`, `get_char_shape_runs_native`, `begin_batch_native`, `end_batch_native`, `capture_delete_range_native`, `Paragraph::capture_meta`, `export_hwp_native`, `export_hwpx_native`.
- Produces:
```rust
// engine/mod.rs (DocEngine에 더함)
pub fn open_owned(bytes: Arc<[u8]>) -> Result<DocEngine, EngineError>; // 원본 바이트를 들고 있음. open(&[u8])은 이것을 부름
pub fn original(&self) -> &Arc<[u8]>;
pub fn editability(&self) -> Editability;
pub fn revision(&self) -> u64;
pub fn apply(&mut self, cmds: &[EditCmd], now_ms: u64) -> Result<EditResult, EngineError>;
pub fn undo(&mut self, now_ms: u64) -> Result<Option<EditResult>, EngineError>;   // history.rs로 넘김
pub fn redo(&mut self, now_ms: u64) -> Result<Option<EditResult>, EngineError>;
pub fn compose(&mut self, at: &TextPos, text: &str) -> Result<EditResult, EngineError>; // compose.rs
pub fn clear_composition(&mut self) -> Result<bool, EngineError>;                   // 비웠으면 true
pub fn is_composing(&self) -> bool;
pub fn hit(&mut self, page: u32, x: f32, y: f32) -> Result<Option<Caret>, EngineError>;      // caret.rs
pub fn caret_rect(&mut self, pos: &TextPos) -> Result<Option<CaretRect>, EngineError>;
pub fn select(&mut self, anchor: &TextPos, focus: &TextPos) -> Result<Selection, EngineError>;
pub fn move_caret(&mut self, pos: &TextPos, motion: Motion, preferred_x: Option<f32>) -> Result<Moved, EngineError>;
pub fn text(&mut self, from: &TextPos, to: &TextPos) -> Result<String, EngineError>;
pub fn export_for_save(&mut self) -> Result<SaveSnapshot, EngineError>;            // save.rs
pub(crate) fn after_change(&mut self);   // revision += 1, SVG 캐시·rhwp 캐시 비우기(trim_caches), 쪽 정보 다시 모으기
pub const HWPX_EDITABLE: bool = false;   // T10이 관문을 통과하면 true
// engine/edit.rs
pub(crate) enum Undo {
    Delete { from: TextPos, to: TextPos },
    Reinsert { at: TextPos, pieces: Vec<Piece> },      // 컨트롤 없는 범위
    Join { at: TextPos },
    Split { at: TextPos, meta: rhwp::model::paragraph::ParaMeta },
    Fragment { section: u32, frag: u32 },
}
pub(crate) struct Piece { pub text: String, pub runs: String /* get_char_shape_runs JSON */, pub next_meta: Option<ParaMeta> }
pub(crate) struct Applied { pub forward: EditCmd /* 정규화된 것 */, pub undo: Undo, pub caret: TextPos }
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError>;   // BAD_POSITION
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError>;
pub(crate) fn exec_undo(core: &mut DocumentCore, journal: &mut EditJournal, u: &Undo) -> Result<TextPos, EngineError>;
pub(crate) fn container_len(core: &DocumentCore, pos: &TextPos) -> Result<(u32 /*문단 수*/, u32 /*그 문단 길이*/), EngineError>;
// engine/journal.rs
#[derive(Clone, Debug, PartialEq)]
pub struct EditJournal { /* 구역마다 Option<Vec<Option<u32>>> */ }
impl EditJournal {
    pub fn new(section_count: usize) -> Self;
    pub fn touch(&mut self, section: u32, para_count: u32);   // 처음이면 항등 지도
    pub fn split(&mut self, section: u32, para: u32);         // para+1에 None
    pub fn join(&mut self, section: u32, para: u32);          // para 지움
    pub fn remove(&mut self, section: u32, from_para: u32, to_para: u32); // from+1..=to 지움
    pub fn section(&self, s: u32) -> Option<&[Option<u32>]>;
    pub fn snapshot(&self, sections: &[u32]) -> JournalSnapshot; pub fn restore(&mut self, s: &JournalSnapshot);
}
// engine/base.rs
pub(crate) fn capture_r0(core: &mut DocumentCore, format: DocFormat) -> Result<Vec<u8>, EngineError>;
// 자리만 만드는 파일의 함수는 위 시그니처 그대로 두고 몸통은 Err(EngineError::unsupported()) 또는 Ok(None)
// session/mod.rs (DocManager에 더함, 모두 Result<_, ErrorCode>)
pub fn edit(&self, id: &str, cmds: Vec<EditCmd>) -> Result<EditResult, ErrorCode>;
pub fn undo(&self, id: &str) / redo(&self, id: &str) -> Result<Option<EditResult>, ErrorCode>;
pub fn compose(&self, id: &str, at: TextPos, text: String) -> Result<EditResult, ErrorCode>;
pub fn hit(&self, id: &str, page: u32, x: f32, y: f32) -> Result<Option<Caret>, ErrorCode>;
pub fn caret(&self, id, pos) -> Result<Option<CaretRect>, ErrorCode>;  pub fn select(&self, id, anchor, focus) -> Result<Selection, ErrorCode>;
pub fn move_caret(&self, id, pos, motion, preferred_x) -> Result<Moved, ErrorCode>;  pub fn text(&self, id, from, to) -> Result<String, ErrorCode>;
```
  `EngineError`에 `EngineError::bad_position()`, `EngineError::edit_failed(detail)`, `EngineError::not_editable()`, `EngineError::unsupported()`(= `BAD_POSITION`)를 더한다. `DocSummary` Ready의 `revision`·`editable`은 엔진 값으로 채운다(`save`는 T9 전까지 `Saved`).

- [ ] **Step 1: 시험 먼저** — `tests/edit_body.rs` (모두 `edit_fixture(Plain{pages:2})`, 문단 글은 `get_text_range_native`로 확인)
  - `insert_moves_caret_and_bumps_revision`: 문단1 offset 2에 "가😀\t" → 글이 그대로 들어가고 `caret.pos.offset == 5`, `revision == 1`, `page_count == 2`.
  - `batch_of_commands_is_one_layout`: `[Insert, Split, Insert]` 한 요청 → revision 1 증가, 문단 수 +1, 두 번째 Insert는 나뉜 새 문단 처음에 들어감.
  - `delete_range_across_paragraphs`: 문단1 offset 3 ~ 문단3 offset 2 → 문단 수 −2, 합쳐진 글 = 앞부분 + 뒷부분.
  - `delete_of_paragraph_boundary_becomes_join`: (1, 끝)~(2, 0) → `Applied.forward`가 `JoinWithPrevious{(2,0)}`.
  - `join_at_container_start_is_noop`: (0,0) 합치기 → 같은 revision, 글 그대로.
  - `bad_positions_rejected_without_change`: 없는 문단, 길이 초과 offset, from > to, 다른 컨테이너 사이 지우기, `InsertText`에 `\n` → 모두 `ErrorCode::BadPosition`, revision과 `export_hwp_native` 바이트 그대로.
  - `failure_midway_rolls_back`: 두 번째 명령이 rhwp 오류가 나도록(검사는 통과하지만 실패하는 경우를 시험 훅 `fail_after_for_test(n)`로 흉내) → `EditFailed`, 첫 명령이 되돌려져 글 그대로.
  - `journal_tracks_split_join_delete`: 나누기 → `[Some(0),Some(1),None,Some(2),…]`, 합치기 → 다시 항등, 여러 문단 지우기 → 지운 번호가 빠짐.
  - `undo_records_capture_text_and_runs`: 한 문단 안 지우기의 `Undo::Reinsert` pieces 글 = 지운 글, runs JSON이 비지 않음. 컨트롤이 있는 문단(문단0, 구역 정의)을 지우면 `Undo::Fragment`.
  - `r0_captured_once_before_first_change`: 첫 apply 뒤 R0' 바이트가 있고, 그 바이트를 다시 열어 문단 글이 **편집 전** 글과 같다.
  - `hwpx_and_old_formats_not_editable`: hwpx → `editable == false, reason == HwpxNotReady`, `apply`는 `NotEditable`.
  - `tests/commands.rs` `doc_edit_roundtrip`: `dispatch("doc_edit", …)` → EditResult JSON에 `docId`, `revision 1`; `doc_status` ready에 `revision 1`, `editable.editable == true`.
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test edit_body` → 실패 확인.
- [ ] **Step 3: 구현.** 핵심 결정:
  - 위치 검사: 구역·문단 범위, offset ≤ 문단 길이(본문 `get_paragraph_length_native`, 칸 `get_cell_paragraph_length_native` 또는 `cell.rs`), `DeleteRange`는 같은 컨테이너·문서 순서. 칸 위치(`cell` 비지 않음)는 `cell::exec`로 넘긴다(T3 전까지 `BAD_POSITION`).
  - `apply` 순서: `editable` 확인 → `clear_composition()` → 모두 검사 → R0' 없으면 `capture_r0` → `begin_batch_native` → `exec`들 → `end_batch_native` → `history.record(applied, journal 사본, now_ms)`(T5 전까지 버림) → `after_change()` → 커서 사각형(`caret_rect`, T4 전까지 None).
  - rhwp 결과 JSON은 읽지 않는다(성공·실패만). 결과 커서는 "편집 모형"의 규칙으로 계산한다.
  - 문서 작업 Job: `Job::Edit{cmds, reply}`, `Undo`, `Redo`, `Compose{at,text}`, `Hit{page,x,y}`, `Caret{pos}`, `Select{anchor,focus}`, `Move{pos,motion,preferred_x}`, `Text{from,to}`. now는 `SystemClock`(T9가 config의 시계로 바꾼다). 모두 `catch_unwind` 안.
  - `commands.rs`에 편집·질의 명령 9개를 연결한다(`EditArgs`, `ComposeArgs`, `HitArgs`, `PosArgs`, `SelectArgs`, `MoveArgs`, `RangeArgs`). `page_svg`의 `rev`는 그릴 때의 `revision`.
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features`, clippy 통과.
- [ ] **Step 5: 커밋** `git commit -m "핵심부: 본문 편집 명령, 수정 번호, 편집 지도"`

---

### Task 3: 표 칸 안 편집

**Files:**
- Modify: `src/engine/cell.rs`; Test: `tests/edit_cell.rs`

**Interfaces:**
- Consumes: `insert_text_in_cell_by_path`, `delete_range_in_cell_by_path`, `split_paragraph_in_cell_by_path`, `merge_paragraph_in_cell_by_path`, `get_text_in_cell_by_path`, `get_cell_paragraph_count_native`, `get_cell_paragraph_length_native`, `get_char_shape_runs_in_cell_by_path_native`, `capture_delete_range_native`(부모 문단 하나).
- Produces (T2의 자리 함수 그대로):
```rust
pub(crate) fn validate(core: &DocumentCore, cmd: &EditCmd) -> Result<(), EngineError>;
pub(crate) fn exec(core: &mut DocumentCore, journal: &mut EditJournal, cmd: &EditCmd) -> Result<Applied, EngineError>;
pub(crate) fn exec_undo(core: &mut DocumentCore, journal: &mut EditJournal, u: &Undo) -> Result<TextPos, EngineError>;
pub(crate) fn para_len(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError>;
pub(crate) fn para_count(core: &DocumentCore, pos: &TextPos) -> Result<u32, EngineError>; // 그 칸의 문단 수
```
  rhwp path는 `pos.cell.iter().map(|s| (s.control, s.cell, s.para))`. 편집 지도는 바꾸지 않고 `journal.touch(section, …)`만 한다(단위는 부모 최상위 문단). 칸 지우기 역연산: 칸 문단에 컨트롤이 없으면 `Reinsert`(runs는 `get_char_shape_runs_in_cell_by_path_native`), 있으면 부모 문단 `[para..=para]`의 `Fragment`.

- [ ] **Step 1: 시험 먼저** (`edit_fixture(Table)`)
  - `insert_in_cell`: 칸1 문단0 offset 1에 "가" → `get_text_in_cell_by_path`가 "칸가1"(실제 칸 글 기준), 본문 문단 수 그대로.
  - `split_and_join_in_cell`: 칸 안 나누기 → 칸 문단 수 +1, 커서 `cell.last().para == 1, offset 0`; 그 자리 합치기 → 원래 글.
  - `delete_range_in_cell`: 칸 안 두 문단에 걸친 지우기.
  - `nested_cell_insert`: 칸0 안 1×1 표("안칸")에 넣기 — `cell.len() == 2`.
  - `cross_cell_delete_rejected`: 서로 다른 칸 사이 `DeleteRange` → `BadPosition`.
  - `journal_untouched_by_cell_edit`: 칸 편집 뒤 그 구역 지도가 항등.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `cargo test -p bitgeul-core --all-features --test edit_cell` 통과.
- [ ] **Step 5: 커밋** `git commit -m "핵심부: 표 칸 안 글 편집"`

---

### Task 4: 커서·선택·이동·글 꺼내기

**Files:**
- Modify: `src/engine/caret.rs`
- Test: `tests/caret.rs`

**Interfaces:**
- Consumes: `native_hit_test`, `native_caret_rect`, `native_selection_rects`, `native_move_vertical`, `hit_test_native`, `get_cursor_rect_native`, `get_cursor_rect_in_cell_native`, `hit_test_header_footer_native`, `hit_test_footnote_native`, `get_page_info_native`(쪽 너비·높이는 `self.pages()`), `get_text_range_native`, `get_text_in_cell_by_path`, `unicode_segmentation::UnicodeSegmentation::grapheme_indices`.
- Produces: T2의 `hit`, `caret_rect`, `select`, `move_caret`, `text` 몸통과
```rust
pub(crate) fn same_container(a: &TextPos, b: &TextPos) -> bool;
pub(crate) fn clamp_to_container(core: &DocumentCore, anchor: &TextPos, focus: &TextPos) -> Result<TextPos, EngineError>;
pub(crate) fn cmp_pos(a: &TextPos, b: &TextPos) -> std::cmp::Ordering;   // 같은 컨테이너 안 문서 순서
pub const SELECTION_FALLBACK_MAX: u32 = 4096; // 물러선 선택 사각형 계산이 보는 최대 글자 수
```
  규칙:
  - **hit**: 먼저 `hit_test_header_footer_native`·`hit_test_footnote_native`가 `"hit":true`면 `None`. 다음 `native_hit_test`, `Unsupported`면 `hit_test_native` JSON(`isTextBox == true` 또는 `innerControlIdx`가 있으면 `None`). `cellPath`가 있으면 `cell`로, 없고 `parentParaIndex`가 있으면 칸 한 단계로 옮긴다.
  - **caret_rect**: `native_caret_rect`, `Unsupported`면 본문 `get_cursor_rect_native`, 칸 한 단계 `get_cursor_rect_in_cell_native`, 두 단계 이상은 `None`.
  - **select**: focus를 `clamp_to_container`로 자른 뒤 `native_selection_rects`. `Unsupported`면 from~to를 글자마다(최대 4,096자) `caret_rect`로 재어 같은 `(page, y)`끼리 한 줄로 묶어 `x`의 최소~최대 + 줄 높이 사각형을 만든다(문단 끝 줄은 끝 글자 x까지).
  - **move**: Left/Right는 그 문단 글의 글자 묶음 경계로 한 칸(문단 처음에서 Left는 앞 문단 끝. 칸의 처음·끝이면 제자리, 본문 구역의 처음·끝이면 앞 구역 마지막 문단 끝 / 다음 구역 첫 문단 처음, 문서의 처음·끝이면 제자리). Up/Down은 `native_move_vertical`(preferred_x 이어감), `Unsupported`면 `hit`를 `(preferredX ?? rect.x, rect.y + rect.height + 2)`(Down) / `(…, rect.y − 2)`(Up)으로 부르고, 쪽 밖이면 다음 쪽 y=1 / 앞 쪽 y=높이−1로 한 번 더. 시작이 칸 안인데 결과가 다른 컨테이너면 제자리, 시작이 본문이면 결과가 본문(어느 구역이든)일 때만 받아들이고 칸·머리말이면 제자리. LineStart/LineEnd는 같은 줄 y(rect.y + height/2)에서 칸이면 `cell_bounds` 왼쪽+1/오른쪽−1, 본문이면 x=0/쪽 너비로 `hit`하고 결과가 같은 문단이 아니면 문단 처음/끝. DocStart/DocEnd는 구역 0 본문 처음 / 마지막 구역 본문 끝.
  - **text**: 같은 컨테이너만(focus는 잘라서), 문단 사이 `\n`.

- [ ] **Step 1: 시험 먼저**
  - `hit_then_caret_roundtrip`(`Plain`): 0쪽 문단2의 caret 사각형 가운데를 hit → 같은 위치.
  - `hit_in_cell_returns_cell_path`(`Table`), `hit_in_nested_cell`(`cell.len()==2`).
  - `hit_in_header_or_footnote_is_none`(`HeaderFooter`의 머리말 사각형 안, `Footnote`의 각주 영역).
  - `footnote_paragraph_falls_back`(`Footnote` 문단1): `native_caret_rect`가 `Unsupported`인 것을 먼저 확인하고, 우리 `caret_rect`는 `Some`; `select`(문단1 0~5)는 사각형 1개 이상; `move_caret(Down)`은 문단2로 간다.
  - `left_right_by_grapheme`: "가😀e\u{301}" 문단에서 Right 세 번 → offset 1, 2, 4.
  - `arrows_stay_in_container`: 칸 처음에서 Left·Up, 칸 끝에서 Right·Down → 제자리. 본문 마지막 문단 끝에서 Right → 제자리.
  - `arrows_cross_sections`: 구역이 둘인 문서(`EditFixture::TwoSections` — T1이 rhwp 공개 함수로 구역을 나눌 수 있으면 만든다. 만들 길이 없으면 T1 보고에 적고 이 시험은 `#[ignore]`로 둔 채 구현만 한다)에서 구역 0 끝의 Right → (구역 1, 문단 0, 0), 거기서 Left → 구역 0 끝; `select`(anchor 구역 0, focus 구역 1) → focus가 구역 0 끝으로 잘림.
  - `up_down_keep_preferred_x`(`LongParagraph`): Down 두 번 뒤 Up 두 번 → 처음 offset.
  - `line_start_end`(`LongParagraph`): 둘째 줄 가운데에서 LineStart → 그 줄 첫 글자(0보다 크고 offset보다 작음), LineEnd → 그 줄 끝.
  - `selection_clamped_to_container`: anchor 본문, focus 칸 → focus가 본문 끝 쪽으로 잘림(focus가 뒤면 컨테이너 끝).
  - `text_joins_paragraphs_with_newline`: 문단1 offset 3 ~ 문단2 offset 2 → `"…\n…"`.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `--test caret` 통과.
- [ ] **Step 5: 커밋** `git commit -m "핵심부: 커서·선택·이동과 지원 안 될 때 물러서기"`

---

### Task 5: 되돌리기·다시 하기

**Files:**
- Modify: `src/engine/history.rs`
- Test: `tests/history.rs`

**Interfaces:**
- Consumes: T2 `Applied`, `Undo`, `edit::exec`, `edit::exec_undo`, `cell::exec_undo`, `EditJournal::{snapshot, restore}`, `restore_delete_fragment_native`, `discard_delete_fragment_native`.
- Produces:
```rust
pub const UNDO_MAX_GROUPS: usize = 200;
pub const UNDO_MAX_FRAGMENTS: usize = 32;
pub const COALESCE_MS: u64 = 1000;
pub(crate) struct UndoStack { /* undo: Vec<Group>, redo: Vec<Group> */ }
pub(crate) struct Group { pub items: Vec<Applied>, pub before: JournalSnapshot, pub after: JournalSnapshot, pub caret_before: TextPos, pub last_ms: u64 }
impl UndoStack {
    pub fn record(&mut self, core: &mut DocumentCore, items: Vec<Applied>, before: JournalSnapshot, after: JournalSnapshot, caret_before: TextPos, now_ms: u64);
    pub fn undo(&mut self, core: &mut DocumentCore, journal: &mut EditJournal) -> Result<Option<TextPos>, EngineError>; // 묶음의 items를 거꾸로 exec_undo, 커서 = caret_before
    pub fn redo(&mut self, core: &mut DocumentCore, journal: &mut EditJournal) -> Result<Option<TextPos>, EngineError>; // forward를 다시 exec(조각은 새로 잡힘)
    pub fn len(&self) -> (usize, usize); pub fn fragments(&self) -> usize;
}
```
  묶기: 새 묶음의 명령이 모두 `InsertText`이고, 앞 묶음도 모두 `InsertText`이며, 새 첫 명령의 `at`이 앞 묶음 마지막 결과 커서와 같고, `now_ms − last_ms ≤ 1000`이면 앞 묶음에 붙인다(`after` 갱신). 새 기록은 redo를 비운다(redo 안의 조각은 버림). undo·redo는 `begin_batch`/`end_batch` 한 번 안에서 하고 `after_change()`를 부른다(revision +1). redo 도중 실패하면 그 묶음을 버리고 `EDIT_FAILED`.

- [ ] **Step 1: 시험 먼저** (모두 `Plain{pages:3}`, 바이트 비교는 `export_hwp_native`)
  - `undo_insert_restores_content`: 넣기 → undo → 모든 문단의 글·글자 모양 구간(`get_char_shape_runs_native`)·문단 수가 편집 전과 같음. (바이트 복원은 T7 `undo_to_clean_saves_original_bytes`가 본다.)
  - `typing_coalesces_within_one_second`: now 0, 300, 900에 한 글자씩 → undo 한 번에 셋 다 사라짐; 1,901ms 뒤 넣기는 따로.
  - `split_then_undo_is_join`, `join_then_undo_restores_paragraph_meta`(합친 뒤 되돌리면 두 문단의 글과 `capture_meta()`가 같음).
  - `delete_multi_paragraph_undo`: 세 문단 걸친 지우기 → undo → 세 문단 글과 글자 모양 구간 같음.
  - `fragment_undo_for_control_paragraph`: 문단0(구역 정의 있음) 지우기 → undo → 문단0 글 같음, `fragments()` 0으로 돌아감.
  - `redo_after_undo`, `new_edit_clears_redo`.
  - `limits_drop_oldest`: 201묶음 → `len().0 == 200`; 조각 33개 → `fragments() == 32`.
  - `journal_restored_on_undo`: 나누기 → undo → 지도 항등.
  - `undo_split_join_bytes`(조사 미확인 항목): 나누기 → undo 뒤 `export_hwp_native`의 `/BodyText/Section0`이 편집 직전 R0'(`capture_r0` 결과)의 것과 같은지 **기록만 하고**(달라도 실패시키지 않음, `eprintln!`) 문단 글·`capture_meta()`는 반드시 같음. 결과를 T18 보고에 옮긴다. 비교 기준이 O가 아니라 R0'인 이유: 손댄 구역은 rhwp가 통째 재직렬화한다(조사 2.1).
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현(T2의 `apply`가 이미 `history.record`를 부른다). **Step 4:** `--test history` 통과.
- [ ] **Step 5: 커밋** `git commit -m "핵심부: 명령 기록으로 되돌리기"`

---

### Task 6: 조합 칸(문서 안 임시 글)

**Files:**
- Modify: `src/engine/compose.rs`; Test: `tests/compose.rs`

**Interfaces:**
- Consumes: T2 `edit::validate`, rhwp 넣기·지우기(본문·칸), `begin_batch_native`/`end_batch_native`.
- Produces: T2의 `compose`, `clear_composition`, `is_composing` 몸통과 `pub(crate) struct Composition { pub at: TextPos, pub len: u32 }`.
  - `compose(at, text)`: 편집 가능 확인 → R0' 없으면 잡음 → 배치 하나에서 (칸이 있으면) 옛 임시 글 `[at, at+len)` 지우기 → text가 비지 않았으면 `at`에 넣기 → 칸 = `(at, 글자 수)` 또는 비움 → `after_change()`. 결과 커서 = at + 글자 수. 되돌리기 기록·편집 지도는 건드리지 않는다(`journal.touch`도 안 함).
  - `clear_composition()`: 칸이 있으면 배치 하나로 지우고 `after_change()`, true.
  - `export_for_save`(T7)는 조합 중이면 부르지 않는다(T9가 막음). T7의 `export_for_save`는 `is_composing()`이면 `EngineError::edit_failed("composing")`.

- [ ] **Step 1: 시험 먼저** (`Plain{pages:1}`, 문단1 offset 2)
  - `compose_updates_replace_previous`: "ㅎ"→"하"→"한" 세 번 → 문단 글에 "한"만, revision +3.
  - `empty_compose_cancels`: "하" 뒤 "" → 글 원래대로, `is_composing() == false`.
  - `commit_clears_slot_and_is_one_undo_step`: "한" 조합 중 `apply([InsertText{at, "한"}])` → 글에 "한"이 한 번만, undo 한 번 → 원래 글, undo 스택 1묶음.
  - `other_command_clears_slot_first`: 조합 중 `SplitParagraph`(조합 기준 위치) → 임시 글 없이 나뉨.
  - `composition_is_not_in_export`: 조합 중 `clear_composition()` 뒤 `export_hwp_native` = 조합 전 export.
  - `compose_in_cell`(`Table`).
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `--test compose` 통과.
- [ ] **Step 5: 커밋** `git commit -m "핵심부: 한글 조합 임시 글 칸"`

---

### Task 7: HWP 보존 병합, 검증, 표본 관문, 한컴 확인 꾸러미

**Files:**
- Create: `src/preserve/{records.rs, hwp.rs, verify.rs}`, Modify: `src/preserve/mod.rs`, `src/engine/save.rs`
- Modify: `tests/preserve.rs`, `tests/corpus_save.rs`, `examples/m2_hancom.rs`
- 출처: `spikes/m2-preserve/src/preserve.rs`(옮겨 오고 정리), `spikes/m2-preserve/src/bin/{m2a,m2e}.rs`(시나리오·A~F)

**Interfaces:**
- Consumes: `cfb::CompoundFile`, `flate2`(raw deflate), `sha2::Sha256`, T2 `EditJournal`, `capture_r0` 결과, `DocEngine::original()`.
- Produces:
```rust
// preserve/mod.rs
pub enum BaseFormat { Hwp, Hwpx }
pub struct UnitHash { pub full: [u8; 32], pub masked: [u8; 32] }   // masked: 줄 배치(PARA_LINE_SEG, PARA_HEADER 16..18 / <hp:linesegarray>)를 뺀 해시
pub struct PreserveBase { pub format: BaseFormat, pub orig: Arc<[u8]>, pub orig_sha256: [u8; 32], pub sections: Vec<Vec<UnitHash>>, pub docinfo_r0: Vec<u8> }
impl PreserveBase { pub fn capture(format: BaseFormat, orig: Arc<[u8]>, r0: &[u8]) -> Result<PreserveBase, PreserveError>; }
pub enum LayoutPolicy { Graft, KeepOriginal }            // 기본 Graft
pub enum EditedLineSeg { Keep, Strip, ClearBit31 }       // 기본 Keep. Strip·ClearBit31은 한컴 꾸러미 C·D 전용
pub struct PreserveOptions { pub layout: LayoutPolicy, pub edited_lineseg: EditedLineSeg } // Default = Graft, Keep
pub struct MergeReport { pub kept: u32, pub grafted: u32, pub rewritten: u32, pub docinfo_original: bool, pub dropped_streams: Vec<String> }
pub enum PreserveError { Parse(String), NewSection, UnitCount { section: u32 }, HeaderChanged, Unsupported }
pub fn merge(base: &PreserveBase, r1: &[u8], journal: &EditJournal, opt: &PreserveOptions) -> Result<(Vec<u8>, MergeReport), PreserveError>;
// preserve/verify.rs
pub fn text_walk(core: &rhwp::document_core::DocumentCore) -> Vec<String>; // 최상위 문단 글, 그 문단의 표 칸 글(재귀)을 문서 순서로
pub struct VerifyReport { pub page_count: u32, pub r1_page_count: u32, pub ms: u32 }
pub enum VerifyFailure { DoesNotOpen, PageCount { preserved: u32, r1: u32 }, Text { index: usize } }
pub fn verify(preserved: &[u8], r1: &[u8], expected: &[String]) -> Result<VerifyReport, VerifyFailure>; // VERIFY_SLOT 잡고 하나씩 열고 닫음
pub static VERIFY_SLOT: std::sync::Mutex<()>;
// engine/save.rs
pub struct SaveSnapshot { pub revision: u64, pub base: Arc<PreserveBase>, pub r1: Vec<u8>, pub journal: EditJournal, pub text: Vec<String>, pub format: DocFormat }
impl DocEngine { pub fn export_for_save(&mut self) -> Result<SaveSnapshot, EngineError>; } // 처음이면 R0' 바이트로 PreserveBase를 만들고 바이트를 버림
```
  `merge`(hwp)는 "저장 설계 3"을 그대로 한다. 거부: 새 구역 스트림(`NewSection`), journal 길이 ≠ R1 단위 수(`UnitCount`), 레코드 파싱 실패(`Parse`). `verify`의 R1 쪽 수는 R1 바이트를 다시 열어 잰다.

- [ ] **Step 1: 시험 먼저** — `tests/preserve.rs` (testkit 문서, `DocEngine`으로 고친 뒤 `export_for_save` → `merge`)
  - `untouched_units_are_byte_identical`: `Plain{pages:3}` 문단5에 넣기 → 출력의 문단5 말고 모든 단위가 O 단위와 바이트까지 같음(줄 배치만 다른 것은 `grafted`로 셈, 그 단위도 줄 배치 레코드 밖은 같음).
  - `docinfo_tag16_always_original`: 출력 DocInfo = O DocInfo.
  - `rhwp_linesegtags_dropped`, `non_record_streams_identical`(O 스트림 이름 집합 = 출력 이름 집합, 레코드 스트림이 아닌 것은 바이트 같음).
  - `multi_command_then_save`: 넣기·나누기·여러 문단 지우기·합치기를 섞은 10요청 뒤 → `verify` 통과, 고치지 않은 단위 보존.
  - `undo_to_clean_saves_original_bytes`: 넣기 → undo → 저장 → 출력 파일 바이트 = O 바이트(전체).
  - `cell_edit_saves`: `Table` 칸 넣기 → 표 문단 단위만 R1, 나머지 O, `verify` 통과.
  - `merge_refuses_new_section_stream`: R1에 `/BodyText/Section1`을 더한 가짜 입력 → `Err(NewSection)`.
  - `verify_detects_text_mismatch`: expected 한 줄을 바꿔 → `Err(Text{index})`; 잘린 바이트 → `Err(DoesNotOpen)`.
  - `export_refused_while_composing`.
  - `tests/corpus_save.rs` `corpus_save_scenarios`(`#[ignore]`, `BITGEUL_CORPUS_DIR`, 없으면 바로 통과): hwp마다 새로 열어 시나리오 7개 — 넣기, 범위 지우기, 나누기, 합치기, 칸 넣기(표가 있을 때), 명령 10개 뒤 저장, 넣기 3번 뒤 undo 1번 저장. 통과 기준: (1*) 고치지 않은 단위 보존(줄 배치만 다른 것 허용), DocInfo = O(서식 없음), 새 스트림 없음, 레코드 아닌 스트림 같음, `verify` 통과. 단 **R1 자신을 다시 연 쪽 수가 메모리 쪽 수와 다르면 그 문서는 "rhwp 왕복 차이"로 따로 세고 실패로 치지 않는다.** 배포용·HWP 3.0·열기 실패는 건너뜀으로 센다. 문서 이름은 출력하지 않고 순번과 쪽 수만 찍는다. `hwp5proc`(pyhwp)가 `PATH`에 있으면 출력 파일을 `hwp5proc xml`로 열어 종료 코드 0인지 더 본다(없으면 건너뛰었다고 찍음. 느리므로 문서마다 "명령 10개 뒤 저장" 결과 하나에만, 60초 넘으면 그 문서는 시간 초과로 따로 센다).
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test preserve` → 실패 확인.
- [ ] **Step 3: 구현.** 스파이크 `preserve.rs`의 `parse_recs`, `units`, `inflate`, `deflate`, `cfb_streams`, `layout_only_diff`, `graft_layout`, `merge_docinfo`, `preserve_save`를 옮기되 `Strategy`는 없애고 journal 하나로만 정렬한다. `Result<_, String>`은 `PreserveError`로. 압축 여부는 FileHeader 속성 비트(스파이크 `compressed`)를 따른다.
  - `examples/m2_hancom.rs <in.hwp> <out_dir>`: 제품 코드(`DocEngine` + `merge`)로 A(R1 그대로) B(기본) C(`Strip`) D(`ClearBit31`) E(나누기, `KeepOriginal`) F(나누기, `Graft`) 여섯 파일과 `읽어 보기.txt`(한글에서 볼 것 4가지, 조사 2.4)를 쓴다. 고칠 문단은 스파이크 m2e와 같은 규칙(가운데쯤 6자 이상 문단, 첫 문단 제외)으로 고른다.
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features --test preserve` 통과. 표본이 있으면 `BITGEUL_CORPUS_DIR=… cargo test --release -p bitgeul-core --all-features --test corpus_save -- --ignored --nocapture`를 돌려 통과·건너뜀·rhwp 왕복 차이 수를 작업 보고에 적는다.
- [ ] **Step 5: 커밋** `git commit -m "저장: HWP 원본 보존 병합·검증과 표본 관문"`

---

### Task 8: 원자적 쓰기, 디스크 확인, 보관함

**Files:**
- Modify: `src/fsio.rs`, `src/archive.rs`
- Test: `tests/fsio_write.rs`

**Interfaces:**
- Consumes: `sha2`, `libc`(맥 `F_FULLFSYNC`).
- Produces:
```rust
// fsio.rs
pub struct DiskStamp { pub size: u64, pub mtime_ns: i128, pub sha256: [u8; 32] }
pub fn stamp(path: &Path) -> Result<DiskStamp, ErrorCode>;           // 읽어서 해시
pub fn stamp_bytes(path: &Path, bytes: &[u8]) -> Result<DiskStamp, ErrorCode>; // 방금 쓴 파일: 메타데이터 + 주어진 바이트 해시
pub enum WritePlace { Ok, ReadOnly, TempFolder, Missing }
pub fn check_place(path: &Path, temp_roots: &[PathBuf]) -> WritePlace;  // 파일 없음→Missing, 임시 폴더→TempFolder, 권한에 쓰기 비트 없음(`permissions().readonly()`) 또는 `access(W_OK)` 실패 또는 폴더 `access(W_OK)` 실패→ReadOnly
pub fn default_temp_roots() -> Vec<PathBuf>;
pub struct Staged { /* 임시 파일 경로, 대상 경로 */ }
pub fn stage(target: &Path, bytes: &[u8]) -> Result<Staged, StageError>; // 같은 폴더 임시 파일, 대상과 같은 권한, 쓰기 + fsync
pub enum StageError { ReadOnly, Write(ErrorCode) }
impl Staged {
    pub fn read_back(&self) -> Result<Vec<u8>, ErrorCode>;
    pub fn commit(self, expect: Option<&DiskStamp>) -> Result<DiskStamp, CommitError>; // 대상 stamp가 expect와 다르면 ChangedOnDisk(임시 파일 지움). rename + (리눅스) 폴더 fsync
}
impl Drop for Staged { /* commit 안 했으면 임시 파일 지움 */ }
pub enum CommitError { ChangedOnDisk, Missing, Io(ErrorCode) }
pub fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), ErrorCode>; // 보관함·색인용 (stage + commit(None))
// archive.rs
pub type ArchiveId = String; // 32자 16진
pub fn archive_id(orig_sha256: &[u8; 32]) -> ArchiveId;
pub struct Archive { /* data_dir */ }
impl Archive {
    pub fn new(data_dir: PathBuf) -> Archive;
    pub fn lookup(&self, file_sha256: &[u8; 32]) -> Option<ArchiveId>;           // original 또는 latest가 같은 번호
    pub fn has_original(&self, id: &ArchiveId) -> bool;
    pub fn keep_original(&self, id: &ArchiveId, orig: &[u8]) -> Result<(), ErrorCode>; // 없을 때만 쓰기, 폴더 0700
    pub fn note_saved(&self, id: &ArchiveId, orig_sha: &[u8; 32], latest_sha: &[u8; 32], now_ms: u64) -> Result<(), ErrorCode>;
    pub fn read_original(&self, id: &ArchiveId) -> Result<Vec<u8>, ErrorCode>;
    pub fn keep_before_revert(&self, id: &ArchiveId, current: &[u8], now_ms: u64) -> Result<(), ErrorCode>;
}
```
  fsync: 리눅스 `File::sync_all`. 맥은 `libc::fcntl(fd, libc::F_FULLFSYNC)`, 실패하면 `sync_all`. 임시 파일 이름 `.{대상 이름}.bitgeul-{pid}-{순번}.tmp`. 대상 권한은 `fs::metadata(target).permissions()`를 임시 파일에 그대로. 색인 JSON이 깨져 있으면 `index.json.broken-<ms>`로 옮기고 빈 색인으로 시작.

- [ ] **Step 1: 시험 먼저** (`tempfile::tempdir`)
  - `stage_commit_replaces_and_keeps_mode`: 0640 파일을 바꿔 넣음 → 새 내용, 모드 0640, 폴더에 `.tmp` 없음.
  - `swap_refuses_when_disk_changed`: stamp 뒤 바깥에서 한 바이트 덧붙임 → `commit`이 `ChangedOnDisk`, 대상은 바깥이 쓴 내용 그대로, 임시 파일 없음.
  - `drop_without_commit_cleans_temp`.
  - `read_only_file_detected_even_as_root`(유닉스): 파일 0444 → `check_place == ReadOnly`(권한 비트로 보므로 root여도 같다).
  - `read_only_folder_detected`(유닉스, root가 아닐 때만 — root면 건너뜀을 찍음): 폴더 0555 → `check_place == ReadOnly`, `stage`가 `StageError::ReadOnly`.
  - `temp_roots_detected`: temp_roots에 든 폴더 안 파일 → `TempFolder`; 없는 파일 → `Missing`.
  - `archive_keeps_first_original_only`: `keep_original` 두 번째는 내용을 바꾸지 않음; 폴더 모드 0700.
  - `archive_lookup_by_latest`: `note_saved(id, o, l)` 뒤 새 `Archive`로 `lookup(l) == Some(id)`, `lookup(o) == Some(id)`.
  - `broken_index_is_set_aside`.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `--test fsio_write` 통과, 기존 `fsio` 단위 시험도 통과.
- [ ] **Step 5: 커밋** `git commit -m "저장: 원자적 쓰기·디스크 확인·원본 보관함"`

---

### Task 9: 자동 저장, 저장 상태, 닫기·종료, 원본 되돌리기, 다른 곳에 저장

**Files:**
- Create: `src/session/save.rs`
- Modify: `src/session/mod.rs`, `src/session/worker.rs`, `src/commands.rs`, `src/config.rs`, `crates/bitgeul-devserver/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/open.rs`, `scripts/check-deb.sh`(배포 실행 파일에 `dev_alter_file` 문자열이 없는지 한 줄)
- Test: `tests/save_session.rs`, `tests/commands.rs`(dev 명령)

**Interfaces:**
- Consumes: T2 DocManager 편집 길, T6 `is_composing`·`clear_composition`, T7 `export_for_save`·`merge`·`verify`, T8 `fsio`·`Archive`, `CoreConfig`, `Clock`.
- Produces:
```rust
// commands.rs
impl Core { pub fn with_config(cfg: CoreConfig) -> Core; } // new()는 임시 데이터 폴더(<temp>/bitgeul-core-<pid>)로
// session/mod.rs
impl DocManager {
    pub fn with_config(cfg: Arc<CoreConfig>) -> Self;
    pub fn save_now(&self, id: &str) -> Result<SaveState, ErrorCode>;      // 시험·닫기용: 대기분을 바로 저장하고 끝날 때까지 기다림
    pub fn wait_saved(&self, id: &str, timeout: Duration) -> Result<SaveState, ErrorCode>; // 시험용: Pending·Saving이 아닌 상태가 될 때까지
    pub fn save_as(&self, id: &str, path: &Path) -> Result<DocSummary, ErrorCode>;
    pub fn revert_original(&self, id: &str) -> Result<DocSummary, ErrorCode>;
    pub fn flush_all(&self, timeout: Duration) -> bool;                    // 종료용: 모든 대기·진행 중 저장이 끝나면 true
}
// session/save.rs
pub(crate) struct SaveScheduler { /* 스레드 하나: 고친 문서가 있는 동안만 100ms마다 문서별 (dirty_since, last_edit)을 보고 Job::ExportForSave를 보냄. 없으면 조건 변수로 잠듦 */ }
pub(crate) struct SaveWorker { /* 스레드 하나: 받은 SaveSnapshot을 차례로 merge → stage → read_back → verify → stamp 확인 → 보관 → commit */ }
pub(crate) enum SaveOutcome { Saved { stamp: DiskStamp, revision: u64 }, NeedsLocation(SaveReason), Problem(SaveReason) }
```
  상태 바뀜: 편집(`apply`/`undo`/`redo`)이 끝나면 `Pending`. 스케줄러가 때가 되면(`now − last_edit ≥ quiet_ms` 또는 `now − dirty_since ≥ max_interval_ms`, 그리고 조합 중 아님) 작업 스레드에 `Job::ExportForSave` → `Saving` → 저장 스레드 → 결과. `Saved`가 되었는데 그 사이 revision이 더 올랐으면 `Pending`으로. 저장 자리 판정(`check_place`)은 내보내기 전에 해서 `NeedsLocation`이면 내보내지 않는다. `NeedsLocation`·`Problem`인 문서는 다음 편집 뒤에 다시 시도한다(같은 이유면 같은 상태로 돌아온다).
  처음 저장: `Archive::lookup(원본 해시)` 또는 새 번호 → `keep_original`(실패면 `Problem(ARCHIVE_FAILED)`, 파일 안 씀) → commit → `note_saved`. 문서 열 때 원본 해시를 재고 `lookup`해서 `original_kept`를 채운다.
  닫기: `doc_close`는 바로 탭을 지우고(M1 그대로) 문서를 "닫는 중"으로 둔 뒤, 조합 칸을 비우고 대기분을 저장한 다음 작업 스레드를 끝낸다. 앱 종료: `RunEvent::ExitRequested`에서 처음 한 번 `api.prevent_exit()` → 스레드에서 `flush_all(60초)` → `app.exit(0)`(두 번째 요청은 막지 않음).
  다른 곳에 저장: 대상 경로로 같은 저장 길(대상이 없으면 stamp 확인 없음, 있으면 대화 상자가 덮어쓰기를 물었으므로 지금 stamp를 기대값으로). 성공하면 문서의 경로·식별자·이름을 바꾼다. 형식은 그대로(확장자 `.hwp`/`.hwpx`를 붙임).
  원본 되돌리기: `save_now` → `original_kept`가 아니면 `NO_ORIGINAL` → 지금 파일을 `keep_before_revert` → 원본을 `stage`/`commit` → 같은 docId로 다시 열기(Opening).
  Tauri: `.manage(Arc<Core>)`를 `setup` 안으로 옮겨 `CoreConfig::new(app.path().app_data_dir()?)`로 만든다(`temp_roots = fsio::default_temp_roots()`). `save_as_dialog { docId }`는 `blocking_save_file`, 필터 "한글 문서", 파일 이름은 지금 이름. 개발 서버: `BITGEUL_DATA_DIR`(없으면 임시 폴더), 디버그 빌드에서 `BITGEUL_SAVE_QUIET_MS`(e2e는 200), 픽스처 폴더가 있으면 temp_roots = `[<픽스처>/mail-tmp]`, `dev_*` 명령 넷(경로는 `resolve_fixture_path`와 같은 검사, `dst`·`path`는 `work/`·`mail-tmp/` 아래만).

- [ ] **Step 1: 시험 먼저** — `tests/save_session.rs` (`ManualClock`, `quiet_ms 50`, 임시 폴더에 `four-pages.hwp` 복사, temp_roots 빈 목록)
  - `autosave_after_quiet`: 편집 → 상태 `Pending` → 시계 +60ms, `wait_saved(1초)` → `Saved`, 파일 다시 열어 고친 글이 있고 고치지 않은 단위 보존.
  - `max_interval_saves_while_typing`: 20ms마다 편집하며 시계를 돌려 `max_interval_ms 200`을 넘기면 계속 치는 중에도 저장이 한 번 일어남.
  - `save_is_deferred_while_composing`: `compose` 중에는 시간이 지나도 `Pending`, 커밋 뒤 저장되고 파일에 조합 임시 글이 따로 남지 않음.
  - `verify_failure_leaves_original_untouched`: 시험 훅 `force_verify_failure_for_test(id)` → `Problem(VERIFY_FAILED)`, 파일 바이트·mtime 그대로, 폴더에 `.tmp` 없음.
  - `changed_on_disk_needs_location`: 편집 뒤 저장 전에 바깥에서 파일에 한 바이트 덧붙임 → `NeedsLocation(CHANGED_ON_DISK)`, 파일은 바깥 내용 그대로.
  - `read_only_and_temp_folder_need_location`: 0444 파일(root면 건너뜀) → `READ_ONLY`; temp_roots에 그 폴더를 넣은 Core → `TEMP_FOLDER`; 바이트로 연 문서 → `NO_LOCATION`.
  - `save_as_moves_location`: `NeedsLocation` 문서를 `save_as(새 경로)` → `Saved`, 새 파일이 생기고 옛 파일은 그대로, 다음 편집은 새 경로에 저장.
  - `first_save_archives_original`: 저장 뒤 `history/<id>/original` = 받은 바이트, `original_kept == true`; Core를 새로 만들어 저장된 파일을 열어도 `original_kept == true`.
  - `revert_original_restores_bytes`: 두 번 저장 뒤 `revert_original` → 파일 바이트 = 받은 원본, `before-revert-*`가 마지막 저장본과 같음, 같은 docId가 다시 Ready.
  - `close_flushes_pending_save`: 편집 직후(조용 시간 전) `close` → `join_closed_for_test` 뒤 파일에 고친 글.
  - `close_while_composing_discards_temp_text`: 조합 중 닫기 → 파일에 임시 글 없음, 조합 전 편집은 저장됨.
  - `flush_all_waits`: 문서 둘 편집 → `flush_all(5초) == true`, 둘 다 저장됨.
  - `reopen_during_close_waits_for_flush`: 편집 직후 `close`하고 곧바로 같은 경로를 다시 열기 → 새 문서의 첫 문단 글이 고친 글이고, 거기서 한 번 더 고쳐 저장해도 `Saved`(`CHANGED_ON_DISK`가 아님).
  - `save_through_symlink_keeps_symlink`(유닉스): 심볼릭 링크 경로로 열어 고치고 저장 → 링크는 여전히 링크이고 가리키는 파일의 내용이 바뀜. 그 뒤 실제 경로로 다시 열면 같은 탭(같은 docId).
  - `scheduler_sleeps_when_clean`: 고친 문서가 없을 때 `ManualClock`을 10초 돌려도 작업 스레드에 `ExportForSave`가 한 번도 가지 않음(시험용 계수기).
  - `tests/commands.rs`: `dev_commands_forbidden_without_fixture_root`, `dev_copy_and_inspect`(복사 → `dev_inspect_file`의 `pageCount 4`, `paragraphs[0]`이 시험 글).
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. 저장 스레드는 문서 작업 스레드를 기다리지 않는다(내보내기만 작업 스레드에서). 검증 다시 열기는 `VERIFY_SLOT`으로 한 번에 하나.
- [ ] **Step 4:** `cargo test --workspace --all-features`, clippy, `cargo build -p bitgeul`(Tauri) 통과. 우분투에서 `pnpm tauri dev`로 문서를 열어 한 글자 고친 뒤(화면 입력은 T16 전이면 개발 서버 `doc_edit`로) 앱을 닫고 파일이 저장됐는지 손으로 한 번 본다.
- [ ] **Step 5: 커밋** `git commit -m "저장: 자동 저장·저장 상태·원본 되돌리기·다른 곳에 저장"`

---

### Task 10: HWPX 보존 저장과 관문

**Files:**
- Create: `src/preserve/hwpx.rs`, Modify: `src/preserve/mod.rs`(형식 분기), `src/engine/mod.rs`(`HWPX_EDITABLE` 한 줄만)
- Modify: `tests/hwpx_save.rs`, `tests/corpus_save.rs`(hwpx 시나리오 함수 `corpus_hwpx_gate` 더함)
- 출처: `spikes/m2-preserve/src/bin/m2d.rs`

**Interfaces:**
- Consumes: `zip::ZipArchive`, `zip::ZipWriter::raw_copy_file`, T7 `PreserveBase`(hwpx: 단위 = section XML의 최상위 `<hp:p>`, `docinfo_r0` = R0의 `Contents/header.xml`), `EditJournal`.
- Produces: `preserve::merge`가 `BaseFormat::Hwpx`도 처리. 규칙: O의 zip 항목을 원래 순서·압축으로 `raw_copy_file`, 고친 section XML만 다시 압축. section XML은 O 원문에서 첫 `<hp:p>` 앞·끝 `<hp:p>` 뒤를 그대로 두고, 단위마다 HWP와 같은 규칙(masked = `<hp:linesegarray>…</hp:linesegarray>`를 뺀 해시. 이식은 O 단위의 linesegarray를 R1 것으로 바꿈). R1의 `header.xml`이 R0의 것과 다르면 `Err(HeaderChanged)`. R1에만 있는 항목은 버린다.

- [ ] **Step 1: 시험 먼저** — `tests/hwpx_save.rs`
  - `hwpx_insert_preserves_other_entries`: `hwpx_fixture(4)` 넣기 → 출력 zip 항목 이름·순서·압축 방식 = O, section 말고 모든 항목 바이트 같음, rhwp가 열어 글 확인.
  - `hwpx_split_and_undo`: 나누기 뒤 저장 → `verify` 통과; undo 뒤 저장 → 출력 = O 바이트.
  - `hwpx_cell_edit`(`edit_fixture_hwpx(Table)`).
  - `hwpx_header_change_refused`: R1 header를 바꾼 가짜 입력 → `HeaderChanged`.
  - `corpus_hwpx_gate`(`#[ignore]`): 표본 hwpx마다 넣기·나누기·칸 넣기 → "다시 열림 + 쪽 수 = R1 다시 연 쪽 수 + 고치지 않은 항목 바이트 같음"을 모두 만족해야 통과.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현.
- [ ] **Step 4: 관문 판정.** `cargo test --all-features --test hwpx_save` 통과, 그리고 testkit hwpx 전부와 `BITGEUL_CORPUS_DIR`의 hwpx 전부가 `corpus_hwpx_gate`를 통과하면 `HWPX_EDITABLE = true`로 바꾸고 `hwpx_and_old_formats_not_editable` 시험을 hwpx는 편집 가능으로 고친다(T2 시험 파일 수정 허용). **하나라도 실패하면** `HWPX_EDITABLE = false`로 두고, 실패 유형(순번·쪽 수만)을 작업 보고에 적고, hwpx 편집은 M3로 넘긴다(이 경우 `hwpx_save.rs` 시험은 남겨 둔다). 표본이 이 기계에 없으면 false로 두고 보고한다.
- [ ] **Step 5: 커밋** `git commit -m "저장: HWPX 원본 보존 저장(관문 결과: …)"`

---

### Task 11: 우분투 조합 미리보기 켜기와 실제 입력기 점검 스크립트

**Files:**
- Create: `src-tauri/src/ime.rs`, `scripts/check-ime.sh`, `crates/bitgeul-core/examples/doc_text.rs`(testkit 불필요, 새 파일만이라 T2와 안 겹침)
- Modify: `src-tauri/Cargo.toml`(리눅스 전용 `webkit2gtk = { version = "=3.1.0", features = ["v2_38"] }`), `src-tauri/src/lib.rs`(`mod ime;`과 `setup` 안 한 줄 `ime::enable_preedit(app.handle());`)
- 출처: `spikes/m2-ime/` (`run_all.sh`, `bench/im_up.sh`, `bench/im_down.sh`, `bench/drive.sh`, `wryhost/src/main.rs`)

**Interfaces:**
- Produces:
```rust
// ime.rs
/// 리눅스: wry 0.58.2가 끈 WebKitGTK 조합 미리보기를 main 창에서 다시 켠다(docs/dev/M2-조사.md 7.1).
/// 다른 운영체제: 아무것도 안 함.
pub fn enable_preedit(app: &tauri::AppHandle);
```
  구현은 `get_webview_window("main")` → `with_webview(|pv| pv.inner().input_method_context().map(|c| c.set_enable_preedit(true)))`. 실패는 로그 한 줄만. 함수 주석에 "의존성(wry·tauri)을 올릴 때 `wry/src/webkitgtk/mod.rs`에서 `set_enable_preedit`을 grep해 다시 끄는 시점이 바뀌지 않았는지 볼 것"을 적는다.
- `scripts/check-ime.sh ibus|fcitx5`(CI 아님, 수동): Xvfb + dbus + 입력기를 띄우고(`spikes/m2-ime/bench/im_up.sh` 방식), 개발 서버 없이 **디버그 앱**을 `target/check-ime/ime.hwp`(testkit 문서를 `cargo run -p bitgeul-core --features testkit --example`로 만들어 둔 사본. `/tmp` 아래에 두면 임시 폴더 규칙에 걸려 저장되지 않는다)를 실행 인자로 주어 띄우고, 앱 데이터가 섞이지 않게 `XDG_DATA_HOME=target/check-ime/data`로 돌린다. 이어서 종이를 누른 뒤 xdotool로 S1(`gksrmf`+Space), S3(`gk`+Enter), S5(`gk` 뒤 바깥 클릭·다시 클릭 후 `rk`), S8(`dkssudgktpdy` 15ms 간격)을 넣고, 앱을 닫아(자동 저장) `cargo run -p bitgeul-core --example doc_text -- <파일>`로 문단 글을 찍어 기대 글과 비교한다. `examples/doc_text.rs`는 이 작업이 만든다(`text_walk`가 T7 전이면 `get_text_range_native`로 최상위 문단만).

- [ ] **Step 1:** `cargo build -p bitgeul`이 리눅스·맥에서 통과하도록(맥은 `#[cfg(target_os = "linux")]` 밖에서 빈 함수) 먼저 컴파일 실패 상태를 본다.
- [ ] **Step 2:** 구현. `cargo clippy -p bitgeul --all-targets -- -D warnings`.
- [ ] **Step 3:** xvfb에서 디버그 앱을 띄워 창이 뜨고 표준 오류에 `enable_preedit` 실패 줄이 없는지 본다. `scripts/check-ime.sh`는 이 작업에서 쓰기만 하고(문법 검사 `bash -n`), 실제로 돌리는 것은 글쇠 입력과 자동 저장이 붙은 뒤인 T18이다(`with_webview`가 첫 글쇠 전에 끝나는지도 거기서 드러난다).
- [ ] **Step 4: 커밋** `git commit -m "앱: 우분투 한글 조합 미리보기 켜기, 입력기 수동 점검"`

---

### Task 12: 가짜 백엔드의 편집 모형

**Files:**
- Modify: `ui/src/lib/backend.fake.ts`
- Test: `ui/src/lib/backend.fake.test.ts`

**Interfaces:**
- Produces: `FakeBackend`가 새 메서드를 모두 구현한다. 모형: 문서마다 `paragraphs: string[]`(본문만, 칸 없음), 한 쪽에 20문단, 쪽 크기 794×1123, 글자 하나 = 가로 10px, 문단 하나 = 한 줄, 줄 높이 20px, 본문 왼쪽 위 (72, 72). `pageSvg`는 문단마다 `<text x y>`를 담고 `rev`에 지금 수정 번호. 시험용 손잡이:
```ts
addEditable(name: string, paragraphs: string[]): DocSummary;  // 편집 가능한 준비된 문서
textOf(docId: DocId): string[];
setLatency(ms: number): void;           // 모든 응답을 늦춤(의도 줄 시험용)
calls: { name: string; args: unknown }[];  // 부른 순서 기록
setSaveState(docId: DocId, s: SaveState): void; setOriginalKept(docId: DocId, v: boolean): void;
```
  `docMove`의 left/right는 JS 문자열의 코드 포인트 하나(가짜에서는 글자 묶음 대신), up/down은 같은 x의 앞뒤 문단, `docUndo`/`docRedo`는 문단 배열 통째 스냅샷. `docCompose`는 실제처럼 임시 글을 넣고 다음 `docEdit`가 먼저 비운다.
- [ ] **Step 1: 시험 먼저**: `insert and split change text`, `compose then edit commits once`, `undo restores snapshot`, `hit maps x,y to offset`(x 72+35 → offset 3), `pageSvg rev follows revision`, `latency delays responses`.
- [ ] **Step 2:** `pnpm -C ui test backend.fake` 실패 확인. **Step 3:** 구현. **Step 4:** 통과, `pnpm -C ui check`.
- [ ] **Step 5: 커밋** `git commit -m "화면: 가짜 백엔드 편집 모형"`

---

### Task 13: 입력 상태 기계

**Files:**
- Create: `ui/src/lib/edit/imeMachine.ts`, `ui/src/lib/edit/imeMachine.test.ts`

**Interfaces:**
- Produces (DOM과 무관한 순수 TS):
```ts
export type InputEv =
  | { t: 'compositionstart' } | { t: 'compositionupdate'; data: string } | { t: 'compositionend'; data: string }
  | { t: 'beforeinput'; inputType: string; data: string | null; isComposing: boolean }
  | { t: 'input'; inputType: string; isComposing: boolean }
  | { t: 'keydown'; key: string; keyCode: number; isComposing: boolean }
  | { t: 'paste'; text: string } | { t: 'blur' };
export type ImeOut =
  | { o: 'compose'; text: string }   // 미리보기 갱신("" = 취소)
  | { o: 'commit'; text: string }    // 확정 글자
  | { o: 'type'; text: string }      // 입력기를 거치지 않은 글자
  | { o: 'paste'; text: string }
  | { o: 'key'; e: { key: string; keyCode: number } } // editKeys로 넘길 글쇠
  | { o: 'clear' };                  // textarea 비우기
export interface ImeState { composing: boolean; preview: string }
export function initialIme(): ImeState;
export function stepIme(s: ImeState, ev: InputEv): { s: ImeState; out: ImeOut[]; preventDefault: boolean };
```
  규칙은 조사 7.3 그대로: start → composing; update → `compose(data)`; end(data≠"") → `commit(data)` + `clear`(composing 여부와 무관), end("") → composing이었으면 `compose("")`; input의 `insertCompositionText`·`deleteCompositionText`·`insertFromComposition` 무시; beforeinput `insertText` && !isComposing → `type(data)` + preventDefault; `insertFromPaste` → preventDefault(붙여넣기는 paste가 함); paste → `paste(text)` + preventDefault; keydown `isComposing || keyCode === 229` → 아무것도 안 함, 아니면 `key`; blur → 아무것도 안 함(WebKitGTK가 확정 compositionend를 먼저 보낸다).
- [ ] **Step 1: 시험 먼저** (사건 열을 넣고 나온 열을 비교)
  - `fcitx5 order`: start, update ㅎ/하/한, end "한" → compose×3, commit "한", clear.
  - `ibus empty compositionend then commit`: start, update "한", end "", input insertFromComposition, end "한" → compose "한", compose "", commit "한" — **commit은 한 번**.
  - `backspace empties composition`: update "ㅎ", end "" → compose "".
  - `enter during composition`: end "한" 뒤 keydown Enter(isComposing false) → commit "한", key Enter 순서.
  - `keydown 229 ignored`, `latin beforeinput becomes type`, `insertFromComposition ignored`, `paste`.
  - `chromium commit order`: update "한", input insertCompositionText, end "한" → commit 한 번.
  - `rapid typing`(안녕하세요 음절마다 update·end 반복) → commit 5번, 글 "안녕하세요".
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `pnpm -C ui test imeMachine` 통과.
- [ ] **Step 5: 커밋** `git commit -m "화면: 한글 입력 상태 기계"`

---

### Task 14: 덧그림 층, 좌표, 누르기·끌기

**Files:**
- Create: `ui/src/lib/edit/geometry.ts`(+test), `ui/src/lib/edit/pointer.ts`(+test), `ui/src/lib/edit/Overlay.svelte`

**Interfaces:**
- Consumes: `ui/src/lib/view/layout.ts`의 쪽 배치 결과(쪽마다 화면 위치·확대).
- Produces:
```ts
// geometry.ts
export interface PagePlace { page: number; left: number; top: number; scale: number } // 스크롤 내용 좌표
export function toScreen(p: PagePlace, x: number, y: number): { x: number; y: number };
export function toPage(places: PagePlace[], sx: number, sy: number): { page: number; x: number; y: number } | null; // 쪽 사이 빈 곳은 가까운 쪽
export function caretBox(places: PagePlace[], r: CaretRect): { left: number; top: number; height: number } | null;
export function selBoxes(places: PagePlace[], rects: SelRect[]): { left: number; top: number; width: number; height: number }[];
export function scrollToReveal(viewTop: number, viewHeight: number, top: number, height: number, margin = 48): number | null; // 새 scrollTop 또는 그대로면 null
// pointer.ts
export type PointerIntent = { kind: 'place'; page: number; x: number; y: number; extend: boolean } | { kind: 'extendTo'; page: number; x: number; y: number };
export class PointerTracker {
  down(sx: number, sy: number, shift: boolean, places: PagePlace[]): PointerIntent | null;
  move(sx: number, sy: number, places: PagePlace[]): PointerIntent | null;   // 누른 뒤 4px 넘게 움직였을 때부터
  up(): void;
}
```
  `Overlay.svelte` props: `{ places: PagePlace[]; caret: CaretRect | null; selection: SelRect[]; preview: string; showCaret: boolean }`. 커서는 너비 2px, 색 `var(--caret, #1a5cff)`, CSS `animation: caret-blink 1.06s steps(1) infinite`(보임으로 시작). 선택은 반투명 `var(--selection, rgba(26,92,255,.22))`. 미리 보이는 글은 커서 왼쪽 위에서 시작하는 `<span>`: 글자 크기 = 커서 높이 × 0.75 × scale, 바탕 = `var(--paper, #fff)`, 글꼴 `'Noto Sans KR', sans-serif`, 커서는 그 글 끝으로 옮겨 그린다. `pointer-events: none`.
- [ ] **Step 1: 시험 먼저**: `toPage inverts toScreen`(확대 0.5·1·2), `gap between pages maps to nearest page`, `selBoxes scales`, `scrollToReveal below and above`, `pointer drag starts after 4px`, `shift click extends`.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `pnpm -C ui test geometry pointer`, `check` 통과.
- [ ] **Step 5: 커밋** `git commit -m "화면: 덧그림 층과 좌표 계산"`

---

### Task 15: 편집 세션, 의도 줄, 수정 번호에 맞춘 다시 그리기

**Files:**
- Create: `ui/src/lib/edit/intentQueue.ts`(+test), `ui/src/lib/edit/textCmds.ts`(+test), `ui/src/lib/edit/editor.svelte.ts`(+test)
- Modify: `ui/src/lib/view/renderQueue.ts`(+test), `ui/src/lib/view/DocView.svelte`, `ui/src/lib/view/PageSlot.svelte`

**Interfaces:**
- Consumes: T12 `FakeBackend`, T14 `Overlay`, `geometry`, `PointerTracker`.
- Produces:
```ts
// intentQueue.ts
export type Intent =
  | { kind: 'type'; text: string } | { kind: 'compose'; text: string }
  | { kind: 'enter' } | { kind: 'backspace' } | { kind: 'delete' }
  | { kind: 'paste'; text: string } | { kind: 'cut' } | { kind: 'eraseSelection' }
  | { kind: 'undo' } | { kind: 'redo' }
  | { kind: 'move'; motion: Motion; extend: boolean }
  | { kind: 'place'; page: number; x: number; y: number; extend: boolean }
  | { kind: 'extendTo'; page: number; x: number; y: number };
export class IntentQueue {
  push(i: Intent): void;
  take(): Intent | null;      // 날고 있는 것이 있으면 null. 꺼낼 때 앞쪽 연속 type을 하나로 합침
  done(): void;               // 날던 요청이 끝남
  get busy(): boolean;
  pendingText(): string;      // 줄과 날고 있는 type의 글(미리 보이기용)
  get size(): number;
}
// textCmds.ts
export function textToCmds(at: TextPos, text: string): EditCmd[];
// editor.svelte.ts
export const COMPOSE_LIVE_MAX_MS = 40;
export class EditorSession {
  constructor(backend: Backend, docId: DocId, onRevision: (rev: number, pageCount: number) => void, now: () => number = () => performance.now());
  caret: Caret | null; selection: Selection | null; revision: number; preferredX: number | null;
  composing: string; preview: string; selectionText: string | null; // $state
  dispatch(i: Intent): void;          // 줄에 넣고 돌림
  resolve(i: Intent): Promise<void>;  // 내부: 최신 커서·선택으로 명령을 만들어 보냄
  setPaperRevision(page: number, rev: number): void; // 쪽 그림이 그려지면 불림 → 미리 보이기 정리
}
// renderQueue.ts (더함)
invalidateAll(rev: number): void;        // 모든 쪽을 낡음 표시하되 그림은 둠, 보이는 쪽부터 다시 요청
accept(page: number, rev: number): boolean; // 이미 그린 rev보다 작으면 false(버림)
```
  의도 → 명령(`resolve`): 선택이 있으면 `type`·`enter`·`paste`·`backspace`·`delete`·`cut`은 먼저 `DeleteRange(선택)`을 같은 요청 앞에 둔다. `type` → `InsertText(커서)`. `enter` → `SplitParagraph`. `backspace` → offset 0이면 `JoinWithPrevious(커서)`, 아니면 `docMove(left)` 뒤 `DeleteRange(그곳, 커서)`. `delete` → `docMove(right)`가 제자리면 아무것도 안 함, 아니면 `DeleteRange(커서, 그곳)`. `paste` → `textToCmds(at, text)`(`textCmds.ts`: 줄바꿈 `\r\n|\r|\n`으로 나눠 Insert/Split 번갈아, 위치는 앞 명령 결과로 계산 — 칸이면 마지막 `CellStep.para`를 올림). `compose` → `docCompose(조합 기준점, text)`(기준점은 조합을 시작할 때의 커서, 선택이 있으면 `eraseSelection`을 먼저 넣는다). `move` → `docMove`(up/down만 preferredX 이어감) 뒤 extend면 `docSelect`. `place` → `docHit`(null이면 무시) 뒤 extend면 `docSelect`. `extendTo` → `docHit` → `docSelect`. 선택이 바뀌고 비지 않았으면 `docText`로 `selectionText`를 채운다(1MiB 넘으면 null).
  결과마다 `revision`·`caret`을 갱신하고 `onRevision`을 부른다. DocView는 `renderQueue.invalidateAll(rev)`, `pageCount`가 바뀌면 `docPages` 다시. 쪽 그림 응답의 `rev`가 이미 그린 것보다 작으면 버린다. 옛 그림은 새 그림이 올 때까지 둔다. M2에서 다시 그릴 때는 PageSlot의 오르기·흐려지기 효과를 쓰지 않는다(처음 그릴 때만). 커서가 화면 밖이면 `scrollToReveal`.
- [ ] **Step 1: 시험 먼저**
  - `intentQueue.test.ts`: `merges type intents while one is in flight`(busy 중 "가","나","다" → take 한 번에 "가나다"), `compose replaced by later compose`, `compose followed by type drops the compose`, `extendTo keeps only last`, `order preserved across kinds`(type, move, type → 셋 따로 순서대로), `pendingText includes in-flight type`.
  - `textCmds.test.ts`: `alternates insert and split`("가\n나" → Insert, Split, Insert이고 둘째 Insert의 at은 (para+1, 0)), `in cell bumps last cell para`, `trailing newline ends with split`, `crlf counts as one break`.
  - `editor.svelte.test.ts`(FakeBackend): `slow document skips compose requests`(latency 80ms로 한 번 편집한 뒤 compose "하","한" → `calls`에 `doc_compose` 없음, `preview`는 "한"; 이어 type "한" → 글에 "한" 한 번), `fast document sends compose`(latency 0). 아래는 latency 30ms: `typing fast sends at most one request at a time`(10글자 → `calls`에서 겹친 `doc_edit` 없음, 최종 글 10자), `backspace at paragraph start joins`, `delete at paragraph end joins next`, `selection replaced by typed text`, `paste with newlines is one request`(`calls` 속 `doc_edit` 하나, cmds = Insert, Split, Insert), `undo after typing`, `compose then commit`(compose "하","한" 뒤 type "한" → 최종 글에 "한" 한 번), `shift move extends selection`, `preview cleared when revision drawn`.
  - `renderQueue.test.ts`: `drops svg older than drawn revision`, `invalidateAll keeps old svg until new arrives`, `visible pages requested first after invalidate`.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. DocView는 편집 가능한 문서에서만 `EditorSession`을 만들고 `Overlay`를 쪽 층 위에 둔다(글쇠 연결은 T16).
- [ ] **Step 4:** `pnpm -C ui test`, `check` 통과. M1 e2e(`view.spec.ts`)가 그대로 통과하는지 `pnpm -C ui e2e view.spec.ts`.
- [ ] **Step 5: 커밋** `git commit -m "화면: 편집 세션과 의도 줄, 수정 번호에 맞춘 다시 그리기"`

---

### Task 16: 글쇠, 복사·붙여넣기, 숨은 입력칸

**Files:**
- Create: `ui/src/lib/edit/editKeys.ts`(+test), `ui/src/lib/edit/clipboard.ts`(+test), `ui/src/lib/edit/EditSurface.svelte`
- Modify: `ui/src/lib/view/DocView.svelte`(EditSurface 붙이기만)

**Interfaces:**
- Consumes: T13 `stepIme`, T15 `EditorSession`, `Intent`, T14 `PointerTracker`.
- Produces:
```ts
// editKeys.ts
export function editIntent(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>, isMac: boolean): Intent | 'copy' | null;
// clipboard.ts
export function normalizeNewlines(text: string): string;          // \r\n, \r → \n
export function clipboardText(e: ClipboardEvent): string;          // clipboardData의 text/plain을 normalizeNewlines로
```
  `editIntent` 표: Enter → `enter`; Backspace → `backspace`; Delete → `delete`; Tab(수식 없음) → `type "\t"`; ArrowLeft/Right/Up/Down → `move left/right/up/down`; Home/End → `lineStart/lineEnd`; Mod+Home/End → `docStart/docEnd`; Shift를 같이 누르면 `extend: true`; Mod+Z → `undo`; Mod+Shift+Z, Ctrl+Y(맥이 아닐 때) → `redo`; Mod+C → `'copy'`; Mod+X → `cut`; Mod+V → null(paste 이벤트가 처리); Mod는 맥 Cmd, 그 밖 Ctrl. 그 밖과 `keyAction`이 쓰는 글쇠(Mod+W/O/숫자/확대, Ctrl+Tab)는 null로 둬서 창 단축키가 받게 한다.
  `EditSurface.svelte`: 숨은 textarea(`aria-hidden`이 아니라 `aria-label="문서 편집"`, 2px, opacity 0, 위치 = `caretBox`, 높이 = 커서 높이), 이벤트를 `InputEv`로 바꿔 `stepIme` → 출력: compose → `dispatch({kind:'compose'})`, commit·type → `type`, paste → `paste`, key → `editIntent`; `editIntent`가 Intent를 주면 `preventDefault`+`stopPropagation`. `copy`/`cut` 이벤트는 `selectionText`가 있으면 `clipboardData.setData('text/plain', …)` + preventDefault, 없으면 `docText` 뒤 `navigator.clipboard.writeText`. 종이 `pointerdown`은 `preventDefault` → 조합 중이면 textarea `blur()` 뒤 `focus()` → `PointerTracker`. 문서가 고칠 수 없으면 EditSurface를 붙이지 않고, 종이를 누르면 알약 쪽 안내(T17)가 이유를 보여 준다.
- [ ] **Step 1: 시험 먼저**: `editKeys.test.ts` — 표의 줄마다 한 시험(맥·리눅스 둘 다), `window shortcuts pass through`; `clipboard.test.ts` — `crlf and cr normalized`, `missing clipboardData gives empty string`.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `pnpm -C ui test`, `check` 통과.
- [ ] **Step 5: 커밋** `git commit -m "화면: 글쇠·복사·붙여넣기와 숨은 입력칸"`

---

### Task 17: 알약의 저장 상태와 작은 카드

**Files:**
- Create: `ui/src/lib/chrome/SaveCard.svelte`, `ui/src/lib/chrome/saveText.ts`(+test)
- Modify: `ui/src/lib/chrome/DocPills.svelte`, `ui/src/lib/docs/docs.svelte.ts`(+test), `ui/src/App.svelte`

**Interfaces:**
- Consumes: T1 `SAVE_STATE_LABEL`, `SAVE_REASON_TEXT`, `NOT_EDITABLE_TEXT`, T12 `setSaveState`, `setOriginalKept`.
- Produces:
```ts
// saveText.ts
export function pillStatus(s: DocStatus): string | undefined;   // ready면 SAVE_STATE_LABEL, 고칠 수 없으면 "보기만"
export function cardLines(s: DocStatus): { title: string; detail: string | null; canRevert: boolean; canSaveAs: boolean };
// docs.svelte.ts
// 열린 문서 중 save가 saved가 아닌 것이 있으면 1,000ms마다 doc_status(그 문서만)를 묻는다. 모두 saved면 묻지 않는다.
revertOriginal(docId: DocId): Promise<void>;  saveAs(docId: DocId): Promise<void>;
```
  알약의 상태 글(`PillDoc.status`)은 지금 문서 알약에만 보인다. 상태 글을 누르면 `SaveCard`가 알약 아래 열린다: 제목(상태 글), 이유 문구(있으면), 단추 둘 — "받은 원본으로 되돌리기"(`originalKept`일 때만), "다른 곳에 저장"(Tauri에서만 보임, 브라우저 `saveAsDialog`는 null). 되돌리기는 카드 안에서 "지금 고친 내용은 보관함에 남고 파일은 받은 원본으로 돌아갑니다. 되돌릴까요?" 확인 단추 한 번 더. Esc나 바깥 누르기로 닫힘. `App.svelte`: InputBar의 M1 안내("고치기는 다음 판에")를 지우고, 고칠 수 없는 문서에서 입력 막대에 글을 내면 `NOT_EDITABLE_TEXT[reason]`를 보인다.
- [ ] **Step 1: 시험 먼저**: `saveText.test.ts` — 다섯 상태 글, `needsLocation shows reason and save-as`, `problem shows reason`, `revert only when originalKept`, `not editable shows reason`; `docs.svelte.test.ts` — `polls only while not saved`(가짜 시계로 saved → 요청 없음, pending → 1초마다 그 문서만), `revertOriginal reopens same tab`.
- [ ] **Step 2:** 실패 확인. **Step 3:** 구현. **Step 4:** `pnpm -C ui test`, `check` 통과. `?demo=` 화면에서 다섯 상태를 눈으로 한 번 본다(시안 색 변수만 씀).
- [ ] **Step 5: 커밋** `git commit -m "화면: 알약의 저장 상태와 원본 되돌리기 카드"`

---

### Task 18: 브라우저 길 시험, 측정 보고, 문서 맞추기

**Files:**
- Create: `ui/e2e/edit.spec.ts`, `ui/e2e/ime.spec.ts`, `ui/e2e/save.spec.ts`, `scripts/measure-edit.mjs`, `docs/dev/M2-측정.md`
- Modify: `ui/e2e/env.ts`·`ui/e2e/fixtures.ts`(장면마다 `work/` 복사 도우미), `ui/playwright.config.ts`(devserver env에 `BITGEUL_SAVE_QUIET_MS=200`, `BITGEUL_DATA_DIR=<픽스처>/data`), `examples/edit_perf.rs`, `docs/기술문서.md`, `docs/dev/rhwp-확인.md`
- 화면부 시간 표지: `ui/src/lib/edit/editor.svelte.ts`에 `performance.mark` 세 줄(아래)만 더한다(T15 파일, T15 뒤라 겹치지 않음).

**Interfaces:**
- Consumes: 전부. e2e는 장면마다 `devCopyFixture('four-pages.hwp', 'work/<장면 이름>-<번호>.hwp')`로 자기 사본을 만들고 그것만 연다. 저장 확인은 `devInspectFile`.
- 시간 표지: 의도를 받을 때 `bitgeul:intent:<seq>`, 덧그림에 미리 보이기를 그린 뒤 `bitgeul:overlay:<seq>`(`requestAnimationFrame` 뒤), 그 수정 번호의 커서 쪽 그림이 붙은 뒤 `bitgeul:paper:<seq>`.

- [ ] **Step 1: e2e 장면**
  - `edit.spec.ts`: 종이 누르고 "abc" 치기 → 화면 글과 `devInspectFile`(저장 뒤) 문단에 들어감; Enter·Backspace(합치기)·Delete(뒤 문단 합치기); Shift+→ 세 번 뒤 "X"(선택 바꾸기); 끌어서 선택; Ctrl+C 뒤 다른 곳 Ctrl+V(붙인 글 확인); 두 줄 붙여넣기(문단 +1); Ctrl+Z·Ctrl+Shift+Z; Home·End·Ctrl+End; "빠르게 치기"(지연 훅 없이 `keyboard.type` 40자 delay 0 → 최종 글 40자, 순서 그대로); 표 칸 누르고 치기(`edit-table.hwp`); 머리말 누르면 커서 없음(`edit-header.hwp`).
  - `ime.spec.ts`(CDP `Input.imeSetComposition`/`Input.insertText`): 갱신→확정("한글"), 빈 조합(취소, 글 그대로), 조합 중 종이 다른 곳 누르기(확정 뒤 이동), ibus 순서(합성 `dispatchEvent`: `compositionend ""` → `compositionend "한"` → "한" 한 번), 조합 중 미리 보이는 글이 덧그림에 보이고 확정 뒤 종이에 그려지면 사라짐.
  - `save.spec.ts`: 자동 저장 뒤 알약 "저장됨"; `devAlterFile(makeReadOnly)` 뒤 고치기 → "저장할 곳 필요" + 카드 이유 → `devSaveAs` → "저장됨"; `appendByte` 뒤 고치기 → `CHANGED_ON_DISK`; `mail-tmp/`로 복사한 문서 → `TEMP_FOLDER`; 두 번 저장 뒤 "받은 원본으로 되돌리기" → 확인 → 다시 연 문서 글 = 원본; hwpx(`edit-table.hwpx`)는 T10 관문 결과에 따라 "보기만"이거나 편집·저장이 됨(관문 상수로 장면을 고름); 탭 닫기 직후 파일에 고친 글.
- [ ] **Step 2: 측정**(`docs/dev/M2-측정.md`, 막지 않음)
  - 핵심부: `cargo run --release -p bitgeul-core --all-features --example edit_perf -- <폴더>`가 문서마다 새로 열어 넣기·지우기·나누기·합치기·조합 갱신·undo 각 5회 중앙값, 저장 단계별(export, merge, verify, 쓰기) 시간과 RSS를 표로(문서 이름 없이 쪽 수 구간으로). testkit 문서(4·40·120쪽)와 표본(있으면).
  - 화면부: `node scripts/measure-edit.mjs`(Playwright, 개발 서버 + 4·120쪽 문서): 글자 50개를 30ms 간격으로 쳐서 `intent→overlay`(PRD 50ms)와 `intent→paper`(10쪽 50ms·큰 문서 0.3s 예산)의 중앙·90%·최대, 자동 저장이 마지막 글자 뒤 몇 ms에 "저장됨"이 되는지(PRD 2초).
  - 실제 앱(우분투, xvfb): `scripts/measure-app.sh`에 편집 단계를 더하지 않고, `xdotool type --delay 30`으로 50자를 친 뒤 저장 완료까지의 시간만 잰다(가능하면 `ffmpeg -f x11grab` 녹화로 입력→화면 지연을 눈으로 확인, 안 되면 "확인하지 못함").
  - T5 `undo_split_join_bytes` 기록, T7 표본 관문 수, T10 관문 결과, T11 입력기 확인 결과를 옮긴다.
- [ ] **Step 3: 문서 맞추기.** `docs/기술문서.md`에서 조사 9절 표의 다섯 문장을 사실대로 고치고(되돌리기 = 우리 명령 기록, 지우기·서식 비용, 우분투 대응 1단계로 해결, 저장 검증 기준, 조합에 rhwp API를 쓰지 않음), `docs/dev/rhwp-확인.md`의 "지우기·서식 적용은 0.1ms 미만" 세 곳을 같은 숫자로 고친다. 표본 이름은 쓰지 않는다.
- [ ] **Step 4:** `pnpm -C ui e2e` 전부 통과, `cargo test --workspace --all-features`, clippy, `pnpm -C ui test`. `scripts/check-ime.sh ibus`와 `scripts/check-ime.sh fcitx5`를 돌려 시나리오별 통과 여부를 `M2-측정.md`에 적는다(꾸러미가 없으면 설치 명령과 함께 "돌리지 못함"). 한컴 꾸러미 사용법(`examples/m2_hancom.rs`)을 `M2-측정.md` 끝 "사용자에게 부탁할 확인"에 적는다.
- [ ] **Step 5: 커밋** `git commit -m "M2: 브라우저 길 시험, 측정 보고, 문서 맞추기"`

---

## 조율자가 정한 것 (초안의 "확인 필요"에 대한 답)

- **조합은 문서 안 임시 글로 하되, 느린 문서에서는 보내지 않는다.** 두 조사 보고는 "조합 중에는 덧그림에만"을 권했다. 덧그림만 쓰면 줄 가운데에 한글을 끼워 칠 때 조합 중인 글자가 뒤 글자를 가린다. 그래서 왕복이 빠른 문서(`COMPOSE_LIVE_MAX_MS = 40` 이하)에서는 임시 글로 실제 조판을 보여 주고, 느린 문서에서는 조사 권고대로 덧그림만 쓴다("입력 설계"). 어느 쪽이든 확정은 `type` 하나다.
- **화살표는 본문에서 구역을 넘는다.** 선택만 구역 안으로 막는다("편집 모형"의 컨테이너 규칙, T4).
- **HWP 3.0·HML은 고칠 수 없다**(`OLD_FORMAT`). 원본 보존 저장이 HWP5 CFB와 HWPX만 된다.
- **저장 상태 이유 `NO_LOCATION`**(경로 없이 바이트로 연 문서)을 둔다.
- 편집 지도는 rhwp 이벤트 기록이 아니라 우리 명령으로 갱신한다(조사에서 둘이 같았고, 우리 명령 쪽이 되돌리기와 묶기 쉽다).
- 검증 비용 줄이기(보존본 쪽 수가 메모리 쪽 수와 같으면 R1 다시 열기를 건너뜀)는 하지 않는다. 큰 문서 저장이 2초를 넘으면 T18 보고를 보고 정한다.
- 열린 문서는 원본 바이트를 메모리에 들고 있는다(`open_owned`). 파일 크기만큼 메모리가 는다. 문서를 여러 개 열었을 때의 증가는 T18에서 재서 보고한다.

## 알려진 한계 (M2에서 받아들임)

- 갑자기 꺼지면 마지막 자동 저장 뒤에 고친 것(조용할 때 최대 1.5초, 계속 치는 중이면 최대 30초)을 잃는다. 편집 일지는 M3.
- 보존 병합이나 검증이 실패하면 저장하지 않는다. "다른 곳에 저장"도 같은 길이라 같은 이유로 실패한다. 서식이 달라질 수 있는 저장(rhwp 자체 저장)을 고르게 할지는 M3에서 정한다.
- 바꿔 넣기는 새 파일을 만들어 이름을 바꾸는 것이라 파일의 확장 속성(맥의 태그·격리 표시)과 소유자가 원래 파일과 달라질 수 있다. 권한 비트만 유지한다.
- 보관함의 받은 원본은 지우는 화면이 없다(기록 부채와 함께 M3).
- 안쪽 표가 두 겹 이상이고 rhwp의 타입 있는 위치 함수가 지원하지 않는 문단에서는 커서 사각형을 못 구해 커서가 보이지 않을 수 있다(글은 들어간다).

## 확인하지 못한 것 (작업 안에 확인 방법을 적어 둠)

- 한컴 한글에서 보존 저장본을 연 결과 — 사용자에게 `examples/m2_hancom.rs` 꾸러미를 부탁한다(T7, T18).
- 나누기→합치기 역연산의 바이트 복원(T5 기록), 여러 명령·되돌린 뒤 저장의 표본 결과(T7 관문).
- `native_*` 함수가 `Unsupported`일 때 우리 물러서기(T4)의 정확도: 다단·세로쓰기·글상자 옆 문단에서 줄 처음/끝과 위아래 이동.
- 지울 범위 안 컨트롤(표·그림)이 `delete_range_native`에서 어떻게 되는지 — 그래서 컨트롤이 있는 문단은 조각으로 되돌린다(T2).
- 앱 안 `with_webview` 시점(T11), 조합 중 종이 클릭 확정(T18 CDP는 흉내일 뿐), 맥 입력기 전부(조사 7.5 목록), kime·Wayland·22.04.
- 맥 `F_FULLFSYNC`, 맥 메일 첨부 폴더 경로, 맥 앱 데이터 폴더 권한.
- HWPX 관문 결과(T10) — 표본이 없는 기계에서는 hwpx 편집이 꺼진 채로 남는다.
