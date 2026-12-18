# 빛글 M3f "새 문서 만들기" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 빈 문서를 하나 만들어(기본 hwpx, `/새문서 hwp`로 hwp) 새 탭에서 바로 쓰게 한다. 이름을 정하기 전에도 고친 것은 앱 자료 폴더의 **이름 없는 자리**에 자동 저장되어 앱을 껐다 켜도 남고, 처음 이름을 정하면(다른 곳에 저장과 같은 길) 그 자리를 떠나 보통 문서가 된다.

**Architecture:** 핵심부는 rhwp 빈 문서(`create_blank_document_native`)를 내보낸 바이트를 **받은 원본 O처럼** 기존 여는 길에 태운다(조사 D3-4 길 1). 세션은 새 문서에 `new_doc` 표시를 두어 원본 보관·되돌리기를 끄고, 이름 없는 문서는 `<자료 폴더>/untitled/` 아래 한 파일을 **처음 자동 저장할 때** 만들어 그 자리에 제자리 저장한다. 화면은 '+' 알약·첫 화면·Ctrl/Cmd+N·Alt+N·`/새문서`를 `doc_new` 하나로 모으고, 닫기 카드에 `이름 정하기`·`버리기`·`취소`를 둔다.

**Tech Stack:** M3a~M3e와 같다. Rust 2021, rhwp `=0.9.2`, Tauri 2, Svelte 5, TypeScript 5.9, Vitest, Playwright. 새 의존 없음.

**Spec/근거:** `docs/PRD.md`의 탭 알약 '+'(새 문서), `docs/기술문서.md` 438행(세션 되살리기)·452~453행(이름 없는 문서)·835행(이름 없는 문서 자동 저장)·644행(기본 글꼴), 조사 `docs/dev/M3-조사-D-표-줄칸-새문서.md` D3(새 문서 만드는 길, 길 1을 고른다)·D4-8(한컴 새 문서와 같은지 — 한컴 꾸러미로 확인), 앞 계획들의 "규약"(`2026-12-16-m3c-pictures.md`의 `chrome/commands.ts`, `2026-12-16-m3d-formatting.md`의 명령 목록 `CommandItem`) — 아직 구현 전이지만 사실로 쓴다.

**전제:** M3a·M3b·M3c·M3d·M3e가 끝난 main 위에서 실행한다. `App.svelte`·`DocPills.svelte`·`docs.svelte.ts`·`keys.ts`·`saveText.ts`·`CloseCard.svelte`·`session/*`·`protocol.rs`·`commands.rs`를 고치는 Task에는 **"앞 단계(M3a·M3c·M3d·M3e) 뒤의 모양을 다시 읽고 맞출 것"**이라고 적었다. 줄 번호는 main `f6e2a7d` 것이므로 함수 이름으로 찾는다.

## 계획을 쓰며 확인한 사실 (2026-12-16, main `f6e2a7d` 소스 읽기)

| 확인한 것 | 결과 |
|---|---|
| rhwp 빈 문서 | `DocumentCore::new_empty()`(document_core/mod.rs:666) 뒤 `create_blank_document_native(&mut self) -> Result<String, HwpError>`(document_core/commands/document.rs:2853)가 내장 빈 hwp(blank2010)를 읽어 채운다. 내보내기는 `export_hwp_native(&self) -> Result<Vec<u8>, HwpError>`(:2995)·`export_hwpx_native(&self)`(:3635). 시험 도구 `testkit` `build()`가 이미 이 둘을 쓴다 |
| 바이트로 열기 | `DocManager::open_bytes(name, bytes)`(session/mod.rs:196)가 있으나 "시험·개발용"이고 자리(location)가 없다. 여는 일은 일꾼 스레드의 `Source::{Path, Bytes}`(session/worker.rs) |
| 원본 보관 | 열 때 `ctx.archive_info(sha)`로 보관 정보를 붙이고(worker.rs:351-359), 첫 저장 때 `keep_original`·`note_saved`(save.rs:766-786)가 O를 `history/<id>/original`에 둔다. 저장에 성공하면 `original_kept = true`(save.rs:666) → 새 문서는 이 셋을 모두 건너뛰어야 한다 |
| 제자리 저장의 거절 | 자리 없음 → `NeedsLocation(NoLocation)`(save.rs `export_job`), `fsio::check_place`는 파일이 없으면 `Missing`, 임시 폴더 아래면 `TempFolder`(fsio.rs:193-202), 자리는 있는데 `expect`가 없으면 `NeedsLocation(ChangedOnDisk)`(save.rs:705-707) → 이름 없는 문서는 이 셋을 비켜 가야 한다 |
| 시험의 자료 폴더 | `session::default_config`·`Core::new`의 자료 폴더는 임시 폴더 아래이고 기본 임시 폴더 목록을 쓴다(session/mod.rs:126-131) → 그대로면 이름 없는 파일이 `TempFolder`로 걸린다 |
| 다른 곳에 저장 힌트 | `save_as_hint`(session/mod.rs:443)는 자리가 `TempFolder`·`Missing`이 아니면 부모 폴더를 준다(:449-454) → 이름 없는 문서에서는 대화 상자가 `untitled/`를 가리키게 된다 |
| 닫기 | `close`(:633) → `retire(save=true)` → `Job::Finish{save}`; 일꾼 `run()` 끝에서 `in_flight == 0`을 기다린 뒤 `finished = true`(worker.rs) — 닫힌 뒤 파일을 지우기 좋은 자리 |
| 손대지 않음 | `EditJournal::is_touched()`(engine/journal.rs:130). 되돌리기는 일지 스냅숏을 되돌리므로 "고쳤다가 모두 되돌림"도 손대지 않음으로 읽힌다 |
| 한 번만 실행 | Tauri 단일 실행 플러그인(src-tauri/src/lib.rs:54) — 두 번째 실행은 인자를 첫 실행에 넘긴다. 셋업이 인자 문서를 화면보다 먼저 연다(`open::open_paths`) |
| 화면 '+' | `DocPills` '+' 단추는 aria `문서 열기`(DocPills.svelte:173)이고 `App.svelte` `onnew={() => void openDialog()}`(:452)로 파일 고르기를 연다. `ui/e2e/tabs.spec.ts:72`가 이 이름에 기댄다 |
| 알약 상태 글 | `pillStatus`는 `SAVE_STATE_LABEL`(`저장됨`·`고치는 중`·`저장 중`·`저장할 곳 필요`·`문제`)을 쓴다(ui/src/lib/chrome/saveText.ts:12-16) |
| 탭 저장소 | `DocsStore.start()`는 `doc_list`를 차례로 더하고 **마지막에 더한 것**을 고른다(docs.svelte.ts:78). `requestClose`는 저장된 것은 바로 닫고 `needsLocation`·`problem`이면 묻는다 |
| 탭 수 | 탭 수 상한은 없다. `OPEN_SLOTS = 2`(session/gate.rs:8)는 동시에 여는 수일 뿐 |
| e2e 자료 폴더 | `BITGEUL_DATA_DIR = <fixture>/data`(ui/playwright.config.ts)로 실행 사이에 남는다. `clean` 고정물은 장면마다 `doc_close`로 모두 닫는다(ui/e2e/fixtures.ts:33-40) → 남은 이름 없는 파일을 지울 개발 명령이 필요하다 |
| 오류 코드 | `ErrorCode::ALL` 24개, M3c 뒤 27개, M3d 뒤 32개. 이 계획은 **새 코드를 더하지 않는다** |

## Global Constraints

- M1~M3e 것 그대로: rhwp `=0.9.2`, 화면 글·오류 문구 한국어와 코드 이름 영어, 네트워크 없음, 남의 표본을 저장소·꾸러미·이 계획에 넣지 않음(시험 문서는 `testkit`과 `doc_new`가 만든 빈 문서뿐). 작업자는 `cargo fmt`·`cargo clean`을 돌리지 않는다. 새 의존 없음.
- 작업 폴더와 커밋은 조율자가 주는 작업자 규칙이 정한다. 작업자는 자기 Files 밖 파일을 고치지 않는다.
- **화면은 경로를 다루지 않는다.** 이름 없는 파일의 경로는 핵심부 안에만 있고 `DocSummary`·오류·알림에 나오지 않는다. 화면은 `새 문서 N`과 `newDoc` 표시만 본다. (개발 명령 `dev_untitled_files`는 `testkit`에서만, 파일 **이름**만 준다.)
- 잠금 차례는 지금 것(1 `inner` → 2 `sched` → 3 `SaveDoc` → 4 phase)을 지키고 **잠금 아래에서 파일을 다루지 않는다**. 이름 없는 파일 지우기·목록 읽기·폴더 만들기는 잠금을 놓은 뒤 한다.
- 이름 없는 폴더는 `fsio::ensure_private_dir`(유닉스 0700). 파일은 `fsio` 단계 쓰기(`stage`→`commit`)로만 쓴다. 새 파일 권한은 `fsio`의 새 파일 규칙(0644)을 따르되 폴더가 0700이라 남이 들어올 수 없다 — 기술문서에 적는다.
- 새 문서는 **받은 원본이 없다**: 보관(`history/`)을 만들지 않고, `originalKept`는 이름을 정한 뒤에도 `false`, `doc_revert`는 `NO_ORIGINAL`, 화면은 되돌리기 줄을 숨긴다.
- 이름 없는 파일은 **이름 정하기가 성공한 뒤에만** 지운다. 실패·취소·저장 중 앱 종료에서는 남긴다.
- 사용자에게 보이는 글은 아래 "규약 · 글귀"의 것만 쓴다.

## Review Focus

| 걱정 | 지켜야 할 것 | 시험 (Task) |
|---|---|---|
| 이름 정하기가 중간에 실패(디스크 가득·권한) | 이름 없는 파일·`untitled` 표시·`새 문서 N` 이름이 그대로 남고, 다음 자동 저장도 그 파일로 간다 | `save_as_failure_keeps_untitled_file` (T3) |
| 이름 정하기와 자동 저장이 겹침 | `in_flight`를 기다린 뒤 SaveAs를 보내므로 겹치지 않는다. 이름 정한 뒤의 자동 저장은 새 자리로만 가고 옛 파일은 다시 생기지 않는다 | `save_as_waits_autosave_then_moves` (T3) |
| 새 문서 둘을 번갈아 고침 | 번호·파일이 섞이지 않는다(각 파일 = 각 문서 글) | `two_new_docs_keep_own_files` (T2) |
| 시작할 때 깨진 파일 | 탭은 열기 실패 규칙(Failed)대로, 파일은 지우지 않는다. 나머지는 정상으로 열린다. 그 탭은 `버리기`로만 파일을 지운다 | `restore_broken_file_keeps_it`, `discard_failed_restored_doc_deletes_file` (T3), `requestClose_failed_untitled_asks_discard_only` (T7) |
| 손대지 않은 새 문서 닫기 | 묻지 않고 닫히고 파일이 없다(처음부터 안 만들었거나 지움) | `close_untouched_leaves_no_file` (T3), e2e (T10) |
| 고쳤다가 모두 되돌린 뒤 닫기 | 손대지 않음으로 보아 묻지 않고 닫고, 이미 쓴 파일도 지운다 | `close_after_undo_to_blank_deletes_file` (T3), `requestClose_blank_untitled_closes` (T7) |
| 같은 번호가 이미 있음 | 열린 문서 이름·폴더 파일 번호 둘 다 피해 가장 작은 빈 번호 | `next_number_skips_open_and_files` (T2) |
| 저장 도중 앱이 죽음 | `fsio` 단계 쓰기라 옛 파일이 남거나 새 파일이 온전하다. 남은 `.*.bitgeul-*.tmp`는 다음 시작 때 지우고 목록에서 뺀다 | `restore_ignores_and_removes_stage_leftovers` (T3) |
| 같은 이름 없는 파일을 두 번 엶 | 되살리기는 이미 열린 경로를 건너뛴다 | `restore_twice_opens_once` (T3) |
| 끝내기 | 묻지 않는다. 고친 이름 없는 문서는 남고, 손대지 않은 것은 파일이 지워진다. 끝내기 카드의 `NeedsLocation` 목록에서 빠진다 | `at_risk_skips_saved_untitled`, `flush_all_drops_pristine_untitled` (T3) |

