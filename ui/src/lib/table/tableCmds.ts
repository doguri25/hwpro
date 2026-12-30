// 표 명령의 내용: 명령 표(이름·인자 안내·무리)와 입력 막대 글·도구 항목을 `EditCmd`로 만드는 계산.
// 틀(걸러 내기·목록)은 chrome/commandList가 맡고, 화면 글귀는 `tableText`.
import {
  BORDER_WIDTHS_MM,
  CELL_PAD_MAX_HU,
  HU_PER_PX,
  ROW_HEIGHT_MAX_HU,
  SPLIT_MAX,
  TITLE_ROWS_MAX,
  TABLE_MAX_COLS,
  TABLE_MAX_ROWS,
  TABLE_SIDE_HU,
  type BorderKind,
  type BorderLine,
  type CellAlign,
  type CellPad,
  type CellRange,
  type CellSel,
  type EditCmd,
  type CaptionSet,
  type EqualAxis,
  type LineStyle,
  type TableCellBox,
  type TableItem,
  type TablePlacement,
  type TextPos,
} from '../protocol';
import { CAPTION_TEXT, captionSay, noCaption } from '../caption/caption';
import type { CommandItem } from '../chrome/commandList';
import { parseMm, toHu } from '../edit/pageSetup';
import { parseColor } from '../format/units';
import { rowHeights, type Grid } from './grid';
import { FILL_COLORS, TABLE_TEXT, announceText } from './tableText';

export type TableGroup = 'insert' | 'delete';

export interface TableCmdDef {
  /** 앞의 `/` 없는 이름. 빈칸이 있으면 앞 낱말이 명령, 뒤가 인자다(`칸 가운데`). */
  name: string;
  /** 인자 안내. 있으면 고르면 막대에 `/이름 `을 채운다(인자가 꼭 필요하지 않은 `/나누기`도 그렇다). */
  guide?: string;
  /** Alt+Insert(넣기)·Alt+Delete(지우기) 목록에 보이는 무리. */
  group?: TableGroup;
  /** 표의 모양을 적을 수 없는 문서(마크다운, ODT)에서도 된다. */
  plain?: boolean;
}

/** 명령 표(계획서 "입력 막대 명령" 순서 그대로). */
export const TABLE_COMMANDS: readonly TableCmdDef[] = [
  { name: '표', guide: '3x4', plain: true },
  { name: '줄위', group: 'insert', plain: true },
  { name: '줄아래', group: 'insert', plain: true },
  { name: '칸왼쪽', group: 'insert', plain: true },
  { name: '칸오른쪽', group: 'insert', plain: true },
  { name: '줄지우기', group: 'delete', plain: true },
  { name: '칸지우기', group: 'delete', plain: true },
  { name: '합치기' },
  { name: '나누기', guide: '2x1' },
  { name: '배경', guide: '노랑·#rrggbb·없음' },
  { name: '테두리', guide: '모두·바깥·없음·점선 0.5 빨강' },
  { name: '칸 위' },
  { name: '칸 가운데' },
  { name: '칸 아래' },
  { name: '칸 여백', guide: '3·왼쪽 3' },
  { name: '칸 너비 같게' },
  { name: '줄 높이', guide: '10' },
  { name: '줄 높이 같게' },
  { name: '제목 줄' },
  { name: '제목 줄 없음' },
  { name: '표 글자처럼' },
  { name: '표 자리 차지' },
  { name: '표 둘러싸기' },
  { name: '표 너비', guide: '120' },
  { name: '표 높이', guide: '60' },
  { name: '표 위로' },
  { name: '표 아래로' },
  { name: '표지우기', group: 'delete', plain: true },
];

const NAMES = new Set(TABLE_COMMANDS.map((c) => c.name.split(' ')[0]));
/** 인자까지 보고 표 명령인지 가린다. `/제목 2`는 마크다운의 문단 명령이고 `/제목 줄`만 표 명령이다. */
export const isTableCmd = (name: string, arg: string): boolean => (name === '제목' ? /^줄(?!\S)/.test(arg) : NAMES.has(name));

/** 목록 줄 번호표 앞머리(`tbl:줄위`). 모양 명령은 `cmd:`·`arg:`다. */
const ID_PREFIX = 'tbl:';

