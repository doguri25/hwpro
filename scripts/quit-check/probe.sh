#!/usr/bin/env bash
# 사용법: scripts/quit-check/probe.sh <나온 것을 둘 폴더>   (맥에서만) AppKit의 끝내기 물음을 잰다(probe.m).
set -u
here="$(cd "$(dirname "$0")" && pwd)"; out="$1"; mkdir -p "$out"; sw_vers
clang -fobjc-arc -O1 -Wno-everything -framework Cocoa -framework Carbon -framework WebKit "$here/probe.m" -o "$out/probe" || exit 1
clang -fobjc-arc -O1 -framework Cocoa -framework Carbon "$here/ask.m" -o "$out/ask" || exit 1
for how in late reset; do for answer in cancel later-no later-yes; do
  echo "#### $how $answer: 메뉴의 끝내기"; "$out/probe" $how $answer menu; echo "끝난 값 $?"
done; done
for answer in cancel later-no later-yes; do for why in "" rlgo; do
  echo "#### late $answer: 애플 이벤트 까닭 '${why}'"; "$out/probe" late $answer & pid=$!
  sleep 5; "$out/ask" $pid $why; wait $pid; echo "끝난 값 $?"
done; done
sdk="$(xcrun --show-sdk-path)"
echo "#### 까닭의 뜻(AERegistry.h)"; grep -n -B3 -A28 "kAEQuitReason" "$sdk/System/Library/Frameworks/CoreServices.framework/Frameworks/AE.framework/Headers/AERegistry.h" | head -80
echo "#### 나중에 답하기(NSApplication.h)"; grep -n -B3 -A6 "NSTerminateLater\|replyToApplicationShouldTerminate" "$sdk/System/Library/Frameworks/AppKit.framework/Headers/NSApplication.h" | head -60
echo "#### AppKit 속"
cat >"$out/l.txt" <<'L'
target create /bin/ls
process launch --stop-at-entry
expr (void*)dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", 2)
disassemble -n "-[NSApplication _shouldTerminate]"
disassemble -n "-[NSApplication setDelegate:]"
process kill
quit
L
lldb -b -s "$out/l.txt" 2>&1 | grep -i "respondsTo\|shouldTerminate\|SEL\|\`-\[\|symbol stub\|NSModal\|error" | head -120
