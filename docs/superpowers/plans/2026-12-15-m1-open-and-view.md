# 빛글 M1 "열어서 본다" 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** hwp·hwpx 공문을 창·끌어다 놓기·파일 연결로 열어, 원본 조판 그대로 여러 쪽을 세로로 이어 보고(필요한 쪽만 그림), 확대·축소하고, 여러 문서를 문서 알약 탭으로 오가며, 열지 못하면 이유를 알려 주는 앱을 우분투 `.deb`와 맥 빌드로 낸다.

**Architecture:** Rust 핵심부(`bitgeul-core`)가 rhwp 0.9.2를 감싼 `DocEngine`을 문서마다 전용 작업 스레드에 두고, 문서 관리자(`DocManager`)가 열기·상태·쪽 그림을 맡는다. 화면부와는 지금처럼 `dispatch(이름, JSON 인자)` 한 곳으로만 말한다(Tauri는 비동기 `cmd`, 브라우저 시험은 개발 서버 HTTP). 쪽 그림은 M1에서 rhwp의 SVG를 쓰고, 화면부가 정화한 뒤 DOM에 넣는다. 파일 경로는 화면부에서 오지 않는다(창·끌어 놓기·실행 인자는 Rust 쪽에서 받는다).

**Tech Stack:** Rust 2021, rhwp `=0.9.2`(default-features=false), Tauri 2(+ dialog, single-instance 플러그인), Svelte 5(룬), TypeScript 5.9, Vite 8, Vitest(+jsdom), Playwright, xvfb.

**Spec:** `docs/PRD.md`(무엇을), `docs/기술문서.md`(어떻게. 일부 문장은 낡음), `docs/dev/rhwp-확인.md`(**기술 문서와 다르면 이 파일이 이긴다**), 시안 `/home/user/시안/penpot-aurora-*.png`, `penpot-hologram-*.png`.

## 계획을 쓰며 새로 확인한 사실 (2026-12-15, 이 기계에서 rhwp 0.9.2를 직접 돌림)

작업자는 이 표를 사실로 써도 된다. 실험 코드는 스크래치 폴더에만 있고 저장소에는 없다(`/tmp/claude-0/s/433736734340/scratchpad/plan/svgscan/src/bin/{probe,probe2}.rs`, `src/main.rs`).

| 확인한 것 | 결과 |
|---|---|
| 열기 진행·취소 API | **없다.** `open_with_progress`는 PDF 가져오기 전용(`document_core/pdf_import_session.rs`, `wasm_api/pdf_request.rs`)이다. `DocumentCore::from_bytes`는 쪽 나눔까지 한 번에 끝내고 돌아온다. 진행은 "읽는 중/조판 중" 단계와 경과 시간만 보일 수 있고, 취소는 결과를 버리는 것뿐이다(스레드는 rhwp가 돌아올 때까지 돈다). |
| 오류 종류 | `HwpError::InvalidFile(String)`로 문자열이 된다. 구분은 `rhwp::parser::detect_format(&[u8]) -> FileFormat`(공개, 변형 `Hwp, Hwpx, Hwp3, Hml, Pdf, DrmProtected, Empty, Unknown`)과 메시지 안의 고정 문구로 한다. 실제 메시지: 암호 문서 `"…비밀번호가 필요한 암호 문서입니다…"`, 빈 파일 `"…오류코드: EMPTY_FILE…"`, 모르는 형식 `"…오류코드: UNSUPPORTED_FILE_FORMAT…"`, DRM `"…오류코드: DRM_PROTECTED…"`, 배포용 HWPX `"…HWPX_DISTRIBUTION_UNSUPPORTED…"`(`rhwp::parser::HWPX_DISTRIBUTION_CODE`), 잘린 hwp `"…헤더 오류: FileHeader 크기 부족…"`(panic 없음). ZIP 머리만 있는 쓰레기는 `Unknown`. |
| 배포용 HWP5 | rhwp가 연다(ViewText 복호화). `doc.document().header.distribution: bool`로 알 수 있다. 배포용 HWPX만 못 연다. |
| 시험용 문서 만들기 | rhwp만으로 된다: `DocumentCore::new_empty()` → `create_blank_document_native()` → `insert_text_native(0, 0, 0, 글)` / `split_paragraph_native(0, 0, 0, None)` / `insert_page_break_native(0, 0, 0)` → `export_hwp_native()`(15,360B), `export_hwpx_native()`(7,987B). 30문단에 쪽 나눔 3번이면 4쪽이고 다시 열어도 4쪽이다. 암호 문서도 `export_hwpx_native_with_password(b"1234")`로 만들어지고, 그냥 열면 암호 오류, `from_bytes_with_password`로 열면 1쪽이다. **그래서 저장소에 남의 표본 파일을 넣지 않아도 된다.** |
| 쪽 캐시 비우기 | rhwp에 공개된 "캐시만 비우기"가 없다(`invalidate_page_tree_cache`는 `pub(crate)`, `NativeDocumentSession::clear_caches`는 Skia 기능에서만 뭔가 한다). 우회: `set_print_bmp_full_color(true)` 뒤 `(false)`가 전체 캐시 무효화를 부른다(공개 함수, 57ms). 383쪽 문서(`2025 행정업무운영 편람(최종).hwp`, 열기 480ms)에서 전 쪽 SVG 뒤 RSS +708MB → 우회 + `libc::malloc_trim(0)` 뒤 **686MB가 돌아왔다.** 우회 뒤 같은 쪽 SVG는 바이트까지 같고 다시 그리는 데 48ms다. `malloc_trim` 없이 우회만 하면 RSS는 그대로지만 다시 전 쪽을 그려도 늘지 않는다(할당기가 재사용). 맥에서의 반환은 확인하지 못했다. |
| 쪽 정보 | `get_page_info_native(쪽) -> Result<String>` JSON 필드: `pageIndex, pageNumber, width, height, sectionIndex, printSize{width,height}, margin*, headerArea, footerArea, bodyLeft, bodyRight, columns[]`. px@96dpi. A4가 아닌 쪽(740.8×1005.4)도 실제로 있다. |
| 진단 출력 | rhwp가 조판 중 `LAYOUT_TABLE_OVERLAP: page=…`, `LAYOUT_OVERFLOW: …`를 **표준 출력**에, `CONVERGENCE: …`를 표준 오류에 찍는다. 위치 숫자만 있고 문서 글은 없다. 또 `RHWP_*` 환경 변수 30여 개(`RHWP_USE_PAGINATOR`, `RHWP_RAZOR`, `RHWP_EXP_BODY_FRESH` 등)가 조판을 바꾼다. |
| ureq(HTTP) | 라이브러리 안에서 `ureq`를 부르는 곳은 `renderer/native_webfonts.rs` 하나이고, 그 `prepare()`를 부르는 곳은 CLI(`src/cli/outputs/mod.rs`)뿐이다. 열기·쪽 그리기·PDF 길에서는 부르지 않는다(소스 읽기). `std::net`·`reqwest`는 없다. 외부 프로세스 실행은 `mcp_serve.rs` 하나(우리가 안 씀). 실제 실행에서 connect가 0건인지는 T13에서 strace로 증명한다. |
| SVG 안의 글꼴 | 대체 목록이 고정 문자열이다(`renderer/font_fallback.rs`). 명조: `'Haansoft Batang','Batang','바탕','Nanum Myeongjo','AppleMyungjo','Noto Serif KR','Noto Serif CJK KR','HCR Batang','함초롬바탕',…,serif`. 고딕: `'Malgun Gothic','맑은 고딕','Apple SD Gothic Neo','HCR Dotum','함초롬돋움','Noto Sans KR ExtraLight','Noto Sans KR','Noto Sans CJK KR','Pretendard',…,sans-serif`. 즉 우리가 `@font-face`로 이 이름 중 하나를 공급하면 SVG를 고치지 않아도 그 글꼴이 쓰인다. |
| SVG 안의 위험 요소 | 표본 3,949쪽에서 스크립트·`foreignObject`·링크·바깥 주소 0건. `<image>`의 href는 모두 data URL(svg+xml 5건 포함). `<style>`+`@font-face`가 1쪽. 쪽 SVG 최대 24.6MB. 자세히는 부록 A. 표본에 없었다고 앞으로 안 나온다는 뜻은 아니므로 정화는 그대로 한다. |
| Tauri 명령 스레드 | Tauri 2에서 `async`가 아닌 `#[tauri::command] fn`은 **주 스레드에서 돈다**(공식 문서). 지금의 `cmd`는 동기라 긴 일을 하면 창이 멈춘다. |
| 작업 스레드 스택 | `std::thread::spawn` 기본 스택은 2MiB다. rhwp는 표 안 표 같은 깊은 구조를 재귀로 연다. 스택 넘침은 `catch_unwind`로 못 잡고 앱 전체가 죽는다. 작업 스레드는 큰 스택으로 만든다(T5). |
| 표본 사용 조건 | rhwp 저장소는 MIT지만 `samples/`(공문·시험지·보고서 1,023개 항목, 하위 폴더 포함 hwp·hwpx 2,171개)에는 출처·사용 조건 표기가 없다. **저장소에 넣지 않는다.** 환경 변수 `BITGEUL_CORPUS_DIR`로 바깥 폴더를 가리켜 돌린다. |

SVG 표본 훑기(표본 전체, 문서마다 앞 3쪽)와 요소·속성·글꼴 분포는 "부록 A"에 있다.

## Global Constraints

- 문서 엔진: `rhwp = { version = "=0.9.2", default-features = false }`. 기능 플래그를 켜지 않는다(Skia는 M3에서 정한다). MSRV 1.93.1.
- 플랫폼: 우분투 24.04(x86_64, WebKitGTK 4.1)와 macOS(CI `macos-latest`). Windows는 대상이 아니다.
- 이름: 앱 이름 "빛글", 식별자 `kr.bitgeul.editor`, 크레이트 `bitgeul-core`·`bitgeul-devserver`·`bitgeul`(src-tauri). 바꾸지 않는다.
- 글: 화면에 보이는 모든 글과 오류 문구는 한국어. 코드 이름은 영어. 오류 문구는 "명령 규약" 절의 표를 그대로 쓴다.
- 네트워크: M1 앱은 어떤 경우에도 밖으로 연결하지 않는다. 화면부 CSP는 "보안" 절의 값을 그대로 쓴다. 원격 글꼴·스크립트·그림 금지.
- 파일 경로: 배포 앱에서 화면부가 경로를 핵심부로 보내는 명령은 없다. `doc_open_path`는 개발 서버에서만, `BITGEUL_FIXTURE_DIR` 안의 파일만 연다.
- 표본: 남의 문서를 저장소에 넣지 않는다. 시험 문서는 `bitgeul-core`의 `testkit`이 rhwp로 만든다.
- 성능 기준(PRD): 10쪽 문서 첫 쪽 2초 안, 100쪽 문서 첫 쪽 2초·전체 5초, 10쪽 문서 하나 연 상태 300MB 이하, 문서 하나 더 열 때 평균 +30MB 이하(M1에서는 재기만 하고 실패로 막지 않는다. T17에서 보고).
- 가벼움: 새 런타임 의존을 늘리지 않는다. 화면부 새 런타임 패키지는 `@tauri-apps/plugin-dialog`뿐(개발 의존은 vitest, jsdom, @playwright/test 허용).
- M1에 넣지 않는 것: 편집, 저장, 자동 저장, 마크다운, 인쇄·PDF, AI, 녹음, ODT, 두 쪽·모두 보기, 암호 입력, 세션 복원, 기본 앱 지정.
- 커밋: 같은 작업 폴더에서 여러 작업자가 동시에 일하므로 **작업자는 `git add`·`git commit`을 하지 않는다.** 작업이 끝나면 조율자가 그 작업의 파일만 골라 커밋한다(각 작업의 "커밋" 단계는 조율자 몫으로 읽는다). 따로 만든 작업 폴더(worktree)를 받은 작업자만 자기 가지에 커밋한다. 작업자는 자기 작업의 Files 목록 밖 파일을 고치지 않는다.

## Review Focus

1. **아주 느린 문서(132초)를 여는 중에 닫기·다른 문서 열기·앱 종료** — 창이 멈추지 않고, 닫은 탭은 바로 사라지며, 다른 문서는 계속 열리고 그려져야 한다. → T5 `cancel_while_opening_frees_slot`, T8 `slow_open_does_not_block_other_commands`.
2. **수백 쪽 문서를 끝까지 빠르게 넘기기** — 메모리가 쪽 수에 비례해 늘지 않아야 한다(383쪽 전 쪽 그리면 +708MB가 실측). → T5 `cache_trim_keeps_rss_bounded`(리눅스 전용), T9 `renderQueue` 시험.
3. **악의적이거나 망가진 문서** — 잘린 파일, 0바이트, 확장자만 hwp인 zip, DRM, 암호, 깊은 재귀, SVG에 스크립트·바깥 주소가 섞인 경우. 앱은 살아 있고, 다른 탭은 영향이 없고, 바깥으로 아무것도 나가지 않아야 한다. → T1 오류 분류 시험, T5 `panic_in_job_marks_only_that_doc_failed`, T7 정화 시험, T13 strace.
4. **같은 파일을 두 번 열기(심볼릭 링크·다른 경로 표기 포함)와 열기 직후 앱 시작 전 실행 인자** — 새 탭 없이 기존 탭으로 가야 하고, 화면이 뜨기 전에 온 열기 요청도 빠지지 않아야 한다. → T5 `same_file_via_symlink_returns_existing`, T10 `startup_args_are_listed_by_doc_list`.
5. **A4가 아닌 쪽·가로 쪽이 섞인 문서와 아주 작은 창** — 쪽 상자가 겹치거나 가로 스크롤이 망가지지 않고, 쪽 번호가 맞아야 한다. → T6 `mixed_page_sizes_center_and_stack`, T15 `mixed sizes` 장면.

---

## 그리기 길 판단: M1은 SVG

