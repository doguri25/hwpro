#!/bin/bash
# 한 경우를 돌린다. im_up.sh로 만든 WORKDIR/env.sh를 쓴다.
# 사용: run_case.sh WORKDIR TAG HOSTCMD...   (HOSTCMD 안의 @LOG@ 는 이벤트 기록 파일로 바뀐다)
# 환경변수 TOGGLE: 한/영 전환 글쇠 (기본 Hangul)
WD=$1; TAG=$2; shift 2
B=$(cd "$(dirname "$0")" && pwd)
. "$WD/env.sh"
OUT="$WD/$TAG"; rm -rf "$OUT"; mkdir -p "$OUT"
# 입력기 상태(한/영)가 경우 사이에 남지 않게 엔진을 새로 띄운다.
if [ "$GTK_IM_MODULE" = ibus ]; then ibus restart >/dev/null 2>&1; sleep 3; ibus engine hangul; echo "ibus engine=$(ibus engine)" > "$OUT/im.txt"; fi
if [ "$GTK_IM_MODULE" = fcitx ]; then [ -n "$FCITX_RESTART" ] && eval "$FCITX_RESTART"; fcitx5-remote -c >/dev/null 2>&1; echo "fcitx5 state=$(fcitx5-remote 2>&1) im=$(fcitx5-remote -n 2>&1)" > "$OUT/im.txt"; fi
ARGS=(); for x in "$@"; do ARGS+=("${x//@LOG@/$OUT/events.jsonl}"); done
"${ARGS[@]}" > "$OUT/host.stdout" 2> "$OUT/host.stderr" &
HP=$!
for i in $(seq 1 60); do xdotool search --onlyvisible --pid $HP >/dev/null 2>&1 && break; sleep 0.5; done
sleep 2
"$B/drive.sh" $HP "$OUT/steps.jsonl" "$OUT/shots" "${TOGGLE:-Hangul}" "$OUT/events.jsonl"
sleep 0.5
kill $HP 2>/dev/null; wait $HP 2>/dev/null
python3.12 "$B/merge.py" "$OUT" > "$OUT/merged.txt"
echo "done $TAG -> $OUT/merged.txt"
