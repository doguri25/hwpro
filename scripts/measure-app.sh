#!/usr/bin/env bash
# 사용법: scripts/measure-app.sh <실행파일> [문서...]
# 가상 화면(xvfb 1440x900x24)에서 앱을 문서 인자와 함께 차갑게 띄워 다음을 잰다(T17 측정, docs/dev/M1-측정.md).
#   window_s  실행부터 앱 pid의 보이는 창이 잡히기까지(xdotool, 0.05초 간격)
#   첫 쪽의 세 시각(문서를 준 때만). 앱을 띄우기 전부터 ffmpeg x11grab으로 화면을 30장/초 찍어(마우스 포인터는 빼고)
#   두 흐름으로 나눠 두고, 장마다 찍힌 시각으로 판정한다. 두 흐름은 한 장을 split으로 가른 것이라 장 번호가 같다.
#     paper_s          흰 종이가 보인 첫 장. 화면 전체를 144x90 회색으로 줄인 흐름에서: 가운데 400x400의 흰색(밝기 95%
#                      넘음) 비율이 0.6 이상이고, 종이 바깥인 왼쪽 200px 띠의 흰색 비율은 0.5 미만인 첫 장.
#                      왼쪽 띠 조건은 웹뷰가 화면을 그리기 전 잠깐(0.8초 안팎) 보이는 빈 흰 창을 첫 쪽으로 잘못 잡지 않게 한다.
#                      이것은 "종이"이지 "내용"이 아니다(전에는 이 값을 white_s라는 이름으로 첫 쪽 시간이라 적었다.
#                      docs/dev/M1-측정.md).
#     content_first_s  종이 위에 잉크(글자·선. 나타나는 연출 중의 흐린 것도)가 처음 보인 장. 종이 안쪽 영역(화면 x 330~1110, y 130~780)을 줄이지 않은
#                      회색으로 찍은 흐름에서: 종이가 보인 뒤, 영역의 흰색 비율이 0.5 이상(종이가 덮음)이고 밝기 230 미만 픽셀이 40개를
#                      넘는 첫 장. 영역은 종이(창 폭 56%, 가운데, x 317~1123) 안쪽이고, 위는 종이가 떠오르는 동안의
#                      윗변(y 114까지)을, 아래는 종이 위에 겹친 어두운 입력 막대와 그 빛(y 790~880)을 피한다.
#     content_done_s   종이 영역의 그림이 마지막으로 바뀐 장(밝기가 8 넘게 바뀐 픽셀이 20개 넘음). 그 뒤 1초 넘게
#                      바뀌지 않아야 확정한다. 늦게 읽히는 글꼴의 글자와 그림이 나타나는 0.4초 연출(.fade)의 끝을 포함한다.
#                      종이 아래쪽(y 780 밑)과 둘째 쪽 이후는 보지 않는다.
#   (전에는 import로 한 장씩 찍었는데, 앱이 그리기 시작할 때 import 한 번이 1.2초 남짓 걸려 실제보다 늦게 잡거나
#   빈 흰 창을 잡아 0.85초·2.85초 두 무리가 나왔다. docs/dev/M1-측정.md)
#   녹화는 최대 20초(종이 영역 흐름이 15MB/초라 임시 파일은 수십 MB, 최악 300MB 남짓). 세 시각을 다 찾으면 바로 멈춘다.
#   rss_kb·pss_kb  기다린 뒤 앱과 그 자손 프로세스(WebKitWebProcess·WebKitNetworkProcess 등) 전부의 합.
#             RSS는 ps -o rss, PSS는 /proc/<pid>/smaps_rollup. 프로세스별 값도 함께 찍는다.
# 앱은 single-instance 때문에 D-Bus 세션이 필요해 dbus-run-session 안에서 돈다(shot-app.sh와 같은 방식).
# 띄운 앱은 pid로만 끈다.
# 환경 변수: MEASURE_SETTLE(창이 뜬 뒤 메모리를 재기 전까지 기다리는 초, 기본 10)
#   MEASURE_KEEP=<디렉터리>  종이 영역 흐름(paper.raw, 780x650 회색 장들)과 ffmpeg 로그(ff.log), 실행 시각(start)을
#                            남긴다(판정을 눈으로 확인할 때).
set -u

