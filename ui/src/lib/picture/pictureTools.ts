// 그림 도구의 내용: 다섯 항목과 그 항목이 뜻하는 일.
import type { PicItem, Placement } from '../protocol';
import type { ToolItem } from '../chrome/contextTool';

export function pictureTools(item: PicItem): ToolItem[] {
  return [
    { id: 'inline', label: '글자처럼', pressed: item.placement === 'inline' },
    { id: 'wrap', label: '둘러싸기', pressed: item.placement === 'wrap' },
    { id: 'front', label: '글 위에', pressed: item.placement === 'front' },
    { id: 'natural', label: '원래 크기', disabled: item.natural === null },
    { id: 'remove', label: '지우기', danger: true },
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
