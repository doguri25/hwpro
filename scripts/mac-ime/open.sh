#!/usr/bin/env bash
# 사용법: scripts/mac-ime/open.sh <빛글.app> [나온 것을 둘 폴더]   (맥에서만. 손쉬운 사용 권한이 있는 GitHub의 맥에서 돌린다)
# 진짜 앱에서 파일을 연다: 메뉴 막대의 "파일 → 열기…", 탭 옆의 "열기" 단추, Cmd+O가 모두 파일 창을 하나만 띄우는지,
# 고른 파일이 탭으로 열리는지, 파일 창이 떠 있을 때 Cmd+W가 뒤의 문서를 닫지 않는지 본다. 그림은 기록에 글(base64)로도 적는다.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
app="$1"
out="${2:-$here/out}"
mkdir -p "$out"
docs="$(mktemp -d /tmp/bitgeul-open.XXXXXX)"
printf '# one\n\nfirst file\n' >"$docs/one.md"
printf '# two\n\nsecond file\n' >"$docs/two.md"
failed=0; shots=0
ok() { echo "[확인] $*"; }
bad() { echo "[실패] $*"; failed=1; }
# 앱의 프로세스에 AppleScript 한 토막을 시킨다.
tell() { osascript -e 'on run argv' -e 'tell application "System Events" to tell (first process whose bundle identifier is "kr.bitgeul.editor")' -e "$1" -e 'end tell' -e 'end run' "${@:2}" 2>&1; }
shot() {
  shots=$((shots + 1)); local f; f="$out/open-$(printf %02d $shots)-$1"
  screencapture -x "$f.png" && sips -s format jpeg -s formatOptions 45 -Z 1000 "$f.png" --out "$f.jpg" >/dev/null
}
sheets() { tell 'return count of sheets of window 1'; }
# 파일 창이 하나 뜨거나(1) 없어질 때까지(0) 기다린다($2초, 없으면 10초).
until_sheets() { local end=$((SECONDS + ${2:-10})); while [ $SECONDS -lt $end ]; do [ "$(sheets)" = "$1" ] && return 0; sleep 0.25; done; return 1; }
# 웹뷰 안에서 이름이 같은 것을 찾는다: $1은 할 일(press, count), $2는 읽어 주는 이름의 앞부분.
web() {
  osascript -l JavaScript - "$1" "$2" <<'JS' 2>&1
function run([what, label]) {
  const p = Application('System Events').processes.whose({ bundleIdentifier: 'kr.bitgeul.editor' })[0];
  const found = [];
  const walk = (el, deep) => {
    if (deep > 24) return;
    let kids = [];
    try { kids = el.uiElements(); } catch (e) { return; }
    for (const k of kids) {
      let role = '', names = [];
      try { role = k.role(); } catch (e) { continue; }
      if (role === 'AXButton' || role === 'AXRadioButton') {
        for (const f of ['description', 'title', 'name']) try { names.push(k[f]()); } catch (e) {}
        if (names.some((n) => n && n.startsWith(label))) { found.push(k); continue; }
      }
      walk(k, deep + 1);
    }
  };
  walk(p.windows[0], 0);
  if (what === 'count') return String(found.length);
  if (!found.length) return 'none';
  found[0].actions.byName('AXPress').perform();
  return 'pressed';
}
JS
}
# 문서마다 그 이름의 탭이 있는지(1, 0). 탭 하나에 이름으로 시작하는 단추가 둘이다(탭과 닫기).
tabs() { local n out=""; for n in one.md two.md; do [ "$(web count $n)" -gt 0 ] 2>/dev/null && out="$out 1" || out="$out 0"; done; echo "${out# }"; }
until_tabs() { local i now; for i in $(seq 12); do now="$(tabs)"; [ "$now" = "$1" ] && return 0; sleep 0.5; done; echo "  지금: $now"; return 1; }
# 파일 창에서 경로를 적어 고른다.
choose() {
  tell 'keystroke "g" using {command down, shift down}' >/dev/null; sleep 1.5
  tell 'keystroke (item 1 of argv)' "$1" >/dev/null; sleep 1
  tell 'key code 36' >/dev/null; sleep 1.5
  tell 'key code 36' >/dev/null
}

sw_vers
"$app/Contents/MacOS/"* >"$out/open-app.log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true; rm -rf "$docs"' EXIT
for i in $(seq 120); do [ "$(tell 'return count of windows')" -ge 1 ] 2>/dev/null && break; sleep 0.5; done
sleep 6
tell 'set frontmost to true' >/dev/null
echo "메뉴 막대: $(tell 'return name of every menu bar item of menu bar 1')"
file="$(tell 'return name of every menu item of menu 1 of menu bar item "파일" of menu bar 1')"
echo "파일 메뉴: $file"
case "$file" in *"새 문서"*"열기…"*"최근 문서…"*"저장"*"인쇄…"*) ok "파일 메뉴에 열기가 있음" ;; *) bad "파일 메뉴가 다름" ;; esac
shot welcome

