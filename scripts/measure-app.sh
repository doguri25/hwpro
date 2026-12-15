#!/usr/bin/env bash
# 사용법: scripts/measure-app.sh <실행파일> [문서...]
# 가상 화면(xvfb 1440x900x24)에서 앱을 문서 인자와 함께 차갑게 띄워 다음을 잰다(T17 측정, docs/dev/M1-측정.md).
#   window_s  실행부터 앱 pid의 보이는 창이 잡히기까지(xdotool, 0.05초 간격)
#   white_s   실행부터 화면 가운데 400x400의 흰색 비율이 0.6을 넘기까지(첫 쪽이 보인 때의 어림, 찍는 데 0.1~0.2초 듦)
#   rss_kb·pss_kb  기다린 뒤 앱과 그 자손 프로세스(WebKitWebProcess·WebKitNetworkProcess 등) 전부의 합.
#             RSS는 ps -o rss, PSS는 /proc/<pid>/smaps_rollup. 프로세스별 값도 함께 찍는다.
# 앱은 single-instance 때문에 D-Bus 세션이 필요해 dbus-run-session 안에서 돈다(shot-app.sh와 같은 방식).
# 띄운 앱은 pid로만 끈다.
# 환경 변수: MEASURE_SETTLE(창이 뜬 뒤 메모리를 재기 전까지 기다리는 초, 기본 10)
set -u

if [ "$#" -lt 1 ]; then
  echo "사용법: $0 <실행파일> [문서...]" >&2
  exit 2
fi
for t in xvfb-run dbus-run-session import convert xdotool; do
  command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }
done

# 바깥 단계: D-Bus 세션과 가상 화면으로 감싸 자기 자신을 다시 부른다
if [ -z "${MEASURE_APP_INNER:-}" ]; then
  APP="$(readlink -f "$1")"; shift
  [ -x "$APP" ] || { echo "[실패] 실행 파일이 없음: $APP" >&2; exit 2; }
  DOCS=()
  for d in "$@"; do
    [ -f "$d" ] || { echo "[실패] 문서가 없음: $d" >&2; exit 2; }
    DOCS+=("$(readlink -f "$d")")
  done
  NOISE="$(mktemp -t measure-app-noise.XXXXXX.log)"
  dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" \
    env MEASURE_APP_INNER=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 bash "$0" "$APP" "${DOCS[@]}" 2>"$NOISE"
  RC=$?
  if [ "$RC" -ne 0 ]; then tail -15 "$NOISE" >&2; fi
  rm -f "$NOISE"
  exit "$RC"
fi

# 안쪽 단계: 이제 DISPLAY 와 D-Bus 가 있다
APP="$1"; shift
LOG="$(mktemp -t measure-app.XXXXXX.log)"
SHOT="$(mktemp -t measure-app.XXXXXX.png)"
START=$(date +%s.%N)
"$APP" "$@" >"$LOG" 2>&1 &
PID=$!
cleanup() {
  if kill -0 "$PID" 2>/dev/null; then
    kill "$PID" 2>/dev/null
    for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$PID" 2>/dev/null || break; sleep 0.3; done
    kill -9 "$PID" 2>/dev/null || true
  fi
  wait "$PID" 2>/dev/null || true
  rm -f "$LOG" "$SHOT"
}
trap cleanup EXIT

since() { awk -v a="$START" -v b="$(date +%s.%N)" 'BEGIN { printf "%.2f", b - a }'; }

WINDOW=""
for _ in $(seq 1 300); do
  kill -0 "$PID" 2>/dev/null || { tail -20 "$LOG"; echo "[실패] 앱이 창을 띄우기 전에 끝남"; exit 1; }
  if [ -n "$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null)" ]; then WINDOW=$(since); break; fi
  sleep 0.05
done
[ -n "$WINDOW" ] || { echo "[실패] 15초 안에 창이 뜨지 않음"; exit 1; }

# 문서를 준 때만 첫 쪽을 기다린다(최대 30초)
WHITE=null
if [ "$#" -gt 0 ]; then
  for _ in $(seq 1 300); do
    import -window root "$SHOT" 2>/dev/null || true
    T=$(since)
    M=$(convert "$SHOT" -gravity center -crop 400x400+0+0 +repage -colorspace gray -threshold 95% -format '%[fx:mean]' info: 2>/dev/null || echo 0)
    if awk -v m="$M" 'BEGIN { exit !(m >= 0.6) }'; then WHITE=$T; break; fi
    awk -v a="$START" -v b="$(date +%s.%N)" 'BEGIN { exit !(b - a < 30) }' || break
  done
fi

sleep "${MEASURE_SETTLE:-10}"
# MEASURE_TABS=N이면 Ctrl+Tab을 1.5초 간격으로 N번 눌러 탭을 돌며 각 문서를 한 번씩 보인 뒤 잰다
if [ -n "${MEASURE_TABS:-}" ]; then
  WID=$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)
  for _ in $(seq 1 "$MEASURE_TABS"); do
    xdotool windowactivate --sync "$WID" key --clearmodifiers ctrl+Tab 2>/dev/null || xdotool key ctrl+Tab
    sleep 1.5
  done
  sleep 3
fi
kill -0 "$PID" 2>/dev/null || { tail -20 "$LOG"; echo "[실패] 재기 전에 앱이 끝남"; exit 1; }

# 기다린 뒤 가운데 흰색 비율(문서 없이 띄웠을 때 판정이 거짓으로 서지 않는지 보는 대조값)
import -window root "$SHOT" 2>/dev/null || true
CENTER=$(convert "$SHOT" -gravity center -crop 400x400+0+0 +repage -colorspace gray -threshold 95% -format '%[fx:mean]' info: 2>/dev/null || echo null)
# MEASURE_SHOT=<경로>이면 이 그림을 남긴다(탭이 몇 개 떴는지 눈으로 볼 때)
if [ -n "${MEASURE_SHOT:-}" ]; then cp "$SHOT" "$MEASURE_SHOT"; fi

# 앱과 그 자손 전부
descend() { local p; for p in $(pgrep -P "$1"); do echo "$p"; descend "$p"; done; }
PIDS="$PID $(descend "$PID")"
RSS=0; PSS=0; N=0; DETAIL=""
for p in $PIDS; do
  r=$(ps -o rss= -p "$p" 2>/dev/null | tr -d ' ')
  [ -n "$r" ] || continue
  s=$(awk '/^Pss:/ { print $2 }' "/proc/$p/smaps_rollup" 2>/dev/null)
  s=${s:-0}
  name=$(ps -o comm= -p "$p" 2>/dev/null)
  RSS=$((RSS + r)); PSS=$((PSS + s)); N=$((N + 1))
  DETAIL="$DETAIL $name:rss=$r,pss=$s"
done
echo "{\"docs\":$#,\"window_s\":$WINDOW,\"white_s\":$WHITE,\"center_white\":$CENTER,\"procs\":$N,\"rss_kb\":$RSS,\"pss_kb\":$PSS}"
echo "[프로세스]$DETAIL"
