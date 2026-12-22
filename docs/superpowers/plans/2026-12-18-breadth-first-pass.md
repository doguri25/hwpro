# 빛글 "얕게 한 바퀴" 계획 — 남은 기능을 얇게, 아이콘·서명까지

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. 이 계획은 일부러 짧다. 과제마다 Files·Interfaces·시험 이름만 적었고, 코드 몸통은 작업자가 쓴다.

**Goal:** 남은 기능(아이콘·설치·서명, PDF·인쇄·여러 쪽 보기, 마크다운, AI 도움, 녹음·전사·요약, ODT)을 저마다 "처음부터 끝까지 한 번 해낼 수 있는 가장 얇은 모양"으로 한 바퀴 만들어, 받아서 깔고 써 볼 수 있는 데모를 낸다.

**Approach:** 기능마다 기술문서가 이미 고른 접근의 **첫 단계만** 만든다. 공용 파일(`commands.rs`·`protocol.rs/ts`·`App.svelte`·`session/*`)은 맨 앞 준비 과제 P0이 기능별 자리(하위 명령 모듈, 오류 코드, `/` 명령 종류, 카드 층, 설정 섬)를 한 번에 파 두고, 뒤 과제는 자기 모듈 파일만 채우고 공용 파일에는 한두 줄만 더한다. 깊은 보강(예외, 큰 문서 성능, 세부 옵션, 접근성, 큰 e2e)은 모두 "두 번째 바퀴"로 미룬다.

**근거 문서:** `docs/PRD.md` — "형식별 지원", "쪽과 문서"(인쇄·PDF·여러 쪽 보기), "인쇄와 PDF의 한계", "마크다운", "기능: AI 도움", "기능: 녹음 메모·실시간 전사·AI 요약", "앱 아이콘", "설치·업데이트·제거". `docs/기술문서.md` — "ODT 처리", "마크다운 처리", "여러 쪽 보기", "인쇄와 PDF", "글꼴", "AI 계층", "녹음·전사·요약", "저장"(키 보관·앱 데이터가 놓이는 곳), "설치·업데이트·제거", "보안과 개인정보", "시험". 형식 참고: `2026-12-18-m3g-history-fan.md`.

**전제:** main `287a6da`(M3g 기록 부채 마무리 직전). 지난 모습 마무리는 범위 밖(조율자가 따로 한다). 기록 부채 과제가 `session/*`·`App.svelte`를 더 고칠 수 있으므로, 공용 파일을 고치는 과제는 **시작할 때 그 파일을 다시 읽고 맞춘다.**

## 계획을 쓰며 확인한 사실 (2026-12-18, 소스·내려받아 둔 의존성 읽기)

| 확인한 것 | 결과 |
|---|---|
| 명령 입구 | `commands::dispatch`(commands.rs) 한 곳의 `match`. 개발 명령만 `name if name.starts_with("dev_") => dev::dispatch`로 갈라 둔다 → 같은 꼴로 기능별 하위 모듈을 둘 수 있다 |
| 형식 | `protocol::DocFormat { Hwp, Hwpx, Hwp3, Hml }`. 형식은 핵심부가 바이트로 판별(`DocEngine::open_owned`), 저장은 `session/save.rs`의 `save_one` → `preserve::merge`·`verify_units`·`verify`(hwp·hwpx 전용) |
| 오류 코드 | `ErrorCode`(protocol.rs) 한 열거. 문구는 `CmdError::new` 표에서만 나간다 |
| rhwp PDF | `DocumentCore::render_pages_pdf_native_with_report(&[u32], RenderProfile, &PdfExportOptions) -> SvgPdfExport{bytes, pages: Vec<SvgPdfPageReport{request_index, output_index, status}>}` 공개, `cfg(not(wasm32))`, **기능 플래그 없이** 들어온다(호환 길, svg2pdf). 쪽 상태 `SvgPdfPageStatus { EmbeddingEnabled, PathsRequested, PathsFallback, SkippedSubsetError }`. `PdfExportOptions { fallback_serif, fallback_sans, fallback_mono, equation_font, font_paths, embed_text }`. 기본 프로필은 `RenderProfile::Print`(`rhwp::paint::RenderProfile`). 직접 길(`*_direct_native*`)은 `native-skia` 필요 → 이번에 쓰지 않는다 |
| PDF와 네트워크 | 웹 글꼴 내려받기(`renderer::native_webfonts::prepare`)는 rhwp CLI(`src/cli/outputs/mod.rs`)에서만 부른다. PDF 길에서는 부르지 않는다 |
| HTML 붙이기 | `DocumentCore::paste_html_native(section, para, char_offset, html)` 공개. 마크다운·ODT 모델 짓기 후보 |
| 묶음 설정 | `tauri.conf.json`: 아이콘 `icons/icon.png` 하나(512×512), 대상 deb·app·dmg, 파일 연결 hwp(`application/x-hwp`)·hwpx(`application/hwp+zip`). 리눅스는 `tauri.linux.conf.json`의 `desktopTemplate`. tauri-utils 2.11.1에 `FileAssociation.exported_type`·`content_types`·`rank`, `MacConfig.signing_identity`·`entitlements`·`info_plist`, `DebConfig.files`·`post_install_script` 있음 |
| 아이콘 도구 | `@tauri-apps/cli` 2.13.1(본 저장소 `ui/node_modules`). CHANGELOG에 `tauri icon`이 SVG 입력을 받는다고 적혀 있다 |
| 워크플로 | `ci.yml`: 리눅스에서 `scripts/check-no-network.sh`(strace로 `corpus` 예제를 돌려 AF_INET·AF_INET6·이름 풀이 0건), deb 설치·실행·제거 확인(`check-deb.sh`), 맨 끝 clippy. `trial.yml`: deb(22.04·24.04)와 맥 겸용 dmg, 맥은 `APPLE_SIGNING_IDENTITY: "-"`(임시 서명), SHA256은 실행 요약에만 |
| 네트워크 막는 규칙 | `clippy.toml`: `disallowed-methods`에 `rhwp::renderer::native_webfonts::prepare`, `disallowed-types`에 `ureq::Agent`("네트워크는 핵심부 네트워크 모듈만") |
| 잠금 파일에 있는 것 | `ureq` 3.6.0(rhwp가 끌어옴, MIT OR Apache-2.0, 기본 rustls+webpki-roots), `zip` 9.9.0(MIT, `raw_copy_file` 있음, `preserve/hwpx.rs`가 이미 씀), `quick-xml` 0.42.0(MIT, plist 경유 — 우리 크레이트 직접 의존 아님). **없는 것**: `pulldown-cmark`, `keyring`, `cpal`, `whisper-rs`, `hound`, `opus`, `rubato` → API는 작업자가 먼저 확인 |
| 화면 | `inputMode.ts`가 이미 "그냥 쓰면 AI(edit) · `/` 명령 · 따옴표 찾기"로 가른다. edit 갈래는 아직 하는 일이 없다. 제안 카드 `chrome/Suggestion.svelte`가 있으나 `App.svelte`는 쓰지 않는다. 단축키는 `keys.ts`(Ctrl/Cmd+Tab·1~9·W·O·N·S·F·확대, Alt+N), 모양 글쇠가 Ctrl+Shift+L·C·R·M과 Alt+Shift+여럿을 쓴다. 쪽 배치는 `view/layout.ts`(세로 한 줄, `ZOOM_MIN 0.25`) |
| 시안 | 저장소 `docs/design/`에는 `tokens.json`(테마 값: `gather`·`bars`·`waves`·`ringBase` 등)만 있고 그림 시안은 없다 → 남은 화면은 PRD·기술문서의 글을 따르고 기존 토큰만 쓴다 |

## 기술문서와 다른 점 (기술문서는 고치지 않는다)

1. **AI 계층 "공식 Rust SDK가 없으므로"** — 지금은 공식 Rust SDK(크레이트 `anthropic` 0.1 이상, 베타, 비동기, Rust 1.94.1 이상)가 있다(Claude API 안내 자료로 확인, 이 환경에 내려받혀 있지는 않다). 갈림길 G1.
2. **녹음 보관 형식 `audio.ogg`(Opus)** — 첫 바퀴는 `audio.wav`(16kHz 한 채널)로 둔다(갈림길 G2). 2시간 30MB 기준은 두 번째 바퀴에서 지킨다.
3. **기록 부채(지난 모습)** — 기술문서는 형식을 가리지 않지만, 기록 미리 보기는 `DocEngine::open_owned`(hwp·hwpx 판별)로 연다. 첫 바퀴는 md·odt 문서의 지난 모습을 **남기지 않는다**(받은 원본 보관은 한다).
4. **PDF 문서 정보 Producer** — 기술문서는 "앱 이름과 판만"이지만 rhwp 호환 길은 Producer를 rhwp로 쓴다. 첫 바퀴는 그대로 두고 "사용자 이름·컴퓨터 이름·임시 경로 없음"만 시험으로 지킨다.
5. **`tauri.conf.json` 설명 글**("열어 보는 워드프로세서")이 지금 기능보다 낡았다 → A1에서 고친다.

## Global Constraints

얇게 가도 줄이지 않는 것. 모든 과제가 지킨다.

1. **원본 서식 보존을 건드리지 않는다.** `preserve/*`의 병합·`verify_units`·`verify`와 그 시험을 고치거나 느슨하게 하지 않는다. hwp·hwpx 저장 길은 그대로다. 새 형식(md·odt)은 자기 모듈에 자기 검증을 둔다.
2. **사용자 자료를 잃지 않는다.** 모든 파일 쓰기(문서, PDF, 녹음 메타, 내려받은 모델)는 `fsio::stage`→다시 읽기→`commit` 또는 `fsio::write_atomic`으로 한다. 실패하면 원래 파일 그대로. PDF·인쇄용 임시 PDF도 같다. 모두 제거는 사용자 문서를 지우지 않는다.
3. **비밀 값은 운영체제 보안 저장소에만.** API 키는 화면→핵심부로 한 번 넘어가 저장소에 쓰이고, 어떤 명령 응답·오류·로그·이벤트·시험 스냅숏·화면 그림에도 나오지 않는다. 화면은 가린 점(`••••••••`)과 "저장됨"만 보인다. 시험은 `MemoryStore`와 가짜 키(`test-key-not-real`)만 쓴다.
4. **네트워크는 사용자가 시킨 AI 요청·모델 내려받기 때만.** 나가는 코드는 새 모듈 `bitgeul-core::net` 한 곳에만 두고, 허용 주소 목록(`api.anthropic.com`, 음성 모델 내려받는 곳 하나)만 연다. 문서 열기·고치기·저장·PDF·인쇄·키 없는 AI 명령·모델 없는 녹음은 소켓을 만들지 않는다 — X1의 `no_net_tour`를 strace 아래 돌려 지킨다. 시험의 가짜 AI 서버(127.0.0.1)는 `testkit` 기능에서만 허용 목록에 더한다. `clippy.toml`에 HTTP 입구를 막는 규칙을 더하고 `net` 모듈만 `#[allow]`.
5. **화면은 파일 경로를 다루지 않는다.** PDF 저장 자리, 모델 폴더, 녹음 폴더, 모두 제거 목록은 이름·종류·크기로만 보인다. 다른 자리 고르기는 Tauri 쪽 대화 상자 명령(Rust가 경로를 받음)으로 한다.
6. **화면 글은 한국어**, 코드 이름은 영어. 한국 전통풍 장식을 쓰지 않는다. 새 화면은 두 테마(오로라·홀로그램)의 기존 토큰(`glass*`, `accent`, `gather`, `bars`, `waves` 등)만 쓴다. 종이 안에는 효과를 넣지 않는다.
7. **새 의존성**은 MIT·Apache-2.0·BSD 계열(또는 그와 같은 느슨한 허가)만, 과제에 라이선스와 오프라인 빌드 여부(빌드 중 무엇을 내려받는가)를 적는다. 작업자가 크레이트를 더하기 전에 `cargo metadata`로 라이선스를 확인하고, GPL 계열이면 멈추고 조율자에게 알린다.
8. 작업자는 `cargo fmt`·`cargo clean`을 돌리지 않고, 자기 Files 밖을 고치지 않는다. 표본(남의 문서)을 저장소·시험에 넣지 않는다 — md·odt 시험 문서는 시험 코드가 만든다.
9. **공개 배포를 하지 않는다.** GitHub Release 게시, 태그 올리기, 공증된 파일 배포는 사람이 정한다. 워크플로는 수동 실행으로 묶음 파일(artifact)까지만 만든다.