## 규약

이 절의 이름·모양은 Task가 그대로 쓴다. 바꾸려면 조율자와 먼저 맞춘다.

### 명령

| 명령 | 인자 | 결과 | 오류 |
|---|---|---|---|
| `doc_new` | `{ "format"?: "hwpx" \| "hwp" }` (없으면 `"hwpx"`) | `DocSummary` (`status.state == "opening"`) | 다른 형식 → `BAD_ARGS`; 이름 없는 폴더를 못 만듦 → `WRITE_FAILED` |
| `doc_discard` | `{ "docId": string }` | `null` | 이름 없는 문서가 아니면 `BAD_ARGS`; 없는 문서 → `DOC_NOT_FOUND`. 되살리다 열지 못한(Failed) 이름 없는 문서도 받는다(그 파일을 지운다) |
| `doc_close` (바뀜) | 그대로 | 그대로 | 그대로. 손대지 않은 이름 없는 문서는 저장 없이 닫고 파일을 지운다. 고친 것은 저장하고 파일을 남긴다 |
| `doc_save_as` (바뀜) | 그대로 | 그대로 | 그대로. 이름 없는 문서면 성공 뒤 이름 없는 파일을 지우고 `newDoc.untitled = false` |
| `doc_revert` (바뀜) | 그대로 | 그대로 | 새 문서는 언제나 `NO_ORIGINAL` |
| `dev_restart` (testkit) | `{}` | `DocSummary[]` (되살린 것) | — |
| `dev_untitled_files` (testkit) | `{}` | `UntitledFileReport[]` | — |
| `dev_untitled_reset` (testkit) | `{}` | `null` | — |

`dev_restart`는 "앱을 끄고 다시 켬"을 흉내 낸다: `flush_all` → 모든 문서를 끝내기처럼 닫음(손대지 않은 이름 없는 파일은 지움) → `restore_untitled()`. 서버는 다시 띄우지 않는다.

```rust
// protocol.rs
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NewDocInfo {
    /// 아직 이름을 정하지 않았다(자리 = 이름 없는 폴더).
    pub untitled: bool,
    /// 만든 뒤 손대지 않았다(고쳤다가 모두 되돌린 것 포함). 되살린 문서는 false.
    pub blank: bool,
}

pub struct DocSummary {
    pub doc_id: DocId,
    pub name: String,
    pub format: Option<DocFormat>,
    pub status: DocStatus,
    pub existing: bool,
    /// 이 앱에서 만든 문서면 Some. 받은 문서는 None.
    pub new_doc: Option<NewDocInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocNewArgs { pub format: Option<DocFormat> }

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocDiscardArgs { pub doc_id: DocId }

#[cfg(feature = "testkit")]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UntitledFileReport { pub file_name: String, pub file: FileReport }
```

```ts
// ui/src/lib/protocol.ts
export interface NewDocInfo { untitled: boolean; blank: boolean }
export interface DocSummary {
  docId: string; name: string; format: DocFormat | null;
  status: DocStatus; existing: boolean; newDoc: NewDocInfo | null;
}
// isDocSummary: hasExactKeys에 'newDoc' 더하고 null 또는 {untitled:boolean, blank:boolean}(정확한 키)만 받는다.
```

`ErrorCode`는 바꾸지 않는다(M3d 뒤 32개 그대로). 계약 JSON(`crates/bitgeul-core/tests/contract/doc_summary_*.json`, `doc_list.json` 등 `DocSummary`를 담은 모든 것)에 `"newDoc": null`을 더하고, 새 계약 `doc_summary_new_untitled.json`(`"newDoc": {"untitled": true, "blank": true}`)을 둔다.

### 이름 없는 자리

- 폴더: `<자료 폴더>/untitled/` (`CoreConfig::data_dir` 아래. Tauri는 `app_data_dir`, 개발 서버는 `BITGEUL_DATA_DIR`, 시험은 `default_config`의 자료 폴더).
- 파일 이름: `{created_ms}-{n}.{ext}` — `created_ms`는 `cfg` 시계의 만든 시각(밀리초, 10진), `n`은 `새 문서 N`의 N(1 이상), `ext`는 `hwpx`·`hwp`. 예: `1765843200000-1.hwpx`.
- 읽기 규칙(`parse_file_name`): 위 모양에 정확히 맞는 것만 문서로 본다. 점으로 시작하는 이름, 다른 확장자, 폴더는 무시한다. `.*.bitgeul-*.tmp`(fsio 단계 남은 것)는 되살리기 때 지운다.
- 번호: 열린 문서 중 `newDoc.untitled`인 것의 번호와 폴더 안 파일 번호를 **모두** 피한 가장 작은 N. 파일 목록은 잠금 밖에서 읽고, 열린 번호는 `inner` 잠금 아래에서 본다(같은 잠금 안에서 번호를 정하고 등록한다).
- 파일은 **처음 자동 저장할 때** 생긴다(게으른 쓰기). 손대지 않은 새 문서는 파일이 없다.
- 되살리는 차례: `(created_ms, n)` 오름차순. 이름은 파일 이름의 N으로 `새 문서 N`.

```rust
// crates/bitgeul-core/src/session/untitled.rs
pub(crate) const DIR_NAME: &str = "untitled";
pub(crate) struct UntitledSlot { pub path: PathBuf, pub number: u32, pub created_ms: u64 }
pub(crate) fn dir(cfg: &CoreConfig) -> PathBuf;
pub(crate) fn ensure_dir(cfg: &CoreConfig) -> Result<PathBuf, CmdError>;      // WRITE_FAILED
pub(crate) fn file_name(created_ms: u64, number: u32, format: DocFormat) -> String;
pub(crate) fn parse_file_name(name: &str) -> Option<(u64, u32, DocFormat)>;
pub(crate) fn list(cfg: &CoreConfig) -> Vec<(PathBuf, u64, u32, DocFormat)>; // 정렬됨, 남은 tmp 지움
pub(crate) fn next_number(open: &[u32], on_disk: &[u32]) -> u32;
pub(crate) fn display_name(number: u32) -> String;                            // "새 문서 {n}"
pub(crate) fn remove_quietly(path: &Path);                                    // 없으면 조용히, 실패는 로그만
```

```rust
// crates/bitgeul-core/src/blank.rs
/// rhwp 빈 문서를 만들어 그 형식으로 내보낸다. 일꾼 스레드에서 부른다.
pub fn blank_bytes(format: DocFormat) -> Result<Vec<u8>, CmdError>; // hwp·hwpx 밖은 BAD_ARGS, rhwp 실패는 INTERNAL
```

### 세션 안 표시

```rust
// session/save.rs SaveInner에 더함
pub(crate) new_doc: bool,                 // 받은 원본이 없다: 보관·keep_original·note_saved 건너뜀
pub(crate) untitled: Option<UntitledSlot>,// Some이면 location = slot.path, 확인(check_place) 건너뜀
pub(crate) born_blank: bool,              // doc_new로 만들었다(되살린 것은 false)
pub(crate) touched: bool,                 // 일꾼 publish 때 journal.is_touched()로 갱신
// pristine = new_doc && born_blank && !touched
```

```rust
// session/worker.rs
pub(crate) enum Source { Path(PathBuf), Bytes(Vec<u8>), Blank(DocFormat) }
```

### 화면 · 글쇠

```ts
// ui/src/lib/keys.ts — KeyAction에 더함
| { kind: 'newDoc' }
// Mod+N(Ctrl 또는 Cmd, Shift·Alt 없음)과 Alt+N(code === 'KeyN', Ctrl·Meta·Shift 없음). 입력 상자 안에서도 동작.
```

```ts
// ui/src/lib/docs/docs.svelte.ts
newDoc(format?: 'hwpx' | 'hwp'): Promise<void>;
discard(docId: string): Promise<void>;
// Doc에 newDoc: NewDocInfo | null 을 둔다(요약에서 옮김).
```

```ts
// ui/src/lib/chrome/commands.ts (M3c 규약에 더함)
export type BarCommand =
  | { kind: 'picture' }
  | { kind: 'newDoc'; format: 'hwpx' | 'hwp' }
  | { kind: 'open' }
  | { kind: 'unknown'; name: string };
// '새문서' → hwpx, '새문서 hwp' → hwp, '새문서 hwpx' → hwpx, '새문서 그밖' → unknown(name='새문서 그밖')
// '열기' → open(인자가 붙으면 unknown). '+' 알약이 새 문서가 되므로 문서 열기는 Ctrl/Cmd+O·끌어다 놓기·첫 화면·`/열기`로 한다.
```

### 글귀 (`ui/src/lib/chrome/newDocText.ts`)

```ts
export const NEW_DOC_TEXT = {
  pillAria: '새 문서',
  welcomeButton: '새 문서',
  pillSaved: '새 문서 · 자동 저장됨',
  closeTitle: '이름을 정하지 않은 문서입니다',
  closeBody: '닫으면 이 문서를 다시 열 수 없습니다. 저장할 곳을 정할까요?',
  name: '이름 정하기',
  discard: '버리기',
  cancel: '취소',
  restored: (n: number) => `이름을 정하지 않은 문서 ${n}개를 다시 열었습니다.`,
  browserNoDialog: '저장할 곳을 고르는 창은 앱에서만 열립니다.',
  commandHint: '빈 문서를 새 탭에 만듭니다',
  openCommandHint: '문서를 골라 엽니다',
  failedTitle: '이 문서를 열지 못했습니다',
  failedBody: '자동 저장해 둔 파일을 읽을 수 없습니다. 버리면 그 파일을 지웁니다.',
} as const;
```

`pillSaved`는 `newDoc.untitled`이고 저장 상태가 `saved`일 때만 쓴다. 다른 상태(`고치는 중`·`저장 중`·`문제`)는 지금 글 그대로다. 이름 없는 문서는 자리가 있으므로 `저장할 곳 필요`가 뜨지 않는다.

## 정해 둔 것과 알려진 한계

- **되살리다 열지 못한 파일**: 탭은 열기 실패(Failed)로 뜨고 파일은 지우지 않는다. 그 탭을 닫으려 하면 닫기 카드가 `NEW_DOC_TEXT.failedTitle`·`failedBody`와 `버리기`·`취소`만 보인다(`이름 정하기` 없음). `버리기`는 `doc_discard`로 파일을 지운다. `취소`하거나 앱을 끄면 파일이 남아 다음 시작에 다시 뜬다. 조용히 지우거나 이름을 바꿔 숨기지 않는다.
- **되살린 문서는 언제나 고친 문서**(`blank = false`): 닫으면 묻는다.
- **앱이 둘 뜬 경우**(D-Bus가 없어 단일 실행이 풀린 리눅스): 둘 다 같은 이름 없는 파일을 되살릴 수 있다. 한쪽이 저장하면 다른 쪽의 다음 자동 저장은 지금 규칙대로 `저장할 곳 필요`(ChangedOnDisk)가 되어 사용자가 자리를 정한다. 잠금 파일은 두지 않는다 — 기술문서에 한계로 적는다(T10).
- **파일 권한**: 이름 없는 파일은 `fsio` 새 파일 규칙(0644)대로 생기고 폴더(0700)가 막는다. `fsio`는 고치지 않는다.
- **'+' 알약은 새 문서**(PRD). 문서 열기는 Ctrl/Cmd+O·끌어다 놓기·첫 화면 `문서 열기`·`/열기`(T9).
- 한컴의 Alt+N·Ctrl+N 뜻과 rhwp 빈 문서가 한컴 새 문서와 같은지(조사 D4-8)는 한컴 꾸러미로 사람이 확인한다(T10).

