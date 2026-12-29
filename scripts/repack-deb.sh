#!/usr/bin/env bash
# deb의 압축을 gzip에서 xz로 바꾼다. 담긴 파일은 그대로다.
#
# 쓰는 법: scripts/repack-deb.sh <deb가 있는 폴더 또는 deb 경로>...
#          scripts/repack-deb.sh --self-test
#
# Tauri가 만드는 deb는 gzip으로만 눌러 담아, 같은 내용이라도 xz보다 8MB쯤 크다(데모 9: 29.7MB → 21.7MB).
# 설치 파일 30MB 약속(docs/PRD.md)을 지키면서 글꼴 같은 것을 더 싣기 위해 다시 담는다.
# 우분투 22.04·24.04의 dpkg와 apt는 xz를 읽는다. 앱의 자동 업데이트도 apt-get에 파일을 넘기기만 하므로 압축 방식과 상관없다.
#
# 다시 담은 뒤 파일 이름, 권한, 주인, 내용의 해시와 꾸러미 정보(control)를 원본과 견주고, 하나라도 다르면 원본을 두고 실패한다.
set -euo pipefail

TMP_DIRS=()
cleanup() {
  local d
  for d in "${TMP_DIRS[@]+"${TMP_DIRS[@]}"}"; do
    [ -n "$d" ] && [ -d "$d" ] && rm -rf -- "$d"
  done
}
trap cleanup EXIT

# 꾸러미에 든 것을 견줄 수 있는 글로 적는다: 권한·주인·크기·이름(앞의 ./는 뗀다), 파일마다의 해시, 꾸러미 정보.
# 뿌리 폴더('./') 줄은 뺀다: Tauri는 적지 않고 dpkg-deb는 적는다.
describe() { # describe <deb>
  local deb=$1 dir
  dir=$(mktemp -d)
  TMP_DIRS+=("$dir")
  dpkg-deb --fsys-tarfile "$deb" | tar --numeric-owner -tvf - \
    | awk '{ name = $6; for (i = 7; i <= NF; i++) name = name " " $i; sub(/^\.\//, "", name); sub(/\/$/, "", name)
             if (name == "" || name == ".") next
             split($2, own, "/"); size = (substr($1, 1, 1) == "d") ? 0 : $3; print $1, own[1], own[2], size, name }' | LC_ALL=C sort
  dpkg-deb -x "$deb" "$dir/data"
  (cd "$dir/data" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum --)
  dpkg-deb -e "$deb" "$dir/control"
  (cd "$dir/control" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum --)
}

repack() { # repack <deb>
  local deb=$1 work before after
  work=$(mktemp -d)
  TMP_DIRS+=("$work")
  before=$(stat -c %s -- "$deb")
  dpkg-deb -R "$deb" "$work/tree"
  dpkg-deb --root-owner-group -Zxz -z9 -b "$work/tree" "$work/new.deb" >/dev/null
  describe "$deb" > "$work/before.txt"
  describe "$work/new.deb" > "$work/after.txt"
  if ! cmp -s "$work/before.txt" "$work/after.txt"; then
    echo "다시 담은 deb가 원본과 다릅니다: $deb" >&2
    diff "$work/before.txt" "$work/after.txt" | head -20 >&2 || true
    return 1
  fi
  after=$(stat -c %s -- "$work/new.deb")
  # 같은 폴더에 옮겨 놓고 이름을 바꾼다. 중간에 끊겨도 원본이 남는다.
  cp -- "$work/new.deb" "$deb.new"
  mv -f -- "$deb.new" "$deb"
  echo "다시 담았습니다: $(basename "$deb") ($before → $after 바이트)"
}

self_test() {
  local root
  root=$(mktemp -d)
  TMP_DIRS+=("$root")
  local self
  self=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
  mkdir -p "$root/pkg/DEBIAN" "$root/pkg/usr/bin" "$root/pkg/usr/share/한글 폴더" "$root/debs"
  printf 'Package: sample\nVersion: 1\nArchitecture: all\nMaintainer: t <t@example.invalid>\nDescription: t\n' > "$root/pkg/DEBIAN/control"
  printf '#!/bin/sh\n' > "$root/pkg/usr/bin/sample"; chmod 755 "$root/pkg/usr/bin/sample"
  head -c 200000 /dev/zero > "$root/pkg/usr/share/한글 폴더/빈 것.bin"
  dpkg-deb --root-owner-group -Zgzip -b "$root/pkg" "$root/debs/sample.deb" >/dev/null
  describe "$root/debs/sample.deb" > "$root/want.txt"
  "$self" "$root/debs" >/dev/null
  local fail=0
  ar t "$root/debs/sample.deb" | grep -qx 'data.tar.xz' || { echo "실패: xz가 아님"; fail=1; }
  describe "$root/debs/sample.deb" > "$root/got.txt"
  cmp -s "$root/want.txt" "$root/got.txt" || { echo "실패: 담긴 것이 달라짐"; fail=1; }
  # 견주는 눈이 살아 있는지: 권한 하나, 글자 하나만 달라도 다르다고 해야 한다
  chmod 644 "$root/pkg/usr/bin/sample"
  dpkg-deb --root-owner-group -Zgzip -b "$root/pkg" "$root/mode.deb" >/dev/null
  describe "$root/mode.deb" > "$root/mode.txt"
  if cmp -s "$root/want.txt" "$root/mode.txt"; then echo "실패: 권한이 달라진 것을 못 봄"; fail=1; fi
  chmod 755 "$root/pkg/usr/bin/sample"; printf '#!/bin/sh \n' > "$root/pkg/usr/bin/sample"
  dpkg-deb --root-owner-group -Zgzip -b "$root/pkg" "$root/text.deb" >/dev/null
  describe "$root/text.deb" > "$root/text.txt"
  if cmp -s "$root/want.txt" "$root/text.txt"; then echo "실패: 내용이 달라진 것을 못 봄"; fail=1; fi
  mkdir "$root/empty"
  if "$self" "$root/empty" >/dev/null 2>&1; then echo "실패: deb가 없는데 통과함"; fail=1; fi
  if [ "$fail" -eq 0 ]; then echo "self-test 통과"; else echo "self-test 실패" >&2; return 1; fi
}

case "${1:-}" in
  --self-test) self_test; exit ;;
  "" | -h | --help) echo "쓰는 법: $0 <deb가 있는 폴더 또는 deb 경로>... | --self-test" >&2; exit 2 ;;
esac

for arg in "$@"; do
  if [ -d "$arg" ]; then
    shopt -s nullglob
    debs=("$arg"/*.deb)
    shopt -u nullglob
  else
    debs=("$arg")
  fi
  if [ "${#debs[@]}" -eq 0 ]; then echo "deb 파일이 없습니다: $arg" >&2; exit 1; fi
  for deb in "${debs[@]}"; do repack "$deb"; done
done
