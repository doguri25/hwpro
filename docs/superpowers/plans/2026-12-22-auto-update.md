# 자동 업데이트 계획 (2026-12-22)

사용자 요청(2026-12-22): "자동업데이트 기능도 넣어줘". 바탕: PRD "설치·업데이트·제거"(조용히 알리고, 한 번 누르면 설치, 서명이 맞는 파일만, 끌 수 있음), 기술문서 "업데이트".

## 쓰는 사람이 겪는 것

1. 앱을 켜고 잠시 뒤, 그리고 켜 둔 동안 하루에 한 번, 새 버전 목록을 읽는다. 없으면 아무것도 보이지 않는다.
2. 새 버전이 있으면 뒤에서 받아 확인까지 끝낸다. 다 되면 알약 하나가 조용히 뜬다: `새 버전 준비됨 · 다시 켜기`. 문서를 가리지 않고 초점을 뺏지 않는다.
3. 누르면(한 번) 열린 문서를 모두 저장하고, 새 버전을 깔고, 앱을 다시 켜고, 열려 있던 문서를 다시 연다. 우분투는 시스템 암호 창이 한 번 뜬다.
4. 누르지 않으면 계속 쓰던 대로 쓴다. 맥은 앱을 끌 때 저절로 새 버전으로 바뀐다(암호가 필요 없다). 우분투는 다음에 켤 때 알약이 다시 뜬다.
5. `/설정`의 "업데이트" 구역: 지금 버전, 자동 업데이트 켬·끔(처음 값 켬), `지금 확인`, 무엇이 나가는지 한 줄. `/업데이트`로 바로 간다.

## 정한 것

| 물음 | 정한 것 | 까닭 |
|---|---|---|
| Tauri 업데이트 플러그인 | 쓰지 않는다. 핵심부에 `update` 모듈을 둔다 | 플러그인은 자체 HTTP(reqwest)로 나간다. "밖으로 나가는 문은 `net` 하나" 규칙에 어긋나고, 버전이 서명 밖에 있다 |
| 무엇에 서명하나 | **목록 글 전체**(버전, 파일 이름·크기·SHA-256). 파일은 그 SHA-256으로 확인한다 | 옛 파일을 새 버전이라 속이는 일을 막는다 |
| 서명 꼴 | OpenSSH 서명(SSHSIG), Ed25519, 이름 공간 `bitgeul-update` | 사용자가 맥에 이미 있는 `ssh-keygen` 한 줄로 열쇠를 만든다. 새 의존이 없다(`ed25519-dalek` 3은 rhwp가 이미 끌고 온다, `sha2`도 이미 있다) |
| 공개 열쇠 | `crates/bitgeul-core/src/update/keys.txt`(한 줄에 하나, 둘까지 받아 열쇠를 바꿀 수 있다). 비어 있으면 업데이트 기능이 꺼진 것으로 보인다 | 열쇠를 만들기 전에도 나머지를 다 만들고 시험할 수 있다 |
| 비밀 열쇠 | GitHub 저장소 Secrets의 `UPDATE_SIGNING_KEY`. 사용자가 직접 넣는다. 대화·저장소·기록에 남기지 않는다 | Global Constraints |
| 목록 파일 자리 | 저장소의 `updates` 가지, 파일 하나 `latest.json`(목록 글과 서명을 함께 담음). `https://raw.githubusercontent.com/doguri25/hwpro/updates/latest.json` | 한 번의 커밋으로 바뀌어 반만 바뀐 때가 없다. GitHub의 `latest` 주소는 사전 공개(데모)를 빼고, API는 횟수 제한이 있다 |
| 설치 파일 자리 | 지금처럼 Release. `https://github.com/doguri25/hwpro/releases/download/v<버전>/<이름>` → `release-assets.githubusercontent.com` 또는 `objects.githubusercontent.com` | 주소는 목록에 적지 않고 버전과 이름으로 만든다. 나갈 수 있는 곳은 이 네 이름뿐(정확히 일치) |
| 어느 파일을 받나 | 묶을 때 넣는 `BITGEUL_UPDATE_TARGET`(`macos-arm64`·`ubuntu22.04-amd64`·`ubuntu24.04-amd64`). 없으면(개발 빌드) 기능 꺼짐 | 설치된 판과 같은 갈래만 받는다 |
| 버전 견주기 | semver. 지금보다 높은 것만. 데모끼리는 `-demo.N`의 숫자 | 낮추기 금지 |
| 개인정보 | 주소만 부른다. 버전·운영체제·식별 값·쿠키를 싣지 않는다. 받는 곳(GitHub)은 IP 주소를 본다 | PRD보다 덜 보낸다 |