/** 세로줄의 가로 맞춤(마크다운). `none`은 정하지 않음이다. */
export type ColumnAlign = 'left' | 'center' | 'right' | 'none';

export type TableCmd =
  | { name: '표'; rows: number; cols: number }
  | { name: '표 놓기'; placement: TablePlacement }
  /** 표 전체의 너비나 높이(HU). */
  | { name: '표 크기'; side: 'width' | 'height'; size: number }
  /** 달고 고치기(null이면 없애기). */
  | { name: '캡션'; caption: CaptionSet | null }
  /** 앞 문단의 앞으로(`down`이면 뒤 문단의 뒤로). */
  | { name: '표 옮기기'; down: boolean }
  | { name: '줄위' | '줄아래' | '칸왼쪽' | '칸오른쪽' | '줄지우기' | '칸지우기' | '합치기' | '표지우기' }
  | { name: '나누기'; into: [number, number] | null }
  | { name: '배경'; color: string | null }
  | { name: '테두리'; border: BorderKind; line?: BorderLine }
  | { name: '칸'; align: CellAlign }
  | { name: '맞춤'; align: ColumnAlign }
  | { name: '칸 여백'; pad: CellPad }
  /** 고른 칸이 없으면 표 전체를 같게 나눈다. */
  | { name: '같게'; axis: EqualAxis }
  | { name: '줄 높이'; height: number }
  /** `rows`가 null이면 고른 줄까지, 고른 칸이 없으면 맨 위 줄 하나. */
  | { name: '제목 줄'; rows: number | null };

/** `3x4`·`3X4`·`3×4`(사이 공백 허용). */
function parseDims(arg: string): [number, number] | null {
  const m = /^(\d{1,6})\s*[xX×]\s*(\d{1,6})$/.exec(arg.trim());
  return m ? [Number(m[1]), Number(m[2])] : null;
}

const BORDER_BY_NAME: Record<string, BorderKind> = { 모두: 'all', 바깥: 'outside', 없음: 'none' };
const STYLE_BY_NAME: Record<string, LineStyle> = {
  실선: 'solid', 파선: 'dash', 점선: 'dot', 일점쇄선: 'dashDot', 이점쇄선: 'dashDotDot', 긴파선: 'longDash', 이중선: 'double', 삼중선: 'triple',
};

/** `점선 0.5 빨강`처럼 종류·굵기(mm)·색을 차례 없이 읽는다. 하나도 없으면 null이다. 다른 낱말은 `other`가 받으면 넘어가고, 아니면 `texts.arg`로 답한다. */
export function parseLine(arg: string, texts: { arg: string; width: string }, other: (word: string) => boolean = () => false): { line: BorderLine | null } | { error: string } {
  const line: BorderLine = { style: null, width: null, color: null };
  const words = arg.replace(/\s+(?=mm)/gi, '').replace(/(긴|일점|이점)\s+(?=파선|쇄선)/g, '$1').split(/\s+/);
  for (const word of words) {
    const mm = parseMm(word);
    const color = parseColor(word);
    if (other(word)) continue;
    if (Object.hasOwn(STYLE_BY_NAME, word) && line.style === null) line.style = STYLE_BY_NAME[word];
    else if (color !== null && line.color === null) line.color = color;
    else if (mm !== null && line.width === null) {
      line.width = BORDER_WIDTHS_MM.indexOf(mm);
      if (line.width < 0) return { error: texts.width };
    } else return { error: texts.arg };
  }
  return { line: line.style !== null || line.width !== null || line.color !== null ? line : null };
}

/** `바깥`, `점선 0.5 빨강`, `바깥 이중선`처럼 자리와 선을 차례 없이 읽는다. 자리가 없으면 모두다. */
function parseBorder(arg: string): TableCmd | { error: string } {
  let border: BorderKind | null = null;
  const read = parseLine(arg, { arg: TABLE_TEXT.borderArg, width: TABLE_TEXT.borderWidth }, (word) => {
    if (border !== null || !Object.hasOwn(BORDER_BY_NAME, word)) return false;
    border = BORDER_BY_NAME[word];
    return true;
  });
  if ('error' in read) return read;
  if (read.line === null) return { name: '테두리', border: border ?? 'all' };
  return border === 'none' ? { error: TABLE_TEXT.borderArg } : { name: '테두리', border: border ?? 'all', line: read.line };
}

