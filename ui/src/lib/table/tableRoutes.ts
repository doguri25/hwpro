// 표 고치기를 화면에 잇는 갈래(문서 보기·편집면·앱이 부른다): 표 도구를 띄울지, 표 명령 보내기와 결과 받기,
// 한컴 글쇠 의도 처리, 금 끌기 결과 보내기. 부품을 모른다: 편집 세션·표 세션과 알림 고리(`TableHost`)만 받는다.
import { BackendError } from '../backend';
import type { EditorSession } from '../edit/editor.svelte';
import { holdTurn } from '../edit/holdTurn';
import { BOX_TEXT, noObjectsIn, ZONE_TEXT } from '../edit/zoneText';
import type { CellAt, CellRange, CellSel, EditCmd, TableCellBox, TableItem, TableRef, TextPos } from '../protocol';
import { cellAt, joinGrid, rowHeights, type Grid } from './grid';
import type { LineCmd, Listed } from './lineDrag';
import type { SeatCmd } from './seatDrag';
import { parseTableCmdParts, rowSay, toEdit, type TableCmd, type TableGroup } from './tableCmds';
import { BY_LIST, type TableIntent } from './tableKeys';
import { covered, sameCell, sameTableRef, type Known, type TableSession } from './tableSession.svelte';
import { announceText, TABLE_TEXT, tableErrorText } from './tableText';

/** 표 갈래가 쓰는 것(탭마다 하나. 문서 보기가 만든다). */
export interface TableHost {
  editor: EditorSession;
  tables: TableSession;
  /** 글귀 알림(읽어 주기·오류 글). `done`은 한 일을 알리는 글. */
  say: (msg: string, done?: boolean) => void;
  /** 표 글귀가 없는 거절(잠김 따위): 다른 고침 거절과 같은 길로 알린다. */
  rejected: (e: BackendError) => void;
  /** 입력 막대를 명령 방식으로 열고 글을 채운다(`/나누기 `). */
  openBar?: (text: string) => void;
  /** 입력 막대를 명령 방식으로 열고 넣기·지우기 목록만 보인다(Alt+Insert·Alt+Delete). */
  openList?: (group: TableGroup) => void;
}

/** 표의 쪽 조각 하나에 모든 쪽의 칸을 모은 것(도구·명령이 표 전체를 보게). 물은 쪽에 없으면 null. */
export function wholeTable(tables: TableSession, ref: TableRef): TableItem | null {
  const part = tables.byRef(ref)[0];
  const g = tables.grid(ref);
  return part && g ? { ...part, cells: g.cells } : null;
}

/** 커서를 품은 가장 안쪽 표(모든 쪽의 칸을 모은 것). 표 밖이거나 그 표를 아직 모르면 null. */
export function caretTable(tables: TableSession, caret: TextPos | null): TableItem | null {
  const c = caret ? tables.cellOf(caret) : null;
  return c ? wholeTable(tables, c.table) : null;
}

/** 표 도구가 다룰 표: 칸 선택이 있으면 그 표, 없으면 커서를 품은 표. 둘 다 없으면 null. */
export function toolTarget(tables: TableSession, caret: TextPos | null): { table: TableItem; selection: CellSel | null } | null {
  const sel = tables.selection;
  if (sel) {
    const t = wholeTable(tables, sel.table);
    if (t) return { table: t, selection: sel };
  }
  const t = caretTable(tables, caret);
  return t ? { table: t, selection: null } : null;
}

/**
 * 표 도구를 띄우는가. 앞섬은 그림 > 글자 > 표다(그림이 골라졌거나 글 선택이 있으면 그쪽 도구가 뜬다).
 * 치는 중·끄는 중·입력 막대에 초점이 있을 때도 숨긴다.
 */
export function toolVisible(s: {
  picture: boolean;
  textSel: boolean;
  typing: boolean;
  dragging: boolean;
  suspended: boolean;
  target: boolean;
}): boolean {
  return s.target && !s.picture && !s.textSel && !s.typing && !s.dragging && !s.suspended;
}