## Task 목록과 차례

| Task | 이름 | 앞선 Task | 같이 돌 수 있음 | 권장 모델 |
|---|---|---|---|---|
| T1 | 규약·뼈대(프로토콜·계약·글귀·`blank.rs`·`untitled.rs` 순수 함수) | — | — | sonnet |
| T2 | 핵심부: 빈 문서 만들기·이름 없는 자리·자동 저장 | T1 | T5, T6 | opus |
| T3 | 핵심부: 닫기·버리기·이름 정하기·되살리기·끝내기 | T2 | T5, T6 | opus |
| T4 | 껍데기(Tauri 셋업·끝내기)·개발 서버·`dev_*` 명령 | T3 | T7 | sonnet |
| T5 | 가짜 백엔드 새 문서 모형 | T1 | T2, T3, T6 | sonnet |
| T6 | 글귀·글쇠·상태 글·닫기 카드 문구 | T1 | T2, T3, T5 | sonnet |
| T7 | 탭 저장소(`newDoc`·`discard`·닫기 묻기·시작 차례) | T5, T6 | T4 | opus |
| T8 | 화면 잇기('+' 알약·첫 화면·글쇠·닫기 카드·알림) | T7 | — | opus |
| T9 | `/새문서`·`/열기` 명령 | T8, M3c·M3d 명령 틀 | — | sonnet |
| T10 | e2e·한컴 꾸러미·README·기술문서 | T4, T8 (T9 있으면 `/새문서` 장면 포함) | — | opus |

T9는 마지막이고 작다. T9 없이도 '+' 알약·글쇠·첫 화면으로 모든 기능이 된다. T10의 `/새문서` 장면은 T9가 들어간 뒤에만 켠다(`test.skip` 조건 없이, T9가 늦으면 T10에서 그 장면만 빼고 T9가 더한다).

---

## Task 1: 규약·뼈대

**Files:**
- 고침: `crates/bitgeul-core/src/protocol.rs`, `crates/bitgeul-core/src/lib.rs`(모듈 `blank` 선언), `crates/bitgeul-core/src/session/mod.rs`(모듈 `untitled` 선언, `Entry::summary`에 `new_doc: None`)
- 새로: `crates/bitgeul-core/src/blank.rs`, `crates/bitgeul-core/src/session/untitled.rs`, `crates/bitgeul-core/tests/contract/doc_summary_new_untitled.json`
- 고침: `crates/bitgeul-core/tests/contract/*.json` 중 `DocSummary`를 담은 것(`"newDoc": null`), 계약 시험 파일
- 고침: `ui/src/lib/protocol.ts`, `ui/src/lib/protocol.test.ts`(있으면 그 자리, 없으면 지금 계약 시험 자리)
- 새로: `ui/src/lib/chrome/newDocText.ts`

**Interfaces:**
- Consumes: 없음
- Produces: `NewDocInfo`, `DocSummary.new_doc`, `DocNewArgs`, `DocDiscardArgs`, `UntitledFileReport`(testkit), `blank::blank_bytes`, `untitled::*` 순수 함수, TS `NewDocInfo`·`isDocSummary`, `NEW_DOC_TEXT`

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `protocol.rs`·`protocol.ts` 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.**

```rust
// crates/bitgeul-core/src/blank.rs #[cfg(test)]
#[test] fn blank_hwpx_reopens_with_one_empty_paragraph() {
    let b = blank_bytes(DocFormat::Hwpx).unwrap();
    // DocumentCore::from_bytes(&b)로 다시 읽어 구역 1·문단 1·글 "" 인지 본다
}
#[test] fn blank_hwp_reopens_with_one_empty_paragraph() { /* 같은 것, Hwp */ }
#[test] fn blank_rejects_other_formats() {
    assert_eq!(blank_bytes(DocFormat::Hwp3).unwrap_err().code, ErrorCode::BadArgs);
    assert_eq!(blank_bytes(DocFormat::Hml).unwrap_err().code, ErrorCode::BadArgs);
}
#[test] fn blank_page_is_a4_with_hancom_margins() {
    // 쪽 정보: 210×297mm, 위 20·아래 15·왼 30·오른 30mm(HU로 비교, ±1HU). 조사 D4-8의 값
}

// session/untitled.rs #[cfg(test)]
#[test] fn file_name_round_trips() {
    let n = file_name(1765843200000, 3, DocFormat::Hwpx);
    assert_eq!(n, "1765843200000-3.hwpx");
    assert_eq!(parse_file_name(&n), Some((1765843200000, 3, DocFormat::Hwpx)));
}
#[test] fn parse_rejects_noise() {
    for s in [".1-1.hwpx", "1-0.hwpx", "a-1.hwp", "1-1.hwp3", "1-1.hwpx.tmp", "1765843200000-1", "-1.hwp"] {
        assert_eq!(parse_file_name(s), None, "{s}");
    }
}
#[test] fn next_number_skips_open_and_files() {
    assert_eq!(next_number(&[], &[]), 1);
    assert_eq!(next_number(&[1, 2], &[3]), 4);
    assert_eq!(next_number(&[2], &[1, 4]), 3);
}
#[test] fn display_name_is_korean() { assert_eq!(display_name(2), "새 문서 2"); }
```

```rust
// 계약 시험(지금 계약 시험 파일에 더함)
#[test] fn doc_summary_new_untitled_matches_contract() { /* NewDocInfo{untitled:true, blank:true} 직렬화 == 새 JSON */ }
#[test] fn doc_summary_received_has_null_new_doc() { /* 기존 계약들이 "newDoc": null 을 담는다 */ }
```