## 목록 꼴

`latest.json`(64KB까지): `{"schema":1,"manifest":"<글>","signature":"-----BEGIN SSH SIGNATURE-----\n…"}`. 서명은 `manifest` 글의 UTF-8 바이트에 한다. `manifest`를 푼 것:

```json
{"app":"kr.bitgeul.editor","version":"0.1.0-demo.3","published":"2026-12-22",
 "notes":["바뀐 것 한 줄","…"],
 "files":{"macos-arm64":{"name":"bitgeul_0.1.0-demo.3_macos_arm64.app.tar.gz","bytes":25000000,"sha256":"<16진 64자>"},
          "ubuntu22.04-amd64":{"name":"bitgeul_0.1.0-demo.3_ubuntu22.04_amd64.deb","bytes":1,"sha256":"…"},
          "ubuntu24.04-amd64":{"name":"bitgeul_0.1.0-demo.3_ubuntu24.04_amd64.deb","bytes":1,"sha256":"…"}}}
```

이름은 `[A-Za-z0-9._-]+`, 크기는 200MB까지, `notes`는 다섯 줄·줄마다 120자까지. 모르는 칸은 무시하고, 틀린 것이 하나라도 있으면 통째로 거절한다. **서명을 먼저 확인하고 나서 푼다.**

## 화면과의 약속

```ts
type UpdatePhase = 'off' | 'idle' | 'checking' | 'downloading' | 'ready' | 'installing' | 'installed';
interface UpdateStatus {
  phase: UpdatePhase;            // off = 이 판은 업데이트를 받지 못함(개발 빌드, 공개 열쇠 없음)
  current: string; latest: string | null; notes: string[];
  received: number; bytes: number;
  auto: boolean;                 // 자동 업데이트 켬
  checkedAt: number | null;      // 마지막으로 확인을 마친 때(ms). 이번에 켠 뒤로만
  error: ErrorCode | null;       // 마지막 확인·받기·설치의 실패. 저절로 확인하다 난 실패는 알약으로 알리지 않는다
}
update_status {}            → UpdateStatus
update_check {}             → UpdateStatus   // 사람이 누른 확인. 뒤에서 돌고 곧바로 답한다. 새것이 있으면 받기까지
update_auto { on: boolean } → UpdateStatus   // settings.json에 남긴다
update_install {}           → UpdateStatus   // 받은 파일을 다시 확인하고 깐다. 끝나면 installed
```
앱 쪽 명령 `restart_app`(Tauri): 끝내기 문지기(`exit.rs`)를 거쳐 다시 켠다. 저장할 곳이 필요한 문서가 있으면 지금처럼 묻는다. 진행 알림은 이벤트 `bitgeul://update`(내용 `UpdateStatus`).

새 오류 코드: `UPDATE_OFFLINE`(닿지 못함), `UPDATE_REJECTED`(서명·크기·SHA가 다름), `UPDATE_CANCELLED`(암호 창을 닫음), `UPDATE_MOVE_APP`(맥: 응용 프로그램 폴더 밖이나 읽기 전용 자리에서 실행 중), `UPDATE_FAILED`(그 밖), `UPDATE_BUSY`(녹음 중).

## 안전 규칙

- 서명이나 SHA가 맞지 않으면 받은 것을 지우고 아무것도 하지 않는다. 확인을 끄는 길을 만들지 않는다.
- 설치 직전에 파일을 다시 읽어 SHA-256을 한 번 더 본다.
- 설치 앞에 모든 문서를 저장한다(`flush_all`). 녹음 중이면 하지 않는다.
- 맥: 새 앱을 같은 자리에 풀고 `codesign --verify`와 식별자를 본 뒤, 이름을 **한 번에 맞바꾼다**(`renamex_np` `RENAME_SWAP`). 안 되면 옛 앱을 옆으로 옮기고 새 앱을 넣고, 실패하면 되돌린다. 어느 길에서도 앱이 없는 상태로 끝나지 않는다.
- 우분투: `pkexec /usr/bin/apt-get -y -q -o DPkg::Lock::Timeout=60 install <받은 deb>`. 앱은 관리자 권한을 다른 데 쓰지 않는다. 받은 파일은 사용자 폴더에 있으므로, 같은 사용자로 도는 나쁜 프로그램이 바꿔치기하는 것까지는 막지 못한다(한계로 적는다).
- 자동 확인이 실패해도 조용하다. 사람이 누른 확인만 결과를 말한다.

