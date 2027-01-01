#!/usr/bin/env bash
# 사용법: scripts/check-open.sh <실행파일> <문서> [그림을 둘 폴더]
# 가상 화면의 진짜 앱에서 Ctrl+O로 파일 창을 띄우고, 경로를 적어 문서를 열고, 최근 문서 목록에 그 문서가 남았는지 본다.
# 파일 창이 앱의 창에 붙어 있는지(WM_TRANSIENT_FOR), 거듭 눌러도 하나인지, 둘째 문서를 열고 바로 친 글이 그 파일에 저장되는지도 본다.
# CHECK_OPEN_CLICK="x y"를 주면 둘째 문서는 Ctrl+O 대신 그 자리(탭 옆의 열기 단추)를 눌러 연다. 문서와 앱의 데이터는 홈에 새로 만든 폴더에 두고 끝나면 지운다.
set -u
APP="$(readlink -f "${1:-}")"; DOC="$(readlink -f "${2:-}")"; OUT="${3:-$PWD/target/check-open}"
[ -x "$APP" ] && [ -f "$DOC" ] || { echo "사용법: $0 <실행파일> <문서> [그림을 둘 폴더]" >&2; exit 2; }
for t in xvfb-run dbus-run-session xdotool xprop import; do command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }; done

if [ -z "${CHECK_OPEN_INNER:-}" ]; then
  mkdir -p "$OUT"; WORK="$(mktemp -d "$HOME/check-open.XXXXXX")" # 임시 폴더의 문서는 제자리에 저장하지 않는다
  # 적을 경로가 짧고 영문이게 사본으로 연다.
  mkdir "$WORK/docs" "$WORK/tmp"; cp "$DOC" "$WORK/docs/one.${DOC##*.}"; printf 'second\n' >"$WORK/docs/two.md"
  dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" env CHECK_OPEN_INNER=1 XDG_DATA_HOME="$WORK/data" XDG_CONFIG_HOME="$WORK/config" \
    XDG_CACHE_HOME="$WORK/cache" TMPDIR="$WORK/tmp" WEBKIT_DISABLE_DMABUF_RENDERER=1 bash "$0" "$APP" "$WORK/docs/one.${DOC##*.}" "$OUT" 2>"$OUT/noise.log"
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
# 파일 창이 뜨기를 기다린다.
panel() {
  for _ in $(seq 50); do [ -n "$(panels)" ] && break; sleep 0.2; done
  [ -n "$(panels)" ] || die "$1 파일 창이 뜨지 않음"
  sleep 1.5
  [ "$(panels | wc -l)" -eq 1 ] || die "파일 창이 $(panels | wc -l)개 뜸"
  PANEL="$(panels)"
}
# 경로를 적어 고르고, 최근 문서 목록에 남을 때까지 기다린다. 첫 글자에 경로 칸이 나타나므로 그 뒤를 기다렸다가 적는다.
choose() {
  xdotool windowfocus "$PANEL"; sleep 0.5
  xdotool type "${1:0:1}"; sleep 1.5
  xdotool type --delay 40 "${1:1}"; sleep 1
  xdotool key Return
  for _ in $(seq 100); do grep -qF "$1" "$RECENT" 2>/dev/null && break; sleep 0.2; done
  grep -qF "$1" "$RECENT" 2>/dev/null || die "고른 문서가 열리지 않음: ${1##*/}"
  [ -z "$(panels)" ] || die "고른 뒤에도 파일 창이 남음"
  ok "고른 문서가 열림: ${1##*/}"
  sleep 3
}

# 거듭 눌러도 파일 창은 하나다.
xdotool key ctrl+o; xdotool key ctrl+o
panel "Ctrl+O를 눌러도"
import -window root "$OUT/2-panel.png"
ok "파일 창이 하나 뜸: $(xprop -id "$PANEL" _NET_WM_NAME | sed 's/.*= //')"
FOR="$(xprop -id "$PANEL" WM_TRANSIENT_FOR | grep -o '0x[0-9a-f]*')"
[ -n "$FOR" ] && [ $((FOR)) -eq "$MAIN" ] || die "파일 창이 앱의 창에 붙지 않음: '$FOR' ($MAIN)"
ok "파일 창이 앱의 창에 붙어 있음"
choose "$DOC"
import -window root "$OUT/3-opened.png"

# 누른 뒤 마우스를 비킨다: 파일 창의 도움말 풍선도 창으로 세어진다.
xdotool windowfocus "$MAIN"; sleep 0.5
if [ -n "${CHECK_OPEN_CLICK:-}" ]; then read -r X Y <<<"$CHECK_OPEN_CLICK"; xdotool mousemove "$X" "$Y" click 1 mousemove 1439 899; else xdotool key ctrl+o; fi
panel "문서를 연 뒤에"
TWO="$(dirname "$DOC")/two.md"
choose "$TWO"
# 창 관리자가 없는 가상 화면이라 창에는 초점을 준다. 종이는 누르지 않는다.
xdotool windowfocus "$MAIN"; sleep 0.5
xdotool type --delay 40 "typed"
for _ in $(seq 75); do grep -q typed "$TWO" && break; sleep 0.2; done
import -window root "$OUT/4-typed.png"
grep -q typed "$TWO" || die "연 문서에 바로 친 글이 들어가지 않음"
ok "연 문서에 바로 친 글이 저장됨: $(tr '\n' ' ' <"$TWO")"