const ALIGN_BY_NAME: Record<string, CellAlign> = { 위: 'top', 가운데: 'middle', 아래: 'bottom' };
type PadSide = keyof CellPad;
const PAD_ALL: readonly PadSide[] = ['left', 'right', 'top', 'bottom'];
const PAD_SIDES: Record<string, readonly PadSide[]> = {
  왼쪽: ['left'], 오른쪽: ['right'], 위: ['top'], 아래: ['bottom'], 양옆: ['left', 'right'], 좌우: ['left', 'right'], 위아래: ['top', 'bottom'],
};

/** `3`(네 변), `왼쪽 3`, `위아래 2 양옆 4`처럼 변과 밀리미터를 읽는다. 변 이름이 없는 수는 네 변이고 맨 앞에 한 번만 온다(뒤에 오면 앞에 적은 값을 덮는다). */
function parsePad(arg: string): TableCmd | { error: string } {
  const pad: CellPad = { left: null, right: null, top: null, bottom: null };
  let sides: readonly PadSide[] | null = null;
  let some = false;
  // `3 mm`의 단위는 수에 붙인다.
  for (const word of arg.replace(/\s+(?=mm)/gi, '').split(/\s+/)) {
    if (sides === null && Object.hasOwn(PAD_SIDES, word)) {
      sides = PAD_SIDES[word];
      continue;
    }
    const mm = parseMm(word);
    if (mm === null || (some && sides === null)) return { error: TABLE_TEXT.padArg };
    const hu = toHu(mm);
    if (hu > CELL_PAD_MAX_HU) return { error: TABLE_TEXT.padRange };
    for (const s of sides ?? PAD_ALL) pad[s] = hu;
    sides = null;
    some = true;
  }
  return some && sides === null ? { name: '칸 여백', pad } : { error: TABLE_TEXT.padArg };
}

const PLACEMENTS: readonly [RegExp, TablePlacement][] = [[/^글자처럼$/, 'inline'], [/^자리\s*차지$/, 'block'], [/^(?:둘러싸기|어울림)$/, 'wrap']];

/** `/표` 뒤의 놓는 법·크기·옮기기. 아니면 null(새 표의 크기로 읽는다). */
function parseSeat(arg: string): TableCmd | { error: string } | null {
  const place = PLACEMENTS.find(([re]) => re.test(arg));
  if (place) return { name: '표 놓기', placement: place[1] };
  if (arg === '위로' || arg === '아래로') return { name: '표 옮기기', down: arg === '아래로' };
  const m = /^(너비|높이)(?!\S)\s*([\s\S]*)$/.exec(arg);
  if (!m) return null;
  const mm = parseMm(m[2]);
  if (mm === null) return { error: TABLE_TEXT.sideArg };
  const size = toHu(mm);
  return size >= TABLE_SIDE_HU.min && size <= TABLE_SIDE_HU.max ? { name: '표 크기', side: m[1] === '너비' ? 'width' : 'height', size } : { error: TABLE_TEXT.sideRange };
}

const HEX = /^#[0-9a-fA-F]{6}$/;

