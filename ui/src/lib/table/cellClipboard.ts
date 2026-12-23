// 표 칸의 복사·잘라내기·붙여넣기를 편집 세션의 줄에 잇는다(편집면이 부른다). 무엇을 어느 칸에 넣을지는 cellClip이 정한다.
// 클립보드 글은 어디에도 남기지 않는다(마지막으로 복사한 글만 메모리에 두어, 다시 붙일 때 칸이었는지 가린다).
import { BackendError } from '../backend';
import { writeSelection } from '../edit/clipboard';
import type { EditorSession } from '../edit/editor.svelte';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { keysFor } from '../keys';
import { PICTURES_PAGES_MAX, TABLES_PAGES_MAX } from '../protocol';
import type { Backend, CellRange, CellSel, DocId, EditCmd, EditResult, TableItem, TableRef, TextPos } from '../protocol';
import { changedOnly, columnBlock, fillCmds, fillNotice, planFill, readClip, sameSpot, toBlock, toHtml, toTsv, type Block, type Fill, type LastCopy } from './cellClip';
import { cellAt, expand, joinGrid, rangeOf, type Grid } from './grid';
import { clearCellsCmds, sameSel, type TableHost } from './tableRoutes';
import { sameTableRef } from './tableSession.svelte';
import { TABLE_TEXT, tableErrorText } from './tableText';

/** 한 번에 넣을 수 있는 칸 수. 핵심부에는 묶음 한도가 없지만 칸 수의 제곱으로 느려져 화면이 멈춘 듯 보인다. */
export const FILL_MAX = 1000;
/** 한 번에 넣을 수 있는 글(글자 수). 핵심부가 선택 글을 주는 한도와 같다. */
export const FILL_TEXT_MAX = 1 << 20;
/** 새 표의 크기 한도(핵심부 `TABLE_MAX_ROWS`·`TABLE_MAX_COLS`). */
const TABLE_ROWS_MAX = 200;
const TABLE_COLS_MAX = 20;
/** 고른 칸의 글을 미리 읽는 때(고르기가 멈춘 뒤 ms)와 가장 많은 칸 수. 넘으면 복사할 때 읽는다. */
const PRIME_MS = 80;
const PRIME_MAX = 400;
/** 칸 글을 한꺼번에 묻는 수. */
const TEXTS_AT_ONCE = 16;

/** `list`를 `n`개씩 차례로 묻고 답을 이어 준다. */
async function inParts<T, R>(list: T[], n: number, ask: (some: T[]) => Promise<R[]>): Promise<R[]> {
  const out: R[] = [];
  for (let i = 0; i < list.length; i += n) out.push(...(await ask(list.slice(i, i + n))));
  return out;
}

/** 이 앱이 마지막으로 클립보드에 쓴 것(탭·문서가 달라도 하나다). */
let last: LastCopy | null = null;

/** 글이나 칸을 클립보드에 쓸 때 알린다. */
export function noteCopy(text: string, cells: boolean): void {
  last = { text, cells };
}

/** 읽어 둔 칸들. `rev`는 읽을 때의 문서 수정 번호. */
interface Read {
  sel: CellSel;
  rev: number;
  grid: Grid;
  text: string;
  html: string;
  /** 지우지 않을 칸의 번호(안에 표나 그림이 들었다). */
  kept: Set<number>;
}

/** 표 하나에서 아는 것. `items`는 읽은 쪽들의 표 모두, `pages`는 그 쪽들. */
interface Known {
  grid: Grid;
  locked: boolean;
  items: TableItem[];
  pages: Set<number>;
}

type Box = Fill['box'];
type Sent = { result: EditResult | null; error: BackendError | null };
type Send = (cmds: EditCmd[]) => Promise<Sent>;
const NOT_SENT: Sent = { result: null, error: null };

/**
 * 줄의 제 차례를 붙든 채 도는 일. `send`는 묶음을 보내고 그 답을 준다: 묻고 고치기를 거듭해도 뒤에 온 글쇠는 모두 끝난
 * 뒤에 돈다. 일이 돌려준 함수는 맨 끝에 불리고, 거기서 넣은 의도도 뒤에 온 것보다 앞선다. 세션이 내려가도(탭 바꾸기) 끝까지 한다.
 */