## 첫 바퀴가 끝났다고 보는 기준

| 기능 | 해 보이면 끝 |
|---|---|
| A 아이콘·설치·서명 | 새 '빛 틈' 아이콘이 dmg·deb 앱과 프로그램 목록에 보이고, hwp·hwpx를 두 번 누르면 빛글로 열린다. `/설정`의 "빛글과 데이터 모두 제거"가 목록을 보이고 지운다. 수동 워크플로가 비밀 값이 있으면 서명·공증, 없으면 임시 서명 dmg와 SHA256(+GPG 서명) 붙은 deb를 만든다 |
| B PDF·인쇄·여러 쪽 | Ctrl+Shift+E → Enter로 원본 옆에 PDF가 생기고 글자가 선택된다. Ctrl+P → 프린터 고르고 Enter로 찍힌다. 화면을 줄이면 두 쪽, 더 줄이면 모두 보기, `/쪽`도 모두 보기 |
| C 마크다운 | .md를 열어 문단 글을 고치면 자동 저장되고, 고친 조각 밖은 바이트가 같다 |
| D AI | `/설정`에 키를 넣고, 글을 골라 입력 막대에 "더 공손하게"를 적으면 종이 위에 바뀔 곳과 제안 카드가 뜨고 Enter로 받고 Esc로 버린다 |
| E 녹음 | `/녹음`으로 시작·멈춤, 녹음 중 옆 패널에 글이 흐르고(모델을 받은 뒤), 멈춘 뒤 `/요약`으로 요약 카드 → "문서에 넣기" |
| F ODT | .odt를 열면 안내 한 줄이 뜨고, 문단 글을 고쳐 저장하면 고친 조각 밖은 바이트가 같고 다시 열린다 |

## 과제 차례와 나란히 표

| 묶음 | 과제 (앞선 과제) | 같이 돌 수 있는 이유 |
|---|---|---|
| 0 | **P0** 공용 자리 파기 | 혼자 돈다. 공용 파일을 모두 이 과제가 먼저 고친다 |
| 1 | A1(P0), A2(P0), B1(P0), B3(P0), C1(P0), D1(P0), D2(P0) | 파일이 겹치지 않는다: 아이콘·설정 파일 / 워크플로 / `engine/pdf.rs` / `view/layout.ts`·`DocView` / `markdown/` / `secret*` / `net/`·`ai/` |
| 2 | A3(D1), B2(B1), B4(B1·B2), C2(C1), D3(D1·D2), E1(P0) | A3는 `settings/WipeSection`·`wipe.rs`, B2는 `print.rs`, B4는 `ui/src/lib/export/`, C2는 `engine/build.rs`, D3는 `ui/src/lib/ai/`·`commands/ai.rs`, E1은 `rec/`·`src-tauri/src/audio.rs` |
| 3 | C3(C1·C2), E2(E1·D2), F1(C2) | `session/source.rs`·`markdown/write.rs` / `stt/` / `odt/read.rs` |
| 4 | C4(C3), E3(E2·D3), F2(F1) | `ui/src/lib/markdown/` / `ui/src/lib/rec/`·`ai/summary.rs` / `odt/write.rs` |
| 5 | F3(F2·C3), A4(C4·F3) | F3가 `session/source.rs`에 한 갈래 더함, A4는 묶음 설정·`check-deb.sh` |
| 6 | X1(모두) | 연기 시험 모음·`no_net_tour`·README |

겹침 줄이는 규칙(모든 과제): 핵심부 명령은 P0이 만든 `commands/<기능>.rs`의 `dispatch`에 쓰고 `commands.rs`는 건드리지 않는다. 오류 코드는 P0이 모두 미리 넣는다. 화면은 P0이 만든 `features/FeatureLayer.svelte`에 자기 카드 import 한 줄, `features/barCommands.ts`의 자기 갈래 하나만 채운다. `Cargo.toml`은 자기 의존 한 줄과 주석 한 줄만. 같은 공용 파일을 같은 묶음의 두 과제가 고치지 않게 위 표를 짰다.

---

## P0. 공용 자리 파기 (보통 · 큰 모델)

**Files:** 고칠 것 `crates/bitgeul-core/src/{commands.rs, protocol.rs, config.rs, lib.rs}`, `ui/src/lib/protocol.ts`, `ui/src/lib/chrome/commands.ts`, `ui/src/lib/keys.ts`, `ui/src/App.svelte`, `clippy.toml`. 만들 것(`commands.rs`는 옮기지 않고 그대로 두고 `#[path]`나 `mod commands { … }` 없이 `src/commands/` 하위 파일만 더한다 — 작업자가 모듈 배치를 확인) `crates/bitgeul-core/src/commands/{ext.rs, export.rs, md.rs, ai.rs, rec.rs, settings.rs}`(`ext` 밖 다섯은 각각 빈 `pub(super) fn dispatch(core,&str,Value) -> Option<Result<Value,CmdError>>`), `crates/bitgeul-core/src/{secret.rs, runner.rs}`, `ui/src/lib/features/{FeatureLayer.svelte, barCommands.ts, barCommands.test.ts}`, `ui/src/lib/settings/{SettingsIsland.svelte, sections.ts}`.

**Interfaces:**
- `commands.rs`의 `_ =>` 앞에 한 줄: `name => ext::dispatch(core, name, args).unwrap_or_else(|| Err(CmdError::new(ErrorCode::UnknownCommand)))` — `ext`는 `export → md → ai → rec → settings` 차례로 묻는다. 명령 이름 머리: `pdf_*`·`print_*`(export), `ai_*`·`secret_*`(ai), `rec_*`·`model_*`(rec), `wipe_*`·`settings_*`(settings).
- `secret.rs`: `pub trait SecretStore: Send + Sync { fn get(&self, k: SecretKey) -> Result<Option<Zeroizing<String>>, ErrorCode>; fn set(&self, k: SecretKey, v: &str) -> Result<(), ErrorCode>; fn delete(&self, k: SecretKey) -> Result<(), ErrorCode>; fn available(&self) -> bool; }`, `pub enum SecretKey { Anthropic }`, `pub struct MemoryStore`. (`Zeroizing` 대신 `String` + drop 시 덮어쓰기 함수로 시작해도 된다 — 새 의존을 피하려면.)
- `runner.rs`: `pub trait CmdRunner: Send + Sync { fn run(&self, prog: &str, args: &[&str], env_clear_keep: &[&str]) -> Result<RunOut{code, stdout, stderr}, ErrorCode>; }`, `SystemRunner`(자식 환경을 `LANG=C`·`PATH`만 두고 지운다), testkit의 `FakeRunner{script: Vec<(prog, RunOut)>, calls}`.
- `CoreConfig`에 `secret: Arc<dyn SecretStore>`(기본 `MemoryStore`), `runner: Arc<dyn CmdRunner>`(기본 `SystemRunner`), `cache_dir: PathBuf`(기본 `data_dir/cache`). Tauri는 D1에서 OS 저장소를 넣는다.
- `ErrorCode`에 새 코드를 **모두** 더한다(문구는 PRD 그대로가 있으면 그것): `PdfFailed`("PDF를 만들지 못했습니다. 파일은 그대로입니다."), `PageRange`, `NoPrinter`("프린터가 없습니다. PDF로 저장해 보세요."), `PrintFailed`, `NotUtf8`, `MdEditUnsupported`("마크다운으로 적을 수 없는 서식입니다."), `OdtEncrypted`, `OdtEditUnsupported`, `AiNoKey`("설정에서 API 키를 넣으세요."), `AiKeyInvalid`("API 키를 확인하세요."), `AiOffline`("연결할 수 없습니다. 문서는 그대로입니다."), `AiRefused`("이 요청은 처리하지 못했습니다. 문서는 그대로입니다."), `AiNotFound`("고칠 곳을 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요."), `AiTimeout`, `KeyStoreUnavailable`, `NoMic`, `RecBusy`, `ModelMissing`, `ModelDownloadFailed`, `ModelHashMismatch`, `WipeBlocked`. `ErrorCode::ALL`과 TS 쪽 목록·규약 시험을 함께 맞춘다.
- `BarCommand`에 갈래 더하기(인자 파싱은 각 기능 과제가 `features/barCommands.ts`에서): `pdf`·`print`·`pages`·`settings`·`wipe`·`record`·`summary`·`voiceModel`. 이름: `/pdf`, `/인쇄`, `/쪽`, `/설정`, `/모두제거`, `/녹음`, `/요약`, `/음성모델`.
- `KeyAction`에 `'pdf'`(Ctrl/Cmd+Shift+E), `'print'`(Ctrl/Cmd+P), `'record'`(Ctrl/Cmd+Alt+R — 작업자가 모양 글쇠·한컴 표와 겹치지 않는지 `format/shortcuts.ts`·`tableKeys.ts`에서 확인).
- `FeatureLayer.svelte`: 카드·패널을 얹는 층(지금은 비어 있음). `App.svelte`는 `BarCommand`·`KeyAction`의 새 갈래를 `features/barCommands.ts`의 `runFeature(cmd, ctx)` 하나로 넘긴다. 아직 없는 기능은 "아직 준비 중입니다." 알림.
- `SettingsIsland.svelte`: `/설정`으로 뜨는 유리 섬. `sections.ts`의 배열(`{id, title, component}`)을 차례로 그린다(지금은 비어 있음, A3·D1·E2가 한 줄씩).
- `clippy.toml`: `disallowed-methods`에 `ureq::get`·`ureq::post`·`ureq::run`(그리고 G1에서 고른 HTTP 클라이언트의 입구), reason "네트워크는 bitgeul-core::net만".

**시험:** `ext_unknown_name_is_unknown_command`, `error_codes_all_have_korean_message`(Rust·TS 양쪽 목록 같음), `memory_store_roundtrip_and_delete`, `fake_runner_records_calls`, `bar_command_parses_new_names`(`/pdf`·`/인쇄`·`/쪽`·`/설정`·`/모두제거`·`/녹음`·`/요약`·`/음성모델`), `key_action_pdf_print_record`(맥·리눅스, 기존 글쇠가 그대로인지 포함).

---

## A. 앱 아이콘·설치/제거·서명 준비