## 과제

| 과제 | 할 일 | 파일 |
|---|---|---|
| U1 배포 길 | `release.yml`(갈래 이름 넣기, 맥 `.app.tar.gz`, 목록 만들기·서명·확인·`updates` 가지), `scripts/update-manifest.mjs`와 시험, `docs/release/업데이트-열쇠.md`, 기술문서 "업데이트"·"밖으로 나가는 것" 고치기, PRD 표 맞추기 | `.github/`, `scripts/`, `docs/` |
| U2 핵심부와 앱 | `bitgeul-core::update`(확인·받기·설치), `settings.json`, 명령·계약, 모두 제거 목록, `src-tauri`(하루 한 번 확인, `restart_app`, 다시 열기, 맥 끌 때 바꾸기), 개발 서버 가짜(`BITGEUL_UPDATE_FAKE=1`) | `crates/`, `src-tauri/`, `ui/src/lib/protocol.ts` |
| U3 화면 | 알약, 설정 구역, `/업데이트`, 글, 가짜 뒷단, 사용안내 | `ui/`, `docs/사용안내.md` |
| U4 예행 | 데모 3을 내기 **앞에**, 버린 열쇠와 이 기계의 가짜 서버로 진짜 deb 두 판(낮은 것 → 높은 것)을 만들어 확인 → 받기 → `pkexec apt-get` → 다시 켜기 → 문서 다시 열기를 실제 앱에서 끝까지 돌린다. 업데이트 기능의 잘못은 그 판이 나간 뒤에는 업데이트로 고칠 수 없다 | 커밋하지 않는 임시 고침 |

U1·U2·U3은 2026-12-22에 작업 가지에 합쳤다. U1·U3은 위 약속만으로 먼저 시작한다. 데모 3부터 들어가고, **데모 3에서 데모 4로 가는 것이 첫 실제 업데이트**다(데모 1·2에는 이 기능이 없어 손으로 한 번 깔아야 한다).

## 예행한 결과 (U4, 2026-12-22)

우분투 24.04 기계에서 버린 열쇠와 가짜 서버로 진짜 deb 두 판(`0.1.0-demo.3`, `0.1.0-demo.4`)을 만들어 보통 사용자 계정으로 돌렸다.

- 켜고 15초 뒤 저절로 확인하고 받아 알약이 떴다. 서버에 온 요청은 둘(목록, 파일)이고 머리말에 버전·운영체제·식별 값이 없었다.
- 알약 → 암호 → `apt-get` → 다시 켜기까지 됐다. 다시 켠 앱은 새 버전이고, 고치던 문서가 고친 글과 함께 다시 열렸으며, 받아 둔 파일은 지워졌다.
- 암호 창을 닫으면 아무것도 바뀌지 않는다. 암호가 틀리거나 권한 서비스에 닿지 못하면 "업데이트하지 못했습니다"라고 알리고 쓰던 판과 문서가 그대로 남는다.
- 까는 동안 암호 창이 다른 창 뒤에 뜰 수 있어, 우분투에서는 알약이 "암호를 물으면 넣어 주세요"라고 덧붙인다.
- 남은 틈: 다시 켤 때 처음 켤 때의 실행 인자도 함께 넘어간다(tauri). 파일 관리자에서 연 문서를 닫고 업데이트하면 그 문서가 다시 열린다. 해가 없어 두었다.
- 보지 못한 것: 진짜 GNOME 바탕화면의 암호 창, 우분투 22.04, 맥.

## 사람이 할 일

1. 열쇠 만들기와 Secrets에 넣기(`docs/release/업데이트-열쇠.md`). 데모 3을 묶기 전에 필요하다.
2. 맥에서만 확인되는 것: 응용 프로그램 폴더 안의 앱을 바꿀 때 macOS가 "앱 관리" 허락을 묻거나 막는지(막히면 옛 앱이 그대로 남고 실패를 알린다), 끌 때 저절로 바뀌는지, 다시 켠 창이 앞으로 오는지.
3. 실제 맥과 우분투에서 데모 3 → 데모 4 업데이트를 눌러 보기. 맥은 임시 서명이라 바뀐 뒤 마이크 허락과 키 접근을 다시 물을 수 있다.
