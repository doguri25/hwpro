#!/usr/bin/env bash
# 사용법: scripts/quit-check/logout.sh <빛글.app> <나온 것을 둘 폴더>   (GitHub의 맥에서만)
# 진짜 로그아웃을 건다. probe(늘 "멈춤"으로 답하는 앱)를 함께 띄워 로그아웃이 끝까지 가지 않게 한다. 막지 못하면 기계가 끊긴다.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; app="$1"; out="$2"; id=kr.bitgeul.editor; data="$HOME/Library/Application Support/$id"
mkdir -p "$out"
clang -fobjc-arc -O1 -Wno-everything -framework Cocoa -framework Carbon -framework WebKit "$here/probe.m" -o "$out/probe" || exit 1
clang -fobjc-arc -O1 -framework Cocoa -framework Carbon "$here/keys.m" -o "$out/keys" || exit 1
logout() { osascript -e 'tell application "loginwindow" to «event aevtrlgo»' 2>&1 | sed 's/^/    osascript: /'; }
wait_probe() { local i; for i in $(seq 90); do kill -0 "$1" 2>/dev/null || break; sleep 1; done; }

echo "#### 막는 앱만 두고 로그아웃: loginwindow가 보내는 끝내기의 모양"
"$out/probe" late later-no wait 45 & p=$!
sleep 6; logout; sleep 25; screencapture -x "$out/logout-0.png"; wait_probe $p

echo "#### 빛글에서 조합하는 중에 로그아웃"
"$out/probe" late later-no wait 70 & p=$!
rm -rf "$data"; "$app/Contents/MacOS/bitgeul" >"$out/logout.log" 2>&1 & disown
sleep 8; echo '[]' >"$data/reopen.json"
"$out/keys" "$id" "N~gksrmf"; logout
for i in $(seq 30); do pgrep -x bitgeul >/dev/null || break; sleep 1; done
echo "빛글: $(pgrep -x bitgeul >/dev/null && echo "아직 돎" || echo "${i}초 안에 끝남"), 끝날 때 하는 일 $([ -e "$data/reopen.json" ] && echo 안 함 || echo 함)"
python3 - "$data/untitled" <<'PY'
import glob, re, sys, zipfile
for f in glob.glob(sys.argv[1] + "/*"):
    z = zipfile.ZipFile(f)
    print("저장된 글:", re.findall(r"<hp:t>([^<]*)", z.read("Contents/section0.xml").decode()))
PY
screencapture -x "$out/logout-1.png"; wait_probe $p; cat "$out/logout.log" | grep -v '^$' | tail -5
log show --last 3m --style compact --predicate 'process == "loginwindow" AND (eventMessage CONTAINS[c] "logout" OR eventMessage CONTAINS[c] "bitgeul" OR eventMessage CONTAINS[c] "probe")' 2>/dev/null | cut -c1-260 | tail -40
for f in "$out"/logout-*.png; do
  sips -s format jpeg -s formatOptions 50 -Z 1000 "$f" --out "${f%.png}.jpg" >/dev/null
  echo "#### 그림 $(basename "${f%.png}").jpg"; base64 -b 1000 -i "${f%.png}.jpg"; echo "#### 끝"
done
