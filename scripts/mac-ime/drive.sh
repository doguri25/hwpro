#!/usr/bin/env bash
# 사용법: scripts/mac-ime/drive.sh <빛글.app> [나온 것을 둘 폴더]   (맥에서만. 입력기 고르기를 바꾸므로 GitHub의 맥에서 돌린다)
# 새 문서에서 치고, 끝까지 지우고, 다시 치는 장면을 진짜 앱에서 찍는다. 그림은 기록에 글(base64)로도 적는다.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
app="$1"
out="${2:-$here/out}"
mkdir -p "$out"
clang -fobjc-arc -O1 -framework Cocoa -framework Carbon "$here/drive.m" -o "$out/drive"
sw_vers
# 입력기를 막 고른 기계에서는 처음 치는 낱말이 사라진다(M2-조사 §7.5). 텍스트 편집기에서 먼저 쳐서 입력기를 깨워 두고 우리 앱을 본다.
mkdir -p "$out/edit"; : >"$out/note.txt"; open -a TextEdit "$out/note.txt"
"$out/drive" com.apple.TextEdit "$out/edit" "S" "gksrmf dlqfurS" "~S" "^gksrmfS" || echo "끝난 값 $?"
for f in "$out"/edit/*.png; do [ ! -f "$f" ] || mv "$f" "$out/edit-$(basename "$f")"; done
killall TextEdit || true
"$app/Contents/MacOS/"* >"$out/app.log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
"$out/drive" kr.bitgeul.editor "$out" "SNS" "~~S" "gksrmf dlqfurS" "~S" "HS" "ekfk S" "M|S" "rkskekS" "H|gksrmfS" "HM|ErkskS" "A<|ekfkS" "H|C|gksrmfS" \
  "^rk^skS" "HH|ekfkS" "<<<<<<<<<~gksrmfS" "M|H~ekfkS" \
  "H|gksrmf dlqfurOS" "LS" "gksrmf dlqfur ekfkWrkS" "~S" "sS~S" "H|gksrmf dlqfurWS" "|S" "rkS" "~S" "NS" "~~S" "gksrmfS" "~S" \
  "gksrPF" "EgkS" "~S" || echo "끝난 값 $?"
echo "#### 앱 기록"; grep -v '^$' "$out/app.log" | tail -40 || true
for f in "$out"/*.png; do
  sips -s format jpeg -s formatOptions 50 -Z 1000 "$f" --out "${f%.png}.jpg" >/dev/null
  echo "#### 그림 $(basename "${f%.png}").jpg"; base64 -b 1000 -i "${f%.png}.jpg"; echo "#### 끝"
done
