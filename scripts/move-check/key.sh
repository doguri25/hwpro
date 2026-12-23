#!/usr/bin/env bash
# 사용법: scripts/move-check/key.sh <한 판의 앱> <다음 판의 앱>   진짜 앱이 가짜 키를 묻지 않고 받아 넣는지 본다(GitHub의 맥에서만: 열쇠고리를 새로 만든다).
set -uo pipefail
w="$(mktemp -d)"; bad=0
security create-keychain -p p "$w/k.keychain"; security unlock-keychain -p p "$w/k.keychain"; security set-keychain-settings "$w/k.keychain"
security list-keychains -d user -s "$w/k.keychain"; security default-keychain -d user -s "$w/k.keychain"
take() { # <이름> <앱> <바라는 끝 코드>
  local s code; s=$SECONDS
  printf 'test-key-not-real\n' | perl -e 'alarm 30; exec @ARGV' "$2/Contents/MacOS/bitgeul" --take-key >"$w/out" 2>"$w/err"; code=$?
  echo "[키] $1: 끝 코드 ${code}(바라는 값 $3), $((SECONDS - s))초, 답 '$(cat "$w/out")'"; tail -3 "$w/err"
  [ "$code" = "$3" ] || bad=1
}
item() { security find-generic-password -s kr.bitgeul.editor -a anthropic >/dev/null 2>&1 && echo "[키] 저장소에 있음" || echo "[키] 저장소에 없음"; }
item
take "빈 저장소에 넣기" "$1" 0; item
take "이미 있으면 넣지 않음(같은 판)" "$1" 1
take "이미 있으면 묻지 않고 그만둠(다음 판)" "$2" 1; item
security delete-generic-password -s kr.bitgeul.editor -a anthropic >/dev/null; item
take "지운 뒤 다음 판이 넣고 읽음" "$2" 0; item
security dump-keychain -a "$w/k.keychain" 2>/dev/null | grep -E "partition|description" | head -6
screencapture -x "$w/s.png" && sips -s format jpeg -s formatOptions 40 -Z 700 "$w/s.png" --out "$w/s.jpg" >/dev/null && { echo "#### 그림 key.jpg"; base64 <"$w/s.jpg" | tr -d '\n' | fold -w 1000; echo; echo "#### 끝"; }
exit $bad