- **고른 것:** `render_page_svg_native(쪽) -> String`을 그대로 쓴다. 화면부는 문자열을 `DOMParser`로 SVG 문서로 만들고 허용 목록으로 정화한 뒤 쪽 상자에 붙인다.
- **근거:** (1) rhwp의 SVG는 "production SVG entry"로, 내부에서 `PageLayerTree`를 만든 뒤 SVG 백엔드로 재생한다(`render_page_svg_native` 주석). 그리기 판단이 LayerTree 길과 같다. (2) LayerTree는 `serde::Serialize`가 아니라 바이너리 인코더와 화면부 Canvas 그리기기를 우리가 둘 다 새로 만들어야 한다(rhwp-확인 3절). M1 일정에 두 덩어리가 더 붙는다. (3) SVG는 웹뷰가 벡터로 확대해 확대·축소가 공짜이고, `<text>`라 화면 낭독기가 글을 읽을 수 있으며, `@font-face`로 공급한 글꼴을 그대로 쓴다. (4) 쪽당 크기·시간은 rhwp-확인 3절에서 재었다(쪽당 2~10ms).
- **치르는 값:** DOM 노드가 많다(쪽마다 `<text>` 수백 개). 그래서 쪽 가상화(T9)가 필수다. 정화가 필요하다(T7).
- **LayerTree로 갈 때:** M2 편집에서 커서·선택은 핵심부의 `hit_test`/`caret_rect` 결과를 덧그림 층에 그리므로 SVG로도 된다. 화면 넘기기 60장/초를 못 지키면 그때 LayerTree→Canvas로 바꾼다(M2 착수 전 T17 측정으로 판정).
- `<img src="blob:…svg">`로 넣는 방법은 쓰지 않는다. SVG를 그림으로 넣으면 앱이 `@font-face`로 실은 글꼴을 쓰지 못한다(그림 문서는 바깥 자원을 못 읽는다).

## 명령 규약 (동시에 일하는 작업자는 이 절만 보고 맞춘다)

### 구조

- 한 곳 구조를 **유지**한다. 이유: Tauri와 개발 서버가 같은 명령을 공짜로 갖고, Playwright 시험이 앱과 같은 길을 탄다. 바꾸는 것은 셋이다.
  1. 핵심부 상태를 받는다: `pub fn dispatch(core: &Core, name: &str, args: serde_json::Value) -> Result<serde_json::Value, CmdError>` (`crates/bitgeul-core/src/commands.rs`).
  2. 오류는 문자열이 아니라 `CmdError { code, message }`다.
  3. Tauri의 `cmd`는 `async`이고 안에서 `tauri::async_runtime::spawn_blocking`으로 `dispatch`를 부른다(주 스레드를 막지 않게).
- 바이너리 응답과 채널은 M1에서 쓰지 않는다. SVG는 JSON 문자열로 충분하다(부록 A의 크기 참고). 열기 진행은 화면부가 `doc_status`를 100ms마다 묻는다(개발 서버에서도 같은 길).
- 핵심부에서 화면부로 먼저 알리는 것은 Tauri 이벤트 하나뿐이다: `bitgeul://docs-added`(창·끌어 놓기·실행 인자·두 번째 실행·macOS Opened로 문서가 생겼을 때). 화면부는 시작할 때 `doc_list`를 한 번 불러 이벤트 전에 생긴 문서도 받는다.

### 명령 표 (`dispatch` 안, Tauri와 개발 서버 공통)

| 이름 | 인자 | 결과 | 오류 code |
|---|---|---|---|
| `app_info` | `null` | `AppInfo` | — |
| `doc_list` | `null` | `DocSummary[]` (연 순서) | — |
| `doc_status` | `{ docId }` | `DocSummary` | `UNKNOWN_DOC` |
| `doc_pages` | `{ docId }` | `PagesInfo` | `UNKNOWN_DOC`, `NOT_READY` |
| `page_svg` | `{ docId, page }` (page는 0부터) | `PageSvg` | `UNKNOWN_DOC`, `NOT_READY`, `PAGE_OUT_OF_RANGE`, `RENDER_FAILED`, `ENGINE_PANIC` |
| `doc_close` | `{ docId }` | `null` (여는 중이면 취소) | `UNKNOWN_DOC` |
| `doc_open_path` | `{ path }` (`BITGEUL_FIXTURE_DIR` 기준 상대 경로) | `DocSummary` | `FORBIDDEN`(배포 앱 또는 폴더 밖), 그 밖은 열기 오류와 같음(단 열기 오류는 보통 `DocSummary.status.error`로 온다) |

Tauri 전용 명령(`src-tauri/src/open.rs`, `dispatch` 밖): `open_dialog` 인자 없음 → `DocSummary[]`(취소하면 `[]`).

알 수 없는 이름은 `UNKNOWN_COMMAND`, 인자 모양이 틀리면 `BAD_ARGS`.

### Rust 타입 (`crates/bitgeul-core/src/protocol.rs`, 모두 `#[serde(rename_all = "camelCase")]`)

```rust
pub type DocId = String; // "d1", "d2", … 실행마다 1부터

pub struct AppInfo { pub name: String, pub version: String }

pub struct DocSummary {
    pub doc_id: DocId,
    pub name: String,            // 파일 이름만. 경로는 화면부로 보내지 않는다
    pub format: Option<DocFormat>, // 열기 전·실패 시 None일 수 있다
    pub status: DocStatus,
    pub existing: bool,          // 이미 열린 같은 파일이라 새로 만들지 않았으면 true
}

#[serde(rename_all = "lowercase")]
pub enum DocFormat { Hwp, Hwpx, Hwp3, Hml }

#[serde(tag = "state", rename_all = "camelCase")]
pub enum DocStatus {
    Opening { elapsed_ms: u64, stage: OpenStage },
    Ready { page_count: u32 },
    Failed { error: CmdError },
}

#[serde(rename_all = "camelCase")]
pub enum OpenStage { Queued, Reading, Layout }

pub struct PageBox { pub index: u32, pub width: f32, pub height: f32, pub page_number: u32 } // px@96dpi
pub struct PagesInfo { pub doc_id: DocId, pub page_count: u32, pub pages: Vec<PageBox> }
pub struct PageSvg { pub doc_id: DocId, pub page: u32, pub rev: u64, pub svg: String } // M1의 rev는 늘 0

pub struct CmdError { pub code: ErrorCode, pub message: String }

#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    // 열기
    NotFound, ReadFailed, TooLarge, EmptyFile, UnsupportedFormat, Encrypted,
    DrmProtected, Distribution, Corrupt,
    // 실행 중
    EnginePanic, RenderFailed, PageOutOfRange, UnknownDoc, NotReady, EngineGone,
    // 규약
    BadArgs, UnknownCommand, Forbidden,
}
```

### 오류 문구 (사용자에게 보이는 그대로. `CmdError::new(code)`가 이 표에서 고른다)

| code | message |
|---|---|
| `NOT_FOUND` | 파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다. |
| `READ_FAILED` | 파일을 읽을 수 없습니다. 읽기 권한을 확인해 주세요. |
| `TOO_LARGE` | 파일이 너무 커서 열 수 없습니다(256MB 초과). |
| `EMPTY_FILE` | 빈 파일입니다. 내용이 없어 열 수 없습니다. |
| `UNSUPPORTED_FORMAT` | 빛글이 아직 열 수 없는 형식입니다. 지금은 hwp와 hwpx 문서를 엽니다. |
| `ENCRYPTED` | 암호가 걸린 문서입니다. 암호를 넣어 여는 기능은 다음 판에 들어갑니다. |
| `DRM_PROTECTED` | 보안 프로그램(DRM)으로 잠긴 문서라 열 수 없습니다. 보낸 곳에 잠금을 푼 파일을 부탁해 주세요. |
| `DISTRIBUTION` | 배포용으로 저장된 문서라 열 수 없습니다. 보낸 곳에 일반 문서로 다시 부탁해 주세요. |
| `CORRUPT` | 문서가 손상되어 열 수 없습니다. |
| `ENGINE_PANIC` | 이 문서를 처리하다 문제가 생겼습니다. 다른 문서는 영향이 없습니다. |
| `RENDER_FAILED` | 이 쪽을 그리지 못했습니다. |
| `PAGE_OUT_OF_RANGE` | 없는 쪽입니다. |
| `UNKNOWN_DOC` | 이미 닫힌 문서입니다. |
| `NOT_READY` | 문서를 아직 여는 중입니다. |
| `ENGINE_GONE` | 문서 처리기가 멈췄습니다. 문서를 닫았다가 다시 열어 주세요. |
| `BAD_ARGS` / `UNKNOWN_COMMAND` / `FORBIDDEN` | 내부 오류입니다(코드: {code}). |

### 전송 모양

- Tauri: `invoke('cmd', { name, args })`. 성공은 결과 JSON, 실패는 `CmdError` 객체로 거절된다.
- 개발 서버: `POST /cmd/<name>`, 본문 JSON 인자. 성공 200 + 결과, 실패 400 + `{"error": CmdError}`.
- 화면부는 두 실패를 `BackendError extends Error { code: ErrorCode }`로 똑같이 만든다.

### TypeScript 타입 (`ui/src/lib/protocol.ts`, Rust와 한 글자도 다르지 않게)

```ts
export type DocId = string;
export type DocFormat = 'hwp' | 'hwpx' | 'hwp3' | 'hml';
export type OpenStage = 'queued' | 'reading' | 'layout';
export type ErrorCode =
  | 'NOT_FOUND' | 'READ_FAILED' | 'TOO_LARGE' | 'EMPTY_FILE' | 'UNSUPPORTED_FORMAT' | 'ENCRYPTED'
  | 'DRM_PROTECTED' | 'DISTRIBUTION' | 'CORRUPT'
  | 'ENGINE_PANIC' | 'RENDER_FAILED' | 'PAGE_OUT_OF_RANGE' | 'UNKNOWN_DOC' | 'NOT_READY' | 'ENGINE_GONE'
  | 'BAD_ARGS' | 'UNKNOWN_COMMAND' | 'FORBIDDEN';
export interface CmdError { code: ErrorCode; message: string }
export interface AppInfo { name: string; version: string }
export type DocStatus =
  | { state: 'opening'; elapsedMs: number; stage: OpenStage }
  | { state: 'ready'; pageCount: number }
  | { state: 'failed'; error: CmdError };
export interface DocSummary { docId: DocId; name: string; format: DocFormat | null; status: DocStatus; existing: boolean }
export interface PageBox { index: number; width: number; height: number; pageNumber: number }
export interface PagesInfo { docId: DocId; pageCount: number; pages: PageBox[] }
export interface PageSvg { docId: DocId; page: number; rev: number; svg: string }

export interface Backend {
  appInfo(): Promise<AppInfo>;
  docList(): Promise<DocSummary[]>;
  docStatus(docId: DocId): Promise<DocSummary>;
  docPages(docId: DocId): Promise<PagesInfo>;
  pageSvg(docId: DocId, page: number): Promise<PageSvg>;
  docClose(docId: DocId): Promise<void>;
  openDialog(): Promise<DocSummary[]>;          // 브라우저에서는 [] 
  devOpenPath(path: string): Promise<DocSummary>; // Tauri에서는 FORBIDDEN
  onDocsAdded(cb: (docs: DocSummary[]) => void): () => void; // 브라우저에서는 아무 일도 안 하는 해제 함수
}
```

이름 대응: `appInfo`↔`app_info`, `docList`↔`doc_list`, `docStatus`↔`doc_status`, `docPages`↔`doc_pages`, `pageSvg`↔`page_svg`, `docClose`↔`doc_close`, `devOpenPath`↔`doc_open_path`, `openDialog`↔Tauri `open_dialog`, `onDocsAdded`↔이벤트 `bitgeul://docs-added`(payload `DocSummary[]`).

규약을 지키는지 확인하는 장치: T8의 `tests/contract.rs`가 각 타입의 대표 값을 JSON으로 만들어 `crates/bitgeul-core/tests/contract/*.json`과 비교하고, T2의 `protocol.test.ts`가 같은 JSON 파일들을 읽어 TS 타입 가드로 통과시킨다. 둘 중 하나라도 어긋나면 시험이 깨진다.

## 보안과 개인정보 (M1 범위)

- **CSP**(`src-tauri/tauri.conf.json` `app.security.csp`, T4):
  `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'`
  `style-src 'unsafe-inline'`은 Svelte의 `style=` 속성과 rhwp SVG의 `style` 속성 때문에 둔다. 스크립트는 `'self'`만. Tauri는 자기 스크립트에 해시를 붙인다(공식 문서).
- **권한**: `src-tauri/capabilities/default.json`에 `core:default`와 M1에 필요한 것만(`dialog:allow-open`은 Rust에서 부르므로 화면부 권한이 필요 없을 수 있다. T10에서 확인하고 최소로 둔다). fs·shell·http 플러그인을 넣지 않는다.
- **경로**: 화면부는 경로를 보내지 못한다. 파일은 Rust가 받은 경로만 연다(대화 상자, 끌어 놓기 `WindowEvent::DragDrop`, 실행 인자, single-instance 콜백, macOS `RunEvent::Opened`). 읽기 전에 `canonicalize`하고, 보통 파일인지·크기 256MiB 이하인지 본다. 같은 파일은 (장치, inode)로 가린다.
- **개발 서버**: 개발 전용. `127.0.0.1`에서만 듣고, `Host` 머리가 `127.0.0.1:<포트>`나 `localhost:<포트>`가 아니면 403, `Origin`이 있으면 localhost·127.0.0.1만 CORS 허용(지금 코드), 요청마다 스레드. `doc_open_path`는 `BITGEUL_FIXTURE_DIR`이 설정됐을 때만, 그 폴더 안(정규화 뒤 접두 비교)만.
- **네트워크**: rhwp가 끌어오는 `ureq`는 빌드에서 뺄 수 없다(rhwp의 비-wasm 필수 의존). 대신 (1) `clippy.toml`의 `disallowed-methods`/`disallowed-types`로 우리 코드가 `rhwp::renderer::native_webfonts::prepare`와 `ureq::*`를 부르지 못하게 하고, (2) 표본 열기·그리기를 `strace -f -e trace=connect`로 돌려 AF_INET/AF_INET6 connect 0건을 CI에서 증명한다(T13). (3) 화면부는 CSP가 막는다.
- **환경 변수 위생**: 앱·개발 서버 시작 때 스레드를 만들기 전에 이름이 `RHWP_`로 시작하는 환경 변수를 모두 지운다(조판이 사용자 환경에 따라 바뀌지 않게). `bitgeul_core::env::scrub_rhwp_env()`.
- **진단 출력**: rhwp가 표준 출력에 찍는 `LAYOUT_*` 줄에는 문서 글이 없다. M1에서는 그대로 둔다(배포 앱은 터미널이 없다).
- **패닉**: 작업 하나를 `catch_unwind`로 감싼다. 릴리스 프로필에 `panic = "abort"`를 넣지 않는다.

---

## 파일 구조

