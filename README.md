# 빛글 (가칭)

맥과 우분투에서 쓰는 워드프로세서입니다. 지금은 빌드와 실행만 확인하는 뼈대 단계입니다.

## 구성
- `crates/bitgeul-core`: 핵심부(Rust 라이브러리). 화면 의존성이 없습니다. 화면이 부르는 명령은 `commands::dispatch` 한 곳에 정의합니다.
- `src-tauri`: Tauri 2 앱. 명령을 `dispatch`로 넘깁니다.
- `crates/bitgeul-devserver`: 같은 명령을 `127.0.0.1`의 HTTP로 여는 개발용 서버입니다. 브라우저 자동 시험에 씁니다.
- `ui`: 화면(TypeScript, Svelte 5, Vite). 백엔드와는 `ui/src/lib/backend.ts`로만 말합니다.
- `spikes`: 실험용 폴더입니다. 작업공간에서 제외되어 있습니다.

## 준비
Rust, Node 22, pnpm 10, 그리고 Tauri의 리눅스 시스템 패키지(libwebkit2gtk-4.1-dev 등)가 필요합니다.

    pnpm -C ui install

## 실행
- 앱 창으로 개발: `pnpm dev` (화면 개발 서버도 함께 켜집니다)
- 브라우저로 개발: `pnpm dev:web` 후 http://127.0.0.1:5173 을 엽니다. 개발 서버 주소는 `VITE_BITGEUL_DEV_URL`로 바꿉니다(기본 http://127.0.0.1:8787).

## 빌드
- 앱 묶음 만들기: `pnpm build`
- 화면만: `pnpm -C ui build` (타입 검사 포함)
- Rust만: `cargo build --workspace`

## 시험
`pnpm test` 는 `cargo test --workspace` 와 화면 타입 검사를 실행합니다.
`just dev`, `just build`, `just test` 도 같은 일을 합니다.

Tauri 명령은 `pnpm tauri ...` 로 실행합니다(저장소 루트에서).
