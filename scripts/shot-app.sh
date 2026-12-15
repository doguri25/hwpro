#!/usr/bin/env bash
# 사용법: scripts/shot-app.sh <실행파일> <문서> <출력.png>
# 가상 화면(xvfb 1440x900x24)에서 앱을 문서 인자와 함께 띄우고, 창이 뜰 때까지(최대 15초) 기다린 뒤 화면을 찍는다.
# 앱은 single-instance 때문에 D-Bus 세션이 필요해 dbus-run-session 안에서 돈다.
# 창은 xdotool로 앱 pid의 보이는 창을 찾는다(없으면 5초 고정). 띄운 앱은 pid로만 끈다. 테마는 빌드 때 값(VITE_BITGEUL_THEME)이라 촬영용 빌드를 테마별로 따로 한다.
# 환경 변수: SHOT_SETTLE(창이 뜬 뒤 그리기를 기다리는 초, 기본 4)
set -u

if [ "$#" -ne 3 ]; then
  echo "사용법: $0 <실행파일> <문서> <출력.png>" >&2
  exit 2
fi
APP="$1"; DOC="$2"; OUT="$3"
[ -x "$APP" ] || { echo "[실패] 실행 파일이 없음: $APP" >&2; exit 2; }
[ -f "$DOC" ] || { echo "[실패] 문서가 없음: $DOC" >&2; exit 2; }
for t in xvfb-run dbus-run-session import; do
  command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }
done

# 바깥 단계: D-Bus 세션과 가상 화면으로 감싸 자기 자신을 다시 부른다
if [ -z "${SHOT_APP_INNER:-}" ]; then
  APP="$(readlink -f "$APP")"; DOC="$(readlink -f "$DOC")"
  mkdir -p "$(dirname "$OUT")"; OUT="$(cd "$(dirname "$OUT")" && pwd)/$(basename "$OUT")"
  # dbus·포털이 쏟는 잡음은 실패했을 때만 끝부분을 보인다
  NOISE="$(mktemp -t shot-app-noise.XXXXXX.log)"
  dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" \
    env SHOT_APP_INNER=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 bash "$0" "$APP" "$DOC" "$OUT" 2>"$NOISE"
  RC=$?
  if [ "$RC" -ne 0 ]; then tail -15 "$NOISE" >&2; fi
  rm -f "$NOISE"
  exit "$RC"
fi

# 안쪽 단계(안내·실패 글은 표준 출력으로 낸다. 표준 오류는 잡음 쪽으로 간다): 이제 DISPLAY 와 D-Bus 가 있다
LOG="$(mktemp -t shot-app.XXXXXX.log)"
"$APP" "$DOC" >"$LOG" 2>&1 &
PID=$!
cleanup() {
  if kill -0 "$PID" 2>/dev/null; then
    kill "$PID" 2>/dev/null
    for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$PID" 2>/dev/null || break; sleep 0.3; done
    kill -9 "$PID" 2>/dev/null || true
  fi
  wait "$PID" 2>/dev/null || true
  rm -f "$LOG"
}
trap cleanup EXIT

START=$(date +%s.%N)
FOUND=0
if command -v xdotool >/dev/null; then
  for _ in $(seq 1 75); do
    kill -0 "$PID" 2>/dev/null || { tail -20 "$LOG"; echo "[실패] 앱이 창을 띄우기 전에 끝남"; exit 1; }
    # 이름 검색은 로케일이 C이면 한글이 안 맞아서, 띄운 앱의 pid로 보이는 창을 찾는다
    if [ -n "$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null)" ]; then FOUND=1; break; fi
    sleep 0.2
  done
  [ "$FOUND" -eq 1 ] || { echo "[실패] 15초 안에 창이 뜨지 않음"; exit 1; }
else
  echo "[알림] xdotool 이 없어 5초 고정으로 기다림"
  sleep 5
fi
UP=$(date +%s.%N)
echo "[확인] 창이 뜨기까지 $(awk -v a="$START" -v b="$UP" 'BEGIN { printf "%.1f", b - a }')초"

sleep "${SHOT_SETTLE:-4}"
kill -0 "$PID" 2>/dev/null || { tail -20 "$LOG"; echo "[실패] 찍기 전에 앱이 끝남"; exit 1; }
import -window root "$OUT" || { echo "[실패] 화면 찍기 실패"; exit 1; }
echo "[확인] 찍음: $OUT ($(stat -c %s "$OUT") 바이트)"
