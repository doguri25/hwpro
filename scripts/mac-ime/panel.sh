#!/usr/bin/env bash
# 파일 창을 얻는 조건을 견준다(맥에서만): 바로 띄움, open으로 띄움, 강화 런타임 없이, 켠 채로 앱 묶음을 바꿈.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; out="$RUNNER_TEMP/panel"; mkdir -p "$out"; cd "$out"
sw_vers; uname -m
make() { # 이름, 서명 인자…
  local d="$1.app/Contents"; rm -rf "$1.app"; mkdir -p "$d/MacOS"
  clang -fobjc-arc -O1 -framework Cocoa "$here/panel.m" -o "$d/MacOS/probe" -DMARK="\"$2\""
  printf '<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>kr.bitgeul.probe</string><key>CFBundleExecutable</key><string>probe</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleVersion</key><string>%s</string></dict></plist>' "$2" >"$d/Info.plist"
  codesign --force --sign - "${@:3}" "$1.app" 2>&1 | grep -v replacing
}
limit() { perl -e 'alarm shift; exec @ARGV' "$@"; }
start=$(date '+%Y-%m-%d %H:%M:%S')
make hard 1 --options runtime; make soft 1
echo "== 바로 띄움(강화 런타임)"; limit 200 hard.app/Contents/MacOS/probe; echo "  끝난 값 $?"
echo "== open으로 띄움(강화 런타임)"; : >a.txt; limit 200 open -n -W --stdout a.txt hard.app; cat a.txt
echo "== 바로 띄움(강화 런타임 없이)"; limit 200 soft.app/Contents/MacOS/probe; echo "  끝난 값 $?"
echo "== open으로 띄우고 켠 채로 묶음을 바꿈"; rm -f /tmp/probe-swapped; : >b.txt; open -n --stdout b.txt hard.app --args /tmp/probe-swapped
sleep 16; mv hard.app old.app; rm -rf old.app; make hard 2 --options runtime; touch /tmp/probe-swapped
sleep 5; screencapture -x after-swap.png; for i in $(seq 60); do pgrep -x probe >/dev/null || break; sleep 2; done; cat b.txt; pkill -x probe
echo "== 시스템 기록"
log show --start "$start" --style compact --predicate 'process == "probe" AND (eventMessage CONTAINS[c] "panel" OR eventMessage CONTAINS[c] "view-bridge" OR eventMessage CONTAINS[c] "endpoint")' 2>/dev/null | tail -40 | cut -c1-400
for f in after-swap.png /tmp/panel-osascript.png; do [ -f "$f" ] || continue; sips -s format jpeg -s formatOptions 45 -Z 900 "$f" --out x.jpg >/dev/null; echo "#### 그림 $(basename "$f" .png).jpg"; base64 -b 1000 -i x.jpg; echo "#### 끝"; done
