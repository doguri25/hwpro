#!/usr/bin/env bash
# 사용법: scripts/quit-check/quit.sh <이름(앞·뒤)> <빛글.app> <나온 것을 둘 폴더> [장면 정규식]   (GitHub의 맥에서만: 앱 자료를 지우고 입력기를 바꾼다)
# 진짜 앱에서 치고 끝낸 뒤, 앱이 끝났는지와 저장된 파일에 글이 다 있는지 본다. 장면마다 앱 자료를 비우고 새로 켠다.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; name="$1"; app="$2"; out="$3"; only="${4:-.}"
id=kr.bitgeul.editor; data="$HOME/Library/Application Support/$id"; docs="$HOME/quit-docs"
mkdir -p "$out"
clang -fobjc-arc -O1 -framework Cocoa -framework Carbon "$here/keys.m" -o "$out/keys" || exit 1
clang -fobjc-arc -O1 -framework Cocoa -framework Carbon "$here/ask.m" -o "$out/ask" || exit 1
clang -fobjc-arc -framework Cocoa -framework ApplicationServices "$here/../update-check/press.m" -o "$out/press" || exit 1

now() { perl -MTime::HiRes=time -e 'printf "%.2f", time'; }
running() { pgrep -x bitgeul || true; }
web() { pgrep -n -f 'com.apple.WebKit.WebContent' || true; }
keys() { "$out/keys" "$id" "$@"; }
shot() { screencapture -x "$out/$name-$1.png" || true; }
say() { echo "[$name/$scene] $*"; }
# 앱을 켠다. 켜질 때 지워지는 표식(reopen.json)을 켠 뒤에 두어, 끝날 때 하는 일(RunEvent::Exit)이 돌았는지 본다.
launch() {
  "$app/Contents/MacOS/bitgeul" "$@" >>"$out/$name-$scene.log" 2>&1 &
  disown; sleep 8; echo '[]' >"$data/reopen.json"
}
fresh() {
  local p; p="$(running)"; [ -z "$p" ] || { kill -9 $p; sleep 1; }
  rm -rf "$data" "$docs"; mkdir -p "$docs"; : >"$out/$name-$scene.log"
}
# 저장된 글: 이름 없는 문서와 시험 폴더의 문서.
text() {
  python3 - "$data/untitled" "$docs" <<'PY'
import glob, re, sys, zipfile
for d in sys.argv[1:]:
    for f in sorted(glob.glob(d + "/*")):
        if zipfile.is_zipfile(f):
            z = zipfile.ZipFile(f)
            x = "".join(z.read(n).decode() for n in sorted(z.namelist()) if re.search(r"section\d+\.xml$", n))
            print("‹" + "¶".join(re.findall(r"<hp:t>([^<]*)", x)) + "›", end="")
        else: print("‹" + open(f, encoding="utf-8").read().strip().replace("\n", "¶") + "›", end="")
PY
}
# 끝날 때까지 기다린다(한도 초). 걸린 때를 적는다.
ended() {
  local t0="$1" limit="$2" p
  while [ -n "$(running)" ]; do
    if perl -e "exit(!($(now) - $t0 > $limit))"; then say "안 끝남(${limit}초)"; return 1; fi
    sleep 0.1
  done
  say "끝남 $(perl -e "printf '%.1f', $(now) - $t0")초, 끝날 때 하는 일 $([ -e "$data/reopen.json" ] && echo 안 함 || echo 함)"
}
want() { local t; t="$(text)"; case "$t" in *"$1"*) say "글 남음 '$1': $t" ;; *) say "글 잃음 '$1': $t" ;; esac; }
scene() { scene="$1"; [[ "$1" =~ $only ]] || return 1; echo "#### $name/$scene: $2"; fresh; }
log() { grep -v '^$' "$out/$name-$scene.log" | tail -8 | sed 's/^/    앱: /' || true; }

# 입력기를 막 고른 기계에서는 처음 치는 낱말이 사라진다(M2-조사 §7.5). 텍스트 편집기에서 깨워 둔다.
: >"$out/note.txt"; open -a TextEdit "$out/note.txt"; sleep 4; "$out/keys" com.apple.TextEdit "gksrmf dlqfur ~gksrmf " || true; killall TextEdit || true