function holdTurn(ed: EditorSession, work: (send: Send) => Promise<(() => void) | void>): void {
  let wake = () => {};
  let ask: { cmds: EditCmd[]; done: (s: Sent) => void } | null = null;
  let end: (() => void) | void;
  let working = false;
  /** 줄이 버려졌다(문서가 닫혔다): 더 보낼 수 없다. */
  let lost = false;
  const turn = (start: () => void): void => {
    let [begun, acted] = [false, false];
    void ed
      .inTurn(
        () => {
          begun = true;
          const woken = new Promise<void>((r) => (wake = r));
          start();
          return woken;
        },
        () => {
          acted = true;
          const a = ask;
          ask = null;
          if (!a) return end?.();
          const sent = ed.tryBatch(a.cmds);
          turn(() => void sent.then(a.done));
        },
        true,
      )
      .then(() => {
        if (acted) return;
        lost = true;
        if (!begun && working) start();
        ask?.done(NOT_SENT);
      });
  };
  const send: Send = (cmds) =>
    lost
      ? Promise.resolve(NOT_SENT)
      : new Promise((done) => {
          ask = { cmds, done };
          wake();
        });
  turn(() => {
    working = true;
    void work(send)
      .then((f) => void (end = f))
      .finally(() => wake());
  });
}

const pagesFrom = (lo: number, hi: number): number[] => Array.from({ length: hi - lo + 1 }, (_, i) => lo + i);

const lastStep = (p: TextPos) => p.cell[p.cell.length - 1];
const cellNo = (b: Box): number => lastStep(b.start).cell;

/** 두 자리가 같은 칸 안인가(칸 안의 문단은 가리지 않는다). */
const sameCell = (a: TextPos, b: TextPos): boolean =>
  sameSpot({ ...a, offset: 0, cell: [...a.cell.slice(0, -1), { ...lastStep(a), para: 0 }] }, { ...b, offset: 0, cell: [...b.cell.slice(0, -1), { ...lastStep(b), para: 0 }] });

const covered = (g: Grid, r: CellRange): boolean => {
  for (let row = r.top; row <= r.bottom; row++) for (let col = r.left; col <= r.right; col++) if (!cellAt(g, row, col)) return false;
  return true;
};

export class CellClipboard {
  private read: Read | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** 글쇠나 종이를 누른 횟수: 붙이는 동안 바뀌었으면 붙인 칸을 고르지 않는다. */
  private touched = 0;
  /** 그 가운데 종이를 누른 횟수. */
  private pressed = 0;
  /** 표의 칸에 붙인 횟수(고친 것이 없어도 센다). */
  private filled = 0;

  constructor(
    private readonly host: TableHost,
    private readonly backend: Backend,
    private readonly docId: DocId,
  ) {}

  /** 알린다. 내려간 뒤에는(탭을 바꿨다) 말하지 않는다. */
  private say(msg: string): void {
    if (!this.host.editor.left) this.host.say(msg);
  }

  private rejected(e: BackendError): void {
    if (!this.host.editor.left) this.host.rejected(e);
  }

  // ---- 표 읽기 ----

  private itemsOn(pages: number[]): Promise<TableItem[]> {
    return inParts(pages, TABLES_PAGES_MAX, async (some) => (await this.backend.tables(this.docId, some)).pages.flatMap((p) => p.tables));
  }

