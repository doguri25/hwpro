// 그림과 글상자 도구의 내용: 항목과 그 항목이 뜻하는 일.
import { captionTools, pickCaption } from '../caption/caption';
import type { CaptionSet, LineStyle, PicCrop, PicFlip, PicItem, Placement } from '../protocol';
import type { ToolItem } from '../chrome/contextTool';
import { FILL_COLORS } from '../table/tableText';
import type { BoxChange } from './boxLook';
import type { PicReach } from './pictureSession.svelte';
import { BOX_LOOK_TEXT, SHAPE_TEXT, TOOL_ITEM_TEXT } from './pictureText';
import { isCropped, noCrop, WHOLE } from './shape';

/** 둘째 줄을 연 쪽(`main`은 없음). 글상자에는 선과 배경, 그림에는 자르기와 돌리기·뒤집기가 있다. */
export type ToolRow = 'main' | 'line' | 'fill' | 'crop' | 'turn' | 'caption';

const LINE_PREFIX = 'line:';
const FILL_PREFIX = 'fill:';
const LINES = ['solid', 'dash', 'dot', 'double'] as const satisfies readonly LineStyle[];

/** `open`이 'main'이 아니면 둘째 줄이 `sub`에 담긴다. 글상자에는 원래 크기와 자르기, 돌리기가 없고, 선과 배경이 있다. */
/** `reach`가 'drop'이면 지우기만, 'size'면 원래 크기와 지우기만 있다. */
export function pictureTools(item: PicItem, open: ToolRow = 'main', reach: PicReach = 'all'): { items: ToolItem[]; sub: ToolItem[] } {
  const remove: ToolItem = { id: 'remove', label: TOOL_ITEM_TEXT.remove, danger: true };
  const natural: ToolItem = { id: 'natural', label: TOOL_ITEM_TEXT.natural, disabled: item.natural === null };
  if (reach !== 'all') return { items: reach === 'size' ? [natural, remove] : [remove], sub: [] };
  const own: ToolItem[] = item.box
    ? [
        { id: 'line', label: BOX_LOOK_TEXT.line, pressed: open === 'line' },
        { id: 'fill', label: BOX_LOOK_TEXT.fill, pressed: open === 'fill' },
      ]
    : [
        natural,
        { id: 'crop', label: TOOL_ITEM_TEXT.crop, pressed: open === 'crop', disabled: noCrop(item) !== null },
        { id: 'turn', label: TOOL_ITEM_TEXT.turn, pressed: open === 'turn', disabled: !item.shape },
        ...(item.inBox ? [] : [{ id: 'caption', label: TOOL_ITEM_TEXT.caption, pressed: open === 'caption' }]),
      ];
  // 글상자 안의 그림은 늘 글자처럼 놓인다.
  const seats: ToolItem[] = [
    { id: 'inline', label: TOOL_ITEM_TEXT.inline, pressed: item.placement === 'inline' },
    { id: 'wrap', label: TOOL_ITEM_TEXT.wrap, pressed: item.placement === 'wrap' },
    { id: 'front', label: TOOL_ITEM_TEXT.front, pressed: item.placement === 'front' },
  ];
  const items: ToolItem[] = [...(item.inBox ? [] : seats), ...own, remove];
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
  if (!item.box && open === 'crop') {
    return { items, sub: [{ id: 'cropDone', label: SHAPE_TEXT.cropDone }, { id: 'cropNone', label: SHAPE_TEXT.cropNone, disabled: !isCropped(item) }] };
  }
  if (!item.box && open === 'turn') {
    const sub: ToolItem[] = [
      { id: 'turnLeft', label: SHAPE_TEXT.left },
      { id: 'turnRight', label: SHAPE_TEXT.right },
      { id: 'upright', label: SHAPE_TEXT.upright, disabled: !item.shape?.angle },
      { id: 'flipHorz', label: SHAPE_TEXT.flipHorz },
      { id: 'flipVert', label: SHAPE_TEXT.flipVert },
      { id: 'turnMore', label: SHAPE_TEXT.turnMore },
      { id: 'back', label: SHAPE_TEXT.back },
    ];
    return { items, sub };
  }
  if (!item.box && open === 'caption') return { items, sub: captionTools(item.caption) };
  return { items, sub: [] };
}

const PLACEMENTS: Placement[] = ['inline', 'wrap', 'front'];

/** 항목을 눌렀을 때 할 일. `open`은 둘째 줄을 여닫고, `bar`는 값을 적도록 입력 막대에 채울 글이다. */
export type PictureAct = { placement: Placement } | { natural: true } | { remove: true } | { open: ToolRow } | { bar: string } | { look: BoxChange } | { crop: PicCrop } | { turn: number } | { upright: true } | { flip: keyof PicFlip } | { write: true } | { caption: CaptionSet | null };

export function pictureAction(id: string): PictureAct {
  const p = PLACEMENTS.find((x) => x === id);
  if (p) return { placement: p };
  if (id === 'natural') return { natural: true };
  if (id === 'remove') return { remove: true };
  if (id === 'line' || id === 'fill' || id === 'crop' || id === 'turn' || id === 'caption') return { open: id };
  if (id === 'back' || id === 'cropDone') return { open: 'main' };
  if (id === 'cropNone') return { crop: WHOLE };
  if (id === 'turnLeft') return { turn: 270 };
  if (id === 'turnRight') return { turn: 90 };
  if (id === 'upright') return { upright: true };
  if (id === 'flipHorz') return { flip: 'horz' };
  if (id === 'flipVert') return { flip: 'vert' };
  if (id === 'turnMore') return { bar: `/${SHAPE_TEXT.turnName} ` };
  if (id === 'lineMore') return { bar: '/글상자 선 ' };
  if (id === 'fillMore') return { bar: '/글상자 배경 ' };
  const caption = pickCaption(id);
  if (caption) return caption;
  if (id === `${LINE_PREFIX}none`) return { look: { edge: { line: null } } };
  const style = LINES.find((s) => id === LINE_PREFIX + s);
  if (style) return { look: { edge: { line: { style, width: null, color: null } } } };
  if (id === `${FILL_PREFIX}none`) return { look: { fill: { color: null } } };
  const fill = FILL_COLORS.find((c) => id === FILL_PREFIX + c.hex);
  if (fill) return { look: { fill: { color: fill.hex } } };
  throw new Error(`알 수 없는 그림 도구: ${id}`);
}