if scene compose "새 문서에서 한글을 조합하는 중에 Cmd+Q"; then
  launch; keys "N~gksrmfQ"; t="$(now)"; ended "$t" 20; want 한글; log
fi
if scene fast "새 문서에서 빠르게 치자마자 Cmd+Q"; then
  launch; keys "N~+dkssudgktpdy Q"; t="$(now)"; ended "$t" 20; want 안녕하세요; log
fi
if scene again "이름 없는 새 문서를 저장된 뒤 또 고치고 Cmd+Q, 다시 켜면 되살아남"; then
  launch; keys "N~gksrmf ~~ekfkQ"; t="$(now)"; ended "$t" 20; want "한글 다라"
  launch; shot again; say "되살아난 뒤 파일: $(text)"; osascript -e "quit app id \"$id\"" 2>&1 | sed 's/^/    osascript: /'; ended "$(now)" 20; want "한글 다라"; log
fi
if scene file "이름 있는 문서(마크다운)를 고치자마자 Cmd+Q"; then
  printf '처음 글\n' >"$docs/a.md"; launch "$docs/a.md"; keys "~C|gksrmfQ"; t="$(now)"; ended "$t" 20; want 한글; log
fi
if scene note "각주를 새로 넣고 그 안에서 조합하는 중에 osascript로 끝내기"; then
  launch; keys "N~qhsans ~B|/rkrwn"; shot note-1; keys "|^~"; shot note-2; keys "gksrmf"; shot note-3
  t="$(now)"; osascript -e "quit app id \"$id\"" 2>&1 | sed 's/^/    osascript: /'; ended "$t" 20; want 본문; want 한글; log
fi
if scene menu "조합하는 중에 메뉴에서 끝내기를 누름"; then
  launch; keys "N~gksrmf"; t="$(now)"
  osascript -e 'tell application "System Events" to tell process "bitgeul" to click last menu item of menu 1 of menu bar item 2 of menu bar 1' 2>&1 | sed 's/^/    osascript: /'
  ended "$t" 20; want 한글; log
fi
if scene realcmd "조합하는 중에 Cmd 글쇠까지 진짜로 눌러 Cmd+Q"; then
  launch; keys "N~gksrmfK"; t="$(now)"; ended "$t" 20; want 한글; log
fi
if scene idle "아무것도 치지 않고 Cmd+Q"; then
  launch; keys "~K"; t="$(now)"; ended "$t" 20; log
fi
# 켠 뒤 처음 메뉴까지 간 Cmd 글쇠에서 AppKit이 서비스 메뉴를 채우느라 3초쯤 멈춘다(러너에서 sample로 봄). 먼저 한 번 채워 두면
# Cmd+Q가 바로 닿는다. 자판의 Cmd+Q는 글쇠가 입력기와 웹뷰를 먼저 거쳐 조합이 확정되므로, 고치기 전에도 이 장면들에서는 글이 남는다.
if scene warm "서비스 메뉴를 채워 둔 뒤, 조합하는 중에 Cmd+Q"; then
  launch; keys "N~J~~gksrmfK"; t="$(now)"; ended "$t" 20; want 한글; log
fi
if scene warm-fast "서비스 메뉴를 채워 둔 뒤, 빠르게 치자마자 Cmd+Q"; then
  launch; keys "N~J~~+dkssudgktpdyK"; t="$(now)"; ended "$t" 20; want 안녕하세요; log
fi
if scene warm-file "서비스 메뉴를 채워 둔 뒤, 이름 있는 문서를 고치자마자 Cmd+Q"; then
  printf '처음 글\n' >"$docs/a.md"; launch "$docs/a.md"; keys "~J~~C|gksrmfK"; t="$(now)"; ended "$t" 20; want 한글; log
fi
if scene burst "서비스 메뉴를 채워 둔 뒤, 글쇠가 밀리도록 길게 몰아 치자마자 Cmd+Q"; then
  launch; line="$(printf 'dkssudgktpdy %.0s' 1 2 3 4 5 6 7 8 9 10 11 12)"; keys "N~J~~+${line}K"; t="$(now)"; ended "$t" 20
  say "친 낱말 12, 남은 낱말 $(text | grep -o 안녕하세요 | wc -l | tr -d ' ')"; log
