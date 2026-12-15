#!/bin/bash
# im_up.sh가 띄운 것만 끈다: 그 D-Bus 세션의 입력기에 나가라고 한 뒤 pid 파일의 프로세스를 끈다.
WD=$1
if [ -f "$WD/env.sh" ]; then . "$WD/env.sh"
  [ "$GTK_IM_MODULE" = ibus ] && ibus exit >/dev/null 2>&1
  [ "$GTK_IM_MODULE" = fcitx ] && [ -f "$WD/fcitx5.pid" ] && kill "$(cat "$WD/fcitx5.pid")" 2>/dev/null
fi
sleep 1
[ -f "$WD/pids" ] && tac "$WD/pids" | while read -r p; do kill "$p" 2>/dev/null; done
sleep 1; true
