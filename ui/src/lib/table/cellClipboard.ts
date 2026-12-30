// 표 칸의 복사·잘라내기·붙여넣기를 편집 세션의 줄에 잇는다(편집면이 부른다). 무엇을 어느 칸에 넣을지는 cellClip이 정한다.
// 클립보드 글은 어디에도 남기지 않는다(마지막으로 복사한 글만 메모리에 두어, 다시 붙일 때 칸이었는지 가린다).
import { BackendError } from '../backend';
import { due, inTime, textOf, writeSelection, type Copied, type Later } from '../edit/clipboard';
import { COPIES_TEXT, lastCopy, LateCopy, noteCopy, ownCopy } from '../edit/copies';
import { richNotice } from '../edit/richText';
import { holdTurn, type Send } from '../edit/holdTurn';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { keysFor } from '../keys';
import { PICTURES_PAGES_MAX } from '../protocol';
import type { Backend, CellAt, CellRange, CellSel, CellsCopy, DocId, EditCmd, TableRef, TextPos } from '../protocol';
import { changedOnly, fillCmds, fillNotice, planFill, readClip, sameSpot, textBlock, toBlock, toHtml, toTsv, type Block, type Fill } from './cellClip';
import { expand, rangeOf, type Grid } from './grid';
import { caretAfterClear, clearCellsCmds, sameSel, tableAt, type TableHost } from './tableRoutes';
import { covered, inParts, pagesFrom, sameTableRef, type Known } from './tableSession.svelte';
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

type Box = Fill['box'];
const lastStep = (p: TextPos) => p.cell[p.cell.length - 1];
const cellNo = (b: Box): number => lastStep(b.start).cell;

/** 두 자리가 같은 칸 안인가(칸 안의 문단은 가리지 않는다). */
const sameCell = (a: TextPos, b: TextPos): boolean =>
  sameSpot({ ...a, offset: 0, cell: [...a.cell.slice(0, -1), { ...lastStep(a), para: 0 }] }, { ...b, offset: 0, cell: [...b.cell.slice(0, -1), { ...lastStep(b), para: 0 }] });

export class CellClipboard {
  private read: Read | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** 표의 칸에 붙인 횟수(고친 것이 없어도 센다). */
  private filled = 0;

  constructor(
    private readonly host: TableHost,
    private readonly backend: Backend,
    private readonly docId: DocId,
  ) {}

  // ---- 표 읽기 ----

