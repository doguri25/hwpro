# M2 조사: 우분투 한글 조합 입력

제품 코드가 아니다. WebKitGTK 웹뷰(wry 0.58.2)에서 한글 조합 이벤트가 어떻게 오는지 실제 입력기로 본 실험이고, 결과는 `docs/dev/M2-조사.md`에 정리했다.

| 파일 | 하는 일 |
| --- | --- |
| `wryhost/` | wry 창 하나에 `bench/ime.html`을 띄우는 작은 프로그램. 환경 변수 `PREEDIT=on|off|keep`으로 조합 미리보기를, `OWNIM=1`로 GTK 입력기 연결을 직접 붙이는 길을 고른다 |
| `bench/ime.html` | 입력 이벤트를 모두 적는 쪽(숨은 textarea / contenteditable) |
| `bench/im_up.sh`, `bench/im_down.sh` | xvfb 안에서 ibus 또는 fcitx5 띄우기와 내리기 |
| `bench/drive.sh`, `bench/run_case.sh` | xdotool로 글쇠를 넣어 시나리오 하나 돌리기 |
| `bench/merge.py`, `bench/summarize.py` | 기록 모으기 |
| `bench/chromium_ime.js` | Chromium에서 CDP로 조합 이벤트를 흉내 내는 규칙 시험 |
| `bench/host_webkit.py` | GTK 바인딩으로 같은 웹뷰를 띄우는 대조용(파이썬 3.12) |
| `run_all.sh` | `wryhost`를 빌드하고 입력기 둘 × 시나리오 전부를 돌린다. 결과는 `w-ibus/`, `w-fcitx5/`, `chromium/` |

필요한 꾸러미(우분투 24.04): `ibus ibus-hangul ibus-gtk3 fcitx5 fcitx5-hangul fcitx5-frontend-gtk3 dbus-x11 xclip xdotool xvfb`.

```bash
./run_all.sh
```