/** 도구 띠의 닻: 표가 실린 쪽 조각 가운데 칸 선택의 닻 칸이나 커서 칸이 실린 것(없으면 첫 조각). 쪽 px. */
export function toolAnchorPart(tables: TableSession, table: TableRef, at: CellAt | null): TableItem | null {
  const parts = tables.byRef(table);
  if (at) {
    const p = parts.find((t) => t.cells.some((c) => c.row === at.row && c.col === at.col));
    if (p) return p;
  }
  return parts[0] ?? null;
}

/** 보낼 표 명령과 알릴 글, 거절 글에 쓸 표 크기. */
interface Made {
  cmd: EditCmd;
  say: string | null;
  size?: { rows?: number; cols?: number };
  /** 끝난 뒤 커서가 보이게 화면을 넘긴다. */
  show?: true;
}

/**
 * 줄의 제 차례에 `make`로 표 명령을 만들어 혼자 보내고, 답을 받을 때까지 줄을 붙든다. 거절이면 표 글귀(줄 하나뿐 표·좁아짐·부작용
 * 따위)로 알리고, 표 글귀가 없는 거절(잠김 등)은 다른 고침 거절과 같은 길(`rejected`)로 보낸다. 결과의 칸 선택은 그 일(`n`)이 고른
 * 것이 된다(없으면 옛 선택을 버린다. 그사이 다른 칸을 눌렀으면 누른 것이 보인다). 커서를 지키는 답(금 옮기기·줄 높이·같게·제목 줄)이면
 * 칸 선택도 그대로 둔다. 표를 옮기면 커서는 있던 칸의 있던 글자를 따라가고 칸은 고르지 않는다: 이어 친 글쇠가 표 전체를 합치거나
 * 비우지 않는다. 수정 번호가 그대로면 `say` 대신 바뀐 것이 없다고 알린다. 보냈으면 true.
 */
async function send(host: TableHost, n: number, make: () => Promise<Made | null>, moves = false): Promise<boolean> {
  const { editor: ed, tables } = host;
  let ok = false;
  await tables.comes(
    holdTurn(ed, async (put) => {
      const m = await make();
      if (!m) return;
      // 글을 조합하다 지우고 탭을 다녀오면 편집 세션의 번호가 핵심부보다 낮다. 표 목록의 번호는 핵심부의 것이다.
      const from = Math.max(ed.revision, tables.revision);
      const moved = m.cmd.kind === 'TableMove';
      const out = await put([m.cmd], moved);
      ok = out.result !== null;
      if (ed.left) return;
      if (out.error) {
        const text = tableErrorText(out.error.code, { cmdKind: m.cmd.kind, ...m.size });
        if (text) host.say(text);
        else host.rejected(out.error);
        return;
      }
      const r = out.result;
      if (!r) return;
      if (!r.keepCaret) tables.choose(n, moved ? null : r.cells);
      const same = m.say === announceText.rowLowered ? announceText.rowKept : announceText.unchanged;
      if (m.say) host.say(r.revision === from ? same : m.say, true);
      // 손잡이는 놓은 자리가 이미 보인다. 막대로 옮긴 표는 화면 밖으로 나갔을 수 있다.
      const at = ed.caret;
      if (moved && m.show && at) return () => void ed.caretAt(at.pos, at.zone, false, at.after);
    }, { moves }),
  );
  return ok;
}

/** 표 명령 하나를 그대로 보낸다(`send`). */
export function sendTable(host: TableHost, cmd: EditCmd, say: string | null): Promise<boolean> {
  return send(host, host.tables.moment(), async () => ({ cmd, say }));
}

