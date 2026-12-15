#!/bin/bash
# Xvfb + D-Bus 세션 + 입력기 데몬을 띄우고 환경을 ENVFILE에 적는다. 띄운 pid는 PIDFILE에 모은다.
# 사용: im_up.sh ibus|fcitx5 DISPLAYNUM WORKDIR
set -e
IM=$1; DN=$2; WD=$3
mkdir -p "$WD"; ENV="$WD/env.sh"; PIDS="$WD/pids"
: > "$PIDS"
Xvfb ":$DN" -screen 0 1024x768x24 > "$WD/xvfb.log" 2>&1 & echo $! >> "$PIDS"
sleep 1
read -r ADDR < <(dbus-daemon --session --fork --print-address=1 --print-pid=3 3>"$WD/dbus.pid")
cat "$WD/dbus.pid" >> "$PIDS"
export DISPLAY=":$DN" DBUS_SESSION_BUS_ADDRESS="$ADDR"
case $IM in
  ibus)
    gsettings set org.freedesktop.ibus.general preload-engines "['hangul']"
    gsettings set org.freedesktop.ibus.general engines-order "['hangul']"
    # -d 없이 띄우면 부모(이 스크립트)가 끝날 때 "The parent process died"로 데몬이 나간다
    ibus-daemon -drx --verbose > "$WD/ibus.log" 2>&1
    sleep 3
    pgrep -f "ibus-daemon -drx" -n >> "$PIDS"
    ibus engine hangul
    echo "ibus engine: $(ibus engine)" >> "$WD/im.info"
    GIM=ibus;;
  fcitx5)
    mkdir -p "$WD/xdg/fcitx5"
    cat > "$WD/xdg/fcitx5/profile" <<'EOF'
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=hangul

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[Groups/0/Items/1]
Name=hangul
Layout=

[GroupOrder]
0=Default
EOF
    XDG_CONFIG_HOME="$WD/xdg" fcitx5 --verbose='*=3' > "$WD/fcitx5.log" 2>&1 & echo $! >> "$PIDS"
    sleep 3
    echo "fcitx5 current: $(fcitx5-remote -n 2>&1)" >> "$WD/im.info"
    GIM=fcitx;;
esac
cat > "$ENV" <<EOF
export DISPLAY=:$DN
export DBUS_SESSION_BUS_ADDRESS='$ADDR'
export GTK_IM_MODULE=$GIM
export XMODIFIERS=@im=$GIM
export QT_IM_MODULE=$GIM
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export LANG=C.UTF-8
export NO_AT_BRIDGE=1
EOF
echo "up: $IM on :$DN"; cat "$WD/im.info" 2>/dev/null
