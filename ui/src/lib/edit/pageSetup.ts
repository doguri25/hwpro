// 용지와 여백의 계산(그리기는 MarginLines·PageSetupTool): mm↔HWPUNIT, 종이 알아보기, 끄는 값, 맞쪽 제본의 좌우, 판의 칸.
import { BODY_MIN_HU, HU_PER_PX, type PageMargins, type PageSetup } from '../protocol';

export const HU_PER_MM = 7200 / 25.4;
export const toHu = (mm: number): number => Math.round(mm * HU_PER_MM);
export const toMm = (hu: number): number => hu / HU_PER_MM;
const round1 = (mm: number): number => Math.round(mm * 10) / 10;
/** 화면에 보이는 mm(소수 첫째 자리까지, 끝의 0은 뺀다). */
export const mmText = (hu: number): string => String(round1(toMm(hu)));

/** 용지 명령 하나가 정하는 값. */
export type PageVals = Pick<PageSetup, 'width' | 'height' | 'landscape' | 'margins'>;
export const valsOf = ({ width, height, landscape, margins }: PageVals): PageVals => ({ width, height, landscape, margins });
export const sameVals = (a: PageVals, b: PageVals): boolean =>
  a.width === b.width && a.height === b.height && a.landscape === b.landscape &&
  (Object.keys(a.margins) as (keyof PageMargins)[]).every((k) => a.margins[k] === b.margins[k]);

export interface Paper { name: string; width: number; height: number }
/** 고를 수 있는 종이(세로로 놓은 크기, HWPUNIT). B4·B5는 한컴 한글과 같은 JIS 크기(257×364, 182×257mm)다. A4는 한글이 적는 값 그대로. */
export const PAPERS: readonly Paper[] = [
  { name: 'A4', width: 59528, height: 84188 },
  { name: 'A3', width: 84188, height: toHu(420) },
  { name: 'B4', width: toHu(257), height: toHu(364) },
  { name: 'B5', width: toHu(182), height: toHu(257) },
  { name: 'A5', width: toHu(148), height: toHu(210) },
  { name: '레터', width: 61200, height: 79200 },
];
/** 지금 값과 이만큼(0.5mm) 안이면 그 종이로 본다. */
const PAPER_NEAR_HU = toHu(0.5);
export const isPaper = (v: PageVals, p: Paper): boolean => Math.abs(v.width - p.width) <= PAPER_NEAR_HU && Math.abs(v.height - p.height) <= PAPER_NEAR_HU;
/** 보이는 방향의 크기(`210 × 330mm`). */
export function sizeText(v: PageVals): string {
  const [w, h] = v.landscape ? [v.height, v.width] : [v.width, v.height];
  return `${mmText(w)} × ${mmText(h)}mm`;
}

/** 눈에 보이는 네 변(판의 여백 칸 차례). */
export type Side = 'top' | 'bottom' | 'left' | 'right';
export const SIDES: readonly Side[] = ['top', 'bottom', 'left', 'right'];
/** 보이는 변이 바꾸는 여백 값. 맞쪽 제본의 짝수 쪽(`mirrored`)에서는 왼쪽·오른쪽이 서로 바뀌어 놓인다. */
export function marginKey(side: Side, mirrored: boolean): Side {
  if (!mirrored || side === 'top' || side === 'bottom') return side;
  return side === 'left' ? 'right' : 'left';
}
export const withMargin = (v: PageVals, key: Side, hu: number): PageVals => ({ ...v, margins: { ...v.margins, [key]: hu } });

/** 본문의 폭과 높이(HWPUNIT). */
export function bodySize({ width, height, landscape, margins: g }: PageVals): { width: number; height: number } {
  const [w, h] = landscape ? [height, width] : [width, height];
  return { width: w - g.left - g.right - g.gutter, height: h - g.top - g.bottom - g.header - g.footer };
}
/** 본문이 30mm보다 작아지지 않는가. */
export function fits(v: PageVals): boolean {
  const b = bodySize(v);
  return b.width >= BODY_MIN_HU && b.height >= BODY_MIN_HU;
}
/** 다른 값을 그대로 둘 때 그 여백의 최대. */
export function roomOf(v: PageVals, key: Side): number {
  const b = bodySize(v);
  return Math.max(0, v.margins[key] + (key === 'top' || key === 'bottom' ? b.height : b.width) - BODY_MIN_HU);
}
/** 0과 최대 사이로 자른다. */
export const clampMargin = (v: PageVals, key: Side, hu: number): number => Math.min(Math.max(0, hu), roomOf(v, key));

