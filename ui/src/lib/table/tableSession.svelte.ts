// 탭마다 하나씩 두는 표 상태: 보이는 쪽의 표 목록과 칸 선택(닻·범위), 누르고 끌어 칸 고르기.
// 화면 부품·앱에 기대지 않는다(백엔드·문서만 받는다). 묻기·버리기 규칙은 그림 세션(PictureSession)과 같다.
// 쪽을 넘는 표는 같은 표(`at`이 같다)가 쪽마다 따로 오고, 글줄 단위로 나뉜 표는 같은 칸이 두 쪽에 모두 실릴 수 있다.
import { followTable, shiftRef } from '../edit/follow';
import { BackendError } from '../backend';
import { samePicRef } from '../picture/pictureSession.svelte';
import { TABLES_PAGES_MAX } from '../protocol';
import type { Backend, CellAt, CellRange, CellSel, ControlShift, DocId, DocTables, EditCmd, EditResult, TableCellBox, TableItem, TableRef, TextPos } from '../protocol';
import { cellAt, expand, extend, joinGrid, move, rangeOf, type Dir, type Grid } from './grid';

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

/** 그 점에서 이 표 위에 글상자가 놓였는가. */
const isOver = (t: TableItem, px: number, py: number) => t.over.some(([x, y, w, h]) => inBox({ x, y, w, h }, px, py));

const sameRange = (a: CellRange, b: CellRange) => a.top === b.top && a.left === b.left && a.bottom === b.bottom && a.right === b.right;

/** 칸의 표 정보를 기다리는 가장 긴 때(ms). 이보다 늦으면 그 글쇠는 버린다(줄이 오래 멈추지 않게). */
export const KNOWN_WAIT_MS = 2000;

const touches = (c: TableCellBox, r: CellRange) =>
  c.row <= r.bottom && c.row + c.rowSpan - 1 >= r.top && c.col <= r.right && c.col + c.colSpan - 1 >= r.left;

/** 어느 일이 남긴 고르기. `n`은 그 일의 차례(누른 차례)다. */
interface Mark {
  n: number;
  sel: CellSel | null;
  anchor: CellAt | null;
  /** Shift+화살표로 움직이는 끝 칸. */
  end: CellAt | null;
  /**
   * 고르기가 있었는데 문서가 바뀌며 사라졌거나, 표를 읽지 못해 끈 칸을 고르지 못했다(사용자가 푼 것이 아니다). 그때까지 받은 번호다: 그
   * 앞에 누른 일은 고르기가 있는 줄 알고 누른 것이고, 뒤에 누른 일은 없는 것을 보고 누른 것이다.
   */
  lost?: number;
}
const NONE: Omit<Mark, 'n'> = { sel: null, anchor: null, end: null };

/** 두 자리가 같은 칸 안인가. */
export const sameCell = (a: TextPos, b: TextPos): boolean =>
  a.section === b.section &&
  a.para === b.para &&
  a.cell.length === b.cell.length &&
  a.cell.every((s, i) => s.control === b.cell[i].control && s.cell === b.cell[i].cell && (i === a.cell.length - 1 || s.para === b.cell[i].para));

/** 쪽 px의 점. */
export interface Point {
  page: number;
  x: number;
  y: number;
}
/** 남겨 두는 자취의 수. 줄이 멈춘 동안 이보다 많이 눌렀으면 가장 앞선 일은 고르기를 잃는다(하지 않고 알린다). */
const MARKS_MAX = 100;

/** 표의 자리를 옮긴다(칸의 처음과 끝도). */
const moveBox = (c: TableCellBox, at: TableRef): TableCellBox => {
  const to = (p: TextPos): TextPos => ({ section: at.section, para: at.para, offset: p.offset, cell: [...at.cell, { ...p.cell[p.cell.length - 1], control: at.control }] });
  return { ...c, start: to(c.start), end: to(c.end) };
};
const moveTable = (t: TableItem, at: TableRef): TableItem => (samePicRef(at, t.at) ? t : { ...t, at, cells: t.cells.map((c) => moveBox(c, at)) });
const moveHit = (h: Hit, at: TableRef): Hit => (samePicRef(at, h.table.at) ? h : { table: moveTable(h.table, at), cell: moveBox(h.cell, at) });

