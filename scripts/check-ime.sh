#!/usr/bin/env bash
# 사용법: scripts/check-ime.sh ibus|fcitx5
# 실제 한글 입력기(ibus-hangul 또는 fcitx5-hangul)를 가상 화면에 띄우고 디버그 앱에 글쇠를 넣어,
# 자동 저장된 문서의 문단 글이 기대와 같은지 본다(수동 점검용, CI 아님).
# 필요한 것: Xvfb dbus-daemon xdotool python3(libX11로 닫기 요청을 보냄), 입력기와 한글 엔진(ibus ibus-hangul / fcitx5 fcitx5-hangul), cargo.
# 앱: 화면 번들(`pnpm -C ui build`)을 만든 뒤 번들을 싣는 빌드로 만든다:
#   cargo build -p bitgeul --features tauri/custom-protocol   (기본으로 쓰는 $CARGO_TARGET_DIR/debug/bitgeul)
# `--features tauri/custom-protocol` 없이 만든 디버그 앱은 화면을 devUrl(localhost:5173)에서 받으므로 그 포트에
# 다른 작업의 vite가 떠 있으면 엉뚱한 화면을, 없으면 빈 창을 띄운다. 다른 실행 파일은 CHECK_IME_APP=<경로>.
# 디버그 빌드여야 한다: AI 제안 장면(S15~S17)의 가짜 제공자는 디버그 빌드에만 들어 있다.
# 시험 문서는 target/check-ime/ 아래에 둔다(/tmp 아래는 임시 폴더 규칙에 걸려 저장되지 않는다).
# 앱 데이터는 target/check-ime/data 로 따로 둔다. 띄운 프로세스는 pid로만 끈다.
# 환경 변수: CHECK_IME_DISPLAY(화면 번호, 기본 83), CHECK_IME_APP(앱 실행 파일), CHECK_IME_ONLY(그 장면만, 예: S13)
set -u

IM="${1:-}"
case "$IM" in
  ibus | fcitx5) ;;
  *) echo "사용법: $0 ibus|fcitx5" >&2; exit 2 ;;
esac
for t in Xvfb dbus-daemon xdotool cargo; do
  command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }
done
if [ "$IM" = ibus ]; then
  for t in ibus ibus-daemon gsettings; do command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }; done
else
  for t in fcitx5 fcitx5-remote; do command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }; done
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
APP="${CHECK_IME_APP:-$TARGET/debug/bitgeul}"
WD="$ROOT/target/check-ime"
DN="${CHECK_IME_DISPLAY:-83}"
DOC="$WD/ime.hwp"
mkdir -p "$WD"

# 점검 문서: testkit의 edit-long.hwp 사본
( cd "$ROOT" && cargo run -q -p bitgeul-core --features testkit --example make_fixtures -- "$WD/fixtures" >/dev/null ) \
  || { echo "[실패] 시험 문서를 만들지 못함"; exit 1; }
cp "$WD/fixtures/edit-long.hwp" "$DOC" || { echo "[실패] 점검 문서를 복사하지 못함"; exit 1; }
[ -x "$APP" ] || { echo "[실패] 앱이 없음: $APP (cargo build -p bitgeul --features tauri/custom-protocol)"; exit 2; }

