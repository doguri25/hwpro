#!/usr/bin/env bash
# 사용법:
#   scripts/check-no-network.sh [폴더]     폴더(없으면 make_fixtures로 만든 testkit 폴더)의 문서를 corpus로 열고,
#                                           이어서 no_net_tour(열기·저장·PDF·키 없는 AI·녹음·모두 제거 미리 보기)를 돌려
#                                           strace 아래에서 네트워크로 나가는 시도가 없는지 확인한다.
#   scripts/check-no-network.sh --self-test  판정 함수가 실제로 잡는지(IPv4·IPv6·DNS 소켓) 시험한다.
# 종료 코드: 0 통과, 1 네트워크 시도를 찾음/시험 실패(순회가 1로 끝난 것 포함), 2 쓰임새 오류·도구 없음.
#
# 판정(strace -f 기록의 한 줄이라도 아래에 걸리면 실패):
#   - AF_INET / AF_INET6  : connect·sendto·sendmsg·sendmmsg·socket 어느 줄이든. 소켓을 만드는 것만으로도 실패로 본다.
#   - AF_UNIX 중 이름 해석 소켓(nscd, systemd-resolved, resolvconf): 사실상 DNS 조회이므로 실패.
#   - 그 밖의 AF_UNIX(로케일·dbus·X 등 같은 기계 안): 허용.
#   - AF_NETLINK: 같은 기계의 커널과 이야기하는 것(네트워크 장치 목록 등)이라 허용하되, 개수를 알린다.
#   개발 서버·앱은 대상 밖이다(개발 서버는 127.0.0.1 듣기만 한다).
# 한계: io_uring으로 직접 소켓을 다루거나 raw syscall(socket 대신 socketcall)은 보지 않는다.
set -u

cd "$(dirname "$0")/.."
ROOT="$(pwd)"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
LOG="$TARGET/strace.log"
TRACE='connect,sendto,sendmsg,sendmmsg,socket'

step() { echo "[확인] $*"; }
fail() { echo "[실패] $*" >&2; }

if ! command -v strace >/dev/null 2>&1; then
  echo "strace가 없다. 우분투: sudo apt-get install -y strace" >&2
  exit 2
fi

# 기록 파일($1)에서 걸리는 줄을 표준 오류로 찍고(최대 20줄), 줄 수를 전역 BAD_COUNT·NETLINK_COUNT에 둔다(서브셸을 피한다).
BAD_COUNT=0
NETLINK_COUNT=0
judge() {
  local log="$1" bad
  bad="$(grep -E 'AF_INET6?\b|AF_UNIX.*(nscd|systemd/resolve|resolvconf|resolved)' "$log" || true)"
  if [ -n "$bad" ]; then
    BAD_COUNT="$(printf '%s\n' "$bad" | wc -l)"
    printf '%s\n' "$bad" | head -20 >&2
  else
    BAD_COUNT=0
  fi
  NETLINK_COUNT="$(grep -c 'AF_NETLINK' "$log" || true)"
}

# strace 아래에서 명령을 돌려 기록을 $1에 쓴다. 명령의 종료 코드는 무시한다.
traced() {
  local log="$1"; shift
  strace -f -qq -tt -e "trace=$TRACE" -o "$log" "$@" >/dev/null 2>&1
  return 0
}

self_test() {
  local dir fails=0 t
  dir="$(mktemp -d)"
  trap 'rm -rf "$dir"' RETURN
  expect_caught() { # 이름, 명령...
    local name="$1"; shift
    traced "$dir/t.log" "$@"
    judge "$dir/t.log"
    if [ "$BAD_COUNT" -ge 1 ]; then step "잡음: $name ($BAD_COUNT줄)"; else fail "놓침: $name"; cat "$dir/t.log" >&2; fails=$((fails + 1)); fi
  }
  expect_clean() {
    local name="$1"; shift
    traced "$dir/t.log" "$@"
    judge "$dir/t.log"
    if [ "$BAD_COUNT" -eq 0 ]; then step "통과시킴: $name"; else fail "잘못 잡음: $name"; fails=$((fails + 1)); fi
  }
  # 닫힌 포트·시험 주소라 실제로 데이터가 나가지 않는다. 연결 시도 줄만 보면 된다.
  expect_caught "IPv4 연결(127.0.0.1 닫힌 포트, bash /dev/tcp)" timeout 3 bash -c 'exec 3<>/dev/tcp/127.0.0.1/1'
  expect_caught "IPv6 연결(::1 닫힌 포트, bash /dev/tcp)" timeout 3 bash -c 'exec 3<>/dev/tcp/::1/1'
  expect_caught "바깥 주소 연결(192.0.2.1, 시험용 주소)" timeout 3 bash -c 'exec 3<>/dev/tcp/192.0.2.1/9'
  expect_caught "이름 풀이(getent, DNS 53번 UDP)" timeout 8 getent hosts bitgeul-self-test.invalid
  if command -v python3 >/dev/null 2>&1; then
    expect_caught "UDP sendto 53번(IPv4)" python3 -I -c 'import socket; s=socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.sendto(b"x",("192.0.2.1",53))'
    expect_caught "AF_UNIX nscd 소켓 연결(이름 풀이)" python3 -I -c 'import socket; s=socket.socket(socket.AF_UNIX); s.connect("/var/run/nscd/socket")'
    expect_caught "AF_UNIX systemd-resolved 소켓 연결" python3 -I -c 'import socket; s=socket.socket(socket.AF_UNIX); s.connect("/run/systemd/resolve/io.systemd.Resolve")'
    expect_clean "AF_UNIX 일반 소켓(같은 기계 안)" python3 -I -c 'import socket; s=socket.socket(socket.AF_UNIX); s.connect("/tmp/bitgeul-self-test-없음.sock")'
  fi
  expect_clean "네트워크를 안 쓰는 명령" true
  [ "$fails" -eq 0 ] && { echo "[통과] self-test"; return 0; }
  fail "self-test 실패 $fails건"
  return 1
}

