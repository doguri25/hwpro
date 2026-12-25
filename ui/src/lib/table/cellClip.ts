// 표 칸의 복사·붙여넣기(순수 함수): 칸 글 ↔ 엑셀이 쓰는 글(탭·줄바꿈), 다른 프로그램에 줄 표(HTML), 붙일 글이 칸 묶음인지,
// 어느 칸에 무엇을 넣을지와 그 명령. 클립보드의 HTML은 표의 칸 글을 읽는 데만 쓰고(htmlGrid) 문서나 화면에 넣지 않는다.
import { copyOf, normalizeNewlines, type Copied } from '../edit/clipboard';
import { nextPara, textToCmds } from '../edit/textCmds';
import type { CellRange, EditCmd, TableCellBox, TextPos } from '../protocol';
import { cellAt, expand, type Grid } from './grid';
import { htmlTable } from './htmlGrid';
import { TABLE_TEXT } from './tableText';

/** 칸 글의 줄(바깥)과 칸(안). */
export type Block = string[][];

/** 복사하는 칸 하나. */
export interface CopiedCell {
  row: number;
  col: number;
  rowSpan: number;
  colSpan: number;
  text: string;
}

// ---- 글(TSV) ----

const quoted = (s: string): string => (/[\t\n"]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);

/** 마지막 줄이 빈칸 하나뿐이면 줄바꿈을 하나 더 적는다: 읽는 쪽은 끝의 줄바꿈 하나를 뺀다. */
export function toTsv(rows: Block): string {
  const s = rows.map((r) => r.map(quoted).join('\t')).join('\n');
  return s.endsWith('\n') ? `${s}\n` : s;
}

/** 고른 범위의 칸 글을 네모난 격자로. 합친 칸은 왼쪽 위 자리에만 글이 있고 나머지는 빈칸이다. */
export function toBlock(range: CellRange, cells: CopiedCell[]): Block {
  const rows: Block = [];
  for (let r = range.top; r <= range.bottom; r++) rows.push(new Array<string>(range.right - range.left + 1).fill(''));
  for (const c of cells) if (rows[c.row - range.top]?.[c.col - range.left] !== undefined) rows[c.row - range.top][c.col - range.left] = c.text;
  return rows;
}

/**
 * 큰따옴표로 시작하는 칸(`at`은 여는 따옴표). 감싼 칸이 아니면 null: 닫는 따옴표가 없거나 그 뒤에 다른 글이 오거나, 감쌀 까닭
 * (탭·줄바꿈·큰따옴표)이 안에 없다. 그런 글은 따옴표까지 글자 그대로다.
 */
function unquote(s: string, at: number): { text: string; end: number } | null {
  let i = at + 1;
  for (;;) {
    const q = s.indexOf('"', i);
    if (q < 0) return null;
    if (s[q + 1] === '"') {
      i = q + 2;
      continue;
    }
    if (q + 1 < s.length && s[q + 1] !== '\t' && s[q + 1] !== '\n') return null;
    const inner = s.slice(at + 1, q);
    return /[\t\n"]/.test(inner) ? { text: inner.replace(/""/g, '"'), end: q + 1 } : null;
  }
}

/** 탭·줄바꿈 글을 칸으로. 끝의 빈 줄 하나는 뺀다(엑셀은 끝에 줄바꿈을 붙인다). 줄마다 칸 수가 다를 수 있다. */
export function parseTsv(text: string): Block {
  const s = normalizeNewlines(text);
  const rows: Block = [[]];
  let i = 0;
  for (;;) {
    const q = s[i] === '"' ? unquote(s, i) : null;
    let end = q?.end ?? i;
    if (!q) while (end < s.length && s[end] !== '\t' && s[end] !== '\n') end++;
    rows[rows.length - 1].push(q ? q.text : s.slice(i, end));
    if (end >= s.length) break;
    if (s[end] === '\n') {
      if (end + 1 === s.length) break;
      rows.push([]);
    }
    i = end + 1;
  }
  return rows;
}

// ---- 표(HTML) ----

const ESCAPES: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;', '\u00a0': '&nbsp;' };
/** 이스케이프한 한 줄. HTML이 접는 빈칸(앞뒤, 이어진 것)과 탭은 접히지 않는 빈칸으로 적는다. */
const escapeHtml = (s: string): string =>
  s.replace(/\t/g, '    ').replace(/^ | (?= )| $/g, '\u00a0').replace(/[&<>"'\u00a0]/g, (c) => ESCAPES[c]);

/** 고른 칸들을 표로. 칸 안 줄바꿈은 엑셀이 칸을 나누지 않는 꼴로 적는다. */
export function toHtml(range: CellRange, cells: CopiedCell[]): string {
  const trs: string[] = [];
  for (let r = range.top; r <= range.bottom; r++) {
    const tds = cells
      .filter((c) => c.row === r)
      .sort((a, b) => a.col - b.col)
      .map((c) => {
        const span = (c.rowSpan > 1 ? ` rowspan="${c.rowSpan}"` : '') + (c.colSpan > 1 ? ` colspan="${c.colSpan}"` : '');
        return `<td${span}>${c.text.split('\n').map(escapeHtml).join('<br style="mso-data-placement:same-cell">')}</td>`;
      });
    trs.push(`<tr>${tds.join('')}</tr>`);
  }
  return `<table><tbody>${trs.join('')}</tbody></table>`;
}

// ---- 붙일 글 ----

/** 문서에 넣을 수 없는 글자(탭·줄바꿈이 아닌 제어 글자)를 뺀다. 워드의 줄 바꿈(U+000B)은 줄바꿈이다. */
export const clean = (s: string): string => s.replace(/\u000b/g, '\n').replace(/[\u0000-\u0008\u000c-\u001f\u007f-\u009f]/g, '');

/** 견주려고 빈칸과 제어 글자를 뺀 글(HTML은 빈칸을 접고 줄바꿈을 태그로 적는다). */
const bare = (s: string): string => s.replace(/[\s\u0000-\u001f\u007f-\u009f]/g, '');

const lineCount = (s: string): number => clean(s).split('\n').length;

/**
 * 글로 읽은 칸들이 HTML 표의 격자와 같은가(줄 끝의 빈칸은 글에 없을 수 있다). 표가 br로 줄을 나눴는데 글의 줄이 모자라면 글이
 * 줄바꿈을 잃은 것이다(리브레오피스는 빈칸으로 바꾼다). br이 없으면 글의 줄을 믿는다: 파이어폭스는 style을 싣지 않아, 글 안에 서는
 * div를 격자가 줄로 잘못 나눌 수 있다.
 */
const fits = (rows: Block, grid: Block, broken: boolean): boolean =>
  rows.length === grid.length &&
  rows.every((r, i) =>
    Array.from({ length: Math.max(r.length, grid[i].length) }).every((_, k) => {
      const [a, b] = [r[k] ?? '', grid[i][k] ?? ''];
      return bare(a) === bare(b) && (!broken || lineCount(a) >= lineCount(b));
    }),
  );

/** 빈칸이거나 목록 표시뿐인 첫 칸: `1.` `(가)` `iv)` `1.2.` `①` `•`. 표시 없는 숫자나 낱말은 아니다. */
const MARK = /^(?:|\(?(?:\d{1,3}(?:[.-]\d{1,3})*|[가-힣ㄱ-ㅎa-zA-Z]|[ivxlcdm]+|[IVXLCDM]+)[.)]|[\u2460-\u24ff\u2776-\u2793\u3200-\u321e\u3260-\u327b]|[-–—*•·‧∙●○◦■□▪▫◆◇▶▷►▸➢✓✔※o\uf000-\uf0ff])$/;

/**
 * 클립보드에서 읽은 것. `block`은 칸 묶음(줄마다 칸 수를 맞춘 것), 묶음이 아니면 null이고 `text`를 글로 붙인다.
 *
 * HTML이 있으면 그것이 표 하나뿐일 때만 묶음이다. 글이 그 표의 격자와 같으면 글을 쓰고(빈칸과 탭이 그대로다), 어긋나면 격자를
 * 믿는다. HTML이 없으면 모든 줄의 칸 수가 같고 둘 이상일 때 묶음이다. 다만 첫 칸이 모두 비었거나 목록 표시뿐이면 들여쓴 문장이나
 * 번호 목록이다(칸 여럿을 골랐으면 `textBlock`이 다시 본다). 이 앱이 쓴 글이면(`copyOf`) 무엇을 복사했는지로 정하고, 칸이면 복사한 글을 쓴다.
 */
export function readClip(data: { text: string; html: string }, last: Copied | null): { text: string; block: Block | null } {
  const raw = normalizeNewlines(data.text);
  const text = clean(raw);
  const none = { text, block: null };
  if (text === '') return none;
  const shape = (rows: Block) => {
    const cols = rows.reduce((n, r) => Math.max(n, r.length), 0);
    if (rows.length === 1 && cols === 1) return { text: clean(rows[0][0]), block: null };
    return { text, block: rows.map((r) => [...r.map(clean), ...new Array<string>(cols - r.length).fill('')]) };
  };
  const mine = copyOf(raw, [last]);
  const source = mine?.cells ? mine.text : raw;
  if (data.html !== '') {
    const table = htmlTable(data.html);
    const rows = parseTsv(source);
    // 구글 시트는 칸이 하나면 표가 아니라 span을 주고, 글은 칸처럼 감싼다.
    if (!table) return /\sdata-sheets-/.test(data.html) && rows.length === 1 && rows[0].length === 1 ? shape(rows) : none;
    // 칸 하나: 첫 값이 그 칸의 글이면 나머지는 합친 칸이 덮은 자리(탭과 줄바꿈)다. 아니면 감싸지 않은 여러 줄 글이다.
    if (table.single) return bare(rows[0][0]) === bare(table.grid?.[0]?.[0] ?? '') ? shape([[rows[0][0]]]) : { text: text.replace(/\n$/, ''), block: null };
    if (!table.grid || fits(rows, table.grid, table.broken)) return shape(rows);
    return table.nested ? none : shape(table.grid);
  }
  // 여느 글(대부분)은 나눠 보지 않는다.
  if (mine ? !mine.cells : !raw.includes('\t')) return none;
  const rows = parseTsv(source);
  if (mine) return shape(rows);
  return rows[0].length > 1 && rows.every((r) => r.length === rows[0].length) && !rows.every((r) => MARK.test(r[0].trim())) ? shape(rows) : none;
}

// ---- 칸에 나눠 넣기 ----

/** 칸 하나에 넣을 글. */
export interface Fill {
  box: Pick<TableCellBox, 'row' | 'col' | 'start' | 'end'>;
  text: string;
}

export interface FillPlan {
  fills: Fill[];
  /** 채운 범위(표 안으로 자르고 합친 칸만큼 넓힌 것). 붙인 뒤 이 칸들을 고른다. */
  range: CellRange;
  /** 표 밖이라 넣지 못한 값의 수(빈 값은 세지 않는다). */
  outside: number;
  /** 합친 칸의 왼쪽 위가 아닌 자리라 넣지 못한 값의 수. */
  covered: number;
  /** 아직 모르는 칸의 수(부르는 쪽이 표를 더 읽어야 한다). */
  missing: number;
}

/** 범위가 칸 하나인가(합친 칸이라도). */
function oneCell(grid: Grid, r: CellRange): boolean {
  const c = cellAt(grid, r.top, r.left);
  return !!c && r.bottom < c.row + c.rowSpan && r.right < c.col + c.colSpan;
}

/**
 * 묶음으로 보지 않은 글(HTML도 없고 이 앱의 것도 아니다)을 고른 칸에 넣을 묶음. 고른 칸이 여럿이고 그 줄·칸 수가 글의 것으로
 * 나누어떨어지면 첫 열이 비었거나 목록 표시뿐이어도 나눈다. 아니면 칸마다 그 글이다.
 *
 * `bare`면 HTML이 있었는지도 모른다(오른쪽 단추 메뉴는 글만 읽는다). 그때는 세로 한 열도 줄 수가 맞으면 줄마다 한 칸이다(엑셀의 한
 * 열). 엑셀이 붙이는 끝 줄바꿈 하나는 떼고, 감싼 칸 하나면 따옴표를 벗긴다. 끝 줄바꿈이 없으면 큰따옴표로 묶은 여느 글이다.
 */
export function textBlock(text: string, grid: Grid, at: CellRange, bare: boolean): Block {
  const rows = parseTsv(text);
  const cols = rows[0].length;
  if (bare && text.endsWith('\n') && rows.length === 1 && cols === 1) return rows;
  const even = !oneCell(grid, at) && (at.bottom - at.top + 1) % rows.length === 0 && (at.right - at.left + 1) % cols === 0 && rows.every((r) => r.length === cols);
  if (even && (cols > 1 || (bare && rows.length > 1 && at.left === at.right))) return rows;
  return [[bare ? text.replace(/\n$/, '') : text]];
}

/** 묶음이 덮을 범위(표 밖까지 갈 수 있다). 고른 범위가 묶음의 정수배면 그 범위 전부, 아니면 왼쪽 위부터 묶음 크기다. */
export function fillRange(grid: Grid, target: CellRange, block: Block): CellRange {
  const [h, w] = [block.length, block[0].length];
  const single = oneCell(grid, target);
  const [th, tw] = [target.bottom - target.top + 1, target.right - target.left + 1];
  if (!single && th % h === 0 && tw % w === 0) return target;
  return { top: target.top, left: target.left, bottom: target.top + h - 1, right: target.left + w - 1 };
}

export function planFill(grid: Grid, target: CellRange, block: Block): FillPlan {
  const all = fillRange(grid, target, block);
  const [h, w] = [block.length, block[0].length];
  const plan: FillPlan = { fills: [], range: target, outside: 0, covered: 0, missing: 0 };
  const at = new Map<string, TableCellBox>();
  for (const c of grid.cells)
    for (let r = c.row; r < c.row + c.rowSpan; r++) for (let k = c.col; k < c.col + c.colSpan; k++) at.set(`${r}:${k}`, c);
  for (let r = all.top; r <= all.bottom; r++)
    for (let c = all.left; c <= all.right; c++) {
      const text = block[(r - all.top) % h][(c - all.left) % w];
      const box = at.get(`${r}:${c}`);
      if (r >= grid.rows || c >= grid.cols) plan.outside += text === '' ? 0 : 1;
      else if (!box) plan.missing++;
      else if (box.row === r && box.col === c) plan.fills.push({ box, text });
      // 한 칸짜리 글은 그 칸에 이미 들어갔다.
      else if (text !== '' && h * w > 1) plan.covered++;
    }
  plan.range = expand(grid, { ...all, bottom: Math.min(all.bottom, grid.rows - 1), right: Math.min(all.right, grid.cols - 1) });
  return plan;
}

export const sameSpot = (a: TextPos, b: TextPos) => a.para === b.para && a.offset === b.offset && JSON.stringify(a.cell) === JSON.stringify(b.cell);

/** 글이 달라지는 칸만. 끝자리가 새 글과 맞는 칸만 지금 글을 묻는다(`texts`). 같은 칸을 지우고 다시 넣으면 모양이 사라진다. */
export async function changedOnly(fills: Fill[], texts: (boxes: Fill['box'][]) => Promise<string[]>): Promise<Fill[]> {
  const last = (p: TextPos) => p.cell[p.cell.length - 1]?.para ?? 0;
  const near = fills.filter(({ box, text }) => {
    const lines = clean(text).split('\n');
    return last(box.end) - last(box.start) === lines.length - 1 && box.end.offset === Array.from(lines[lines.length - 1]).length;
  });
  const now = await texts(near.map((f) => f.box));
  const same = new Set(near.filter((f, i) => clean(f.text) === now[i]));
  return fills.filter((f) => !same.has(f));
}

/**
 * 칸마다 있던 글을 지우고 새 글을 넣는 명령(한 묶음, 되돌리기 한 번). 지운 자리에 넣는 글은 그 칸 첫 글자의 모양을 잇는다.
 * 마지막의 빈 넣기는 커서를 첫 칸 글의 끝에 둔다(여러 쪽에 걸쳐 넣어도 보던 자리가 옮겨 가지 않게).
 */
export function fillCmds(fills: Fill[]): EditCmd[] {
  const out: EditCmd[] = [];
  for (const { box, text } of fills) {
    if (!sameSpot(box.start, box.end)) out.push({ kind: 'DeleteRange', from: box.start, to: box.end });
    out.push(...textToCmds(box.start, clean(text)));
  }
  if (out.length === 0) return out;
  const lines = clean(fills[0].text).split('\n');
  let at = fills[0].box.start;
  for (let i = 1; i < lines.length; i++) at = nextPara(at);
  out.push({ kind: 'InsertText', at: { ...at, offset: at.offset + Array.from(lines[lines.length - 1]).length }, text: '' });
  return out;
}

/** 넣지 못한 칸을 한 줄로. 없으면 null. */
export function fillNotice(n: { outside: number; covered: number; locked: number; kept: number }): string | null {
  const parts = [
    n.outside > 0 ? TABLE_TEXT.pasteOutside(n.outside) : '',
    n.locked > 0 ? TABLE_TEXT.pasteLocked(n.locked) : '',
    n.kept > 0 ? TABLE_TEXT.pasteKept(n.kept) : '',
    n.covered > 0 ? TABLE_TEXT.pasteCovered(n.covered) : '',
  ].filter((s) => s !== '');
  return parts.length > 0 ? TABLE_TEXT.pasteSkipped(parts.join(', ')) : null;
}