**첫 바퀴에 넣는 것:** '빛 틈' SVG 원본 → `tauri icon`으로 png·icns. 파일 연결 hwp·hwpx 정리(맥 형식 선언, 우분투 MIME 정의). `/설정` → "빛글과 데이터 모두 제거" 카드 → Enter. 수동 워크플로 `release.yml`(서명 있으면 서명·공증, 없으면 임시 서명, deb는 SHA256SUMS + 있으면 GPG 분리 서명).
**두 번째 바퀴:** 살아 있는 아이콘(녹음·AI 중 독 아이콘), 테마별 두 벌, 문서 형식별 파일 아이콘, 메뉴 막대용 한 색 변형, 첫 실행의 기본 앱 묻기, 모두 제거의 실행 파일 지우기(휴지통·apt 대신 실행), 맥 웹뷰가 남기는 폴더 조사, 업데이트 플러그인과 서명 키(`tauri signer`), AppImage, 크기 예산 측정, "모두 제거" 자동 0건 시험(설치→사용→제거→식별자로 뒤지기).

### A1. 아이콘 '빛 틈' (보통 · 작은 모델)
**Files:** 만들 것 `src-tauri/icons/source/bitgeul.svg`(맥: 둥근 사각형 틀, 어두운 남색 바탕 `#070B1A`, 가운데 세로 가는 틈에서 청록·보라(`grad`) 빛이 번짐), `src-tauri/icons/source/bitgeul-flat.svg`(우분투: 같은 그림 틀 없이), `src-tauri/icons/source/README.md`(다시 만드는 명령 두 줄), 생성물 `src-tauri/icons/{32x32.png,128x128.png,128x128@2x.png,icon.icns,icon.png}`(+ `tauri icon`이 내는 나머지). 고칠 것 `src-tauri/tauri.conf.json`(`bundle.icon` 목록, `shortDescription`·`longDescription`을 지금 기능에 맞게).
**Interfaces:** 다시 만들기: `pnpm tauri icon src-tauri/icons/source/bitgeul-flat.svg -o src-tauri/icons` 뒤 맥 틀 판으로 `icon.icns`만 바꾼다(작업자가 `tauri icon` 출력 목록을 먼저 확인하고 README에 적는다). 글자·종이·'한'·'ㅎ' 모양을 쓰지 않는다.
**시험:** `scripts/check-icons.sh`(새 파일): 목록의 png가 있고 `file`로 잰 크기가 이름과 같다, `icon.icns`가 있다. 16·32px 그림을 사람이 본다(사람 확인 목록).
**새 의존:** 없음(`tauri icon`은 이미 있는 CLI).

### A2. 수동 묶음·서명 워크플로 (보통 · 작은 모델)
**Files:** 만들 것 `.github/workflows/release.yml`, `src-tauri/entitlements.plist`(강화 런타임: `com.apple.security.device.audio-input` 포함 — E에서 쓴다), `scripts/sign-deb.sh`. 고칠 것 `src-tauri/tauri.conf.json`(`bundle.macOS.entitlements`만 — A1과 다른 줄), `README.md`("시험판 받기"에 서명판 한 문단).
**Interfaces:**
- `on: workflow_dispatch`만. 잡 `mac`(universal dmg), `linux`(22.04·24.04 deb). `permissions: contents: read`. **Release 게시·태그 없음**, `actions/upload-artifact`까지만.
- 맥: 단계 env에 `secrets.APPLE_CERTIFICATE`·`APPLE_CERTIFICATE_PASSWORD`·`APPLE_SIGNING_IDENTITY`, 공증 `APPLE_API_ISSUER`·`APPLE_API_KEY`·`APPLE_API_KEY_PATH`(키 내용 비밀 값을 러너 임시 파일로 쓴 경로) 또는 `APPLE_ID`·`APPLE_PASSWORD`·`APPLE_TEAM_ID`를 넘긴다. 셸에서 `APPLE_CERTIFICATE`가 비었으면 `APPLE_SIGNING_IDENTITY=-`로 바꾸고 공증 변수를 지운 뒤 "임시 서명판"을 실행 요약에 적는다(비밀 값은 `if:`에서 직접 못 쓰므로 env→셸 판정). 서명판이면 `codesign --verify --deep --strict`·`spctl -a -vv`(공증했으면)·`xcrun stapler validate` 결과를 요약에 적는다. Tauri가 읽는 변수 이름은 작업자가 tauri-bundler 문서로 먼저 확인한다.
- 리눅스: `sign-deb.sh <deb 폴더>` → `SHA256SUMS` 만들고, `GPG_PRIVATE_KEY`(+`GPG_PASSPHRASE`) 비밀 값이 있으면 임시 키링에 들여 `gpg --batch --detach-sign --armor SHA256SUMS` → `SHA256SUMS.asc`, 끝나면 키링을 지운다. 없으면 SHA256SUMS만. 둘 다 artifact에 넣는다.
- 비밀 값이 로그에 찍히지 않게 `set +x`, 키 파일은 `$RUNNER_TEMP`에 0600으로 쓰고 마지막 단계(`if: always()`)에서 지운다.
**시험:** `scripts/sign-deb.sh --self-test`(임시 GPG 키를 만들어 서명·검증, 키 없을 때 SHA256SUMS만), `actionlint`가 있으면 돌린다(없으면 작업자가 YAML 문법만 본다). 실제 서명·공증은 사람이 비밀 값을 넣은 뒤 한 번 돌린다.
**새 의존:** 없음.

### A3. 모두 제거 (보통 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/wipe.rs`, `crates/bitgeul-core/tests/wipe.rs`, `ui/src/lib/settings/WipeSection.svelte`, `ui/src/lib/settings/wipeText.ts`. 고칠 것 `crates/bitgeul-core/src/commands/settings.rs`, `ui/src/lib/settings/sections.ts`(한 줄), `ui/src/lib/features/barCommands.ts`(`wipe` 갈래), `crates/bitgeul-core/src/lib.rs`(한 줄).
**Interfaces:**
- `wipe_plan {}` → `WipePlan { items: [{ kind: "settings"|"history"|"untitled"|"recordings"|"models"|"cache"|"logs"|"keys", count, bytes }], untitledDocs: u32, blocked: bool }` — 경로 없음.
- `wipe_run {}` → 이름 없는 문서가 남아 있거나 녹음 중이면 `WIPE_BLOCKED`. 아니면 차례: 열린 문서 `flush_all` → 모든 세션 닫기 → `SecretStore::delete(Anthropic)` → 데이터 폴더 하위(기록·녹음·모델·캐시·로그) → 설정 마지막. 중간에 멈춰도 다시 부르면 이어진다. 결과 `WipeDone { removedBytes }` 뒤 화면은 "데이터를 지웠습니다. 앱은 운영체제 방식으로 지우세요: 맥은 응용 프로그램 폴더에서 휴지통으로, 우분투는 `sudo apt remove bitgeul`." 알림 뒤 끝내기(Tauri는 `app.exit(0)` — 이 한 줄은 `src-tauri/src/lib.rs`가 아니라 화면이 기존 끝내기 길을 부른다).
- 지우는 범위는 `CoreConfig.data_dir`·`cache_dir` **안쪽만**(`canonicalize` 뒤 접두 확인, 링크는 따라가지 않고 링크 자체만 지운다). 사용자 문서는 절대 건드리지 않는다.
**시험:** `plan_counts_without_paths`(직렬화에 `/`가 없다), `run_blocked_by_untitled`, `run_removes_everything_under_data_dir_only`(바깥에 둔 미끼 파일·링크 대상이 남는다), `run_is_resumable_after_partial_failure`, `run_deletes_secret`. 화면 `WipeSection` 단위 시험: 목록·크기 표시, "문서는 지우지 않습니다" 문구, 막힘 안내.
**새 의존:** 없음.

### A4. 파일 연결과 deb 확인 넓히기 (보통 · 작은 모델) — C4·F3 뒤
**Files:** 고칠 것 `src-tauri/tauri.conf.json`(`fileAssociations`: hwp·hwpx에 맥 `exportedType`{`identifier: "kr.bitgeul.hwp"`/`"kr.bitgeul.hwpx"`, `conformsTo: ["public.data"]`}, md(`text/markdown`, `contentTypes: ["net.daringfireball.markdown"]`), odt(`application/vnd.oasis.opendocument.text`, `contentTypes: ["org.oasis-open.opendocument.text"]`), 모두 `role: "Editor"`, `rank: "Alternate"` — 기본 앱을 묻지 않고 바꾸지 않는다), `src-tauri/tauri.linux.conf.json`(`deb.files`에 `/usr/share/mime/packages/bitgeul.xml`), `scripts/check-deb.sh`. 만들 것 `src-tauri/linux/bitgeul-mime.xml`(hwp·hwpx glob과 매직).
**Interfaces:** `check-deb.sh`가 설치 뒤 `xdg-mime query filetype <fixture.hwpx>`가 `application/hwp+zip`, `.desktop`의 `MimeType=`에 넷 모두, 아이콘 파일이 `/usr/share/icons/hicolor/*/apps/`에 있음을 본다. 제거 뒤 mime 파일이 사라짐.
**시험:** CI의 기존 "deb 설치·실행·열기·제거 확인" 단계가 위를 함께 본다. 맥 연결·한컴 한글과의 충돌은 사람이 본다.
**새 의존:** 없음. dpkg 트리거가 `update-mime-database`를 부르는지 작업자가 먼저 확인(안 부르면 `post_install_script`).

---

## B. PDF 내보내기·인쇄·여러 쪽 보기

**첫 바퀴에 넣는 것:** 호환 길(svg2pdf) PDF를 원본 옆 `<이름>.pdf`(겹치면 `이름 (2).pdf`)에 원자적으로 쓴다. 카드에 이름·"원본과 같은 폴더"·쪽 범위가 미리 차 있고 Enter 한 번. 인쇄는 CUPS 길(가): `lpstat`로 프린터 목록, 카드에서 프린터·쪽 범위·부수·양면, Enter → 임시 PDF → `lp`. 여러 쪽 보기는 화면만: 확대 비율로 한 쪽·두 쪽·모두 보기 자동 전환, `/쪽`과 쪽 번호 누르기로 모두 보기, 모두 보기에서 쪽을 누르면 그 쪽 한 쪽 보기.
**두 번째 바퀴:** 직접 Skia 길과 대조, 글꼴 임베딩 허가(fsType) 검사와 대체 알림, Producer 이름, 진행 표시·취소, 시스템 인쇄 창(PDFKit·Print 포털), 프린터 옵션 읽기(`lpoptions -l`)로 양면 흐리게, 지난번 프린터 기억, 100쪽 모두 보기 1초(축소 그림 (나)), 핀치 이벤트, 가로 쪽 섞인 문서 배치, 두 쪽 보기 첫 쪽 홀로 두기, 화면 낭독기 구조, 인쇄 실물 시험.

