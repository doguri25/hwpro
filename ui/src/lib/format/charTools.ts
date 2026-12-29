// 글자 도구의 내용: 항목과 그 항목이 뜻하는 일(틀은 chrome/ContextTool).
import type { ToolItem } from '../chrome/contextTool';
import { SIZE_MAX_HU, SIZE_MIN_HU, type CharProps, type DocCatalog, type FormatState } from '../protocol';

/** 글자 도구의 크기 단추가 옮기는 폭(1pt). */
const SIZE_STEP_HU = 100;
/** 문서에서 쓰인 색 견본의 최대 개수. */
const DOC_COLORS_MAX = 4;

export const CHAR_TOOL_TEXT = {
  bold: '굵게',
  italic: '기울임',
  underline: '밑줄',
  strike: '취소선',
  smaller: '작게',
  larger: '크게',
  color: '색',
  font: '글꼴',
  back: '돌아가기',
  mixed: '여러 값',
} as const;

/** 늘 있는 견본 넷(이름·값은 명령 표의 색 이름과 같다). */
export const BASE_COLORS = [
  { name: '검정', hex: '#000000' },
  { name: '빨강', hex: '#ff0000' },
  { name: '파랑', hex: '#0000ff' },
  { name: '초록', hex: '#008000' },
] as const;

/**
 * 눈으로 구별하기 어려운 두 색의 거리 문턱(sRGB 세 채널 차이의 유클리드 거리, 0~441).
 * 이 값보다 가까우면(<) 같은 색으로 본다. 실제 본 짝 고정 빨강 #ff0000 ↔ 문서 색 #c00000은 거리 63으로 합쳐지고,
 * 고정 견본끼리(검정↔초록 128, 검정↔빨강·파랑 255, 그 밖 더 먼 것)는 합쳐지지 않는 값 70을 쓴다.
 */
export const NEAR_COLOR_DISTANCE = 70;

const SWATCH_PREFIX = 'swatch:';
const HEX = /^#[0-9a-f]{6}$/;

/** 크기(HU, 1/100pt)를 `12pt`·`10.5pt`로. */
function sizeText(hu: number): string {
  return `${Number((hu / 100).toFixed(2))}pt`;
}

/** `#rrggbb` 두 색의 sRGB 거리(세 채널 차이의 유클리드 거리). */
export function colorDistance(a: string, b: string): number {
  const n = (h: string) => parseInt(h.slice(1), 16);
  const [x, y] = [n(a), n(b)];
  return Math.hypot((x >> 16) - (y >> 16), ((x >> 8) & 255) - ((y >> 8) & 255), (x & 255) - (y & 255));
}

const isNear = (a: string, b: string) => colorDistance(a, b) < NEAR_COLOR_DISTANCE;

/**
 * 색 줄에 나올 고정 견본과 문서 색. 문서 색끼리 가까우면 앞의 것(많이 쓰인 쪽)만 남기고,
 * 고정 견본이 문서 색과 가까우면 고정 견본을 뺀다(받은 공문이 쓰는 바로 그 색을 다시 쓰게 한다).
 * 문서 색이 고정 견본과 똑같으면 이름 있는 고정 견본을 두고 문서 색은 더하지 않는다(그 곁의 비슷한 문서 색도 더하지 않는다).
 */
function colorSwatches(catalog: DocCatalog | null): { base: typeof BASE_COLORS[number][]; doc: string[] } {
  const exact = new Set<string>(); // 문서에도 똑같이 있는 고정 견본
  const cands: string[] = [];
  for (const raw of catalog?.colors ?? []) {
    const hex = raw.toLowerCase();
    if (!HEX.test(hex) || cands.includes(hex)) continue;
    if (BASE_COLORS.some((c) => c.hex === hex)) exact.add(hex);
    else cands.push(hex);
  }
  const doc: string[] = [];
  for (const hex of cands) {
    if (doc.some((d) => isNear(d, hex)) || [...exact].some((e) => isNear(e, hex))) continue;
    doc.push(hex);
    if (doc.length === DOC_COLORS_MAX) break;
  }
  const base = BASE_COLORS.filter((c) => exact.has(c.hex) || !doc.some((d) => isNear(d, c.hex)));
  return { base: [...base], doc };
}