/**
 * 커서(`here`)가 칸 안인데 표 세션이 그 표를 아직 모르면(줄을 막 넣어 목록을 다시 묻는 중 따위) 알 때까지 기다린다.
 * 표 밖이거나(기다릴 것이 없다) 이미 알면 곧바로 true. 바뀐 표를 끝내 읽지 못했으면(오류·늦음) false이고, 부르는 쪽은 가진 목록으로
 * 아무것도 하지 않는다: 같은 순번이 딴 칸일 수 있다.
 */
export async function cellReady(host: TableHost, here: TextPos | null): Promise<boolean> {
  // 머리말·꼬리말·각주·글상자 자리도 `cell`이 있지만 표가 아니다: 오지 않을 표 정보를 기다리지 않는다. 글상자 안의 표는 안다.
  if (!here || here.cell.length === 0 || (host.editor.zoneKind && !host.editor.inCell)) return true;
  const rev = host.editor.revision;
  return (await host.tables.whenKnown(here, rev)) || !host.tables.behind(rev);
}

/** 핵심부가 읽기를 거절했으면(문서가 닫히는 중 따위) null. 코드 잘못은 다시 던진다. */
function refused(e: unknown): null {
  if (!(e instanceof BackendError)) throw e;
  return null;
}

/** 줄의 제 차례에 `sel`의 칸들을 지금 문서대로 읽는다. 그 표나 칸이 없거나 읽지 못하면 null. */
export async function readCells(host: TableHost, sel: CellSel): Promise<Known | null> {
  const { tables, editor: ed } = host;
  const known = await tables.know(sel.table, () => sel.range, ed.revision, ed.caret?.rect?.page ?? 0).catch(refused);
  return known && covered(known.grid, sel.range) ? known : null;
}

/** 글상자 안의 표에는 아직 하지 못하는 명령: 표의 자리와 크기, 제목 줄, 캡션. */
const NOT_IN_BOX: ReadonlySet<EditCmd['kind']> = new Set(['TableSet', 'TableMove', 'TableTitle', 'TableCaption']);

/** 커서가 머리말·꼬리말·각주면 까닭을 말하고 true. 그 안에는 아직 표를 넣거나 표의 줄과 칸을 고칠 수 없다. */
function refusedInZone(host: TableHost): boolean {
  const zone = host.editor.zoneKind;
  if (!zone || zone === 'textBox') return false;
  host.say(host.editor.inMarginCell ? ZONE_TEXT.tableShape : noObjectsIn(zone, 'table'));
  return true;
}

/**
 * 막대·도구·글쇠의 표 명령: 줄에서 제 차례가 오면(앞서 온 입력이 끝난 뒤) 그때의 커서·칸 선택·표 정보로 명령을 만들어
 * 보낸다. 그 차례에 표를 아직 모르면 표 정보가 올 때까지 기다린다(그동안 뒤에 온 입력은 줄에서 기다린다). 누른 때 있던 칸 선택이
 * 사라졌거나 바뀐 표를 끝내 읽지 못했으면 하지 않고 알린다. 보냈으면 true.
 */
export function runTable(host: TableHost, cmd: TableCmd): Promise<boolean> {
  const { tables, editor: ed } = host;
  const had = tables.selection !== null;
  const n = tables.moment();
  return send(host, n, async () => {
    if (refusedInZone(host)) return null;
    const caret = ed.caret?.pos ?? null;
    const sel = tables.seen(n);
    const ready = sel ? (await tables.whenTable(sel.table, ed.revision)) || !tables.behind(ed.revision) : await cellReady(host, caret);
    const table = !ready ? null : sel ? wholeTable(tables, sel.table) : caretTable(tables, caret);
    if (sel ? !table : had || tables.lostAt(n)) {
      host.say(ready ? TABLE_TEXT.lost : TABLE_TEXT.late);
      return null;
    }
    const b = toEdit(cmd, { caret, selection: sel, table, ...(table && { parts: tables.byRef(table.at) }) });
    if ('error' in b) {
      host.say(ready ? b.error : TABLE_TEXT.late);
      return null;
    }
    if (table?.inBox && NOT_IN_BOX.has(b.cmd.kind)) {
      host.say(BOX_TEXT.tableSeat);
      return null;
    }
    return { cmd: b.cmd, say: b.say, size: { rows: table?.rows, cols: table?.cols }, show: true };
  }, cmd.name === '줄아래'); // 커서가 새 줄로 간다
}