/** 이름과 인자(앞뒤 공백 없음)로 표 명령을 읽는다. 표 명령이 아니면 null. */
export function parseTableCmdParts(name: string, arg: string): TableCmd | { error: string } | null {
  if (!isTableCmd(name, arg)) return null;
  switch (name) {
    case '표': {
      const seat = parseSeat(arg);
      if (seat) return seat;
      const d = parseDims(arg);
      if (!d) return { error: TABLE_TEXT.sizeArg };
      const [rows, cols] = d;
      if (rows < 1 || cols < 1 || rows > TABLE_MAX_ROWS || cols > TABLE_MAX_COLS) return { error: TABLE_TEXT.tableSize };
      return { name, rows, cols };
    }
    case '나누기': {
      if (arg === '') return { name, into: null };
      const d = parseDims(arg);
      if (!d || d[0] < 1 || d[1] < 1 || d[0] > SPLIT_MAX || d[1] > SPLIT_MAX) return { error: TABLE_TEXT.splitArg };
      return { name, into: d };
    }
    case '배경': {
      if (arg === '없음') return { name, color: null };
      const named = FILL_COLORS.find((c) => c.name === arg);
      if (named) return { name, color: named.hex };
      if (HEX.test(arg)) return { name, color: arg.toLowerCase() };
      return { error: TABLE_TEXT.colorArg };
    }
    case '테두리':
      return parseBorder(arg);
    case '칸': {
      const pad = /^여백\s*([\s\S]*)$/.exec(arg);
      if (pad) return parsePad(pad[1]);
      if (/^너비\s*같게$/.test(arg)) return { name: '같게', axis: 'width' };
      const align = ALIGN_BY_NAME[arg];
      return align ? { name, align } : { error: TABLE_TEXT.cellArg };
    }
    case '줄': {
      const m = /^높이\s*(\S[\s\S]*)$/.exec(arg);
      if (m?.[1] === '같게') return { name: '같게', axis: 'height' };
      const mm = m ? parseMm(m[1]) : null;
      if (mm === null) return { error: TABLE_TEXT.rowArg };
      return mm >= 1 && toHu(mm) <= ROW_HEIGHT_MAX_HU ? { name: '줄 높이', height: toHu(mm) } : { error: TABLE_TEXT.rowRange };
    }
    case '제목': {
      const n = arg.slice(1).trim();
      if (n === '' || n === '없음') return { name: '제목 줄', rows: n === '' ? null : 0 };
      return /^\d{1,3}$/.test(n) && Number(n) > 0 ? { name: '제목 줄', rows: Number(n) } : { error: TABLE_TEXT.titleArg };
    }
    default:
      return { name } as TableCmd;
  }
}

