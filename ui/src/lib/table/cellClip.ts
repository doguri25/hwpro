// 표 칸의 복사·붙여넣기(순수 함수): 칸 글 ↔ 엑셀이 쓰는 글(탭·줄바꿈), 다른 프로그램에 줄 표(HTML), 붙일 글이 칸 묶음인지,
// 어느 칸에 무엇을 넣을지와 그 명령. 클립보드의 HTML은 표가 있는지 보는 데만 쓰고 문서나 화면에 넣지 않는다.
import { normalizeNewlines } from '../edit/clipboard';
import { nextPara, textToCmds } from '../edit/textCmds';
import type { CellRange, EditCmd, TableCellBox, TextPos } from '../protocol';
import { cellAt, expand, type Grid } from './grid';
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

export function toTsv(rows: Block): string {
  return rows.map((r) => r.map(quoted).join('\t')).join('\n');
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

const ESCAPES: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
const escapeHtml = (s: string): string => s.replace(/[&<>"']/g, (c) => ESCAPES[c]);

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

/** HTML이 표 하나뿐인가(표 밖에 글이 없다). 표의 줄 수와 한 줄의 가장 많은 칸 수. 아니면 null. */
function onlyTable(html: string): { rows: number; cols: number } | null {
  if (!/<table/i.test(html)) return null;
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const table = doc.querySelector('table');
  if (!table) return null;
  const outside = (n: Node): boolean => {
    for (let c = n.firstChild; c; c = c.nextSibling) {
      if (c instanceof Element || c.nodeType === Node.ELEMENT_NODE) {
        if (['TABLE', 'STYLE', 'SCRIPT', 'TITLE', 'TEMPLATE'].includes((c as Element).tagName)) continue;
        if (outside(c)) return true;
      } else if (c.nodeType === Node.TEXT_NODE && /\S/.test(c.nodeValue ?? '')) return true;
    }
    return false;
  };
  if (outside(doc.body)) return null;
  const rows = Array.from(table.rows);
  return { rows: rows.length, cols: rows.reduce((n, r) => Math.max(n, r.cells.length), 0) };
}

// ---- 붙일 글 ----

/** 이 앱이 마지막으로 클립보드에 쓴 글과, 그것이 칸이었는지. */
export interface LastCopy {
  text: string;
  cells: boolean;
}

/**
 * 클립보드에서 읽은 것. `block`은 칸 묶음(줄마다 칸 수를 맞춘 것), 묶음이 아니면 null이고 `text`를 글로 붙인다.
 *
 * 묶음: HTML이 표뿐이고 글에 탭이 있거나 줄이 여럿이다(탭이 없으면 표의 줄 수와 맞아야 한다: 한 칸에 글을 앉힌 웹 쪽은 글이다),
 * 또는 모든 줄의 칸 수가 같고 둘 이상이다. HTML이 없고 이 앱이 쓴 글 그대로면 무엇을 복사했는지로 정한다.
 */
export function readClip(data: { text: string; html: string }, last: LastCopy | null): { text: string; block: Block | null } {
  const text = normalizeNewlines(data.text);
  const none = { text, block: null };
  if (text === '') return none;
  const mine = data.html === '' && last?.text === text ? last : null;
  if (mine && !mine.cells) return none;
  const table = mine ? null : onlyTable(data.html);
  // 여느 글(대부분)은 나눠 보지 않는다.
  if (!mine && !table && !text.includes('\t')) return none;
  const rows = parseTsv(text);
  const cols = rows.reduce((n, r) => Math.max(n, r.length), 0);
  const cells = !!mine || (!!table && (cols > 1 || (table.cols <= 1 && table.rows === rows.length)));
  if (cells && rows.length === 1 && cols === 1) return { text: rows[0][0], block: null };
  if (!cells && (cols < 2 || rows.some((r) => r.length !== cols))) return none;
  return { text, block: rows.map((r) => [...r, ...new Array<string>(cols - r.length).fill('')]) };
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

/** 묶음이 덮을 범위(표 밖까지 갈 수 있다). 고른 범위가 묶음의 정수배면 그 범위 전부, 아니면 왼쪽 위부터 묶음 크기다. */
export function fillRange(grid: Grid, target: CellRange, block: Block): CellRange {
  const [h, w] = [block.length, block[0].length];
  const first = cellAt(grid, target.top, target.left);
  const single = !!first && target.bottom < first.row + first.rowSpan && target.right < first.col + first.colSpan;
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

const sameSpot = (a: TextPos, b: TextPos) => a.para === b.para && a.offset === b.offset && JSON.stringify(a.cell) === JSON.stringify(b.cell);

/** 문서에 넣을 수 없는 글자(탭·줄바꿈이 아닌 제어 글자)를 뺀다. */
const clean = (s: string): string => s.replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, '');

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
export function fillNotice(n: { outside: number; covered: number; locked: number }): string | null {
  const parts = [
    n.outside > 0 ? TABLE_TEXT.pasteOutside(n.outside) : '',
    n.locked > 0 ? TABLE_TEXT.pasteLocked(n.locked) : '',
    n.covered > 0 ? TABLE_TEXT.pasteCovered(n.covered) : '',
  ].filter((s) => s !== '');
  return parts.length > 0 ? TABLE_TEXT.pasteSkipped(parts.join(', ')) : null;
}
