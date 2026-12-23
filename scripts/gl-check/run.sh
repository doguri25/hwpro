#!/usr/bin/env bash
# 사용법: scripts/gl-check/run.sh <나온 것을 둘 폴더> [주소 인자...]   (GitHub의 맥에서만: 화면을 찍는다)
# 빛 무대(WebGL2)가 이 맥의 웹뷰에서 그려지고 화면에 합쳐지는지 갈래마다 잰다. page.html은 build.mjs가 묶어 둔 것이다.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; out="$1"; shift; mkdir -p "$out"
[ $# -gt 0 ] || set -- mode=stage mode=stage-bare mode=stage-moving mode=stage-probe mode=grid-present mode=blank-time mode=sweep native 'mode=stage&theme=holo'
sw_vers; sysctl -n machdep.cpu.brand_string kern.hv_vmm_present || true
system_profiler SPDisplaysDataType | sed '/^$/d' || true
clang -fobjc-arc -framework Cocoa -framework WebKit -framework Metal -framework IOSurface -framework QuartzCore "$here/shoot.m" -o "$out/shoot"
"$out/shoot" "$here/page.html" "$out" "$@" || echo "끝난 값 $?"
# 같은 페이지를 사파리로도 본다(우리 앱의 웹뷰 설정 탓인지 가른다).
cp "$here/page.html" "$out/safari.html"
printf '<!doctype html><script>location.replace("safari.html?mode=grid-present")</script>' >"$out/open.html"
open -a Safari "$out/open.html" && sleep 15 && screencapture -x "$out/safari.png"; killall Safari 2>/dev/null || true
echo "#### 웹킷 기록"
log show --last 3m --style compact --predicate '(process CONTAINS "WebKit" OR process == "shoot") AND (messageType == error OR messageType == fault OR eventMessage CONTAINS[c] "metal" OR eventMessage CONTAINS[c] "webgl" OR eventMessage CONTAINS[c] "iosurface")' 2>/dev/null \
  | grep -i "surface\|metal\|webgl\|canvas\|GPU process\|IOGPU\|contents" | cut -c1-330 | awk '{k=$0; sub(/^[^\[]*\[[^]]*\]/,"",k); if (!seen[k]++ && n++ < 40) print}' || true
for f in "$out"/*.png; do
  sips -s format jpeg -s formatOptions 60 -Z 1000 "$f" --out "${f%.png}.jpg" >/dev/null
  echo "#### 그림 $(basename "${f%.png}").jpg"; base64 <"${f%.png}.jpg" | tr -d '\n' | fold -w 1000; echo; echo "#### 끝"
done