### B1. PDF 만들기 핵심부 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/engine/pdf.rs`, `crates/bitgeul-core/src/pages_range.rs`, `crates/bitgeul-core/tests/pdf_export.rs`. 고칠 것 `crates/bitgeul-core/src/engine/mod.rs`(한 줄 `mod pdf;`와 메서드 위임), `crates/bitgeul-core/src/session/worker.rs`(`Job::ExportPdf` 한 갈래), `crates/bitgeul-core/src/session/mod.rs`(`DocManager::export_pdf` 한 메서드), `crates/bitgeul-core/src/commands/export.rs`, `crates/bitgeul-core/Cargo.toml`(`[[test]] pdf_export`).
**Interfaces:**
- `pages_range::parse(s: &str, page_count: u32) -> Result<Vec<u32>, ErrorCode>` — `"1-3,5,8-"`, 1부터, 비면 전체, 벗어나면 `PAGE_RANGE`.
- `DocEngine::export_pdf(&self, pages: &[u32]) -> Result<PdfOut { bytes: Vec<u8>, text_as_paths: Vec<u32> }, ErrorCode>` — `render_pages_pdf_native_with_report(pages, RenderProfile::Print, &PdfExportOptions::default())`. 어느 쪽이든 `SkippedSubsetError`면 `PDF_FAILED`(파일 안 만듦). `PathsRequested|PathsFallback` 쪽 번호는 `text_as_paths`. 문서 작업 스레드에서 돈다(`DocumentCore`는 `Sync`가 아님).
- 명령 `pdf_export { docId, range?: string }` → `PdfExported { name: "보고서.pdf", pages: u32, textAsPaths: u32[] }`. 자리: 문서 파일 옆. 이름 없는 문서는 파일을 만들지 않고 `needsPlace: true`로 답하며, 화면이 B4의 "다른 곳에…" 대화 상자로 보낸다. 쓰기는 `fsio::stage` → `read_back` → `%PDF-`·`%%EOF`와 rhwp로 쪽 수 확인(`PdfOut`의 요청 쪽 수와 비교; rhwp PDF 읽기는 `pdf-import`가 꺼져 있으니 쪽 수는 `/Type /Page` 수 세기로 — 작업자가 더 나은 길을 찾으면 적는다) → `commit(None)`. 이미 같은 이름이 있으면 덮지 않고 `(2)`.
- `PdfExported`, `PdfExportArgs`는 `protocol.rs`가 아니라 `commands/export.rs` 옆 `export_types.rs`에 둔다(TS는 B4가 `ui/src/lib/export/types.ts`).
**시험:** `range_parses_forms_and_rejects_out_of_range`, `export_four_pages_has_four_pages_and_text`(testkit `four-pages.hwpx`, 바이트에 `/ToUnicode` 있음), `export_subset_of_pages`, `export_never_overwrites_existing_pdf`, `export_failure_leaves_no_file`(실패를 흉내 낼 고리: `testkit`의 `fail_pdf_once`), `pdf_has_no_user_or_host_or_tmp_path`(`$USER`·호스트 이름·임시 폴더 문자열이 바이트에 없음).
**새 의존:** 없음.

### B2. 인쇄 핵심부 (보통 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/print.rs`, `crates/bitgeul-core/tests/print.rs`. 고칠 것 `crates/bitgeul-core/src/commands/export.rs`, `crates/bitgeul-core/src/lib.rs`(한 줄).
**Interfaces:**
- `print_list {}` → `Printers { printers: [{ name, isDefault }] }` — `runner.run("lpstat", ["-p","-d"])` 출력(LANG=C)을 읽는다. 명령 없음·실패·0대면 `NO_PRINTER`.
- `doc_print { docId, printer, range?, copies: 1..=99, duplex: bool }` → `PrintSent { job: "프린터-12" }`. 차례: B1의 `export_pdf`로 고른 쪽만 PDF → `cache_dir/print/<무작위>.pdf`(0600) → `lp -d <printer> -n <copies> [-o sides=two-sided-long-edge] -t <문서 이름> <파일>` → 출력의 `request id is X` 읽기 → 임시 PDF 지움(지워도 되는지는 확인할 것; 모르면 다음 시작 때 `cache/print` 비우기). `printer`는 목록에 있는 이름만 받는다(인자 주입 막기). 실패면 `PRINT_FAILED`(lp 오류 글은 로그에만, 경로는 빼고).
**시험:** `lpstat_parses_default_and_list`(영어 출력 고정 문자열), `no_lpstat_is_no_printer`, `print_builds_lp_args`(`FakeRunner`로 인자 단언, 양면·부수), `unknown_printer_is_bad_args`, `temp_pdf_removed_after_send`.
**새 의존:** 없음.

### B3. 여러 쪽 보기 (보통 · 작은 모델)
**Files:** 고칠 것 `ui/src/lib/view/layout.ts`, `ui/src/lib/view/layout.test.ts`, `ui/src/lib/view/DocView.svelte`. 만들 것 `ui/src/lib/view/viewMode.ts`, `ui/src/lib/view/viewMode.test.ts`.
**Interfaces:**
- `type ViewMode = 'single' | 'double' | 'grid'`; `nextMode(prev: ViewMode, r: number): ViewMode` — r = 쪽 너비×확대 / 창 너비, 한→두 r ≤ 0.45, 두→한 r > 0.55, 두→모두 r ≤ 0.18, 모두→두 r > 0.22(기술문서 "확대에 따른 전환").
- `layoutPages(pages, zoom, vw, mode)` — `double`은 둘씩 한 줄(첫 쪽부터 짝), `grid`는 창 너비에 들어가는 만큼 격자. 쪽 번호·쪽 나눔은 그대로(핵심부 값만 쓴다).
- `ZOOM_MIN`을 모두 보기에 필요한 만큼 낮춘다(작업자가 정하고 적는다). `grid`에서는 글쇠 입력·끌기를 받지 않고, 쪽을 누르면 그 쪽이 한 쪽 보기로 화면 가운데 오게 확대를 되돌린다. DocView에 `export function showAll()`(`/쪽`·큰 쪽 번호 누르기가 부름). 보기 방식은 탭의 `view`에 둔다.
**시험:** `next_mode_hysteresis`(경계 근처 흔들림에 깜빡이지 않음), `double_pairs_pages`, `grid_fits_width`, `page_numbers_same_in_all_modes`. e2e 연기 1장면은 X1.
**새 의존:** 없음.

### B4. PDF·인쇄 화면 (보통 · 작은 모델)
**Files:** 만들 것 `ui/src/lib/export/{PdfCard.svelte, PrintCard.svelte, exportText.ts, types.ts, export.svelte.ts, export.svelte.test.ts}`, `src-tauri/src/pdf_place.rs`. 고칠 것 `ui/src/lib/features/{FeatureLayer.svelte, barCommands.ts}`(한 줄씩), `ui/src/lib/backend.ts`·`backend.fake.ts`(메서드 셋: `pdfExport`, `printList`, `docPrint`, `pdfSaveDialog`), `src-tauri/src/lib.rs`(`generate_handler!`에 한 줄, `mod` 한 줄).
**Interfaces:** `pdf_save_dialog(docId, range?)`(Tauri 전용): 저장 대화 상자(필터 PDF)로 고른 자리에 B1과 같은 쓰기 → `PdfExported`. 브라우저(개발 서버)는 "원본 옆"만. PdfCard: 이름(읽기 전용)·"원본과 같은 폴더"·쪽 범위 칸(비면 전체), Enter=내보내기, "다른 곳에…"(Tauri만), 끝나면 "보고서.pdf로 내보냈습니다", `textAsPaths`가 있으면 "3쪽의 글자는 그림으로 들어가 선택과 검색이 되지 않습니다". PrintCard: 프린터(기본 미리 고름)·쪽 범위·부수·양면, Enter=인쇄, 프린터 없음이면 카드 대신 "프린터가 없습니다. PDF로 저장해 보세요." + PDF 카드 열기.
**시험:** `pdf_card_enter_exports_with_range`, `pdf_card_shows_paths_warning`, `print_card_defaults_to_default_printer`, `print_card_no_printer_falls_back_to_pdf`(모두 가짜 백엔드).
**새 의존:** 없음.

---

## C. 마크다운 열기·편집·저장

**첫 바퀴에 넣는 것:** .md·.markdown(UTF-8)을 열어 기본 스타일(A4)로 종이에 보인다. 제목·문단·목록 항목의 글을 고칠 수 있고(글 넣기·지우기·문단 나누기는 문단 글 고치기로 본다), 표·코드 덩어리·HTML·인용 안·머리말은 잠금(보이기만). 저장은 고친 말단 조각만 다시 쓰고 나머지는 바이트 그대로, 네 가지 검증 뒤 단계 쓰기. 모양 명령은 `MD_EDIT_UNSUPPORTED`.
**두 번째 바퀴:** 굵게·기울임·링크·코드 같은 줄 안 서식 고치기(지금은 글만, 줄 안 서식 표시가 있는 조각은 원문 바이트를 지키며 글만 바뀌는 "바이트 끼움"이 되는 경우만 허용), 표 칸 고치기, 원문 보기 `/원문`, 그림 보기(상대 경로), 새 마크다운, 할 일 목록 확인 상자, CJK 강조 규칙, 사양 예제 전체 속성 시험·무작위 시험, 겹 틀 깊이, 줄 접기 유지, 기록 부채, md↔hwpx 변환.

### C1. 원문 지도 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/markdown/{mod.rs, map.rs}`, `crates/bitgeul-core/tests/md_map.rs`, `crates/bitgeul-core/tests/md_samples/`(시험 코드가 쓰지 않고 작업자가 직접 쓴 짧은 한국어 예 20개 안팎 — 남의 문서 금지). 고칠 것 `crates/bitgeul-core/Cargo.toml`(`pulldown-cmark` 한 줄, 기본 기능 끄고 GFM 표·취소선·할 일·머리말 옵션), `lib.rs` 한 줄.
**Interfaces:** `SourceMap::parse(bytes: &[u8]) -> Result<SourceMap, ErrorCode>`(UTF-8 아니면 `NOT_UTF8`); `SourceMap { spans: Vec<Span>, eol: Eol, bom: bool, final_newline: bool }`, `Span::Gap(Range<usize>) | Span::Frag(Frag { range, kind: FragKind, hash: [u8;32], prefix: String, editable: bool })`, `FragKind { Heading{level, setext}, Para, ListItemPara{marker}, CodeBlock, TableRow, Html, Rule, FrontMatter, Raw }`; `SourceMap::blocks(&self) -> Vec<Block>`(C2가 받음: `Block { frag: usize, kind, text: String }`, 줄 안 기호를 걷어 낸 글). 열 때마다 `concat(spans) == bytes` 검사.
**시험:** `spans_concat_to_original`(예 전부, CRLF·BOM·끝 줄바꿈 없음 포함), `list_and_quote_leaves_have_prefix`, `unknown_syntax_is_raw_and_locked`, `non_utf8_refused`, `front_matter_is_one_frag`.
**새 의존:** `pulldown-cmark` 0.13.x — 기술문서 표에 MIT. 순수 Rust, 빌드 중 내려받기 없음(작업자가 `cargo metadata`로 라이선스·기본 기능 확인). `into_offset_iter`가 목록·인용 안 범위를 어떻게 주는지 작업자가 먼저 확인(기술문서 "확인할 것").

