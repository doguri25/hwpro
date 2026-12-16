#!/usr/bin/env bash
# 사용법: scripts/check-deb.sh <deb 경로> [문서 경로]
# .deb를 설치해 보고(실행 파일, .desktop의 MimeType, Recommends의 한글 글꼴, 8초 동안 살아 있는지) 지운 뒤 지워졌는지 확인한다.
# 문서 경로(여러 쪽짜리 문서)를 주면 설치한 앱으로 그 문서를 열어 화면을 찍고, 가운데 400x400 영역이 60% 이상 흰색인지(종이가 떴는지) 본다.
# 찍은 그림은 CHECK_DEB_SHOT(기본 target/check-deb/app-open.png)에 남는다.
# 종료 코드 0이면 통과. 설치한 꾸러미는 성공이든 실패든 끝에 지운다.
set -u

DEB="${1:-}"
if [ -z "$DEB" ] || [ ! -f "$DEB" ]; then
  echo "사용법: $0 <deb 경로>" >&2
  exit 2
fi
DEB="$(readlink -f "$DEB")"
DOC="${2:-}"
if [ -n "$DOC" ] && [ ! -f "$DOC" ]; then
  echo "문서가 없음: $DOC" >&2
  exit 2
fi
if [ -n "$DOC" ]; then DOC="$(readlink -f "$DOC")"; fi
SHOT="${CHECK_DEB_SHOT:-$PWD/target/check-deb/app-open.png}"
HERE="$(cd "$(dirname "$0")" && pwd)"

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

# 0. Recommends에 한글 글꼴(fonts-noto-cjk)이 있는지(한자는 시스템 글꼴을 쓴다)
RECLINE="$(dpkg-deb -I "$DEB" | grep -E '^ *Recommends:' || true)"
step "${RECLINE:-Recommends 줄 없음}"
case "$RECLINE" in *fonts-noto-cjk*) ;; *) fail "Recommends에 fonts-noto-cjk가 없음"; exit 1;; esac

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
# 2-1. 개발 전용 명령(dev_*, testkit 기능)이 배포 실행 파일에 들어가지 않았는지
if grep -aq "dev_alter_file" "$BIN"; then fail "배포 실행 파일에 개발 명령(dev_alter_file)이 들어 있음"; exit 1; else step "개발 명령 없음(dev_alter_file 문자열 없음)"; fi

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

# 4-1. 문서를 인자로 열어 찍고, 가운데 영역이 흰색(종이)인지 본다
if [ -n "$DOC" ]; then
  mkdir -p "$(dirname "$SHOT")"
  rm -f "$SHOT"
  "$HERE/shot-app.sh" "$BIN" "$DOC" "$SHOT" || { fail "앱 창 촬영 실패"; exit 1; }
  # 임계 90% 이상인 밝은 점만 1로 만들어 평균을 낸다(= 흰색 비율)
  WHITE="$(convert "$SHOT" -crop 400x400+520+250 +repage -colorspace Gray -threshold 90% -format '%[fx:mean]' info:)"
  step "가운데 400x400 흰색 비율: $WHITE (기준 0.60 이상)"
  if awk -v w="$WHITE" 'BEGIN { exit !(w >= 0.60) }'; then
    step "종이가 떴음"
  else
    fail "가운데 영역의 흰색이 60% 미만: 문서가 안 열렸거나 창이 비어 있음($SHOT)"; exit 1
  fi
else
  step "문서 경로가 없어 열기 확인(촬영)은 건너뜀"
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