  /**
   * 표 하나를 `want`가 정한 칸까지 읽는다. 표 세션이 최신이고 그 칸을 다 알면 그것을 쓰고, 아니면 아는 쪽부터 앞뒤로 넓혀
   * 묻는다(긴 표는 화면 밖 쪽의 칸을 표 세션이 모른다). 못 찾으면 null.
   */
  private async know(ref: TableRef, want: (g: Grid) => CellRange): Promise<Known | null> {
    const { tables, editor: ed } = this.host;
    const near = tables.byRef(ref);
    // 내려간 세션의 수정 번호는 멈춰 있다: 표 세션이 최신인지 알 수 없다.
    const fresh = !ed.left && tables.revision === ed.revision;
    let items = fresh ? [...tables.items.values()].flat() : [];
    let pages = fresh ? [...tables.items.keys()] : [];
    const parts = () => items.filter((t) => sameTableRef(t.at, ref));
    const enough = () => {
      const g = joinGrid(parts());
      return !!g && covered(g, want(g));
    };
    if (!enough()) {
      const seen = near.length > 0 ? near.map((t) => t.page) : [ed.spot.caret?.rect?.page ?? 0];
      let lo = Math.max(0, Math.min(...seen) - 1);
      let hi = Math.max(...seen) + 1;
      items = await this.itemsOn((pages = pagesFrom(lo, hi)));
      // 표는 잇닿은 쪽에 놓이므로 그 표가 없는 쪽에 닿으면 그 방향은 끝이다.
      let [up, down] = [lo > 0, true];
      while (parts().length > 0 && !enough() && (up || down)) {
        const next = [
          ...(up ? pagesFrom(Math.max(0, lo - TABLES_PAGES_MAX), lo - 1) : []),
          ...(down ? pagesFrom(hi + 1, hi + TABLES_PAGES_MAX) : []),
        ];
        const more = await this.itemsOn(next);
        const has = (from: number, to: number) => more.some((t) => t.page >= from && t.page <= to && sameTableRef(t.at, ref));
        items = [...items, ...more];
        pages = [...pages, ...next];
        if (up) up = has(lo - TABLES_PAGES_MAX, lo - 1) && lo > TABLES_PAGES_MAX;
        if (down) down = has(hi + 1, hi + TABLES_PAGES_MAX);
        lo = Math.max(0, lo - TABLES_PAGES_MAX);
        hi += TABLES_PAGES_MAX;
      }
    }
    const grid = joinGrid(parts());
    return grid && { grid, locked: parts()[0].locked, items, pages: new Set(pages) };
  }

  /**
   * `boxes` 가운데 글을 지우면 다른 것도 사라지는 칸의 번호: 안에 표가 든 칸과 글 가운데에 그림이 든 칸. 핵심부의 범위 지우기는
   * 사이에 놓인 표와 그림을 함께 지우고 맨 앞과 맨 끝의 것만 지킨다.
   */
  private async holders(ref: TableRef, known: Known, boxes: Box[]): Promise<Set<number>> {
    const cells = new Map(boxes.map((b) => [cellNo(b), b]));
    const on = known.items.filter((t) => sameTableRef(t.at, ref) && t.cells.some((c) => cells.has(cellNo(c)))).map((t) => t.page);
    if (on.length === 0) return new Set();
    // 마지막 쪽의 칸은 다음 쪽으로 이어질 수 있다.
    const pages = pagesFrom(Math.min(...on), Math.max(...on) + 1);
    const [more, pictures] = await Promise.all([
      this.itemsOn(pages.filter((p) => !known.pages.has(p))),
      boxes.every((b) => sameSpot(b.start, b.end))
        ? []
        : inParts(pages, PICTURES_PAGES_MAX, async (some) => (await this.backend.docPictures(this.docId, some)).pages.flatMap((p) => p.pictures)),
    ]);
    const out = new Set<number>();
    const depth = ref.cell.length;
    for (const { at } of [...known.items, ...more]) {
      const step = at.cell[depth];
      if (step && cells.has(step.cell) && sameTableRef({ ...at, cell: at.cell.slice(0, depth), control: step.control }, ref)) out.add(step.cell);
    }
    for (const { anchor } of pictures) {
      const b = anchor.cell.length === depth + 1 ? cells.get(lastStep(anchor).cell) : undefined;
      if (b && sameCell(anchor, b.start) && !sameSpot(anchor, b.start) && !sameSpot(anchor, b.end)) out.add(cellNo(b));
    }
    return out;
  }

  /** 칸마다 지금의 글(빈칸은 묻지 않는다). */
  private textsOf(boxes: Box[]): Promise<string[]> {
    return inParts(boxes, TEXTS_AT_ONCE, (some) => Promise.all(some.map((b) => (sameSpot(b.start, b.end) ? '' : this.backend.docText(this.docId, b.start, b.end)))));
  }