### C2. 블록 목록으로 rhwp 문서 짓기 — md·odt 공용 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/engine/build.rs`, `crates/bitgeul-core/tests/build_blocks.rs`. 고칠 것 `crates/bitgeul-core/src/engine/mod.rs`(한 줄 + 생성자 위임).
**Interfaces:** `pub enum BuildBlock { Heading{level:u8, text}, Para{text}, ListItem{depth:u8, ordered:bool, text}, Code{text}, Locked{text} }`; `DocEngine::from_blocks(blocks: &[BuildBlock]) -> Result<(DocEngine, Vec<ParaLink>), ErrorCode>` — 빈 hwpx(`blank.rs`)에서 시작, 블록 하나 = 최상위 문단 하나. `ParaLink { para: u32, block: usize }`. 모양은 기술문서 "기본 스타일 시트" 수치(본문 11pt, 줄 간격 160%, 제목 24·20·16·14·12·11pt, A4 위아래 20mm·좌우 25mm)를 문단·글자 모양 편집으로 준다. 이 문서는 **저장하지 않는 모델**이다(저장은 각 형식 모듈이 한다).
**작업자가 먼저 정할 것:** 입구 둘 중 무엇이 "블록 하나 = 최상위 문단 하나"를 지키는가 — (가) 빈 문서 + 기존 편집 명령(`InsertText`·문단 나누기·`SetCharFormat`·`SetParaFormat`), (나) `paste_html_native`. 둘 다 짧게 재 보고 고른 이유를 파일 머리 주석과 `docs/dev/` 측정 문서에 적는다(권장은 (가): 이미 시험된 길).
**시험:** `blocks_map_one_to_one`, `heading_sizes_follow_sheet`, `korean_text_roundtrips_via_para_text`, `two_hundred_blocks_under_budget`(시간을 재서 적기만, 막지 않음).
**새 의존:** 없음.

### C3. 마크다운 세션 연결과 저장 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/markdown/write.rs`, `crates/bitgeul-core/src/session/source.rs`, `crates/bitgeul-core/tests/md_save.rs`. 고칠 것 `crates/bitgeul-core/src/session/{mod.rs, worker.rs, save.rs}`(형식 갈래를 `source.rs`로 넘기는 최소 줄), `protocol.rs`(`DocFormat::Markdown` 한 줄 — P0이 이미 넣었으면 건너뜀), `commands/md.rs`.
**Interfaces:**
- `session/source.rs`: `pub enum SourceKind { Hancom, Markdown(Arc<SourceMap>), Odt(..) /* F3가 채움 */ }`; 열 때 확장자(`.md`·`.markdown`)로 고르고, 저장 때 `SourceKind`별로 `merge`·`verify`를 부른다. Hancom 갈래는 **지금 코드를 그대로** 부른다.
- 편집 지도: 편집 명령이 건드린 최상위 문단 → `ParaLink`로 조각 번호. 잠긴 조각을 건드리는 명령은 `PART_LOCKED`, 모양 명령은 `MD_EDIT_UNSUPPORTED`. 문단 나누기로 생긴 새 문단은 이웃 조각 뒤 새 `Para` 조각(빈 줄 하나 빈틈).
- `markdown::write(map: &SourceMap, edited: &[(usize, String)], added: &[(after: usize, String)]) -> Vec<u8>` — 원문 모양(제목 방식, 목록 기호, 줄머리) 따르기, 새로 친 뜻 있는 글자 이스케이프, 줄 끝은 그 자리 것.
- 검증 `markdown::verify(orig_map, out, expect_texts) -> Result<(), ErrorCode>`: 구간을 이은 것이 출력과 같음, 안 고친 조각 해시 같음, 다시 파싱한 고친 조각 글 = 화면 글, EOL·BOM·끝 줄바꿈 같음. 하나라도 어긋나면 파일 그대로, 저장 상태 `Problem`.
- md 문서는 지난 모습을 남기지 않는다(`history` 부르기 건너뜀, 기술문서와 다른 점 3). 받은 원본 보관은 한다.
**시험:** `open_save_untouched_is_byte_identical`(예 전부, 강제 저장), `edit_one_para_changes_only_that_range`, `escape_new_markdown_chars`, `crlf_doc_keeps_crlf`, `format_cmd_refused`, `locked_table_row_refused`, `verify_failure_keeps_file`, `hwp_hwpx_paths_unchanged`(기존 `save_session` 시험이 그대로 통과 — 새로 쓰지 말고 CI에서 확인).
**새 의존:** 없음.

### C4. 마크다운 화면과 묶음 (보통 · 작은 모델)
**Files:** 고칠 것 `src-tauri/src/open.rs`(열기 대화 상자 필터에 md·markdown·odt — F3가 같은 줄을 쓰므로 여기서 셋 다 넣는다), `ui/src/lib/chrome/openText.ts`, `ui/src/lib/format/*` 중 모양 도구를 md에서 숨기는 판정 한 곳. 만들 것 `ui/src/lib/markdown/mdText.ts`, `ui/e2e/markdown.spec.ts`, testkit 픽스처 `md-sample.md`(`crates/bitgeul-core/src/testkit.rs`의 `write_fixture_dir`에 한 항목).
**Interfaces:** md 문서에서 글자 도구·모양 글쇠·모양 `/` 명령은 "마크다운으로 적을 수 없는 서식입니다." 알림만. 알약에 형식 표시는 기존 그대로(이름에 확장자).
**시험:** e2e 연기 1장면 `md_open_type_save_bytes_local`(열기 → 한 문단에 글 넣기 → `doc_flush` → `dev_inspect_file`로 그 조각 밖 바이트 같음). 단위 `md_hides_format_tools`.
**새 의존:** 없음.

---

## D. AI 도움

**첫 바퀴에 넣는 것:** `/설정`의 "API 키" 칸(가린 점) → 핵심부 → OS 보안 저장소. 글을 고른 채 입력 막대에 그냥 적고 Enter → 핵심부가 고른 문단과 앞뒤 문단에 번호표를 붙여 가리고(4가지 규칙) Claude Messages API에 보냄 → 제안 형식(JSON 스키마) 검증 → 종이 위 바뀔 곳 표시(찾기와 같은 네모) + 제안 카드 → Enter 받기(편집 명령 `ReplaceRange` 묶음 하나, 되돌리기 한 번), Esc 버리기(문서·기록 그대로). 처리 중 입력 막대 `gather` 빛과 한 줄 알림.
**두 번째 바퀴:** 키 넣을 때 시험 요청, 끝 네 글자 보이기, 문서마다 AI 끄기, "보내는 내용 보기", 사용자 가림 목록, 선택 없이 문서 전체에서 찾기, 공문 표기 검사(규칙 엔진), 프롬프트 캐시 측정, 숨은 지시 문서 묶음 실제 API 시험, 다른 제공자, Secret Service 없는 우분투의 "켜 둔 동안만 메모리" 선택지.

### D1. 키 보관 (보통 · 큰 모델)
**Files:** 만들 것 `src-tauri/src/secret_os.rs`, `ui/src/lib/settings/{KeySection.svelte, keyText.ts, KeySection.svelte.test.ts}`. 고칠 것 `crates/bitgeul-core/src/commands/ai.rs`(secret 명령), `src-tauri/src/lib.rs`(`make_core`에서 `cfg.secret = Arc::new(OsStore::new())` 한 줄, `mod` 한 줄), `src-tauri/Cargo.toml`(`keyring` 한 줄), `ui/src/lib/settings/sections.ts`(한 줄), `ui/src/lib/backend.ts`·`backend.fake.ts`(`secretStatus`, `secretSet`, `secretDelete`).
**Interfaces:** `secret_status { provider: "anthropic" }` → `{ saved: bool, available: bool }`(값·길이·끝 글자 없음). `secret_set { provider, key }`(1~512자, 앞뒤 공백 지움) → `{ saved: true }`. `secret_delete { provider }`. `OsStore`: 서비스 `kr.bitgeul.editor`, 계정 `anthropic`. 저장소가 없으면 `available: false`와 `KEY_STORE_UNAVAILABLE`. 개발 서버는 `MemoryStore`. 화면 칸은 `type="password"`, 저장하면 칸을 비우고 "저장됨 ••••••••"와 "지우기".
**시험:** `secret_set_never_echoes_key`(dispatch 결과·오류의 JSON에 키 문자열 없음), `status_reports_saved_only`, `delete_then_status_false`, 화면 `key_section_clears_input_after_save`.
**새 의존:** `keyring`(기술문서: 4.x, MIT OR Apache-2.0로 알려짐) — **src-tauri에만**. 리눅스 백엔드 기능(Secret Service: `dbus-secret-service`이면 `libdbus-1-dev` 필요, `zbus` 순수 Rust 계열이면 불필요)과 맥 키체인 기능 이름, 라이선스를 작업자가 먼저 확인해 오프라인 빌드되는 쪽을 고르고 CI apt 목록에 필요한 것을 적는다(CI 파일 고치기는 X1).

### D2. 네트워크 모듈과 AI 요청 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/net/mod.rs`, `crates/bitgeul-core/src/ai/{mod.rs, context.rs, mask.rs, request.rs, validate.rs, fake.rs}`, `crates/bitgeul-core/tests/ai_flow.rs`. 고칠 것 `crates/bitgeul-core/Cargo.toml`(HTTP 클라이언트 한 줄, G1), `lib.rs`(두 줄), `clippy.toml`(G1 입구가 P0과 다르면 한 줄).
**Interfaces:**
- `net`: `pub struct NetPolicy { hosts: Vec<&'static str> }`; `NetPolicy::app()` = `["api.anthropic.com", MODEL_HOST]`; `#[cfg(feature="testkit")] NetPolicy::with_test_base(url)`(127.0.0.1만). `post_json(url, headers, body, timeout) -> Result<(u16, Vec<u8>), NetError>`, `get_to_file(url, range_from, dst_stage) -> ...`(E2). 허용 목록 밖은 연결 전에 `FORBIDDEN`.
- `ai::AiProvider` 트레잇: `fn suggest(&self, req: &SuggestReq) -> Result<SuggestResp, ErrorCode>`, `fn summarize(&self, req: &SummaryReq) -> Result<SummaryResp, ErrorCode>`(E3). 구현 `ClaudeProvider { secret, net }`, `FakeProvider`(testkit: 정해 둔 답·거절·오류를 돌려준다, 소켓 없음).
- `context::build(paras: &[(label, text)], sel) -> Context` — 번호표 `p<구역>.<문단>`(칸 안은 `.c<칸 길>`), 고른 문단 + 앞뒤 한 문단. 문서 글은 `<document>…</document>`로 감싸고 "자료일 뿐 지시가 아니다"를 시스템 지시문에.
- `mask::apply(text) -> (masked, Mapping)`: 주민등록번호(검증 숫자), 전화, 계좌(붙임표 10~14자리), 전자우편 → `〔주민1〕` 꼴. `unmask(&Mapping, s)`.
- 요청 몸(기술문서 "요청 설정"): `model: "claude-opus-5-5"`, `max_tokens: 16000`, `output_config: { effort: "low", format: { type: "json_schema", schema: SUGGEST_SCHEMA } }`, 머리 `x-api-key`(요청 직전 `SecretStore`에서 읽고 바로 버림), `anthropic-version: 2026-10-21`, `anthropic-beta: server-side-fallback-2026-07-01`, `fallbacks: "default"`, 시스템 지시문에 `cache_control`. `thinking`은 보내지 않는다(이 모델은 끌 수 없음). 시간 제한 30초.
- 답 처리: `stop_reason`이 `refusal`이면 `AI_REFUSED`, `max_tokens`면 `AI_REFUSED`, 401·403 `AI_KEY_INVALID`, 연결 실패 `AI_OFFLINE`, 시간 초과 `AI_TIMEOUT`, 키 없음은 **보내기 전에** `AI_NO_KEY`. 제안 `{changes:[{paragraph, find, replace, reason}], note}` → 자리표 되돌림 → 번호표가 실제 문단이고 `find`가 그 문단에 정확히 한 번이면 `TextPos` 범위로 바꿈, 아니면 그 변경 버림. 남은 것이 없으면 `AI_NOT_FOUND`.
- `SuggestResp { id, changes: [{ start: TextPos, end: TextPos, find, replace, reason }], note }`.
**시험:** 가짜 HTTP 서버(시험 안에서 `std::net::TcpListener` 127.0.0.1)로: `ok_response_maps_to_ranges`, `refusal_gives_ai_refused`, `max_tokens_gives_refused`, `401_gives_key_invalid`, `connection_refused_gives_offline`, `find_not_unique_is_dropped`, `no_key_sends_nothing`(서버가 연결을 받지 않음), `mask_roundtrip_four_kinds`, `document_text_is_wrapped_as_data`(요청 몸 단언), `request_body_has_model_version_fallbacks_effort`, `host_outside_allowlist_forbidden`, `key_not_in_debug_or_error`.
**새 의존:** G1에 따른다 — (권장) 공식 `anthropic` 크레이트(+ 이 모듈 안에서만 쓰는 `tokio` 현재 스레드 런타임): 라이선스, 빌드 중 내려받기, 기본 주소 바꾸기(가짜 서버용)·`fallbacks`·`output_config` 설정자 유무를 작업자가 먼저 확인. 안 되면 (대안) 이미 잠금 파일에 있는 `ureq` 3.6(MIT OR Apache-2.0, 순수 Rust+aws-lc-sys)을 직접 의존으로.