```
crates/bitgeul-core/
  Cargo.toml                 rhwp, libc(리눅스 malloc_trim), [features] testkit
  src/lib.rs                 pub mod engine, session, fsio, protocol, commands, env, testkit(cfg)
  src/engine/mod.rs          DocEngine: rhwp DocumentCore를 감싼 단일 스레드 객체
  src/engine/error.rs        rhwp 오류 → ErrorCode 분류
  src/engine/pages.rs        get_page_info_native JSON → PageBox
  src/engine/cache.rs        SvgCache(LRU) + RhwpCacheBudget(우회 비우기 + malloc_trim)
  src/testkit.rs             rhwp로 시험 문서 만들기 (feature "testkit", dev 의존에서 켬)
  src/fsio.rs                경로 정규화·크기 한도·파일 식별자
  src/session/mod.rs         DocManager
  src/session/worker.rs      DocWorker: 문서당 스레드, Job 채널, catch_unwind
  src/session/gate.rs        OpenGate: 동시에 여는 수 제한(세마포어)
  src/protocol.rs            위 규약 타입 + CmdError::new
  src/commands.rs            dispatch + Core
  src/env.rs                 scrub_rhwp_env
  tests/engine_open.rs  tests/session.rs  tests/commands.rs  tests/contract.rs  tests/contract/*.json
  tests/corpus.rs            #[ignore], BITGEUL_CORPUS_DIR
  examples/make_fixtures.rs  examples/corpus.rs  examples/perf.rs
crates/bitgeul-devserver/src/main.rs   Core 공유, 스레드, Host 검사, 픽스처 폴더
src-tauri/
  Cargo.toml                 + tauri-plugin-dialog, tauri-plugin-single-instance
  src/lib.rs                 async cmd, 플러그인, 창 이벤트, RunEvent::Opened
  src/open.rs                open_dialog, open_paths_from_native(), 이벤트 내보내기
  capabilities/default.json
  tauri.conf.json            CSP, bundle(deb, app/dmg), fileAssociations(hwp, hwpx)
ui/
  package.json  vitest.config.ts  playwright.config.ts
  src/lib/protocol.ts  src/lib/protocol.test.ts
  src/lib/backend.ts         Backend 구현(Tauri/HTTP) + BackendError
  src/lib/backend.fake.ts    FakeBackend(시험·화면 개발용)
  src/lib/docs/docs.svelte.ts      DocsStore: 탭·활성·상태 폴링
  src/lib/docs/docs.svelte.test.ts
  src/lib/view/layout.ts(+test)     쪽 상자 배치·보이는 범위·확대
  src/lib/view/sanitize.ts(+test)   SVG 정화
  src/lib/view/renderQueue.ts(+test) 쪽 그림 요청 순서·동시 수·캐시
  src/lib/view/DocView.svelte  src/lib/view/PageSlot.svelte
  src/lib/stage/glyphs.ts(+test)    무대 큰 글자(문서 이름·쪽 번호)
  src/lib/chrome/OpeningCard.svelte src/lib/chrome/OpenError.svelte
  src/lib/native.ts          Tauri 이벤트·끌어 놓기 빛(브라우저에서는 빈 구현)
  src/demo/DemoApp.svelte    지금 App.svelte의 견본 화면(?demo=doc|tabs|empty)
  src/App.svelte             실제 화면
  e2e/*.spec.ts
clippy.toml (저장소 루트, T13)
scripts/check-deb.sh  scripts/check-no-network.sh  scripts/shot-app.sh
docs/dev/글꼴-조사.md  docs/dev/M1-측정.md
.github/workflows/ci.yml  .github/workflows/e2e.yml
```

## 작업 묶음과 순서

| 묶음 | 작업 (권장 모델) | 시작 조건 | 서로 겹치는 파일 |
|---|---|---|---|
| 1 | T1 엔진 (opus), T2 화면 규약·저장소 (sonnet), T3 글꼴 조사 (sonnet), T4 보안 설정·배포 확인 (sonnet) | 바로 | 없음 |
| 2 | T5 문서 관리자 (opus) ← T1 / T6 쪽 배치 계산 (sonnet) ← T2 / T7 SVG 정화 (sonnet) ← T2 | 앞 작업 끝 | 없음 |
| 3 | T8 명령 구현·개발 서버 (sonnet) ← T5 / T9 쪽 보기 화면 (sonnet) ← T6, T7 / T12 표본·성능 도구 (sonnet) ← T5 | | T8은 `crates/bitgeul-core/Cargo.toml`을 건드리지 않는다(T12 몫). 둘 다 `src/lib.rs`가 필요하면 T8만 고치고 T12는 `examples/`·`tests/corpus.rs`·`Cargo.toml`만 |
| 4 | T10 앱 껍데기 연결 (sonnet) ← T8, T4 / T11 화면 잇기 (sonnet) ← T9, T2 / T13 네트워크 차단 확인 (sonnet) ← T12 / T14 글꼴 공급 (sonnet) ← T3, T9 | | T11과 T14: T14는 `ui/src/lib/theme/docfonts.css`를 만들고 `main.ts`에 import 한 줄만(T11과 겹치면 T11 뒤로). T13과 T4의 `ci.yml`은 T4가 먼저 끝나 있다 |
| 5 | T15 Playwright (sonnet) ← T8, T11 / T16 앱 창 촬영·deb 설치 확인 (sonnet) ← T10, T11, T4 | | T15는 `e2e.yml`, T16은 `ci.yml`만 |
| 6 | T17 M1 검토·측정 보고 (opus) ← 전부 | | — |

---

### Task 1: rhwp를 감싼 `DocEngine`과 시험 문서 만들기

**Files:**
- Modify: `crates/bitgeul-core/Cargo.toml` (`rhwp = { version = "=0.9.2", default-features = false }`, `[target.'cfg(target_os = "linux")'.dependencies] libc = "0.2"`, `[features] testkit = []`. 통합 시험은 `[[test]] name = "…" required-features = ["testkit"]`로 묶는다)
- Modify: `crates/bitgeul-core/src/lib.rs` (`pub mod engine;` `#[cfg(any(test, feature = "testkit"))] pub mod testkit;`)
- Create: `crates/bitgeul-core/src/engine/{mod.rs, error.rs, pages.rs, cache.rs}`, `crates/bitgeul-core/src/testkit.rs`
- Test: `crates/bitgeul-core/tests/engine_open.rs` (`[[test]] name = "engine_open" required-features = ["testkit"]`), 루트 `Cargo.toml`에 영향 없음. `cargo test --workspace --all-features`로 돈다(CI 명령도 이것으로 바꾸는 일은 T4가 한다).

**Interfaces:**
- Consumes: rhwp `DocumentCore::{from_bytes, page_count, get_page_info_native, render_page_svg_native, set_print_bmp_full_color, document}`, `rhwp::parser::{detect_format, FileFormat}`.
- Produces:
```rust
// engine/mod.rs
pub struct DocEngine { /* DocumentCore, format, pages: Vec<PageBox>, svg: SvgCache, budget: RhwpCacheBudget */ }
impl DocEngine {
    pub fn open(bytes: &[u8]) -> Result<DocEngine, EngineError>; // 형식 판별 → from_bytes → 배포용 판정 → 쪽 정보 전부 수집
    pub fn format(&self) -> DocFormat;
    pub fn page_count(&self) -> u32;
    pub fn pages(&self) -> &[PageBox];
    pub fn render_svg(&mut self, page: u32) -> Result<std::sync::Arc<str>, EngineError>; // SvgCache 먼저
    pub fn trim_caches(&mut self); // rhwp 우회 비우기 + (리눅스) malloc_trim(0) + SvgCache 비우기
}
// engine/error.rs
pub struct EngineError { pub code: ErrorCode, pub detail: String } // detail은 rhwp 원문(로그용, 화면에 안 보냄)
pub fn classify_open_error(format: rhwp::parser::FileFormat, err: &rhwp::HwpError) -> ErrorCode;
pub fn precheck_format(bytes: &[u8]) -> Result<DocFormat, ErrorCode>; // Empty→EMPTY_FILE, DrmProtected→DRM_PROTECTED, Pdf|Unknown→UNSUPPORTED_FORMAT
// engine/pages.rs
pub fn parse_page_info(json: &str) -> Result<PageBox, EngineError>; // width,height,pageIndex,pageNumber
// engine/cache.rs
pub struct SvgCache { /* LRU, 최대 MAX_SVG_PAGES=16쪽, MAX_SVG_BYTES=48*1024*1024 */ }
impl SvgCache { pub fn get(&mut self, page: u32) -> Option<Arc<str>>; pub fn put(&mut self, page: u32, svg: Arc<str>); pub fn clear(&mut self); pub fn bytes(&self) -> usize; }
pub struct RhwpCacheBudget { /* 마지막 비우기 뒤 rhwp가 새로 그린 쪽 집합 */ }
impl RhwpCacheBudget { pub const MAX_RENDERED_PAGES: usize = 24; pub fn note_render(&mut self, page: u32) -> bool /* 한도 넘으면 true */; pub fn reset(&mut self); }
// testkit.rs
pub fn hwp_fixture(pages: u32) -> Vec<u8>;   // 쪽마다 10문단, 문단마다 "빛글 시험 {쪽}-{줄}" 
pub fn hwpx_fixture(pages: u32) -> Vec<u8>;
pub fn encrypted_hwpx_fixture() -> Vec<u8>;  // 암호 "1234"
pub fn write_fixture_dir(dir: &std::path::Path) -> std::io::Result<Vec<std::path::PathBuf>>; // 아래 이름으로 씀
```
  `write_fixture_dir`가 쓰는 파일(이름 고정, T8·T15가 쓴다): `four-pages.hwp`(4쪽), `four-pages.hwpx`(4쪽), `long-120.hwpx`(120쪽), `encrypted.hwpx`, `empty.hwp`(0바이트), `garbage.hwp`(`b"hello"`), `truncated.hwp`(`four-pages.hwp` 앞 절반), `drm.hwp`(`b"SCDSA002"` + 0 24바이트), `fake-zip.hwpx`(`PK\x03\x04` + 0 8바이트), `한글 이름 문서.hwpx`(1쪽, 파일 이름에 한글·공백).
- `ErrorCode`, `DocFormat`, `PageBox`는 이 작업에서 `src/protocol.rs`에 **타입만** 먼저 만든다(위 "Rust 타입"을 그대로). T8이 나머지(`CmdError::new`, 인자 타입)를 더한다.