  private async readCells(sel: CellSel): Promise<Read | null> {
    const rev = this.host.editor.revision;
    const known = await this.know(sel.table, () => sel.range);
    if (!known || !covered(known.grid, sel.range)) return null;
    const range = expand(known.grid, sel.range);
    const boxes = known.grid.cells.filter((c) => c.row >= range.top && c.row <= range.bottom && c.col >= range.left && c.col <= range.right);
    const kept = await this.holders(sel.table, known, boxes);
    const texts = await this.textsOf(boxes);
    const cells = boxes.map((c, i) => ({ row: c.row, col: c.col, rowSpan: c.rowSpan, colSpan: c.colSpan, text: texts[i] }));
    // 합친 칸이라도 하나뿐이면 한 칸짜리 글이다: 덮은 자리를 빈칸으로 적으면 붙일 때 옆 칸을 비운다.
    const one = cells.length === 1 ? { ...cells[0], rowSpan: 1, colSpan: 1 } : null;
    const [text, html] = one ? [toTsv([[one.text]]), toHtml(rangeOf(one, one), [one])] : [toTsv(toBlock(range, cells)), toHtml(range, cells)];
    return { sel: { table: sel.table, range }, rev, grid: known.grid, text, html, kept };
  }

  // ---- 복사 ----

  /** 고른 칸이나 문서가 달라질 때 부른다: 잠시 뒤 칸 글을 읽어 두어 복사 사건 안에서 표까지 바로 쓸 수 있게 한다. */
  watch(): void {
    this.stop();
    if (this.host.tables.selection) this.timer = setTimeout(() => void this.prime(), PRIME_MS);
    else this.read = null;
  }

  stop(): void {
    clearTimeout(this.timer);
  }

  private fresh(): Read | null {
    const { tables, editor: ed } = this.host;
    return this.read && this.read.rev === ed.revision && sameSel(this.read.sel, tables.selection) ? this.read : null;
  }

  private async prime(): Promise<void> {
    const { tables, editor: ed } = this.host;
    await ed.idle();
    const sel = tables.selection;
    if (!sel || this.fresh() || (sel.range.bottom - sel.range.top + 1) * (sel.range.right - sel.range.left + 1) > PRIME_MAX) return;
    // 읽지 못하면 복사할 때 다시 읽는다.
    const r = await this.readCells(sel).catch(() => null);
    if (r && r.rev === ed.revision && sameSel(tables.selection, sel)) this.read = r;
  }

  /** 복사를 이쪽이 맡는가: 칸을 골랐거나, 앞선 일이 도는 중이라 제 차례에 칸이 골라져 있을 수 있다. */
  get copies(): boolean {
    return this.host.tables.selection !== null || !this.host.editor.quiet;
  }

  /** 복사 사건 안에서 곧바로 쓴다(글과 표). 아직 읽어 두지 못했으면 false(`copyLater`로). */
  copyNow(data: DataTransfer, cut: boolean): boolean {
    const r = this.host.editor.quiet ? this.fresh() : null;
    if (!r) return false;
    data.setData('text/plain', r.text);
    data.setData('text/html', r.html);
    noteCopy(r.text, true);
    if (cut) this.erase(r);
    return true;
  }