if [ "$#" -lt 1 ]; then
  echo "사용법: $0 <실행파일> [문서...]" >&2
  exit 2
fi
for t in xvfb-run dbus-run-session import convert xdotool ffmpeg python3; do
  command -v "$t" >/dev/null || { echo "[실패] $t 가 필요함" >&2; exit 2; }
done
python3 -c 'import numpy' 2>/dev/null || { echo "[실패] python3 numpy 가 필요함" >&2; exit 2; }

# 바깥 단계: D-Bus 세션과 가상 화면으로 감싸 자기 자신을 다시 부른다
if [ -z "${MEASURE_APP_INNER:-}" ]; then
  APP="$(readlink -f "$1")"; shift
  [ -x "$APP" ] || { echo "[실패] 실행 파일이 없음: $APP" >&2; exit 2; }
  DOCS=()
  for d in "$@"; do
    [ -f "$d" ] || { echo "[실패] 문서가 없음: $d" >&2; exit 2; }
    DOCS+=("$(readlink -f "$d")")
  done
  NOISE="$(mktemp -t measure-app-noise.XXXXXX.log)"
  dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" \
    env MEASURE_APP_INNER=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 bash "$0" "$APP" "${DOCS[@]}" 2>"$NOISE"
  RC=$?
  if [ "$RC" -ne 0 ]; then tail -15 "$NOISE" >&2; fi
  rm -f "$NOISE"
  exit "$RC"
fi

# 안쪽 단계: 이제 DISPLAY 와 D-Bus 가 있다
APP="$1"; shift
LOG="$(mktemp -t measure-app.XXXXXX.log)"
SHOT="$(mktemp -t measure-app.XXXXXX.png)"
FRAMES="$(mktemp -t measure-app.XXXXXX.raw)"
PAPER="$(mktemp -t measure-app-paper.XXXXXX.raw)"
FFLOG="$(mktemp -t measure-app-ff.XXXXXX.log)"
FF=""
# 종이 영역 흐름의 자르기(화면 1440x900 기준). 바꾸면 머리말 설명도 고친다.
PAPER_W=780; PAPER_H=650; PAPER_X=330; PAPER_Y=130
# 문서를 준 때만: 앱보다 먼저 화면 녹화를 건다(첫 쪽 판정용).
if [ "$#" -gt 0 ]; then
  ffmpeg -nostdin -loglevel info -f x11grab -draw_mouse 0 -framerate 30 -video_size 1440x900 -i "$DISPLAY" \
    -filter_complex "[0:v]split=2[a][b];[a]scale=144:90:flags=area,format=gray,showinfo[small];[b]crop=$PAPER_W:$PAPER_H:$PAPER_X:$PAPER_Y,format=gray[paper]" \
    -t 20 -map '[small]' -f rawvideo -y "$FRAMES" -map '[paper]' -f rawvideo -y "$PAPER" 2>"$FFLOG" &
  FF=$!
  for _ in $(seq 1 100); do grep -q 'pts_time' "$FFLOG" 2>/dev/null && break; sleep 0.05; done
  grep -q 'pts_time' "$FFLOG" || { tail -5 "$FFLOG"; echo "[실패] ffmpeg 화면 녹화가 시작되지 않음"; exit 1; }
fi
START=$(date +%s.%N)
"$APP" "$@" >"$LOG" 2>&1 &
PID=$!
cleanup() {
  if [ -n "$FF" ] && kill -0 "$FF" 2>/dev/null; then kill "$FF" 2>/dev/null; wait "$FF" 2>/dev/null; fi
  rm -f "$FRAMES" "$PAPER" "$FFLOG"
  if kill -0 "$PID" 2>/dev/null; then
    kill "$PID" 2>/dev/null
    for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$PID" 2>/dev/null || break; sleep 0.3; done
    kill -9 "$PID" 2>/dev/null || true
  fi
  wait "$PID" 2>/dev/null || true
  rm -f "$LOG" "$SHOT"
}
trap cleanup EXIT

