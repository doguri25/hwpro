// 탭마다 하나씩 두는 표 상태: 보이는 쪽의 표 목록과 칸 선택(닻·범위), 누르고 끌어 칸 고르기.
// 화면 부품·앱에 기대지 않는다(백엔드·문서만 받는다). 묻기·버리기 규칙은 그림 세션(PictureSession)과 같다.
// 쪽을 넘는 표는 같은 표(`at`이 같다)가 쪽마다 따로 오고, 글줄 단위로 나뉜 표는 같은 칸이 두 쪽에 모두 실릴 수 있다.
import { shiftRef, type Shift } from '../edit/follow';
import { BackendError } from '../backend';
import { samePicRef } from '../picture/pictureSession.svelte';
import { TABLES_PAGES_MAX } from '../protocol';
import type { Backend, CellAt, CellRange, CellSel, DocId, DocTables, TableCellBox, TableItem, TableRef, TextPos } from '../protocol';
import { expand, extend, joinGrid, move, rangeOf, type Dir, type Grid } from './grid';

/** 실패는 던지지 않는다(문서가 닫히는 중일 수 있다). 백엔드 오류가 아닌 것(코드 잘못)만 다시 던진다. */
function quiet(e: unknown): void {
  if (!(e instanceof BackendError)) throw e;
}

export const sameTableRef = samePicRef;

/** 점 하나가 든 표와 칸(그 쪽 조각의 칸 네모). */
export interface Hit {
  table: TableItem;
  cell: TableCellBox;
}

/** 칠할 칸 네모 하나(쪽 px). */
export interface CellPaint {
  page: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

const inBox = (c: { x: number; y: number; w: number; h: number }, x: number, y: number) =>
  x >= c.x && x <= c.x + c.w && y >= c.y && y <= c.y + c.h;

const sameRange = (a: CellRange, b: CellRange) => a.top === b.top && a.left === b.left && a.bottom === b.bottom && a.right === b.right;

/** 칸의 표 정보를 기다리는 가장 긴 때(ms). 이보다 늦으면 그 글쇠는 버린다(줄이 오래 멈추지 않게). */
export const KNOWN_WAIT_MS = 2000;

const touches = (c: TableCellBox, r: CellRange) =>
  c.row <= r.bottom && c.row + c.rowSpan - 1 >= r.top && c.col <= r.right && c.col + c.colSpan - 1 >= r.left;

export class TableSession {
  /** 쪽 번호 → 그 쪽의 표(바깥 표가 먼저). 물은 쪽만 있다. */
  items = $state.raw<Map<number, TableItem[]>>(new Map());
  /** 칸 선택. 글 선택과 배타다(하나가 생기면 부르는 쪽이 다른 것을 푼다). */
  selection = $state.raw<CellSel | null>(null);
  /** 칸 선택의 닻(Shift+화살표·끌기에서 움직이지 않는 칸). selection이 없으면 null. */
  anchor = $state.raw<CellAt | null>(null);
  /** 목록이 온 문서 수정 번호(핵심부가 준 값). 아직 없으면 -1. */
  revision = $state(-1);

  private readonly backend: Backend;
  private readonly docId: DocId;
  /** Shift+화살표로 움직이는 끝 칸. */
  private end: CellAt | null = null;
  /** 마지막으로 원한 쪽(보이는 쪽 ±1). */
  private wanted: number[] = [];
  /** 마지막으로 물은 편집 세션 수정 번호. */
  private askedRev: number | null = null;
  /** 목록 요청 세대. 수정 번호가 바뀌어 다시 물으면 오른다(늦은 응답을 버린다). */
  private gen = 0;
  private asking = new Set<number>();
  /** 누른 점이 든 표들(바깥부터). 누르지 않았으면 null. */
  private pressed: Hit[] | null = null;
  /** 이번 끌기에서 칸 선택이 시작됐는가. */
  private cellDrag = false;
  /**
   * 끌어 고른 칸이 아직 확실하지 않다: 누른 곳이 표 위에 놓인 글상자인지 답이 오지 않았다. 답이 오면 `box`가 정해지고 이 값은
   * 비워진다(편집면이 한다). 그 전에 시킨 일이 이것을 붙들어 두었다가 제 차례에 본다.
   */
  doubt: { box: boolean } | null = null;

  constructor(backend: Backend, docId: DocId) {
    this.backend = backend;
    this.docId = docId;
  }