  /**
   * 제 차례에 고른 칸(없으면 고른 글)을 읽어 `write`로 쓴다. `text`는 읽은 글(쓰기 전에 풀린다: 곧바로 붙여넣기가 쓴다),
   * `done`은 쓴 것이 있었는지. 읽거나 쓰지 못하면 던지고 지우지 않는다.
   */
  copyLater(cut: boolean, write: (t: string) => Promise<void>): { text: Promise<string | null>; done: Promise<boolean> } {
    const { tables, editor: ed } = this.host;
    const held = this.holding();
    let ready: (t: string | null) => void = () => {};
    const text = new Promise<string | null>((r) => (ready = r));
    const run = async (): Promise<boolean> => {
      let sel: CellSel | null = null;
      let read: Read | null = null;
      let words: Promise<boolean> | null = null;
      let filled = 0;
      await ed.inTurn(
        async () => {
          filled = this.filled;
          sel = held();
          if (sel) read = this.fresh() ?? (await this.readCells(sel).catch(() => null));
        },
        () => {
          if (sel) return;
          const t = ed.copyText();
          void t.then((s) => {
            if (s !== null) noteCopy(s, false);
            ready(s);
          });
          words = writeSelection(ed, t, write, cut);
        },
      );
      if (words) return words as Promise<boolean>;
      const r = read as Read | null;
      if (!r) {
        if (sel) throw new Error(PAPER_MENU_TEXT.copyFailed);
        return false;
      }
      noteCopy(r.text, true);
      ready(r.text);
      await write(r.text);
      // 그동안 다른 칸을 골랐거나 문서가 달라졌으면 지우지 않는다. 그 칸에 곧바로 붙인 때도 그렇다(글이 같으면 문서는 그대로다).
      if (cut) await ed.inTurn(async () => {}, () => void (ed.revision === r.rev && this.filled === filled && sameSel(tables.selection, r.sel) && this.erase(r)));
      return true;
    };
    const done = run().finally(() => ready(null));
    return { text, done };
  }

  /** 복사하지 못했음을 알린다(사건 길). */
  failed(): void {
    this.host.say(PAPER_MENU_TEXT.copyFailed);
  }

  /** 클립보드에 글이 없음을 알린다(글자만 붙이기). */
  noText(isMac: boolean): void {
    this.host.say(keysFor(PAPER_MENU_TEXT.noText, isMac));
  }

  /** 잘라낸 칸의 글을 지운다(칸 지우기와 같은 묶음 하나). 칸 선택은 남는다. 안에 표나 그림이 든 칸은 두고 알린다. */
  private erase(r: Read): void {
    const cmds = clearCellsCmds(r.grid, r.sel.range).filter((c) => c.kind !== 'DeleteRange' || !r.kept.has(lastStep(c.from).cell));
    void this.host.editor.applyBatch(cmds);
    if (r.kept.size > 0) this.say(TABLE_TEXT.cutKept(r.kept.size));
  }

  // ---- 붙여넣기 ----

  /** 글쇠를 눌렀거나 종이를 눌렀다(`paper`). */
  touch(paper = false): void {
    this.touched++;
    if (paper) this.pressed++;
  }

  /**
   * 지금 고른 칸을 붙들어, 제 차례에 쓸 칸 선택을 정하는 함수를 준다. 줄이 비어 있었거나, 그 뒤에 종이를 눌러 다른 칸을
   * 골랐거나, 고른 칸이 있었는데 글쇠로 달라졌으면 지금 것이 맞다(고른 칸이 없었던 것도). 아니면 앞선 일이 고른 칸이
   * 먼저다(F5 바로 뒤 따위).
   */
  private holding(): () => CellSel | null {
    const { tables, editor: ed } = this.host;
    const sel = tables.selection;
    const quiet = ed.quiet;
    const { touched, pressed } = this;
    return () => (quiet || this.pressed !== pressed || (sel && this.touched !== touched) ? sel : (tables.selection ?? sel));
  }

