#!/bin/bash
# 창(pid)에 xdotool로 시나리오 글쇠를 넣는다. 각 단계 시작 시각을 STEPS 파일에 적는다.
# 사용: drive.sh PID STEPS SHOTDIR [toggle-key]
# 입력기가 '영문'으로 시작한다고 가정하고 처음에 toggle-key(기본 Hangul)로 한글 상태로 바꾼다.
PID=$1; STEPS=$2; SHOT=$3; TOGGLE=${4:-Hangul}; EVF=$5
: > "$STEPS"
mkdir -p "$SHOT"
W=$(xdotool search --onlyvisible --pid "$PID" | head -1)
[ -z "$W" ] && { echo "no window for $PID" >&2; exit 1; }
EL="100 85"     # 입력 요소 안 (창 좌표)
OTHER="100 145" # 바깥 회색 칸
now() { date +%s%3N; }
settle() { [ -z "$EVF" ] && { sleep 0.5; return; }; local a b; for i in $(seq 1 40); do a=$(stat -c %s "$EVF" 2>/dev/null); sleep 0.4; b=$(stat -c %s "$EVF" 2>/dev/null); [ "$a" = "$b" ] && return; done; }
step() { settle; echo "{\"step\":\"$1\",\"w\":$(now)}" >> "$STEPS"; sleep 0.15; }
shot() { settle; import -window root "$SHOT/$1.png" 2>/dev/null; }
clickel() { xdotool mousemove --window "$W" $EL click 1; sleep 0.2; }
reset() { clickel; xdotool key ctrl+a BackSpace; sleep 0.2; }

clickel
step toggle_to_hangul;  xdotool key "$TOGGLE"; sleep 0.3
step S1_hangeul_space;  xdotool type --delay 120 gksrm; sleep 0.2; shot S1_mid; xdotool type --delay 120 f; xdotool key space; sleep 0.3; shot S1_end
step S2_bs_in_comp;     reset; xdotool type --delay 120 gksr; xdotool key BackSpace; sleep 0.2; shot S2_after1bs; xdotool key BackSpace; sleep 0.2; xdotool key BackSpace; sleep 0.2; xdotool key BackSpace; sleep 0.3; shot S2_end
step S3_enter_in_comp;  reset; xdotool type --delay 120 gk; xdotool key Return; sleep 0.3
step S4_left_in_comp;   reset; xdotool type --delay 120 rk; xdotool type --delay 120 gk; xdotool key Left; sleep 0.3
step S5_click_out;      reset; xdotool type --delay 120 gk; sleep 0.2; xdotool mousemove --window "$W" $OTHER click 1; sleep 0.4; shot S5_after_click; clickel; xdotool type --delay 120 rk; sleep 0.3
step S6_toggle_in_comp; reset; xdotool type --delay 120 gk; xdotool key "$TOGGLE"; sleep 0.2; xdotool type --delay 120 a; xdotool key "$TOGGLE"; sleep 0.3
step S7_hanja;          reset; xdotool type --delay 120 gksrmf; sleep 0.1; xdotool key Hangul_Hanja; sleep 0.6; shot S7_hanja_list; xdotool key Down; sleep 0.2; xdotool key Return; sleep 0.4; shot S7_after
step S8_fast;           reset; xdotool type --delay 15 dkssudgktpdy; xdotool key space; sleep 0.4
step S9_repeat;         reset; xdotool keydown k; sleep 0.8; xdotool keyup k; sleep 0.3; xdotool type --delay 120 g; xdotool keydown BackSpace; sleep 0.6; xdotool keyup BackSpace; sleep 0.3
step S10_ctrl_keys;     reset; xdotool type --delay 120 gk; xdotool key ctrl+b; sleep 0.2; xdotool type --delay 120 rk; sleep 0.1; xdotool key ctrl+z; sleep 0.2; xdotool key space ctrl+s; sleep 0.3
step S11_paste;         reset; printf '붙여넣기' | xclip -selection clipboard >/dev/null 2>&1 & XC=$!; sleep 0.2; xdotool key ctrl+v; sleep 0.3; xdotool type --delay 120 gk; xdotool key ctrl+v; sleep 0.4
step S12_shift_hangul;  reset; xdotool type --delay 120 RkR; xdotool key space; sleep 0.3
step done
shot final
[ -n "$XC" ] && kill $XC 2>/dev/null; true
