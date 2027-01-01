#!/usr/bin/env bash
# 사용법: scripts/check-open.sh <실행파일> <문서> [그림을 둘 폴더]
# 가상 화면의 진짜 앱에서 Ctrl+O로 파일 창을 띄우고, 경로를 적어 문서를 열고, 최근 문서 목록에 그 문서가 남았는지 본다.
# 파일 창이 앱의 창에 붙어 있는지(WM_TRANSIENT_FOR), 거듭 눌러도 하나인지도 본다. 앱의 데이터는 임시 폴더에 둔다.
set -u
APP="$(readlink -f "${1:-}")"; DOC="$(readlink -f "${2:-}")"; OUT="${3:-$PWD/target/check-open}"
[ -x "$APP" ] && [ -f "$DOC" ] || { echo "사용법: $0 <실행파일> <문서> [그림을 둘 폴더]" >&2; exit 2; }
for t in xvfb-run dbus-run-session xdotool xprop import; do command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }; done

if [ -z "${CHECK_OPEN_INNER:-}" ]; then
  mkdir -p "$OUT"; WORK="$(mktemp -d -t check-open.XXXXXX)"
  # 적을 경로가 짧고 영문이게 사본으로 연다.
  mkdir "$WORK/docs"; cp "$DOC" "$WORK/docs/one.${DOC##*.}"
  dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" env CHECK_OPEN_INNER=1 XDG_DATA_HOME="$WORK/data" XDG_CONFIG_HOME="$WORK/config" \
    XDG_CACHE_HOME="$WORK/cache" WEBKIT_DISABLE_DMABUF_RENDERER=1 bash "$0" "$APP" "$WORK/docs/one.${DOC##*.}" "$OUT" 2>"$OUT/noise.log"
  RC=$?
  [ "$RC" -eq 0 ] || tail -15 "$OUT/noise.log" >&2
  rm -rf "$WORK"
  exit "$RC"
fi

"$APP" >"$OUT/app.log" 2>&1 &
PID=$!
trap 'kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null' EXIT
ok() { echo "[확인] $*"; }
die() { echo "[실패] $*"; import -window root "$OUT/failed.png"; tail -5 "$OUT/app.log"; exit 1; }
windows() { xdotool search --onlyvisible --pid "$PID" 2>/dev/null; }
# 앱의 창 말고 뜬 창(파일 창).
panels() { windows | grep -vx "$MAIN"; }
RECENT="$XDG_DATA_HOME/kr.bitgeul.editor/recent.json"

MAIN=""
for _ in $(seq 150); do MAIN="$(windows | head -1)"; [ -n "$MAIN" ] && break; sleep 0.2; done
[ -n "$MAIN" ] || die "30초 안에 앱의 창이 뜨지 않음"
sleep "${CHECK_OPEN_SETTLE:-5}"
xdotool windowfocus "$MAIN"; sleep 0.5
import -window root "$OUT/1-before.png"
# 거듭 눌러도 파일 창은 하나다.
xdotool key ctrl+o; xdotool key ctrl+o
for _ in $(seq 50); do [ -n "$(panels)" ] && break; sleep 0.2; done
[ -n "$(panels)" ] || die "Ctrl+O를 눌러도 파일 창이 뜨지 않음"
sleep 1.5
import -window root "$OUT/2-panel.png"
[ "$(panels | wc -l)" -eq 1 ] || die "파일 창이 $(panels | wc -l)개 뜸"
PANEL="$(panels)"
ok "파일 창이 하나 뜸: $(xprop -id "$PANEL" _NET_WM_NAME | sed 's/.*= //')"
FOR="$(xprop -id "$PANEL" WM_TRANSIENT_FOR | grep -o '0x[0-9a-f]*')"
[ -n "$FOR" ] && [ $((FOR)) -eq "$MAIN" ] || die "파일 창이 앱의 창에 붙지 않음: '$FOR' ($MAIN)"
ok "파일 창이 앱의 창에 붙어 있음"
xdotool windowfocus "$PANEL"; sleep 0.5
xdotool type --delay 30 "$DOC"; sleep 1
xdotool key Return
for _ in $(seq 100); do grep -qF "$DOC" "$RECENT" 2>/dev/null && break; sleep 0.2; done
grep -qF "$DOC" "$RECENT" 2>/dev/null || die "고른 문서가 열리지 않음"
[ -z "$(panels)" ] || die "고른 뒤에도 파일 창이 남음"
ok "고른 문서가 열림"
sleep 3
import -window root "$OUT/3-opened.png"