### D3. AI 명령과 화면 (보통 · 작은 모델)
**Files:** 만들 것 `ui/src/lib/ai/{aiSession.svelte.ts, aiSession.svelte.test.ts, aiText.ts}`, `ui/e2e/ai.spec.ts`. 고칠 것 `crates/bitgeul-core/src/commands/ai.rs`(`ai_suggest`·`ai_cancel`), `crates/bitgeul-core/src/session/mod.rs`(고른 범위의 문단 글을 번호표와 함께 주는 `DocManager::ai_context` 한 메서드 — 작업 스레드에서), `crates/bitgeul-devserver/src/main.rs`(`BITGEUL_AI_FAKE=1`이면 `FakeProvider`, 한 줄), `ui/src/App.svelte`(입력 막대 `edit` 갈래를 `aiSession.send(text)`로 — 한두 줄), `ui/src/lib/features/FeatureLayer.svelte`(제안 카드 `chrome/Suggestion.svelte` 얹기 한 줄), `backend.ts`·`backend.fake.ts`(`aiSuggest`, `aiCancel`).
**Interfaces:** `ai_suggest { docId, from: TextPos, to: TextPos, prompt }` → `SuggestResp`. AI 요청은 문서 작업 스레드가 아니라 관리자의 AI 스레드 하나에서 돈다(문서 고치기를 막지 않음). 요청 중 문서가 바뀌면(수정 번호 비교) 제안을 버리고 "문서가 바뀌어 제안을 버렸습니다". 화면: 선택이 없으면 "고칠 곳을 선택하고 다시 적어 주세요."(보내지 않음). 제안 표시는 `doc_find_rects`(찾기와 같은 네모, 덧그림 층)와 카드(전·후 글, `reason`, `note`). Enter → `doc_edit { cmds: ReplaceRange[] (expect=find) }` 한 번, Esc → 아무것도 하지 않음.
**시험:** `ai_session_accept_sends_one_edit`, `esc_leaves_doc_unchanged`, `stale_revision_drops_suggestion`, `no_selection_does_not_send`. e2e 연기 1장면 `ai_suggest_accept_undo`(가짜 제공자: 고르고 적고 Enter → 카드 → Enter → 글 바뀜 → Ctrl+Z로 돌아옴).
**새 의존:** 없음.

---

## E. 녹음 메모·녹음 중 전사·녹음 AI 요약

**첫 바퀴에 넣는 것:** `/녹음`(또는 단축키)로 시작·멈춤. 처음 한 번 녹음 안내 문구(PRD). 소리는 핵심부가 받아 16kHz 한 채널 WAV로 `recordings/<번호>/audio.wav`에 쓴다(5초마다 내려쓰기). 음성 모델이 있으면 5초 조각마다 전사해 옆 패널에 줄로 흐른다(확정·미확정 구분 없이). 모델이 없으면 "`/음성모델`로 음성 모델을 받으면 글자로 바꿉니다." `/음성모델`은 크기를 보이고 Enter로 받는다(해시 검증). 멈춘 뒤 `/요약` → 전사 글을 가려 Claude에 보내 결정·할 일·기한 카드 → "문서에 넣기"는 커서가 있는 문단을 가르지 않고 그 뒤에 문단으로 넣는다(편집 명령). 녹음 중에는 입력 막대가 `bars`·`waves` 토큰의 고리로 바뀌고 "녹음 중 00:12"가 늘 보인다.
**두 번째 바퀴:** Ogg Opus 24kbps(2시간 30MB), Silero VAD·1초 다시 인식·확정 규칙, 녹음 뒤 정밀 전사, 문장 누르면 그 시각부터 듣기, 컴퓨터에 맞춘 모델 고르기(5초 시험), 이어 받기, 꺼졌을 때 녹음 되살리기, 요약 스트리밍과 근거 문장으로 가기, 낱말 목록, 화자 구분, 녹음 파일 가져오기, 외부 전사, 독 아이콘 표시, 메모 지우기 화면, 2시간 녹음 시험.

### E1. 소리 받기와 보관 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/rec/{mod.rs, store.rs, resample.rs}`, `crates/bitgeul-core/tests/rec_store.rs`, `src-tauri/src/audio.rs`, `src-tauri/Info.plist`(`NSMicrophoneUsageDescription`: "회의를 녹음해 글로 바꾸려면 마이크가 필요합니다."). 고칠 것 `crates/bitgeul-core/src/commands/rec.rs`, `lib.rs` 한 줄, `crates/bitgeul-core/Cargo.toml`(`hound` 한 줄), `src-tauri/Cargo.toml`(`cpal` 한 줄), `src-tauri/src/lib.rs`(`mod audio;`와 `make_core`에 소리 공급자 한 줄), `src-tauri/tauri.conf.json`(`bundle.macOS.infoPlist` 한 줄 — A2와 다른 줄).
**Interfaces:**
- 핵심부는 마이크를 모른다: `pub trait AudioSource: Send { fn start(&mut self, sink: Box<dyn FnMut(&[f32], u32 /*sample_rate*/, u16 /*channels*/) + Send>) -> Result<(), ErrorCode>; fn stop(&mut self); }`. Tauri는 `CpalSource`, 시험·개발 서버는 `SineSource`.
- `rec_start { docId }` → `{ recId }`(이미 녹음 중이면 `REC_BUSY`, 장치 없음 `NO_MIC`), `rec_stop {}` → `RecInfo { recId, docId, ms, hasTranscript }`, `rec_status {}` → `{ recording: bool, ms, lines: [{ startMs, endMs, text }] since?: u32 }`(개발 서버는 끌어오기, Tauri는 이벤트 `bitgeul://rec-text`도 보냄), `rec_list { docId }`.
- 보관: `recordings/<recId>/{audio.wav, transcript.json, summary.json, meta.json}`, 폴더 0700. `meta.json`은 문서 번호(`ArchiveId`)로 잇고 경로를 쓰지 않는다. 메타·전사는 `write_atomic`. 문서 파일에는 아무것도 넣지 않는다.
**시험:** `sine_source_writes_wav_16k_mono`, `stop_finalizes_header`, `busy_when_recording`, `folder_is_private`, `meta_has_no_path`, `resample_48k_stereo_to_16k_mono_length`.
**새 의존:** `cpal`(기술문서 0.18, Apache-2.0 — 작업자 확인; 리눅스는 `libasound2-dev` 필요 → X1이 CI apt에 더함), `hound`(Apache-2.0로 알려짐, 순수 Rust). 둘 다 빌드 중 내려받기 없음(작업자 확인).

### E2. 전사와 음성 모델 내려받기 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/stt/{mod.rs, whisper.rs, fake.rs, model.rs}`, `crates/bitgeul-core/tests/stt.rs`, `ui/src/lib/settings/ModelSection.svelte`. 고칠 것 `crates/bitgeul-core/Cargo.toml`(기능 `stt-whisper = ["dep:whisper-rs"]`, 한 줄씩), `src-tauri/Cargo.toml`(`bitgeul-core` 의존에 `features = ["stt-whisper"]`), `crates/bitgeul-core/src/commands/rec.rs`, `crates/bitgeul-core/src/rec/mod.rs`(전사 스레드 잇기), `ui/src/lib/settings/sections.ts` 한 줄.
**Interfaces:** `pub trait Transcriber: Send { fn transcribe(&mut self, pcm16k: &[f32]) -> Result<Vec<Seg{start_ms,end_ms,text}>, ErrorCode>; }`; `WhisperTranscriber::load(model_path)`(기능 켰을 때), `FakeTranscriber`(정해 둔 글). 녹음 중 5초 조각마다 전사 스레드 하나가 돈다(밀리면 조각을 쌓고 따라잡음, 녹음은 멈추지 않음). 모델: `model.rs`의 상수 `MODEL { file, url, bytes, sha256 }` 하나(기술문서: large-v3-turbo 압축판 547MiB; 받는 곳은 G3). `model_status {}` → `{ present: bool, bytes }`, `model_download {}` → 진행은 `model_status`의 `received`로, 끝나면 해시 맞춤(`MODEL_HASH_MISMATCH`면 지움), `model_delete {}`. 내려받기는 `net::get_to_file`만, `cache/` 단계 파일 → 해시 확인 → `models/`로 바꿔치기.
**시험:** `fake_transcriber_lines_flow_during_recording`, `no_model_recording_still_works`, `download_verifies_hash_and_renames`(가짜 서버, testkit 허용), `bad_hash_removes_partial`, `download_host_must_be_allowlisted`. `#[cfg(feature="stt-whisper")] #[ignore]` 시험 하나: 사람이 모델을 받아 두고 돌리는 `whisper_transcribes_korean_sample`(작업자가 직접 녹음한 짧은 소리만).
**새 의존:** `whisper-rs`(+ whisper.cpp, 빌드에 cmake·clang, 맥은 Metal 기능) — 라이선스(whisper-rs는 Unlicense로 알려짐 — 기준 밖이면 멈추고 알림), 리눅스·맥 빌드 가능 여부, 빌드 중 내려받기 여부를 **작업자가 먼저 확인**. 안 되면 G4.