- [ ] **Step 1: 시험 먼저** — `tests/engine_open.rs`
  - `opens_hwp_fixture`: `DocEngine::open(&hwp_fixture(4))` → `page_count()==4`, `format()==DocFormat::Hwp`, `pages().len()==4`, `pages()[0].width>700.0 && < 900.0`, `pages()[3].index==3`.
  - `opens_hwpx_fixture`: 같은 조건, `DocFormat::Hwpx`.
  - `render_svg_is_svg`: `render_svg(0)`이 `"<svg"`로 시작하고 `"</svg>"`를 담고, 두 번째 호출이 같은 `Arc`(`Arc::ptr_eq`)를 준다.
  - `render_out_of_range`: `render_svg(4)` → `code == ErrorCode::PageOutOfRange`.
  - `classify_errors`: `encrypted_hwpx_fixture()`→`Encrypted`, `b""`→`EmptyFile`, `b"hello"`→`UnsupportedFormat`, `b"SCDSA002"+[0;24]`→`DrmProtected`, `PK\x03\x04+[0;8]`→`UnsupportedFormat`, `hwp_fixture(4)` 앞 절반→`Corrupt`. 모두 panic 없이 `Err`.
  - `trim_keeps_output_identical`: `long` 문서(`hwpx_fixture(40)`)에서 0쪽 SVG를 받고 `trim_caches()` 뒤 다시 받은 문자열이 같다.
  - `budget_trips_after_24`: `RhwpCacheBudget::note_render`가 서로 다른 쪽 24번째까지 false, 25번째에 true; 같은 쪽 반복은 세지 않는다.
  - `svg_cache_evicts_by_count_and_bytes`: 17쪽 넣으면 가장 오래 안 쓴 것이 빠지고, 48MB를 넘기는 큰 항목 하나를 넣으면 나머지가 빠진다.
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test engine_open` → 컴파일 실패 확인.
- [ ] **Step 3: 구현.** 핵심 결정:
  - `precheck_format`을 `from_bytes` 전에 부른다. 분류는 `classify_open_error`: 메시지에 `"비밀번호가 필요한 암호 문서"`→`Encrypted`, `rhwp::parser::HWPX_DISTRIBUTION_CODE`→`Distribution`, `"DRM_PROTECTED"`→`DrmProtected`, `"EMPTY_FILE"`→`EmptyFile`, `"UNSUPPORTED_FILE_FORMAT"`→`UnsupportedFormat`, `HwpError::ResourceLimit(_)`→`TooLarge`, 나머지 `InvalidFile`→`Corrupt`.
  - 배포용 HWP5(`doc.document().header.distribution == true`)는 "정할 것 U1"의 결정이 나기 전까지 `Distribution` 오류로 거절한다(PRD 그대로). 상수 `ALLOW_DISTRIBUTION_VIEW: bool = false` 하나로 바꿀 수 있게 둔다.
  - `FileFormat::Hwp3`, `Hml`은 연다(`DocFormat::Hwp3/Hml`). "정할 것 C3" 참고.
  - `render_svg`: 캐시에 없으면 rhwp로 그리고 `budget.note_render(page)`가 true면 **그린 뒤** `trim_caches()`(방금 그린 쪽은 SvgCache에 다시 넣는다). `trim_caches`의 rhwp 부분은 `core.set_print_bmp_full_color(true); core.set_print_bmp_full_color(false);` 두 줄이며 주석에 "rhwp 0.9.2에 공개 캐시 비우기가 없어 전체 무효화를 부르는 공개 setter를 두 번 부른다. 출력은 바뀌지 않음(시험 trim_keeps_output_identical)"을 적는다. 리눅스에서는 `unsafe { libc::malloc_trim(0) }`.
  - `HwpError::PageOutOfRange`→`PageOutOfRange`, 그 밖의 그리기 오류→`RenderFailed`. 쪽 SVG가 `MAX_PAGE_SVG_BYTES = 32 * 1024 * 1024`를 넘으면 캐시에 넣지 않고 `RenderFailed`(C7, 표본 최대 24.6MB). 시험 `svg_size_cap`: 상한을 시험용으로 1KB로 낮추는 `DocEngine::set_svg_cap_for_test`(cfg testkit)로 확인.
- [ ] **Step 4:** `cargo test -p bitgeul-core --all-features` → 모두 통과. `cargo clippy -p bitgeul-core --all-features -- -D warnings` 통과.
- [ ] **Step 5: 커밋** `git commit -m "핵심부: rhwp를 감싼 DocEngine과 시험 문서 만들기"`

끝난 증거: 위 두 명령 출력, 그리고 `cargo build --release -p bitgeul-core` 성공.

---

### Task 2: 화면 규약 타입, 백엔드, 가짜 백엔드, 문서 저장소

**Files:**
- Modify: `ui/package.json` (개발 의존 `vitest`, `jsdom`; 스크립트 `"test": "vitest run"`, `"check"`는 그대로), 루트 `package.json`의 `"test"`를 `cargo test --workspace --all-features && pnpm -C ui check && pnpm -C ui test`로.
- Create: `ui/vitest.config.ts` (svelte 플러그인, `environment: 'jsdom'`, `include: ['src/**/*.test.ts']`)
- Create: `ui/src/lib/protocol.ts`, `ui/src/lib/protocol.test.ts`, `ui/src/lib/backend.fake.ts`, `ui/src/lib/docs/docs.svelte.ts`, `ui/src/lib/docs/docs.svelte.test.ts`
- Modify: `ui/src/lib/backend.ts` (기존 `appInfo` 유지, `Backend` 구현 `createBackend(): Backend`, `BackendError`)

**Interfaces:**
- Consumes: 위 "명령 규약" 절 전부. 계약 JSON 파일(`crates/bitgeul-core/tests/contract/*.json`)은 T8이 만든다. T2 시점에는 없으므로 `protocol.test.ts`는 파일이 없으면 `test.skip`한다(`fs.existsSync`). T8 뒤에 자동으로 돈다.
- Produces:
```ts
// protocol.ts: 위 TS 타입 전부 + 타입 가드
export function isDocSummary(v: unknown): v is DocSummary;
export function isPagesInfo(v: unknown): v is PagesInfo;
export function isPageSvg(v: unknown): v is PageSvg;
export function isCmdError(v: unknown): v is CmdError;
// backend.ts
export class BackendError extends Error { code: ErrorCode; constructor(e: CmdError) }
export function createBackend(): Backend; // isTauri()면 invoke, 아니면 fetch(DEV_URL)
export const backend: Backend;            // 기본 인스턴스
// backend.fake.ts
export interface FakeDoc { name: string; pages: PageBox[]; openMs?: number; error?: CmdError; svg?: (page: number) => string }
export class FakeBackend implements Backend {
  constructor(opts?: { clock?: () => number });
  add(doc: FakeDoc): DocSummary;          // 열기 시작한 것처럼 등록(openMs 동안 opening)
  emitDocsAdded(docs: DocSummary[]): void;
  calls: { name: string; args: unknown }[];
}
// docs/docs.svelte.ts
export interface DocTab { docId: DocId; name: string; status: DocStatus; pages: PageBox[] | null; view: { zoom: number | null; scrollTop: number; page: number } }
export class DocsStore {
  constructor(backend: Backend, opts?: { pollMs?: number }); // 기본 100
  tabs: DocTab[];               // $state, 연 순서
  activeId: DocId | null;       // $state
  readonly active: DocTab | null;
  start(): Promise<void>;       // docList()로 채우고 onDocsAdded 구독, 여는 중인 문서 폴링 시작
  add(summaries: DocSummary[]): void; // existing이면 새 탭 없이 그 탭을 활성으로
  openDialog(): Promise<void>;
  close(docId: DocId): Promise<void>; // 활성 탭을 닫으면 오른쪽, 없으면 왼쪽이 활성
  activate(docId: DocId): void;
  next(): void; prev(): void; activateIndex(i: number): void; // Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+1~9 (9는 마지막)
  dispose(): void;
}
```
- 폴링 규칙: `status.state==='opening'`인 탭마다 `pollMs` 간격으로 `docStatus`. `ready`가 되면 `docPages`를 한 번 불러 `pages`를 채우고 폴링을 멈춘다. `failed`면 멈춘다. `UNKNOWN_DOC` 오류면 탭을 지운다.

- [ ] **Step 1: 시험 먼저** (`FakeBackend`로, 가짜 시계와 `vi.useFakeTimers()`):
  - `protocol.test.ts`: 계약 JSON 파일이 있으면 각 파일이 해당 가드를 통과한다(`doc_summary_*.json`→`isDocSummary` 등). 일부러 `state:'done'`인 값은 `isDocSummary` false.
  - `docs.svelte.test.ts`:
    - `start lists docs and activates last`: 가짜에 두 문서 → `start()` 뒤 `tabs.length==2`, `activeId`는 둘째.
    - `opening becomes ready and loads pages`: `openMs:300` 문서 → 300ms 앞당기면 `status.state=='ready'`, `pages.length` 일치, 이후 `docStatus` 호출이 늘지 않는다.
    - `existing focuses instead of adding`: `add([{...같은 docId, existing:true}])` → 탭 수 그대로, 활성 바뀜.
    - `close active moves to right neighbor`: [a,b,c]에서 b 닫기 → c 활성; c 닫기 → b(왼쪽) 활성; 마지막 닫기 → `activeId===null`.
    - `next/prev wrap`, `activateIndex(8) picks last`.
    - `failed status stops polling`, `UNKNOWN_DOC removes tab`.
    - `BackendError carries code`: HTTP 400 `{"error":{"code":"ENCRYPTED","message":"…"}}` 응답을 `fetch` 가짜로 주면 `createBackend().docStatus()`가 `code=='ENCRYPTED'`인 `BackendError`로 거절.
- [ ] **Step 2:** `pnpm -C ui test` → 실패 확인.
- [ ] **Step 3: 구현.** `DocsStore`는 `.svelte.ts`의 클래스 필드 `$state`로(Svelte 5 문서의 클래스 방식). 메서드는 화살표 함수로 두어 `this`가 풀리지 않게.
- [ ] **Step 4:** `pnpm -C ui test && pnpm -C ui check` 통과.
- [ ] **Step 5: 커밋** `"화면: 명령 규약 타입, 백엔드, 문서 저장소"`

---

### Task 3: 글꼴 조사 (코드 없음, 문서 하나)

**Files:**
- Create: `docs/dev/글꼴-조사.md`
- 실험은 스크래치 폴더에서만. 저장소의 다른 파일을 고치지 않는다.

**목표:** 웹뷰가 rhwp SVG의 `font-family` 대체 목록을 받아 그릴 때 어떤 글꼴을 우리가 공급할지 정할 근거를 만든다.

**조사할 것과 결과 형식:**
1. **문서가 실제로 요구하는 글꼴 분포.** 표본(`BITGEUL_CORPUS_DIR`, 없으면 `/tmp/claude-0/s/433736734340/scratchpad/rhwp_src/repo/samples`)에서 문서마다 `DocumentCore::get_document_font_selection_plan()` JSON과 SVG의 `font-family` 첫 이름을 모아 상위 30개 표(이름, 문서 수, 명조/고딕/기타). 부록 A의 첫 글꼴 분포를 출발점으로 쓴다.
2. **기본으로 깔린 글꼴.** 우분투 24.04 데스크톱 기본(`fonts-noto-cjk`가 기본 설치인지, family 이름이 `Noto Sans CJK KR`/`Noto Serif CJK KR`인지 `fc-list`로), macOS 13~15 기본(Apple SD Gothic Neo, AppleMyungjo, Nanum 계열이 기본인지 — 확인 필요: 애플 문서 또는 맥 CI에서 `system_profiler SPFontsDataType`/`fc-list` 대신 `atsutil`이나 `ls /System/Library/Fonts /Library/Fonts`). rhwp 대체 목록과 겹치는 이름을 표로.
3. **실을 후보와 사용 조건.** Noto Serif KR, Noto Sans KR, Nanum Myeongjo, Nanum Gothic, Pretendard, Gowun Batang, 구글 폰트판 바탕·돋움·굴림·궁서(이름·조건·출처 링크·정적 굵기 파일 유무·woff2 크기(400/700)). 가변 글꼴은 피한다(rhwp-확인 5절). 사용 조건 원문 링크를 반드시 단다. 함초롬·한컴·HY·맑은 고딕·KoPub은 싣지 않는다(기술 문서 표 그대로).
4. **웹뷰 동작 실험(이 기계에서).** 스크래치에 작은 HTML: rhwp가 만든 쪽 SVG 하나를 인라인으로 넣고 `@font-face { font-family: 'Noto Serif KR'; src: url(...) }`를 줬을 때 Chrome과 WebKitGTK(MiniBrowser 또는 `pnpm tauri dev`의 시험 창)에서 그 글꼴이 쓰이는지, 대체 목록 앞쪽의 없는 이름(예: `'Haansoft Batang'`)을 건너뛰는지 그림으로 확인. 같은 SVG를 `<img>`로 넣었을 때는 `@font-face`가 안 쓰인다는 것도 확인(그리기 길 판단의 근거).
5. **크기 예산.** rhwp 링크 실행 파일만 26.8MB(rhwp-확인 1절). 글꼴을 실으면 deb·dmg가 얼마나 커지는지 어림.

**권고 형식(문서 끝):** "M1에 실을 것 / 시스템 글꼴에 맡길 것 / 내려받기로 미룰 것" 세 칸 표와, `@font-face` family 이름을 rhwp 목록의 어느 이름으로 할지(예: `'Noto Serif KR'`), deb에 `Recommends: fonts-noto-cjk`를 둘지. 확인하지 못한 것은 "확인 필요"와 확인 방법으로 적는다.

- [ ] **Step 1:** 1~5를 조사해 문서를 쓴다.
- [ ] **Step 2:** 문서 안 모든 사용 조건 주장에 출처 링크가 있는지 스스로 점검.
- [ ] **Step 3: 커밋** `"글꼴 조사: 웹뷰에 공급할 글꼴과 사용 조건"`

끝난 증거: `docs/dev/글꼴-조사.md`에 표 4개(분포, 기본 글꼴, 후보·조건, 권고)와 실험 그림 2장(스크래치 경로 대신 `docs/dev/font-*.png`로 저장).

---

### Task 4: 보안 설정과 배포 확인(CSP, 권한, deb, CI)

**Files:**
- Modify: `src-tauri/tauri.conf.json` (`app.security.csp` = 위 "보안" 절 값, `bundle.targets: ["deb", "app", "dmg"]`, `bundle.linux.deb.depends`는 비워 두고 T14가 정함, `bundle.fileAssociations`: hwp(`application/x-hwp`, 역할 Editor), hwpx(`application/hwp+zip`, Editor) — MIME 이름은 확인 필요: freedesktop shared-mime-info와 한컴 문서에서 확인하고 근거를 커밋 메시지에)
- Create: `src-tauri/capabilities/default.json` (`"windows": ["main"]`, `"permissions": ["core:default"]`)
- Modify: `src-tauri/tauri.conf.json`의 창에 `"label": "main"`
- Create: `scripts/check-deb.sh`
- Modify: `.github/workflows/ci.yml` (Rust 시험을 `cargo test --workspace --all-features`로, 우분투에서 `pnpm tauri build --bundles deb` 뒤 `scripts/check-deb.sh`, 맥은 지금처럼 `--debug --no-bundle`)

**Interfaces:**
- Produces: `scripts/check-deb.sh <deb 경로>` — 종료 코드 0이면 통과. 하는 일: `sudo apt-get install -y ./<deb>` → `/usr/bin/bitgeul`(실제 실행 파일 이름은 빌드 결과로 확인) 존재, `.desktop` 파일에 `MimeType=`이 hwp·hwpx를 포함, `xvfb-run -a timeout 8 <실행파일>`이 8초 동안 살아 있음(124로 끝나면 통과) → `sudo apt-get remove -y <패키지>` → 실행 파일·desktop 파일이 사라짐. 각 단계에서 무엇을 봤는지 한 줄씩 찍는다.

- [ ] **Step 1: 시험 먼저.** `scripts/check-deb.sh`를 먼저 쓰고, 지금 빌드(껍데기)로 돌려 실패 지점이 "fileAssociations 없음"인지 확인.
- [ ] **Step 2:** CSP·권한·묶음 설정을 넣는다.
- [ ] **Step 3:** `pnpm -C ui build && pnpm tauri build --bundles deb` → `scripts/check-deb.sh src-tauri/../target/release/bundle/deb/*.deb` 통과.
- [ ] **Step 4:** CSP가 화면을 깨지 않는지: `pnpm tauri build --debug --no-bundle` 뒤 `xvfb-run -a` 로 앱을 띄우고 `import -window root docs/dev/m1-csp-shell.png`로 찍어 지금의 `docs/dev/shell-tauri-aurora.png`와 눈으로 비교(빛 무대·유리·글꼴이 같아야 함). 웹 검사기 콘솔의 CSP 위반은 `WEBKIT_INSPECTOR_SERVER`가 없으니, 대신 디버그 빌드에서 `window.addEventListener('securitypolicyviolation', e => console.error(...))`를 `main.ts`에 임시로 넣어 표준 오류로 확인하고 지운다.
- [ ] **Step 5: 커밋** `"보안: CSP·권한, deb 묶음과 설치·제거 확인"`

끝난 증거: `scripts/check-deb.sh` 출력 전체, 촬영 그림, CI 두 운영체제 초록.

---

### Task 5: 문서 관리자와 문서별 작업 스레드

**Files:**
- Create: `crates/bitgeul-core/src/fsio.rs`, `src/session/{mod.rs, worker.rs, gate.rs}`
- Modify: `crates/bitgeul-core/src/lib.rs`
- Test: `crates/bitgeul-core/tests/session.rs` (`required-features = ["testkit"]`)

**Interfaces:**
- Consumes: T1 `DocEngine`, `EngineError`, `ErrorCode`, `DocFormat`, `PageBox`, testkit.
- Produces:
```rust
// fsio.rs
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub struct FileIdentity { dev: u64, ino: u64 } // unix: MetadataExt
pub struct FileRead { pub bytes: Vec<u8>, pub canonical: PathBuf, pub identity: FileIdentity, pub name: String }
pub fn identify(path: &Path) -> Result<(PathBuf, FileIdentity, String), ErrorCode>; // canonicalize, 보통 파일, 크기 한도
pub fn read_document(path: &Path) -> Result<FileRead, ErrorCode>; // NotFound / ReadFailed / TooLarge
// session/gate.rs
pub struct OpenGate; impl OpenGate { pub fn new(slots: usize) -> Self; pub fn acquire(&self) -> OpenPermit; } // Drop이 반환
pub const OPEN_SLOTS: usize = 2;
// session/worker.rs
pub const WORKER_STACK_BYTES: usize = 64 * 1024 * 1024;
pub(crate) enum Job { Pages(Reply<Vec<PageBox>>), Svg(u32, Reply<Arc<str>>), #[cfg(any(test, feature = "testkit"))] PanicForTest(Reply<()>) }
// session/mod.rs
pub struct DocManager { /* Mutex<Inner>, OpenGate */ }
impl DocManager {
    pub fn new() -> Self;
    pub fn open_path(&self, path: &Path) -> DocSummary;      // 즉시 돌아온다(status=opening 또는 existing, 또는 failed)
    pub fn open_bytes(&self, name: &str, bytes: Vec<u8>) -> DocSummary; // 시험·개발용, 같은 파일 가리기 없음
    pub fn list(&self) -> Vec<DocSummary>;
    pub fn status(&self, id: &str) -> Result<DocSummary, ErrorCode>;
    pub fn pages(&self, id: &str) -> Result<Vec<PageBox>, ErrorCode>;      // NotReady/UnknownDoc
    pub fn render_svg(&self, id: &str, page: u32) -> Result<Arc<str>, ErrorCode>; // 작업 스레드에 보내고 답을 기다린다
    pub fn close(&self, id: &str) -> Result<(), ErrorCode>;
    #[cfg(any(test, feature = "testkit"))] pub fn panic_for_test(&self, id: &str) -> Result<(), ErrorCode>;
    #[cfg(any(test, feature = "testkit"))] pub fn with_open_hook(hook: Arc<dyn Fn(&str) + Send + Sync>) -> Self; // 열기 직전에 문서 이름으로 불림(시험용 지연)
}
```
- 동작:
  - `open_path`: `identify` → 이미 열린 (dev,ino)면 `existing:true`로 그 문서 요약. 아니면 새 `DocId`, 상태 `Opening{Queued}`, 작업 스레드 하나를 `std::thread::Builder::new().name(format!("doc-{id}")).stack_size(WORKER_STACK_BYTES)`로 만든다. 스레드 안: `gate.acquire()` → 단계 `Reading`(파일 읽기) → `Layout`(`DocEngine::open`) → 끝나면 취소 깃발을 보고, 취소됐으면 엔진을 버리고 끝; 아니면 `Ready`로 바꾸고 `Job` 수신 고리로 들어간다. 열기 실패는 `Failed{error}`로 남긴다(탭은 화면이 닫을 때까지 남는다).
  - 각 `Job`은 `catch_unwind(AssertUnwindSafe(...))`로 감싼다. 패닉하면 그 문서를 `Failed{EnginePanic}`으로 바꾸고 엔진을 버리고 스레드를 끝낸다. 열기 단계의 패닉도 같다.
  - `close`: 여는 중이면 취소 깃발만 세우고 목록에서 바로 뺀다(스레드는 rhwp가 돌아오면 혼자 끝나고 그때 gate를 돌려준다). 준비된 문서면 채널을 닫아 스레드를 끝낸다.
  - 작업 스레드가 사라져 채널 보내기가 실패하면 `EngineGone`.
  - `elapsed_ms`는 열기를 시작한 `Instant`부터.
- [ ] **Step 1: 시험 먼저** (`tests/session.rs`, 시험용 파일은 `tempfile` 없이 `std::env::temp_dir().join(고유 이름)`에 testkit으로 쓴다):
  - `open_path_becomes_ready`: 4쪽 hwpx → 5초 안에 `Ready{page_count:4}`, `pages()` 4개, `render_svg(id,0)`이 `<svg`로 시작.
  - `same_file_via_symlink_returns_existing`(unix): 같은 파일을 심볼릭 링크 경로로 열면 `existing:true`, 같은 `doc_id`, `list().len()==1`.
  - `missing_file_fails_not_found`: 없는 경로 → 즉시 `Failed{NOT_FOUND}`.
  - `encrypted_fails_with_code`: `Failed{ENCRYPTED}`, 메시지가 규약 표 문구와 같다.
  - `cancel_while_opening_frees_slot`: 시험 전용 지연이 필요하다 → `DocManager::with_open_hook(f: Fn(&str))`(cfg testkit)로 열기 직전에 300ms 잠들게 하고, 열자마자 `close` → `list()`에서 즉시 사라지고 `status`는 `UNKNOWN_DOC`; 그 뒤 다른 문서 두 개가 정상으로 `Ready`가 된다(gate가 돌아왔다는 뜻).
  - `panic_in_job_marks_only_that_doc_failed`: 문서 둘을 열고 하나에 `panic_for_test` → 그 문서 `Failed{ENGINE_PANIC}`, 다른 문서 `render_svg` 성공.
  - `render_after_close_is_unknown`.
  - `many_pages_render_in_order`: 120쪽 문서 0..120 모두 `render_svg` 성공.
  - `cache_trim_keeps_rss_bounded`(`#[cfg(target_os="linux")]`): 120쪽 문서 전 쪽을 두 바퀴 그린 뒤 `/proc/self/status` VmRSS 증가가 첫 바퀴 뒤보다 크게 늘지 않는다(두 번째 바퀴 증가 < 32MB).
