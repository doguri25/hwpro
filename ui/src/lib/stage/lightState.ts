// 빛 무대의 셈: 흐른 시간과 신호를 받아 셰이더 값을 내는 순수 함수들(그리기·시계·화면을 모른다).
// 좌표는 CSS 그림(Stage.svelte)과 같은 1440x900 판 px, 색·크기의 출처는 docs/design/tokens.json(`theme.ts`의 `tokens`) 하나다.
// 흐른 시간이 0이면 멈춘 CSS 그림과 같은 자리다. 되풀이하는 움직임은 모두 주기의 나머지로 셈해 며칠을 켜 두어도 흔들리지 않는다.
import { tokens, type ThemeKey } from '../theme/theme';

export const BOARD_W = 1440;
export const BOARD_H = 900;
/** 저장 물결 하나의 길이(ms). */
export const SAVE_MS = 900;
/** AI 처리가 끝난 뒤 모인 빛이 풀리는 시간(ms). */
export const BUSY_OFF_MS = 600;
const BUSY_ON_MS = 700;
const REC_ON_MS = 500;
const REC_OFF_MS = 600;

const LIGHTS = 5;
const TAU = Math.PI * 2;

// ---- 신호 ----

/** 켜고 끄는 신호. `from`은 바뀐 순간의 세기라, 풀리는 중에 다시 켜도 뚝 끊기지 않는다. */
export interface Toggle { on: boolean; at: number; from: number }
export interface Pulse { at: number; x: number; y: number }
export interface Signals {
  save: Pulse | null;
  busy: Toggle;
  rec: Toggle;
  /** 부드럽게 이은 목소리 크기(0~1). */
  level: number;
  /** 빛이 모이는 곳(입력 막대 가운데). */
  focus: [number, number];
}

const off = (): Toggle => ({ on: false, at: 0, from: 0 });
export const noSignals = (): Signals => ({ save: null, busy: off(), rec: off(), level: 0, focus: [720, 834] });

const clamp01 = (x: number): number => (x > 0 ? Math.min(1, x) : 0);
const ease = (x: number): number => x * x * (3 - 2 * x);

/** 지금 세기(0~1). 시계가 뒤로 가면 바뀐 순간의 세기로 둔다. */
export function toggleAt(s: Toggle, now: number, onMs: number, offMs: number): number {
  const k = ease(clamp01((now - s.at) / (s.on ? onMs : offMs)));
  return s.from + ((s.on ? 1 : 0) - s.from) * k;
}

export const busyAt = (s: Signals, now: number): number => toggleAt(s.busy, now, BUSY_ON_MS, BUSY_OFF_MS);
export const recAt = (s: Signals, now: number): number => toggleAt(s.rec, now, REC_ON_MS, REC_OFF_MS);

export function setBusy(s: Signals, on: boolean, now: number): Signals {
  return s.busy.on === on ? s : { ...s, busy: { on, at: now, from: busyAt(s, now) } };
}
export function setRec(s: Signals, on: boolean, now: number): Signals {
  return s.rec.on === on ? s : { ...s, rec: { on, at: now, from: recAt(s, now) } };
}

/** 저장 물결을 낸다. 앞 물결이 아직 퍼지는 중이면 그대로 둔다(중간에 처음으로 튀지 않게). */
export function addSave(s: Signals, x: number, y: number, now: number): Signals {
  const busy = s.save !== null && now >= s.save.at && now - s.save.at < SAVE_MS;
  return busy ? s : { ...s, save: { at: now, x, y } };
}

/** 지금 문서의 저장 상태(탭 번호와 저장됐는가). */
export interface SaveSeen { docId: string | null; saved: boolean }
/** 저장 신호를 낼 때인가: 같은 문서가 저장되지 않음 → 저장됨으로 바뀐 순간만. 문서를 열거나 탭을 옮긴 것은 아니다. */
export const justSaved = (was: SaveSeen | null, is: SaveSeen): boolean =>
  was !== null && is.docId !== null && was.docId === is.docId && !was.saved && is.saved;