since() { awk -v a="$START" -v b="$(date +%s.%N)" 'BEGIN { printf "%.2f", b - a }'; }

WINDOW=""
for _ in $(seq 1 300); do
  kill -0 "$PID" 2>/dev/null || { tail -20 "$LOG"; echo "[실패] 앱이 창을 띄우기 전에 끝남"; exit 1; }
  if [ -n "$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null)" ]; then WINDOW=$(since); break; fi
  sleep 0.05
done
[ -n "$WINDOW" ] || { echo "[실패] 15초 안에 창이 뜨지 않음"; exit 1; }

# 녹화한 장들을 앱과 함께 따라 읽으며 세 시각(실행부터 초)을 찾는다(머리말의 판정). 다 찾거나 기한이 지나면
# "종이 내용처음 내용다"를 한 줄로 찍고 끝난다(못 찾은 것은 null).
# 장의 시각 = ffmpeg 입력 시작 시각(로그의 "start:") + 그 장의 pts_time(showinfo, 작은 흐름에만 건다).
watch_frames() {
  python3 - "$FRAMES" "$PAPER" "$FFLOG" "$START" "$PAPER_W" "$PAPER_H" <<'PYWATCH'
import re, sys, time
import numpy as np
small_path, paper_path, fflog = sys.argv[1], sys.argv[2], sys.argv[3]
start, PW, PH = float(sys.argv[4]), int(sys.argv[5]), int(sys.argv[6])
W, H = 144, 90                 # 종이 판정용 작은 흐름
INK_LUM, INK_MIN = 230, 40     # 밝기 230 미만을 잉크로 보고(빈 종이는 250 넘음), 40픽셀을 넘으면 "내용이 보임"
DIFF_LUM, DIFF_MIN = 8, 20     # 밝기가 8 넘게 바뀐 픽셀이 20개를 넘으면 "그림이 바뀜"
QUIET = 1.0                    # 마지막 변화 뒤 이만큼 바뀌지 않아야 "다 보임"으로 확정
NO_INK = 8.0                   # 종이 뒤 이만큼 잉크가 없으면 내용 없음(null)
DEADLINE = time.time() + 19    # 녹화(-t 20)보다 조금 짧게
paper = first = last = None
prev = None
lastt = None
n = 0
t0 = None
fs, ps = open(small_path, "rb"), open(paper_path, "rb")

def done(a, b, c):
    f = lambda v: "null" if v is None else f"{v:.2f}"
    print(f(a), f(b), f(c))
    sys.exit(0)

while True:
    log = open(fflog, errors="replace").read()
    if t0 is None:
        m = re.search(r"start: ([0-9.]+)", log)
        t0 = float(m.group(1)) if m else None
    pts = [float(x) for x in re.findall(r"pts_time:\s*([0-9.]+)", log)]
    progressed = False
    while t0 is not None and n < len(pts):
        # 두 파일 모두에 이 장이 다 써졌을 때만 읽는다(아니면 다음 차례에)
        pos_s, pos_p = fs.tell(), ps.tell()
        small, big = fs.read(W * H), ps.read(PW * PH)
        if len(small) < W * H or len(big) < PW * PH:
            fs.seek(pos_s); ps.seek(pos_p)
            break
        t = t0 + pts[n] - start
        n += 1
        progressed = True
        lastt = t
        sm = np.frombuffer(small, np.uint8).reshape(H, W)
        bg = np.frombuffer(big, np.uint8).reshape(PH, PW).astype(np.int16)
        if paper is None and (sm[25:65, 52:92] > 242).mean() >= 0.6 and (sm[25:65, 0:20] > 242).mean() < 0.5:
            paper = t  # 가운데 400x400(화면 520~920, 250~650)과 왼쪽 200px 띠(같은 높이)
        if paper is not None:
            if first is None:
                if (bg > 242).mean() >= 0.5 and (bg < INK_LUM).sum() > INK_MIN:
                    first = last = t
            elif (np.abs(bg - prev) > DIFF_LUM).sum() > DIFF_MIN:
                last = t
        prev = bg
    if first is not None and lastt - last >= QUIET:
        done(paper, first, last)
    if paper is not None and first is None and lastt - paper >= NO_INK:
        done(paper, None, None)
    if time.time() > DEADLINE:
        done(paper, first, None)
    if not progressed:
        time.sleep(0.05)
PYWATCH
}

