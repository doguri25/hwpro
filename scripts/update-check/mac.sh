#!/usr/bin/env bash
# 사용법: scripts/update-check/mac.sh <앞 판, 예: 0.1.0-demo.3> <나온 것을 둘 폴더>   (GitHub의 애플 실리콘 맥에서만: 응용 프로그램 폴더의 앱과 앱 자료를 지운다)
# UPDATE_OLD_APP이 있으면 공개된 앞 판 대신 그 앱에서 시작한다(인텔 맥에서 바꿔 넣기까지만 볼 때. 새 판은 애플 실리콘용이라 다시 켜지지 않는다).
# UPDATE_ONLY=move면 응용 프로그램 폴더로 옮기기만 본다(UPDATE_OLD_APP과 UPDATE_DMG를 함께 준다).
# 공개된 앞 판을 사람이 까는 대로 깔고, 공개된 새 판으로 스스로 바뀌는지 두 길로 본다: 알약 누르기, 그냥 끄기.
set -euo pipefail
from="$1"; out="$2"; here="$(cd "$(dirname "$0")" && pwd)"
id=kr.bitgeul.editor; app="/Applications/빛글.app"; data="$HOME/Library/Application Support/$id"
web="https://github.com/$GITHUB_REPOSITORY/releases/download"
mkdir -p "$out"; bad=0
sw_vers; csrutil status || true
clang -fobjc-arc -framework Cocoa -framework ApplicationServices "$here/press.m" -o "$out/press"
to="$(curl -fsSL "https://raw.githubusercontent.com/$GITHUB_REPOSITORY/updates/latest.json" | python3 -c 'import json,sys; print(json.loads(json.load(sys.stdin)["manifest"])["version"])')"
echo "앞 판 $from, 새 판 $to"
if [ -z "${UPDATE_OLD_APP:-}" ]; then
  curl -fsSL -o "$out/old.dmg" "$web/v$from/bitgeul_${from}_macos_arm64.dmg"
  hdiutil attach -nobrowse -mountpoint "$out/dmg" "$out/old.dmg" >/dev/null
  UPDATE_OLD_APP="$(ls -d "$out"/dmg/*.app)"