- [ ] **Step 2:** `cargo test -p bitgeul-core --all-features --test session` 실패 확인.
- [ ] **Step 3: 구현.** `Reply<T>`는 `std::sync::mpsc::SyncSender<Result<T, EngineError>>`(용량 1). 외부 의존을 더하지 않는다.
- [ ] **Step 4:** 통과. `cargo clippy --all-features -- -D warnings`.
- [ ] **Step 5: 커밋** `"핵심부: 문서 관리자와 문서별 작업 스레드(취소·패닉 격리)"`

---

### Task 6: 쪽 배치 계산과 확대

**Files:** Create `ui/src/lib/view/layout.ts`, `ui/src/lib/view/layout.test.ts`

**Interfaces:**
```ts
export const PAGE_GAP = 28;        // 쪽 사이 px(화면)
export const TOP_PAD = 96;         // 알약 줄 아래
export const BOTTOM_PAD = 140;     // 입력 막대 위
export const ZOOM_MIN = 0.25, ZOOM_MAX = 4, ZOOM_STEP = 1.1;
export interface Slot { index: number; top: number; left: number; width: number; height: number } // 화면 px, 확대 적용
export function layoutPages(pages: PageBox[], zoom: number, viewportWidth: number): { slots: Slot[]; totalHeight: number; totalWidth: number };
export function visibleRange(slots: Slot[], scrollTop: number, viewportHeight: number, overscanScreens = 1): { first: number; last: number } | null;
export function currentPage(slots: Slot[], scrollTop: number, viewportHeight: number): number; // 화면 세로 가운데 선을 지나는 쪽(없으면 가장 가까운 쪽)
export function defaultZoom(page: PageBox, viewportWidth: number): number; // clamp(viewportWidth * 0.56 / page.width, 0.5, 1.25) — "정할 것 U2"
export function clampZoom(z: number): number;
export function zoomAround(old: { zoom: number; scrollTop: number; scrollLeft: number }, newZoom: number, anchor: { x: number; y: number }): { scrollTop: number; scrollLeft: number }; // 마우스 아래 문서 점이 그 자리에 남게
```
규칙: 쪽은 세로로 잇고 가로 가운데 정렬(`left = max(24, (viewportWidth - width)/2)`), `totalWidth = max(viewportWidth, 가장 넓은 쪽 + 48)`.

- [ ] **Step 1: 시험 먼저**
  - `stacks_with_gap`: A4 3쪽, zoom 1 → `slots[1].top == TOP_PAD + h0 + PAGE_GAP`, `totalHeight == TOP_PAD + 3h + 2*PAGE_GAP + BOTTOM_PAD`.
  - `mixed_page_sizes_center_and_stack`: 세로 A4 + 가로 A4(1122.5×793.7) → 두 쪽 모두 가운데, 겹치지 않음, 좁은 창(800)에서 가로 쪽 `left==24`이고 `totalWidth==1122.5+48`.
  - `visible_range_with_overscan`: 100쪽, 화면 900, 스크롤 50쪽 근처 → first/last가 앞뒤 한 화면을 포함, 범위 밖 쪽 없음; 빈 배열 → `null`.
  - `current_page_middle_line`.
  - `default_zoom_examples`: 너비 1440, A4(793.7) → `≈1.016`; 너비 960 → `0.677`; 너비 4000 → `1.25`.
  - `zoom_around_keeps_anchor`: 확대 전후 앵커 아래의 문서 좌표가 1px 안에서 같다.
- [ ] **Step 2~4:** `pnpm -C ui test -- layout` 실패 → 구현 → 통과.
- [ ] **Step 5: 커밋** `"화면: 쪽 배치·보이는 범위·확대 계산"`

---

### Task 7: SVG 정화

**Files:** Create `ui/src/lib/view/sanitize.ts`, `ui/src/lib/view/sanitize.test.ts`, `ui/src/lib/view/__fixtures__/rhwp-page.svg`(T1의 testkit 4쪽 문서 0쪽을 rhwp로 뽑은 것. 만드는 법: T1 뒤라면 `cargo run -p bitgeul-core --example make_fixtures`가 아니라 시험 하나로 뽑아 붙인다. T1 전에 시작하면 부록 A의 모양을 흉내 낸 손 SVG로 시작하고 T1 뒤 실제 파일로 바꾼다.)

**Interfaces:**
```ts
export interface SanitizeReport { removedElements: number; removedAttributes: number }
export function sanitizeSvg(svgText: string, doc?: Document): { node: SVGSVGElement; report: SanitizeReport } | null; // 파싱 실패면 null
```
규칙(허용 목록):
- 요소: 부록 A의 목록(`svg g defs clipPath mask filter feColorMatrix marker rect line path polygon polyline circle ellipse text tspan image linearGradient radialGradient stop title desc`)만. 목록 밖은 **자식째 제거**한다. `a`는 자식만 남기고 풀어낸다. `script`, `foreignObject`, `iframe`, `style`(요소), `use`는 목록에 넣지 않는다.
- 속성: 부록 A의 속성 목록과 `data-rhwp-*`만 남긴다. 이름이 `on`으로 시작하면 늘 제거. `href`/`xlink:href`는 `#`로 시작하거나 `data:image/(png|jpeg|gif|webp|bmp);base64,`로 시작할 때만 남긴다. `data:image/svg+xml`은 `<image>` 요소에서만 허용한다(그림 문맥이라 스크립트·바깥 자원이 막힌다). `style` 속성과 `fill`/`stroke`/`clip-path`/`mask`/`filter` 값 안의 `url(`은 `url(#…)`만 허용, 그 밖은 속성째 제거. `style` 안의 `@import`, `expression(`, `javascript:`은 속성째 제거.
- `DOMParser().parseFromString(text, 'image/svg+xml')`를 쓰고 `parsererror`가 있으면 `null`. 결과 노드는 `document.importNode`로 가져온다. `innerHTML`은 쓰지 않는다.

- [ ] **Step 1: 시험 먼저** (jsdom):
  - `keeps_rhwp_page_intact`: 실제 rhwp 쪽 SVG → `report.removedElements==0 && removedAttributes==0`, `<text>` 개수가 원본과 같다.
  - `removes_script_and_foreignObject`, `unwraps_anchor_keeps_text`, `drops_event_handlers`(`onload`, `onclick`), `drops_external_href`(`http:`, `file:`, `//host`, `javascript:`), `keeps_data_png_href`, `keeps_svg_data_href_on_image_only`(`<image>`면 남고 `<pattern>`·`<use>`면 요소째 제거), `removes_style_element`, `drops_external_url_in_style_and_fill`, `rejects_malformed_xml`(→ null), `drops_doctype_entities`(`<!DOCTYPE svg [<!ENTITY …>]>` → 엔티티가 펼쳐지지 않거나 null).
- [ ] **Step 2~4:** 실패 → 구현 → `pnpm -C ui test -- sanitize` 통과.
- [ ] **Step 5: 커밋** `"화면: rhwp SVG 정화"`

---

### Task 8: 명령 구현과 개발 서버

**Files:**
- Modify: `crates/bitgeul-core/src/protocol.rs` (인자 타입 `DocArgs{doc_id}`, `PageArgs{doc_id,page}`, `OpenPathArgs{path}`; `impl CmdError { pub fn new(code: ErrorCode) -> Self }` — 문구 표 그대로)
- Modify: `crates/bitgeul-core/src/commands.rs`, `src/lib.rs`
- Create: `crates/bitgeul-core/src/env.rs`
- Modify: `crates/bitgeul-devserver/src/main.rs`, `crates/bitgeul-devserver/Cargo.toml`(`bitgeul-core`에 `features = ["testkit"]`)
- Test: `crates/bitgeul-core/tests/commands.rs`, `crates/bitgeul-core/tests/contract.rs`, `crates/bitgeul-core/tests/contract/*.json`, devserver 단위 시험

**Interfaces:**
```rust
pub struct Core { pub docs: DocManager, pub fixture_root: Option<PathBuf> }
impl Core { pub fn new() -> Self; pub fn with_fixture_root(root: PathBuf) -> Self; }
pub fn dispatch(core: &Core, name: &str, args: serde_json::Value) -> Result<serde_json::Value, CmdError>;
// env.rs
pub fn scrub_rhwp_env(); // 이름이 "RHWP_"로 시작하는 변수를 모두 지운다. 스레드를 만들기 전에 한 번
```
- `doc_open_path`: `fixture_root`가 `None`이면 `FORBIDDEN`. 있으면 `root.join(path)`를 정규화해 `root`(정규화) 아래인지 본다. 아니면 `FORBIDDEN`. 맞으면 `docs.open_path`.
- `page_svg`는 `PageSvg{rev:0, svg: arc.to_string()}`.
- 개발 서버: `Arc<Core>`를 만들고 요청마다 `std::thread::spawn`. `BITGEUL_FIXTURE_DIR`이 있으면 `with_fixture_root`. 없으면 시작할 때 `target/fixtures`에 `testkit::write_fixture_dir`를 쓰고 그곳을 쓴다(브라우저 개발이 바로 되게). `Host` 머리 검사(127.0.0.1:포트, localhost:포트 외 403). 오류 응답은 `{"error": CmdError}`. `main` 첫 줄에 `scrub_rhwp_env()`.

