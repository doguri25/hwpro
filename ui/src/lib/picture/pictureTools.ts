// 그림 도구의 내용: 다섯 항목과 그 항목이 뜻하는 일.
import type { PicItem, Placement } from '../protocol';
import type { ToolItem } from '../chrome/contextTool';
import { TOOL_ITEM_TEXT } from './pictureText';

/** 글상자에는 원래 크기가 없다. */
export function pictureTools(item: PicItem): ToolItem[] {
  const natural: ToolItem[] = item.box ? [] : [{ id: 'natural', label: TOOL_ITEM_TEXT.natural, disabled: item.natural === null }];
  return [
    { id: 'inline', label: TOOL_ITEM_TEXT.inline, pressed: item.placement === 'inline' },
    { id: 'wrap', label: TOOL_ITEM_TEXT.wrap, pressed: item.placement === 'wrap' },
    { id: 'front', label: TOOL_ITEM_TEXT.front, pressed: item.placement === 'front' },
    ...natural,
    { id: 'remove', label: TOOL_ITEM_TEXT.remove, danger: true },
  ];
}

const PLACEMENTS: Placement[] = ['inline', 'wrap', 'front'];

export function pictureAction(id: string): { placement: Placement } | { natural: true } | { remove: true } {
  const p = PLACEMENTS.find((x) => x === id);
  if (p) return { placement: p };
  if (id === 'natural') return { natural: true };
  if (id === 'remove') return { remove: true };
  throw new Error(`알 수 없는 그림 도구: ${id}`);
}
