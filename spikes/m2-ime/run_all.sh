#!/bin/bash
# 입력기 스파이크 전체를 다시 돌린다. 결과: w-ibus/, w-fcitx5/, chromium/ (경우마다 events.jsonl, steps.jsonl, merged.txt, shots/)
# 요약 보기: python3.12 bench/summarize.py w-ibus/wry-on-ta
# 필요 꾸러미(보고.md 참조): ibus ibus-hangul ibus-gtk3 fcitx5 fcitx5-hangul fcitx5-frontend-gtk3 dbus-x11 xclip
set -u
D=$(cd "$(dirname "$0")" && pwd); cd "$D"
export CARGO_TARGET_DIR=$D/target BENCH_ROOT=$D/bench
(cd wryhost && taskset -c 1-3 cargo build --offline -j3) || exit 1
WH=$D/target/debug/ime-wryhost
H="file://$D/bench/ime.html"
B="bench://localhost/ime.html"

for IM in ibus fcitx5; do
  WD=$D/w-$IM; rm -rf "$WD"
  [ $IM = ibus ] && DN=81 || DN=82
  bench/im_up.sh $IM $DN "$WD"
  bench/run_case.sh "$WD" wk-default-ta python3.12 bench/host_webkit.py "$H?mode=ta" @LOG@
  bench/run_case.sh "$WD" wk-default-ce python3.12 bench/host_webkit.py "$H?mode=ce" @LOG@
  bench/run_case.sh "$WD" wry-keep-ta $WH "$B?mode=ta" @LOG@
  bench/run_case.sh "$WD" wry-keep-ce $WH "$B?mode=ce" @LOG@
  bench/run_case.sh "$WD" wry-keep-ta-hide $WH "$B?mode=ta&hide=1&quiet=1" @LOG@
  PREEDIT=on bench/run_case.sh "$WD" wry-on-ta $WH "$B?mode=ta" @LOG@
  PREEDIT=on bench/run_case.sh "$WD" wry-on-ce $WH "$B?mode=ce" @LOG@
  PREEDIT=on bench/run_case.sh "$WD" wry-on-ta-hide $WH "$B?mode=ta&hide=1" @LOG@
  PREEDIT=on bench/run_case.sh "$WD" wry-on-ta-quiet $WH "$B?mode=ta&quiet=1" @LOG@
  for c in input compend idle; do for m in ta ce; do
    PREEDIT=on bench/run_case.sh "$WD" wry-on-$m-clear-$c $WH "$B?mode=$m&clear=$c" @LOG@
  done; done
  OWNIM=1 bench/run_case.sh "$WD" wry-own-ta $WH "$B?mode=ta" @LOG@
  OWNIM=1 bench/run_case.sh "$WD" wry-own-ta-quiet $WH "$B?mode=ta&quiet=1" @LOG@
  bench/im_down.sh "$WD"
done

NODE_PATH=/opt/node22/lib/node_modules taskset -c 1-3 node bench/chromium_ime.js "$D/chromium"
for d in chromium/*/; do python3.12 bench/merge.py "$d" > "$d/merged.txt"; done
echo "끝. 요약: for d in w-*/*/ chromium/*/; do echo \$d; python3.12 bench/summarize.py \$d; done"