- [ ] **Step 1: 시험 먼저**
  - `tests/commands.rs`: `app_info`; `unknown_command`→`UNKNOWN_COMMAND`; `bad_args`(`doc_status`에 `{}`)→`BAD_ARGS`; `doc_open_path_forbidden_without_root`; `doc_open_path_rejects_escape`(`../../etc/passwd`, 절대 경로, 폴더 밖을 가리키는 심볼릭 링크) → 모두 `FORBIDDEN`; `open_then_pages_then_svg` 흐름(상태가 ready가 될 때까지 `doc_status`를 10ms 간격으로 최대 5초); `slow_open_does_not_block_other_commands`(open hook으로 2초 지연 문서를 여는 동안 다른 스레드에서 `doc_list`·다른 문서 `page_svg`가 100ms 안에 답한다); `close_unknown`→`UNKNOWN_DOC`.
  - `tests/contract.rs`: 대표 값 9개(`doc_summary_opening.json`, `doc_summary_ready.json`, `doc_summary_failed.json`, `doc_summary_existing.json`, `pages_info.json`, `page_svg.json`, `cmd_error.json`, `app_info.json`, `doc_list.json`)를 직렬화해 파일과 비교(`UPDATE_CONTRACT=1`이면 파일을 다시 쓴다). 실패 메시지에 "규약을 바꾸려면 계획서의 명령 규약 절과 ui/src/lib/protocol.ts를 함께 바꾸세요"를 넣는다.
  - `env.rs` 단위 시험: `RHWP_TEST_X=1` 설정 → `scrub_rhwp_env()` 뒤 없음, `PATH`는 남음.
  - devserver: `host_allowed("127.0.0.1:8787")`, `host_allowed("localhost:8787")` 참, `host_allowed("evil.com")`, `host_allowed("127.0.0.1.evil.com:8787")` 거짓.
- [ ] **Step 2:** 실패 확인 → **Step 3:** 구현 → **Step 4:** `cargo test --workspace --all-features` 통과, `pnpm -C ui test`(protocol.test.ts가 이제 계약 파일로 돈다) 통과.
- [ ] 수동 확인: `cargo run -p bitgeul-devserver` 뒤 `curl -s -X POST localhost:8787/cmd/doc_open_path -d '{"path":"four-pages.hwpx"}'`가 `"state":"opening"` 또는 `"ready"`를 준다.
- [ ] **Step 5: 커밋** `"명령 규약 구현: 문서 열기·상태·쪽 그림, 개발 서버 강화"`

---

### Task 9: 쪽 보기 화면(가상화·확대·쪽 번호)

**Files:**
- Create: `ui/src/lib/view/renderQueue.ts`(+`.test.ts`), `ui/src/lib/view/DocView.svelte`, `ui/src/lib/view/PageSlot.svelte`, `ui/src/lib/stage/glyphs.ts`(+`.test.ts`), `ui/src/demo/DemoApp.svelte`(지금 `App.svelte`의 견본 장면을 그대로 옮기고 `?demo=view` 장면 추가)
- Modify: `ui/src/main.ts`(`?demo=`가 있으면 `DemoApp`을, 없으면 `App`을 띄움. 이 작업에서 `App.svelte`는 건드리지 않으므로 그동안 `App`은 지금 껍데기 그대로)

**Interfaces:**
- Consumes: T2 `Backend`, `DocTab`; T6 `layout.ts`; T7 `sanitizeSvg`.
- Produces:
```ts
// renderQueue.ts
export const MAX_IN_FLIGHT = 2;          // 문서당 동시에 기다리는 page_svg
export const KEEP_SVG_PAGES = 12;        // 화면부가 붙들고 있는 정화된 쪽 노드 수
export class RenderQueue {
  constructor(fetch: (page: number) => Promise<PageSvg>, onReady: (page: number, node: SVGSVGElement) => void, onError: (page: number, e: BackendError) => void);
  want(pages: number[]): void;   // 우선순위 순(보이는 쪽 먼저). 목록에 없는 대기 요청은 버린다(이미 보낸 것은 결과를 캐시만)
  get(page: number): SVGSVGElement | undefined;
  dispose(): void;
}
// glyphs.ts
export function stageGlyphs(docName: string | null, page: number, total: number): Glyph[]; // 이름은 확장자 뺀 앞 5글자 세로, 쪽은 `${page}/${total}` 오른쪽 아래
```
- `DocView.svelte` props: `{ backend: Backend; tab: DocTab; onview?: (v: { zoom: number; page: number; scrollTop: number }) => void }`. 스크롤 상자 하나(`overflow: auto`, 무대 위 `z-index: 2`), 안에 `totalHeight`×`totalWidth` 자리, 보이는 범위의 쪽만 `PageSlot`을 둔다. 보이지 않는 쪽은 자리만 있다.
- `PageSlot.svelte` props: `{ slot: Slot; node: SVGSVGElement | undefined; error?: string }`. 흰 종이(`background:#fff; box-shadow: var(--paper-shadow)`), 노드가 있으면 붙이고(`width/height` 속성을 slot 크기로, `viewBox`는 rhwp 것 유지), 없으면 비워 둔다(회색 뼈대 없음: 시안은 흰 종이). 오류면 가운데 작은 글 "이 쪽을 그리지 못했습니다."
- 확대: Ctrl(맥은 Meta)+휠을 `{ passive: false }`로 받아 `preventDefault`, `ZOOM_STEP` 곱/나누기, `zoomAround`로 스크롤 보정. 키 `Ctrl/Cmd + =`, `-`, `0`(기본 확대로). 트랙패드 핀치는 Chromium·WebKit 모두 `ctrlKey=true`인 `wheel`로 오는 것으로 알려져 있다 — **확인 필요**: T16 촬영 때 WebKitGTK에서 `wheel` 기록을 찍어 확인.
- 쪽 번호: `currentPage`가 바뀌면 `onview`로 알리고, App(T11)이 `stageGlyphs`로 무대 큰 글자를 바꾼다. 맨 오른쪽 아래 큰 글자 '3/12'.
- 종이가 떠오르는 0.4초 연출(PRD 과감한 요소 7)은 첫 쪽 노드가 붙을 때 한 번, `data-effects='plain'`이면 생략.

- [ ] **Step 1: 시험 먼저**
  - `renderQueue.test.ts`: `want([5,6,4])` → 첫 두 요청이 5,6; 5가 끝나면 4; 그 사이 `want([50])`이 오면 4는 보내지 않는다; 13번째 쪽이 들어오면 가장 오래 안 쓴 노드가 빠진다; 오류는 `onError`로 한 번만.
  - `glyphs.test.ts`: `("방과후학교 운영 계획.hwp", 1, 3)` → 세로 글자 `"방과후학교"`, `"1/3"`; `total>=100`이면 쪽 글자 크기가 줄어든다(`size <= 160`); 이름 `null`이면 쪽 글자만.
- [ ] **Step 2:** 실패 → **Step 3:** 구현 → **Step 4:** `pnpm -C ui test && pnpm -C ui check`.
- [ ] **Step 5:** `DemoApp.svelte`의 `?demo=view&pages=120` 장면(FakeBackend, 쪽 그림은 쪽 번호만 크게 쓴 가짜 SVG)으로 `pnpm -C ui dev`에서 스크롤·확대가 되는지 눈으로 본다. `?demo=doc|tabs|empty`가 예전 그림과 같은지도.
- [ ] **Step 6: 커밋** `"화면: 쪽 보기(필요한 쪽만 그리기, 확대, 쪽 번호)"`

---

### Task 10: 앱 껍데기 연결(Tauri)

**Files:**
- Modify: `src-tauri/Cargo.toml` (`tauri-plugin-dialog = "2"`, `tauri-plugin-single-instance = "2"`, `bitgeul-core`), `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json`
- Create: `src-tauri/src/open.rs`, `ui/src/lib/native.ts`
- Modify: `ui/package.json`(`@tauri-apps/plugin-dialog`가 필요 없으면 넣지 않는다 — 대화 상자는 Rust에서 연다)

**Interfaces:**
```rust
// lib.rs
#[tauri::command]
async fn cmd(core: tauri::State<'_, Arc<Core>>, name: String, args: Option<Value>) -> Result<Value, CmdError>; // spawn_blocking 안에서 dispatch
// open.rs
pub const DOCS_ADDED: &str = "bitgeul://docs-added";
#[tauri::command] pub async fn open_dialog(app: AppHandle, core: State<'_, Arc<Core>>) -> Result<Vec<DocSummary>, CmdError>;
pub fn open_paths(app: &AppHandle, core: &Core, paths: Vec<PathBuf>) -> Vec<DocSummary>; // 차례로 open_path, 확장자로 거르지 않는다(형식은 핵심부가 판별), 결과를 DOCS_ADDED로 내보낸다
pub fn paths_from_args(args: &[String], cwd: &Path) -> Vec<PathBuf>; // 첫 인자(실행 파일) 제외, '-'로 시작하는 것 제외, 상대 경로는 cwd 기준
```
- 순서: `run()` 첫 줄 `bitgeul_core::env::scrub_rhwp_env()`. 플러그인은 **single-instance를 맨 먼저** 등록(플러그인 문서). 콜백 `|app, argv, cwd|`에서 `open_paths(app, core, paths_from_args(&argv, cwd))`, 그리고 주 창을 앞으로(`set_focus`).
- 시작 인자: `setup`에서 `std::env::args()`로 `open_paths`. 화면이 아직 없어도 문서는 `DocManager`에 들어가므로, 화면은 시작할 때 `doc_list`로 받는다.
- 끌어 놓기: `on_window_event`에서 `WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. })` → `open_paths`. 화면의 놓는 자리 빛은 `native.ts`가 JS `getCurrentWindow().onDragDropEvent`의 `over`/`leave`(이름 확인 필요: 문서에는 'over', 'drop', 그리고 취소)만 듣고 경로는 쓰지 않는다.
- macOS: `.build(...)?.run(|app, event| if let RunEvent::Opened { urls } = event { … url.to_file_path() … open_paths })` (`#[cfg(target_os = "macos")]`).
- 대화 상자: `app.dialog().file().add_filter("한글 문서", &["hwp", "hwpx"]).blocking_pick_files()`를 `spawn_blocking` 안에서. 결과 `FilePath::into_path()`. — **확인 필요**: tauri-plugin-dialog 2의 Rust API 이름(`DialogExt`, `blocking_pick_files`, `FilePath::into_path`)을 Context7 `/tauri-apps/plugins-workspace`에서 다시 확인하고 쓴다.
- `native.ts`: `export function onDocsAdded(cb)`, `export function onDragHover(cb: (over: boolean) => void): () => void`. 브라우저에서는 빈 해제 함수. `backend.ts`의 `onDocsAdded`가 이것을 쓴다.

- [ ] **Step 1: 시험 먼저** (`src-tauri/src/open.rs` 단위 시험): `paths_from_args(["bitgeul","a.hwp","--flag","/abs/b.hwpx"], "/home/u")` → `["/home/u/a.hwp", "/abs/b.hwpx"]`; `startup_args_are_listed_by_doc_list`: `Core`에 `open_paths`의 핵심 부분(이벤트 없이 `core.docs.open_path`)을 부른 뒤 `dispatch(core,"doc_list")`에 들어 있다.
- [ ] **Step 2~4:** 실패 → 구현 → `cargo test -p bitgeul` 통과, `pnpm tauri build --debug --no-bundle` 성공.
- [ ] **Step 5: 손 확인(xvfb):** `xvfb-run -a target/debug/bitgeul /tmp/f/four-pages.hwpx &` 뒤 5초, `import -window root docs/dev/m1-argv-open.png` — 쪽이 보인다(T11 전이면 껍데기 화면에 문서 상태만; 이 확인은 T16에서 다시 한다).
- [ ] **Step 6: 커밋** `"앱: 비동기 명령, 열기 대화 상자·끌어 놓기·실행 인자·단일 실행"`

---

### Task 11: 화면 잇기(탭, 처음 화면, 여는 중, 열기 실패)

**Files:**
- Modify: `ui/src/App.svelte`(실제 화면으로 다시 씀), `ui/src/lib/chrome/Welcome.svelte`(글: 아래), `ui/src/lib/chrome/DocPills.svelte`(필요하면 `status` 글만)
- Create: `ui/src/lib/chrome/OpeningCard.svelte`, `ui/src/lib/chrome/OpenError.svelte`, `ui/src/lib/keys.ts`(+`.test.ts`)

**Interfaces:**
- Consumes: `DocsStore`(T2), `DocView`(T9), `stageGlyphs`(T9), `native.ts`(T10, 없으면 빈 구현으로 시작).
- Produces:
```ts
// keys.ts
export type KeyAction = 'next' | 'prev' | 'close' | 'open' | { index: number } | 'zoomIn' | 'zoomOut' | 'zoomReset';
export function keyAction(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'isComposing'>, isMac: boolean): KeyAction | null;
// Ctrl+Tab 다음, Ctrl+Shift+Tab 앞(맥도 Ctrl), Cmd/Ctrl+1~9, Cmd/Ctrl+W 닫기, Cmd/Ctrl+O 열기, Cmd/Ctrl+= - 0. isComposing이면 null.
```
- 화면 상태:
  1. 열린 문서 없음 → 지금의 처음 화면(`Welcome`, 왼쪽 위 알약 "빛글 · 열린 문서가 없습니다"). "문서 열기" 단추와 놓는 자리가 `store.openDialog()`. 놓는 자리는 끌어 놓기 중 빛난다(`onDragHover`). 아래 "기본 앱으로 쓰기" 물음 막대는 **M1에서 숨긴다**("정할 것 U3"). Welcome 글의 "hwp, hwpx, odt"는 "hwp, hwpx"로("정할 것 U4", 결정 전 기본값).
  2. 여는 중 → 종이 자리에 `OpeningCard`: 2초 전에는 아무것도 띄우지 않고(빠른 문서는 깜빡임 없이), 2초부터 "큰 문서를 여는 중입니다 · {초}초"와 "취소 Esc" 단추. 취소 = `store.close(id)`.
  3. 실패 → `OpenError` 카드(시안 `penpot-aurora-error.png`의 호박색 테두리 카드 모양): 굵은 줄 "{파일 이름}을(를) 열지 못했습니다", 둘째 줄 `error.message`, 단추 "다른 문서 열기"(Enter)·"닫기"(Esc). 알약은 남는다.
  4. 준비됨 → `DocView`. 무대 큰 글자 `stageGlyphs(이름, 쪽, 전체)`.
- 알약: `DocPills`에 `tabs`를 `PillDoc`으로(`status`: 여는 중 "여는 중", 실패 "열지 못함", 준비됨이면 `"{n}쪽"`). 바뀐 곳 섬(`Island`)은 M1에서 숨긴다.
- 입력 막대: 보인다. M1에서 Enter는 아무 일도 하지 않고 막대 아래 한 줄 "고치기는 다음 판에 들어갑니다"(3초)를 띄운다. — "정할 것 U5".
- 키: `window` keydown에서 `keyAction`. 입력 막대에 글쇠가 있을 때도 Ctrl/Cmd 조합은 동작.