# 문서를 준 때만 세 시각을 기다린다(최대 20초)
PAPER_S=null; FIRST_S=null; DONE_S=null
if [ "$#" -gt 0 ]; then
  read -r PAPER_S FIRST_S DONE_S <<<"$(watch_frames)"
  PAPER_S=${PAPER_S:-null}; FIRST_S=${FIRST_S:-null}; DONE_S=${DONE_S:-null}
  kill "$FF" 2>/dev/null; wait "$FF" 2>/dev/null; FF=""
  if [ -n "${MEASURE_KEEP:-}" ]; then
    mkdir -p "$MEASURE_KEEP" && cp "$PAPER" "$MEASURE_KEEP/paper.raw" && cp "$FFLOG" "$MEASURE_KEEP/ff.log" && echo "$START" >"$MEASURE_KEEP/start"
  fi
  rm -f "$FRAMES" "$PAPER"
fi

sleep "${MEASURE_SETTLE:-10}"
# MEASURE_TABS=N이면 Ctrl+Tab을 1.5초 간격으로 N번 눌러 탭을 돌며 각 문서를 한 번씩 보인 뒤 잰다
if [ -n "${MEASURE_TABS:-}" ]; then
  WID=$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)
  for _ in $(seq 1 "$MEASURE_TABS"); do
    xdotool windowactivate --sync "$WID" key --clearmodifiers ctrl+Tab 2>/dev/null || xdotool key ctrl+Tab
    sleep 1.5
  done
  sleep 3
fi
kill -0 "$PID" 2>/dev/null || { tail -20 "$LOG"; echo "[실패] 재기 전에 앱이 끝남"; exit 1; }

# 기다린 뒤 가운데 흰색 비율(문서 없이 띄웠을 때 판정이 거짓으로 서지 않는지 보는 대조값)
import -window root "$SHOT" 2>/dev/null || true
CENTER=$(convert "$SHOT" -gravity center -crop 400x400+0+0 +repage -colorspace gray -threshold 95% -format '%[fx:mean]' info: 2>/dev/null || echo null)
# MEASURE_SHOT=<경로>이면 이 그림을 남긴다(탭이 몇 개 떴는지 눈으로 볼 때)
if [ -n "${MEASURE_SHOT:-}" ]; then cp "$SHOT" "$MEASURE_SHOT"; fi

# 앱과 그 자손 전부
descend() { local p; for p in $(pgrep -P "$1"); do echo "$p"; descend "$p"; done; }
PIDS="$PID $(descend "$PID")"
RSS=0; PSS=0; N=0; DETAIL=""
for p in $PIDS; do
  r=$(ps -o rss= -p "$p" 2>/dev/null | tr -d ' ')
  [ -n "$r" ] || continue
  s=$(awk '/^Pss:/ { print $2 }' "/proc/$p/smaps_rollup" 2>/dev/null)
  s=${s:-0}
  name=$(ps -o comm= -p "$p" 2>/dev/null)
  RSS=$((RSS + r)); PSS=$((PSS + s)); N=$((N + 1))
  DETAIL="$DETAIL $name:rss=$r,pss=$s"
done
echo "{\"docs\":$#,\"window_s\":$WINDOW,\"paper_s\":$PAPER_S,\"content_first_s\":$FIRST_S,\"content_done_s\":$DONE_S,\"center_white\":$CENTER,\"procs\":$N,\"rss_kb\":$RSS,\"pss_kb\":$PSS}"
echo "[프로세스]$DETAIL"
