// 기록 부채의 자리 계산(순수 함수). 겹친 종이(닫힌 부채)와 펼친 부채가 같이 쓴다.

/**
 * 겹친 종이: 오른쪽 아래 모서리를 축으로 기울인 각도(도)와, 축이 종이 밑변에서 내려간 정도(480px 폭 기준).
 * 시안에서 잰 값이다(`stage/Paper.svelte`에서 옮겼다). 0 = 종이에 가장 가까운 장.
 */
export const STACK_ANGLES = [3.4, 6.1, 8.6];
export const STACK_PIVOT = [11, 24, 36];

/** 펼친 부채에 한 번에 그리는 종이 수의 범위. */
export const FAN_MIN = 5;
export const FAN_MAX = 9;
/** 펼친 종이 한 장이 차지하는 대략의 화면 너비(px). 창 너비를 이것으로 나눠 장수를 정한다. */
const SHEET_SLOT_PX = 160;

/** 창 너비(px)에 맞는 펼친 종이 수(5~9). 너비가 늘면 줄지 않는다. */
export function visibleCount(width: number): number {
  const n = Number.isFinite(width) ? Math.floor(width / SHEET_SLOT_PX) : 0;
  return Math.min(FAN_MAX, Math.max(FAN_MIN, n));
}

/**
 * 모습 `n`개 가운데 그릴 창(목록 차례, 양 끝 포함). 초점을 가운데 두되 끝에서는 멈춘다.
 * 초점이 넘치면 끝으로 잡는다. `n == 0`이면 `{ first: 0, last: -1 }`(빈 창).
 */
export function fanWindow(n: number, focus: number, count: number): { first: number; last: number } {
  if (n <= 0) return { first: 0, last: -1 };
  const c = Math.max(1, Math.min(count, n));
  const f = Math.max(0, Math.min(focus, n - 1));
  const first = Math.max(0, Math.min(f - Math.floor(c / 2), n - c));
  return { first, last: first + c - 1 };
}

/** 펼친 부채의 첫 장 각도(도). 겹친 종이의 마지막 각도보다 크다. */
const FAN_FIRST_ANGLE = 12;
/** 펼친 부채의 가장 바깥 장 각도(도). */
const FAN_LAST_ANGLE = 60;
/** 장마다 오른쪽으로 비켜나는 정도(종이 폭의 비율). */
const FAN_STEP_X = 0.08;
/** 장마다 아래로 내려가는 정도(종이 폭의 비율). */
const FAN_STEP_Y = 0.02;

/**
 * 펼친 부채에서 창 안 `i`번째 장(0 = 종이에 가장 가까움 = 가장 최근)의 자세. `count`는 창 안 장수.
 * `angle`은 오른쪽 아래 축(겹친 종이와 같은 축)으로 기울이는 각도(도), `dx`·`dy`는 종이 폭에 곱할 비율.
 * 값은 시안과 견주어 T11이 고칠 수 있다(차례·단조로움만 약속한다).
 */
export function sheetPose(i: number, count: number): { angle: number; dx: number; dy: number } {
  const step = count > 1 ? (FAN_LAST_ANGLE - FAN_FIRST_ANGLE) / (count - 1) : 0;
  return { angle: FAN_FIRST_ANGLE + i * step, dx: FAN_STEP_X * (i + 1), dy: FAN_STEP_Y * (i + 1) };
}

/** `i`번째 장의 채움·테두리 변수 번호: 0..2는 `--fan-fill-i`·`--fan-stroke-i`, 그 뒤는 2번 값. */
export function fanOpacity(i: number): number {
  return Math.max(0, Math.min(i, STACK_ANGLES.length - 1));
}
