#!/usr/bin/env bash
# 사용법: scripts/measure-app-edit.sh <앱 실행 파일> <문서.hwp>... [횟수는 MEASURE_RUNS, 기본 3]
# 글쇠 간격(ms)은 MEASURE_TYPE_DELAY(기본 30). 사람이 치는 빠르기(100~150)로도 재서 글쇠가 밀리는 몫을 가른다.
# 실제 앱(WebKitGTK)에서 글자 50개를 30ms 간격으로 친 뒤(xdotool type --delay 30), 마지막 글자부터 파일에 그 글이
# 저장될 때까지의 시간을 잰다(M2 T18, docs/dev/M2-측정.md. PRD 자동 저장 2초).
#   - 가상 화면(xvfb 1440x900)과 D-Bus 세션 안에서 돈다(measure-app.sh와 같은 방식). 띄운 앱은 pid로만 끈다.
#   - 문서는 실행마다 target/measure-app-edit/ 아래로 복사해 연다(/tmp 아래는 임시 폴더 규칙에 걸려 저장되지 않는다).
#   - 저장 완료: 파일의 sha256이 바뀌고 다시 연 문단 글에 친 글이 들어 있는 첫 때(0.05초 간격으로 본다).
#   - 친 글자가 어디에 들어가는지는 앱이 처음 놓은 커서(문서 처음)나 누른 자리를 따른다. 글이 하나로 이어져 있는지만 본다.
# 앱은 화면 번들을 싣는 빌드여야 한다: pnpm -C ui build && cargo build --release -p bitgeul --features tauri/custom-protocol
# 문단 글은 doc_text 예제로 읽는다(미리: cargo build --release -p bitgeul-core --example doc_text).
# 입력→화면 지연(녹화로 눈으로 보기)은 이 스크립트가 재지 않는다.
set -u

if [ "$#" -lt 2 ]; then
  echo "사용법: $0 <앱> <문서.hwp>..." >&2
  exit 2
fi
for t in xvfb-run dbus-run-session xdotool sha256sum; do
  command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }
done

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
DOC_TEXT="$TARGET/release/examples/doc_text"

if [ -z "${MEASURE_APP_EDIT_INNER:-}" ]; then
  APP="$(readlink -f "$1")"; shift
  [ -x "$APP" ] || { echo "[실패] 실행 파일이 없음: $APP" >&2; exit 2; }
  [ -x "$DOC_TEXT" ] || { echo "[실패] doc_text가 없음: $DOC_TEXT" >&2; exit 2; }
  DOCS=()
  for d in "$@"; do
    [ -f "$d" ] || { echo "[실패] 문서가 없음: $d" >&2; exit 2; }
    DOCS+=("$(readlink -f "$d")")
  done
  exec dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" \
    env MEASURE_APP_EDIT_INNER=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 NO_AT_BRIDGE=1 LANG=C.UTF-8 \
    bash "$0" "$APP" "${DOCS[@]}"
fi

APP="$1"; shift
WD="$ROOT/target/measure-app-edit"
mkdir -p "$WD"
RUNS="${MEASURE_RUNS:-3}"
TEXT="abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwx"   # 50자
APP_PID=""
trap '[ -n "$APP_PID" ] && kill "$APP_PID" 2>/dev/null' EXIT

now() { date +%s.%N; }

for SRC in "$@"; do
  for i in $(seq 1 "$RUNS"); do
    DOC="$WD/run-$i-$(basename "$SRC")"
    cp "$SRC" "$DOC"
    rm -rf "$WD/data"; mkdir -p "$WD/data"
    SHA0="$(sha256sum "$DOC" | cut -d' ' -f1)"
    XDG_DATA_HOME="$WD/data" "$APP" "$DOC" >"$WD/app.log" 2>&1 &
    APP_PID=$!
    W=""
    for _ in $(seq 1 150); do
      W="$(xdotool search --onlyvisible --pid "$APP_PID" 2>/dev/null | head -1)"
      [ -n "$W" ] && break
      sleep 0.2
    done
    if [ -z "$W" ]; then echo "{\"doc\":\"$(basename "$SRC")\",\"run\":$i,\"error\":\"창이 뜨지 않음\"}"; kill "$APP_PID"; APP_PID=""; continue; fi
    sleep 6
    xdotool windowfocus "$W" 2>/dev/null
    eval "$(xdotool getwindowgeometry --shell "$W")"
    xdotool mousemove --window "$W" $((WIDTH / 2)) 230 click 1
    sleep 1
    xdotool type --delay "${MEASURE_TYPE_DELAY:-30}" "$TEXT"
    T_END="$(now)"
    T_SAVED=""
    for _ in $(seq 1 400); do
      SHA="$(sha256sum "$DOC" 2>/dev/null | cut -d' ' -f1)"
      if [ -n "$SHA" ] && [ "$SHA" != "$SHA0" ]; then
        if "$DOC_TEXT" "$DOC" 2>/dev/null | grep -qF "$TEXT"; then T_SAVED="$(now)"; break; fi
      fi
      sleep 0.05
    done
    if [ -n "$T_SAVED" ]; then
      MS="$(python3 -c "print(round(($T_SAVED - $T_END) * 1000))")"
      echo "{\"doc\":\"$(basename "$SRC")\",\"run\":$i,\"saved_after_last_char_ms\":$MS}"
    else
      echo "{\"doc\":\"$(basename "$SRC")\",\"run\":$i,\"error\":\"20초 안에 저장되지 않음\"}"
    fi
    kill "$APP_PID" 2>/dev/null
    wait "$APP_PID" 2>/dev/null
    APP_PID=""
    sleep 1
  done
done