/** 입력 막대의 표 명령(`/표 3x4` → name `표`, arg `3x4`). 실행했으면 true(막대를 비운다). 표 명령이 아니면 false. */
export async function runBar(host: TableHost, name: string, arg: string): Promise<boolean> {
  const c = parseTableCmdParts(name, arg);
  if (c === null) return false;
  if ('error' in c) {
    host.say(c.error);
    return false;
  }
  return runTable(host, c);
}

/**
 * 목록 `old`에서 끈 금이나 표가 같은 쪽들의 목록 `now`에도 그대로인가. 표의 칸 짜임과 끈 줄 `row`의 높이(null이면 칸 너비)를 견준다. 앞에서 문단이나
 * 표가 늘거나 줄면 같은 번호가 다른 표를 가리킬 수 있으므로, 그 쪽들에 놓인 표의 자리도 모두 같아야 한다.
 */
function sameLine(old: TableItem[], now: TableItem[], table: TableRef, row: number | null): boolean {
  if (old.length !== now.length || !old.every((t, i) => t.page === now[i].page && sameTableRef(t.at, now[i].at))) return false;
  const [a, b] = [old, now].map((list) => {
    const parts = list.filter((t) => sameTableRef(t.at, table));
    const g = joinGrid(parts);
    if (!g) return null;
    return {
      shape: JSON.stringify([g.rows, g.cols, g.cells.map((c) => [c.row, c.col, c.rowSpan, c.colSpan])]),
      sizes: row !== null ? [rowHeights(parts, parts[0].titleRows).get(row) ?? 0] : g.cells.map((c) => c.w),
    };
  });
  return !!a && !!b && a.shape === b.shape && a.sizes.every((v, i) => Math.abs(v - b.sizes[i]) < 0.5);
}

/**
 * 금 끌기를 놓았다: `TableMoveLine`이나 `TableRowHeight` 하나를 보낸다(되돌리기 한 번). 명령의 줄·칸 번호는 누를 때의 목록 `was`에서
 * 읽은 것이다. 제 차례에 문서의 수정 번호가 그것과 다르면 그 쪽들의 표를 다시 물어 견준다: 글을 조합하거나 넣어도 번호는 오르지만 금은
 * 그대로다. 표가 정말 달라졌거나(앞서 보낸 줄 넣기가 이제 끝났다) 다시 읽지 못하면 보내지 않고 까닭을 말한다.
 */
export function lineDrop(host: TableHost, cmd: LineCmd, was: Listed): Promise<boolean> {
  const row = cmd.kind === 'TableRowHeight' ? cmd : null;
  return dropped(host, cmd, was, row?.top ?? null, TABLE_TEXT.lineStale, (now) => (row ? rowSay(now.filter((t) => sameTableRef(t.at, cmd.table)), row.top, row.bottom, row.height) : announceText.widthChanged));
}

/** 표의 손잡이를 놓았다: `TableSet`이나 `TableMove` 하나를 보낸다(`lineDrop`과 같은 규칙). */
export function seatDrop(host: TableHost, cmd: SeatCmd, was: Listed): Promise<boolean> {
  const sizes = cmd.kind === 'TableSet' && (cmd.width !== undefined || cmd.height !== undefined);
  return dropped(host, cmd, was, null, TABLE_TEXT.seatStale, () => (sizes ? announceText.sized : announceText.moved));
}

