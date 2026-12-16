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
  smaller: '작게',
  larger: '크게',
  color: '색',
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

const SWATCH_PREFIX = 'swatch:';
const HEX = /^#[0-9a-f]{6}$/;

/** 크기(HU, 1/100pt)를 `12pt`·`10.5pt`로. */
function sizeText(hu: number): string {
  return `${Number((hu / 100).toFixed(2))}pt`;
}

type Flag = 'bold' | 'italic' | 'underline';

function flagItem(id: Flag, state: FormatState): ToolItem {
  const v = state.chars[id];
  return v === null
    ? { id, label: CHAR_TOOL_TEXT[id], pressed: false, mixed: true }
    : { id, label: CHAR_TOOL_TEXT[id], pressed: v };
}

/**
 * 글자 도구의 항목. `open`이 'color'면 둘째 줄(견본 + 돌아가기)이 `sub`에 담긴다.
 * 크기는 눌러지지 않는 꺼진 항목이다(지금 크기만 보여 준다. 섞이면 `여러 값`).
 */
export function charItems(
  state: FormatState,
  catalog: DocCatalog | null,
  open: 'main' | 'color',
): { items: ToolItem[]; sub: ToolItem[] } {
  const size = state.chars.size;
  const items: ToolItem[] = [
    flagItem('bold', state),
    flagItem('italic', state),
    flagItem('underline', state),
    { id: 'smaller', label: CHAR_TOOL_TEXT.smaller },
    { id: 'size', label: size === null ? CHAR_TOOL_TEXT.mixed : sizeText(size), disabled: true },
    { id: 'larger', label: CHAR_TOOL_TEXT.larger },
    { id: 'color', label: CHAR_TOOL_TEXT.color, pressed: open === 'color' },
  ];
  if (open !== 'color') return { items, sub: [] };

  const now = state.chars.color?.toLowerCase() ?? null;
  const seen = new Set<string>(BASE_COLORS.map((c) => c.hex));
  const docColors: string[] = [];
  for (const raw of catalog?.colors ?? []) {
    const hex = raw.toLowerCase();
    if (!HEX.test(hex) || seen.has(hex)) continue;
    seen.add(hex);
    docColors.push(hex);
    if (docColors.length === DOC_COLORS_MAX) break;
  }
  const swatch = (label: string, hex: string): ToolItem => ({
    id: SWATCH_PREFIX + hex,
    label,
    swatch: hex,
    pressed: now === hex,
  });
  const sub: ToolItem[] = [
    ...BASE_COLORS.map((c) => swatch(c.name, c.hex)),
    ...docColors.map((hex) => swatch(hex, hex)),
    { id: 'back', label: CHAR_TOOL_TEXT.back },
  ];
  return { items, sub };
}

/**
 * 항목을 눌렀을 때 할 일. 글자 모양이면 그 `CharProps`, 색 줄을 여닫는 일이면 문자열.
 * 켜고 끄기는 범위 전체가 켜져 있을 때만 끄고(`true`), 아니면(꺼짐·섞임) 켠다.
 * 크기는 첫 글자 값에서 1pt 옮기고 끝값에서 멈춘다.
 */
export function pickTool(id: string, state: FormatState): CharProps | 'openColor' | 'closeColor' {
  switch (id) {
    case 'bold':
    case 'italic':
    case 'underline':
      return { [id]: state.chars[id] !== true };
    case 'smaller':
      return { size: Math.max(SIZE_MIN_HU, state.charsFirst.size - SIZE_STEP_HU) };
    case 'larger':
      return { size: Math.min(SIZE_MAX_HU, state.charsFirst.size + SIZE_STEP_HU) };
    case 'color':
      return 'openColor';
    case 'back':
      return 'closeColor';
  }
  if (id.startsWith(SWATCH_PREFIX)) {
    const hex = id.slice(SWATCH_PREFIX.length);
    if (HEX.test(hex)) return { color: hex };
  }
  throw new Error(`알 수 없는 글자 도구: ${id}`);
}
