// 표 도구의 내용: 항목과 그 항목이 뜻하는 일(틀은 chrome/ContextTool).
import type { ToolItem } from '../chrome/contextTool';
import type { CellSel, TableItem, TextPos } from '../protocol';
import { cursorCell, parseTableCmdParts, type TableCmd } from './tableCmds';
import { FILL_COLORS, TABLE_TEXT } from './tableText';

export const TABLE_TOOL_TEXT = {
  rowBelow: '줄 넣기',
  colRight: '칸 넣기',
  delRows: '줄 지우기',
  delCols: '칸 지우기',
  fill: '배경',
  border: '테두리',
  merge: '합치기',
  split: '나누기',
  none: '없음',
  back: '돌아가기',
  allLines: '모든 선',
  outsideLines: '바깥 선',
  noLines: '선 없음',
} as const;

export interface TableToolCtx {
  /** 도구가 다룰 표(커서를 품은 가장 안쪽 표나 칸 선택의 표). */
  table: TableItem;
  /** 이 표의 칸 선택. 있으면 선택 도구, 없으면 커서 도구. */
  selection: CellSel | null;
  caret: TextPos | null;
  /** 둘째 줄을 연 쪽. */
  open: 'main' | 'fill' | 'border';
}

const FILL_PREFIX = 'fill:';
const BORDER_PREFIX = 'border:';

/**
 * 표 도구의 항목. `open`이 'fill'·'border'면 둘째 줄이 `sub`에 담긴다.
 * 잠긴 표는 자물쇠 한 줄뿐이다.
 */
export function tableTools(ctx: TableToolCtx): { items: ToolItem[]; sub: ToolItem[] } {
  const { table, selection, caret, open } = ctx;
  if (table.locked) {
    return { items: [{ id: 'locked', label: TABLE_TEXT.locked, disabled: true, readout: true }], sub: [] };
  }
  const fill: ToolItem = { id: 'fill', label: TABLE_TOOL_TEXT.fill, pressed: open === 'fill' };
  const border: ToolItem = { id: 'border', label: TABLE_TOOL_TEXT.border, pressed: open === 'border' };
  const delRows: ToolItem = { id: 'delRows', label: TABLE_TOOL_TEXT.delRows, danger: true };
  const delCols: ToolItem = { id: 'delCols', label: TABLE_TOOL_TEXT.delCols, danger: true };
  let items: ToolItem[];
  if (selection) {
    const r = selection.range;
    const oneCell = r.top === r.bottom && r.left === r.right;
    items = [{ id: 'merge', label: TABLE_TOOL_TEXT.merge, disabled: oneCell }, fill, border, delRows, delCols];
  } else {
    items = [{ id: 'rowBelow', label: TABLE_TOOL_TEXT.rowBelow }, { id: 'colRight', label: TABLE_TOOL_TEXT.colRight }, delRows, delCols, fill];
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
      back,
    ];
    return { items, sub };
  }
  return { items, sub: [] };
}

/** 항목을 눌렀을 때 할 일. 표 명령이면 그 `TableCmd`(`toEdit`로 이어진다), 둘째 줄을 여닫는 일이면 문자열. */
export function pickTableTool(id: string): TableCmd | 'openFill' | 'openBorder' | 'back' {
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
    case 'fill': return 'openFill';
    case 'border': return 'openBorder';
    case 'back': return 'back';
  }
  if (id.startsWith(FILL_PREFIX)) {
    const v = id.slice(FILL_PREFIX.length);
    return cmd('배경', v === 'none' ? '없음' : v);
  }
  if (id.startsWith(BORDER_PREFIX)) {
    const v = id.slice(BORDER_PREFIX.length);
    return cmd('테두리', v === 'all' ? '모두' : v === 'outside' ? '바깥' : v === 'none' ? '없음' : '');
  }
  throw new Error(`알 수 없는 표 도구: ${id}`);
}