PIDS="$WD/pids"; : > "$PIDS"
APP_PID=""
cleanup() {
  [ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null
  if [ "$IM" = ibus ]; then ibus exit >/dev/null 2>&1; fi
  sleep 1
  tac "$PIDS" | while read -r p; do kill "$p" 2>/dev/null; done
}
trap cleanup EXIT

# 화면, D-Bus 세션, 입력기를 띄운다
Xvfb ":$DN" -screen 0 1280x800x24 >"$WD/xvfb.log" 2>&1 & echo $! >> "$PIDS"
sleep 1
read -r ADDR < <(dbus-daemon --session --fork --print-address=1 --print-pid=3 3>"$WD/dbus.pid")
cat "$WD/dbus.pid" >> "$PIDS"
export DISPLAY=":$DN" DBUS_SESSION_BUS_ADDRESS="$ADDR"
if [ "$IM" = ibus ]; then
  gsettings set org.freedesktop.ibus.general preload-engines "['hangul']"
  gsettings set org.freedesktop.ibus.general engines-order "['hangul']"
  ibus-daemon -drx --verbose >"$WD/ibus.log" 2>&1
  sleep 3
  pgrep -f "ibus-daemon -drx" -n >> "$PIDS"
  ibus engine hangul
  GIM=ibus
else
  mkdir -p "$WD/xdg/fcitx5"
  printf '[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=hangul\n\n[Groups/0/Items/0]\nName=keyboard-us\nLayout=\n\n[Groups/0/Items/1]\nName=hangul\nLayout=\n\n[GroupOrder]\n0=Default\n' > "$WD/xdg/fcitx5/profile"
  XDG_CONFIG_HOME="$WD/xdg" fcitx5 >"$WD/fcitx5.log" 2>&1 & echo $! >> "$PIDS"
  sleep 3
  GIM=fcitx
fi
export GTK_IM_MODULE=$GIM XMODIFIERS="@im=$GIM" QT_IM_MODULE=$GIM
export WEBKIT_DISABLE_DMABUF_RENDERER=1 LANG=C.UTF-8 NO_AT_BRIDGE=1
# AI 제안 장면(S15~S17)은 앱에 든 가짜 제공자로 띄운다(디버그 빌드만 본다. 네트워크로 나가지 않는다).
export BITGEUL_AI_FAKE=1

# 장면 하나: 문서를 새로 복사해 앱을 띄우고, 글쇠를 넣고, 앱을 닫아 저장시킨 뒤 문단 글을 비교한다.
# 점검 문서(edit-long)에는 "가나다라마바사아자차"가 있으므로 기대글은 그 글자를 피해 고른다.
FAILS=0
open_app() {
  # ibus는 한/영 상태를 앱이 바뀌어도 이어 가므로, 엔진을 다시 골라 영문 상태에서 시작하게 한다(한/영 글쇠가 늘 한글로 바꾸도록).
  if [ "$IM" = ibus ]; then ibus engine xkb:us::eng >/dev/null 2>&1; ibus engine hangul; fi
  cp "$WD/fixtures/edit-long.hwp" "$DOC"
  rm -rf "$WD/data"; mkdir -p "$WD/data"
  XDG_DATA_HOME="$WD/data" "$APP" "$DOC" >"$WD/app.log" 2>&1 &
  APP_PID=$!
  W=""
  for _ in $(seq 1 75); do
    kill -0 "$APP_PID" 2>/dev/null || { tail -20 "$WD/app.log"; echo "[실패] 앱이 창을 띄우기 전에 끝남"; return 1; }
    W="$(xdotool search --onlyvisible --pid "$APP_PID" 2>/dev/null | head -1)"
    [ -n "$W" ] && break
    sleep 0.2
  done
  [ -n "$W" ] || { echo "[실패] 15초 안에 창이 뜨지 않음"; return 1; }
  sleep 4
  grep -q "입력기\].*못" "$WD/app.log" && { grep "입력기" "$WD/app.log"; echo "[실패] 조합 미리보기를 켜지 못함"; return 1; }
  xdotool windowfocus "$W" 2>/dev/null
  # 종이(문서 첫 쪽 위쪽)를 눌러 글 입력 자리를 잡고, 한/영 글쇠로 한글 상태로 바꾼다
  xdotool mousemove --window "$W" 640 200 click 1; sleep 0.5
  xdotool key Hangul; sleep 0.3
  return 0
}
# 창 관리자 없이 창 닫기 단추를 누른 것과 같은 요청(WM_DELETE_WINDOW)을 보낸다.
# `xdotool windowclose`는 창을 부숴(XDestroyWindow) 앱이 X 오류로 바로 끝나므로 닫기 길을 시험하지 못한다.
wm_close() {
  python3 - "$1" <<'PY'
import ctypes, ctypes.util, sys
x = ctypes.cdll.LoadLibrary(ctypes.util.find_library('X11'))
x.XOpenDisplay.restype = ctypes.c_void_p; x.XOpenDisplay.argtypes = [ctypes.c_char_p]
x.XInternAtom.restype = ctypes.c_ulong; x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
class Ev(ctypes.Structure):
    _fields_ = [('type', ctypes.c_int), ('serial', ctypes.c_ulong), ('send_event', ctypes.c_int),
                ('display', ctypes.c_void_p), ('window', ctypes.c_ulong), ('message_type', ctypes.c_ulong),
                ('format', ctypes.c_int), ('data', ctypes.c_long * 5), ('pad', ctypes.c_long * 12)]
x.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.POINTER(Ev)]
x.XFlush.argtypes = [ctypes.c_void_p]; x.XCloseDisplay.argtypes = [ctypes.c_void_p]
d = x.XOpenDisplay(None)
if not d: sys.exit(1)
w = int(sys.argv[1])
e = Ev(type=33, send_event=1, display=d, window=w, message_type=x.XInternAtom(d, b'WM_PROTOCOLS', 0), format=32)
e.data[0] = x.XInternAtom(d, b'WM_DELETE_WINDOW', 0)
x.XSendEvent(d, w, 0, 0, ctypes.byref(e)); x.XFlush(d); x.XCloseDisplay(d)
PY
}
close_app() {
  # 창을 정상 종료시킨다(자동 저장이 끝난 뒤 닫힌다)
  wm_close "$W" || echo "[알림] 닫기 요청을 보내지 못함"
  for _ in $(seq 1 50); do kill -0 "$APP_PID" 2>/dev/null || break; sleep 0.3; done
  kill -0 "$APP_PID" 2>/dev/null && { kill "$APP_PID" 2>/dev/null; echo "[알림] 앱이 스스로 끝나지 않아 pid로 끝냄"; }
  wait "$APP_PID" 2>/dev/null; APP_PID=""
}
doc_lines() { ( cd "$ROOT" && cargo run -q -p bitgeul-core --example doc_text -- "$DOC" ); }
check() { # 이름 기대글...  (문서 전체 문단 글에 기대글이 모두 들어 있어야 한다)
  local name="$1" all want ok=1; shift
  all="$(doc_lines)"
  for want in "$@"; do
    printf '%s' "$all" | grep -qF -- "$want" || { echo "[실패] $name: '$want' 없음"; ok=0; }
  done
  if [ "$ok" -eq 1 ]; then echo "[통과] $name: $*"; else FAILS=$((FAILS+1)); printf '%s\n' "$all" | head -3 | sed 's/^/    문단: /'; fi
}