/** 막대 글(앞의 `/`는 있어도 없어도 된다)을 읽는다. 표 명령이 아니면 null. */
export function parseTableCmd(text: string): TableCmd | { error: string } | null {
  const t = text.trim().replace(/^\//, '').trim();
  const m = /^(\S*)\s*([\s\S]*)$/.exec(t);
  return parseTableCmdParts(m?.[1] ?? '', (m?.[2] ?? '').trim());
}

export interface TableCtx {
  /** 커서(없을 수 있다). */
  caret: TextPos | null;
  /** 칸 선택(없을 수 있다). 다른 표의 것이면 쓰지 않는다. */
  selection: CellSel | null;
  /** 커서를 품은 가장 안쪽 표. 표 밖이면 null(`/표`만 된다). */
  table: TableItem | null;
  /** 그 표의 쪽 조각들. 줄의 지금 높이를 여기서 잰다. */
  parts?: readonly TableItem[];
}

/** 커서가 든 칸. 칸 걸음의 마지막 `para`만 빼고 같은 칸이다. 표 칸 안이 아니면 null. */
export function cursorCell(table: TableItem, caret: TextPos | null): TableCellBox | null {
  if (!caret) return null;
  const a = caret.cell;
  return (
    table.cells.find((c) => {
      const b = c.start.cell;
      if (a.length !== b.length || a.length === 0) return false;
      if (c.start.section !== caret.section || c.start.para !== caret.para) return false;
      return a.every((s, i) => s.control === b[i].control && s.cell === b[i].cell && (i === a.length - 1 || s.para === b[i].para));
    }) ?? null
  );
}

/** 명령이 닿는 칸: 이 표의 칸 선택과 겹치는 칸, 선택이 없으면 커서가 든 칸. */
export function chosenCells(table: TableItem, selection: CellSel | null, caret: TextPos | null): TableCellBox[] {
  if (!selection) {
    const c = cursorCell(table, caret);
    return c ? [c] : [];
  }
  const r = selection.range;
  return table.cells.filter((c) => c.row <= r.bottom && c.row + c.rowSpan > r.top && c.col <= r.right && c.col + c.colSpan > r.left);
}

const sameRef = (a: CellSel['table'], b: CellSel['table']): boolean =>
  a.section === b.section &&
  a.para === b.para &&
  a.control === b.control &&
  a.cell.length === b.cell.length &&
  a.cell.every((s, i) => s.control === b.cell[i].control && s.cell === b.cell[i].cell && s.para === b.cell[i].para);

export type EditBuild = { cmd: EditCmd; say: string } | { error: string };

const cellRange = (c: TableCellBox): CellRange => ({ top: c.row, left: c.col, bottom: c.row + c.rowSpan - 1, right: c.col + c.colSpan - 1 });

export const wholeRange = (t: Grid): CellRange => ({ top: 0, left: 0, bottom: t.rows - 1, right: t.cols - 1 });
/** 이 쪽으로 나눌 칸이 둘 이상인가. */
export const severalIn = (r: CellRange, axis: EqualAxis): boolean => (axis === 'width' ? r.left < r.right : r.top < r.bottom);

/** 줄 높이를 바꾼 뒤 읽을 글. 낮출 때는 글 높이에서 멈출 수 있다고 알린다. */
export function rowSay(parts: readonly TableItem[], top: number, bottom: number, height: number): string {
  const lower = [...rowHeights(parts, parts[0]?.titleRows)].some(([row, h]) => row >= top && row <= bottom && height < h * HU_PER_PX - 1);
  return lower ? announceText.rowLowered : announceText.rowChanged;
}

/** 표 명령을 `EditCmd`로. 표 밖·칸 선택 없음 같은 막힘은 `{error}`(화면 글귀)다. */
export function toEdit(cmd: TableCmd, ctx: TableCtx): EditBuild {
  if (cmd.name === '표') {
    if (!ctx.caret) return { error: TABLE_TEXT.noCaret };
    return { cmd: { kind: 'TableCreate', at: ctx.caret, rows: cmd.rows, cols: cmd.cols }, say: announceText.created };
  }
  const table = ctx.table;
  if (!table) return { error: TABLE_TEXT.notInTable };
  const ref = table.at;
  const sel = ctx.selection && sameRef(ctx.selection.table, ref) ? ctx.selection.range : null;
  const cell = cursorCell(table, ctx.caret);
  // 칸 선택도 커서 칸도 없으면 어느 칸인지 모른다.
  const here: CellRange | null = sel ?? (cell ? cellRange(cell) : null);
  if (cmd.name === '표지우기') return { cmd: { kind: 'TableDelete', table: ref }, say: announceText.deleted };
  if (cmd.name === '표 놓기') return { cmd: { kind: 'TableSet', table: ref, dx: 0, dy: 0, placement: cmd.placement }, say: announceText.seated[cmd.placement] };
  if (cmd.name === '표 크기') return { cmd: { kind: 'TableSet', table: ref, dx: 0, dy: 0, [cmd.side]: cmd.size }, say: announceText.sized };
  if (cmd.name === '캡션') {
    const why = ref.cell.length > 0 ? CAPTION_TEXT.nested : noCaption(cmd.caption, table.caption);
    return why ? { error: why } : { cmd: { kind: 'TableCaption', table: ref, caption: cmd.caption }, say: captionSay(cmd.caption, table.caption) };
  }
  if (cmd.name === '표 옮기기') {
    if (ref.cell.length > 0) return { error: TABLE_TEXT.moveNested };
    if (!cmd.down && ref.para === 0) return { error: TABLE_TEXT.moveTop };
    return { cmd: { kind: 'TableMove', table: ref, para: ref.para + (cmd.down ? 1 : -1), after: cmd.down }, say: announceText.moved };
  }
  if (cmd.name === '제목 줄') {
    if (cmd.rows === null && sel && sel.top > 0) return { error: TABLE_TEXT.titleTop };
    const rows = cmd.rows ?? (sel ? sel.bottom + 1 : 1);
    if (rows === 0 && table.titleRows === 0) return { error: TABLE_TEXT.titleNone };
    if (rows > TITLE_ROWS_MAX || rows >= table.rows) return { error: TABLE_TEXT.titleRows };
    const say = rows === 0 ? announceText.titleCleared : table.splits ? announceText.titleSet : announceText.titleHidden;
    return { cmd: { kind: 'TableTitle', table: ref, rows }, say };
  }
  if (cmd.name === '같게') {
    const range = sel ?? wholeRange(table);
    if (!severalIn(range, cmd.axis)) return { error: TABLE_TEXT.equalOne };
    return { cmd: { kind: 'TableEqualize', table: ref, range, axis: cmd.axis }, say: announceText.equal[cmd.axis] };
  }
  if (!here) return { error: TABLE_TEXT.notInTable };
  switch (cmd.name) {
    case '줄위':
      return { cmd: { kind: 'TableInsertRow', table: ref, row: here.top, below: false }, say: announceText.rowInserted };
    case '줄아래':
      return { cmd: { kind: 'TableInsertRow', table: ref, row: here.bottom, below: true }, say: announceText.rowInserted };
    case '칸왼쪽':
      return { cmd: { kind: 'TableInsertCol', table: ref, col: here.left, right: false }, say: announceText.colInserted };
    case '칸오른쪽':
      return { cmd: { kind: 'TableInsertCol', table: ref, col: here.right, right: true }, say: announceText.colInserted };
    case '줄지우기': {
      if (table.rows === 1) return { error: TABLE_TEXT.oneRow };
      if (here.top <= 0 && here.bottom >= table.rows - 1) return { error: TABLE_TEXT.lastRow };
      return {
        cmd: { kind: 'TableDeleteRows', table: ref, top: here.top, bottom: here.bottom },
        say: announceText.rowsDeleted(here.bottom - here.top + 1),
      };
    }
    case '칸지우기': {
      if (table.cols === 1) return { error: TABLE_TEXT.oneCol };
      if (here.left <= 0 && here.right >= table.cols - 1) return { error: TABLE_TEXT.lastCol };
      return {
        cmd: { kind: 'TableDeleteCols', table: ref, left: here.left, right: here.right },
        say: announceText.colsDeleted(here.right - here.left + 1),
      };
    }
    case '합치기': {
      if (!sel) return { error: TABLE_TEXT.needSelection };
      const n = (sel.bottom - sel.top + 1) * (sel.right - sel.left + 1);
      return { cmd: { kind: 'TableMerge', table: ref, range: sel }, say: announceText.merged(n) };
    }
    case '나누기': {
      // 선택이 있으면 그 왼쪽 위 칸, 아니면 커서 칸.
      const at = { row: here.top, col: here.left };
      if (cmd.into === null) {
        const box = table.cells.find((c) => c.row === at.row && c.col === at.col);
        if (!box || (box.rowSpan === 1 && box.colSpan === 1)) return { error: TABLE_TEXT.notMerged };
      }
      return { cmd: { kind: 'TableSplit', table: ref, at, into: cmd.into }, say: announceText.split };
    }
    case '배경':
      return { cmd: { kind: 'TableFill', table: ref, range: here, color: cmd.color }, say: announceText.fillChanged };
    case '테두리':
      return {
        cmd: { kind: 'TableBorder', table: ref, range: here, border: cmd.border, ...(cmd.line && { line: cmd.line }) },
        say: announceText.borderChanged,
      };
    case '칸':
      return { cmd: { kind: 'TableAlign', table: ref, range: here, align: cmd.align }, say: announceText.aligned[cmd.align] };
    case '맞춤': {
      // 핵심부가 그 세로줄의 모든 칸에 준다.
      const at = (col: number) => table.cells.find((c) => c.row === here.top && c.col === col)?.start;
      const [start, end] = [at(here.left), at(here.right)];
      if (!start || !end) return { error: TABLE_TEXT.lost };
      const align = cmd.align === 'none' ? 'justify' : cmd.align;
      return { cmd: { kind: 'FormatParas', start, end, props: { align } }, say: announceText.lined[cmd.align] };
    }
    case '줄 높이':
      return { cmd: { kind: 'TableRowHeight', table: ref, top: here.top, bottom: here.bottom, height: cmd.height }, say: rowSay(ctx.parts ?? [table], here.top, here.bottom, cmd.height) };
    case '칸 여백':
      return { cmd: { kind: 'TablePad', table: ref, range: here, pad: cmd.pad }, say: announceText.padChanged };
  }
}

/**
 * 목록에서 고른 줄이 할 일. 인자 안내가 없는 명령은 `run`, 있는 명령은 막대에 `/이름 `을 채우라는 `fill`이다.
 * 표 명령 줄이 아니면 null.
 */
export function pickTableItem(item: CommandItem): { run: { name: string; arg: string } } | { fill: string } | null {
  if (!item.id.startsWith(ID_PREFIX)) return null;
  const name = item.id.slice(ID_PREFIX.length);
  const def = TABLE_COMMANDS.find((d) => d.name === name);
  if (!def) return null;
  if (def.guide !== undefined) return { fill: `/${name} ` };
  const [head, ...arg] = name.split(' ');
  return { run: { name: head, arg: arg.join(' ') } };
}

export const tableItemId = (name: string): string => ID_PREFIX + name;