```ts
// ui/src/lib/protocol.test.ts
it('isDocSummary는 newDoc null과 정확한 객체만 받는다', () => {
  expect(isDocSummary({ ...base, newDoc: null })).toBe(true);
  expect(isDocSummary({ ...base, newDoc: { untitled: true, blank: false } })).toBe(true);
  expect(isDocSummary(base)).toBe(false); // 키 없음
  expect(isDocSummary({ ...base, newDoc: { untitled: true } })).toBe(false);
  expect(isDocSummary({ ...base, newDoc: { untitled: 1, blank: false } })).toBe(false);
});
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --lib blank untitled`, `cargo test -p bitgeul-core --test contract`, `pnpm -C ui vitest run src/lib/protocol.test.ts`
- [ ] **구현한다.** `blank_bytes`는 `DocumentCore::new_empty()` → `create_blank_document_native()` → 형식별 `export_*_native()`. `untitled.rs`의 순수 함수와 `dir`·`ensure_dir`·`list`·`remove_quietly`(IO는 이 셋뿐, `list`는 tmp 남은 것을 지우고 `parse_file_name`에 맞는 것만 정렬해 준다). `Entry::summary`는 `new_doc: None`(T2가 채운다).
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`(계약 깨짐 없는지), `pnpm -C ui check`
- [ ] **커밋한다.** `M3f T1: 새 문서 규약과 빈 문서·이름 없는 자리 뼈대`

---

## Task 2: 핵심부 — 빈 문서 만들기·이름 없는 자리·자동 저장

**Files:**
- 고침: `crates/bitgeul-core/src/session/mod.rs`(`DocManager::new_doc`, 번호 정하기, `Entry::summary`), `session/worker.rs`(`Source::Blank`, 새 문서는 `archive_info` 건너뜀, `publish`에서 `touched`), `session/save.rs`(`SaveInner` 새 필드, `export_job`·`save_one` 비켜 가기, `keep_original`·`note_saved` 건너뜀), `crates/bitgeul-core/src/commands.rs`(`doc_new`)
- 새로: `crates/bitgeul-core/tests/new_doc.rs`, `crates/bitgeul-core/Cargo.toml`에 `[[test]] name = "new_doc" required-features = ["testkit"]`

**Interfaces:**
- Consumes: T1 전부
- Produces: `DocManager::new_doc(&self, format: DocFormat) -> Result<DocSummary, CmdError>`, `doc_new` 명령, `SaveInner.{new_doc, untitled, born_blank, touched}`, 요약의 `new_doc: Some(NewDocInfo)`

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `session/*`·`commands.rs` 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.** (`tests/new_doc.rs`, `tests/save_session.rs`의 `env()`·`t.insert`·`t.quiet_save` 도우미 모양을 따른다)

```rust
#[test] fn doc_new_opens_blank_hwpx_named_1() {
    let t = env();
    let s = t.call("doc_new", json!({}));
    assert_eq!(s.name, "새 문서 1");
    assert_eq!(s.format, Some(DocFormat::Hwpx));
    assert_eq!(s.new_doc, Some(NewDocInfo { untitled: true, blank: true }));
    let r = t.wait_ready(&s.doc_id);
    assert!(r.editable && !r.original_kept);
    assert_eq!(t.text(&s.doc_id), "");
}
#[test] fn doc_new_hwp() { /* format "hwp" → Hwp, 이름 "새 문서 1" */ }
#[test] fn doc_new_rejects_hwp3() { assert_eq!(t.call_err("doc_new", json!({"format":"hwp3"})), ErrorCode::BadArgs); }
#[test] fn untouched_new_doc_writes_no_file() {
    let s = t.new_doc(); t.wait_ready(&s.doc_id); t.flush();
    assert!(t.untitled_files().is_empty());
    assert!(!t.history_dir_exists(&s.doc_id)); // 보관 없음
}
#[test] fn first_edit_autosaves_into_untitled_dir() {
    let s = t.new_doc(); t.insert(&s.doc_id, "가나다"); t.quiet_save(&s.doc_id);
    let files = t.untitled_files();
    assert_eq!(files.len(), 1);
    assert!(files[0].ends_with("-1.hwpx"));
    assert_eq!(t.reopen_text(&files[0]), "가나다");
    assert_eq!(t.save_state(&s.doc_id), SaveState::Saved);
    assert!(!t.summary(&s.doc_id).ready().original_kept);
    assert!(!t.history_dir_exists(&s.doc_id));
}
#[test] fn autosave_in_temp_data_dir_is_not_temp_folder() {
    // default_config(자료 폴더가 임시 폴더 아래)에서도 NeedsLocation(TempFolder)가 아니다
}
#[test] fn split_paragraph_save_reopen_hwpx_and_hwp() {
    for f in ["hwpx", "hwp"] { /* 글 넣기 → 문단 나누기 → 글 넣기 → 저장 → 다시 열어 문단 2개·글 같음, verify 통과 */ }
}
#[test] fn two_new_docs_keep_own_files() {
    let a = t.new_doc(); let b = t.new_doc();
    assert_eq!((a.name.as_str(), b.name.as_str()), ("새 문서 1", "새 문서 2"));
    t.insert(&a.doc_id, "가"); t.insert(&b.doc_id, "나"); t.insert(&a.doc_id, "다");
    t.quiet_save(&a.doc_id); t.quiet_save(&b.doc_id);
    // -1 파일은 "가다", -2 파일은 "나"
}
#[test] fn next_number_reuses_after_close_but_skips_files() {
    // 새 문서 1(고쳐 저장, 파일 있음)·새 문서 2(손대지 않음) → 2를 닫음 → 다음은 "새 문서 2"
    // 1을 닫아도(파일 남음) 다음은 1이 아니라 빈 번호
}
#[test] fn touched_follows_undo_to_blank() {
    let s = t.new_doc(); t.insert(&s.doc_id, "가");
    assert!(!t.summary(&s.doc_id).new_doc.unwrap().blank);
    t.undo(&s.doc_id);
    assert!(t.summary(&s.doc_id).new_doc.unwrap().blank);
}
#[test] fn revert_on_new_doc_is_no_original() { assert_eq!(t.call_err("doc_revert", ..), ErrorCode::NoOriginal); }
#[test] fn untitled_dir_is_private() { #[cfg(unix)] /* 폴더 권한 0o700 */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test new_doc`
- [ ] **구현한다.**
  - `new_doc`: 잠금 밖에서 `untitled::ensure_dir`·`untitled::list`(파일 번호) → `inner` 잠금 아래에서 열린 이름 없는 번호를 모아 `next_number`, 시각은 `cfg` 시계, `UntitledSlot` 만들고 `start(Source::Blank(format), name, location = Some(slot.path))`로 등록(이 등록이 번호를 잡는다). 바로 opening 요약을 준다.
  - 일꾼: `Source::Blank(f)`면 `blank::blank_bytes(f)`로 바이트를 만들고 그 뒤는 `Bytes`와 같은 여는 길. `new_doc`이면 `archive_info`를 부르지 않는다. `expect`는 `None`.
  - `publish`: 고친 뒤 `touched = journal.is_touched()`를 `SaveDoc` 잠금 아래 적는다(파일 IO 없음).
  - 저장: `untitled.is_some()`이면 `export_job`의 `check_place`를 건너뛰고 InPlace로 간다. `save_one`의 "자리 있음·expect 없음 → ChangedOnDisk" 거절은 `untitled.is_some()`이고 **대상이 없을 때만** 통과(대상이 있으면 지금 `symlink_metadata` 검사가 그대로 ChangedOnDisk). 첫 저장 뒤 `expect`는 지금처럼 채워진다. `new_doc`이면 `keep_original`·`note_saved`·`archive` 설정을 건너뛰고 `original_kept`를 바꾸지 않는다.
  - pristine 문서는 자동 저장할 것이 없다(`dirty`가 아니다). 고쳤다가 되돌려 `touched == false`여도 이미 `dirty`면 저장은 그대로 한다(파일 지우기는 T3의 닫기·끝내기가 한다).
  - 요약: `new_doc: Some(NewDocInfo { untitled: untitled.is_some(), blank: born_blank && !touched })`.
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`(save_session 등 깨짐 없음)
- [ ] **커밋한다.** `M3f T2: 빈 문서 만들기와 이름 없는 자리 자동 저장`

---

## Task 3: 핵심부 — 닫기·버리기·이름 정하기·되살리기·끝내기

**Files:**
- 고침: `crates/bitgeul-core/src/session/mod.rs`(`close`, `discard`, `save_as`, `save_as_hint`, `at_risk`, `flush_all`, `restore_untitled`), `session/save.rs`(`apply_outcome` SaveAs 성공 때 자리 넘기기), `session/worker.rs`(`run()` 끝의 파일 지우기 표시), `crates/bitgeul-core/src/commands.rs`(`doc_discard`)
- 고침: `crates/bitgeul-core/tests/new_doc.rs`

**Interfaces:**
- Consumes: T2
- Produces: `DocManager::discard(&self, id: &DocId) -> Result<(), CmdError>`, `DocManager::restore_untitled(&self) -> Vec<DocSummary>`, `doc_discard` 명령, 바뀐 `close`·`save_as`·`save_as_hint`·`at_risk`·`flush_all`

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `session/*`·`commands.rs` 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.**

```rust
#[test] fn close_untouched_leaves_no_file() {
    let s = t.new_doc(); t.wait_ready(&s.doc_id); t.close(&s.doc_id);
    assert!(t.untitled_files().is_empty());
}
#[test] fn close_after_undo_to_blank_deletes_file() {
    let s = t.new_doc(); t.insert(&s.doc_id, "가"); t.quiet_save(&s.doc_id);
    assert_eq!(t.untitled_files().len(), 1);
    t.undo(&s.doc_id); t.close(&s.doc_id); t.wait_closed(&s.doc_id);
    assert!(t.untitled_files().is_empty());
}
#[test] fn close_edited_keeps_saved_file() {
    let s = t.new_doc(); t.insert(&s.doc_id, "가"); t.close(&s.doc_id); t.wait_closed(&s.doc_id);
    let f = t.untitled_files(); assert_eq!(f.len(), 1); assert_eq!(t.reopen_text(&f[0]), "가");
}
#[test] fn discard_deletes_file_after_worker_finishes() {
    let s = t.new_doc(); t.insert(&s.doc_id, "가"); t.quiet_save(&s.doc_id);
    t.insert(&s.doc_id, "나"); // 저장 안 한 고침이 있어도
    t.call("doc_discard", json!({"docId": s.doc_id})); t.wait_closed(&s.doc_id);
    assert!(t.untitled_files().is_empty());
}
#[test] fn discard_received_doc_is_bad_args() { /* 받은 문서·이름 정한 새 문서 → BAD_ARGS, 문서는 그대로 열림 */ }
#[test] fn save_as_moves_untitled_to_normal() {
    let s = t.new_doc(); t.insert(&s.doc_id, "가"); t.quiet_save(&s.doc_id);
    let dest = t.work_path("이름.hwpx");
    t.save_as(&s.doc_id, &dest);
    assert!(t.untitled_files().is_empty());
    let sum = t.summary(&s.doc_id);
    assert_eq!(sum.name, "이름.hwpx");
    assert_eq!(sum.new_doc, Some(NewDocInfo { untitled: false, blank: false }));
    assert!(!sum.ready().original_kept);
    assert!(!t.history_dir_exists(&s.doc_id));
    t.insert(&s.doc_id, "나"); t.quiet_save(&s.doc_id);
    assert_eq!(t.reopen_text(&dest), "가나");
    assert!(t.untitled_files().is_empty());
    assert_eq!(t.call_err("doc_revert", ..), ErrorCode::NoOriginal);
}
#[test] fn save_as_untouched_new_doc_works() { /* 파일 없던 새 문서도 이름 정하기 성공, untitled 폴더 비어 있음 */ }
#[test] fn save_as_failure_keeps_untitled_file() {
    // 대상 폴더를 읽기 전용으로(유닉스) 또는 없는 폴더로 → 실패
    // untitled 파일·이름 "새 문서 1"·newDoc.untitled == true 그대로, 다음 고침이 그 파일에 저장됨
}
#[test] fn save_as_waits_autosave_then_moves() {
    // 자동 저장이 in_flight인 동안(시험 훅으로 붙잡음) save_as 요청 → 붙잡음 풀기
    // 결과: dest에 마지막 글, untitled 파일 없음, 그 뒤 다시 생기지 않음
}
#[test] fn save_as_hint_has_no_dir_for_untitled() {
    let h = t.save_as_hint(&s.doc_id);
    assert_eq!(h.name, "새 문서 1.hwpx"); assert!(h.dir.is_none());
}
#[test] fn at_risk_skips_saved_untitled() {
    // 고쳐 저장된 이름 없는 문서는 at_risk 목록에 없다. 저장 Problem이면 있다
}
#[test] fn flush_all_drops_pristine_untitled() {
    // 고쳤다가 되돌린(파일 있음) 문서 → flush_all → 파일 지워짐. 고친 문서 파일은 남음
}
#[test] fn restore_opens_files_in_creation_order_with_same_names() {
    // 새 문서 1·2·3 고쳐 저장 → dev_restart 흉내(close_all + restore_untitled)
    // 요약 이름 차례 "새 문서 1","2","3", newDoc {untitled:true, blank:false}, 글 같음, 고치면 같은 파일에 저장
}
#[test] fn restore_twice_opens_once() { /* restore_untitled 두 번 → 두 번째는 빈 목록 */ }
#[test] fn restore_broken_file_keeps_it() {
    // untitled 폴더에 맞는 이름의 깨진 바이트 파일 → Failed 탭, 파일 그대로, 다른 파일은 Ready
}
#[test] fn discard_failed_restored_doc_deletes_file() {
    // 깨진 파일을 되살려 Failed가 된 문서: 요약 newDoc == {untitled:true, blank:false}
    // doc_close → 파일 그대로. 다시 되살린 뒤 doc_discard → 파일 사라짐, 다음 restore_untitled에 없음
}
#[test] fn restore_ignores_and_removes_stage_leftovers() {
    // ".1765843200000-1.hwpx.bitgeul-1-1.tmp" 같은 것 → 목록에 없고 지워짐, 진짜 파일은 열림
}
#[test] fn new_number_skips_restored() { /* 되살린 1·3이 있으면 새 문서는 2 */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test new_doc`
- [ ] **구현한다.**
  - `close`: 잠금 아래에서 pristine 여부를 읽는다. pristine이면 `retire(save=false)`, 일꾼 끝에 "파일 지우기" 표시. 아니면 지금처럼 `retire(save=true)`.
  - `discard`: `untitled.is_some()`이 아니면 `BAD_ARGS`. `retire(save=false)` + 지우기 표시. 열지 못한(Failed) 이름 없는 문서도 같은 길로 받는다(요약은 Failed여도 `new_doc: Some({untitled: true, blank: false})`).
  - 일꾼 `run()` 끝: `in_flight == 0`을 기다린 뒤 `finished = true`를 적고 **잠금을 놓은 뒤** 지우기 표시가 있으면 `untitled::remove_quietly(path)`.
  - `save_as`: 그대로 두되, 저장 스레드 `apply_outcome`의 `Saved` + `SaveAs` 갈래에서 `untitled.take()`로 자리를 꺼내 `location = dest`를 적고 잠금을 놓은 뒤 옛 파일을 지운다. 실패 갈래는 지금처럼 `prev_state`만 되돌리고 `untitled`는 건드리지 않는다. 이름 바꾸기는 지금 길 그대로.
  - `save_as_hint`: `untitled.is_some()`이면 `dir: None`, 이름은 `새 문서 N.{ext}`.
  - `at_risk`: 지금 규칙 그대로(`NeedsLocation`·`Problem`). 이름 없는 문서는 자리가 있어 저장되면 빠진다 — 시험으로 못 박는다.
  - `flush_all`: 모두 내보낸 뒤 pristine 이름 없는 문서의 파일을 잠금 밖에서 지운다.
  - `restore_untitled`: `untitled::list` → 이미 열린 경로(`location` 같음)는 건너뜀 → 각 파일을 `Source::Path`, 이름 `새 문서 N`, `untitled = Some(slot)`, `new_doc = true`, `born_blank = false`로 `start`. 깨진 파일은 지금 열기 실패 길(Failed)을 그대로 탄다. 차례대로 요약을 돌려준다.
- [ ] **통과를 확인한다.** 위 명령 + `cargo test -p bitgeul-core --features testkit`
- [ ] **커밋한다.** `M3f T3: 이름 없는 문서 닫기·버리기·이름 정하기·되살리기`

---

## Task 4: 껍데기·개발 서버·개발 명령

**Files:**
- 고침: `src-tauri/src/lib.rs`(셋업에서 인자 문서 연 뒤 `restore_untitled`), `src-tauri/src/exit.rs`(바뀐 것 없음을 시험으로 확인, 필요하면 주석만)
- 고침: `crates/bitgeul-devserver/src/main.rs`(시작 때 `restore_untitled`)
- 고침: `crates/bitgeul-core/src/commands.rs`(`dev_restart`·`dev_untitled_files`·`dev_untitled_reset`, `#[cfg(feature = "testkit")]`)
- 고침: `crates/bitgeul-core/tests/new_doc.rs`(개발 명령 시험)

**Interfaces:**
- Consumes: T3
- Produces: 시작 때 되살리기(Tauri·개발 서버 같은 차례: 인자 문서 → 이름 없는 문서), 개발 명령 셋

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `lib.rs`·`commands.rs` 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.**

```rust
#[test] fn dev_restart_reopens_edited_and_drops_pristine() {
    // 새 문서 1(고침)·2(손대지 않음)·받은 문서 → dev_restart
    // 결과: ["새 문서 1"] 하나, doc_list에는 그것만, untitled 파일 1개
}
#[test] fn dev_untitled_files_reports_names_only() {
    // file_name이 "{ms}-1.hwpx" 모양, 경로 글자(구분자)가 없음, file.exists == true
}
#[test] fn dev_untitled_reset_closes_and_clears() { /* 이름 없는 문서 모두 닫히고 폴더 비고 받은 문서는 남음 */ }
```