# 글쇠는 두벌식 자판 위치다: gksrmf = 한글, gk = 하, ql = 비, dkssudgktpdy = 안녕하세요.
# 글쇠를 넣은 뒤 닫기까지 기다리는 시간(초)은 SCENE_WAIT(기본 0.5)로 바꾼다.
run_scene() { # 이름 글쇠넣는함수 기대글...
  local name="$1" fn="$2"; shift 2
  if [ -n "${CHECK_IME_ONLY:-}" ] && [ "$CHECK_IME_ONLY" != "$name" ]; then return; fi
  open_app || { FAILS=$((FAILS+1)); close_app; return; }
  "$fn"
  sleep "${SCENE_WAIT:-0.5}"
  close_app
  check "$name" "$@"
}
s1() { xdotool type --delay 120 gksrmf; xdotool key space; sleep 0.5; }                       # 한글 + 띄어쓰기
s3() { xdotool type --delay 120 gk; xdotool key Return; sleep 0.5; }                         # 조합 중 Enter
s5() { xdotool type --delay 120 gk; sleep 0.2; xdotool mousemove --window "$W" 640 200 click 1; sleep 0.4
       xdotool mousemove --window "$W" 640 200 click 1; xdotool type --delay 120 ql; xdotool key space; sleep 0.5; }  # 조합 중 클릭 뒤 이어 침(하 다음 비)
# 빠르게 치기: 글이 모두 들어가는가만 본다(마지막 글이 저장에 닿을 때까지 기다린 뒤 닫는다). 치자마자 닫기는 S11.
s8() { xdotool type --delay 15 dkssudgktpdy; xdotool key space; sleep 3; }                    # 빠르게 치기
# 조합 중 Ctrl+S: 앱을 닫기 전에 파일을 본다(지금 저장이 조합을 확정하고 저장했는가).
s9() { xdotool type --delay 120 gk; sleep 0.3; xdotool key ctrl+s; sleep 2
       check S9-저장직후 "하"; }