function dropped(host: TableHost, cmd: LineCmd | SeatCmd, was: Listed, row: number | null, stale: string, say: (now: TableItem[]) => string): Promise<boolean> {
  const { tables, editor: ed } = host;
  return send(host, tables.moment(), async () => {
    const pages = [...was.items.keys()].sort((a, b) => a - b);
    const old = pages.flatMap((p) => was.items.get(p) ?? []);
    const now = ed.revision === was.revision ? old : await tables.itemsOn(pages).catch(refused);
    if (!now || !sameLine(old, now, cmd.table, row)) {
      tables.reload();
      host.say(stale);
      return null;
    }
    return { cmd, say: say(now) };
  });
}

/** 칸 안 글 자리의 (가장 안쪽) 표. */
export const tableAt = (p: TextPos): TableRef => ({ section: p.section, para: p.para, cell: p.cell.slice(0, -1), control: p.cell[p.cell.length - 1].control });

/** 그 범위에 걸친 칸들(줄 우선). */
export const cellsIn = (grid: Grid, r: CellRange): TableCellBox[] =>
  grid.cells
    .filter((c) => c.row <= r.bottom && c.row + c.rowSpan - 1 >= r.top && c.col <= r.right && c.col + c.colSpan - 1 >= r.left)
    .sort((a, b) => a.row - b.row || a.col - b.col);

/** 칸 선택의 칸마다 글 지우기(묶음 하나, 되돌리기 한 번). 빈 칸은 건너뛴다. */
export function clearCellsCmds(grid: Grid, range: CellRange): EditCmd[] {
  const out: EditCmd[] = [];
  for (const c of cellsIn(grid, range)) {
    const s = c.start;
    const e = c.end;
    const empty = s.para === e.para && s.offset === e.offset && JSON.stringify(s.cell) === JSON.stringify(e.cell);
    if (!empty) out.push({ kind: 'DeleteRange', from: s, to: e });
  }
  return out;
}

/**
 * 고른 칸들을 비운 뒤 커서를 둘 곳(`applyBatch`의 `keep`). 커서가 고른 칸에 있으면 그대로 둔다(true). 화살표로 고르기를 옮겼거나 안쪽
 * 표의 칸을 눌러 바깥 칸들을 끌어 커서가 딴 칸에 있으면 고르기의 닻 칸 처음이다: 이어 친 글이 고르지 않은 칸의 글에 끼지 않는다.
 */
export function caretAfterClear(ed: EditorSession, grid: Grid, range: CellRange, anchor: CellAt | null): true | TextPos {
  const here = ed.caret?.pos;
  if (here && cellsIn(grid, range).some((c) => sameCell(c.start, here))) return true;
  return (anchor && cellAt(grid, anchor.row, anchor.col)?.start) ?? true;
}

/** 줄 우선 차례의 다음(1)·앞(-1) 칸. 없으면 null. */
export function stepCell(grid: Grid, cell: TableCellBox, dir: 1 | -1): TableCellBox | null {
  const order = [...grid.cells].sort((a, b) => a.row - b.row || a.col - b.col);
  const i = order.findIndex((c) => c.row === cell.row && c.col === cell.col);
  return i < 0 ? null : (order[i + dir] ?? null);
}

/** 커서 칸(가장 안쪽 표). `at`을 주면 그 자리의 칸. */
function caretCell(host: TableHost, at: TextPos | null = host.editor.caret?.pos ?? null): { table: TableRef; grid: Grid; box: TableCellBox } | null {
  const caret = at;
  const c = caret ? host.tables.cellOf(caret) : null;
  const g = c ? host.tables.grid(c.table) : null;
  const box = c && g ? cellAt(g, c.at.row, c.at.col) : null;
  return c && g && box ? { table: c.table, grid: g, box } : null;
}

/** 고침을 따라가며 커서를 그 자리에 놓는다. 제 차례에 그 자리가 없어졌으면 그대로 둔다. */
function caretTo(ed: EditorSession, pos: TextPos): Promise<void> {
  const f = ed.follow(pos);
  return ed.caretAt(() => f.at()).finally(() => f.release());
}