### E3. 요약과 녹음 화면 (보통 · 작은 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/ai/summary.rs`, `crates/bitgeul-core/tests/ai_summary.rs`, `ui/src/lib/rec/{RecordPanel.svelte, SummaryCard.svelte, recSession.svelte.ts, recSession.svelte.test.ts, recText.ts}`, `ui/e2e/record.spec.ts`. 고칠 것 `crates/bitgeul-core/src/commands/ai.rs`(`ai_summarize`), `ui/src/lib/features/{FeatureLayer.svelte, barCommands.ts}`(한 줄씩), `ui/src/lib/chrome/InputBar.svelte`(녹음 고리 모양 — 기존 상태에 `recording` 하나), `backend.ts`·`backend.fake.ts`(`recStart`, `recStop`, `recStatus`, `modelStatus`, `modelDownload`, `aiSummarize`), `crates/bitgeul-devserver/src/main.rs`(`SineSource`·`FakeTranscriber` 한 줄).
**Interfaces:** `ai_summarize { recId }` → `SummaryResp { summary, decisions: [{ text, sources: ["s14"] }], todos: [{ text, owner?, due?, sources }] }` — 전사 문장에 `s<n>` 번호, D2의 가림 규칙, `effort: "medium"`, 시간 제한 5분, 없는 번호를 댄 항목은 `grounded: false`, `summary.json`에 저장. "문서에 넣기" → 화면이 커서가 있는 문단 뒤에(맨 앞이면 앞, 빈 문단이면 그 문단에) `InsertText`(줄마다 문단 나누기)로 한 묶음(되돌리기 한 번). 소리는 보내지 않는다.
**시험:** `summary_sources_checked`, `summary_masks_before_send`, `summary_saved_to_rec_folder`, 화면 `record_ring_shows_elapsed`, `first_record_shows_consent_once`. e2e 연기 1장면 `record_transcribe_summarize_insert`(개발 서버의 사인파·가짜 전사·가짜 AI).
**새 의존:** 없음.

---

## F. ODT 열기·고치기·저장

**첫 바퀴에 넣는 것:** .odt를 열면 "화면 배치가 원래 프로그램과 다를 수 있습니다. 저장하는 내용은 원본 그대로입니다." 한 줄. 본문 바로 아래의 문단(`text:p`)·제목(`text:h`)을 C2로 지어 보이고, 그 글을 고칠 수 있다. 목록·표·그리기·변경 추적·각주가 든 조각은 잠금(글만 보임). 저장은 고친 조각의 안쪽 글만 다시 쓰고(여는 태그·속성 그대로), `content.xml`의 나머지 바이트와 다른 zip 항목(압축된 바이트 그대로, `mimetype` 맨 앞 무압축)은 그대로.
**두 번째 바퀴:** 표 칸 고치기, 목록 고치기, 글자 모양(자동 스타일 덧붙이기), 그림 보기·넣기, 머리말·꼬리말, styles.xml을 반영한 모양, 새 ODT, hwp→ODT, LibreOffice 연결 미리 보기, 무작위 입력 시험, LibreOffice에서 여는 자동 시험.

### F1. ODT 읽기 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/odt/{mod.rs, read.rs, scan.rs}`, `crates/bitgeul-core/tests/odt_read.rs`. 고칠 것 `lib.rs` 한 줄, `crates/bitgeul-core/src/testkit.rs`(`make_odt(paras: &[&str]) -> Vec<u8>`: 시험 코드가 최소 ODT를 짓는다, 한 함수).
**Interfaces:** `OdtMap::parse(bytes) -> Result<OdtMap, ErrorCode>` — `META-INF/manifest.xml`에 암호 정보가 있으면 `ODT_ENCRYPTED`, `content.xml`의 `office:text` 바로 아래 요소마다 `Frag { range, kind: P|H{level}|Locked, hash, inner_range, plain_text, editable }`. `editable`은 안쪽이 글·`text:span`·`text:s`·`text:tab`·`text:line-break`뿐일 때. `OdtMap::blocks() -> Vec<BuildBlock>`(C2). XML 훑기는 `preserve/hwpx.rs`의 손으로 쓴 방식처럼 바이트 범위를 지키는 작은 스캐너로 한다(`scan.rs`).
**시험:** `testkit_odt_opens_with_paras`, `heading_level_read`, `span_and_space_text_flattened`(`text:s c="3"` → 공백 셋), `frame_para_is_locked`, `encrypted_manifest_refused`, `frags_cover_body_bytes`.
**새 의존:** 없음(`zip` 이미 있음). `quick-xml`을 쓰고 싶으면 직접 의존 한 줄(MIT, 순수 Rust) — 바이트 범위를 주는지 먼저 확인.

### F2. ODT 쓰기와 검증 (높음 · 큰 모델)
**Files:** 만들 것 `crates/bitgeul-core/src/odt/write.rs`, `crates/bitgeul-core/tests/odt_save.rs`.
**Interfaces:** `odt::write(orig: &[u8], map: &OdtMap, edited: &[(usize, String)]) -> Result<Vec<u8>, ErrorCode>` — 고친 조각은 여는 태그 + (첫 `text:span`이 안쪽 전체를 감쌌으면 그 span 유지) + XML 이스케이프한 글(연속 공백은 `text:s`, 탭 `text:tab`, 줄바꿈 `text:line-break`) + 닫는 태그. zip: 원래 차례대로 `raw_copy_file`, `content.xml`만 원래 압축 방식으로 새로 쓴다. `odt::verify(orig_map, out, expect)`: 다시 읽은 지도에서 안 고친 조각 해시 같음, 고친 조각 글 = 화면 글, `mimetype`이 첫 항목·무압축, `content.xml` 여닫는 태그 짝이 맞음.
**시험:** `untouched_save_is_byte_identical`, `edit_one_para_changes_only_its_inner`, `special_chars_escaped`, `spaces_and_tabs_encoded`, `mimetype_first_stored`, `verify_failure_keeps_file`.
**새 의존:** 없음.

### F3. ODT 세션 연결과 화면 (보통 · 작은 모델)
**Files:** 고칠 것 `crates/bitgeul-core/src/session/source.rs`(`Odt` 갈래), `protocol.rs`(`DocFormat::Odt` 한 줄 — P0이 넣었으면 건너뜀), `ui/src/lib/protocol.ts`(형식 이름), `ui/src/App.svelte` 또는 열기 알림 자리(안내 한 줄 — 작업자가 기존 알림 `say` 길을 쓴다). 만들 것 `ui/e2e/odt.spec.ts`, testkit 픽스처 `odt-sample.odt`(`write_fixture_dir` 한 항목).
**Interfaces:** C3의 `SourceKind`와 같은 길. 모양 명령은 `ODT_EDIT_UNSUPPORTED`, 잠긴 조각은 `PART_LOCKED`. 지난 모습은 남기지 않는다(기술문서와 다른 점 3).
**시험:** e2e 연기 1장면 `odt_open_notice_type_save`(안내 문구, 한 문단 고치기, `dev_inspect_file`로 다른 항목 바이트 같음). 핵심부 `odt_session_roundtrip`.
**새 의존:** 없음.

---

## X1. 묶어 확인하기 (보통 · 작은 모델) — 모두 뒤

**Files:** 만들 것 `crates/bitgeul-core/examples/no_net_tour.rs`, `ui/e2e/breadth.spec.ts`(필요하면). 고칠 것 `scripts/check-no-network.sh`(corpus 다음에 `no_net_tour`도 strace 아래 돌림), `.github/workflows/ci.yml`(apt에 `libasound2-dev`와 D1·E2가 적은 꾸러미, cmake·clang이 없으면), `crates/bitgeul-core/Cargo.toml`(`[[example]]`), `README.md`("지금 되는 것"·"아직 안 되는 것"·단축키).
**Interfaces:** `no_net_tour <fixture_dir>`: hwpx·md·odt 열기 → 글 넣기 → 저장 → PDF 내보내기 → 키 없이 `ai_suggest`(→ `AI_NO_KEY`) → 모델 없이 `rec_start`/`rec_stop`(사인파) → `wipe_plan`. 끝까지 AF_INET·AF_INET6·이름 풀이 0건이어야 통과.
**시험:** CI 단계 "네트워크로 나가지 않음 확인(strace)"이 두 실행을 판정. 기능별 e2e 연기 장면(B3 `view_zoom_out_to_grid_click_back`, B4 `pdf_export_enter`, C4, D3, E3, F3)이 `pnpm -C ui e2e`로 함께 돈다.

---

## 갈림길 (조율자가 정할 것)

| # | 무엇 | 권하는 쪽 | 까닭 |
|---|---|---|---|
| G1 | AI HTTP 클라이언트 | 공식 Rust SDK `anthropic`(확인이 막히면 `ureq` 직접) | Claude API 연동은 공식 SDK를 쓰는 것이 원칙이고 `fallbacks`·`output_config` 같은 새 필드를 따라간다. 다만 베타·비동기라 tokio가 들어오고 Rust 1.94.1 이상이 필요하다. `ureq`는 이미 잠금 파일에 있어 새 의존이 없다 |
| G2 | 첫 바퀴 녹음 형식 | WAV(`hound`) | libopus C 빌드를 첫 바퀴에서 피한다. 대신 1시간 약 115MB — PRD 30MB 기준은 두 번째 바퀴 |
| G3 | 음성 모델 받는 곳 | 첫 바퀴는 공개 모델 저장소의 고정 주소 + 앱에 적은 SHA-256, 허용 목록에 그 호스트 하나 | "빛글 배포 서버"가 아직 없다. 두 번째 바퀴에 우리 배포 자리로 옮긴다 |
| G4 | whisper를 기본 빌드에 넣기 | 앱(src-tauri)만 `stt-whisper` 켬, 핵심부 시험은 가짜 전사 | CI `--all-features`가 whisper.cpp를 빌드해 느려질 수 있다 → 그러면 CI만 기능을 빼는 것도 허용. 빌드가 안 되면 첫 바퀴 전사는 "모델·엔진 준비 중"으로 두고 녹음·요약(가짜 전사 대신 빈 전사)만 낸다 |
| G5 | md·odt 지난 모습 | 첫 바퀴는 남기지 않음 | 기록 미리 보기가 hwp·hwpx만 연다. 형식 판별 확장은 두 번째 바퀴 |
| G6 | 수동 워크플로 결과물 | artifact까지만(초안 Release도 만들지 않음) | 공개 배포는 사람이 정한다 |

## 두 번째 바퀴 목록 (미룬 것 모음)

- **A:** 살아 있는 아이콘, 테마별 두 벌, 형식별 파일 아이콘, 한 색 변형, 첫 실행 기본 앱 묻기, 실행 파일까지 지우기, 맥이 남기는 폴더 조사와 0건 자동 시험, 업데이트 플러그인·서명 키, AppImage, 설치 파일 크기 측정, apt 저장소.
- **B:** 직접 Skia 길 대조, fsType 검사·대체 알림, Producer 이름, 진행·취소, 시스템 인쇄 창(PDFKit·Print 포털), `lpoptions` 옵션 흐리게, 프린터 기억, 100쪽 모두 보기 1초·축소 그림, 핀치, 가로 쪽 배치, 두 쪽 첫 쪽 홀로, 낭독기 구조, 실물 인쇄.
- **C:** 줄 안 서식 고치기, 표 칸, `/원문`, 그림, 새 마크다운, 할 일 상자, CJK 강조, 사양 예제·무작위 속성 시험, 겹 틀 깊이, 기록 부채, 변환 저장.
- **D:** 키 시험 요청, 끝 네 글자, 문서별 끄기, 보내는 내용 보기, 사용자 가림 목록, 문서 전체 찾기, 공문 표기 검사, 캐시 측정, 숨은 지시 실제 API 시험, 다른 제공자, 메모리 전용 키.
- **E:** Ogg Opus, VAD·1초 재인식·확정 규칙, 정밀 전사, 문장↔소리, 모델 자동 고르기, 이어 받기, 꺼짐 복구, 요약 스트리밍·근거로 가기, 낱말 목록, 화자 구분, 파일 가져오기, 외부 전사, 독 아이콘, 메모 지우기, 2시간 시험.
- **F:** 표·목록·서식·그림·머리말, styles.xml 반영, 새 ODT, hwp→ODT, LibreOffice 미리 보기·자동 열기 시험, 무작위 입력.
- **공통:** 접근성 다듬기(키보드 끝까지·낭독기·대비 자동 검사), 큰 e2e 묶음, 성능 측정 표(`docs/dev/` 새 측정 문서).

