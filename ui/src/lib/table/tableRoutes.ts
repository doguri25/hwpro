// 표 고치기를 화면에 잇는 갈래(문서 보기·편집면·앱이 부른다): 표 도구를 띄울지, 표 명령 보내기와 결과 받기,
// 한컴 글쇠 의도 처리, 금 끌기 결과 보내기. 부품을 모른다: 편집 세션·표 세션과 알림 고리(`TableHost`)만 받는다.
import type { BackendError } from '../backend';
import type { EditorSession } from '../edit/editor.svelte';
import { refusedIn, ZONE_TEXT } from '../edit/zoneText';
import type { CellAt, CellRange, CellSel, EditCmd, TableCellBox, TableItem, TableRef, TextPos } from '../protocol';
import { cellAt, type Grid } from './grid';
import { parseTableCmdParts, rowSay, toEdit, type TableCmd, type TableGroup } from './tableCmds';
import type { TableIntent } from './tableKeys';
import { sameTableRef, type TableSession } from './tableSession.svelte';
import { TABLE_TEXT, announceText, tableErrorText } from './tableText';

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

/**
 * 표 명령 하나를 혼자 보낸다. 거절이면 표 글귀(줄 하나뿐 표·좁아짐·부작용 따위)로 알리고, 표 글귀가 없는 거절(잠김 등)은
 * 다른 고침 거절과 같은 길(`rejected`)로 보낸다. 결과의 칸 선택을 받되(없으면 옛 선택을 버린다), 커서를 지키는 답(금 옮기기·줄 높이·
 * 같게·제목 줄)이면 칸 선택도 그대로 둔다. 수정 번호가 그대로면 `say` 대신 바뀐 것이 없다고 알린다. 보냈으면 true.
 */
export async function sendTable(host: TableHost, cmd: EditCmd, say: string | null, size: { rows?: number; cols?: number } = {}): Promise<boolean> {
  const from = host.editor.revision;
  const out = await host.editor.tryBatch([cmd]);
  if (out.error) {
    const text = tableErrorText(out.error.code, { cmdKind: cmd.kind, ...size });
    if (text) host.say(text);
    else host.rejected(out.error);
    return false;
  }
  if (!out.result) return false;
  if (!out.result.keepCaret) host.tables.adopt(out.result.cells);
  const same = say === announceText.rowLowered ? announceText.rowKept : announceText.unchanged;
  if (say) host.say(out.result.revision === from ? same : say, true);
  return true;
}

/**
 * 커서(`here`)가 칸 안인데 표 세션이 그 표를 아직 모르면(줄을 막 넣어 목록을 다시 묻는 중 따위) 알 때까지 기다린다.
 * 표 밖이거나 이미 알면 곧바로 풀린다. 끝내 모르면(문서 닫힘·오류·늦음) 그냥 풀리고, 부르는 쪽이 그때 표를 찾지 못해 버린다.
 */
export function cellReady(host: TableHost, here: TextPos | null): Promise<unknown> {
  // 머리말·꼬리말·각주·글상자 자리도 `cell`이 있지만 표가 아니다: 오지 않을 표 정보를 기다리지 않는다.
  if (!here || here.cell.length === 0 || host.editor.zoneKind || host.tables.cellOf(here)) return Promise.resolve();
  return host.tables.whenKnown(here, host.editor.revision);
}

/** 커서가 머리말·꼬리말·각주·글상자면 까닭을 말하고 true. 그 안에는 아직 표를 넣거나 표의 줄과 칸을 고칠 수 없다. */
function refusedInZone(host: TableHost): boolean {
  const zone = host.editor.zoneKind;
  if (!zone) return false;
  host.say(host.editor.inMarginCell ? ZONE_TEXT.tableShape : refusedIn(zone, 'table'));
  return true;
}

/** 지금의 커서·칸 선택·표 정보로 표 명령을 만들어 보낸다(제 차례의 일 안에서 부른다). 보냈으면 true. */
function sendNow(host: TableHost, cmd: TableCmd): Promise<boolean> {
  if (refusedInZone(host)) return Promise.resolve(false);
  const caret = host.editor.caret?.pos ?? null;
  const sel = host.tables.selection;
  const table = (sel ? wholeTable(host.tables, sel.table) : null) ?? caretTable(host.tables, caret);
  const b = toEdit(cmd, { caret, selection: sel, table, ...(table && { parts: host.tables.byRef(table.at) }) });
  if ('error' in b) {
    host.say(b.error);
    return Promise.resolve(false);
  }
  return sendTable(host, b.cmd, b.say, { rows: table?.rows, cols: table?.cols });
}

/**
 * 막대·도구·글쇠의 표 명령: 줄에서 제 차례가 오면(앞서 온 입력이 끝난 뒤) 그때의 커서·칸 선택·표 정보로 명령을 만들어
 * 보낸다. 그 차례에 커서 칸의 표를 아직 모르면 표 정보가 올 때까지 기다린다(그동안 뒤에 온 입력은 줄에서 기다린다).
 * 보냈으면 true.
 */