type Flag = 'bold' | 'italic' | 'underline' | 'strike';

const flagOf = (id: Flag, state: FormatState): boolean | null => ((id === 'strike' ? state.strike : undefined) ?? state.chars[id]);

function flagItem(id: Flag, state: FormatState): ToolItem {
  const v = flagOf(id, state);
  return v === null
    ? { id, label: CHAR_TOOL_TEXT[id], pressed: false, mixed: true }
    : { id, label: CHAR_TOOL_TEXT[id], pressed: v };
}

/**
 * 글자 도구의 항목. `open`이 'color'면 둘째 줄(견본 + 돌아가기)이 `sub`에 담긴다.
 * 크기는 눌러지지 않는 꺼진 항목이다(지금 크기만 보여 준다. 섞이면 `여러 값`).
 * `marks`(마크다운)면 적을 수 있는 셋, 굵게·기울임·취소선뿐이다.
 */
export function charItems(
  state: FormatState,
  catalog: DocCatalog | null,
  open: 'main' | 'color',
  marks = false,
): { items: ToolItem[]; sub: ToolItem[] } {
  if (marks) return { items: (['bold', 'italic', 'strike'] as const).map((id) => flagItem(id, state)), sub: [] };
  const size = state.chars.size;
  const items: ToolItem[] = [
    flagItem('bold', state),
    flagItem('italic', state),
    flagItem('underline', state),
    { id: 'smaller', label: CHAR_TOOL_TEXT.smaller },
    { id: 'size', label: size === null ? CHAR_TOOL_TEXT.mixed : sizeText(size), disabled: true, readout: true },
    { id: 'larger', label: CHAR_TOOL_TEXT.larger },
    { id: 'color', label: CHAR_TOOL_TEXT.color, pressed: open === 'color' },
    { id: 'font', label: CHAR_TOOL_TEXT.font },
  ];
  if (open !== 'color') return { items, sub: [] };

  const now = state.chars.color?.toLowerCase() ?? null;
  const colors = colorSwatches(catalog);
  const swatch = (label: string, hex: string): ToolItem => ({
    id: SWATCH_PREFIX + hex,
    label,
    swatch: hex,
    pressed: now === hex,
  });
  const sub: ToolItem[] = [
    ...colors.base.map((c) => swatch(c.name, c.hex)),
    ...colors.doc.map((hex) => swatch(hex, hex)),
    { id: 'back', label: CHAR_TOOL_TEXT.back },
  ];
  return { items, sub };
}

/**
 * 항목을 눌렀을 때 할 일. 글자 모양이면 그 `CharProps`, 색 줄을 여닫거나 글꼴 목록을 여는 일이면 문자열.
 * 켜고 끄기는 범위 전체가 켜져 있을 때만 끄고(`true`), 아니면(꺼짐·섞임) 켠다.
 * 크기는 첫 글자 값에서 1pt 옮기고 끝값에서 멈춘다.
 */
export function pickTool(id: string, state: FormatState): CharProps | 'openColor' | 'closeColor' | 'openFont' {
  switch (id) {
    case 'bold':
    case 'italic':
    case 'underline':
    case 'strike':
      return { [id]: flagOf(id, state) !== true };
    case 'smaller':
      return { size: Math.max(SIZE_MIN_HU, state.charsFirst.size - SIZE_STEP_HU) };
    case 'larger':
      return { size: Math.min(SIZE_MAX_HU, state.charsFirst.size + SIZE_STEP_HU) };
    case 'color':
      return 'openColor';
    case 'back':
      return 'closeColor';
    case 'font':
      return 'openFont';
  }
  if (id.startsWith(SWATCH_PREFIX)) {
    const hex = id.slice(SWATCH_PREFIX.length);
    if (HEX.test(hex)) return { color: hex };
  }
  throw new Error(`알 수 없는 글자 도구: ${id}`);
}