```rust
// src-tauri: 셋업 차례는 단위 시험으로 못 박기 어려우므로, 되살리기를 부르는 작은 함수를 빼서 시험한다
#[test] fn startup_order_args_then_untitled() { /* open_paths 결과 뒤에 restore 결과가 이어진다(가짜 Core) */ }
```

- [ ] **실패를 확인한다.** `cargo test -p bitgeul-core --features testkit --test new_doc dev_`, `cargo test -p bitgeul-app`(src-tauri 패키지 이름은 Cargo.toml에서 확인)
- [ ] **구현한다.** 셋업: `open::open_paths(인자)` 다음 `core.docs.restore_untitled()`. 두 번째 실행 넘김에서는 되살리지 않는다(이미 열려 있음). 개발 서버 `main`: 자료 폴더를 정한 뒤 `restore_untitled()`. `dev_restart`: `flush_all` → 모든 문서 `close`(pristine 이름 없는 것은 지움) → 모두 끝날 때까지 기다림 → `restore_untitled()`. `dev_untitled_reset`: 이름 없는 문서를 `discard` → 끝나길 기다림 → 폴더 안 파일 모두 지움.
- [ ] **통과를 확인한다.** 위 명령 + `cargo clippy --workspace --all-features -- -D warnings`
- [ ] **커밋한다.** `M3f T4: 시작 때 이름 없는 문서 되살리기와 개발 명령`

---

## Task 5: 가짜 백엔드 새 문서 모형

**Files:**
- 고침: `ui/src/lib/backend.fake.ts`(`doc_new`·`doc_discard`·`newDoc` 필드·`doc_close`의 pristine 규칙·`doc_save_as`의 untitled 넘기기), 그 시험 파일

**Interfaces:**
- Consumes: T1 TS 규약
- Produces: 단위 시험(T7)이 쓰는 가짜 `doc_new` 등. 핵심부와 같은 번호 규칙(열린 것·"남은 파일" 목록 피하기)

- [ ] **실패하는 시험을 쓴다.**

```ts
it('doc_new는 새 문서 1, 2를 만들고 newDoc을 단다', async () => {
  const a = await fake.call('doc_new', {}); const b = await fake.call('doc_new', { format: 'hwp' });
  expect([a.name, b.name]).toEqual(['새 문서 1', '새 문서 2']);
  expect(b.format).toBe('hwp'); expect(a.newDoc).toEqual({ untitled: true, blank: true });
});
it('고친 이름 없는 문서를 닫으면 남은 파일로 치고 번호를 피한다', async () => { /* 1 고침·닫음 → 새로 만들면 2 */ });
it('doc_discard는 이름 없는 문서만 받는다', async () => { /* 받은 문서 → BAD_ARGS */ });
it('doc_save_as는 untitled를 false로 바꾼다', async () => { /* name 바뀜, newDoc.untitled false */ });
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/backend.fake.test.ts`
- [ ] **구현한다.** 모형은 단순히: 남은 파일 번호 집합, 열린 문서 `newDoc`, 고침 때 `blank = false`(되돌리기가 모형에 있으면 원래대로).
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3f T5: 가짜 백엔드에 새 문서`

---

## Task 6: 글귀·글쇠·상태 글·닫기 카드 문구

**Files:**
- 고침: `ui/src/lib/keys.ts`(+시험), `ui/src/lib/chrome/saveText.ts`(+시험: `pillStatus`·`cardLines`·`closeLines`)
- 고침: `ui/src/lib/chrome/CloseCard.svelte`(단추 글 받는 props)

**Interfaces:**
- Consumes: T1 `NEW_DOC_TEXT`, `NewDocInfo`
- Produces: `KeyAction {kind:'newDoc'}`, `pillStatus(doc)`가 이름 없는 저장 상태에 `새 문서 · 자동 저장됨`, `cardLines`의 되돌리기 숨김·저장 단추 `이름 정하기`, `closeLines(doc, { untitled: true, failed?: boolean })`의 제목·본문(`failed`면 `failedTitle`·`failedBody`, `saveLabel: null`), `CloseCard` props `saveLabel?`·`discardLabel?`(없으면 지금 글; 저장 단추를 숨기는 것은 지금 있는 `canSaveAs = false`)

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `keys.ts`(M3d T10이 Alt 글쇠를 더함)·`saveText.ts`·`CloseCard.svelte` 모양을 다시 읽고 맞출 것. Alt+N이 M3d·M3e에서 이미 쓰였으면 멈추고 조율자에게 알린다(M3d 계획은 Alt+Shift+N·Alt+L·Alt+T만 쓴다).

- [ ] **실패하는 시험을 쓴다.**

```ts
// keys.test.ts
it('Ctrl+N, Cmd+N, Alt+N은 새 문서', () => {
  expect(keyAction(ev({ key: 'n', code: 'KeyN', ctrlKey: true }))).toEqual({ kind: 'newDoc' });
  expect(keyAction(ev({ key: 'n', code: 'KeyN', metaKey: true }), 'mac')).toEqual({ kind: 'newDoc' });
  expect(keyAction(ev({ key: 'ㅜ', code: 'KeyN', altKey: true }))).toEqual({ kind: 'newDoc' });
});
it('Alt+Shift+N과 Ctrl+Shift+N은 새 문서가 아니다', () => { /* M3d 자간 글쇠와 겹치지 않음 */ });

// saveText.test.ts
it('이름 없는 문서가 저장되면 알약은 새 문서 · 자동 저장됨', () => {
  expect(pillStatus(doc({ save: 'saved', newDoc: { untitled: true, blank: false } }))).toBe('새 문서 · 자동 저장됨');
  expect(pillStatus(doc({ save: 'dirty', newDoc: { untitled: true, blank: false } }))).toBe('고치는 중');
  expect(pillStatus(doc({ save: 'saved', newDoc: { untitled: false, blank: false } }))).toBe('저장됨');
});
it('새 문서 카드는 되돌리기 줄이 없고 저장 단추는 이름 정하기', () => { /* cardLines(...).canRevert === false, saveLabel === '이름 정하기' */ });
it('이름 없는 문서 닫기 글', () => {
  expect(closeLines(doc, { untitled: true })).toEqual({
    title: '이름을 정하지 않은 문서입니다',
    detail: '닫으면 이 문서를 다시 열 수 없습니다. 저장할 곳을 정할까요?',
    saveLabel: '이름 정하기', discardLabel: '버리기',
  });
});
it('열지 못한 이름 없는 문서 닫기 글에는 이름 정하기가 없다', () => {
  expect(closeLines(doc, { untitled: true, failed: true })).toEqual({
    title: '이 문서를 열지 못했습니다',
    detail: '자동 저장해 둔 파일을 읽을 수 없습니다. 버리면 그 파일을 지웁니다.',
    saveLabel: null, discardLabel: '버리기',
  });
});
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/chrome src/lib/keys.test.ts`
- [ ] **구현한다.** `keyAction`에서 `code === 'KeyN'`으로 본다(한글 자판에서 `key`가 `ㅜ`). `CloseCard`는 `saveLabel`·`discardLabel` props를 받고 기본값은 지금 글(`다른 곳에 저장`·`저장하지 않고 닫기`), `취소`는 그대로.
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3f T6: 새 문서 글쇠와 상태·닫기 글`

---

## Task 7: 탭 저장소

**Files:**
- 고침: `ui/src/lib/docs/docs.svelte.ts`(+시험), `ui/src/lib/backend.ts`(`newDoc`·`discard` 부르기, 브라우저 `saveAs`가 `null`을 줄 때의 알림 글)

**Interfaces:**
- Consumes: T5 가짜, T6 글
- Produces: `DocsStore.newDoc(format?)`, `DocsStore.discard(id)`, `Doc.newDoc`, `requestClose`의 새 갈래(`ask: { untitled: true, failed: boolean }`), `start()`의 고르기 차례와 되살린 수 알림

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `docs.svelte.ts` 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.**

