// 테마 값을 CSS 변수로 내는 한 곳. 값의 출처는 docs/design/tokens.json 하나뿐이다.
// <html data-theme="aurora|holo" data-effects="full|calm|plain"> 과 인라인 변수로 나간다.
import raw from '../../../../docs/design/tokens.json';

export type ThemeKey = 'aurora' | 'holo';
export type EffectsLevel = 'full' | 'calm' | 'plain';

type Light = [number, number, number, number, string, number, number];
interface Ribbon { w: number; h: number; cx: number; cy: number; colors: string[]; blur: number; op: number }
interface Tokens {
  key: ThemeKey; label: string;
  bg: string; text: string; sub: string; accent: string; onGrad: string;
  grad: string[];
  glass: string; glassCard: number; glassPill: number;
  glassStroke: { color?: string; opacity?: number; width: number; gradient?: { angleFrom: number[]; angleTo: number[]; stops: string[] } };
  glassShadow: { offsetX: number; offsetY: number; blur: number; spread: number; color: string; opacity: number };
  inset: string; insetOp: number; keycap: string; keycapOp: number;
  font: string; bigWeight: number; bigColor: string; bigOp: number;
  paperShadow: [string, number];
  fanFill: string; fanFillOp: number[]; fanStroke: string; fanStrokeOp: number[];
  mark: [string, string];
  lights: Light[];
  curtains: { xs: number[]; colors: string[]; op: number[] } | null;
  ribbons: Ribbon[];
  gather: { colors: string[]; blur: number; op: number };
  rayOp: number[]; lineOp: number;
  ringBase: [string, number];
  waves: string[];
  bodySize: number;
}

const T = raw as unknown as Record<ThemeKey, Tokens>;
export const themeKeys: ThemeKey[] = ['aurora', 'holo'];
export const tokens = T;

/** 상대 휘도(0 어두움 ~ 1 밝음). */
function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const lin = (c: number) => {
    const x = c / 255;
    return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
}

/** 둘 가운데 흰 종이 위에서 더 또렷한(어두운) 색. */
function inkier(a: string, b: string): string {
  return luminance(a) <= luminance(b) ? a : b;
}

function rgba(hex: string, a: number): string {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}

// 빛 덩어리 하나(타원, 흐림)를 filter 없이 radial-gradient로 어림한다. 좌표는 1440x900 판 기준 px.
function lightLayer([x, y, w, h, color, blur, op]: Light): string {
  const rx = w / 2 + blur;
  const ry = h / 2 + blur;
  const cx = x + w / 2;
  const cy = y + h / 2;
  const solid = Math.max(0, ((w / 2 - blur * 0.6) / rx) * 100);
  const mid = Math.min(98, ((w / 2 + blur * 0.1) / rx) * 100);
  return (
    `radial-gradient(ellipse ${rx}px ${ry}px at ${cx}px ${cy}px, ` +
    `${rgba(color, op)} ${solid.toFixed(1)}%, ${rgba(color, op * 0.5)} ${mid.toFixed(1)}%, ${rgba(color, 0)} 100%)`
  );
}

function curtainLayers(c: NonNullable<Tokens['curtains']>): string {
  return c.xs
    .map((x, i) => `radial-gradient(ellipse 62px 330px at ${x}px 250px, ${rgba(c.colors[i], c.op[i])} 15%, ${rgba(c.colors[i], 0)})`)
    .join(', ');
}