fi
sum() { shasum -a 256 "$1"/Contents/MacOS/* | cut -c1-64; }
if [ "${UPDATE_ONLY:-}" != move ]; then
  curl -fsSL -o "$out/new.tar.gz" "$web/v$to/bitgeul_${to}_macos_arm64.app.tar.gz"
  mkdir -p "$out/new"; LC_ALL=en_US.UTF-8 tar -xzf "$out/new.tar.gz" -C "$out/new"
  want="$(sum "$out"/new/*.app)"
fi
was="$(sum "$UPDATE_OLD_APP")"
running() { pgrep -x bitgeul || true; }   # 경로의 한글은 맥이 풀어 적어 견줄 수 없다
shot() { screencapture -x "$out/$1.png" || true; }
setup() {
  local pid; pid="$(running)"; [ -z "$pid" ] || kill $pid || true
  local n; for n in $(seq 20); do [ -z "$(running)" ] && break; sleep 1; done
  rm -rf "$app" "$data"
  ditto "$UPDATE_OLD_APP" "$app"
  # 사파리로 받아 "그래도 열기"를 누른 앱과 같은 표시.
  xattr -w com.apple.quarantine "01e3;$(printf %x "$(date +%s)");Safari;" "$app"
  open --stdout "$out/$1.log" --stderr "$out/$1.log" -a "$app"
  local i; for i in $(seq 90); do
    ls "$data"/cache/updates/*.app.tar.gz >/dev/null 2>&1 && { echo "[$1] $((i * 2))초에 새 판을 받아 둠"; sleep 4; return 0; }
    sleep 2
  done
  echo "[$1] 새 판을 받지 않음"; ls -laR "$data" | head -40; return 1
}
judge() {
  local now; now="$(sum "$app" || true)"
  if [ "$now" = "$want" ]; then echo "[$1] 됨: 앱이 $to(으)로 바뀜"
  elif [ "$now" = "$was" ]; then echo "[$1] 안 됨: 아직 $from"; bad=1
  else echo "[$1] 안 됨: 모르는 앱 '$now'"; bad=1; fi
  codesign --verify --deep --strict "$app" && echo "[$1] 서명 온전"
  ls -la /Applications | grep -i "bitgeul\|빛글" || true
}
trap 'shot last; for f in "$out"/*.log; do echo "#### $f"; tail -20 "$f"; done; log show --last 6m --style compact --predicate "(subsystem == \"com.apple.TCC\" OR process == \"syspolicyd\") AND (eventMessage CONTAINS \"bitgeul\" OR eventMessage CONTAINS \"AppBundles\")" 2>/dev/null | tail -25 | cut -c1-400 || true' EXIT

if [ "${UPDATE_ONLY:-}" = move ]; then :
elif setup press; then
  shot press-1; old="$(running)"
  "$out/press" $id "다시 켜기" || { echo "[press] 알약을 찾지 못함"; bad=1; }
  for i in $(seq 40); do p="$(running)"; [ -n "$p" ] && [ "$p" != "$old" ] && break; sleep 1; done
  sleep 6; shot press-2; p="$(running)"; echo "[press] 앞 번호 $old, 지금 번호 $p"; judge press
  { [ -n "$p" ] && [ "$p" != "$old" ]; } || { echo "[press] 다시 켜지지 않음"; bad=1; }
else shot press-1; bad=1; fi

if [ "${UPDATE_ONLY:-}" = move ]; then :
elif setup quit; then
  osascript -e "quit app id \"$id\"" || true
  for i in $(seq 40); do [ -z "$(running)" ] && break; sleep 1; done
  echo "[quit] 꺼짐 ${i}초, 남은 번호 '$(running)'"; judge quit
  open -a "$app"; sleep 8; shot quit-2; p="$(running)"; echo "[quit] 다시 연 번호 $p"; [ -n "$p" ] || bad=1
else shot quit-1; bad=1; fi

# 옮기지 않고 바로 연 새 판: 알약을 한 번 누르면 응용 프로그램 폴더로 옮겨지고 그 자리에서 다시 켜지는가.
# 앞 판에는 이 알약이 없을 수 있으므로 새 판의 dmg로 본다(UPDATE_DMG가 있으면 그 파일로).
move() { # <이름> <empty|old: 응용 프로그램 폴더에 있던 것> <여는 앱>
  local pid old p i now shown; pid="$(running)"; [ -z "$pid" ] || kill $pid || true; sleep 3; rm -rf "$app" "$data"
  [ "$2" = empty ] || ditto "$UPDATE_OLD_APP" "$app"
  open --stdout "$out/$1.log" --stderr "$out/$1.log" -a "$3"; sleep 15; shot "$1-1"; old="$(running)"
  echo "[$1] 처음 도는 자리 $(ps -o comm= -p "${old:-0}" 2>/dev/null || true)"
  "$out/press" $id "옮기고 다시 켜기" || { echo "[$1] 알약을 찾지 못함"; bad=1; }
  for i in $(seq 60); do p="$(running)"; [ -n "$p" ] && [ "$p" != "$old" ] && break; sleep 1; done
  sleep 8; shot "$1-2"; p="$(running)"; now="$(sum "$app" || true)"
  shown="$(ps -o comm= -p "${p:-0}" 2>/dev/null || true)"; echo "[$1] 앞 번호 ${old}, 지금 번호 ${p}, 도는 자리 ${shown}"
  if [ -n "$p" ] && [ "$p" != "$old" ] && [ "$now" = "$(sum "$3")" ]; then echo "[$1] 옮겨지고 다시 켜짐"
  else echo "[$1] 안 됨: 옮겨지지 않았거나 다시 켜지지 않음"; bad=1; fi
  case "$shown" in /Applications/*) ;; *) echo "[$1] 안 됨: 응용 프로그램 폴더에서 돌지 않음"; bad=1;; esac
  codesign --verify --deep --strict "$app" && echo "[$1] 서명 온전" || bad=1
  ! xattr -p com.apple.quarantine "$app" 2>/dev/null || { echo "[$1] 격리 표시가 남음"; bad=1; }
  ! ls -a /Applications | grep bitgeul-update || { echo "[$1] 스테이징이 남음"; bad=1; }
  # Dock에 아이콘이 하나인지는 그림(${1}-2)과 이 목록으로 본다.
  lsappinfo list 2>/dev/null | grep -i "$id" || true
}
if [ "$(uname -m)" = arm64 ] || [ -n "${UPDATE_DMG:-}" ]; then
  if [ -z "${UPDATE_DMG:-}" ]; then UPDATE_DMG="$out/new.dmg"; curl -fsSL -o "$UPDATE_DMG" "$web/v$to/bitgeul_${to}_macos_arm64.dmg"; fi
  vol="$(hdiutil attach -nobrowse "$UPDATE_DMG" | sed -n 's#.*\(/Volumes/.*\)$#\1#p' | tail -n 1)"
  from_dmg="$(ls -d "$vol"/*.app)"
  move dmg empty "$from_dmg"; move dmg-over old "$from_dmg"
  # 내려받은 폴더에서 바로 연 앱: "그래도 열기"를 누른 표시(00e3)만 있고 옮긴 표시(0100)가 없으면 맥이 읽기 전용 자리에서 연다.
  mkdir -p "$HOME/Downloads"; got="$HOME/Downloads/빛글.app"; rm -rf "$got"; ditto "$from_dmg" "$got"
  xattr -w com.apple.quarantine "00e3;$(printf %x "$(date +%s)");Safari;" "$got"
  move downloads empty "$got"
fi
exit $bad