# 조합 중 창 닫기: 조합 글이 확정되어 저장된 뒤 닫히는가.
s10() { xdotool type --delay 120 ql; }
# 빠르게 친 뒤 0.5초 만에 창 닫기: 화면이 아직 보내지 못한 고침까지 저장된 뒤 닫히는가.
s11() { xdotool type --delay 15 dkssudgktpdy; xdotool key space; sleep 0.5; }
# 빠르게 친 뒤 0.2초 만에 창 닫기(S11보다 빠르게): 화면 줄에 남은 고침과 끝 글자까지 저장된 뒤 닫히는가.
s12() { xdotool type --delay 15 dkssudgktpdy; xdotool key space; }
# 선택을 넓히자마자 복사(Shift+← 세 번 곧바로 Ctrl+C): 줄이 빈 뒤의 선택 글이 체계 클립보드에 들어가는가(xclip이 있으면 본다),
# 그리고 오른쪽 화살표로 선택 뒤 끝에 접은 뒤 붙이면 그 글이 들어가는가.
s13() { xdotool type --delay 120 gksrmf; xdotool key space; sleep 1
        xdotool key shift+Left shift+Left shift+Left ctrl+c; sleep 1.5
        if command -v xclip >/dev/null; then
          local clip; clip="$(timeout 3 xclip -o -selection clipboard 2>/dev/null)"
          if [ "$clip" = "한글 " ]; then echo "[통과] S13-클립보드: '$clip'"; else echo "[실패] S13-클립보드: '$clip' (기대 '한글 ')"; FAILS=$((FAILS+1)); fi
        fi
        xdotool key Right ctrl+v; sleep 1; }
# 조합 중에 종이의 빈 곳을 오른쪽으로 누르고 그대로 이어 친다(브라우저 메뉴가 뜨면 뒤 글쇠를 모두 삼킨다)
s14() { xdotool type --delay 120 "gksrmf"; sleep 0.4; xdotool mousemove --window "$W" 700 420 click 3; sleep 1
        xdotool type --delay 120 "dlqfur"; sleep 0.5; }
# 둘째 문단을 고르고 막대(찾기 글쇠로 열고 비운다)에서 부탁해 제안 카드를 띄운다. 가짜 답은 글 끝에 " (고침)"을 붙인다.
# 기계가 바쁘면 카드가 늦게 뜬다: 기다리는 시간(초)은 AI_WAIT(기본 5)로 늘린다.
ai_card() { xdotool mousemove --window "$W" 640 388 click 1; sleep 0.8; xdotool key Home shift+End; sleep 0.8
            xdotool key ctrl+f; sleep 0.8; xdotool key ctrl+a BackSpace; xdotool type --delay 120 gksrmf; sleep 0.5
            xdotool key Return; sleep "${AI_WAIT:-5}"; }
paper() { xdotool mousemove --window "$W" 640 260 click 1; sleep 1; }
# 제안 카드가 뜬 채 막대에서 이어 친다. 막대 글을 잘라 카드를 닫고 종이에 붙여 저장된 글로 본다.
s15() { ai_card; xdotool type --delay 120 rmflrh; xdotool key space; sleep 1; xdotool key ctrl+a ctrl+x; sleep 1
        xdotool key Escape; sleep 1; paper; xdotool key ctrl+v; sleep 2; }
# 종이로 와 Enter로 카드를 부른 뒤 이어 친다.
s16() { ai_card; paper; xdotool key Return; sleep 1; xdotool type --delay 120 rmflrh; xdotool key space; sleep 2; }
# 종이에서 부른 카드를 두 번째 Enter로 받는다(카드가 정말 떠서 글쇠를 듣고 있었는가).
s17() { ai_card; paper; xdotool key Return; sleep 1; xdotool key Return; sleep 2; }

run_scene S1 s1 "한글"
run_scene S3 s3 "하"
run_scene S5 s5 "하" "비"
run_scene S8 s8 "안녕하세요"
run_scene S9 s9 "하"
run_scene S10 s10 "비"
run_scene S11 s11 "안녕하세요"
SCENE_WAIT=0.2 run_scene S12 s12 "안녕하세요"
run_scene S13 s13 "한글 한글"
run_scene S14 s14 "한글입력"
run_scene S15 s15 "그리고 "
run_scene S16 s16 "그리고 "
run_scene S17 s17 " (고침)"

if [ "$FAILS" -eq 0 ]; then echo "[통과] 입력기 점검($IM) 모두 통과"; exit 0; fi
echo "[실패] 입력기 점검($IM) $FAILS건 실패 (로그: $WD)"; exit 1