  // ---- 묻기 ----

  /** 보이는 쪽(그 ±1쪽을 묻는다). 수정 번호가 바뀌면 원하는 쪽 전부를 다시, 아니면 모르는 쪽만 묻는다. */
  want(pages: number[], revision: number): void {
    const set = new Set<number>();
    for (const p of pages) for (const q of [p - 1, p, p + 1]) if (q >= 0) set.add(q);
    this.wanted = [...set].sort((a, b) => a - b);
    if (revision !== this.askedRev) {
      this.askedRev = revision;
      this.reload();
      return;
    }
    const missing = this.wanted.filter((p) => !this.items.has(p) && !this.asking.has(p));
    if (missing.length > 0) void this.fetch(missing, this.gen, false);
  }

  /** 통째로 다시 묻는 요청이 오가는 중인가. */
  private reloading = false;
  /** 오가는 중에 다시 묻기를 또 원했다(끝나면 마지막 것만 한 번 더 묻는다). */
  private reloadAgain = false;

  /**
   * 원하는 쪽 전부를 다시 묻고, 오면 목록을 통째로 바꾼다(금 끌기를 버린 뒤 등). 앞 요청이 오가는 중이면 새로 보내지 않고,
   * 그것이 끝난 뒤 그때의 원하는 쪽으로 한 번만 다시 묻는다(치는 동안 요청이 줄줄이 쌓이지 않게. 앞 답은 세대가 달라 버린다).
   */
  reload(): void {
    this.gen++;
    this.asking.clear();
    if (this.reloading) {
      this.reloadAgain = true;
      return;
    }
    void this.runReload();
  }

  private async runReload(): Promise<void> {
    this.reloading = true;
    try {
      await this.fetch(this.wanted, this.gen, true);
    } finally {
      this.reloading = false;
      if (this.reloadAgain) {
        this.reloadAgain = false;
        void this.runReload();
      } else this.settle(false);
    }
  }

  private async fetch(pages: number[], gen: number, replace: boolean): Promise<void> {
    if (pages.length === 0) return;
    for (const p of pages) this.asking.add(p);
    let got: DocTables[];
    try {
      const chunks: number[][] = [];
      for (let i = 0; i < pages.length; i += TABLES_PAGES_MAX) chunks.push(pages.slice(i, i + TABLES_PAGES_MAX));
      got = await Promise.all(chunks.map((c) => this.backend.tables(this.docId, c)));
    } catch (e) {
      quiet(e);
      if (gen === this.gen) {
        for (const p of pages) this.asking.delete(p);
        // 문서가 닫히는 중 따위: 기다리던 글쇠는 버린다.
        this.settle(true);
      }
      return;
    }
    if (gen !== this.gen) return;
    for (const p of pages) this.asking.delete(p);
    // 지금 가진 것보다 낮은 수정 번호의 답은 옛 답이다.
    if (got.some((r) => r.revision < this.revision)) return;
    const next = replace ? new Map<number, TableItem[]>() : new Map(this.items);
    for (const r of got) {
      for (const pg of r.pages) next.set(pg.page, pg.tables);
      this.revision = Math.max(this.revision, r.revision);
    }
    this.items = next;
    if (replace) this.resolve();
    this.settle(false);
  }

  // ---- 표 정보 기다리기 ----

  private waiters: { pos: TextPos; rev: number; done: (ok: boolean) => void }[] = [];

  /**
   * 칸 안 글 자리 `pos`의 표를 알 때까지 기다린다(줄을 막 넣어 목록을 다시 묻는 중 따위). 알면 true. 편집 세션 수정 번호
   * `rev`까지의 목록이 왔는데도(오가는 요청 없이) 모르거나, 묻기가 실패하거나, `maxMs`가 지나면 false.
   */
  whenKnown(pos: TextPos, rev: number, maxMs = KNOWN_WAIT_MS): Promise<boolean> {
    if (this.cellOf(pos)) return Promise.resolve(true);
    if (pos.cell.length === 0) return Promise.resolve(false);
    return new Promise((resolve) => {
      const w = {
        pos,
        rev,
        done: (ok: boolean) => {
          clearTimeout(timer);
          this.waiters = this.waiters.filter((x) => x !== w);
          resolve(ok);
        },
      };
      const timer = setTimeout(() => w.done(false), maxMs);
      this.waiters.push(w);
      this.settle(false);
    });
  }

