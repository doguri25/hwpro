// 모양 값의 단위 바꾸기와 범위 검사. 화면·명령은 pt(소수 한 자리)와 정수 %, 핵심부는 HWPUNIT(1pt = 100).
// 범위는 규약의 상수(`protocol.ts`)를 그대로 쓴다. 받지 못하는 글은 모두 null이다(까닭 문구는 `formatText`).
import {
  INDENT_MAX_HU,
  LEVEL_MAX,
  LINE_PCT_MAX,
  MARGIN_MAX_HU,
  SIZE_MAX_HU,
  SIZE_MIN_HU,
  type LineSpacing,
} from '../protocol';

/** 색 이름 여섯(명령 표 그대로). `#rgb`는 받지 않는다. */
export const COLOR_NAMES: readonly { name: string; hex: string }[] = [
  { name: '검정', hex: '#000000' },
  { name: '빨강', hex: '#ff0000' },
  { name: '파랑', hex: '#0000ff' },
  { name: '초록', hex: '#008000' },
  { name: '회색', hex: '#808080' },
  { name: '흰색', hex: '#ffffff' },
];

/** 수학 빼기(−)도 음수로 받는다. */
const fixSign = (s: string): string => s.trim().replace(/^[−–]/, '-');

/**
 * pt를 HWPUNIT으로. 0.1pt 단위로 반올림한다(`Math.round(pt * 10) * 10`). 절반은 0에서 먼 쪽으로 올린다.
 * 글(문자열)로 받으면 `12.05`처럼 부동소수 오차가 낄 값도 십진수 그대로 반올림한다.
 */
export function ptToHu(pt: number | string): number {
  const n = typeof pt === 'string' ? Number(pt) : pt;
  if (!Number.isFinite(n)) return NaN;
  const text = typeof pt === 'string' ? pt.trim().replace(/^[+-]/, '') : String(Math.abs(n));
  const scaled = /^\d+(\.\d+)?$/.test(text) ? Number(`${text}e1`) : Math.abs(n) * 10;
  const hu = Math.round(scaled) * 10;
  return n < 0 && hu !== 0 ? -hu : hu;
}

export const huToPt = (hu: number): number => hu / 100;

/** HWPUNIT을 `12pt`·`10.5pt`로. */
export function ptText(hu: number): string {
  return `${Number(huToPt(hu).toFixed(2))}pt`;
}

/** `12`·`12.5`·`12pt`·`-3 pt`에서 숫자 부분만. 못 읽으면 null. */
function ptNumber(arg: string): string | null {
  const t = fixSign(arg);
  const m = /^([+-]?\d+(?:\.\d+)?)\s*(?:pt)?$/i.exec(t);
  return m ? m[1] : null;
}

function hu(arg: string, lo: number, hi: number): number | null {
  const n = ptNumber(arg);
  if (n === null) return null;
  const v = ptToHu(n);
  return Number.isFinite(v) && v >= lo && v <= hi ? v : null;
}

/** 크기 1~4096pt → HU. */
export const parseSizeHu = (arg: string): number | null => hu(arg, SIZE_MIN_HU, SIZE_MAX_HU);
/** 들여쓰기 −200~200pt → HU(음수는 내어쓰기). */
export const parseIndentHu = (arg: string): number | null => hu(arg, -INDENT_MAX_HU, INDENT_MAX_HU);
/** 왼·오른 여백, 문단 위·아래 간격 0~200pt → HU. */
export const parseMarginHu = (arg: string): number | null => hu(arg, 0, MARGIN_MAX_HU);

/** 정수 %(`%` 글자는 있어도 없어도 된다). 범위 밖이거나 정수가 아니면 null. */
export function parsePercent(arg: string, lo: number, hi: number): number | null {
  const m = /^([+-]?\d+)\s*%?$/.exec(fixSign(arg));
  if (!m) return null;
  const v = Number(m[1]);
  return Number.isSafeInteger(v) && v >= lo && v <= hi ? v : null;
}

/** `160`·`160%` → 퍼센트, `20pt` → 고정(HU). 0~500%, 고정은 0~4096pt. */
export function parseLineSpacing(arg: string): LineSpacing | null {
  const t = fixSign(arg);
  if (/pt$/i.test(t)) {
    const v = hu(t, 0, SIZE_MAX_HU);
    return v === null ? null : { kind: 'fixed', value: v };
  }
  const v = parsePercent(t, 0, LINE_PCT_MAX);
  return v === null ? null : { kind: 'percent', value: v };
}

/** 수준 1~7(보이는 값). 핵심부에는 `n - 1`을 보낸다. 정수만. */
export function parseLevel(arg: string): number | null {
  const t = arg.trim();
  if (!/^\d+$/.test(t)) return null;
  const v = Number(t);
  return v >= 1 && v <= LEVEL_MAX ? v : null;
}

/** 색 이름 또는 `#rrggbb`(대소문자 무시) → 소문자 `#rrggbb`. 못 읽으면 null. */
export function parseColor(arg: string): string | null {
  const t = arg.trim();
  const named = COLOR_NAMES.find((c) => c.name === t);
  if (named) return named.hex;
  return /^#[0-9a-fA-F]{6}$/.test(t) ? t.toLowerCase() : null;
}

/** 이름이 있는 색이면 그 이름. */
export function colorName(hex: string): string | null {
  const h = hex.toLowerCase();
  return COLOR_NAMES.find((c) => c.hex === h)?.name ?? null;
}
