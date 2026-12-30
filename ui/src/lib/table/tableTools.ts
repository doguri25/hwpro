// 표 도구의 내용: 항목과 그 항목이 뜻하는 일(틀은 chrome/ContextTool).
import { CAPTION_TEXT, captionTools, pickCaption } from '../caption/caption';
import type { ToolItem } from '../chrome/contextTool';
import type { CellAlign, CellSel, TableItem, TablePlacement, TextPos } from '../protocol';
import { chosenCells, cursorCell, parseTableCmdParts, severalIn, wholeRange, type ColumnAlign, type TableCmd } from './tableCmds';
import { FILL_COLORS, TABLE_TEXT } from './tableText';

export const TABLE_TOOL_TEXT = {
  rowBelow: '줄 넣기',
  colRight: '칸 넣기',
  delRows: '줄 지우기',
  delCols: '칸 지우기',
  fill: '배경',
  border: '테두리',
  look: '칸 모양',
  lines: '맞춤',
  left: '왼쪽',
  center: '가운데',
  right: '오른쪽',
  drop: '표 지우기',
  merge: '합치기',
  split: '나누기',
  none: '없음',
  back: '돌아가기',
  allLines: '모든 선',
  outsideLines: '바깥 선',
  noLines: '선 없음',
  lineKind: '종류·굵기·색',
  top: '위',
  middle: '가운데',
  bottom: '아래',
  pad: '여백',
  title: '제목 줄',
  equalWidth: '너비 같게',
  equalHeight: '높이 같게',
  seat: '배치',
  inline: '글자처럼',
  block: '자리 차지',
  wrap: '둘러싸기',
  size: '너비',
} as const;

/** 둘째 줄을 연 쪽(`main`은 없음). */
export type ToolRow = 'main' | 'fill' | 'border' | 'look' | 'seat' | 'lines' | 'caption';

export interface TableToolCtx {
  /** 도구가 다룰 표(커서를 품은 가장 안쪽 표나 칸 선택의 표). */
  table: TableItem;
  /** 이 표의 칸 선택. 있으면 선택 도구, 없으면 커서 도구. */
  selection: CellSel | null;
  caret: TextPos | null;
  open: ToolRow;
  /** 모양을 적을 수 없는 문서(마크다운, ODT): 줄과 칸만 보이고, 되면 세로줄 맞춤과 표 지우기를 더한다. */
  plain?: { lines: boolean; drop: boolean };
}

const FILL_PREFIX = 'fill:';
const BORDER_PREFIX = 'border:';
const ALIGN_PREFIX = 'align:';
const SEAT_PREFIX = 'seat:';
const LINES_PREFIX = 'lines:';
const LINES: readonly ColumnAlign[] = ['left', 'center', 'right', 'none'];
const SEATS: readonly TablePlacement[] = ['inline', 'block', 'wrap'];
const ALIGNS: readonly CellAlign[] = ['top', 'middle', 'bottom'];

/**
 * 표 도구의 항목. `open`이 'main'이 아니면 둘째 줄이 `sub`에 담긴다.
 * 잠긴 표는 자물쇠 한 줄뿐이다.
 */
export function tableTools(ctx: TableToolCtx): { items: ToolItem[]; sub: ToolItem[] } {
  const { table, selection, caret, open } = ctx;
  if (table.locked) {
    return { items: [{ id: 'locked', label: TABLE_TEXT.locked, disabled: true, readout: true }], sub: [] };
  }
  const fill: ToolItem = { id: 'fill', label: TABLE_TOOL_TEXT.fill, pressed: open === 'fill' };
  const border: ToolItem = { id: 'border', label: TABLE_TOOL_TEXT.border, pressed: open === 'border' };
  const look: ToolItem = { id: 'look', label: TABLE_TOOL_TEXT.look, pressed: open === 'look' };
  const delRows: ToolItem = { id: 'delRows', label: TABLE_TOOL_TEXT.delRows, danger: true };
  const delCols: ToolItem = { id: 'delCols', label: TABLE_TOOL_TEXT.delCols, danger: true };
  if (ctx.plain) return plainTools(ctx, ctx.plain, [delRows, delCols]);
  let items: ToolItem[];
  if (selection) {
    const r = selection.range;
    const oneCell = r.top === r.bottom && r.left === r.right;
    items = [{ id: 'merge', label: TABLE_TOOL_TEXT.merge, disabled: oneCell }, fill, border, look, delRows, delCols];
  } else {
    items = [{ id: 'rowBelow', label: TABLE_TOOL_TEXT.rowBelow }, { id: 'colRight', label: TABLE_TOOL_TEXT.colRight }, delRows, delCols, fill, look];
    if (!table.inBox) items.push({ id: 'seat', label: TABLE_TOOL_TEXT.seat, pressed: open === 'seat' });
    // 칸 안의 표에는 달 수 없다.
    if (table.depth === 0) items.push({ id: 'caption', label: CAPTION_TEXT.name, pressed: open === 'caption' });
    const cell = cursorCell(table, caret);
    if (cell && (cell.rowSpan > 1 || cell.colSpan > 1)) items.push({ id: 'split', label: TABLE_TOOL_TEXT.split });
  }
  const back: ToolItem = { id: 'back', label: TABLE_TOOL_TEXT.back };
  if (open === 'fill') {
    const sub: ToolItem[] = [
      ...FILL_COLORS.map((c): ToolItem => ({ id: FILL_PREFIX + c.hex, label: c.name, swatch: c.hex })),
      { id: FILL_PREFIX + 'none', label: TABLE_TOOL_TEXT.none },
      back,
    ];
    return { items, sub };
  }
  if (open === 'border') {
    const sub: ToolItem[] = [
      { id: BORDER_PREFIX + 'all', label: TABLE_TOOL_TEXT.allLines },
      { id: BORDER_PREFIX + 'outside', label: TABLE_TOOL_TEXT.outsideLines },
      { id: BORDER_PREFIX + 'none', label: TABLE_TOOL_TEXT.noLines },
      { id: 'lineKind', label: TABLE_TOOL_TEXT.lineKind },
      back,
    ];
    return { items, sub };
  }
  if (open === 'seat') {
    const sub: ToolItem[] = [
      ...SEATS.map((p): ToolItem => ({ id: SEAT_PREFIX + p, label: TABLE_TOOL_TEXT[p], pressed: table.placement === p })),
      { id: 'side', label: TABLE_TOOL_TEXT.size },
      back,
    ];
    return { items, sub };
  }
  if (open === 'caption' && !selection) return { items, sub: captionTools(table.caption) };
  if (open === 'look') {
    const cells = chosenCells(table, selection, caret);
    const range = selection?.range ?? wholeRange(table);
    const sub: ToolItem[] = [
      ...ALIGNS.map((a): ToolItem => ({ id: ALIGN_PREFIX + a, label: TABLE_TOOL_TEXT[a], pressed: cells.length > 0 && cells.every((c) => c.align === a) })),
      { id: 'pad', label: TABLE_TOOL_TEXT.pad },
      ...(table.inBox ? [] : [{ id: table.titleRows > 0 ? 'title:off' : 'title:on', label: TABLE_TOOL_TEXT.title, pressed: table.titleRows > 0 }]),
      { id: 'equal:width', label: TABLE_TOOL_TEXT.equalWidth, disabled: !severalIn(range, 'width') },
      { id: 'equal:height', label: TABLE_TOOL_TEXT.equalHeight, disabled: !severalIn(range, 'height') },
      back,
    ];
    return { items, sub };
  }
  return { items, sub: [] };
}