```ts
it('newDoc은 새 탭을 끝에 더하고 고른다', async () => { /* active === 새 id, tabs 끝 */ });
it('newDoc은 열기와 같은 규칙(같은 opening 길)을 탄다', async () => { /* status opening → ready 갱신 */ });
it('requestClose_blank_untitled_closes', async () => { /* newDoc {untitled:true, blank:true} → 묻지 않고 doc_close */ });
it('고친 이름 없는 문서 닫기는 묻는다', async () => { /* ask.untitled === true, doc_close 부르지 않음 */ });
it('버리기는 doc_discard를 부르고 탭을 뺀다', async () => {});
it('requestClose_failed_untitled_asks_discard_only', async () => { /* 상태 failed + newDoc.untitled → ask {untitled:true, failed:true}, doc_close 부르지 않음 */ });
it('이름 정하기 실패(취소·브라우저)면 탭과 newDoc 그대로', async () => {});
it('start: 인자 문서가 현재 탭이고 이름 없는 문서는 뒤에 붙는다', async () => {
  // doc_list = [arg 문서, 새 문서 1, 새 문서 2] → active === arg 문서, 알림 '이름을 정하지 않은 문서 2개를 다시 열었습니다.'
});
it('start: 인자 문서가 없으면 첫 되살린 문서가 현재 탭', async () => {});
it('start: 되살린 것이 없으면 알림 없음', async () => {});
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/docs`
- [ ] **구현한다.** `start()`의 고르기: `newDoc === null`인 마지막 문서, 없으면 `newDoc?.untitled`인 첫 문서. 알림 수는 `newDoc?.untitled && !newDoc.blank`인 것. `requestClose`는 지금 흐름(정착·flush 뒤 판단)에 갈래 하나만 더한다.
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3f T7: 탭 저장소에 새 문서와 이름 없는 문서 닫기`

---

## Task 8: 화면 잇기

**Files:**
- 고침: `ui/src/App.svelte`, `ui/src/lib/chrome/DocPills.svelte`, `ui/src/lib/chrome/Welcome.svelte`, 해당 컴포넌트 시험
- 고침: `ui/e2e/tabs.spec.ts`(72행 근처: '+' 이름이 `새 문서`로 바뀜 → 그 장면은 `Ctrl+O`나 첫 화면 `문서 열기`로 연다)

**Interfaces:**
- Consumes: T7
- Produces: '+' 알약 aria `새 문서` → `docs.newDoc()`, 첫 화면 `새 문서` 단추(지금 `문서 열기` 옆), 글쇠 `newDoc`, 닫기 카드 세 갈래(이름 정하기 = 지금 다른 곳에 저장 길, 성공하면 닫음), 되살림 알림, 새 문서가 ready가 되면 종이에 초점(첫 문단 처음 = `DOC_START`)

앞 단계(M3a·M3c·M3d·M3e) 뒤의 `App.svelte`·`DocPills.svelte`·`Welcome.svelte` 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.**

```ts
// DocPills.test.ts
it("'+'는 이름 '새 문서'이고 onnew를 부른다", () => {});
// Welcome.test.ts
it('첫 화면에 새 문서와 문서 열기가 둘 다 있다', () => {});
// App 수준(지금 App 시험 자리가 있으면 거기, 없으면 e2e T10에 맡기고 이 단계는 컴포넌트 시험만)
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/chrome`
- [ ] **구현한다.** `onnew={() => void docs.newDoc()}`(지금 `alwaysNew` 동작은 열기 대화 상자에만 남긴다). 글쇠 처리에서 `newDoc` → `docs.newDoc()`. 닫기 카드: `ask.untitled`면 `closeLines(..., {untitled:true, failed: ask.failed})` 글과 `saveLabel`·`discardLabel`, `onsaveas` = 이름 정하기(성공하면 닫기), `ondiscard` = `docs.discard`. `ask.failed`면 `canSaveAs = false`(단추는 `버리기`·`취소`뿐). 브라우저(개발 서버)에서 이름 정하기는 `NEW_DOC_TEXT.browserNoDialog` 알림(e2e는 `devSaveAs`를 쓴다). 새 문서 ready 때 `DocView.focus()`.
- [ ] **통과를 확인한다.** `pnpm -C ui vitest run`, `pnpm -C ui check`, `pnpm -C ui exec playwright test e2e/tabs.spec.ts`
- [ ] **커밋한다.** `M3f T8: 새 문서 알약·첫 화면·글쇠·닫기 카드`

---

## Task 9: `/새문서`·`/열기` 명령

**Files:**
- 고침: `ui/src/lib/chrome/commands.ts`(+시험), 명령 목록 항목(M3d `commandItems`), `App.svelte`의 명령 제출 갈래

**Interfaces:**
- Consumes: T8, M3c `parseCommand`·`BarCommand`, M3d `CommandItem`
- Produces: `BarCommand {kind:'newDoc', format}`·`{kind:'open'}`, 명령 목록 항목 `{ id: 'newDoc', name: '새문서', hint: NEW_DOC_TEXT.commandHint, keys: 'Ctrl+N' }`·`{ id: 'open', name: '열기', hint: NEW_DOC_TEXT.openCommandHint, keys: 'Ctrl+O' }`(맥은 `⌘N`·`⌘O` — M3d 규약의 `keys` 표기를 따른다)

M3c·M3d 명령 틀이 들어간 뒤에 한다. 앞 단계(M3a·M3c·M3d·M3e) 뒤의 모양을 다시 읽고 맞출 것.

- [ ] **실패하는 시험을 쓴다.**

```ts
it('새문서 명령 읽기', () => {
  expect(parseCommand('새문서')).toEqual({ kind: 'newDoc', format: 'hwpx' });
  expect(parseCommand('새문서 hwp')).toEqual({ kind: 'newDoc', format: 'hwp' });
  expect(parseCommand('새문서 hwpx')).toEqual({ kind: 'newDoc', format: 'hwpx' });
  expect(parseCommand('새문서 odt')).toEqual({ kind: 'unknown', name: '새문서 odt' });
  expect(parseCommand('열기')).toEqual({ kind: 'open' });
  expect(parseCommand('열기 무엇')).toEqual({ kind: 'unknown', name: '열기 무엇' });
});
it('명령 목록에 새문서와 열기가 있다', () => { /* commandItems(..)에 id 'newDoc'·'open' 둘 다 */ });
```

- [ ] **실패를 확인한다.** `pnpm -C ui vitest run src/lib/chrome/commands.test.ts`
- [ ] **구현한다.** 제출 갈래에서 `newDoc` → `docs.newDoc(format)`, `open` → 지금 `openDialog()`, 입력 막대 비우기.
- [ ] **통과를 확인한다.** 같은 명령 + `pnpm -C ui check`
- [ ] **커밋한다.** `M3f T9: /새문서·/열기 명령`

---

## Task 10: e2e·한컴 꾸러미·README·기술문서

**Files:**
- 새로: `ui/e2e/newdoc.spec.ts`
- 고침: `ui/e2e/fixtures.ts`(`clean`이 `dev_untitled_reset`도 부름), 같은 `ui/e2e/fixtures.ts`에 `newDocCmd`·`untitledFiles`·`restart` 도우미(e2e 도우미는 지금 이 파일에 모여 있다)
- 새로: `crates/bitgeul-core/examples/m3f_hancom.rs`, `Cargo.toml` `[[example]]`(지금 `m2_hancom` 모양, `required-features = ["testkit"]`이면 그대로)
- 고침: `README.md`, `docs/기술문서.md`

**Interfaces:**
- Consumes: T4, T8 (T9가 들어갔으면 `/새문서` 장면 포함)
- Produces: e2e 장면, 한컴 확인 꾸러미, 문서

- [ ] **e2e 장면을 쓴다.** (hwpx·hwp 둘 다 도는 것은 `for (const f of ['hwpx','hwp'])`)

| 장면 | 확인 |
|---|---|
| '+' 알약으로 새 문서 | 탭 `새 문서 1`, 종이에 초점, 글을 치면 `고치는 중` → `새 문서 · 자동 저장됨`, `untitledFiles()` 1개 |
| Ctrl+N(맥 Meta+N) | 탭 `새 문서 2` |
| Alt+N | 새 탭 하나 더 |
| `/새문서 hwp` (T9 뒤) | 형식 hwp, 파일 `-N.hwp` |
| 글 넣기·문단 나누기·저장·다시 열기 | `inspectFile`로 다시 연 글이 같다(hwpx·hwp) |
| 손대지 않은 새 문서 닫기 | 카드 없음, 탭 사라짐, `untitledFiles()` 변화 없음 |
| 고친 새 문서 닫기 → `취소` | 카드 닫힘, 탭 그대로 |
| 고친 새 문서 닫기 → `버리기` | 탭 사라짐, 파일 사라짐 |
| 고친 새 문서 닫기 → `이름 정하기` | `devSaveAs`(`work/` 아래) → 탭 닫힘, 파일 사라짐, 대상 파일 글 같음 |
| 이름 정하기(닫지 않고, 알약 카드에서) | 탭 이름이 바뀌고 알약은 `저장됨`, 되돌리기 줄 없음 |
| 다시 켜기 흉내 | 두 문서 고침 → `dev_restart` → 새로 고침 → 탭 `새 문서 1`·`새 문서 2`, 알림 `이름을 정하지 않은 문서 2개를 다시 열었습니다.`, 글 같음 |
| 손대지 않은 새 문서는 다시 켜도 흔적 없음 | `dev_restart` 뒤 탭·파일 없음 |
| 첫 화면 `새 문서` | 문서가 없을 때 단추로 만든다 |

- [ ] **한컴 꾸러미.** `cargo run -p bitgeul-core --features testkit --example m3f_hancom -- <내보낼 폴더>`가 `DocManager`로 `doc_new` → (그대로 저장) / (문단 몇 개 넣고 저장)을 hwp·hwpx 각각 만들어 넷을 내고, `볼 것.txt`에 확인할 것을 적는다: ① 경고 없이 열림 ② 종이 A4·여백·글꼴(함초롬바탕)이 한컴 새 문서와 같음(조사 D4-8) ③ 한컴에서 고쳐 저장한 것을 빛글로 다시 열면 열림. 꾸러미에 남의 문서는 넣지 않는다.
- [ ] **README.** 새 문서 만드는 길 넷('+'·첫 화면·Ctrl/Cmd+N·Alt+N, `/새문서`)과 "이름을 정하기 전에도 자동 저장된다"를 한두 줄. 문서 열기는 Ctrl/Cmd+O·끌어다 놓기·`/열기`라고 적는다.
- [ ] **기술문서.** 452~453행을 이 계획대로 고친다(`새 문서 N`, 닫기 갈래 `이름 정하기`·`버리기`·`취소`, `보관함에 두기` 없음). 835행 근처에 이름 없는 자리(`<앱 자료 폴더>/untitled/`, 파일 이름 규칙, 0700 폴더, 게으른 쓰기, 이름 정한 뒤 지움)를 적고, **지우개(제거 프로그램) 단계에서 이 폴더를 다뤄야 한다**고 적는다. 438행 세션 되살리기에 "이번에는 이름 없는 문서만"이라고 적는다.
- [ ] **돌린다.** `pnpm -C ui exec playwright test e2e/newdoc.spec.ts`, 이어 e2e 전체, `cargo test --workspace --all-features`, `pnpm -C ui check`, `pnpm -C ui vitest run`
- [ ] **커밋한다.** `M3f T10: 새 문서 e2e·한컴 꾸러미·문서`

---

## 끝낸 뒤 조율자가 할 것

- 한컴 꾸러미를 사람이 한컴에서 연다(Alt+N·Ctrl+N이 한컴에서 무엇인지도 그때 확인해 README 글쇠 설명을 맞춘다).
- 맥·윈도에서 앱을 껐다 켜 이름 없는 문서가 되살아나는지 손으로 한 번 본다(자료 폴더 위치 확인).

## T1가 정한 것

- **빈 문서 쪽 값**: rhwp 0.9.2 빈 문서(hwp·hwpx 같음)는 가로 59528·세로 84186·위 5668·아래 4252·왼 8504·오른 8504 HU. 계획의 mm를 정수 HU로 반올림한 값과 세로가 3HU(0.01mm), 위 여백이 1HU 어긋난다. `blank_page_is_a4_with_hancom_margins`는 쪽 크기 ±4HU·여백 ±1HU로 견준다(`#[ignore]` 없음). 한컴 새 문서와 같은지는 T10 꾸러미로 사람이 확인.
- **`blank_bytes`의 rhwp 실패 코드**: 규약의 `INTERNAL`은 `ErrorCode`에 없다. 핵심부가 입력 탓이 아닌 rhwp 내보내기 실패에 쓰는 `EDIT_FAILED`(`engine/save.rs:75`, `engine/base.rs:25`·`:29`)로 맞췄다. `ENGINE_PANIC`은 일꾼 패닉에만 쓴다. 단 `EDIT_FAILED` 문구("이 고침을 적용하지 못했습니다…")는 새 문서 만들기 실패에 어색하다 — T2가 `doc_new` 실패를 화면에 보일 때 다시 볼 것.
- `session/untitled.rs` 맨 위 `#![allow(dead_code)]`는 T2·T3가 모든 함수를 쓰면 지운다.
- `parse_file_name`은 ASCII 숫자만 받는다(부호·빈 칸·넘침 거절). 앞자리 0(`01-1.hwpx`)은 받는다 — `file_name`으로 다시 만들면 이름이 달라지므로 T3 되살리기는 **목록이 준 경로**를 그대로 쓴다(이름을 다시 만들지 않는다).
- `untitled::list`는 `fsio::is_plain_file`(= `std::fs::metadata`, 심볼릭 링크를 **따라감**)로 고른다: 폴더는 건너뛰지만 일반 파일을 가리키는 링크는 목록에 든다. 폴더가 0700이라 남이 링크를 둘 수는 없다. T3가 되살릴 때 `symlink_metadata`로 링크를 건너뛸지 정한다. `remove_quietly`는 링크 자체만 지운다(대상을 지우지 않음).
- `untitled::list`는 `untitled` 폴더 바로 아래만 읽고(재귀 없음) 지우는 것은 `.`으로 시작하고 `.bitgeul-`를 담고 `.tmp`로 끝나는 이름뿐이다. `remove_quietly`는 받은 경로를 검사하지 않으므로 부르는 쪽이 `list`나 `UntitledSlot`의 경로만 넘긴다.
- `Entry::summary`의 `new_doc`은 지금 늘 `None`이다. T2가 채운다.
- `ext_of`는 hwp 밖 형식을 모두 `hwpx`로 적는다. 이름 없는 문서는 hwp·hwpx만 만들므로 T2는 `doc_new`에서 형식을 먼저 거른다(`blank_bytes`도 `BAD_ARGS`).
- `next_number`는 열린 번호·파일 번호를 모두 피한 가장 작은 N(선형 탐색, `u32` 끝까지 차면 `u32::MAX`).

## 조율자가 정한 것 (T1 뒤)

- **새 문서 만들기 실패 글**: 핵심부 코드는 `EDIT_FAILED` 그대로 둔다(새 코드 없음). 화면은 `doc_new`가 실패하면 오류 코드와 상관없이 `NEW_DOC_TEXT.createFailed`(`'새 문서를 만들지 못했습니다.'`)를 알림으로 보인다. `EDIT_FAILED`의 기존 문구("이 고침을 적용하지 못했습니다…")는 이 자리에 보이지 않게 한다. 글귀는 **T7**이 `ui/src/lib/chrome/newDocText.ts`에 더하고 `DocsStore.newDoc`의 실패 길에서 쓴다(시험 포함). T5의 가짜 `doc_new`는 실패를 흉내 낼 길을 하나 둔다(T7 시험용).
- **심볼릭 링크**: 이름 없는 폴더의 심볼릭 링크는 따라가지 않는다. **T3**가 `untitled::list`를 `symlink_metadata`로 일반 파일만 고르게 고친다(링크는 목록에서 빼고 지우지 않는다. 시험 포함). `fsio::is_plain_file`은 고치지 않는다(다른 쓰임이 있다).
- **빈 문서 쪽 값 견줌**(정수 HU로 반올림한 기대값, 쪽 크기 ±4HU·여백 ±1HU)은 그대로 둔다.