  /** 기다리는 것들을 푼다: 표를 알게 됐으면 true, 실패했거나 최신 목록에도 없으면 false. 아직이면 그대로 둔다. */
  private settle(failed: boolean): void {
    const busy = this.reloading || this.asking.size > 0;
    for (const w of [...this.waiters]) {
      if (this.cellOf(w.pos)) w.done(true);
      else if (failed || (!busy && this.revision >= w.rev)) w.done(false);
    }
  }

  /** 순번이 어떻게 달라졌는지 모른다(되돌리기·다시 하기): 칸 고르기와 끌기를 풀고 오가던 목록 요청을 버린다. */
  forget(): void {
    this.pressed = null;
    this.gen++;
    this.asking.clear();
    this.setSel(null);
  }

  /** 그림이 들어오거나 지워져 표의 순번이 밀렸다: 목록이 다시 오기 전에 고른 자리(끄는 중이면 누른 표도)를 맞춘다. */
  shift(shift: Shift): void {
    this.gen++;
    this.asking.clear();
    const move = (t: TableItem): TableItem[] => {
      const at = shiftRef(t.at, shift);
      return at ? [{ ...t, at }] : [];
    };
    this.items = new Map([...this.items].map(([page, list]) => [page, list.flatMap(move)]));
    this.pressed = this.pressed?.flatMap((h) => move(h.table).map((table) => ({ ...h, table }))) ?? null;
    const sel = this.selection;
    if (!sel) return;
    const table = shiftRef(sel.table, shift);
    if (table) this.selection = { table, range: sel.range };
    else this.setSel(null);
  }

  /** 목록을 통째로 받은 뒤 칸 선택을 다시 잡는다. 표가 없거나 범위가 표 밖이면 버린다. */
  private resolve(): void {
    const sel = this.selection;
    if (!sel) return;
    const g = this.grid(sel.table);
    const r = sel.range;
    if (!g || r.bottom >= g.rows || r.right >= g.cols) {
      this.setSel(null);
      return;
    }
    const range = expand(g, r);
    if (!sameRange(range, r)) this.selection = { table: sel.table, range };
  }

  // ---- 찾기 ----

  /** 같은 표의 쪽 조각들(물은 쪽에 있는 것만, 쪽 차례). */
  byRef(ref: TableRef): TableItem[] {
    const out: TableItem[] = [];
    for (const page of [...this.items.keys()].sort((a, b) => a - b))
      for (const t of this.items.get(page) ?? []) if (samePicRef(t.at, ref)) out.push(t);
    return out;
  }

  /** 쪽 조각들의 칸을 모은 격자(두 쪽에 실린 칸은 한 번만). 물은 쪽에 그 표가 없으면 null. */
  grid(ref: TableRef): Grid | null {
    return joinGrid(this.byRef(ref));
  }

  /** 점(쪽 px)이 든 표와 칸 모두(바깥 표부터, 깊이 차례). */
  hits(page: number, x: number, y: number): Hit[] {
    const out: Hit[] = [];
    for (const t of this.items.get(page) ?? []) {
      if (!inBox(t, x, y)) continue;
      const cell = t.cells.find((c) => inBox(c, x, y));
      if (cell) out.push({ table: t, cell });
    }
    return out.sort((a, b) => a.table.depth - b.table.depth);
  }

  /** 그 점을 덮는 가장 깊은 표의 칸. 없으면 null. */
  hit(page: number, x: number, y: number): Hit | null {
    const hs = this.hits(page, x, y);
    return hs.length > 0 ? hs[hs.length - 1] : null;
  }

  /** 칸 안 글 자리 → 그 칸(가장 안쪽 표). 칸 밖이거나 그 표를 아직 모르면 null. */
  cellOf(pos: TextPos): { table: TableRef; at: CellAt } | null {
    const last = pos.cell[pos.cell.length - 1];
    if (!last) return null;
    const table: TableRef = { section: pos.section, para: pos.para, cell: pos.cell.slice(0, -1), control: last.control };
    for (const t of this.byRef(table)) {
      const c = t.cells.find((b) => b.start.cell[b.start.cell.length - 1]?.cell === last.cell);
      if (c) return { table: t.at, at: { row: c.row, col: c.col } };
    }
    return null;
  }

  // ---- 칸 선택 ----

  private setSel(sel: CellSel | null, anchor: CellAt | null = null, end: CellAt | null = anchor): void {
    this.selection = sel;
    this.anchor = sel ? anchor : null;
    this.end = sel ? end : null;
  }

