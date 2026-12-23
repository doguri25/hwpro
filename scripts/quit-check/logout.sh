#!/usr/bin/env bash
# 사용법: scripts/quit-check/logout.sh <고치기 앞 앱> <고친 앱> <나온 것을 둘 폴더>   (GitHub의 맥에서만)
# 진짜 로그아웃을 건다. 늘 "멈춤"으로 답하는 앱(probe)이 끝까지 떠 있어야 기계가 끊기지 않는다: 로그아웃은 그 앱이 끝나면 그대로 이어진다.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; before="$1"; after="$2"; out="$3"; id=kr.bitgeul.editor; data="$HOME/Library/Application Support/$id"; docs="$HOME/quit-docs"
mkdir -p "$out"
clang -fobjc-arc -O1 -Wno-everything -framework Cocoa -framework Carbon -framework WebKit "$here/probe.m" -o "$out/probe" || exit 1
clang -fobjc-arc -O1 -Wno-everything -framework Cocoa -framework Carbon "$here/keys.m" -o "$out/keys" || exit 1
running() { pgrep -x bitgeul || true; }
picture() {
  screencapture -x "$out/$1.png"; sips -s format jpeg -s formatOptions 50 -Z 1000 "$out/$1.png" --out "$out/$1.jpg" >/dev/null
  echo "#### 그림 $1.jpg"; base64 -b 1000 -i "$out/$1.jpg"; echo "#### 끝"
}
saved() {
  python3 - "$data/untitled" "$docs" <<'PY'
import glob, re, sys, zipfile
for d in sys.argv[1:]:
    for f in sorted(glob.glob(d + "/*")):
        t = "¶".join(re.findall(r"<hp:t>([^<]*)", zipfile.ZipFile(f).read("Contents/section0.xml").decode())) if zipfile.is_zipfile(f) else open(f, encoding="utf-8").read().strip()
        print("    저장된 글: ‹" + t + "›")
PY
}
# <이름> <앱> <글쇠> [문서]
logout() {
  echo "#### 로그아웃 $1"
  local p i; p="$(running)"; [ -z "$p" ] || { kill -9 $p; sleep 1; }
  rm -rf "$data"; "$2/Contents/MacOS/bitgeul" ${4:+"$4"} >"$out/$1.log" 2>&1 & disown
  sleep 8; echo '[]' >"$data/reopen.json"
  "$out/keys" "$id" "$3"
  osascript -e 'tell application "loginwindow" to «event aevtrlgo»' 2>&1 | sed 's/^/    osascript: /'
  for i in $(seq 0 40); do [ -z "$(running)" ] && break; sleep 0.25; done
  echo "    빛글: $([ -n "$(running)" ] && echo "아직 돎" || echo "$((i / 4))초쯤에 끝남"), 끝날 때 하는 일 $([ -e "$data/reopen.json" ] && echo 안 함 || echo 함)"
  saved; picture "$1"; grep -v '^$' "$out/$1.log" | tail -4 | sed 's/^/    앱: /'
}
: >"$out/note.txt"; open -a TextEdit "$out/note.txt"; sleep 4; "$out/keys" com.apple.TextEdit "gksrmf dlqfur ~gksrmf " || true; killall TextEdit || true
mkdir -p "$docs"
"$out/probe" late later-no wait 3000 & disown
sleep 5
logout logout-after "$after" "N~gksrmf"
printf '처음 글\n' >"$docs/a.md"; chmod 444 "$docs/a.md"
logout logout-after-risky "$after" "~C|gksrmf ~" "$docs/a.md"
rm -f "$docs/a.md"
logout logout-before "$before" "N~gksrmf"
log show --last 4m --style compact --predicate 'process == "loginwindow" AND (eventMessage CONTAINS[c] "logout" OR eventMessage CONTAINS[c] "bitgeul" OR eventMessage CONTAINS[c] "빛글")' 2>/dev/null | cut -c1-240 | tail -40