## T5·T6가 정한 것

- **가짜 메서드**(`ui/src/lib/backend.fake.ts`): `docNew(format: 'hwpx' | 'hwp' = 'hwpx'): Promise<DocSummary>`, `docDiscard(docId): Promise<void>`. 이름 정하기는 기존 `devSaveAs(docId, path)`를 쓴다 — 이름 없는 새 문서만 받고(받은 문서·이름 정한 새 문서는 지금처럼 `NOT_EDITABLE`), 성공하면 이름은 경로 끝, `newDoc.untitled = false`, 저장 상태 `saved`, 번호가 돌아온다. 없는 문서는 `UNKNOWN_DOC`(규약 표의 `DOC_NOT_FOUND`는 `ErrorCode`에 없다 — T3도 `UNKNOWN_DOC`).
- 가짜 번호: 열린 이름 없는 문서 번호와 "남은 파일" 번호(고친 채 닫은 이름 없는 문서)를 모두 피한 가장 작은 수. `blank`는 문단·문단 모양이 처음과 같고 그림·표가 없을 때 참(되돌리기로 돌아오면 다시 참). 손대지 않은 것을 닫으면 남은 파일이 없다. `docRevertOriginal`은 새 문서에 `NO_ORIGINAL`.
- 실패 흉내: `fake.failNextDocNew(code = 'EDIT_FAILED')` — 다음 `docNew` 하나만 그 코드로 실패하고 문서를 만들지 않는다(`rejectNextEdit`·`failNextPicture`와 같은 틀).
- 가짜 `docNew`는 요약을 곧바로 `ready`로 준다. 핵심부는 `opening`을 주고 뒤에 ready가 된다 — **T7은 둘 다 다뤄야 한다.**
- `Backend` 인터페이스·실제 `backend.ts`에는 `docNew`·`docDiscard`가 아직 없다(T7이 더한다). 가짜에는 되살리기(`restore_untitled`·`dev_restart`) 흉내가 없다 — T7·T8이 필요하면 더한다.
- **글**(`ui/src/lib/chrome/saveText.ts`): `pillStatus(s, newDoc?: NewDocInfo | null)` — `newDoc.untitled`이고 `saved`일 때만 `새 문서 · 자동 저장됨`. `cardLines(s, newDoc?)` — `newDoc`이 있으면 `canRevert: false`, 이름 없는 문서는 `canSaveAs: true`와 `saveLabel: '이름 정하기'`(받은 문서·이름 정한 문서에는 `saveLabel` 키가 없다). `closeLines(s, { untitled: true, failed?: boolean })` → `{ title, detail, saveLabel: string | null, discardLabel }`(`failed`면 `saveLabel: null`). 기존 `closeLines(s, timedOut: boolean)`은 그대로(오버로드).
- `CloseCard` props `saveLabel?`(기본 `다른 곳에 저장`)·`discardLabel?`(기본 `저장하지 않고 닫기`). 저장 단추 숨기기는 `canSaveAs = false`.
- **호출하는 쪽이 `newDoc`을 넘겨야 글이 바뀐다**: 지금 `App.svelte`·`DemoApp.svelte`는 `pillStatus(t.status)`·`cardLines(t.status)`·`closeLines(t.status, timedOut)`만 부른다 — T8이 `Doc.newDoc`을 넘기고 닫기 카드에 새 문서 글·단추 글을 잇는다.
- **글쇠**: `KeyAction`에 `{ kind: 'newDoc' }`. Mod+N(Shift·Alt 없음)과 Alt+N(`code === 'KeyN'`, Ctrl·Meta·Shift 없음). 맥 규칙은 M3d 모양 글쇠(`format/shortcuts.ts`의 Option+L·Option+T)와 같다: 맥에서도 Option+N을 켜고, Option이 `key`를 바꾸므로 `code`로만 본다. `isComposing`이면 `keyAction`이 null. `App.svelte`의 조합 중 길은 `altKey` 없이 `keyAction`을 부르고 save·close만 처리하므로 조합 중에는 새 문서가 생기지 않는다(T8이 조합 중 Mod+N을 받으려면 이 길에 더한다).
- `App.svelte`의 `run()`에 임시 줄 `if (typeof a === 'object' && 'kind' in a) return false;`(아무것도 하지 않고 기본 동작도 막지 않음 — 그래서 지금은 브라우저 Ctrl+N·맥 Option+N 죽은 글쇠가 그대로 간다). `{ index }`는 `kind`가 없어 이 줄에 걸리지 않는다. **T8이 이 줄을 새 문서 만들기로 바꾸고 `preventDefault`한다.**

## T2가 정한 것

- **새 필드**(`SaveInner`): `new_doc`(이 앱에서 만듦 — 보관·`archive_info`·`keep_original`·`note_saved`를 건너뛰고 `archive`는 `None`, `original_kept`는 늘 false), `untitled: Option<UntitledSlot>`(이름 없는 자리. `Some`이면 `export_job`이 `check_place`를 건너뛴다), `born_blank`(`doc_new`로 만듦, 되살린 것은 false), `touched`(일꾼 `publish`가 새 문서일 때만 `journal().is_touched()`로 적는다. 고쳤다가 모두 되돌리면 다시 false — `touched_follows_undo_to_blank`). **pristine = `new_doc && born_blank && !touched`**, 요약의 `blank`도 같은 식(`SaveInner::new_doc_info`).
- **`location`은 첫 저장 전 `None`**(계획과 다름: `Location`에 파일 식별자가 필요하다). `save_one`은 `location`이 없고 `untitled`가 있으면 `slot.path`에 새 파일로 쓴다(`expect` 없음 → 그 자리에 무엇이든 있으면 `symlink_metadata`로 보고 `ChangedOnDisk`, 링크를 따라 쓰지 않는다). 첫 저장 뒤 `apply_outcome`(InPlace)이 `slot.path`의 식별자로 `location`을 채우고, 그 뒤 저장은 받은 문서와 같은 지문 확인 길이다. 저장 길(병합→`verify_units`→단계 쓰기→다시 읽기→`verify`→지문→commit)은 새 문서도 모두 지난다.
- **번호**: 파일 번호는 잠금 밖 `untitled::list`, 열린 번호는 `inner` 잠금 아래에서 — 열린 이름 없는 문서 전부 + 닫는 중이지만 아직 쓸 것이 남은(`dirty` 또는 `in_flight > 0`) 문서. 같은 잠금 안에서 `start_with`로 등록한다. `start_with(inner, name, save, source)`는 `start`와 같고 미리 표시를 단 `SaveDoc`을 받는다(T3 되살리기도 쓸 수 있다).
- **(e) 경쟁**: `doc_new` 둘이 동시에 와도 번호는 잠금 안에서 정하고 등록하므로 열린 문서끼리 같은 번호는 없다. 남는 틈: 목록을 읽은 뒤·잠금을 잡기 전에 닫는 중 문서가 첫 파일을 쓰고 끝나면(`finished`) 그 번호를 다시 줄 수 있다 → 이름 `새 문서 N`이 폴더의 파일 번호와 겹친다. 만든 시각(ms)이 다르면 파일은 따로이고, 같으면 새 문서의 첫 저장이 `ChangedOnDisk`로 멈춘다(덮어쓰지 않음). 자료 잃음은 없다.
- **경로 정규화**: slot 경로 = `canonicalize(untitled::ensure_dir)` + 파일 이름. `untitled::list`는 정규화하지 않은 `dir(cfg).join(name)`을 준다 — T3가 열린 문서의 slot과 목록 경로를 견줄 때(되살리기 두 번·지우기) 둘 다 정규화하거나 파일 이름으로 견준다.
- **T3가 할 것**: SaveAs 성공 갈래(`apply_outcome`의 `Dest::SaveAs`)에서 `untitled = None`으로 바꾸고 이름 없는 파일을 잠금 밖에서 지운다(`new_doc`은 true로 둔다 — `original_kept` false·`NO_ORIGINAL` 유지). 이름 없는 문서가 `NeedsLocation(ChangedOnDisk)`에 걸린 뒤의 길(다음 자동 저장도 같은 자리로 다시 시도하는지)도 T3가 정한다.
- `revert_original`은 새 문서면 `save_now`도 하지 않고 바로 `NO_ORIGINAL`.
- `doc_new` 형식 거르기는 `commands.rs`와 `DocManager::new_doc` 둘 다 한다(hwp·hwpx 밖 `BAD_ARGS`). 폴더를 못 만들면 `WRITE_FAILED`, 빈 문서 바이트 실패는 일꾼의 열기 실패(Failed 탭, `EDIT_FAILED`).
- `Entry::summary`가 `SaveDoc`을 잠근다(`inner` 아래 1→3). `untitled.rs`의 `#![allow(dead_code)]`는 아직 남았다(T3).

## T7·T8·T9가 정한 것

- **저장소**(`DocsStore`): 생성자 `new DocsStore(backend, { pollMs?, onNotice? })` — `onNotice`는 새 문서 만들기 실패(`NEW_DOC_TEXT.createFailed`, 오류 코드와 상관없이)와 되살린 수(`restored(n)`)를 알린다(App은 알림 줄 5초). `newDoc(format?)`은 던지지 않는다(실패면 탭을 만들지 않고 현재 탭 그대로). `discard(id)`는 실패하면 던지고 탭을 남긴다(`UNKNOWN_DOC`이면 탭을 치운 뒤 던짐). `saveAs(id)`는 `Promise<boolean>`(취소·브라우저 null이면 false). `DocTab.newDoc`은 요약을 받을 때마다 갱신된다(`blank`가 고칠 때마다 바뀐다). `start()`는 받은 문서(`newDoc === null`) 중 마지막 것, 없으면 첫 이름 없는 문서를 고르고, `untitled && !blank`인 수를 알린다.
- **`requestClose`의 이름 없는 갈래**: 열지 못한(failed) 이름 없는 문서는 곧바로 `{ kind: 'ask', timedOut: false, untitled: true, failed: true }`(`doc_flush`를 부르지 않음). 준비된 이름 없는 문서는 "저장할 곳 필요·문제면 미리 묻기"를 건너뛰고 늘 정착·`doc_flush` 뒤 최신 `blank`로 가른다: 손대지 않았으면 묻지 않고 `doc_close`, 손댔으면(저장됐어도) `{ kind: 'ask', timedOut, untitled: true, failed: false }`. 받은 문서의 `ask`에는 `untitled` 키가 없다. 열지 못한 받은 문서는 전처럼 곧바로 닫힌다(OpenError `닫기`·Esc도 이제 `requestClose`를 거친다).
- **App**: `newDoc(format?)`('+' 알약·첫 화면·Ctrl/Cmd+N·Alt/Option+N·`/새문서`) — 새 탭이 ready가 되고 쪽이 실리면 종이에 한 번 초점(`focusNewId`; 그 사이 다른 탭으로 가거나 탭이 사라지거나 failed면 그만둔다). 조합 중 Mod+N은 조합을 확정(`settle(true)`)하고 만든다. `nameDoc(docId)`는 이름 정하기(알약 저장 카드·닫기 카드): `isTauri()`가 false(브라우저·개발 서버)면 `saveAs`를 부르지 않고 `NEW_DOC_TEXT.browserNoDialog`만 알린다 — e2e의 이름 정하기는 `devSaveAs`로 한다. 닫기 카드에서 이름을 정했으면(true) 그 탭을 닫고, 취소면 카드가 남는다. `버리기` 실패는 카드를 두고 오류를 알린다.
- **시험에서 잡을 이름**: '+' 알약과 첫 화면 단추 둘 다 `getByRole('button', { name: '새 문서', exact: true })`(첫 화면 `문서 열기`는 그대로, '+'는 더 이상 `문서 열기`가 아니다). 닫기 카드 `role="alertdialog"`·id `close-card-<docId>`·단추 `이름 정하기`·`버리기`·`취소`(열지 못한 것은 `버리기`·`취소`뿐). 저장 카드 `section[aria-label="저장 상태"]`·id `save-card-<docId>`, 이름 없는 문서의 저장 단추 `이름 정하기`(브라우저에서도 보인다), 되돌리기 줄 없음. 알림 `p.note[role=status]`. 탭 `role=tab`. 알약 글 `새 문서 · 자동 저장됨`(저장됨일 때만).
- **저장 상태가 문제인 이름 없는 문서**: `pillStatus`·`cardLines`는 `saved` 밖의 상태를 받은 문서와 같은 글(`저장할 곳 필요`·`문제`와 이유)로 보이고, 알약 강조(`needsAttention`)도 같다. 저장 카드에는 `이름 정하기`가 늘 있다. 닫기 카드는 상태와 상관없이 이름 없는 문서 글(`이름을 정하지 않은 문서입니다`)이다.
- **명령**: `/새문서`(인자 없음·`hwpx`·`hwp`, 대소문자 무시)·`/열기`(인자 없음). 다른 인자는 모르는 명령으로 알리기만 한다. 명령 목록 줄 `newDoc`·`open`은 잠긴·보기 전용 문서에서도 켜져 있다. 글쇠 표기는 M3d 규약(`keyLabel`)대로 맥 `Cmd+N`·`Cmd+O`, 그 밖 `Ctrl+N`·`Ctrl+O`. `/열기`는 대화 상자를 취소해도 막대를 비운다. 첫 화면(문서 없음)에는 명령 막대가 없다.
- 끝내기 카드는 핵심부가 준 목록을 그대로 보인다(이름 없는 문서를 화면이 따로 거르지 않는다).
- **T10이 알 것**: 가짜 `setDocNewOpenMs(ms)`(doc_new가 그동안 opening)·`addRestoredUntitled({ error? })`(되살린 이름 없는 문서, `error`면 failed). 새 문서를 실제 핵심부로 만드는 길은 아직 아무도 돌려 보지 않았다(T7~T9는 가짜와 컴포넌트 시험만).