function build(t: Tokens): Record<string, string> {
  const v: Record<string, string> = {};
  const s = t.glassShadow;
  v['--bg'] = t.bg;
  v['--text'] = t.text;
  v['--sub'] = t.sub;
  v['--accent'] = t.accent;
  v['--on-grad'] = t.onGrad;
  v['--grad'] = `linear-gradient(100deg, ${t.grad.join(', ')})`;
  v['--grad-diag'] = `linear-gradient(135deg, ${t.grad.join(', ')})`;
  t.grad.forEach((c, i) => (v[`--g${i}`] = c));
  v['--grad-first'] = t.grad[0];
  v['--grad-last'] = t.grad[t.grad.length - 1];
  v['--glass-card'] = rgba(t.glass, t.glassCard);
  v['--glass-pill'] = rgba(t.glass, t.glassPill);
  v['--glass-solid'] = t.glass;
  v['--glass-bar'] = rgba(t.glass, 0.94);
  const st = t.glassStroke;
  v['--stroke-w'] = `${st.width}px`;
  if (st.gradient) {
    v['--stroke-bg'] = `linear-gradient(55deg, ${st.gradient.stops.join(', ')})`;
  } else {
    v['--stroke-bg'] = rgba(st.color ?? '#FFFFFF', st.opacity ?? 0.2);
  }
  v['--glass-shadow'] = `${s.offsetX}px ${s.offsetY}px ${s.blur}px ${s.spread}px ${rgba(s.color, s.opacity)}`;
  v['--inset'] = rgba(t.inset, t.insetOp);
  v['--keycap'] = rgba(t.keycap, t.keycapOp);
  v['--font'] = `'${t.font}', 'Noto Sans KR', 'Apple SD Gothic Neo', system-ui, sans-serif`;
  v['--big-weight'] = String(t.bigWeight);
  v['--big-color'] = rgba(t.bigColor, t.bigOp);
  v['--paper-shadow'] = `0 26px 70px ${rgba(t.paperShadow[0], t.paperShadow[1])}`;
  for (let i = 0; i < 3; i++) {
    v[`--fan-fill-${i}`] = rgba(t.fanFill, t.fanFillOp[i]);
    v[`--fan-stroke-${i}`] = rgba(t.fanStroke, t.fanStrokeOp[i]);
    v[`--ray-op-${i}`] = String(t.rayOp[i]);
  }
  v['--line-op'] = String(t.lineOp);
  v['--mark-a'] = t.mark[0];
  v['--mark-b'] = t.mark[1];
  // 찾은 곳 덧그림: 종이는 테마와 상관없이 희다. 테마 색 가운데 흰 바탕에서 더 또렷한 쪽을 골라 반투명으로 깐다
  // (오로라의 mark는 어두운 유리용이라 옅고, 홀로그램의 grad는 파스텔이라 옅다).
  const edge = inkier(t.mark[1], t.grad[1]);
  const hot = inkier(t.mark[0], t.grad[0]);
  v['--find-match'] = rgba(edge, 0.24);
  v['--find-current'] = rgba(hot, 0.5);
  v['--find-current-edge'] = edge;
  v['--find-strike'] = rgba(t.onGrad, 0.8);
  // 바뀔 글 딱지: 종이 위에 뜬 어두운 알약(흰 글자).
  v['--find-new-bg'] = t.onGrad;
  v['--find-new-fg'] = '#FFFFFF';
  v['--find-new-edge'] = hot;
  // 그림 고르기 덧그림: 종이(흰 바탕)와 어두운 그림 위 모두에서 보이게 테와 속을 갈라 둔다. 테는 흰 종이 위에서 또렷한
  // 짙은 테마 색, 손잡이 속은 흰색(어두운 그림 위에서 보인다). 미리 보기 네모와 잠긴 테는 아래 글이 읽히게 반투명.
  v['--pic-edge'] = edge;
  v['--pic-handle'] = '#FFFFFF';
  v['--pic-handle-edge'] = edge;
  v['--pic-preview'] = rgba(edge, 0.16);
  v['--pic-locked'] = rgba(t.onGrad, 0.7);
  v['--ring-base'] = rgba(t.ringBase[0], t.ringBase[1]);
  v['--body-size'] = `${t.bodySize}px`;
  v['--lights'] = t.lights.map(lightLayer).join(', ');
  v['--curtains'] = t.curtains ? curtainLayers(t.curtains) : 'none';
  for (let i = 0; i < 2; i++) {
    const r = t.ribbons[i];
    v[`--ribbon-${i}-w`] = `${r?.w ?? 0}px`;
    v[`--ribbon-${i}-h`] = `${r?.h ?? 0}px`;
    v[`--ribbon-${i}-cx`] = `${r?.cx ?? 0}px`;
    v[`--ribbon-${i}-cy`] = `${r?.cy ?? 0}px`;
    v[`--ribbon-${i}-op`] = String(r?.op ?? 0);
    v[`--ribbon-${i}-bg`] = r ? `linear-gradient(90deg, ${r.colors.join(', ')})` : 'none';
    v[`--ribbon-${i}-soft`] = `${Math.min(45, (r?.blur ?? 0) * 1.4 + 18).toFixed(0)}%`;
  }
  v['--gather-a'] = t.gather.colors[0];
  v['--gather-b'] = t.gather.colors[1];
  v['--gather-op'] = String(t.gather.op);
  return v;
}

/** 테마 하나의 CSS 변수 전부(`applyTheme`이 루트에 거는 것과 같다). */
export function cssVars(key: ThemeKey): Record<string, string> {
  return (cache[key] ??= build(T[key]));
}

const cache: Partial<Record<ThemeKey, Record<string, string>>> = {};
let applied: string[] = [];

export function applyTheme(key: ThemeKey): void {
  const root = document.documentElement;
  const vars = cssVars(key);
  for (const name of applied) if (!(name in vars)) root.style.removeProperty(name);
  for (const [k, val] of Object.entries(vars)) root.style.setProperty(k, val);
  applied = Object.keys(vars);
  root.dataset.theme = key;
  root.style.colorScheme = key === 'aurora' ? 'dark' : 'light';
}

export function applyEffects(level: EffectsLevel): void {
  document.documentElement.dataset.effects = level;
}

export function isThemeKey(v: unknown): v is ThemeKey {
  return v === 'aurora' || v === 'holo';
}
export function isEffects(v: unknown): v is EffectsLevel {
  return v === 'full' || v === 'calm' || v === 'plain';
}