  /**
   * 붙여넣기. 칸과 상관없는 글이면 false(지금 길로). `later`는 클립보드를 읽는 중이거나 방금 복사한 글의 약속(null이면
   * `data`를 쓴다). 넣을 자리는 제 차례의 커서·칸 선택·표로 정하고, 뒤에 친 글은 붙인 다음에 들어간다.
   */
  paste(data: { text: string; html: string }, later: Promise<string | null> | null = null): boolean {
    const { tables, editor: ed } = this.host;
    const first = later ? null : readClip(data, last);
    if (first && !first.block && ed.quiet && !tables.selection) {
      if (first.text === data.text) return false;
      ed.dispatch({ kind: 'paste', text: first.text });
      return true;
    }
    const held = this.holding();
    const quiet = ed.quiet;
    const before = tables.selection;
    const touched = this.touched;
    /** 붙인 칸들을 고른다. 그동안 다른 글쇠나 종이를 눌렀으면 그대로 둔다. */
    const choose = (table: TableRef, range: CellRange) => {
      if (!ed.left && this.touched === touched && (!quiet || tables.selection === before)) tables.adopt({ table, range });
    };
    holdTurn(ed, async (send) => {
      const late = later ? await later.catch(() => null) : null;
      const got = late === null ? (first ?? readClip(data, last)) : readClip({ text: late, html: '' }, last);
      if (got.text === '') return;
      const asText = () => ed.dispatch({ kind: 'paste', text: got.text });
      const spot = ed.spot;
      if (spot.zone) return asText;
      try {
        const sel = held();
        // 메뉴는 글만 읽는다: 엑셀의 한 열인지 여러 줄 글인지는 고른 칸으로 가린다(이 앱의 글이면 이미 안다).
        const bare = late !== null && late !== last?.text;
        const block = got.block ?? (bare ? (g: Grid, r: CellRange) => columnBlock(got.text, g, r) : [[got.text]]);
        if (sel) return await this.fill(sel.table, () => sel.range, block, choose, send);
        const here = spot.caret?.pos;
        if (!got.block || spot.selected || !here) return asText;
        if (here.cell.length === 0) return await this.create(here, got.block, choose, send, asText);
        const step = lastStep(here);
        const table: TableRef = { section: here.section, para: here.para, cell: here.cell.slice(0, -1), control: step.control };
        const mine = (g: Grid) => g.cells.find((c) => lastStep(c.start).cell === step.cell);
        // 표가 아닌 칸(글상자, 마크다운의 표)이면 글로 넣는다.
        if (!(await this.know(table, () => ({ top: 0, left: 0, bottom: -1, right: -1 })))) return asText;
        return await this.fill(table, (g) => { const c = mine(g); return c ? rangeOf(c, c) : null; }, got.block, choose, send);
      } catch (e) {
        if (!(e instanceof BackendError)) throw e;
        this.rejected(e);
      }
    });
    return true;
  }

  /** 있는 표의 칸에 나눠 넣는다(한 묶음, 되돌리기 한 번). 글이 이미 같은 칸은 건드리지 않는다. */
  private async fill(
    table: TableRef,
    from: (g: Grid) => CellRange | null,
    what: Block | ((g: Grid, at: CellRange) => Block),
    choose: (table: TableRef, range: CellRange) => void,
    send: Send,
  ): Promise<(() => void) | void> {
    this.filled++;
    const blockAt = (g: Grid, at: CellRange) => (typeof what === 'function' ? what(g, at) : what);
    const known = await this.know(table, (g) => {
      const at = from(g);
      if (!at) return { top: 0, left: 0, bottom: g.rows - 1, right: g.cols - 1 };
      const block = blockAt(g, at);
      return {
        top: at.top,
        left: at.left,
        bottom: Math.min(g.rows - 1, Math.max(at.bottom, at.top + block.length - 1)),
        right: Math.min(g.cols - 1, Math.max(at.right, at.left + block[0].length - 1)),
      };
    });
    const at = known && from(known.grid);
    const plan = known && at ? planFill(known.grid, at, blockAt(known.grid, at)) : null;
    if (!known || !plan || plan.missing > 0) return this.say(TABLE_TEXT.pasteNoTable);
    if (plan.fills.length > FILL_MAX) return this.say(TABLE_TEXT.pasteTooMany(FILL_MAX));
    if (plan.fills.reduce((n, f) => n + f.text.length, 0) > FILL_TEXT_MAX) return this.say(TABLE_TEXT.pasteTooLong);

    const changed = await changedOnly(plan.fills, (boxes) => this.textsOf(boxes));
    const holders = await this.holders(table, known, changed.map((f) => f.box));
    const free = changed.filter((f) => sameSpot(f.box.start, f.box.end) || !holders.has(cellNo(f.box)));
    let fills = known.locked ? await this.openOnes(free) : free;
    const cmds = fillCmds(fills);
    let error = cmds.length > 0 ? (await send(cmds)).error : null;
    if (error?.code === 'PART_LOCKED') {
      // 글은 고칠 수 있어도 문단을 나누거나 합치는 것은 막힌 칸이 있다: 그런 칸을 빼고 한 번 더 해 본다.
      const plain = fills.filter((f) => !f.text.includes('\n') && lastStep(f.box.start).para === lastStep(f.box.end).para);
      const again = plain.length < fills.length ? fillCmds(plain) : [];
      if (again.length > 0) {
        error = (await send(again)).error;
        fills = plain;
      }
    }
    if (error) {
      const text = error.code === 'PART_LOCKED' ? TABLE_TEXT.pasteAllLocked : tableErrorText(error.code);
      return text ? this.say(text) : this.rejected(error);
    }
    const note = fillNotice({ outside: plan.outside, covered: plan.covered, locked: free.length - fills.length, kept: changed.length - free.length });
    return () => {
      choose(table, plan.range);
      if (note) this.say(note);
    };
  }