if [ "${1:-}" = "--self-test" ]; then
  mkdir -p "$TARGET"
  self_test
  exit $?
fi

DIR="${1:-}"
CORPUS="$TARGET/release/examples/corpus"
TOUR="$TARGET/release/examples/no_net_tour"
# 늘 빌드한다. 실행 파일이 있다고 건너뛰면 옛 코드로 통과할 수 있다(최신이면 cargo가 금방 끝낸다).
# 쓰는 셋만 짓는다. 배포판은 통째로 링크 최적화를 해서 예제 하나마다 몇 분이 걸린다(나머지가 지어지는지는 clippy --all-targets가 본다).
step "릴리스 예제 빌드(최신이면 금방 끝난다)"
cargo build --release -j "${CARGO_BUILD_JOBS:-2}" -p bitgeul-core --features testkit \
  --example corpus --example no_net_tour --example make_fixtures || { fail "빌드 실패"; exit 2; }
[ -x "$CORPUS" ] || { fail "빌드했지만 실행 파일이 없다: $CORPUS"; exit 2; }
[ -x "$TOUR" ] || { fail "빌드했지만 실행 파일이 없다: $TOUR"; exit 2; }
if [ -z "$DIR" ]; then
  DIR="$TARGET/fixtures-net"
  rm -rf "$DIR"
  step "testkit 폴더 만들기: $DIR"
  "$TARGET/release/examples/make_fixtures" "$DIR" >/dev/null || { fail "make_fixtures 실패"; exit 2; }
fi
[ -d "$DIR" ] || { echo "폴더가 아니다: $DIR" >&2; exit 2; }

mkdir -p "$TARGET"
# 시작 전 대조: strace가 이 기계에서 소켓 호출을 실제로 볼 수 있는지(ptrace 막힘이면 빈 기록이 '통과'로 보인다).
traced "$LOG.control" timeout 3 bash -c 'exec 3<>/dev/tcp/127.0.0.1/1'
if ! grep -q 'AF_INET' "$LOG.control"; then
  fail "대조 실패: strace가 연결 시도를 기록하지 못함(ptrace가 막혔을 수 있다)"
  exit 2
fi
rm -f "$LOG.control"

START="$(date +%s)"
step "corpus를 strace 아래에서 실행: $DIR"
# corpus의 종료 코드는 판정에 쓰지 않는다(성공률 99% 미만이면 1, testkit 폴더는 일부러 실패하는 파일이 있다).
strace -f -qq -tt -e "trace=$TRACE" -o "$LOG" "$CORPUS" "$DIR" >"$TARGET/check-no-network.out" 2>&1
RC=$?
END="$(date +%s)"
tail -3 "$TARGET/check-no-network.out"
step "corpus 종료 코드 $RC(판정에 안 씀), 걸린 시간 $((END - START))초, 기록 $(wc -l <"$LOG")줄: $LOG"
if [ "$RC" -ge 2 ]; then
  fail "corpus가 비정상 종료(코드 $RC): 시험이 돌지 않았을 수 있다"
  exit 2
fi

judge "$LOG"
step "AF_NETLINK 줄 $NETLINK_COUNT개(허용)"
if [ "$BAD_COUNT" -ge 1 ]; then
  fail "네트워크로 나가는 시도 $BAD_COUNT줄(위, 최대 20줄)"
  exit 1
fi
echo "[통과] corpus: AF_INET/AF_INET6/이름 풀이 0건"

# 순회: 같은 판정에 더해 순회 자신의 종료 코드도 본다(기대와 다른 단계가 있으면 1). 0이 아니면 실패.
TLOG="$TARGET/strace-tour.log"
step "no_net_tour를 strace 아래에서 실행: $DIR"
strace -f -qq -tt -e "trace=$TRACE" -o "$TLOG" "$TOUR" "$DIR" >"$TARGET/check-no-network-tour.out" 2>&1
TRC=$?
tail -3 "$TARGET/check-no-network-tour.out"
step "no_net_tour 종료 코드 $TRC, 기록 $(wc -l <"$TLOG")줄: $TLOG"
judge "$TLOG"
step "AF_NETLINK 줄 $NETLINK_COUNT개(허용)"
TFAIL=0
if [ "$BAD_COUNT" -ge 1 ]; then
  fail "순회가 네트워크로 나가는 시도 $BAD_COUNT줄(위, 최대 20줄)"
  TFAIL=1
fi
if [ "$TRC" -ne 0 ]; then
  fail "no_net_tour가 0이 아닌 코드 $TRC로 끝남(단계가 기대와 달랐거나 시작하지 못함, 위 출력 참고)"
  TFAIL=1
fi
[ "$TFAIL" -eq 0 ] || exit 1
echo "[통과] check-no-network: AF_INET/AF_INET6/이름 풀이 0건(corpus·no_net_tour)"