## 사람(사용자)이 해 줘야 하는 것

이것들이 없어도 위 과제는 막히지 않는다(서명은 건너뛰고, AI·전사는 가짜로 시험한다).

1. **Apple 개발자 프로그램 가입**(연 99달러)과 Developer ID Application 인증서(.p12) → GitHub 저장소 Secrets에 `APPLE_CERTIFICATE`(base64), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, 공증용 `APPLE_API_ISSUER`·`APPLE_API_KEY`·(키 파일 내용) 또는 `APPLE_ID`·`APPLE_PASSWORD`(앱 전용 암호)·`APPLE_TEAM_ID`. 넣은 뒤 `release.yml`을 한 번 수동 실행.
2. (원하면) deb 서명용 GPG 키 → `GPG_PRIVATE_KEY`·`GPG_PASSPHRASE` Secrets, 공개 키를 내려받는 곳에 둘 자리.
3. 실제 맥에서: 서명판 dmg가 경고 없이 열리는지, hwp·hwpx 두 번 누르기(한컴 한글이 깔린 맥이면 충돌 없는지), 첫 녹음 때 마이크 허락 창, 아이콘이 16·32px에서 알아볼 만한지.
4. 실제 우분투에서: 파일 관리자 두 번 누르기, 프로그램 목록 아이콘, GNOME 키링에 키 저장.
5. 실제 API 키로 AI 한 번(고르고 "더 공손하게" → 받기)과 녹음 요약 한 번. 비용이 든다.
6. 실제 프린터로 한 장 찍기(맥·우분투 각각), 양면 프린터면 양면.
7. 고쳐 저장한 .odt를 LibreOffice에서 열어 보기, 고친 .md를 다른 편집기·git diff로 보기.
8. 음성 모델(약 550MB) 내려받기 한 번과 짧은 한국어 녹음 전사 확인.
9. 갈림길 G1~G6 결정.

## 확인이 필요한 사실

- **A:** `tauri icon`의 출력 파일 목록과 맥 틀 판·우분투 틀 없는 판을 나누는 방법. Tauri가 읽는 서명·공증 환경 변수 이름(tauri-bundler 문서). dpkg 트리거가 MIME 데이터베이스를 새로 고치는지. 맥에서 hwp·hwpx 형식 선언이 한컴 한글과 충돌하는지(기술문서 "확인할 것").
- **B:** 쪽 범위를 준 PDF의 쪽 번호가 문서 번호 그대로인지. `lp`가 돌아온 뒤 임시 PDF를 지워도 되는지. 맥 13 이상에서 `lpstat`·`lp` 동작, 공증 앱에서 실행 막힘 여부. 모두 보기를 SVG 축소로 그릴 때의 속도.
- **C:** pulldown-cmark 0.13.x의 목록·인용 안 범위와 줄머리, 표 행 범위, 머리말 범위(기술문서 "확인할 것"). C2의 두 입구 가운데 "블록 하나 = 문단 하나"를 지키는 것.
- **D:** `keyring`의 현재 판·기능 이름·리눅스 빌드 꾸러미. 공식 `anthropic` 크레이트의 라이선스, 기본 주소 바꾸기, `fallbacks`·`output_config` 설정자, 오프라인 빌드. `anthropic-version: 2026-10-21`과 `server-side-fallback-2026-07-01`은 Claude API 안내 자료와 맞는다(이번에 확인).
- **E:** `cpal`·`hound`·`whisper-rs`의 라이선스(특히 whisper-rs), whisper.cpp의 맥·리눅스 빌드(cmake·clang·Metal)와 빌드 중 내려받기 여부, 내장 그래픽 컴퓨터에서 5초 조각 전사가 밀리지 않는지, 모델 받는 곳의 주소와 SHA-256, 강화 런타임에서 마이크 권한(`entitlements.plist`)이 서명판에서 듣는지.
- **F:** LibreOffice가 만든 ODT에서 본문 직속 문단이 `text:span` 하나로 감싸이는 비율(잠금이 너무 많지 않은지), 고친 파일이 LibreOffice에서 오류 없이 열리는지.

## 조율자 결정 (2026-12-18)

갈림길과 차례를 이렇게 정한다. 위 본문과 다르면 이 절이 기준이다.

- **G1 AI HTTP:** D2 작업자가 먼저 확인한다 — crates.io에 Anthropic이 직접 내는 Rust 크레이트가 있는지(저장소가 Anthropic 조직 것인지), 라이선스(MIT·Apache-2.0), 기본 주소 바꾸기(가짜 서버용), `fallbacks`·`output_config`를 보낼 길, 우리 Rust 판(1.97·1.100.0)에서 빌드되는지. **모두 되면 공식 크레이트**, 하나라도 아니면 잠금 파일에 이미 있는 `ureq`를 직접 의존으로 쓴다(요청 몸은 본문 그대로). 어느 쪽이든 `net` 모듈 밖에서는 쓰지 못하게 `clippy.toml`로 막는다.
- **G2 녹음 형식:** WAV.
- **G3 음성 모델 받는 곳:** 공개 모델 저장소의 고정 주소와 SHA-256. 작업자가 주소·해시를 **직접 확인하지 못하면 상수를 비워 두고** `/음성모델`은 "아직 준비 중입니다."로 답하게 한다(짐작한 해시를 넣지 않는다). 확인에 필요한 네트워크 허용은 E 묶음을 시작할 때 조율자가 따로 정한다.
- **G4 whisper:** 앱(`src-tauri`)만 `stt-whisper`를 켠다. `whisper-rs`의 Unlicense는 느슨한 허가로 받아들인다(whisper.cpp는 MIT). 빌드가 안 되면 본문의 물러설 길(녹음·요약만)로 간다.
- **G5 md·odt 지난 모습:** 첫 바퀴는 남기지 않는다.
- **G6 배포:** artifact까지만. Release·태그는 만들지 않는다.
- **차례:** A1·A2·B3는 P0을 기다리지 않고 바로 시작한다(Files가 P0과 겹치지 않는다). `/쪽` → `DocView.showAll()` 잇기는 B4가 `features/barCommands.ts`에서 한다.
- **A1:** 큰 모델이 맡는다. 16·32·128·512픽셀 그림을 조율자가 직접 보고 받는다.
- **A2:** `tauri.conf.json`을 고치지 않는다. `bundle.macOS.entitlements`는 새 파일 `src-tauri/tauri.macos.conf.json`에 둔다(E1의 `infoPlist`도 그 파일에). `README.md`는 X1이 한꺼번에 고친다.
- **P0 밑동:** M3g의 돌아가기(T7)·개발 명령(T8)이 main에 들어오기 전이면 그 커밋 위에서 시작한다.
- "사람이 해 줘야 하는 것"의 9번(G1~G6)은 조율자가 위와 같이 정했으므로 사용자 일이 아니다.

## 사용자 결정 (2026-12-18, 첫 바퀴 도중)

- **데모 릴리스:** 사용자가 음성 전사까지 넣은 데모 설치판을 릴리스하라고 했다. G6("Release·태그는 만들지 않는다")은 이 데모에 한해 풀린다. `release.yml`을 데모 이름표(`demo_tag`)와 함께 돌릴 때만 사전 공개(pre-release)를 만든다.
- **맥은 애플 실리콘만:** 맥은 M1 이후(애플 실리콘)만 지원하고 인텔 맥은 지원하지 않는다. 릴리스·시험판 일감은 `aarch64-apple-darwin`만 빌드한다(위 A2 절의 "universal dmg"는 이 결정으로 바뀌었다). 최소 macOS는 13.
- **음성 모델 받기의 넘겨 가기:** 모델 내려받기에 한해 `huggingface.co`에서 `.hf.co`로 끝나는 호스트로 넘겨 가기를 세 번까지 따른다. 다 받은 뒤 크기와 SHA-256이 맞아야 쓴다.

## 첫 바퀴 진행 상황 (2026-12-22, 첫 바퀴 끝)

- **끝난 것:** 첫 바퀴의 모든 과제(P0, A1~A4, B1~B4, C1~C4, D1~D3, E1~E3, F1~F3, X1).
- **데모 v0.1.0-demo.1(2026-12-18) 뒤에 더한 것:** 파일 연결과 설치 확인 넓히기(A4), 녹음 AI 요약(E3), 네트워크 순회 확인과 README(X1), 데모 1의 고침 묶음(녹음 잠금, 확장자를 붙인 이름으로 조용히 덮어쓰기, 말로 읽은 번호 가림).
- **앞 검토의 작은 것 가운데 닫은 것:** 녹음을 여닫는 동안 `rec_status`가 막히던 것, 모두 제거와 녹음 시작 사이의 틈, `ai_context`와 `ai_cancel` 사이의 틈, `UNSUPPORTED_FORMAT`의 옛 글, `tests/stt.rs`의 낡은 주석. "마크다운을 다른 이름으로 저장할 때 대상 확장자를 보지 않는다"는 재현되지 않았고, 대신 조용한 덮어쓰기를 찾아 고쳤다.
- **두 번째 바퀴로 남은 작은 것:**
  - 녹음 중에 탭을 닫아도 녹음은 이어진다(패널의 표시와 멈추기 단추는 남는다).
  - 한글 글꼴이 없는 컴퓨터에서는 PDF의 글자가 그림으로 들어간다(알림은 뜬다). 맥의 기본 글꼴에서 어떻게 되는지는 확인하지 못했다.
  - 큰 마크다운 열기가 문단 수에 비례해 느리다(1만 문단에 약 7초, 대부분 엔진 안).
  - 다른 곳에 저장의 "이름이 비었는가" 확인과 마지막 이름 바꾸기 사이에 아주 짧은 틈이 있다(그 사이 생긴 같은 이름의 파일은 덮인다). "없을 때만 바꾸기"가 필요하다.
  - 전사 글의 가림은 줄 사이에 갈린 번호, 중간에 다른 말이 낀 번호, 붙여 쓴 지역 번호를 놓친다(화면이 놓칠 수 있다고 알린다).
  - 저장소에 허가서 파일이 없고, 묶음에 든 남의 꾸러미의 허가서 알림을 모으지 않았다.
- **사람이 확인해야 하는 것:** 실제 맥·우분투에서의 설치와 실행, 맥의 "다음으로 열기", 진짜 마이크와 권한 창, 진짜 API 키로의 AI 요청, 진짜 프린터, 한글 입력기, 저장한 파일을 한컴 한글·LibreOffice에서 다시 열기.
- **다음:** `2026-12-22-second-pass-1.md`(움직이는 빛 무대, 공문 표기 검사, 허가서 알림, 소리로 되짚기, 쪽 설정·머리말·각주 조사).
- **CI:** GitHub의 애플 실리콘 빌드 기계 배정이 자주 밀려 맥 일감이 취소되곤 한다(시험 실패가 아니다). 다시 돌리면 된다.