# 파일 창을 그리는 시스템 일꾼은 느린 기계에서 늦게 나선다. 맥은 60초까지 기다리다 창을 내주지 않는다(그동안 앱은 멈춰 있다).
# 그때 앱은 꺼지지 않고 까닭을 말해야 한다. 일꾼이 나선 뒤에는 되므로 세 번까지 해 본다.
got=0
for try in 1 2 3; do
  tell 'click menu item "열기…" of menu 1 of menu bar item "파일" of menu bar 1' >/dev/null
  if until_sheets 1 75; then got=1; break; fi
  shot "no-panel-$try"
  if kill -0 $pid 2>/dev/null; then ok "파일 창을 얻지 못해도 앱이 살아 있음(${try}번째)"; else bad "파일 창을 얻지 못하자 앱이 꺼짐"; break; fi
done
if [ $got = 1 ]; then ok "메뉴의 열기가 파일 창을 띄움"; else bad "메뉴의 열기가 파일 창을 띄우지 않음: $(sheets)"; fi
shot menu-panel
choose "$docs/one.md"
if until_sheets 0 && until_tabs "1 0"; then ok "고른 파일이 탭으로 열림"; else bad "고른 파일이 열리지 않음"; fi
sleep 1; shot opened

pressed="$(web press '문서 열기')"
if [ "$pressed" = pressed ] && until_sheets 1; then ok "탭 옆의 열기 단추가 파일 창을 띄움"; else bad "열기 단추: $pressed, 파일 창 $(sheets)"; fi
shot button-panel
tell 'keystroke "w" using command down' >/dev/null; sleep 1.5
tell 'key code 53' >/dev/null
if until_sheets 0 && until_tabs "1 0"; then ok "파일 창에서 누른 Cmd+W와 Esc 뒤에도 문서가 그대로임"; else bad "파일 창을 닫은 뒤 문서가 달라짐"; fi

tell 'keystroke "o" using command down' >/dev/null
if until_sheets 1; then ok "Cmd+O가 파일 창을 띄움"; else bad "Cmd+O가 파일 창을 띄우지 않음"; fi
sleep 2 # 막 나타난 파일 창은 글쇠를 아직 받지 않는다.
tell 'key code 53' >/dev/null
until_sheets 0 || bad "Esc로 파일 창이 닫히지 않음"
sleep 3
if [ "$(sheets)" = 0 ]; then ok "글쇠 한 번에 파일 창은 하나뿐임"; else bad "닫은 뒤 파일 창이 또 뜸"; tell 'key code 53' >/dev/null; sleep 1; fi

tell 'keystroke "o" using command down' >/dev/null; until_sheets 1; choose "$docs/two.md"
if until_sheets 0 && until_tabs "1 1"; then ok "둘째 파일이 새 탭으로 열림"; else bad "둘째 파일이 열리지 않음"; fi
sleep 1; shot two-tabs
tell 'click menu item "빛글에 관하여" of menu 1 of menu bar item 2 of menu bar 1' >/dev/null; sleep 1.5
about="$(tell 'return count of windows')"; shot about
tell 'keystroke "w" using command down' >/dev/null; sleep 1.5
if [ "$about" = 2 ] && [ "$(tell 'return count of windows')" = 1 ] && until_tabs "1 1"; then ok "정보 창에서 누른 Cmd+W는 그 창만 닫음"; else bad "정보 창과 Cmd+W: 창 $about → $(tell 'return count of windows')"; fi
tell 'click menu item "최근 문서…" of menu 1 of menu bar item "파일" of menu bar 1' >/dev/null; sleep 1.5; shot recent
tell 'key code 53' >/dev/null; sleep 1
tell 'click menu item "닫기" of menu 1 of menu bar item "파일" of menu bar 1' >/dev/null
if until_tabs "1 0"; then ok "메뉴의 닫기가 지금 탭만 닫음"; else bad "메뉴의 닫기가 탭을 닫지 않음"; fi
kill -0 $pid 2>/dev/null || bad "앱이 꺼짐"
shot end

echo "#### 앱 기록"; grep -v '^$' "$out/open-app.log" | tail -30 || true
for f in "$out"/open-*.jpg; do echo "#### 그림 $(basename "$f")"; base64 -b 1000 -i "$f"; echo "#### 끝"; done
exit $failed
