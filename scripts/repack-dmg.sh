#!/usr/bin/env bash
# dmg의 압축을 zlib(UDZO)에서 lzma(ULMO)로 바꾼다. 담긴 파일은 그대로다. 맥에서만 돈다.
#
# 쓰는 법: scripts/repack-dmg.sh <dmg가 있는 폴더 또는 dmg 경로>...
#          scripts/repack-dmg.sh --self-test
#
# 설치 파일 30MB 약속(docs/PRD.md)을 지키면서 글꼴과 한자 사전을 싣기 위해 다시 담는다. ULMO는 macOS 10.15부터 열리고, 앱은 13부터 돈다.
# 자동 업데이트는 dmg가 아니라 .app.tar.gz를 받으므로 상관없다.
#
# 다시 담은 뒤 둘을 붙여(mount) 파일 이름, 권한, 이어진 곳(symlink), 내용의 해시를 견주고, 하나라도 다르면 원본을 두고 실패한다.
# 서명한 dmg는 건드리지 않는다. 다시 담으면 dmg의 서명이 없어지기 때문이다(앱의 서명은 안에 그대로 있다).
set -euo pipefail

TMP_DIRS=()
MOUNTS=()
cleanup() {
  local p
  for p in "${MOUNTS[@]+"${MOUNTS[@]}"}"; do
    [ -n "$p" ] && hdiutil detach "$p" -force >/dev/null 2>&1 || true
  done
  for p in "${TMP_DIRS[@]+"${TMP_DIRS[@]}"}"; do
    [ -n "$p" ] && [ -d "$p" ] && rm -rf -- "$p"
  done
}
trap cleanup EXIT

# dmg에 든 것을 견줄 수 있는 글로 적는다. 붙일 때 맥이 스스로 만드는 것(.Trashes, .fseventsd)은 뺀다.
describe() { # describe <dmg> <적을 파일>
  local dmg=$1 out=$2 at
  at=$(mktemp -d)
  TMP_DIRS+=("$at")
  hdiutil attach "$dmg" -readonly -nobrowse -noautoopen -mountpoint "$at" >/dev/null
  MOUNTS+=("$at")
  (
    cd "$at"
    find . \( -name .Trashes -o -name .fseventsd \) -prune -o ! -name . -exec stat -f '%Sp %N -> %Y' {} + | LC_ALL=C sort
    find . \( -name .Trashes -o -name .fseventsd \) -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256 --
  ) > "$out"
  # 색인이 붙잡고 있으면 바로 떼어지지 않는다
  local i
  for i in 1 2 3 4 5; do
    if hdiutil detach "$at" >/dev/null 2>&1; then return 0; fi
    sleep 2
  done
  hdiutil detach "$at" -force >/dev/null
}

repack() { # repack <dmg>
  local dmg=$1 work before after
  before=$(stat -f %z -- "$dmg")
  if codesign -dv "$dmg" >/dev/null 2>&1; then
    echo "서명한 dmg라 그대로 둡니다: $(basename "$dmg") ($before 바이트)"
    return 0
  fi
  work=$(mktemp -d)
  TMP_DIRS+=("$work")
  hdiutil convert "$dmg" -format ULMO -o "$work/new.dmg" >/dev/null
  describe "$dmg" "$work/before.txt"
  describe "$work/new.dmg" "$work/after.txt"
  if [ ! -s "$work/before.txt" ] || ! cmp -s "$work/before.txt" "$work/after.txt"; then
    echo "다시 담은 dmg가 원본과 다릅니다: $dmg" >&2
    diff "$work/before.txt" "$work/after.txt" | head -20 >&2 || true
    return 1
  fi
  after=$(stat -f %z -- "$work/new.dmg")
  if [ "$after" -ge "$before" ]; then
    echo "줄지 않아 그대로 둡니다: $(basename "$dmg") ($before 바이트, 다시 담으면 $after)"
    return 0
  fi
  # 같은 폴더에 옮겨 놓고 이름을 바꾼다. 중간에 끊겨도 원본이 남는다.
  cp -- "$work/new.dmg" "$dmg.new"
  mv -f -- "$dmg.new" "$dmg"
  echo "다시 담았습니다: $(basename "$dmg") ($before → $after 바이트)"
}

self_test() {
  local root self fail=0
  root=$(mktemp -d)
  TMP_DIRS+=("$root")
  self=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
  mkdir -p "$root/src/한글 폴더.app" "$root/dmgs" "$root/empty"
  printf '#!/bin/sh\n' > "$root/src/한글 폴더.app/sample"; chmod 755 "$root/src/한글 폴더.app/sample"
  ln -s /Applications "$root/src/Applications"
  # zlib보다 lzma가 잘 줄이는 것: 멀리 떨어져 되풀이되는 글
  head -c 300000 /dev/urandom > "$root/part"
  cat "$root/part" "$root/part" "$root/part" "$root/part" > "$root/src/되풀이.bin"
  hdiutil create -srcfolder "$root/src" -volname sample -format UDZO "$root/dmgs/sample.dmg" >/dev/null
  describe "$root/dmgs/sample.dmg" "$root/want.txt"
  "$self" "$root/dmgs" >/dev/null
  hdiutil imageinfo -format "$root/dmgs/sample.dmg" | grep -qx ULMO || { echo "실패: ULMO가 아님"; fail=1; }
  describe "$root/dmgs/sample.dmg" "$root/got.txt"
  cmp -s "$root/want.txt" "$root/got.txt" || { echo "실패: 담긴 것이 달라짐"; fail=1; }
  # 견주는 눈이 살아 있는지: 권한 하나, 글자 하나만 달라도 다르다고 해야 한다
  chmod 644 "$root/src/한글 폴더.app/sample"
  hdiutil create -srcfolder "$root/src" -volname sample -format UDZO "$root/mode.dmg" >/dev/null
  describe "$root/mode.dmg" "$root/mode.txt"
  if cmp -s "$root/want.txt" "$root/mode.txt"; then echo "실패: 권한이 달라진 것을 못 봄"; fail=1; fi
  chmod 755 "$root/src/한글 폴더.app/sample"; printf '#!/bin/sh \n' > "$root/src/한글 폴더.app/sample"
  hdiutil create -srcfolder "$root/src" -volname sample -format UDZO "$root/text.dmg" >/dev/null
  describe "$root/text.dmg" "$root/text.txt"
  if cmp -s "$root/want.txt" "$root/text.txt"; then echo "실패: 내용이 달라진 것을 못 봄"; fail=1; fi
  if "$self" "$root/empty" >/dev/null 2>&1; then echo "실패: dmg가 없는데 통과함"; fail=1; fi
  if [ "$fail" -eq 0 ]; then echo "self-test 통과"; else echo "self-test 실패" >&2; return 1; fi
}

case "${1:-}" in
  "" | -h | --help) echo "쓰는 법: $0 <dmg가 있는 폴더 또는 dmg 경로>... | --self-test" >&2; exit 2 ;;
esac
command -v hdiutil >/dev/null || { echo "맥에서만 돕니다(hdiutil이 없음)" >&2; exit 2; }
if [ "$1" = --self-test ]; then self_test; exit; fi

for arg in "$@"; do
  if [ -d "$arg" ]; then
    shopt -s nullglob
    dmgs=("$arg"/*.dmg)
    shopt -u nullglob
  else
    dmgs=("$arg")
  fi
  if [ "${#dmgs[@]}" -eq 0 ]; then echo "dmg 파일이 없습니다: $arg" >&2; exit 1; fi
  for dmg in "${dmgs[@]}"; do repack "$dmg"; done
done