/** `r`의 자리마다 칸을 아는가. */
export const covered = (g: Grid, r: CellRange): boolean => {
  for (let row = r.top; row <= r.bottom; row++) for (let col = r.left; col <= r.right; col++) if (!cellAt(g, row, col)) return false;
  return true;
};

/** `list`를 `n`개씩 차례로 묻고 답을 이어 준다. */
export async function inParts<T, R>(list: T[], n: number, ask: (some: T[]) => Promise<R[]>): Promise<R[]> {
  const out: R[] = [];
  for (let i = 0; i < list.length; i += n) out.push(...(await ask(list.slice(i, i + n))));
  return out;
}

export const pagesFrom = (lo: number, hi: number): number[] => Array.from({ length: hi - lo + 1 }, (_, i) => lo + i);

/** 표 하나에서 아는 것. `items`는 읽은 쪽들의 표 모두, `pages`는 그 쪽들. */
export interface Known {
  grid: Grid;
  locked: boolean;
  items: TableItem[];
  pages: Set<number>;
}

export class TableSession {
  /** 쪽 번호 → 그 쪽의 표(바깥 표가 먼저). 물은 쪽만 있다. */
  items = $state.raw<Map<number, TableItem[]>>(new Map());
  private shown = $state.raw<CellSel | null>(null);
  private shownAnchor = $state.raw<CellAt | null>(null);
  /** 목록이 온 문서 수정 번호(핵심부가 준 값). 아직 없으면 -1. */
  revision = $state(-1);

