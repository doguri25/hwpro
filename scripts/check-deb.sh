#!/usr/bin/env bash
# 사용법: scripts/check-deb.sh <deb 경로> [문서 경로]
# .deb의 크기가 30,000,000바이트 이하인지 보고 설치해 보고(Depends의 libasound2, Recommends의 한글 글꼴, 실행 파일, .desktop의 MimeType 넷, 아이콘, mime 정의, 허가서 알림 파일,
# 앱 데이터 폴더의 표식이 생기기까지 걸린 시간, 그 뒤 8초 동안 살아 있는지) 지운 뒤 지워졌는지(mime 정의·아이콘 포함) 확인한다.
# 문서 경로가 .hwpx이면 `gio`(우분투 파일 앱이 쓰는 길)가 형식을 application/hwp+zip으로 알아보는지도 본다.
# 앱 데이터 폴더(${XDG_DATA_HOME:-$HOME/.local/share}/kr.bitgeul.editor)는 지우지 않는다(이미 있으면 그대로 두고 표식이 생겼는지만 본다).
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

SIZE="$(stat -c %s "$DEB")"
step "꾸러미 이름: $PKG ($(dpkg-deb -f "$DEB" Version), $SIZE 바이트)"

# 0-0. 설치 파일 크기(PRD: 30MB 이하). 설치하기 전에 본다.
MAX_BYTES=30000000
if [ "$SIZE" -gt "$MAX_BYTES" ]; then fail "설치 파일이 30MB를 넘음: $SIZE 바이트(한도 $MAX_BYTES)"; exit 1; fi
step "크기 $SIZE 바이트 (한도 $MAX_BYTES 이하)"

# 0. Recommends에 한글 글꼴(fonts-noto-cjk)이 있는지(한자는 시스템 글꼴을 쓴다)
RECLINE="$(dpkg-deb -I "$DEB" | grep -E '^ *Recommends:' || true)"
step "${RECLINE:-Recommends 줄 없음}"
case "$RECLINE" in *fonts-noto-cjk*) ;; *) fail "Recommends에 fonts-noto-cjk가 없음"; exit 1;; esac

# 0-1. Depends에 libasound2가 있는지(녹음이 ALSA를 쓴다). Tauri가 넣는 webkit·gtk 줄이 남아 있는지도 보인다.
DEPLINE="$(dpkg-deb -I "$DEB" | grep -E '^ *Depends:' || true)"
step "${DEPLINE:-Depends 줄 없음}"
case "$DEPLINE" in *libasound2*) ;; *) fail "Depends에 libasound2가 없음"; exit 1;; esac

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
case "$MIMELINE" in *text/markdown*) ;; *) fail "MimeType에 마크다운(text/markdown)이 없음";; esac
case "$MIMELINE" in *application/vnd.oasis.opendocument.text*) ;; *) fail "MimeType에 odt(application/vnd.oasis.opendocument.text)가 없음";; esac
[ "$FAILED" -eq 0 ] || exit 1

# 3-1. 아이콘 파일이 hicolor 아래에 하나 이상
ICONS="$(dpkg -L "$PKG" | grep -E '^/usr/share/icons/hicolor/[^/]+/apps/[^/]+$' || true)"
if [ -n "$ICONS" ]; then
  step "아이콘: $(echo "$ICONS" | wc -l)개 (예: $(echo "$ICONS" | head -1))"
else
  fail "/usr/share/icons/hicolor/*/apps/ 아래에 아이콘이 없음"; exit 1
fi

# 3-2. mime 정의 파일(dpkg 트리거가 update-mime-database를 불러 준다)과, .hwpx 문서를 주었으면 형식 판정
MIMEXML=/usr/share/mime/packages/bitgeul.xml
if [ -f "$MIMEXML" ]; then
  step "mime 정의: $MIMEXML"
else
  fail "$MIMEXML가 없음"; exit 1
fi
case "$DOC" in
  *.hwpx)
    # xdg-mime은 쓰지 않는다: 데스크톱 환경이 없는 기계(CI)에서는 설치한 정의를 보지 않고 `file`의 이름을 답한다.
    if command -v gio >/dev/null 2>&1; then
      TYPE="$(gio info -a standard::content-type "$DOC" 2>/dev/null | sed -n 's/^ *standard::content-type: *//p')"
      step "gio가 알아본 형식: $TYPE"
      if [ "$TYPE" != "application/hwp+zip" ]; then fail "hwpx 문서의 형식이 application/hwp+zip이 아님($TYPE)"; exit 1; fi
    else
      fail "gio가 없음(libglib2.0-bin 설치 필요)"; exit 1
    fi
    ;;