/**
 * 고른 칸들의 글을 지운다. 어느 표의 어느 칸인지는 제 차례에 본다: 앞선 일이 고른 칸은 지우고, 그사이 표가 밀렸으면 따라가고,
 * 고르기가 사라졌거나 그 칸들을 다시 읽지 못하면 아무것도 지우지 않고 알린다.
 */
async function clearCells(host: TableHost): Promise<void> {
  const { tables, editor: ed } = host;
  const n = tables.moment();
  let clear: (() => Promise<unknown>) | null = null;
  let after: Promise<unknown> = Promise.resolve();
  await ed.inTurn(
    async () => {
      const [sel, anchor] = [tables.seen(n), tables.anchorAt(n)];
      const known = sel && (await readCells(host, sel));
      // 칸 선택은 그대로 둔다(지운 칸들을 이어서 칠하거나 고칠 수 있게).
      if (known) clear = () => ed.applyBatch(clearCellsCmds(known.grid, sel.range), caretAfterClear(ed, known.grid, sel.range, anchor));
    },
    () => {
      if (!clear) return host.say(TABLE_TEXT.lost);
      after = clear();
    },
  );
  await after;
}

/** 글 선택을 거두고 커서만 남긴다(칸 선택과 글 선택은 배타). */
function dropTextSelection(host: TableHost): Promise<void> {
  const ed = host.editor;
  const pos = ed.caret?.pos;
  return ed.hasSelection && pos ? ed.caretAt(pos) : Promise.resolve();
}

/**
 * 한컴 글쇠 의도(`tableIntent`)를 한다. 받았으면 그 일이 끝나는 약속을, 받지 않았으면 false(그 글쇠는 지금 길로 간다).
 * `releaseAndType`은 칸 선택만 풀고 false다(글자는 커서 칸에 들어간다).
 */