- [ ] **Step 1: 시험 먼저** `keys.test.ts`(맥/비맥 각 조합, 조합 중 null), 그리고 `App` 상태 전환은 T15 Playwright가 맡는다.
- [ ] **Step 2~4:** 실패 → 구현 → `pnpm -C ui test && pnpm -C ui check`.
- [ ] **Step 5:** `pnpm dev:web` 뒤 `http://127.0.0.1:5173/?open=four-pages.hwpx`(브라우저 전용 매개변수: `isTauri()`가 아니면 `backend.devOpenPath`)로 열리는지, `?open=encrypted.hwpx`에서 실패 카드가 뜨는지 눈으로 본다. `?demo=doc`가 예전 견본 화면을 그대로 보이는지.
- [ ] **Step 6: 커밋** `"화면: 문서 탭·처음 화면·여는 중·열기 실패 연결"`

---

### Task 12: 표본 묶음 돌리기와 성능 재기 도구

**Files:** Create `crates/bitgeul-core/examples/{make_fixtures.rs, corpus.rs, perf.rs}`, `crates/bitgeul-core/tests/corpus.rs`; `Cargo.toml`에 `[[example]] required-features = ["testkit"]`(make_fixtures만)

**Interfaces:**
- `cargo run -p bitgeul-core --features testkit --example make_fixtures -- <dir>`: `testkit::write_fixture_dir`.
- `cargo run --release -p bitgeul-core --example corpus -- [dir]` (dir 없으면 `BITGEUL_CORPUS_DIR`): `.hwp`/`.hwpx`를 재귀로 모아 **문서마다 `DocManager`의 작업 스레드 길로**(앱과 같은 스택 크기·`catch_unwind`) 연다. 문서마다 열기 시간, 쪽 수, 0쪽 SVG 시간, 결과 code를 `target/corpus/report.csv`(열: `path,bytes,format,result,open_ms,pages,first_svg_ms`)에 쓰고 요약(성공률, panic 수, code별 수, 열기 시간 중앙값·90%·99%·최대)을 출력. 문서 하나에 `BITGEUL_CORPUS_TIMEOUT_S`(기본 180초)를 넘으면 그 문서는 보고서에만 쓰는 표시 `TIMEOUT`(ErrorCode가 아님)으로 적고 `close`한 뒤 다음으로 간다(작업 스레드는 버린다). 종료 코드: panic 0, 성공률 ≥ 99%면 0.
- `cargo run --release -p bitgeul-core --example perf -- <file>...`: 파일마다 새 프로세스가 아니라 한 프로세스에서 차례로: 열기 ms, 첫 쪽 SVG ms, 전 쪽 SVG 합계 ms, 열기 뒤 RSS 증가, 전 쪽 그린 뒤 RSS 증가, trim 뒤 RSS(리눅스 `/proc/self/status`의 VmRSS·VmHWM; 맥은 `getrusage` ru_maxrss만). JSON 한 줄씩 출력.
- `tests/corpus.rs`: `#[ignore]`, `BITGEUL_CORPUS_DIR`이 없으면 바로 통과. 있으면 `corpus` 예제와 같은 함수를 불러 panic 0을 단언.

- [ ] **Step 1: 시험 먼저:** `corpus` 핵심 함수 `run_corpus(files, timeout) -> CorpusSummary`에 testkit 폴더(10개 파일)를 주면 성공 4(4쪽 hwp·hwpx, 120쪽, 한글 이름), panic 0, code별 수가 `ENCRYPTED 1, EMPTY_FILE 1, UNSUPPORTED_FORMAT 2, DRM_PROTECTED 1, CORRUPT 1`.
- [ ] **Step 2~4:** 실패 → 구현 → 통과. 그리고 이 기계에서 표본 전체를 돌려 결과 요약을 커밋 메시지 본문에 붙인다(`BITGEUL_CORPUS_DIR=/tmp/claude-0/s/433736734340/scratchpad/rhwp_src/repo/samples`). 기대: rhwp-확인 2절과 같은 2,168/2,171(실패 3은 ENCRYPTED).
- [ ] **Step 5: 커밋** `"표본 묶음 돌리기와 성능 재기 도구"`

---

### Task 13: 네트워크로 나가지 않음 증명

**Files:** Create `clippy.toml`(저장소 루트), `scripts/check-no-network.sh`; Modify `.github/workflows/ci.yml`(우분투에 `strace` 설치 후 스크립트, clippy 단계 `cargo clippy --workspace --all-features -- -D warnings`)

**Interfaces:**
- `clippy.toml`:
  ```toml
  disallowed-methods = [{ path = "rhwp::renderer::native_webfonts::prepare", reason = "M1 앱은 네트워크를 쓰지 않는다" }]
  disallowed-types = [{ path = "ureq::Agent", reason = "네트워크는 핵심부 네트워크 모듈(M4)만" }]
  ```
  (`disallowed-types`에 바깥 크레이트 타입을 직접 의존하지 않을 때 동작하는지 **확인 필요**: 시험으로 일부러 부르는 코드를 넣어 clippy가 막는지 보고 지운다.)
- `scripts/check-no-network.sh [dir]`: `make_fixtures`로 폴더를 만들고(인자가 없으면), `strace -f -qq -e trace=connect,sendto,sendmsg -o target/strace.log target/release/examples/corpus <dir>`를 돌린 뒤 `AF_INET`/`AF_INET6`이 한 줄이라도 있으면 그 줄을 찍고 실패. `AF_UNIX`는 허용(로케일·nscd). 개발 서버·앱은 대상 밖(개발 서버는 127.0.0.1 듣기만).
- 문서화: `docs/dev/rhwp-확인.md`는 고치지 않는다. 결과는 T17의 `docs/dev/M1-측정.md`에 들어간다.

- [ ] **Step 1: 시험 먼저:** 스크립트가 실제로 잡는지 — 시험 삼아 `curl https://example.com`을 strace 아래 돌리면 실패해야 한다(스크립트에 `--self-test` 인자).
- [ ] **Step 2:** testkit 폴더와(가능하면) 표본 전체로 돌려 통과.
- [ ] **Step 3: 커밋** `"네트워크로 나가지 않음을 strace와 clippy로 확인"`

---

### Task 14: 글꼴 공급(T3 권고 따름)

**Files:** T3 권고에 따라 정한다. 기본 모양: Create `ui/src/lib/theme/docfonts.css`(+ `ui/scripts/gen-fonts.py`에 문서 글꼴 항목 추가 또는 별도 생성기), Modify `ui/src/main.ts`(import 한 줄), `src-tauri/tauri.conf.json`(`bundle.linux.deb.depends` 또는 `recommends` — Tauri가 recommends를 지원하는지 **확인 필요**).

**Interfaces:** `@font-face`의 `font-family`는 rhwp 대체 목록에 있는 이름 그대로(T3 표). `font-display: swap` 대신 `block`(쪽이 다른 글꼴로 그렸다가 바뀌는 깜빡임을 피함) — T3 실험 결과로 확정.

- [ ] **Step 1: 시험 먼저:** Playwright 한 장면(T15가 아직이면 이 작업이 `ui/e2e/fonts.spec.ts` 하나를 만든다): 4쪽 문서를 열고 `document.fonts.check('16px "Noto Serif KR"')`(또는 권고한 이름)가 true, 쪽 SVG 첫 `<text>`의 `getComputedStyle(...).fontFamily`가 rhwp 목록이다.
- [ ] **Step 2~3:** 구현 → 시험 통과, `pnpm -C ui build`의 `dist` 크기 증가를 커밋 메시지에.
- [ ] **Step 4: 커밋** `"문서 글꼴 공급"`

---

### Task 15: 브라우저 길 시험(Playwright)

**Files:** Create `ui/playwright.config.ts`, `ui/e2e/open.spec.ts`, `ui/e2e/tabs.spec.ts`, `ui/e2e/view.spec.ts`, `.github/workflows/e2e.yml`; Modify `ui/package.json`(`@playwright/test`, 스크립트 `"e2e": "playwright test"`)

**Interfaces:** `webServer` 둘: (1) `cargo run -p bitgeul-devserver`(환경 `BITGEUL_FIXTURE_DIR=../target/fixtures`, 그 전에 `make_fixtures`), 포트 8787 대기; (2) `pnpm dev`(5173). 브라우저 chromium(로컬은 `PW_CHANNEL=chrome`이면 설치된 크롬). 테마 두 개를 `?theme=aurora|holo`로 각각 한 번씩.

장면(이름 그대로):
- `open.spec.ts`: `opens four-pages.hwpx and shows page 1`(종이에 `svg text`가 1개 이상, 큰 글자 `1/4`), `encrypted shows error card with message`(규약 문구), `garbage shows unsupported`, `empty shows empty`, `cancel slow open`(개발 서버에 `BITGEUL_TEST_OPEN_DELAY_MS`를 읽는 시험 훅이 필요하면 T8 작업자에게 넘기지 말고 이 작업에서 `devserver`에 `#[cfg(debug_assertions)]` 훅으로 더한다 — 파일 겹침 없음, T8 이후이므로).
- `tabs.spec.ts`: 두 문서 열기 → 알약 2개, 둘째 활성; `Control+Tab`으로 첫째; `Control+w`로 닫기 → 하나 남음; 같은 파일 다시 열기 → 알약 수 그대로.
- `view.spec.ts`: `long-120.hwpx`에서 끝까지 스크롤하며 DOM의 `svg` 개수가 늘 `KEEP_SVG_PAGES + 보이는 쪽` 이하, 큰 글자가 `120/120`; `Control+=` 두 번 뒤 종이 폭이 `1.21±0.01`배; 새로 고침 없이 확대 중 쪽 번호 유지; `mixed sizes`는 testkit에 가로 쪽 문서가 없으면 건너뛰고 T17에 남긴다(가로 쪽 픽스처 만들기는 **확인 필요**: rhwp에 쪽 방향을 바꾸는 공개 API가 있는지 `document_core` 소스에서 찾는다).
- CSP 위반 0: 각 장면 끝에 `page.on('console')`로 모은 `Content Security Policy` 오류가 없다(브라우저 길은 Vite 개발 서버라 Tauri CSP가 없으므로, `vite.config.ts`의 `server.headers`에 같은 CSP를 넣어 맞춘다 — 이 작업이 `vite.config.ts`를 고친다. connect-src에는 `http://127.0.0.1:8787`을 더한다).

- [ ] **Step 1:** 시험을 쓰고 지금 상태에서 돌려 실패를 확인(T11 전이면 기다린다).
- [ ] **Step 2:** 시험을 통과시키는 데 필요한 화면 고침은 **하지 않는다**. 실패는 해당 작업(T9/T11) 담당에게 돌려보낸다. 이 작업은 시험과 설정만 만든다.
- [ ] **Step 3:** `pnpm -C ui e2e` 통과(로컬), `e2e.yml`이 우분투에서 돈다.
- [ ] **Step 4: 커밋** `"브라우저 길 시험: 열기·탭·쪽 보기"`

---

### Task 16: 앱 창 촬영과 deb 설치 뒤 열기 확인

**Files:** Create `scripts/shot-app.sh`; Modify `.github/workflows/ci.yml`(우분투: deb 설치 → `shot-app.sh` → 그림을 artifact로 올림), `scripts/check-deb.sh`(열기 확인 단계 추가)

**Interfaces:** `scripts/shot-app.sh <실행파일> <문서> <출력.png> [theme]`: `xvfb-run -a -s "-screen 0 1440x900x24"`로 앱을 문서 인자와 함께 띄우고, 창이 뜰 때까지 최대 15초 기다린 뒤(`xdotool search --name 빛글`이 있으면 쓰고, 없으면 5초 고정 — **확인 필요**: CI에 xdotool 설치) `import -window root`. 테마는 `VITE_BITGEUL_THEME`가 빌드 때 값이라 촬영용 빌드를 테마별로 한 번씩 한다(기존 방식, `main.ts` 주석).

- [ ] **Step 1:** 4쪽 문서와 암호 문서로 두 장씩(오로라·홀로그램) 찍어 `docs/dev/m1-app-{aurora,holo}-{doc,error}.png`로 저장, 눈으로 시안(`penpot-aurora-edit.png`의 종이·알약 자리)과 비교한 소감을 커밋 메시지에.
- [ ] **Step 2:** `check-deb.sh`에 "설치한 앱으로 4쪽 문서를 인자로 열어 찍은 그림의 가운데 400×400 영역에 흰색이 60% 이상"(종이가 떴다는 최소 증거, `convert … -format %[fx:mean] info:`) 단계를 더한다.
- [ ] **Step 3:** WebKitGTK의 Ctrl+휠·핀치 이벤트 확인(T9 "확인 필요"): 디버그 빌드에 `?debugwheel=1`일 때 `wheel` 이벤트를 `console.log`하는 임시 코드를 넣어 xdotool로 Ctrl+휠을 보내 기록을 확인하고 지운다. 결과를 T17 보고에.
- [ ] **Step 4: 커밋** `"앱 창 촬영과 deb 설치 뒤 열기 확인"`

---

### Task 17: M1 검토와 측정 보고

**Files:** Create `docs/dev/M1-측정.md`

- [ ] **Step 1:** 전체 가지를 검토한다(superpowers:requesting-code-review 방식): 규약 절과 Rust·TS 타입이 같은가, 경로가 화면부에서 오는 길이 남아 있지 않은가(`grep -rn "doc_open_path" src-tauri ui/src` — 개발 길 외에 없어야), CSP, `catch_unwind` 범위, 작업 스레드 스택, `RHWP_` 지우기, clippy 규칙.
- [ ] **Step 2:** 측정(이 기계 4코어, 그리고 CI 맥 한 번): `perf` 예제로 testkit 4쪽·120쪽, 표본 중 10쪽 안팎 공문 3개, 100쪽 안팎 1개, 215쪽, 383쪽 문서 → 열기·첫 쪽·RSS 표. 앱 전체 RSS는 xvfb 앱에 문서 1개·10개를 열고 `ps -o rss`(WebKit 자식 프로세스 합산 — `WebKitWebProcess` 포함). PRD 기준과 나란히 적고 넘는 항목은 원인 가설.
- [ ] **Step 3:** 스크롤 매끄러움: Playwright에서 120쪽을 2초 동안 끝까지 스크롤하며 `requestAnimationFrame` 간격을 모아 60/45장 기준 비교. 못 지키면 "그리기 길 판단"의 LayerTree 전환 조건에 해당하는지 판정.
- [ ] **Step 4:** 남은 위험과 M2로 넘길 것 목록. 커밋 `"M1 검토와 측정 보고"`.

---

## M2 이후 개요 (한 쪽)

