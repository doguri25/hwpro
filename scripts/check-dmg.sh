#!/usr/bin/env bash
# 만든 dmg의 앱이 정말 켜지는지 본다. 맥에서만 돈다.
#
# 쓰는 법: scripts/check-dmg.sh <dmg가 있는 폴더 또는 dmg 경로> <나온 것을 둘 폴더>
#
# 링크가 되었어도 켜자마자 꺼지는 앱이 있을 수 있다(배포판만의 링크 설정, 다시 담은 dmg). dmg를 붙여 앱을 꺼내고, 서명을 보고, 켠 뒤 15초 동안
# 꺼지지 않는지 본다. 화면은 그림으로 남긴다. 앱이 이 기계의 것이 아니면(인텔 맥에서 만든 애플 실리콘용) 서명까지만 본다.
set -euo pipefail
[ $# -eq 2 ] || { echo "쓰는 법: $0 <dmg가 있는 폴더 또는 dmg 경로> <나온 것을 둘 폴더>" >&2; exit 2; }
command -v hdiutil >/dev/null || { echo "맥에서만 돕니다(hdiutil이 없음)" >&2; exit 2; }
dmg="$1"; out="$2"
[ ! -d "$dmg" ] || dmg="$(ls "$dmg"/*.dmg | head -n 1)"
mkdir -p "$out/app"
at="$(mktemp -d)"
pid=""
cleanup() {
  [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
  hdiutil detach "$at" -force >/dev/null 2>&1 || true
}
trap cleanup EXIT

hdiutil attach "$dmg" -readonly -nobrowse -noautoopen -mountpoint "$at" >/dev/null
ditto "$at"/*.app "$out/app/bitgeul.app"
hdiutil detach "$at" >/dev/null || true
app="$out/app/bitgeul.app"
codesign --verify --deep --strict "$app"
echo "서명 온전"

arch="$(lipo -archs "$app/Contents/MacOS/bitgeul")"
case " $arch " in
  *" $(uname -m) "*) ;;
  *) echo "이 기계($(uname -m))에서는 $arch 앱을 켜 볼 수 없어 여기까지만 봅니다."; exit 0 ;;
esac

open --stdout "$out/app.log" --stderr "$out/app.log" -a "$app"
for _ in $(seq 60); do
  pid="$(pgrep -x bitgeul | head -n 1 || true)"
  [ -z "$pid" ] || break
  sleep 1
done
[ -n "$pid" ] || { echo "앱이 켜지지 않았습니다" >&2; tail -20 "$out/app.log" >&2 || true; exit 1; }
sleep 15
screencapture -x "$out/launch.png" || true
if ! kill -0 "$pid" 2>/dev/null; then
  echo "앱이 켜졌다가 꺼졌습니다" >&2
  tail -20 "$out/app.log" >&2 || true
  exit 1
fi
echo "켜짐: 15초 뒤에도 돌고 있음(번호 $pid)"