export function tableKey(host: TableHost, it: TableIntent): Promise<void> | false {
  const { tables, editor: ed } = host;
  const done = (p: Promise<unknown> = Promise.resolve()) => p.then(() => {});
  // 머리말·꼬리말에 놓인 표: Tab만 듣고 나머지는 까닭을 말한다.
  if (ed.inMarginCell && it.kind !== 'nextCell' && it.kind !== 'prevCell') {
    // 앞서 누른 Esc 따위로 나가는 중일 수 있다: 받지 않으면 쪽 나누기로 가서 제 차례의 커서로 정해진다.
    if (it.kind === 'insertRowBelow' && !ed.quiet) return false;
    host.say(ZONE_TEXT.tableShape);
    return done();
  }
  // 편집면이 새 목록을 기다렸는데도 오지 않았다(`listenLater`): 옛 짜임으로 칸을 옮기지 않는다. Esc는 고르기만 푼다.
  if (tables.selection && tables.stale && BY_LIST.has(it.kind)) {
    if (it.kind === 'clearSel') tables.clear();
    else host.say(TABLE_TEXT.late);
    return done();
  }
  switch (it.kind) {
    case 'nextCell':
    case 'prevCell': {
      const dir = it.kind === 'nextCell' ? 1 : -1;
      const n = tables.moment();
      // 칸을 골랐으면 고르기를 풀고 그 칸에서 옮긴다(화살표로 고르기를 옮겼으면 커서는 딴 칸에 있다).
      const a = tables.clear();
      const g = a ? tables.grid(a.table) : null;
      const from = a && g ? cellAt(g, a.at.row, a.at.col) : null;
      if (from) void caretTo(ed, from.start);
      // 커서가 옮겨지는 중이면 칸 안에 놓일 수 있다: 제 차례에 본다.
      if (!ed.inCell && !ed.inMarginCell && ed.quiet) return false;
      // 옮길 칸은 줄 차례의 커서와 그때의 표 정보로 정한다: 앞서 누른 Tab·Esc가 아직 커서를 옮기는 중일 수 있고(빠르게
      // Tab을 여러 번), 줄을 막 넣었으면 새 칸의 표 정보가 올 때까지 기다린다. 뒤에 친 글은 옮긴 칸에 들어간다.
      let after: Promise<unknown> = Promise.resolve();
      let beside: TextPos | null = null;
      let ready = true;
      return done(
        ed
          .inTurn(
            async (here) => {
              if (here && ed.inMarginCell) beside = await ed.marginCellBeside(here, dir);
              else ready = await cellReady(host, here);
            },
            (here) => {
              // 머리말·꼬리말의 표는 마지막 칸에서도 줄을 넣지 않는다.
              if (ed.inMarginCell) return void (beside && (after = ed.caretAt(beside)));
              // 그사이 커서가 표 밖에 놓였으면 보통 Tab이다. Shift+Tab은 아무것도 하지 않는다.
              if (!ed.inCell) return void (dir === 1 && ed.dispatch({ kind: 'type', text: '\t' }));
              if (!ready) return host.say(TABLE_TEXT.late);
              const c = caretCell(host, here);
              if (!c) return;
              const next = stepCell(c.grid, c.box, dir);
              if (next) after = ed.caretAt(next.start);
              // 마지막 칸 Tab: 아래에 줄을 넣는다(결과 커서는 새 줄 첫 칸). 첫 칸 Shift+Tab은 그대로.
              else if (dir === 1) after = tables.asOf(n, () => runTable(host, { name: '줄아래' }));
            },
            { moves: true, keeps: true },
          )
          .then(() => after),
      );
    }
    case 'insertRowBelow':
      return done(runTable(host, { name: '줄아래' }));
    case 'selectCell': {
      if (!ed.inCell) return false;
      const n = tables.moment();
      let after: Promise<unknown> = Promise.resolve();
      let ready = true;
      return done(
        tables.comes(
          ed.inTurn(
            async (here) => void (ready = await cellReady(host, here)),
            (here) => {
              if (!ready) return host.say(TABLE_TEXT.late);
              const c = here ? tables.cellOf(here) : null;
              if (!c) return;
              tables.asOf(n, () => tables.selectCell(c.table, c.at));
              after = dropTextSelection(host);
            },
          ),
        ).then(() => after),
      );
    }
    case 'moveSel':
    case 'extendSel':
      tables.key(it.dir, it.kind === 'extendSel');
      return done();
    case 'clearSel': {
      const a = tables.clear();
      const g = a ? tables.grid(a.table) : null;
      const box = a && g ? cellAt(g, a.at.row, a.at.col) : null;
      return done(box ? caretTo(ed, box.start) : undefined);
    }
    case 'merge':
      return done(runTable(host, { name: '합치기' }));
    case 'split': {
      const sel = tables.selection;
      const g = sel ? tables.grid(sel.table) : null;
      if (!sel || !g) return done();
      const r = sel.range;
      const box = cellAt(g, r.top, r.left);
      const single = !!box && box.row === r.top && box.col === r.left && box.row + box.rowSpan - 1 === r.bottom && box.col + box.colSpan - 1 === r.right;
      if (single && box && (box.rowSpan > 1 || box.colSpan > 1)) return done(runTable(host, { name: '나누기', into: null }));
      // 제 차례를 기다리는 사이 글을 치거나 다른 곳을 눌렀으면 초점을 빼앗지 않는다.
      if (tables.passed) host.say(TABLE_TEXT.splitPassed);
      else host.openBar?.('/나누기 ');
      return done();
    }
    case 'clearCells':
      return clearCells(host);
    case 'openInsertList':
      host.openList?.('insert');
      return done();
    case 'openDeleteList':
      host.openList?.('delete');
      return done();
    case 'releaseAndType':
      tables.clear();
      return false;
  }
}

/** 두 칸 선택이 같은가. */
export const sameSel = (a: CellSel | null, b: CellSel | null): boolean =>
  a === b ||
  (!!a && !!b && sameTableRef(a.table, b.table) && a.range.top === b.range.top && a.range.left === b.range.left && a.range.bottom === b.range.bottom && a.range.right === b.range.right);