  /** 표 하나를 지금 문서대로 읽는다(`TableSession.know`). 편집 세션이 내려간 뒤에는 가진 목록이 지금 것인지 알 수 없어 늘 묻는다. */
  private know(ref: TableRef, want: (g: Grid) => CellRange): Promise<Known | null> {
    const { tables, editor: ed } = this.host;
    return tables.know(ref, want, ed.left ? NaN : ed.revision, ed.turnSpot.caret?.rect?.page ?? 0);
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
      this.host.tables.itemsOn(pages.filter((p) => !known.pages.has(p))),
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

  /** 글도 표도 그림도 없는 칸인가. */
  private async bare(ref: TableRef, known: Known, box: Box): Promise<boolean> {
    if (!sameSpot(box.start, box.end) || (await this.holders(ref, known, [box])).size > 0) return false;
    const on = known.items.filter((t) => sameTableRef(t.at, ref) && t.cells.some((c) => cellNo(c) === cellNo(box))).map((t) => t.page);
    const { pages } = await this.backend.docPictures(this.docId, [...new Set(on)].slice(0, PICTURES_PAGES_MAX));
    return !pages.some((p) => p.pictures.some(({ anchor }) => anchor.cell.length === box.start.cell.length && sameCell(anchor, box.start)));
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
    const looks = this.looksOf(r);
    noteCopy(r.text, true, { looks });
    // 모양까지 기억한 뒤에 지운다. 뒤에 온 입력은 줄에서 기다린다.
    const anchor = this.host.tables.anchor;
    if (cut) void this.host.editor.inTurn(() => looks, () => this.erase(r, anchor));
    return true;
  }

  /** 읽은 칸들을 핵심부에 모양째 기억시킨다. 기억하지 못했거나 한도까지 답이 없으면 null(그때는 글만 붙는다). */
  private looksOf(r: Read): Promise<CellsCopy | null> {
    return inTime(this.backend.docCopyCells(this.docId, r.rev, r.sel.table, r.sel.range)).catch(() => null);
  }

  /**
   * 제 차례에 고른 칸(없으면 고른 글)을 읽어 `put`으로 쓴다. `text`는 읽은 것(쓰기 전에 풀린다: 곧바로 붙여넣기가 쓴다),
   * `done`은 쓴 것이 있었는지. 읽거나 쓰지 못하면 던지고 지우지 않는다.
   */
  copyLater(cut: boolean, put: (t: string) => Promise<void>): { text: Promise<Copied | null>; done: Promise<boolean> } {
    const { tables, editor: ed } = this.host;
    const copy = new LateCopy(put);
    const n = tables.moment();
    let ready: (t: Copied | null) => void = () => {};
    const text = new Promise<Copied | null>((r) => (ready = r));
    const run = async (): Promise<boolean> => {
      let sel: CellSel | null = null;
      let read: Read | null = null;
      let words: Promise<boolean> | null = null;
      let filled = 0;
      let lost = false;
      await ed.inTurn(
        async () => {
          filled = this.filled;
          sel = tables.seen(n);
          lost = tables.lostAt(n);
          if (sel) read = this.fresh() ?? (await this.readCells(sel).catch(() => null));
          // 차례를 쥔 채 기억시킨다: 뒤에 온 고침이 먼저 가면 기억할 칸이 달라진다.
          if (read) await (copy.looks = this.looksOf(read));
        },
        () => {
          if (sel || lost) return;
          const t = ed.copyText();
          copy.rich = ed.copyRich();
          void t.then((text) => ready(text === null ? null : { text, cells: false, rich: copy.rich }));
          words = writeSelection(ed, t, copy.write, cut);
        },
      );
      if (words) return words as Promise<boolean>;
      const r = read as Read | null;
      if (!r) {
        if (sel || lost) throw new Error(PAPER_MENU_TEXT.copyFailed);
        return false;
      }
      ready({ text: r.text, cells: true, looks: copy.looks });
      await copy.write(r.text, true);
      // 그동안 다른 칸을 골랐거나 문서가 달라졌으면 지우지 않는다. 그 칸에 곧바로 붙인 때도 그렇다(글이 같으면 문서는 그대로다).
      if (cut) await ed.inTurn(async () => {}, () => void (ed.revision === r.rev && this.filled === filled && sameSel(tables.selection, r.sel) && this.erase(r, tables.anchorAt(n))));
      return true;
    };
    return { text, done: copy.follow(text, run().finally(() => ready(null)), ed.whenLeft()) };
  }

  /** 복사하지 못했음을 알린다(사건 길). */
  failed(): void {
    this.host.say(PAPER_MENU_TEXT.copyFailed);
  }

  /** 쓰는 중인 앞선 복사가 늦어 붙이지 못했음을 알린다. */
  notReady(): void {
    this.host.say(COPIES_TEXT.notReady);
  }

  /** 클립보드에 글이 없음을 알린다(글자만 붙이기). */
  noText(isMac: boolean): void {
    this.host.say(keysFor(PAPER_MENU_TEXT.noText, isMac));
  }

  /** 잘라낸 칸의 글을 지운다(칸 지우기와 같은 묶음 하나이고 커서도 같은 곳에 둔다). 칸 선택은 남는다. 안에 표나 그림이 든 칸은 두고 알린다. */
  private erase(r: Read, anchor: CellAt | null): void {
    const cmds = clearCellsCmds(r.grid, r.sel.range).filter((c) => c.kind !== 'DeleteRange' || !r.kept.has(lastStep(c.from).cell));
    void this.host.editor.applyBatch(cmds, caretAfterClear(this.host.editor, r.grid, r.sel.range, anchor));
    if (r.kept.size > 0) this.host.say(TABLE_TEXT.cutKept(r.kept.size));
  }

  // ---- 붙여넣기 ----

  // 붙이는 일은 편집 세션이 내려가도 끝까지 간다(`holdTurn`): 그 뒤에는 말하지도 고르지도 않는다.
  private say(msg: string): void {
    if (!this.host.editor.left) this.host.say(msg);
  }

  private rejected(e: BackendError): void {
    if (!this.host.editor.left) this.host.rejected(e);
  }

  /**
   * 붙여넣기. 칸과 상관없는 글이면 false(지금 길로). `later`는 클립보드를 읽는 중이거나 방금 복사한 글의 약속(null이면
   * `data`를 쓴다). 넣을 자리는 제 차례의 커서·칸 선택·표로 정하고, 뒤에 친 글은 붙인 다음에 들어간다. 누른 때 골라져 있던
   * 칸이 그사이 문서가 바뀌며 사라졌으면 다른 곳에 넣지 않고 알린다. 편집 세션이 내려가도 끝까지 붙인다. 아직 아무것도 고치지 않았고
   * 무엇을(클립보드를 읽는 중) 또는 어디에(고른 칸이 앞선 고침에 밀렸을 수 있다) 넣을지 모르면 그만둔다.
   * `rich`는 서식까지 붙이기다: `later`로 온 것이 칸이 아니면 칸 고르기를 풀고 커서 자리에 모양까지 넣으며, 세션이 내려가도 온 뒤에 넣는다.
   */
  paste(data: { text: string; html: string }, later: Later | null = null, rich = false): boolean {
    const { tables, editor: ed } = this.host;
    const last = lastCopy();
    const first = later ? null : readClip(data, last);
    // 칸 하나를 모양째 떠 왔으면 커서가 든 칸을 봐야 안다.
    const whole = !later && !!ownCopy(null, data.text, last)?.looks;
    if (first && !first.block && !whole && ed.quiet && !tables.selection) {
      if (first.text === data.text) return false;
      ed.dispatch({ kind: 'paste', text: first.text });
      return true;
    }
    const n = tables.moment();
    /** 붙인 칸들을 고른다. 그동안 다른 곳을 누르거나 글을 쳤으면 그것이 이긴다. */
    const choose = (table: TableRef, range: CellRange) => {
      if (!ed.left) tables.choose(n, { table, range });
    };
    const work = holdTurn(ed, async (send) => {
      const gone = () => ed.whenLeft().then(() => null);
      const late = later && (rich || !ed.left) ? await (rich ? due(later) : Promise.race([due(later), gone()])).catch(() => null) : null;
      const clip = late === null ? data : { text: textOf(late)!, html: '' };
      const mine = ownCopy(late, clip.text, last);
      if (rich && !mine?.cells) {
        if (clip.text === '') return;
        return () => {
          if (!ed.left) tables.choose(n, null);
          // 핵심부가 기억한 글과 견주므로 받은 그대로 넘긴다.
          ed.dispatch({ kind: 'paste', text: clip.text, rich: { known: mine } });
        };
      }
      const sel = tables.seen(n);
      if (ed.left && (later || sel)) return;
      const got = (late === null && first) || readClip(clip, mine);
      const looks = (await mine?.looks) ?? null;
      if (got.text === '' && !looks) return;
      if (tables.lostAt(n)) return this.say(TABLE_TEXT.lost);
      const asText = (text = got.text) => {
        if (text === '' && looks?.objects) return this.say(TABLE_TEXT.pasteOnlyObjects);
        ed.dispatch({ kind: 'paste', text });
      };
      const { caret, held, zone } = ed.turnSpot;
      // 글상자의 글에는 글로 넣고, 그 안 표의 칸에는 칸으로 넣는다.
      if (zone && !ed.inCell) return asText;
      try {
        // 글만으로는 엑셀의 칸인지 여느 글인지 모른다: 고른 칸으로 가린다(이 앱의 글이면 이미 안다).
        const block = got.block ?? (mine || clip.html !== '' ? [[got.text]] : (g: Grid, r: CellRange) => textBlock(got.text, g, r, late !== null));
        if (sel) return await this.fill(sel.table, () => sel.range, block, choose, send, looks);
        const here = caret?.pos;
        if (held || !here) return asText;
        if (here.cell.length === 0) {
          // 글만 든 칸 하나는 글로 넣는다. 안에 표나 그림이 들었으면 한 칸짜리 표다.
          if (!got.block && !looks?.objects) return asText;
          return await this.create(here, got.block ?? [[got.text]], choose, send, asText, got.text, looks);
        }
        const step = lastStep(here);
        const table = tableAt(here);
        const under = (g: Grid) => g.cells.find((c) => lastStep(c.start).cell === step.cell);
        // 표가 아닌 칸(글상자, 마크다운의 표)이면 글로 넣는다.
        const known = await this.know(table, (g) => { const c = got.block ? undefined : under(g); return c ? rangeOf(c, c) : { top: 0, left: 0, bottom: -1, right: -1 }; });
        if (!known) return asText;
        if (!got.block) {
          // 칸 하나를 떠 와 커서만 두고 붙인다: 빈칸이면 그 칸이 뜬 칸과 같아지고, 무엇이 든 칸이면 커서 자리에 글로 끼운다.
          const box = looks && under(known.grid);
          if (!box || !(await this.bare(table, known, box))) return asText;
        }
        return await this.fill(table, (g) => { const c = under(g); return c ? rangeOf(c, c) : null; }, got.block ?? [[got.text]], choose, send, looks);
      } catch (e) {
        if (!(e instanceof BackendError)) throw e;
        this.rejected(e);
      }
    }, { through: true });
    void tables.comes(work);
    return true;
  }

  /** 있는 표의 칸에 나눠 넣는다(한 묶음, 되돌리기 한 번). 글이 이미 같은 칸은 건드리지 않는다. */
  private async fill(
    table: TableRef,
    from: (g: Grid) => CellRange | null,
    what: Block | ((g: Grid, at: CellRange) => Block),
    choose: (table: TableRef, range: CellRange) => void,
    send: Send,
    looks: CellsCopy | null,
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
    if (looks) {
      const missed = fillNotice({ outside: plan.outside, covered: plan.covered, locked: 0, kept: 0 });
      const done = await this.lay({ kind: 'TablePaste', table, range: at!, clip: looks.clip }, looks, choose, send, missed);
      if (done) return done;
    }
    // 글만 옮긴다. 뜬 칸에 표나 그림이 들었으면 글이 없는 칸이 빈칸인지 그림만 든 칸인지 모른다: 있던 글을 지우지 않는다.
    if (looks?.objects) plan.fills = plan.fills.filter((f) => f.text !== '');
    if (looks?.objects && plan.fills.length === 0) return this.say(TABLE_TEXT.pasteLeftObjects);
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
    const kept = fillNotice({ outside: plan.outside, covered: plan.covered, locked: free.length - fills.length, kept: changed.length - free.length });
    const note = [looks ? TABLE_TEXT.pasteBare : '', kept ?? ''].filter((s) => s !== '').join(' ');
    return () => {
      choose(table, plan.range);
      if (note) this.say(note);
    };
  }

  /**
   * 기억해 둔 칸들을 모양째 붙인다. 붙였으면 맨 끝에 할 일(칸 고르기와 알림), 핵심부가 받지 않았으면(그 뒤 다른 칸을 복사했거나, 잠긴 칸이
   * 있거나, 표를 다룰 수 없는 형식이다) null이고 부른 쪽이 글만 넣는다.
   */
  private async lay(
    cmd: Extract<EditCmd, { kind: 'TablePaste' | 'TablePasteNew' }>,
    looks: CellsCopy,
    choose: (table: TableRef, range: CellRange) => void,
    send: Send,
    missed: string | null,
  ): Promise<(() => void) | null> {
    const { result, error } = await send([cmd]);
    // 문서를 더 쓸 수 없는 오류면 글도 넣을 수 없다.
    if (error && this.host.editor.error === error) return () => this.rejected(error);
    if (error) return null;
    return () => {
      if (!result) return;
      if (result.cells) choose(result.cells.table, result.cells.range);
      const notes = [missed ?? '', richNotice(looks.dropped, result.leftOut)].filter((s) => s !== '');
      if (notes.length > 0) this.say(notes.join(' '));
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
    asText: (text?: string) => void,
    text: string,
    looks: CellsCopy | null,
  ): Promise<(() => void) | void> {
    const ed = this.host.editor;
    const done = looks && (await this.lay({ kind: 'TablePasteNew', at: here, clip: looks.clip }, looks, choose, send, null));
    if (done) return done;
    if (looks?.objects && text.trim() === '') return this.say(TABLE_TEXT.pasteLeftObjects);
    if (block.length === 1 && block[0].length === 1) return () => (this.say(TABLE_TEXT.pasteBare), asText());
    const [rows, cols] = [block.length, block[0].length];
    const texts = block.flat().filter((t) => t !== '');
    if (rows > TABLE_ROWS_MAX || cols > TABLE_COLS_MAX || texts.length > FILL_MAX || texts.reduce((n, t) => n + t.length, 0) > FILL_TEXT_MAX)
      return () => (this.say(TABLE_TEXT.pasteBigAsText), asText());
    const made = await send([{ kind: 'TableCreate', at: here, rows, cols }]);
    if (made.error) {
      if (made.error.code !== 'PART_LOCKED') return () => (this.say(TABLE_TEXT.pasteAsText), asText());
      // 잠긴 곳이면 글도 들어가지 않는다: 그 거절이 까닭을 알린다. 문단을 나눌 수 없어 막힌 곳(누름틀의 값 가운데 따위)에는 글이 들어간다.
      // 그런 문단에 새 탭이 들면 저장을 거절하는 문서가 있어 칸 사이는 빈칸으로 넣는다.
      if ((await this.backend.docFormat(this.docId, here, here)).locked) return asText;
      return () => (this.say(TABLE_TEXT.pasteAsText), asText(text.replace(/\t/g, ' ')));
    }
    if (!made.result) return;
    // 새 표의 칸 번호는 줄 우선 차례이고, 결과의 커서가 첫 칸이다.
    const pos = made.result.caret.pos;
    const step = lastStep(pos);
    const table = tableAt(pos);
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
    return () => {
      choose(table, { top: 0, left: 0, bottom: rows - 1, right: cols - 1 });
      if (looks) this.say(TABLE_TEXT.pasteBare);
    };
  }
}