esac

# 3-3. 꾸러미에 든 남의 코드의 허가서 알림(설정의 "쓴 꾸러미와 허가서"가 보이는 글과 같은 파일)이 깔렸는지
NOTICES="$(dpkg -L "$PKG" | grep -E '/THIRD-PARTY-NOTICES\.txt$' | head -1 || true)"
if [ -n "$NOTICES" ] && [ -f "$NOTICES" ]; then
  step "허가서 알림: $NOTICES ($(stat -c %s "$NOTICES") 바이트)"
  if [ "$(stat -c %s "$NOTICES")" -lt 100000 ] || ! grep -q "Permission is hereby granted" "$NOTICES" || ! grep -q "whisper.cpp" "$NOTICES"; then
    fail "허가서 알림이 비었거나 줄어 있음: $NOTICES"; exit 1
  fi
else
  fail "THIRD-PARTY-NOTICES.txt가 꾸러미에 없음"; exit 1
fi

# 4. 시작을 마치는지(데이터 폴더의 표식)와, 그 뒤 8초 동안 살아 있는지
# D-Bus 세션 안에서 띄운다(실제 데스크톱과 같다). 세션 버스가 답하지 않으면 앱은 시작 단계에서 기다리기만 하는데,
# 그래도 "살아 있음"은 통과해 버린다. 그래서 시작을 마쳤는지는 표식이 가른다(웹뷰가 같은 폴더를 먼저 써도 앱이 표식을 둔다).
# 표식이 생길 때까지 30초까지 기다리고 걸린 시간을 적는다: 느린 기계와 멈춘 앱을 가르려는 것이다. 폴더는 지우지 않는다.
command -v dbus-run-session >/dev/null || { fail "dbus-run-session이 없음(dbus 설치 필요)"; exit 1; }
DATA="${XDG_DATA_HOME:-$HOME/.local/share}/kr.bitgeul.editor"
MARKER="$DATA/.bitgeul-data"
HAD_MARKER=0; [ -f "$MARKER" ] && HAD_MARKER=1
LOG=/tmp/check-deb-run.log
now_ms() { echo $(( $(date +%s%N) / 1000000 )); }
T0="$(now_ms)"
dbus-run-session -- xvfb-run -a timeout 45 "$BIN" >"$LOG" 2>&1 &
RUN=$!
while [ ! -f "$MARKER" ] && kill -0 "$RUN" 2>/dev/null && [ $(( $(now_ms) - T0 )) -lt 30000 ]; do sleep 0.1; done
TOOK=$(( $(now_ms) - T0 ))
if [ ! -f "$MARKER" ]; then
  echo "[목록] $DATA:" >&2; ls -la "$DATA" >&2 || true
  echo "[앱의 기록 끝 20줄]" >&2; tail -20 "$LOG" >&2
  pkill -x "$(basename "$BIN")" || true
  wait "$RUN"
  fail "데이터 폴더 표식이 없음(${TOOK}ms 기다림): $MARKER"; exit 1
fi
if [ "$HAD_MARKER" -eq 1 ]; then step "데이터 폴더 표식이 전부터 있음(시작 시간은 재지 못함): $MARKER"; else step "데이터 폴더 표식 있음: $MARKER (켠 뒤 ${TOOK}ms)"; fi
sleep 8
if kill -0 "$RUN" 2>/dev/null && pgrep -x "$(basename "$BIN")" >/dev/null; then
  step "그 뒤 8초 동안 살아 있음"
else
  tail -20 "$LOG" >&2
  wait "$RUN"; fail "실행이 일찍 끝남(종료 코드 $?)"
  exit 1
fi
pkill -x "$(basename "$BIN")" || true
wait "$RUN" || true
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
if [ -e "$MIMEXML" ]; then fail "제거 뒤에도 mime 정의가 남아 있음: $MIMEXML"; fi
if [ -n "$ICONS" ]; then
  LEFT=""
  while IFS= read -r ic; do [ -e "$ic" ] && LEFT="$LEFT $ic"; done <<EOF2
$ICONS
EOF2
  if [ -n "$LEFT" ]; then fail "제거 뒤에도 아이콘이 남아 있음:$LEFT"; else step "제거됨: mime 정의와 아이콘 모두 사라짐"; fi
fi

[ "$FAILED" -eq 0 ] && echo "[통과] check-deb" || exit 1
