# 빛글(가칭)

맥(애플 실리콘)과 우분투에서 hwp·hwpx를 원본 서식 그대로 고치는 워드프로세서. Tauri 2, Rust 핵심부(`crates/bitgeul-core`), Svelte 5 화면(`ui`).

## 확인하는 법
- 핵심부: `cargo test --workspace --all-features`, `cargo clippy --workspace --all-features --all-targets -- -D warnings`
- 시험 하나: `cargo test -p bitgeul-core --all-features --test <이름>`
- 화면: `pnpm -C ui check`, `pnpm -C ui test`
- 명령 약속(JSON)을 바꾸면 `UPDATE_CONTRACT=1`로 `contract` 시험을 한 번 돌려 파일을 새로 만든 뒤, 변수 없이 다시 돌려 확인한다. `ui/src/lib/protocol.ts`도 함께 고친다.
- 의존을 바꾸면 `node scripts/notices.mjs --check`, 네트워크를 건드리면 `bash scripts/check-no-network.sh`

## 지킬 것
- 고치지 않은 곳은 저장해도 원본과 같아야 한다. `preserve/`의 검사는 새 규칙, 독립 검사, 거절 시험을 함께 더할 때만 넓힌다.
- 파일은 `fsio`로 원자적으로 쓴다. 저장 중 실패해도 사용자의 글을 잃지 않는다.
- 네트워크는 `bitgeul-core::net`의 허용 목록으로만 나간다.
- 키와 비밀 값은 운영체제 보안 저장소에만 둔다. 코드, 시험, 기록, 화면에 넣지 않는다.
- 화면은 파일 경로를 다루지 않는다. 화면 글은 한국어로 쓴다. 한국 전통풍 장식은 쓰지 않는다.
- 새 의존은 MIT, Apache, BSD 계열만 쓴다. 다른 라이선스는 먼저 묻는다.

## 일하는 순서
- 전체를 먼저 얇게 완성하고 그다음 깊이 다듬는다.
- 스킬은 맡은 일에 맞을 때만 쓴다. 단순한 질문과 작은 수정에는 부르지 않는다.