  /** 원본 서식을 지키려고 잠긴 칸을 뺀다. 문단이 여럿인 칸은 하나라도 잠겼으면 잠긴 칸이다(핵심부는 모두 잠겨야 잠김이라 한다). */
  private async openOnes(fills: Fill[]): Promise<Fill[]> {
    const out: Fill[] = [];
    for (const f of fills) {
      const { start, end } = f.box;
      let locked = false;
      for (let para = 0; para <= lastStep(end).para && !locked; para++) {
        const cell = [...start.cell.slice(0, -1), { ...lastStep(start), para }];
        const at = { ...start, offset: 0, cell };
        locked = (await this.backend.docFormat(this.docId, at, at)).locked;
      }
      if (!locked) out.push(f);
    }
    return out;
  }

  /**
   * 본문에 새 표를 만들어 넣는다. 핵심부는 표 명령을 혼자만 받으므로 만들기와 채우기가 두 묶음이다(되돌리기 두 번).
   * 만들 수 없는 자리나 크기면 지금처럼 글로 넣고 알린다. 만들었는데 채우지 못하면 빈 표를 거두고 글로 넣는다.
   */
  private async create(
    here: TextPos,
    block: Block,
    choose: (table: TableRef, range: CellRange) => void,
    send: Send,
    asText: () => void,
  ): Promise<(() => void) | void> {
    const ed = this.host.editor;
    const [rows, cols] = [block.length, block[0].length];
    const texts = block.flat().filter((t) => t !== '');
    if (rows > TABLE_ROWS_MAX || cols > TABLE_COLS_MAX || texts.length > FILL_MAX || texts.reduce((n, t) => n + t.length, 0) > FILL_TEXT_MAX)
      return () => (this.say(TABLE_TEXT.pasteBigAsText), asText());
    const made = await send([{ kind: 'TableCreate', at: here, rows, cols }]);
    if (made.error) {
      // 잠긴 곳이면 글도 들어가지 않는다: 그 거절이 까닭을 알린다.
      const locked = made.error.code === 'PART_LOCKED';
      return () => (locked || this.say(TABLE_TEXT.pasteAsText), asText());
    }
    if (!made.result) return;
    // 새 표의 칸 번호는 줄 우선 차례이고, 결과의 커서가 첫 칸이다.
    const pos = made.result.caret.pos;
    const step = lastStep(pos);
    const table: TableRef = { section: pos.section, para: pos.para, cell: pos.cell.slice(0, -1), control: step.control };
    const fills = block.flatMap((r, row) =>
      r.map((text, col): Fill => {
        const start = { ...pos, offset: 0, cell: [...pos.cell.slice(0, -1), { ...step, cell: step.cell + row * cols + col, para: 0 }] };
        return { box: { row, col, start, end: start }, text };
      }),
    );
    const cmds = fillCmds(fills);
    const error = cmds.length > 0 ? (await send(cmds)).error : null;
    // 문서를 더 쓸 수 없는 오류면 되돌릴 수도 없다.
    if (error && ed.error === error) return this.rejected(error);
    if (error) return () => (ed.dispatch({ kind: 'undo' }), this.say(TABLE_TEXT.pasteAsText), asText());
    return () => choose(table, { top: 0, left: 0, bottom: rows - 1, right: cols - 1 });
  }
}