/** 모양을 적을 수 없는 문서의 표 도구. */
function plainTools({ selection, open }: TableToolCtx, can: { lines: boolean; drop: boolean }, dels: ToolItem[]): { items: ToolItem[]; sub: ToolItem[] } {
  const lines: ToolItem[] = can.lines ? [{ id: 'lines', label: TABLE_TOOL_TEXT.lines, pressed: open === 'lines' }] : [];
  const adds: ToolItem[] = selection ? [] : [{ id: 'rowBelow', label: TABLE_TOOL_TEXT.rowBelow }, { id: 'colRight', label: TABLE_TOOL_TEXT.colRight }];
  const items = [...adds, ...dels, ...lines, ...(selection || !can.drop ? [] : [{ id: 'drop', label: TABLE_TOOL_TEXT.drop, danger: true }])];
  const sub = LINES.map((a): ToolItem => ({ id: LINES_PREFIX + a, label: TABLE_TOOL_TEXT[a] }));
  return { items, sub: open === 'lines' && can.lines ? [...sub, { id: 'back', label: TABLE_TOOL_TEXT.back }] : [] };
}

/**
 * 항목을 눌렀을 때 할 일. 표 명령이면 그 `TableCmd`(`toEdit`로 이어진다), 둘째 줄을 여닫는 일이면 `{open}`(이미 연 줄이면 닫는다),
 * 값을 적어야 하는 일이면 입력 막대에 채울 글 `{bar}`다.
 */
export function pickTableTool(id: string): TableCmd | { open: ToolRow } | { bar: string } | { write: true } {
  const cmd = (name: string, arg: string): TableCmd => {
    const c = parseTableCmdParts(name, arg);
    if (c === null || 'error' in c) throw new Error(`알 수 없는 표 도구: ${id}`);
    return c;
  };
  switch (id) {
    case 'rowBelow': return cmd('줄아래', '');
    case 'colRight': return cmd('칸오른쪽', '');
    case 'delRows': return cmd('줄지우기', '');
    case 'delCols': return cmd('칸지우기', '');
    case 'merge': return cmd('합치기', '');
    case 'split': return cmd('나누기', '');
    case 'fill':
    case 'border':
    case 'look':
    case 'lines':
    case 'caption':
    case 'seat': return { open: id };
    case 'drop': return cmd('표지우기', '');
    case 'back': return { open: 'main' };
    case 'title:on': return cmd('제목', '줄');
    case 'title:off': return cmd('제목', '줄 없음');
    case 'equal:width': return cmd('칸', '너비 같게');
    case 'equal:height': return cmd('줄', '높이 같게');
    case 'pad': return { bar: '/칸 여백 ' };
    case 'side': return { bar: '/표 너비 ' };
    case 'lineKind': return { bar: '/테두리 ' };
  }
  const caption = pickCaption(id);
  if (caption) return 'write' in caption ? caption : { name: '캡션', caption: caption.caption };
  if (id.startsWith(FILL_PREFIX)) {
    const v = id.slice(FILL_PREFIX.length);
    return cmd('배경', v === 'none' ? '없음' : v);
  }
  if (id.startsWith(BORDER_PREFIX)) {
    const v = id.slice(BORDER_PREFIX.length);
    return cmd('테두리', v === 'all' ? '모두' : v === 'outside' ? '바깥' : v === 'none' ? '없음' : '');
  }
  const lines = LINES.find((a) => id === LINES_PREFIX + a);
  if (lines) return { name: '맞춤', align: lines };
  const seat = SEATS.find((p) => id === SEAT_PREFIX + p);
  if (seat) return cmd('표', TABLE_TOOL_TEXT[seat]);
  const align = ALIGNS.find((a) => id === ALIGN_PREFIX + a);
  if (align) return cmd('칸', TABLE_TOOL_TEXT[align]);
  throw new Error(`알 수 없는 표 도구: ${id}`);
}