  /** 칸 하나를 고른다(합친 칸이면 그 칸 전부). 표를 모르면 아무것도 하지 않는다. */
  selectCell(table: TableRef, at: CellAt): void {
    const g = this.grid(table);
    if (!g) return;
    this.setSel({ table, range: expand(g, rangeOf(at, at)) }, at);
  }

  /** 핵심부 결과의 칸 선택을 그대로 쓴다(닻은 왼쪽 위 칸). null이면 푼다. */
  adopt(sel: CellSel | null): void {
    if (!sel) {
      this.setSel(null);
      return;
    }
    const at = { row: sel.range.top, col: sel.range.left };
    this.setSel({ table: sel.table, range: sel.range }, at, { row: sel.range.bottom, col: sel.range.right });
  }

  /** 칸 선택을 푼다. 커서를 둘 닻 칸을 돌려준다(선택이 없었으면 null). */
  clear(): { table: TableRef; at: CellAt } | null {
    const sel = this.selection;
    const at = this.anchor;
    this.setSel(null);
    return sel && at ? { table: sel.table, at } : null;
  }

  /**
   * 화살표로 칸 선택을 옮긴다. shift면 닻은 두고 끝을 옮기고, 아니면 닻 칸에서 한 칸 옮긴 한 칸 선택이 된다.
   * 칸 선택이 없거나 그 표를 모르면 false(가져가지 않는다).
   */
  key(dir: Dir, shift: boolean): boolean {
    const sel = this.selection;
    const anchor = this.anchor;
    if (!sel || !anchor) return false;
    const g = this.grid(sel.table);
    if (!g) return false;
    if (shift) {
      const r = extend(g, anchor, this.end ?? anchor, dir);
      this.selection = { table: sel.table, range: r.range };
      this.end = r.end;
      return true;
    }
    const range = move(g, expand(g, rangeOf(anchor, anchor)), dir);
    const at = { row: range.top, col: range.left };
    this.setSel({ table: sel.table, range }, at);
    return true;
  }

  // ---- 누르고 끌기 ----

  /** 누른 점(쪽 px)을 기억한다. 칸 선택은 아직 바꾸지 않는다(부르는 쪽이 글 커서를 놓으며 푼다). */
  press(page: number, x: number, y: number): void {
    this.pressed = this.hits(page, x, y);
    this.cellDrag = false;
    this.doubt = null;
  }

  /**
   * 끄는 점(쪽 px, PointerTracker 문턱 뒤). 누른 점과 지금 점을 함께 품는 가장 깊은 표에서 두 칸이 다르면
   * (또는 이번 끌기에서 이미 칸 선택이 됐으면) 칸 선택으로 바꾸고 'cells'를, 아니면 'text'(글 선택 그대로)를 낸다.
   * 누르지 않았으면 null.
   */
  dragTo(page: number, x: number, y: number): 'cells' | 'text' | null {
    const from = this.pressed;
    if (!from) return null;
    const now = this.hits(page, x, y);
    for (let i = from.length - 1; i >= 0; i--) {
      const a = from[i];
      const b = now.find((h) => samePicRef(h.table.at, a.table.at));
      if (!b) continue;
      const same = a.cell.row === b.cell.row && a.cell.col === b.cell.col;
      if (same && !this.cellDrag) return 'text';
      const g = this.grid(a.table.at);
      if (!g) return this.cellDrag ? 'cells' : 'text';
      const start = { row: a.cell.row, col: a.cell.col };
      const end = { row: b.cell.row, col: b.cell.col };
      this.setSel({ table: a.table.at, range: expand(g, rangeOf(start, end)) }, start, end);
      this.cellDrag = true;
      return 'cells';
    }
    return this.cellDrag ? 'cells' : 'text';
  }

  /** 끌기를 마친다. */
  release(): void {
    this.pressed = null;
    this.cellDrag = false;
  }

  // ---- 칠하기 ----

  /** 고른 칸의 네모(쪽마다 그 쪽에 실린 칸만, 쪽 px). */
  boxes(): CellPaint[] {
    const sel = this.selection;
    if (!sel) return [];
    const out: CellPaint[] = [];
    for (const t of this.byRef(sel.table))
      for (const c of t.cells) if (touches(c, sel.range)) out.push({ page: t.page, x: c.x, y: c.y, w: c.w, h: c.h });
    return out;
  }
}
