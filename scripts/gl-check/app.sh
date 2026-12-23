#!/usr/bin/env bash
# 사용법: scripts/gl-check/app.sh <빛글.app> <나온 것을 둘 폴더>   (GitHub의 맥에서만)
# 앱을 띄워 첫 화면을 두 번 찍고 그림을 기록에 글(base64)로 적는다.
set -eu
app="$1"; out="$2"; mkdir -p "$out"; sw_vers; sysctl -n machdep.cpu.brand_string
"$app/Contents/MacOS/"* >"$out/app.log" 2>&1 & pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
sleep 12; screencapture -x "$out/app-1.png"; sleep 6; screencapture -x "$out/app-2.png"
tail -20 "$out/app.log"
for f in "$out"/*.png; do
  sips -s format jpeg -s formatOptions 70 -Z 1100 "$f" --out "${f%.png}.jpg" >/dev/null
  echo "#### 그림 $(basename "${f%.png}").jpg"; base64 <"${f%.png}.jpg" | tr -d '\n' | fold -w 1000; echo; echo "#### 끝"
done