## T3가 정한 것

- **새 것**: `DocManager::discard(id)`(명령 `doc_discard`, 결과 `null`; 없는 문서 `UNKNOWN_DOC`, 이름 없는 문서가 아니면(받은 문서·이름 정한 새 문서) `BAD_ARGS`이고 문서는 그대로), `DocManager::restore_untitled() -> Vec<DocSummary>`, 시험용 `clear_verify_failure_for_test`. 오류 글에 경로는 없다. `close`·`retire`·`save_as`·`at_risk`는 고치지 않았다.
- **pristine 판정은 작업 스레드의 `finish_save`에서** 한다(계획의 "`close`가 잠금 아래에서"와 다름): 닫기 전에 보낸 편집·조합 비우기를 모두 한 뒤 `pristine_untitled()`(= `new_doc && born_blank && !touched && untitled.is_some()`)면 저장을 보내지 않고 지우기 표시(`remove_untitled`)를 단다. 받은 문서는 이 갈래를 타지 않는다.
- **파일을 지우는 자리는 셋**: ① 작업 스레드 `run()` 끝 — `in_flight == 0`을 기다려 `finished`를 적은 뒤 잠금 밖에서(표시가 있을 때, 한 번만: `take_marked_removal`), ② `discard` — 스레드가 이미 끝났으면 관리자가 같은 함수로, ③ `apply_outcome`의 이름 정하기 성공 갈래(저장 스레드, 잠금 밖) — 그리고 ④ `flush_all`(아래). 모두 `untitled::remove_ours`로: **우리 지문**(`location.identity`, 마지막에 쓰거나 되살릴 때 읽은 것)과 지금 파일이 같을 때만 지운다. 지문을 모르면 되살린 문서(`born_blank = false`)일 때만 그 자리의 보통 파일을 지운다(열지 못한 되살린 문서의 `버리기`). 한 번도 쓰지 않은 새 문서·남이 바꿔 둔 파일·링크는 지우지 않는다(로그 한 줄). 기다림 한도가 지나 `in_flight > 0`인 채 끝났으면 지우지 않는다(다음 시작에 되살아난다).
- **`flush_all`**: 손대지 않은 이름 없는 문서에는 저장을 보내지 않는다. 모두 기다린 뒤 `in_flight == 0`이고 여전히 pristine인 문서를 `saved_revision = revision`·`Saved`·`blocked_at` 없음으로 적고 파일을 지우며, 지웠으면 `location`·`expect`를 비운다. 끝내기가 취소되어 다시 고치면 이름 없는 자리에 새 파일로 저장된다(`flush_all_drops_pristine_untitled`). 판정과 지우기 사이에 편집이 들어오면: 그 저장이 먼저 끝나면 지문이 달라 지우지 않고, 지우기가 먼저면 그 저장이 `Missing`으로 멈춰 상태가 문제로 보인다(글은 메모리에 있고 끝내기 목록에 든다) — 끝내기 중이라 드물다.
- **이름 정하기**: 성공이 확정된 `apply_outcome`의 `Saved`+`SaveAs` 갈래에서만, 이름 없는 문서일 때 지울 계획(옛 자리 지문, `restored: false`)을 만들고 `untitled = None`, `location`을 비운 뒤 새 자리 식별자로 채운다(못 읽으면 `location`이 없어 다음 저장이 `NoLocation` → 자리 필요. 옛 이름 없는 파일로 돌아가지 않는다). 받은 문서는 이 갈래를 타지 않는다(조건이 `untitled.is_some()`). 실패 갈래는 전처럼 `prev_state`만 되돌린다 — 파일·`untitled`·이름 그대로. `save_as_hint`는 이름 없는 문서면 `새 문서 N.{확장자}`, 폴더 없음.
- **되살리기**: `untitled::list`(잠금 밖, 링크는 `symlink_metadata`로 빼고 지우지 않음, 남은 `.*.bitgeul-*.tmp` 보통 파일만 지움, 폴더가 없으면 빈 목록) → `(created_ms, n)` 차례 → 열린 문서의 slot과 **파일 이름으로** 견줘 이미 열린 것은 건너뜀(두 번 불러도 한 번, Failed 탭도 열린 것으로 셈) → `Source::Path`, 이름 `새 문서 N`, `new_doc`·`untitled = Some`·`born_blank = false`로 `start_with`. 경로는 목록이 준 파일 이름 그대로(정규화한 폴더 + 이름). `location`·지문은 작업 스레드가 읽은 파일로 채운다. 깨진 파일은 열기 실패(Failed) 탭, 파일 그대로, `버리기`로만 지운다(`doc_close`는 남긴다).
- **`NeedsLocation(ChangedOnDisk)`**: 받은 문서와 같다(새 번호로 옮기지 않는다). 이름 정하기로 풀고, 그때 그 자리의 남의 파일은 지문이 달라 지우지 않는다(`needs_location_untitled_is_fixed_by_save_as_and_file_is_left`).
- **알려진 틈 셋**(자료를 잃지 않는다고 봤다): ① 번호 경쟁으로 다른 파일 둘이 같은 번호면 되살릴 때 같은 이름의 탭 둘(이름만 겹침). ② 손대지 않은 닫는 중 문서가 `finished` 뒤·지우기 전에 되살리기가 같은 파일을 열면 곧 지워져 그 탭의 다음 저장이 `Missing` → 상태 문제(글은 메모리에 있고 끝내기 목록에 든다, 지워진 파일은 빈 문서였다). 실제 앱은 시작 때 한 번만 되살리므로 닫는 중 문서가 없고, `dev_restart`도 join 뒤에 부른다. ③ 이름 정하기 직전에 내보낸 자동 저장 하나가 이름 정하기 뒤 새 자리로 쓰이며 `check_place`를 한 번 건너뛴다(지문 확인은 한다).
- **T4가 알 것**: 시작 때 `open_paths(인자)` 다음 `restore_untitled()`를 **한 번** 부른다(두 번째 실행이 넘긴 경로를 열 때는 부르지 않는다). `dev_restart` = `flush_all` → 모든 문서 `close` → `join_closed_for_test()` → `restore_untitled()`(시험 `Env::restart`와 같은 차례). `dev_untitled_reset` = 이름 없는 문서마다 `discard` → join → 폴더 파일 지우기, `summary.new_doc`의 `untitled`로 가린다. 끝내기는 지금 `flush_all` → `at_risk` 그대로(손대지 않은 이름 없는 문서는 `Saved`라 빠지고, 고쳐 저장된 것도 빠진다).

## T4가 정한 것

- **개발 명령 셋**(testkit 빌드에만, 개발 서버 `POST /cmd/<이름>`, 인자 `{}`, 픽스처 폴더가 없으면 `FORBIDDEN`):
  - `dev_restart` → 되살린 `DocSummary[]`. 차례: `flush_all`(30초, 넘으면 `WRITE_FAILED`) → 모든 문서 `close` → join → `restore_untitled()`. 받은 문서와 손대지 않은 새 문서는 사라지고 고친 이름 없는 문서만 남는다. 요약은 여는 중(`opening`)일 수 있으니 `doc_list`를 다시 읽는다.
  - `dev_untitled_files` → `[{ fileName, file: { size, sha256, pageCount, paragraphs } }]`. 이름 모양은 `{만든 ms}-{번호}.hwpx|hwp`, 차례는 `(만든 ms, 번호)`. 경로는 담지 않는다. 링크는 빠지고, 읽지 못하는 파일이 하나라도 있으면 명령 전체가 오류다.
  - `dev_untitled_reset` → `null`. 이름 없는 문서(`newDoc.untitled`)마다 `discard`한 뒤 join하고, 이름 없는 폴더 바로 안의 보통 파일만 지운다. 하위 폴더와 링크는 그대로 두고, 받은 문서와 이름 정한 새 문서도 그대로다.
- **자료 폴더 격리**: 개발 서버의 자료 폴더는 `BITGEUL_DATA_DIR`이다. 없으면 `<임시>/bitgeul-dev-data-<pid>`라 실행끼리 섞이지 않는다. e2e는 `<픽스처>/data`를 쓰고, 이름 없는 폴더는 그 아래 `untitled/`다. 서버가 뜰 때 한 번 되살리므로 **e2e는 시작할 때 `dev_untitled_reset`을 한 번 부른다**(앞 실행이 남긴 이름 없는 문서가 탭으로 나온다).
- **시작 차례**: Tauri 셋업의 `startup_docs`는 실행 인자 문서를 먼저 열고, 그다음 `restore_untitled()`를 한 번 부른다. 합친 목록은 `DOCS_ADDED`로 알린다. single-instance의 두 번째 실행 넘김은 `open_paths`만 쓰고 되살리지 않는다. 개발 서버는 `make_core`에서 코어를 만든 직후 되살린다.
- **화면이 받는 길**: 셋업은 화면이 뜨기 전에 돌아서, `DOCS_ADDED`는 보통 받는 쪽이 없다. 화면은 `DocsStore.start()`에서 사건을 먼저 구독하고 `doc_list`로 목록을 가져온다. `add`가 `docId`로 겹침을 걸러 사건과 목록이 둘 다 와도 탭은 하나다. 현재 탭과 "되살림 n개" 알림은 `doc_list` 목록으로 정한다.
- `exit.rs`는 주석만 바꿨다. `config_for_dev()`(`session/mod.rs`)는 testkit 전용이다.