export async function runTable(host: TableHost, cmd: TableCmd): Promise<boolean> {
  let sent: Promise<boolean> = Promise.resolve(false);
  await host.editor.inTurn(
    (here) => cellReady(host, here),
    () => (sent = sendNow(host, cmd)),
  );
  return sent;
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
 * 금 끌기를 놓았다: `TableMoveLine`이나 `TableRowHeight` 하나를 보낸다(되돌리기 한 번). 명령의 줄·칸 번호는 수정 번호 `from`의 표에서
 * 읽은 것이라, 제 차례에 문서가 그것과 다르면(앞서 보낸 줄 넣기가 이제 끝났다) 보내지 않고 까닭을 말한다.
 */
export async function lineDrop(host: TableHost, cmd: EditCmd, from: number): Promise<boolean> {
  let sent: Promise<boolean> = Promise.resolve(false);
  await host.editor.inTurn(
    () => Promise.resolve(),
    () => {
      if (host.editor.revision !== from) {
        host.tables.reload();
        host.say(TABLE_TEXT.lineStale);
        return;
      }
      const say = cmd.kind === 'TableRowHeight' ? rowSay(host.tables.byRef(cmd.table), cmd.top, cmd.bottom, cmd.height) : announceText.widthChanged;
      sent = sendTable(host, cmd, say);
    },
  );
  return sent;
}

/** 칸 선택의 칸마다 글 지우기(묶음 하나, 되돌리기 한 번). 빈 칸은 건너뛴다. */
export function clearCellsCmds(grid: Grid, range: CellRange): EditCmd[] {
  const out: EditCmd[] = [];
  const cells = grid.cells
    .filter((c) => c.row <= range.bottom && c.row + c.rowSpan - 1 >= range.top && c.col <= range.right && c.col + c.colSpan - 1 >= range.left)
    .sort((a, b) => a.row - b.row || a.col - b.col);
  for (const c of cells) {
    const s = c.start;
    const e = c.end;
    const empty = s.para === e.para && s.offset === e.offset && JSON.stringify(s.cell) === JSON.stringify(e.cell);
    if (!empty) out.push({ kind: 'DeleteRange', from: s, to: e });
  }
  return out;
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
  switch (it.kind) {
    case 'nextCell':
    case 'prevCell': {
      const dir = it.kind === 'nextCell' ? 1 : -1;
      // 칸을 골랐으면 고르기를 풀고 그 칸에서 옮긴다(화살표로 고르기를 옮겼으면 커서는 딴 칸에 있다).
      const a = tables.clear();
      const g = a ? tables.grid(a.table) : null;
      const from = a && g ? cellAt(g, a.at.row, a.at.col) : null;
      if (from) void ed.caretAt(from.start);
      // 커서가 옮겨지는 중이면 칸 안에 놓일 수 있다: 제 차례에 본다.
      if (!ed.inCell && !ed.inMarginCell && ed.quiet) return false;
      // 옮길 칸은 줄 차례의 커서와 그때의 표 정보로 정한다: 앞서 누른 Tab·Esc가 아직 커서를 옮기는 중일 수 있고(빠르게
      // Tab을 여러 번), 줄을 막 넣었으면 새 칸의 표 정보가 올 때까지 기다린다. 뒤에 친 글은 옮긴 칸에 들어간다.
      let after: Promise<unknown> = Promise.resolve();
      let beside: TextPos | null = null;
      return done(
        ed
          .inTurn(
            async (here) => {
              if (here && ed.inMarginCell) beside = await ed.marginCellBeside(here, dir);
              else await cellReady(host, here);
            },
            (here) => {
              // 머리말·꼬리말의 표는 마지막 칸에서도 줄을 넣지 않는다.
              if (ed.inMarginCell) return void (beside && (after = ed.caretAt(beside)));
              // 그사이 커서가 표 밖에 놓였으면 보통 Tab이다. Shift+Tab은 아무것도 하지 않는다.
              if (!ed.inCell) return void (dir === 1 && ed.dispatch({ kind: 'type', text: '\t' }));
              const c = caretCell(host, here);
              // 표 정보가 끝내 오지 않았으면 버린다.
              if (!c) return;
              const next = stepCell(c.grid, c.box, dir);
              if (next) after = ed.caretAt(next.start);
              // 마지막 칸 Tab: 아래에 줄을 넣는다(결과 커서는 새 줄 첫 칸). 첫 칸 Shift+Tab은 그대로.
              else if (dir === 1) after = sendNow(host, { name: '줄아래' });
            },
          )
          .then(() => after),
      );
    }
    case 'insertRowBelow':
      return done(runTable(host, { name: '줄아래' }));
    case 'selectCell': {
      if (!ed.inCell) return false;
      let after: Promise<unknown> = Promise.resolve();
      return done(
        ed
          .inTurn(
            (here) => cellReady(host, here),
            (here) => {
              const c = here ? tables.cellOf(here) : null;
              if (!c) return;
              tables.selectCell(c.table, c.at);
              after = dropTextSelection(host);
            },
          )
          .then(() => after),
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
      return done(box ? ed.caretAt(box.start) : undefined);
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
      host.openBar?.('/나누기 ');
      return done();
    }
    case 'clearCells': {
      const sel = tables.selection;
      const g = sel ? tables.grid(sel.table) : null;
      const cmds = sel && g ? clearCellsCmds(g, sel.range) : [];
      if (cmds.length === 0) return done();
      // 칸 선택은 그대로 둔다(지운 칸들을 이어서 칠하거나 고칠 수 있게).
      return done(ed.applyBatch(cmds));
    }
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
