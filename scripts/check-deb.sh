#!/usr/bin/env bash
# 사용법: scripts/check-deb.sh <deb 경로>
# .deb를 설치해 보고(실행 파일, .desktop의 MimeType, 8초 동안 살아 있는지) 지운 뒤 지워졌는지 확인한다.
# 종료 코드 0이면 통과. 설치한 꾸러미는 성공이든 실패든 끝에 지운다.
set -u

DEB="${1:-}"
if [ -z "$DEB" ] || [ ! -f "$DEB" ]; then
  echo "사용법: $0 <deb 경로>" >&2
  exit 2
fi
DEB="$(readlink -f "$DEB")"

# root(컨테이너)이면 sudo 없이, 아니면 sudo로
if [ "$(id -u)" -eq 0 ]; then SUDO=""; else SUDO="sudo"; fi

PKG="$(dpkg-deb -f "$DEB" Package)"
INSTALLED=0
FAILED=0

step() { echo "[확인] $*"; }
fail() { echo "[실패] $*" >&2; FAILED=1; }

cleanup() {
  if [ "$INSTALLED" -eq 1 ]; then
    $SUDO apt-get remove -y "$PKG" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

step "꾸러미 이름: $PKG ($(dpkg-deb -f "$DEB" Version), $(stat -c %s "$DEB") 바이트)"

# 1. 설치
$SUDO apt-get install -y "$DEB" >/tmp/check-deb-install.log 2>&1 || { tail -20 /tmp/check-deb-install.log >&2; fail "apt-get install 실패"; exit 1; }
INSTALLED=1
step "설치됨: $(dpkg-query -W -f='${Package} ${Version}' "$PKG")"

# 2. 실행 파일
BIN="$(dpkg -L "$PKG" | grep -E '^/usr/bin/[^/]+$' | head -1)"
if [ -n "$BIN" ] && [ -x "$BIN" ]; then
  step "실행 파일: $BIN ($(stat -c %s "$BIN") 바이트)"
else
  fail "/usr/bin 아래 실행 파일이 없음"; exit 1
fi

# 3. .desktop 파일의 MimeType
DESKTOP="$(dpkg -L "$PKG" | grep -E '\.desktop$' | head -1)"
if [ -z "$DESKTOP" ] || [ ! -f "$DESKTOP" ]; then
  fail ".desktop 파일이 없음"; exit 1
fi
MIMELINE="$(grep -E '^MimeType=' "$DESKTOP" || true)"
step "desktop 파일: $DESKTOP"
step "$MIMELINE"
case "$MIMELINE" in *application/x-hwp*) ;; *) fail "MimeType에 hwp(application/x-hwp)가 없음";; esac
case "$MIMELINE" in *application/hwp+zip*) ;; *) fail "MimeType에 hwpx(application/hwp+zip)가 없음";; esac
[ "$FAILED" -eq 0 ] || exit 1

# 4. 8초 동안 살아 있는지(124로 끝나면 시간 제한에 걸릴 때까지 살아 있었다는 뜻)
xvfb-run -a timeout 8 "$BIN" >/tmp/check-deb-run.log 2>&1
RC=$?
if [ "$RC" -eq 124 ]; then
  step "8초 동안 살아 있음(종료 코드 124)"
else
  tail -20 /tmp/check-deb-run.log >&2
  fail "실행이 일찍 끝남(종료 코드 $RC)"
  exit 1
fi
# 남은 자식 프로세스가 없는지(있으면 이름으로 확인만 하고 끈다)
sleep 1
if pgrep -x "$(basename "$BIN")" >/dev/null; then
  fail "종료 뒤에도 $(basename "$BIN") 프로세스가 남아 있음"
  pkill -x "$(basename "$BIN")" || true
fi

# 5. 제거
$SUDO apt-get remove -y "$PKG" >/tmp/check-deb-remove.log 2>&1 || { tail -20 /tmp/check-deb-remove.log >&2; fail "apt-get remove 실패"; exit 1; }
INSTALLED=0
if [ -e "$BIN" ] || [ -e "$DESKTOP" ]; then
  fail "제거 뒤에도 파일이 남아 있음: $BIN $DESKTOP"
else
  step "제거됨: $BIN, $DESKTOP 모두 사라짐"
fi

[ "$FAILED" -eq 0 ] && echo "[통과] check-deb" || exit 1
