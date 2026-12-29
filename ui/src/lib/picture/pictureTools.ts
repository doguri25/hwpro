// 그림과 글상자 도구의 내용: 항목과 그 항목이 뜻하는 일.
import type { LineStyle, PicItem, Placement } from '../protocol';
import type { ToolItem } from '../chrome/contextTool';
import { FILL_COLORS } from '../table/tableText';
import type { BoxChange } from './boxLook';
import { BOX_LOOK_TEXT, TOOL_ITEM_TEXT } from './pictureText';

/** 둘째 줄을 연 쪽(`main`은 없음). 글상자에만 있다. */
export type BoxRow = 'main' | 'line' | 'fill';

const LINE_PREFIX = 'line:';
const FILL_PREFIX = 'fill:';
const LINES = ['solid', 'dash', 'dot', 'double'] as const satisfies readonly LineStyle[];

/** `open`이 'main'이 아니면 둘째 줄이 `sub`에 담긴다. 글상자에는 원래 크기가 없고, 선과 배경이 있다. */
export function pictureTools(item: PicItem, open: BoxRow = 'main'): { items: ToolItem[]; sub: ToolItem[] } {
  const own: ToolItem[] = item.box
    ? [
        { id: 'line', label: BOX_LOOK_TEXT.line, pressed: open === 'line' },
        { id: 'fill', label: BOX_LOOK_TEXT.fill, pressed: open === 'fill' },
      ]
    : [{ id: 'natural', label: TOOL_ITEM_TEXT.natural, disabled: item.natural === null }];
  const items: ToolItem[] = [
    { id: 'inline', label: TOOL_ITEM_TEXT.inline, pressed: item.placement === 'inline' },
    { id: 'wrap', label: TOOL_ITEM_TEXT.wrap, pressed: item.placement === 'wrap' },
    { id: 'front', label: TOOL_ITEM_TEXT.front, pressed: item.placement === 'front' },
    ...own,
    { id: 'remove', label: TOOL_ITEM_TEXT.remove, danger: true },
  ];
  const { look } = item;
  const back: ToolItem = { id: 'back', label: BOX_LOOK_TEXT.back };
  if (item.box && open === 'line') {
    const sub: ToolItem[] = [
      ...LINES.map((s): ToolItem => ({ id: LINE_PREFIX + s, label: BOX_LOOK_TEXT[s], pressed: look?.line?.style === s })),
      { id: `${LINE_PREFIX}none`, label: BOX_LOOK_TEXT.none, pressed: look?.line === null },
      { id: 'lineMore', label: BOX_LOOK_TEXT.lineMore },
      back,
    ];
    return { items, sub };
  }
  if (item.box && open === 'fill') {
    const sub: ToolItem[] = [
      ...FILL_COLORS.map((c): ToolItem => ({ id: FILL_PREFIX + c.hex, label: c.name, swatch: c.hex, pressed: look?.fill === c.hex })),
      { id: `${FILL_PREFIX}none`, label: BOX_LOOK_TEXT.none, pressed: look?.fill === null && !look.fancy },
      { id: 'fillMore', label: BOX_LOOK_TEXT.fillMore },
      back,
    ];
    return { items, sub };
  }
  return { items, sub: [] };
}

const PLACEMENTS: Placement[] = ['inline', 'wrap', 'front'];

/** 항목을 눌렀을 때 할 일. `open`은 둘째 줄을 여닫고, `bar`는 값을 적도록 입력 막대에 채울 글이다. */
export type PictureAct = { placement: Placement } | { natural: true } | { remove: true } | { open: BoxRow } | { bar: string } | { look: BoxChange };

export function pictureAction(id: string): PictureAct {
  const p = PLACEMENTS.find((x) => x === id);
  if (p) return { placement: p };
  if (id === 'natural') return { natural: true };
  if (id === 'remove') return { remove: true };
  if (id === 'line' || id === 'fill') return { open: id };
  if (id === 'back') return { open: 'main' };
  if (id === 'lineMore') return { bar: '/글상자 선 ' };
  if (id === 'fillMore') return { bar: '/글상자 배경 ' };
  if (id === `${LINE_PREFIX}none`) return { look: { edge: { line: null } } };
  const style = LINES.find((s) => id === LINE_PREFIX + s);
  if (style) return { look: { edge: { line: { style, width: null, color: null } } } };
  if (id === `${FILL_PREFIX}none`) return { look: { fill: { color: null } } };
  const fill = FILL_COLORS.find((c) => id === FILL_PREFIX + c.hex);
  if (fill) return { look: { fill: { color: fill.hex } } };
  throw new Error(`알 수 없는 그림 도구: ${id}`);
}