/**
 * 여백을 `delta`(HWPUNIT)만큼 끌었을 때의 값. 1mm(`fine`이면 0.1mm)마다 붙고 0과 최대에서 멈춘다. 한 눈금이 안 되게 끌었으면
 * 처음 값 그대로다(눈금에 맞지 않던 값도).
 */
export function dragMargin(v: PageVals, key: Side, delta: number, fine: boolean): number {
  const start = v.margins[key];
  const per = fine ? 10 : 1;
  if (Math.round(toMm(delta) * per) === 0) return start;
  const most = Math.floor(toMm(roomOf(v, key)) * per + 1e-6);
  const at = Math.min(Math.max(0, Math.round(toMm(start + delta) * per)), most);
  return toHu(at / per);
}
/** ↑↓ 한 번: 보이는 값에서 1mm. */
export const stepMargin = (v: PageVals, key: Side, mm: number, by: 1 | -1): number => clampMargin(v, key, toHu(round1(mm) + by));

/** 여백 칸에 쓴 글(`20`, `20.5`, `20mm`)의 mm. 숫자가 아니면 null. */
export function parseMm(text: string): number | null {
  const m = /^(\d+(?:[.,]\d*)?|[.,]\d+)(?:mm)?$/i.exec(text.normalize('NFKC').replace(/\s+/g, ''));
  const n = m ? Number(m[1].replace(',', '.')) : NaN;
  return Number.isFinite(n) ? n : null;
}

/**
 * 값이 `v`일 때 본문이 놓일 자리(쪽 px). 핵심부가 준 자리에서 여백이 달라진 만큼만 옮긴다(답이 오기 전에 보일 것). 종이가 바뀌는
 * 중이면 쪽 크기를 모르므로 null.
 */
export function bodyWith(s: PageSetup, v: PageVals): PageSetup['body'] | null {
  if (v.width !== s.width || v.height !== s.height || v.landscape !== s.landscape) return null;
  const by = (side: Side) => {
    const k = marginKey(side, s.mirrored);
    return (v.margins[k] - s.margins[k]) / HU_PER_PX;
  };
  const { x, y, width, height } = s.body;
  return { x: x + by('left'), y: y + by('top'), width: width - by('left') - by('right'), height: height - by('top') - by('bottom') };
}

/** 판의 칸: 종이 여섯, 방향 둘, 여백 넷(한 줄로 이어 옮겨 다닌다). */
export type SetupCell = { kind: 'paper'; paper: Paper } | { kind: 'turn'; landscape: boolean } | { kind: 'margin'; side: Side };
export const CELLS: readonly SetupCell[] = [
  ...PAPERS.map((paper): SetupCell => ({ kind: 'paper', paper })),
  { kind: 'turn', landscape: false },
  { kind: 'turn', landscape: true },
  ...SIDES.map((side): SetupCell => ({ kind: 'margin', side })),
];
/** 종이·방향 칸을 고르면 될 값. 이미 그것이면 지금 값 그대로다(0.5mm 안의 차이를 고쳐 쓰지 않는다). */
export function pickedVals(c: SetupCell, v: PageVals): PageVals {
  if (c.kind === 'paper') return isPaper(v, c.paper) ? v : { ...v, width: c.paper.width, height: c.paper.height };
  return c.kind === 'turn' ? { ...v, landscape: c.landscape } : v;
}
/** 화살표·Home·End로 옮길 칸. 끝에서 멈춘다. 받지 않는 글쇠면 null. */
export function moveSetupCell(i: number, key: string): number | null {
  if (key === 'ArrowLeft') return Math.max(0, i - 1);
  if (key === 'ArrowRight') return Math.min(CELLS.length - 1, i + 1);
  if (key === 'Home') return 0;
  return key === 'End' ? CELLS.length - 1 : null;
}