/** 저장 물결의 반지름(판 px)과 세기(0~1). 끝났거나 없으면 세기 0. */
export function saveAt(s: Signals, now: number): { radius: number; power: number } {
  if (!s.save) return { radius: 0, power: 0 };
  const u = clamp01((now - s.save.at) / SAVE_MS);
  return { radius: 30 + 1130 * (1 - (1 - u) ** 2), power: Math.min(1, u / 0.12) * (1 - u) ** 1.2 };
}

/** 목소리 크기를 잇는다: 커질 때는 빠르게(70ms), 작아질 때는 천천히(240ms) 따라간다. */
export function glideLevel(prev: number, target: number, dtMs: number): number {
  const to = clamp01(target);
  const tau = to > prev ? 70 : 240;
  return prev + (to - prev) * (1 - Math.exp(-Math.max(0, dtMs) / tau));
}

// ---- 테마마다 한 번 셈하는 값 ----

/** 셰이더 값 하나: 이름 → 이어 붙인 수. 묶음 크기는 lightGL.ts의 표에 있다. */
export type Uniforms = Record<string, number[]>;

const rgb = (hex: string): [number, number, number] => {
  const n = parseInt(hex.slice(1), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
};

/** 색·불투명도처럼 움직이지 않는 값. */
export function sceneUniforms(key: ThemeKey): Uniforms {
  const t = tokens[key];
  const u: Uniforms = { uBg: rgb(t.bg), uLc: [], uLs: [], uCc: [], uGc: [], uRc: [], uRs: [], uRn: [t.ribbons[0].colors.length], uLine: [t.lineOp], uTint: [], uWave: [] };
  for (let i = 0; i < LIGHTS; i++) {
    const l = t.lights[i];
    u.uLc.push(...(l ? [...rgb(l[4]), l[6]] : [0, 0, 0, 0]));
    // theme.ts의 lightLayer와 같은 셈: 속이 꽉 찬 자리의 비율.
    u.uLs.push(l ? Math.max(0, (l[2] / 2 - l[5] * 0.6) / (l[2] / 2 + l[5])) : 0);
    const c = t.curtains;
    u.uCc.push(...(c ? [...rgb(c.colors[i]), c.op[i]] : [0, 0, 0, 0]));
    u.uRc.push(...rgb(t.ribbons[0].colors[i] ?? t.ribbons[0].colors[0]));
  }
  // 웅덩이 둘: 왼쪽은 gather의 둘째 색, 오른쪽은 첫 색(CSS 그림과 같다).
  u.uGc.push(...rgb(t.gather.colors[1]), t.gather.op, ...rgb(t.gather.colors[0]), t.gather.op);
  for (let i = 0; i < 2; i++) u.uRs.push(Math.min(45, (t.ribbons[i]?.blur ?? 0) * 1.4 + 18) / 100);
  for (const c of [t.grad[0], t.grad[1], t.grad[t.grad.length - 1]]) u.uTint.push(...rgb(c));
  for (const c of t.waves) u.uWave.push(...rgb(c));
  return u;
}

// ---- 장마다 셈하는 값 ----

/** 빛 덩어리마다 [가로 폭, 가로 주기(초), 세로 폭, 세로 주기]. 주기는 20~40초. 잔잔 단계에서는 앞의 셋만 움직인다. */
const DRIFT: readonly [number, number, number, number][] = [
  [52, 38, 28, 35],
  [-46, 39, 30, 40],
  [-46, 37, -36, 39],
  [60, 40, -30, 36],
  [78, 31, 52, 39],
];
/** 장막마다 [흔들리는 폭, 주기]. */
const SWAY: readonly [number, number][] = [[26, 31], [-30, 37], [28, 35], [-24, 29], [30, 40]];
/** 띠의 색이 한 바퀴 도는 시간(초), 색이 도는 폭(라디안). */
const FLOW = { aurora: { lap: 104, hue: 0.36 }, holo: { lap: 72, hue: 0.6 } } as const;
const RAYS = [
  { x: 240, y: 625, h: 70, slide: 12, period: 40 },
  { x: 1200, y: 655, h: 54, slide: -11, period: 34 },
];

/** 주기의 어디쯤인가(라디안). */
const phase = (t: number, period: number): number => (TAU * (((t % period) + period) % period)) / period;
const wave = (t: number, period: number): number => Math.sin(phase(t, period));

export interface LightInput {
  theme: ThemeKey;
  /** 움직임이 흐른 시간(초). 멈춘 동안은 흐르지 않는다. */
  t: number;
  /** 신호를 견주는 시계(ms). */
  now: number;
  signals: Signals;
  /** 0이면 전체, 1이면 잔잔(넷째·다섯째 덩어리와 장막·일렁임이 제자리). 사이 값은 넘어가는 중. */
  calm: number;
}

/** 한 장의 셰이더 값. */
export function lightState({ theme, t, now, signals, calm }: LightInput): Uniforms {
  const k = tokens[theme];
  const lively = 1 - clamp01(calm);
  // 멈춘 그림에서 시작해 몇 초에 걸쳐 살아난다.
  const bloom = 1 - Math.exp(-Math.max(0, t) / 5);
  const gather = busyAt(signals, now);
  const rec = recAt(signals, now);
  const level = clamp01(signals.level) * rec;
  const [fx, fy] = signals.focus;
  const u: Uniforms = { uL: [], uCx: [], uG: [], uR: [], uY: [] };

  for (let i = 0; i < LIGHTS; i++) {
    const l = k.lights[i];
    if (!l) {
      u.uL.push(0, 0, 1, 1);
      continue;
    }
    const [ax, tx, ay, ty] = DRIFT[i];
    const w = i < 3 ? 1 : lively;
    const cx = l[0] + l[2] / 2 + ax * wave(t, tx) * w;
    const cy = l[1] + l[3] / 2 + ay * wave(t, ty) * w;
    // 처리 중에는 빛 덩어리가 막대 쪽으로 끌려와 조금 줄고, 목소리가 커지면 부푼다.
    const pull = 0.42 * gather;
    const size = (1 - 0.12 * gather) * (1 + 0.13 * level * (i % 2 ? 0.6 : 1));
    u.uL.push(cx + (fx - cx) * pull, cy + (fy - 60 - cy) * pull, 1 / ((l[2] / 2 + l[5]) * size), 1 / ((l[3] / 2 + l[5]) * size));
  }
  for (let i = 0; i < LIGHTS; i++) u.uCx.push((k.curtains?.xs[i] ?? 0) + SWAY[i][0] * wave(t, SWAY[i][1]) * lively);

  // 막대 아래 웅덩이 둘: 처리 중에는 막대로 모여 넓어진다.
  const pools = [[450, 790, 380, 190], [1090, 780, 330, 170]];
  pools.forEach(([x, y, rx, ry], i) => {
    const px = x + (i ? -34 : 34) * wave(t, i ? 33 : 27);
    const near = fx + (i ? 190 : -190);
    const s = 1 + 0.35 * gather + 0.3 * level;
    u.uG.push(px + (near - px) * 0.8 * gather, y + (fy - y) * gather, 1 / (rx * s), 1 / (ry * s));
  });

  for (let i = 0; i < 2; i++) {
    const r = k.ribbons[i];
    u.uR.push(r?.cx ?? 0, (r?.cy ?? 0) + (i ? -18 : 18) * wave(t, i ? 32 : 39), (r?.h ?? 2) / 2, (r?.op ?? 0) + (r ? (1 - r.op) * 0.45 * level : 0));
  }
  const n = k.ribbons[0].colors.length;
  u.uFlow = [n * (phase(t, FLOW[theme].lap) / TAU), FLOW[theme].hue * bloom * (0.55 + 0.45 * lively), phase(t, 36), phase(t, 25)];
  // 일렁임: 덩어리 가장자리가 물결치는 폭과 위상 둘, 장막이 접히는 폭.
  u.uWarp = [15 * bloom * lively, phase(t, 27), phase(t, 35), 20 * bloom * lively];

  RAYS.forEach((r, i) => u.uY.push(r.x, r.y + r.slide * wave(t, r.period), r.h / 2, k.rayOp[i]));

  const save = saveAt(signals, now);
  u.uPulse = [signals.save?.x ?? 0, signals.save?.y ?? 0, save.radius, save.power];
  // 신호의 물결은 신호 시계로 돈다(움직임 시계는 잔잔 단계에서 느려진다).
  const s = now / 1000;
  u.uFocus = [fx, fy, gather, phase(s, 2.6)];
  u.uVoice = [rec, level, phase(s, 3.4), phase(s, 2.3)];
  return u;
}
