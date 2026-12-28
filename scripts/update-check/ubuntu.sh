#!/usr/bin/env bash
# 사용법: scripts/update-check/ubuntu.sh <앞 판, 예: 0.1.0-demo.3> <나온 것을 둘 폴더>   (GitHub의 우분투에서만: 꾸러미를 깔고 권한 규칙을 바꾼다)
# 공개된 앞 판을 깔고 켜서, 새 판을 받아 알약을 누르면 바뀌고 다시 켜지는지 본다. 암호 창 대신 허락하는 권한 규칙을 둔다.
set -euo pipefail
from="$1"; out="$2"; mkdir -p "$out"; . /etc/os-release
sudo apt-get update -q >/dev/null; sudo apt-get install -y -q xvfb xdotool imagemagick dbus-x11 pkexec policykit-1 fonts-noto-cjk >/dev/null 2>&1 || sudo apt-get install -y -q xvfb xdotool imagemagick dbus-x11 policykit-1 fonts-noto-cjk >/dev/null
curl -fsSL -o "$out/old.deb" "https://github.com/$GITHUB_REPOSITORY/releases/download/v$from/bitgeul_${from}_ubuntu${VERSION_ID}_amd64.deb"
to="$(curl -fsSL "https://raw.githubusercontent.com/$GITHUB_REPOSITORY/updates/latest.json" | python3 -c 'import json,sys; print(json.loads(json.load(sys.stdin)["manifest"])["version"])')"
sudo apt-get install -y -q "$out/old.deb" >/dev/null
ver() { dpkg-query -W -f='${Version}' bitgeul; }
echo "우분투 $VERSION_ID, 깔린 판 $(ver), 새 판 $to"
sudo mkdir -p /etc/polkit-1/rules.d /etc/polkit-1/localauthority/50-local.d
echo 'polkit.addRule(function(a, s) { if (a.id == "org.freedesktop.policykit.exec") return polkit.Result.YES; });' | sudo tee /etc/polkit-1/rules.d/00-check.rules >/dev/null
printf '[check]\nIdentity=unix-user:*\nAction=org.freedesktop.policykit.exec\nResultAny=yes\nResultInactive=yes\nResultActive=yes\n' | sudo tee /etc/polkit-1/localauthority/50-local.d/check.pkla >/dev/null
sudo systemctl restart polkit || true
export DISPLAY=:77; Xvfb :77 -screen 0 1440x900x24 -ac >/dev/null 2>&1 & sleep 2
shot() { import -window root "$out/$1.png" || true; }
trap 'shot last; echo "#### 앱 기록"; tail -20 "$out/app.log"' EXIT
WEBKIT_DISABLE_COMPOSITING_MODE=1 dbus-run-session -- sh -c 'bitgeul; sleep 120' >"$out/app.log" 2>&1 &
i=0; until find ~/.cache ~/.local/share -name "bitgeul_*.deb" 2>/dev/null | grep -q .; do i=$((i + 1)); [ $i -lt 120 ] || { echo "새 판을 받지 않음"; exit 1; }; sleep 1; done
echo "${i}초에 새 판을 받아 둠"; sleep 4; shot 1; old="$(pgrep -x bitgeul)"
# 알약의 자리는 판마다 다르다: 데모 6부터는 위 가운데, 그 앞은 위 오른쪽. 한 자리를 눌러 바뀌지 않으면 다음 자리를 누른다.
for at in "625 46" "1290 45"; do
  xdotool mousemove $at click 1; echo "누른 자리 $at"
  for i in $(seq 60); do p="$(pgrep -x bitgeul || true)"; [ -n "$p" ] && [ "$p" != "$old" ] && break 2; sleep 1; done
done
sleep 8; shot 2; echo "앞 번호 $old, 지금 번호 $(pgrep -x bitgeul || true), 깔린 판 $(ver)"
[ "$(ver)" = "$to" ] && [ -n "$(pgrep -x bitgeul || true)" ] && echo "됨: $to(으)로 바뀌고 다시 켜짐"
