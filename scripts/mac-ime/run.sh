#!/usr/bin/env bash
# 사용법: scripts/mac-ime/run.sh [나온 것을 둘 폴더]   (맥에서만. 입력기 고르기를 바꾸므로 GitHub의 맥에서 돌린다: .github/workflows/mac-ime.yml)
# 애플 두벌식 입력기가 웹뷰의 숨은 입력칸에 글을 넣는 순서를 적는다. 묶음 앱(.app)과 맨 실행 파일을 둘 다 본다.
# PROBE_APP_URL이 있으면 거기 떠 있는 앱의 진짜 화면(개발 서버와 `vite`)에도 같은 글쇠를 넣고 종이에 적힌 글을 본다.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:-$here/out}"
mkdir -p "$out/Probe.app/Contents/MacOS"
cat >"$out/Probe.app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>kr.bitgeul.imeprobe</string>
<key>CFBundleName</key><string>Probe</string>
<key>CFBundleExecutable</key><string>probe</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoads</key><true/></dict>
</dict></plist>
PLIST
clang -fobjc-arc -O1 -framework Cocoa -framework WebKit -framework Carbon "$here/probe.m" -o "$out/probe"
cp "$out/probe" "$out/Probe.app/Contents/MacOS/probe"
codesign --force --sign - "$out/Probe.app"
sw_vers
export PROBE_TAP="$here/tap.js"
# 지우고 다시 치기, Enter, 오른쪽 누르기, 지우기를 길게 누르기를 섞는다. 결과만 먼저 보이고 사건은 뒤에 모두 적는다.
keys=("gksrmf dlqfur gk" "rksk|<<<<<<|ekfk" "gksrmf gk" "r<<|rk<<<<|sk" "rk^sk^<<<<<<|ek"
  "rkskek|M|<<<<<<<<<|rksk" "rkskek|M|H|rksk" "rksk^ekfk|H|||rksk|<<<<|ek" "rkMsk|H|ek" "gksrmf|M|H||||||gksrmf"
  "gksrmf dlqfurO|rk" "gksrmf O|rk" "gksrmf dlqfurL|rk" "gksrmf dlqfurW|rk" "gksrmf W|rk" "gksrmf dlqfurB|rk" "gksrmf dlqfur ekfkWrk" "gksrmf dlqfur ekfkLrk")
for how in bundle bare; do
  bin="$out/probe"; [ $how = bundle ] && bin="$out/Probe.app/Contents/MacOS/probe"
  for page in plain app ${PROBE_APP_URL:+real}; do
    [ $how$page = bareplain ] && continue
    where="$here/page.html"; [ $page = real ] && where="$PROBE_APP_URL"
    echo "#### $how $page"
    perl -e 'alarm shift; exec @ARGV' 420 "$bin" "$where" $page "${keys[@]}" >"$out/$how-$page.log" 2>&1 || echo "끝난 값 $?"
    grep "=====\|끝:" "$out/$how-$page.log"
  done
done
for f in "$out"/*.log; do echo "######## $(basename "$f")"; cat "$f"; done
