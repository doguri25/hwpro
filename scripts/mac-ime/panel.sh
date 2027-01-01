#!/usr/bin/env bash
# 파일 창을 얻는 조건을 견준다(맥에서만): 바로 띄움, open으로 띄움, 강화 런타임 없이, 켠 채로 앱 묶음을 바꿈.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; out="$RUNNER_TEMP/panel"; mkdir -p "$out"; cd "$out"
sw_vers; uname -m
make() { # 이름, 서명 인자…
  local d="$1.app/Contents"; rm -rf "$1.app"; mkdir -p "$d/MacOS"
  clang -fobjc-arc -O1 -framework Cocoa "$here/panel.m" -o "$d/MacOS/probe" -DMARK="\"$2\""
  printf '<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>kr.bitgeul.probe.%s</string><key>CFBundleExecutable</key><string>probe</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleVersion</key><string>%s</string></dict></plist>' "${1%%-*}" "$2" >"$d/Info.plist"
  codesign --force --sign - "${@:3}" "$1.app" 2>&1 | grep -v replacing
}
limit() { perl -e 'alarm shift; exec @ARGV' "$@"; }
one() { # 이름, 깨우는 법, 기다릴 초
  make "$1-app" 1 --options runtime; rm -f "/tmp/swap-$1"; : >"$1.txt"
  open -n --stdout "$1.txt" "$1-app.app" --args "/tmp/swap-$1" "$2" "$3"
  sleep 12; mv "$1-app.app" "$1-old.app"; rm -rf "$1-old.app"; make "$1-app" 2 --options runtime; touch "/tmp/swap-$1"
  for i in $(seq 60); do pgrep -f "$1-app.app" >/dev/null || break; sleep 1; done
}
one a wake 5; echo "== 깨움, 5초"; cat a.txt
one c save 5; echo "== 저장 창으로 깨움, 5초"; cat c.txt
one b wake 420 & one d hold 420 & sleep 470; wait
echo "== 깨움, 7분"; cat b.txt; echo "== 깨워 쥠, 7분"; cat d.txt; pkill -x probe; true
