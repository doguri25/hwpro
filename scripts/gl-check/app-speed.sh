#!/usr/bin/env bash
# 사용법: scripts/gl-check/app-speed.sh <고치기 전.app> <고친 뒤.app> <나온 것을 둘 폴더>   (GitHub의 맥에서만)
# probe.patch를 끼워 지은 두 앱을 번갈아 띄우고, 화면 위에 적힌 빠르기를 찍어 기록에 글(base64)로 적는다. 첫 번은 몸풀기다.
set -eu
out="$3"; mkdir -p "$out"; sw_vers; sysctl -n machdep.cpu.brand_string
n=0
for k in b b a a b b a a b b a a b b a a b; do
  app="$1"; [ $k = b ] || app="$2"
  "$app/Contents/MacOS/"* >"$out/app.log" 2>&1 & pid=$!
  sleep 10; f="$out/$(printf %02d $n)-$k"; screencapture -x "$f.png"; kill $pid; wait $pid 2>/dev/null || true; sleep 2
  sips -s format jpeg -s formatOptions 60 "$f.png" --out "$f.jpg" >/dev/null; [ $n -le 2 ] || sips -c 130 1024 --cropOffset 20 0 "$f.jpg" >/dev/null
  echo "#### 그림 $(basename "$f").jpg"; base64 <"$f.jpg" | tr -d '\n' | fold -w 1000; echo; echo "#### 끝"
  n=$((n + 1))
done
