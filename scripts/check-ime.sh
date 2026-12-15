#!/usr/bin/env bash
# 사용법: scripts/check-ime.sh ibus|fcitx5
# 실제 한글 입력기(ibus-hangul 또는 fcitx5-hangul)를 가상 화면에 띄우고 디버그 앱에 글쇠를 넣어,
# 자동 저장된 문서의 문단 글이 기대와 같은지 본다(수동 점검용, CI 아님).
# 필요한 것: Xvfb dbus-daemon xdotool, 입력기와 한글 엔진(ibus ibus-hangul / fcitx5 fcitx5-hangul), cargo.
# 앱은 `cargo build -p bitgeul`(디버그)로 먼저 만들고 화면 번들(`pnpm -C ui build`)이 있어야 한다.
# 시험 문서는 target/check-ime/ 아래에 둔다(/tmp 아래는 임시 폴더 규칙에 걸려 저장되지 않는다).
# 앱 데이터는 target/check-ime/data 로 따로 둔다. 띄운 프로세스는 pid로만 끈다.
# 환경 변수: CHECK_IME_DISPLAY(화면 번호, 기본 83)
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
APP="$TARGET/debug/bitgeul"
WD="$ROOT/target/check-ime"
DN="${CHECK_IME_DISPLAY:-83}"
DOC="$WD/ime.hwp"
mkdir -p "$WD"

# 점검 문서: testkit의 edit-long.hwp 사본
( cd "$ROOT" && cargo run -q -p bitgeul-core --features testkit --example make_fixtures -- "$WD/fixtures" >/dev/null ) \
  || { echo "[실패] 시험 문서를 만들지 못함"; exit 1; }
cp "$WD/fixtures/edit-long.hwp" "$DOC" || { echo "[실패] 점검 문서를 복사하지 못함"; exit 1; }
[ -x "$APP" ] || { echo "[실패] 디버그 앱이 없음: $APP (cargo build -p bitgeul)"; exit 2; }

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

# 장면 하나: 문서를 새로 복사해 앱을 띄우고, 글쇠를 넣고, 앱을 닫아 저장시킨 뒤 문단 글을 비교한다.
# 점검 문서(edit-long)에는 "가나다라마바사아자차"가 있으므로 기대글은 그 글자를 피해 고른다.
FAILS=0
open_app() {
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
close_app() {
  # 창을 정상 종료시킨다(자동 저장이 끝난 뒤 닫힌다)
  xdotool windowclose "$W" 2>/dev/null || xdotool key --window "$W" ctrl+q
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
  if [ "$ok" -eq 1 ]; then echo "[통과] $name: $*"; else FAILS=$((FAILS+1)); fi
}

# 글쇠는 두벌식 자판 위치다: gksrmf = 한글, gk = 하, ql = 비, dkssudgktpdy = 안녕하세요.
run_scene() { # 이름 글쇠넣는함수 기대글...
  local name="$1" fn="$2"; shift 2
  open_app || { FAILS=$((FAILS+1)); close_app; return; }
  "$fn"
  sleep 0.5
  close_app
  check "$name" "$@"
}
s1() { xdotool type --delay 120 gksrmf; xdotool key space; sleep 0.5; }                       # 한글 + 띄어쓰기
s3() { xdotool type --delay 120 gk; xdotool key Return; sleep 0.5; }                         # 조합 중 Enter
s5() { xdotool type --delay 120 gk; sleep 0.2; xdotool mousemove --window "$W" 640 200 click 1; sleep 0.4
       xdotool mousemove --window "$W" 640 200 click 1; xdotool type --delay 120 ql; sleep 0.5; }  # 조합 중 클릭 뒤 이어 침(하 다음 비)
s8() { xdotool type --delay 15 dkssudgktpdy; xdotool key space; sleep 0.5; }                  # 빠르게 치기

run_scene S1 s1 "한글"
run_scene S3 s3 "하"
run_scene S5 s5 "하" "비"
run_scene S8 s8 "안녕하세요"

if [ "$FAILS" -eq 0 ]; then echo "[통과] 입력기 점검($IM) 모두 통과"; exit 0; fi
echo "[실패] 입력기 점검($IM) $FAILS건 실패 (로그: $WD)"; exit 1