fi
if scene dock "조합하는 중에 osascript로 끝내기(Dock의 종료와 같은 길)"; then
  launch; keys "N~gksrmf"; t="$(now)"; osascript -e "quit app id \"$id\"" 2>&1 | sed 's/^/    osascript: /'; ended "$t" 20; want 한글; log
fi
if scene twice "Cmd+Q를 연달아 세 번"; then
  launch; keys "N~gksrmfQQQ"; t="$(now)"; ended "$t" 20; want 한글; log
fi
if scene sheet "열기 창이 떠 있을 때 끝내기 요청"; then
  launch; keys "N~gksrmf |O~"; shot sheet; t="$(now)"; "$out/ask" "$(running)"; ended "$t" 20; want 한글; log
fi
if scene logout "조합하는 중에 로그아웃 모양의 끝내기 요청"; then
  launch; keys "N~gksrmf"; t="$(now)"; "$out/ask" "$(running)" rlgo; ended "$t" 20; want 한글; log
fi
# 저장할 곳이 필요한 문서: 쓸 수 없는 파일을 고친다.
risky() { printf '처음 글\n' >"$docs/a.md"; chmod 444 "$docs/a.md"; launch "$docs/a.md"; keys "~C|gksrmf ~"; }
if scene risky "저장할 곳이 필요한 문서가 있을 때 Cmd+Q, 또 Cmd+Q, 저장하지 않고 끝내기"; then
  risky; keys "Q"; t="$(now)"; ended "$t" 8 || { shot risky; keys "Q"; ended "$(now)" 8; "$out/press" "$id" "저장하지 않고"; ended "$(now)" 10; }; log
fi
if scene risky-logout "저장할 곳이 필요한 문서가 있을 때 로그아웃 모양의 끝내기 요청"; then
  risky; t="$(now)"; "$out/ask" "$(running)" rlgo; ended "$t" 8 || { shot risky-logout; "$out/press" "$id" "저장하지 않고"; ended "$(now)" 10; }; log
fi
if scene stuck "화면(웹뷰)이 멈췄을 때"; then
  launch; keys "N~gksrmf |"; p="$(web)"; kill -STOP $p; t="$(now)"; "$out/ask" "$(running)"; ended "$t" 20; kill -CONT $p 2>/dev/null; want 한글; log
fi
if scene stuck-logout "화면이 멈췄을 때 로그아웃 모양의 끝내기 요청"; then
  launch; keys "N~gksrmf |"; p="$(web)"; kill -STOP $p; t="$(now)"; "$out/ask" "$(running)" rlgo; ended "$t" 20; kill -CONT $p 2>/dev/null; want 한글; log
fi
if scene stuck-again "화면이 멈춰 로그아웃 답을 기다리는 동안 또 온 끝내기(맥이 묻지 않고 끝낸다)"; then
  launch; keys "N~gksrmf "; sleep 0.3; p="$(web)"; kill -STOP $p; t="$(now)"; "$out/ask" "$(running)" rlgo & sleep 1; "$out/ask" "$(running)"; ended "$t" 20; wait; kill -CONT $p 2>/dev/null; want 한글; log
fi
if scene stuck-risky "화면이 멈췄고 저장할 곳이 필요한 문서가 있을 때 두 번"; then
  risky; p="$(web)"; kill -STOP $p; t="$(now)"; "$out/ask" "$(running)"; ended "$t" 9 || { t="$(now)"; "$out/ask" "$(running)"; ended "$t" 20; }; kill -CONT $p 2>/dev/null; log
fi
p="$(running)"; [ -z "$p" ] || kill -9 $p
for f in "$out/$name"-*.png; do
  [ -f "$f" ] || continue
  sips -s format jpeg -s formatOptions 50 -Z 1000 "$f" --out "${f%.png}.jpg" >/dev/null
  echo "#### 그림 $(basename "${f%.png}").jpg"; base64 -b 1000 -i "${f%.png}.jpg"; echo "#### 끝"
done