| 단계 | 내용 | 가장 큰 위험 하나 |
|---|---|---|
| M2 편집 기본과 hwp 저장 | 덧그림 층(커서·선택·조합 글자)을 먼저 그리고 핵심부 결과를 뒤따라 반영. 연속 입력을 묶어 한 번만 조판. 한글 입력 조합(rhwp `NativeEditor`의 compose begin/update/commit 또는 우리 명령). 되돌리기(묶음 단위). `DocWorker`에 편집 Job·`rev` 올림, 바뀐 쪽만 다시 받기. hwp 원본 보존 저장(rhwp 출력의 레코드를 문단 단위로 원본과 바꿔 끼우고 `/RhwpLineSegTags` 빼기, DocInfo 보존), 임시 파일 뒤 바꿔치기, 자동 저장, 외부 변경 감지 | 글자 하나 넣을 때 문서 전체를 다시 조판하는 비용(215쪽 140ms, 수식 많은 23쪽 3초). 덧그림과 묶기로 가리지 못하는 문서가 있다. 증분 조판을 rhwp에 기여할지가 일정의 갈림길 |
| M3 hwpx 보존·표·그림·찾기 | hwpx 원본 XML을 문단 요소 단위로 잘라 두고 고친 문단만 rhwp 출력에서 옮겨 붙이는 패치 층, `META-INF/rhwp-byte-alpha` 빼기, zip 항목 순서·압축 방식 보존. 표 칸 글, 그림 넣기·옮기기, 찾기·바꾸기(입력 막대) | 저장한 hwpx를 한컴 한글이 오류 없이 여는지 — 이 환경에 한컴 한글이 없다. 대조용 윈도우 기계가 필요 |
| M4 마크다운·두 쪽/모두 보기·인쇄·PDF | pulldown-cmark 원문 지도, 확대에 따른 보기 자동 전환(r 경계 0.45/0.55/0.18/0.22), 축소 그림, PDF(svg2pdf 길 vs Skia 직접 길 결정, Skia 켜면 +12MB·빌드 때 GitHub에서 Skia 받음), 앱 안 인쇄 카드·시스템 인쇄 | 미지원 요소 하나가 문서 전체 PDF를 막는다(71쪽 명세서) — 쪽 단위로 대체 그림을 넣는 길이 필요 |
| M5 AI 도움 | 키 보관(keyring), 네트워크 모듈(허용 주소 목록 하나), 가림 규칙, 정해진 형식의 제안 → 편집 명령, 지시 숨긴 문서 시험 | 문서 속 숨은 지시(프롬프트 주입). 제안 형식을 좁혀도 사용자가 무심코 반영하는 위험 |
| M6 녹음·전사·요약 | cpal, whisper-rs, VAD, Opus 보관, 모델 내려받기와 해시 확인, 요약과 근거 잇기 | 설치 파일 크기와 기준 컴퓨터(8GB, 내장 그래픽)에서 실시간 전사 지연 3초 |
| M7 ODT·설치 마무리·아이콘 | ODT 모듈, 서명·공증, 업데이트, 모두 제거, 파일 연결 묻기, 아이콘 '빛 틈' | 설치 파일 30MB 목표: rhwp만 26.8MB라 지금 길로는 지킬 수 없다. 목표를 바꾸거나 rhwp 기능을 깎는 포크가 필요 |

## 정할 것

### 조율자가 정할 것

| # | 질문 | 선택지 | 권고 |
|---|---|---|---|
| C1 | 열기 취소가 스레드를 못 멈춘다. 132초짜리를 취소해도 CPU 한 코어를 끝까지 쓴다 | (가) M1은 결과만 버림(이 계획) (나) 열기를 자식 프로세스에서 하고 죽임 — 문서가 그 프로세스에 살아야 하므로 구조가 크게 바뀜 (다) rhwp에 취소 토큰 기여 | (가). 동시 열기 2개 제한과 함께. (다)를 M2 위험 목록에 올림 |
| C2 | rhwp 쪽 캐시 비우기를 공개 setter 두 번으로 우회 | (가) 우회 + 시험으로 고정(이 계획) (나) `[patch.crates-io]` 포크로 `clear_render_caches()` 공개 | (가). rhwp에 공개 함수를 요청하는 이슈를 낸다. 0.9.3 이상으로 올릴 때 다시 본다 |
| C3 | HWP 3.x·HML도 열 것인가(PRD는 "다음") | 연다 / 막는다 | 연다(보기만, rhwp가 이미 연다. 저장이 생기는 M2에서 "hwpx로 바꿔 저장" 규칙을 붙인다) |
| C4 | 동시에 여는 문서 수 `OPEN_SLOTS` | 1 / 2 / 코어 수 | 2. 메모리 순간 치솟음(기술 문서)과 느린 문서 하나가 줄을 막는 것 사이 타협 |
| C5 | `ureq`가 빌드에 남는다(aws-lc-sys C 빌드 포함) | 둔다 / 포크로 선택 기능화 | M1은 둔다(strace로 증명). 크기 목표(M7) 때 포크를 다시 본다 |
| C6 | 개발 서버의 `doc_open_path`를 배포 앱에도 둘 것인가 | 없음(이 계획) | 없음. 화면부가 경로를 보내는 길은 개발 서버에만 |
| C7 | SVG 정화를 어디서 | 화면부 TS(이 계획) / 핵심부 Rust | 화면부. DOMParser가 실제 파서와 같은 결과를 주고, 의존을 늘리지 않는다. 핵심부에는 크기 상한(쪽 SVG 32MB 넘으면 `RENDER_FAILED`)만 둔다 — T1에 넣는다 |

### 사용자가 정할 것 (제품에 드러남)

| # | 질문 | 선택지 | 권고 |
|---|---|---|---|
| U1 | 배포용 HWP5(복사·편집 막힘)를 **보기만이라도** 열 것인가. rhwp는 열 수 있다 | (가) PRD대로 열지 않음 (나) 보기만 열고 "배포용 문서라 고칠 수 없습니다" 한 줄 | (가)를 기본으로 구현해 두고, 사용자가 원하면 상수 하나로 (나) |
| U2 | 문서를 열었을 때 종이 크기 | (가) 창 너비의 56%에 맞춤(글이 읽히는 크기, 쪽 일부만 보임) (나) 시안처럼 쪽 전체가 한눈에(A4 폭 480px, 10pt 글이 6px쯤으로 작음) | (가). 시안의 480px는 모양 시안이고, 실제 공문 글은 그 크기에서 읽기 어렵다 |
| U3 | 처음 화면의 "hwp, hwpx, odt 파일을 앞으로 빛글로 열까요?" 물음 | M1에서 숨김 / 보이되 단추가 설정만 기억 | 숨김. 기본 앱 바꾸기는 설치 마무리 단계(M7)에서 |
| U4 | M1은 odt를 못 여는데 처음 화면 글에 odt가 있다 | 글에서 odt를 뺐다가 ODT 단계에서 되돌림 / 그대로 | 뺀다 |
| U5 | M1의 입력 막대 | 보이되 "고치기는 다음 판에" 안내 / M1에서 숨김 | 보이게 둔다(화면 정체성). 안내 한 줄 |
| U6 | 오류 문구(명령 규약 절의 표) | 표대로 / 고쳐 줌 | 표대로 시작, 사용자가 읽고 고침 |

### 결정 (조율자, 2026-12-15)

- C1~C7은 모두 권고대로 한다. 단 C2의 "rhwp에 이슈를 낸다"는 바깥 저장소에 글을 올리는 일이라 사용자가 승인하기 전에는 하지 않는다.
- U1: 사용자 답을 기다리는 중이다. 답이 올 때까지 (가)로 구현하되 상수 하나로 (나)로 바꿀 수 있게 둔다.
- U2: (가). 열면 글이 읽히는 크기(창 너비의 56%)로 맞추고, 축소하면 쪽 전체가 보인다. 시안과 달라지는 점이라 사용자에게 알린다.
- U3: 숨긴다. U4: 처음 화면 글에서 odt를 뺀다(ODT 단계에서 되돌린다). U5: 입력 막대는 보이게 두고 안내 한 줄. U6: 표대로 시작한다.

### 결정: 문서 글꼴 (조율자, 2026-12-15, `docs/dev/글꼴-조사.md`를 읽고)

- T14는 조사 문서 7절의 권고대로 한다. 이 계획서 T14의 `'Noto Serif KR'` 가정은 버린다(명조 목록에서 `Batang`보다 뒤라 싣는 뜻이 없다).
- 싣는 것: Pretendard 400·700(저자가 낸 woff2 그대로), 구글 폰트판 Batang·Gulim·Dotum의 한글 부분집합 400, `GulimChe`는 Gulim 파일의 별칭. 합 약 2.4MB.
- 조율자가 원문으로 다시 확인한 것: `google/fonts`의 `ofl/{batang,gulim,dotum}/OFL.txt`와 `METADATA.pb`가 SIL OFL 1.1, 저작권 줄에 예약 글꼴 이름 없음, 추가일 2024-05-15. Pretendard는 OFL 1.1이고 예약 이름 `Pretendard`가 있어 파일을 바꾸지 않고 싣는다.
- 부분집합 woff2 세 개는 만드는 스크립트와 함께 저장소에 둔다(빌드 때마다 만들지 않는다). 글꼴마다 OFL 원문과 저작권 줄을 앱과 deb에 함께 싣는다.
- deb에는 `Recommends: fonts-noto-cjk`. `@font-face`는 `font-display: block`, 쪽을 보이기 전에 `document.fonts.load()`로 미리 부른다.
- 남은 확인: OFL 공식 FAQ의 부분집합 해석, 맥(WKWebView)에서의 동작, 굵게 합성 모양, 굴림체용 고정폭 글꼴. 배포 전 사용 조건 확인 목록에 넣는다.

## 확인하지 못한 것 (작업 안에 확인 방법을 적어 둠)

- macOS: rhwp 빌드, `malloc_trim`에 해당하는 메모리 반환(`malloc_zone_pressure_relief` 후보), `RunEvent::Opened`, 기본 한글 글꼴 이름(T3·T10·T17).
- WebKitGTK에서 Ctrl+휠·핀치 이벤트 모양(T16), 인라인 SVG가 `@font-face` 글꼴을 쓰는지(T3).
- `tauri-plugin-dialog` 2의 Rust API 정확한 이름(T10), deb `recommends` 지원(T14), hwp/hwpx MIME 이름(T4).
- clippy `disallowed-types`가 간접 의존 타입에 듣는지(T13).
- 가로 쪽이 섞인 시험 문서를 rhwp로 만들 수 있는지(T15).
- WebKit 프로세스를 포함한 앱 전체 메모리(T17).

---

## 부록 A. SVG 표본 훑기 결과

스크래치 도구로 rhwp 0.9.2 `render_page_svg_native`를 돌린 결과다(도구: `/tmp/claude-0/s/433736734340/scratchpad/plan/svgscan/src/main.rs`, `src/bin/elems.rs`).

**위험 요소 훑기** — 열린 2,168개 문서 × 앞 3쪽 = 3,949쪽:
- `<script`, `<foreignObject`, `<a `, `javascript:`, `on…=` 처리기, `<iframe`, `<!DOCTYPE`/`<!ENTITY`, `<use`: **0건**.
- `href`가 `data:`나 `#`가 아닌 것(바깥 주소·파일 경로): **0건**.
- `<style>` 요소와 `@font-face`: 1쪽(`samples/render-p35-font-native-bitmap.hwpx`). 문서에 든 글꼴을 rhwp가 SVG 안에 넣는 경우로 보인다. 정화는 `<style>`을 지우므로 그 쪽은 대체 글꼴로 그려진다(받아들임, T17에 기록).
- 쪽 SVG 크기: 평균 313,581B, **최대 24,656,002B**(그림이 base64로 들어간 쪽). → 핵심부에 쪽 SVG 32MiB 상한(C7).

**요소·속성 목록** — 표본 3개마다 1개(721쪽)의 0쪽:
- 요소: `svg g defs clipPath mask filter feColorMatrix marker rect line path polygon polyline circle ellipse text image linearGradient radialGradient stop`. T7의 허용 목록은 이것에 `tspan title desc`만 더한다. 그 밖은 지운다.
- 속성: `x y x1 y1 x2 y2 cx cy r rx ry fx fy width height d points transform viewBox preserveAspectRatio overflow id class clip-path mask filter marker-start marker-end markerWidth markerHeight markerUnits refX refY orient maskUnits gradientUnits offset stop-color fill fill-opacity stroke stroke-width stroke-dasharray stroke-linecap stroke-linejoin stroke-miterlimit stroke-opacity opacity paint-order font-family font-size font-style font-weight dominant-baseline text-anchor textLength lengthAdjust href xlink:href style type values xml:space xmlns xmlns:xlink`과 `data-rhwp-*`, `data-ole-chart-presentation`.
- `<image href="data:…">`의 형식: png 545, jpeg 122, gif 7, **svg+xml 5**. SVG를 `<image>`로 넣은 것은 브라우저가 그림으로만 그린다(스크립트·바깥 자원 없음). 그래서 T7은 `<image>`의 `data:image/svg+xml`은 허용하고, 그 밖의 요소에서는 허용하지 않는다.
- 쪽당 `<text>` 수: 중앙값 131, 90%값 754, 최대 4,813. 화면에 쪽 몇 장만 두는 쪽 가상화가 필수인 근거다.
- `textLength`+`lengthAdjust`가 글자 묶음마다 붙는다(44,237건). 대체 글꼴로 그려도 글 줄의 폭은 rhwp가 잰 폭에 맞춰진다.

**문서가 요구하는 글꼴(SVG `font-family` 첫 이름, 글자 묶음 수 기준 상위)** — T3의 출발점:
맑은 고딕 249k, 함초롬바탕 160k, 휴먼명조 151k, 한양신명조 120k, 바탕 103k, 굴림체 92k, HY신명조 85k, 한컴바탕 67k, 한양중고딕 55k, HyhwpEQ(수식) 29k, 바탕체 27k, 함초롬돋움 27k, 돋움체 25k, HY중고딕 24k, Palatino Linotype 24k, 굴림 23k, Haansoft Dotum 22k, 돋움 22k, 한컴돋움 18k, Times New Roman 14k, HY헤드라인M 14k. 대체 목록은 명조 계열이 `…,'Nanum Myeongjo','AppleMyungjo','Noto Serif KR','Noto Serif CJK KR',…,serif`, 고딕 계열이 `…,'Apple SD Gothic Neo',…,'Noto Sans KR','Noto Sans CJK KR','Pretendard',…,sans-serif`, 굴림체 계열이 `'GulimChe','굴림체','D2Coding','Noto Sans Mono',…,monospace`로 끝난다.
