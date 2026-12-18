#!/usr/bin/env bash
# 앱 아이콘 확인: src-tauri/tauri.conf.json의 bundle.icon 목록에 적힌 파일이 모두 있고,
# png는 `file`로 잰 크기가 이름과 같으며(icon.png는 512×512), icon.icns가 있는지 본다.
# 하나라도 어긋나면 무엇이 어긋났는지 적고 1로 끝난다.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tauri_dir="$root/src-tauri"
conf="$tauri_dir/tauri.conf.json"

fail=0
bad() {
  echo "어긋남: $*" >&2
  fail=1
}

if [[ ! -f "$conf" ]]; then
  echo "어긋남: $conf 가 없습니다." >&2
  exit 1
fi

mapfile -t icons < <(python3 -c '
import json, sys
conf = json.load(open(sys.argv[1], encoding="utf-8"))
for p in conf.get("bundle", {}).get("icon", []):
    print(p)
' "$conf")

if [[ ${#icons[@]} -eq 0 ]]; then
  bad "bundle.icon 목록이 비었습니다."
fi

has_icns=0
for rel in "${icons[@]}"; do
  path="$tauri_dir/$rel"
  name="$(basename "$rel")"
  if [[ ! -f "$path" ]]; then
    bad "$rel 파일이 없습니다."
    continue
  fi
  case "$name" in
    *.icns)
      has_icns=1
      if ! file -b "$path" | grep -q 'Mac OS X icon'; then
        bad "$rel 가 icns 형식이 아닙니다: $(file -b "$path")"
      fi
      ;;
    *.png)
      desc="$(file -b "$path")"
      if [[ ! "$desc" =~ PNG\ image\ data,\ ([0-9]+)\ x\ ([0-9]+) ]]; then
        bad "$rel 가 png가 아닙니다: $desc"
        continue
      fi
      w="${BASH_REMATCH[1]}"
      h="${BASH_REMATCH[2]}"
      if [[ "$name" == "icon.png" ]]; then
        want_w=512; want_h=512
      elif [[ "$name" =~ ^([0-9]+)x([0-9]+)@([0-9]+)x\.png$ ]]; then
        want_w=$((BASH_REMATCH[1] * BASH_REMATCH[3]))
        want_h=$((BASH_REMATCH[2] * BASH_REMATCH[3]))
      elif [[ "$name" =~ ^([0-9]+)x([0-9]+)\.png$ ]]; then
        want_w="${BASH_REMATCH[1]}"
        want_h="${BASH_REMATCH[2]}"
      else
        bad "$rel 이름에서 크기를 읽을 수 없습니다."
        continue
      fi
      if [[ "$w" != "$want_w" || "$h" != "$want_h" ]]; then
        bad "$rel 크기가 ${w}x${h}입니다(${want_w}x${want_h}여야 함)."
      fi
      ;;
    *)
      bad "$rel 는 확인할 수 없는 형식입니다."
      ;;
  esac
done

if [[ $has_icns -eq 0 || ! -f "$tauri_dir/icons/icon.icns" ]]; then
  bad "icons/icon.icns 가 없습니다(목록에도 있어야 합니다)."
fi

if [[ $fail -ne 0 ]]; then
  exit 1
fi
echo "아이콘 ${#icons[@]}개 확인: 모두 맞습니다."
