# 빛글 (가칭)

맥과 우분투에서 쓰는 워드프로세서입니다. 받은 한글 문서(hwp, hwpx)를 열어 글을 고치고, 원본 서식을 지키며 저장하는 데까지 만들었습니다.

## 지금 되는 것
- hwp, hwpx 열어 보기. 여러 문서는 탭으로 엽니다.
- 글 고치기: 치기와 지우기, 문단 나누기와 합치기, 선택, 복사와 붙여넣기, 되돌리기, 표 칸 안의 글.
- 자동 저장. 고치지 않은 부분은 원본 그대로 두고 저장합니다. 원본대로 다시 쓸 수 없는 부분은 잠겨서 고쳐지지 않습니다.
- 처음 고칠 때 받은 원본을 따로 보관하고, 받은 원본으로 되돌릴 수 있습니다.
- 찾기와 바꾸기: 입력 막대에 따옴표로 찾고, "찾을 말" "바꿀 말"로 바꿀 곳을 종이 위에 미리 본 뒤 한 번에 바꿉니다. 되돌리기 한 번에 모두 돌아옵니다.

## 아직 안 되는 것
글자·문단 모양 바꾸기, 그림과 표 넣기, 글상자·머리말·각주 안 찾기, odt와 마크다운, PDF 내보내기, 인쇄, AI 도움, 녹음과 전사는 다음 단계에서 만듭니다.
저장한 문서가 한컴 한글에서 잘 열리는지는 아직 확인하지 못했습니다. 중요한 문서는 사본으로 써 보세요.
측정값과 알려진 한계는 `docs/dev/M2-측정.md`에 있습니다.

## 시험판 받기
main에 올릴 때마다 GitHub Actions의 "시험판 만들기"가 설치 파일을 만듭니다. 서명과 공증을 받지 않은 시험판입니다.

1. 저장소의 Actions 탭에서 왼쪽의 "시험판 만들기"를 고르고, 맨 위의 성공한 실행을 엽니다(GitHub에 로그인해야 합니다).
2. 아래쪽 Artifacts에서 받습니다. 맥은 `bitgeul-trial-macos`, 우분투는 `bitgeul-trial-ubuntu-24.04` 또는 `bitgeul-trial-ubuntu-22.04`입니다. zip을 풀면 설치 파일이 나옵니다.

맥: dmg를 열어 빛글을 응용 프로그램 폴더로 옮깁니다. 처음 열면 막히므로, 한 번 열어 본 뒤 시스템 설정 > 개인정보 보호 및 보안에서 "그래도 열기"를 누릅니다. 지울 때는 응용 프로그램 폴더에서 휴지통으로 옮깁니다.

우분투: 받은 폴더에서 설치합니다. 프로그램 목록에 빛글이 생깁니다.

    sudo apt install ./bitgeul_0.1.0_amd64.deb

지울 때:

    sudo apt remove bitgeul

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
`pnpm test` 는 `cargo test --workspace --all-features`, 화면 타입 검사, 화면 단위 시험을 실행합니다.
브라우저로 화면을 모는 시험은 `pnpm -C ui e2e` 입니다.
`just dev`, `just build`, `just test` 도 같은 일을 합니다.

Tauri 명령은 `pnpm tauri ...` 로 실행합니다(저장소 루트에서).