  private readonly backend: Backend;
  private readonly docId: DocId;
  /** 칸 고르기의 자취(누른 차례). 맨 뒤의 것이 화면에 보인다. */
  private marks: Mark[] = [];
  /** 마지막으로 준 번호. */
  private count = 0;
  /** 줄에 선 일에 마지막으로 준 번호. */
  private taken = 0;
  /** 지금 그 일의 눈으로 보고 있다(`asOf`). */
  private now: number | null = null;
  /** 고르기를 바꿀 수 있는 줄의 일 수(`comes`). */
  private pending = 0;
  /** 가진 목록이 옛것이다: 표의 줄과 칸이 달라졌거나 어떻게 달라졌는지 모른다. */
  private outdated = false;
  /** 마지막으로 원한 쪽(보이는 쪽 ±1). */
  private wanted: number[] = [];
  /** 마지막으로 물은 편집 세션 수정 번호. */
  private askedRev: number | null = null;
  /** 목록 요청 세대. 수정 번호가 바뀌어 다시 물으면 오른다(늦은 응답을 버린다). */
  private gen = 0;
  private asking = new Set<number>();
  /** 누른 점. 누르지 않았으면 null. */
  private start: Point | null = null;
  /** 누른 점이 든 표들(바깥부터). 아직 모르면(누르지 않았거나 가진 목록이 옛것이다) null. */
  private pressed: Hit[] | null = null;
  /** 이번 끌기에서 칸 선택이 시작됐는가. */
  private cellDrag = false;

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
    this.askMissing();
  }

  private askMissing(): void {
    const missing = this.wanted.filter((p) => !this.items.has(p) && !this.asking.has(p));
    if (missing.length > 0) void this.fetch(missing, this.gen, false);
  }

  /** 고른 칸이 놓인 쪽들(가진 목록에서, 한 요청이 싣는 만큼만). 고르지 않았거나 그 표를 모르면 빈 목록. */
  private pickedPages(): number[] {
    const sel = this.marks[this.marks.length - 1]?.sel;
    if (!sel) return [];
    const { top, bottom } = sel.range;
    const on = this.byRef(sel.table).filter((t) => t.cells.some((c) => c.row <= bottom && c.row + c.rowSpan > top));
    return on.map((t) => t.page).slice(0, TABLES_PAGES_MAX);
  }

  /** 통째로 다시 물을 쪽: 원하는 쪽과, 화면 밖이어도 고른 칸이 놓인 쪽과 그 앞뒤(고친 만큼 표가 밀린다. 한 요청이 싣는 만큼만). */
  private pagesToReload(): number[] {
    const homes = this.pickedPages();
    const near = new Set([...homes, ...homes.flatMap((p) => [p + 1, p - 1])].filter((p) => p >= 0));
    return [...new Set([...this.wanted, ...[...near].slice(0, TABLES_PAGES_MAX)])].sort((a, b) => a - b);
  }

  /** 통째로 다시 묻는 요청이 오가는 중인가. */
  private reloading = false;
  /** 마지막으로 통째로 물은 것이 실패했다. */
  private failed = false;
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
    this.failed = false;
    try {
      await this.fetch(this.pagesToReload(), this.gen, true);
    } finally {
      this.reloading = false;
      if (this.reloadAgain) {
        this.reloadAgain = false;
        void this.runReload();
      } else {
        // 묻는 동안 옛 목록에 있던 쪽으로 넘겼으면 그 쪽은 새 목록에 없다.
        if (!this.failed) this.askMissing();
        this.settle(false);
      }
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
        this.failed = replace;
        // 문서가 닫히는 중 따위: 기다리던 글쇠는 버린다.
        this.settle(true);
      }
      return;
    }
    if (gen !== this.gen) return;
    for (const p of pages) this.asking.delete(p);
    // 지금 가진 것보다 낮은 수정 번호의 답은 옛 답이다.
    if (got.some((r) => r.revision < this.revision)) return;
    // 그사이 문서가 바뀌었다: 다른 쪽의 표는 옛것이므로 섞지 않고 모두 다시 묻는다.
    if (!replace && this.items.size > 0 && got.some((r) => r.revision > this.revision)) return this.reload();
    const homes = this.pickedPages();
    const next = replace ? new Map<number, TableItem[]>() : new Map(this.items);
    for (const r of got) {
      for (const pg of r.pages) next.set(pg.page, pg.tables);
      this.revision = Math.max(this.revision, r.revision);
    }
    this.items = next;
    if (replace) this.outdated = false;
    // 묻지 않은 쪽의 표는 없어진 것이 아니다: 놓였던 쪽을 모두 다시 물었는데도 없을 때만 고르기를 버린다.
    if (replace || homes.length === 0) this.resolve(homes.length > 0 && homes.every((p) => next.has(p)));
    this.settle(false);
  }

  // ---- 표 정보 기다리기 ----

  private waiters: { known: () => boolean; rev: number; done: (ok: boolean) => void }[] = [];

  /**
   * 칸 안 글 자리 `pos`의 표를 알 때까지 기다린다(줄을 막 넣어 목록을 다시 묻는 중 따위). 알면 true. 편집 세션 수정 번호
   * `rev`까지의 목록이 왔는데도(오가는 요청 없이) 모르거나, 묻기가 실패하거나, `maxMs`가 지나면 false.
   */
  whenKnown(pos: TextPos, rev: number, maxMs = KNOWN_WAIT_MS): Promise<boolean> {
    return pos.cell.length === 0 ? Promise.resolve(false) : this.when(() => this.cellOf(pos) !== null, rev, maxMs);
  }

  /** 표 `ref`의 칸들을 알 때까지 기다린다(`whenKnown`과 같다). */
  whenTable(ref: TableRef, rev: number): Promise<boolean> {
    return this.when(() => this.byRef(ref).length > 0, rev);
  }

  /** 가진 목록을 믿을 수 있을 때까지 기다린다(되돌린 뒤 새 목록이 오는 중 따위. `whenKnown`과 같다). */
  whenFresh(rev: number): Promise<boolean> {
    return this.when(() => true, rev);
  }

  /**
   * 기다려도 알지 못한(`whenKnown`·`whenTable`이 false) 까닭이 목록이 늦어서인가: 가진 목록이 수정 번호 `rev`의 문서보다 옛것이라 같은
   * 순번이 딴 칸일 수 있다.
   */
  behind(rev: number): boolean {
    return this.outdated || this.revision < rev;
  }

  /** 가진 목록이 옛것이라 새 목록을 기다리는 중이다(표의 줄과 칸이 바뀌었거나 순번이 어떻게 됐는지 모른다). */
  get stale(): boolean {
    return this.outdated;
  }

  private when(test: () => boolean, rev: number, maxMs = KNOWN_WAIT_MS): Promise<boolean> {
    const known = () => !this.outdated && test();
    if (known()) return Promise.resolve(true);
    return new Promise((resolve) => {
      const w = {
        known,
        rev,
        done: (ok: boolean) => {
          clearTimeout(timer);
          this.waiters = this.waiters.filter((x) => x !== w);
          resolve(ok);
        },
      };
      const timer = setTimeout(() => w.done(false), maxMs);
      this.waiters.push(w);
      // 앞서 묻기가 실패했으면 올 답이 없다: 다시 묻는다.
      if (this.failed) this.reload();
      this.settle(false);
    });
  }

  /** 기다리는 것들을 푼다: 표를 알게 됐으면 true, 실패했거나 최신 목록에도 없으면 false. 아직이면 그대로 둔다. */
  private settle(failed: boolean): void {
    const busy = this.reloading || this.asking.size > 0;
    for (const w of [...this.waiters]) {
      if (w.known()) w.done(true);
      else if (failed || (!busy && !this.outdated && this.revision >= w.rev)) w.done(false);
    }
  }

  // ---- 문서가 바뀌었다 ----

  /** 순번이 어떻게 달라졌는지 모른다(되돌리기·다시 하기): 칸 고르기를 풀고, 새 목록이 올 때까지 가진 목록을 믿지 않는다. */
  forget(): void {
    this.pressed = null;
    this.cellDrag = false;
    this.marks = this.marks.map((m) => (m.sel ? this.gone(m.n) : m));
    this.show();
    this.doubtItems();
  }

  /** 오가던 목록 요청을 버리고, 새 목록이 올 때까지 가진 것은 그리는 데만 쓴다. */
  private doubtItems(): void {
    this.gen++;
    this.asking.clear();
    this.outdated = true;
  }

  /** 고침 하나가 나갔다: 목록이 다시 오기 전에 고른 자리와 아는 표를 맞춘다. 어디로 갔는지 모르는 표의 고르기는 푼다. */
  follow(cmds: readonly EditCmd[], result: EditResult): void {
    this.relocate((ref) => followTable(ref, cmds, result));
  }

  /** 그림이나 쪽 컨트롤이 들어오거나 빠져 순번이 밀렸다(`follow`와 같다). */
  shift(shift: ControlShift): void {
    this.relocate((ref) => shiftRef(ref, shift));
  }

  private relocate(where: (ref: TableRef) => TableRef | null): void {
    let moved = false;
    const seen = new Map<string, TableRef | null>();
    const to = (ref: TableRef): TableRef | null => {
      const k = JSON.stringify(ref);
      let at = seen.get(k);
      if (at === undefined) seen.set(k, (at = where(ref)));
      if (!at || !samePicRef(at, ref)) moved = true;
      return at;
    };
    const marks = this.marks.map((m): Mark => {
      const table = m.sel && to(m.sel.table);
      return !m.sel || (table && samePicRef(table, m.sel.table)) ? m : table ? { ...m, sel: { ...m.sel, table } } : this.gone(m.n);
    });
    const items = new Map([...this.items].map(([page, list]) => [page, list.map((t) => ({ t, at: to(t.at) }))]));
    const pressed = this.pressed?.map((h) => ({ h, at: to(h.table.at) }));
    if (!moved) return;
    const was = this.outdated;
    this.doubtItems();
    // 모두 어디로 갔는지 알면 옮긴 목록을 그대로 믿는다.
    this.outdated = was || [...items.values()].some((l) => l.some((x) => !x.at));
    this.items = new Map([...items].map(([page, l]) => [page, l.map(({ t, at }) => (at ? moveTable(t, at) : t))]));
    // 어디로 갔는지 모르는 표를 눌렀으면 새 목록에서 누른 점으로 다시 찾는다(`dragTo`).
    const hits = pressed?.flatMap(({ h, at }) => (at ? [moveHit(h, at)] : [])) ?? [];
    this.pressed = pressed && hits.length === pressed.length ? hits : null;
    this.marks = marks;
    this.show();
  }

  /** 새 목록으로 칸 선택을 다시 잡는다. 범위가 표 밖이면 버린다. 표가 목록에 없으면 놓였던 쪽을 물었을(`asked`) 때만 버린다. */
  private resolve(asked: boolean): void {
    const m = this.marks[this.marks.length - 1];
    if (!m?.sel) return;
    const g = this.grid(m.sel.table);
    if (!g && !asked) return;
    const r = m.sel.range;
    const range = g && r.bottom < g.rows && r.right < g.cols ? expand(g, r) : null;
    if (range && sameRange(range, r)) return;
    this.marks[this.marks.length - 1] = range ? { ...m, sel: { table: m.sel.table, range } } : this.gone(m.n);
    this.show();
  }

  // ---- 표 하나를 새로 읽기 ----

  /** 그 쪽들의 표를 핵심부에 바로 묻는다(가진 목록은 바꾸지 않는다). */
  itemsOn(pages: number[]): Promise<TableItem[]> {
    return inParts(pages, TABLES_PAGES_MAX, async (some) => (await this.backend.tables(this.docId, some)).pages.flatMap((p) => p.tables));
  }

  /**
   * 표 하나를 `want`가 정한 칸까지 읽는다(줄의 제 차례에 부른다). 가진 목록이 수정 번호 `rev`의 것이고 그 칸을 다 알면 그것을
   * 쓰고, 아니면 아는 쪽(모르면 `page`)부터 앞뒤로 넓혀 묻는다(긴 표는 화면 밖 쪽의 칸을 모른다). 못 찾으면 null.
   */
  async know(ref: TableRef, want: (g: Grid) => CellRange, rev: number, page: number): Promise<Known | null> {
    const near = this.byRef(ref);
    const fresh = this.revision === rev && !this.outdated;
    let items = fresh ? [...this.items.values()].flat() : [];
    let pages = fresh ? [...this.items.keys()] : [];
    const parts = () => items.filter((t) => samePicRef(t.at, ref));
    const enough = () => {
      const g = joinGrid(parts());
      return !!g && covered(g, want(g));
    };
    if (!enough()) {
      const seen = near.length > 0 ? near.map((t) => t.page) : [page];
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
        const has = (from: number, to: number) => more.some((t) => t.page >= from && t.page <= to && samePicRef(t.at, ref));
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

  /** 그 점에서 표 위에 글상자가 놓였는가. */
  boxed(page: number, x: number, y: number): boolean {
    return (this.items.get(page) ?? []).some((t) => isOver(t, x, y));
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

  /** 바꾸는 일의 번호로 적는다. 사용자가 바로 바꾼 것은 새 번호고, 그사이 줄에 선 일이 없으면 앞의 것을 갈음한다(끌기). */
  private setSel(sel: CellSel | null, anchor: CellAt | null = null, end: CellAt | null = anchor): void {
    const mark = sel ? { sel, anchor, end } : NONE;
    if (this.now !== null) return this.put({ ...mark, n: this.now });
    const last = this.marks[this.marks.length - 1];
    if (last && last.n > this.taken) this.marks.pop();
    this.put({ ...mark, n: ++this.count });
  }

  /** 제 번호 자리에 끼운다: 뒤에 누른 것보다 앞이다. */
  private put(m: Mark): void {
    let i = this.marks.length;
    while (i > 0 && this.marks[i - 1].n > m.n) i--;
    this.marks.splice(i, 0, m);
    if (this.marks.length > MARKS_MAX) this.marks.splice(0, 2, this.gone(this.marks[0].n));
    this.show();
  }

  /** 맨 뒤의 고르기를 화면에 보인다. */
  private show(): void {
    const m = this.marks[this.marks.length - 1] ?? NONE;
    this.shown = m.sel;
    this.shownAnchor = m.anchor;
  }

  /** 번호 `n`까지의 일이 남긴 고르기. */
  private markAt(n: number): Omit<Mark, 'n'> {
    for (let i = this.marks.length - 1; i >= 0; i--) if (this.marks[i].n <= n) return this.marks[i];
    return NONE;
  }

  /** 지금 듣는 일의 고르기(`asOf` 안이면 그 일의 것, 아니면 화면의 것). */
  private mark(): Omit<Mark, 'n'> {
    return this.markAt(this.now ?? Infinity);
  }

  /** 칸 선택. 글 선택과 배타다(하나가 생기면 부르는 쪽이 다른 것을 푼다). */
  get selection(): CellSel | null {
    return this.now === null ? this.shown : this.mark().sel;
  }

  /** 칸 선택의 닻(Shift+화살표·끌기에서 움직이지 않는 칸). 선택이 없으면 null. */
  get anchor(): CellAt | null {
    return this.now === null ? this.shownAnchor : this.mark().anchor;
  }

  /**
   * 줄에 서서 제 차례에 할 일의 번호를 받는다. 누른 때 받아 두면 제 차례에 `seen`으로 그때 볼 고르기를 안다: 앞선 일이 뒤늦게
   * 고른 칸은 보이고, 뒤에 누른 것은 보이지 않는다.
   */
  moment(): number {
    return this.now ?? (this.taken = ++this.count);
  }

  /** 그 일이 갈음할 칸들. 앞선 일이 모두 끝난 제 차례에 묻는다. */
  seen(n: number): CellSel | null {
    return this.markAt(n).sel;
  }

  /** `seen(n)`의 닻 칸(Esc가 커서를 두는 칸). 고르기가 없으면 null. */
  anchorAt(n: number): CellAt | null {
    return this.markAt(n).anchor;
  }

  /** 그 일이 볼 고르기가 누른 뒤에 사라졌는가(`Mark.lost`). 그러면 커서 자리에 대신 하지 않고 알린다. */
  lostAt(n: number): boolean {
    return n <= (this.markAt(n).lost ?? -1);
  }

  /** 번호 `n`의 일이 고르려던 칸을 끝내 알지 못했다. */
  lose(n: number): void {
    this.put(this.gone(n));
  }

  private gone(n: number): Mark {
    return { ...NONE, n, lost: this.count };
  }

  /** 지금 듣는 일(`asOf` 안)을 누른 뒤에 글을 치거나 다른 것을 눌렀는가. */
  get passed(): boolean {
    return this.now !== null && this.count > this.now;
  }

  /** `f` 안에서 읽고 바꾸는 고르기를 그 일의 것으로 한다(기다리지 않는 일만). */
  asOf<T>(n: number, f: () => T): T {
    const was = this.now;
    this.now = n;
    try {
      return f();
    } finally {
      this.now = was;
    }
  }

  /** 그 일이 끝나며 고른 칸(닻은 왼쪽 위 칸). null이면 푼다. 뒤에 다른 칸을 눌렀으면 누른 것이 그대로 보인다. */
  choose(n: number, sel: CellSel | null): void {
    this.asOf(n, () => this.adopt(sel));
  }

  /** 줄에 선 일이 고르기를 바꿀 수 있다(칸 붙이기, 표 명령, F5): 지금 보이는 고르기로 글쇠의 뜻을 정하지 못한다. */
  get coming(): boolean {
    return this.now === null && this.pending > 0;
  }

  /** 고르기를 바꿀 수 있는 일이 끝날 때까지 `coming`이다. */
  comes<T>(p: Promise<T>): Promise<T> {
    this.pending++;
    const end = () => void this.pending--;
    p.then(end, end);
    return p;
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
    const { sel, anchor: at } = this.mark();
    this.setSel(null);
    return sel && at ? { table: sel.table, at } : null;
  }

  /**
   * 화살표로 칸 선택을 옮긴다. shift면 닻은 두고 끝을 옮기고, 아니면 닻 칸에서 한 칸 옮긴 한 칸 선택이 된다.
   * 칸 선택이 없거나 그 표를 모르면 false(가져가지 않는다).
   */
  key(dir: Dir, shift: boolean): boolean {
    const { sel, anchor, end } = this.mark();
    if (!sel || !anchor) return false;
    const g = this.grid(sel.table);
    if (!g) return false;
    if (shift) {
      const r = extend(g, anchor, end ?? anchor, dir);
      this.setSel({ table: sel.table, range: r.range }, anchor, r.end);
      return true;
    }
    const range = move(g, expand(g, rangeOf(anchor, anchor)), dir);
    const at = { row: range.top, col: range.left };
    this.setSel({ table: sel.table, range }, at);
    return true;
  }

  // ---- 누르고 끌기 ----

  /** 점이 든 표들. 표 위에 놓인 글상자를 눌렀으면 그 표는 누르지 않은 것이다: 끌면 상자의 글을 고른다. */
  private under({ page, x, y }: Point): Hit[] {
    return this.hits(page, x, y).filter((hit) => !isOver(hit.table, x, y));
  }

  /** 누른 점(쪽 px)을 기억한다. 칸 선택은 아직 바꾸지 않는다(부르는 쪽이 글 커서를 놓으며 푼다). */
  press(page: number, x: number, y: number): void {
    this.start = { page, x, y };
    this.pressed = this.outdated ? null : this.under(this.start);
    this.cellDrag = false;
  }

  /** 누른 표들(`from`) 가운데 이 점도 품는 가장 깊은 것에서, 두 점의 칸과 그 사이의 범위. */
  private span(from: Hit[], { page, x, y }: Point): { from: Hit; one: boolean; sel: CellSel; start: CellAt; end: CellAt } | null {
    const now = this.hits(page, x, y);
    for (let i = from.length - 1; i >= 0; i--) {
      const a = from[i];
      const b = now.find((h) => samePicRef(h.table.at, a.table.at));
      const g = b && this.grid(a.table.at);
      if (!g) continue;
      const start = { row: a.cell.row, col: a.cell.col };
      const end = { row: b.cell.row, col: b.cell.col };
      return { from: a, one: start.row === end.row && start.col === end.col, sel: { table: a.table.at, range: expand(g, rangeOf(start, end)) }, start, end };
    }
    return null;
  }

  /**
   * 끄는 점(쪽 px, PointerTracker 문턱 뒤). 누른 점과 지금 점을 함께 품는 가장 깊은 표에서 두 칸이 다르면
   * (또는 이번 끌기에서 이미 칸 선택이 됐으면) 칸 선택으로 바꾸고 'cells'를, 아니면 'text'(글 선택 그대로)를 낸다.
   * 가진 목록이 옛것이면 같은 번호가 다른 표일 수 있으므로 고르지 않고 누른 점을 준다: 새 목록이 온 뒤 `chooseDrag`로 정한다.
   * 누르지 않았으면 null.
   */
  dragTo(page: number, x: number, y: number): 'cells' | 'text' | Point | null {
    if (!this.start) return null;
    if (this.outdated) return this.start;
    this.pressed ??= this.under(this.start);
    const s = this.span(this.pressed, { page, x, y });
    if (!s) return this.cellDrag ? 'cells' : 'text';
    if (s.one && !this.cellDrag) return 'text';
    this.setSel(s.sel, s.start, s.end);
    this.cellDrag = true;
    return 'cells';
  }

  /**
   * 미뤄 둔 끌기(`dragTo`)를 정한다: 칸을 넘었으면 `n`의 일로 칸들을 고르고 누른 칸의 처음을, 글 끌기거나 아직 모르면 null을 준다. 아직
   * 그 끌기(`from`)를 하는 중이면 이어지는 점도 칸 고르기다.
   */
  chooseDrag(n: number, from: Point, to: Point): TextPos | null {
    const s = this.outdated ? null : this.span(this.under(from), to);
    if (!s || s.one) return null;
    if (this.start === from) this.cellDrag = true;
    this.asOf(n, () => this.setSel(s.sel, s.start, s.end));
    return s.from.cell.start;
  }

  /** 끌어 고른 표에서 누른 칸의 처음. */
  get pressedAt(): TextPos | null {
    const sel = this.shown;
    return this.pressed?.find((h) => sel && samePicRef(h.table.at, sel.table))?.cell.start ?? null;
  }

  /** 끌기를 마친다. */
  release(): void {
    this.start = null;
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
