import { describe, expect, test } from 'vitest';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import { drained, EditorSession } from '../edit/editor.svelte';
import { holdAnswer } from '../edit/holdAnswer';
import { NOTE_TEXT, ZONE_TEXT } from '../edit/zoneText';
import type { EditCmd, TextPos } from '../protocol';
import { cellAt } from './grid';
import type { LineCmd, Listed } from './lineDrag';
import { TableSession } from './tableSession.svelte';
import { TABLE_TEXT, announceText } from './tableText';
import { tableTools } from './tableTools';
import { lineDrop, runBar, runTable, sendTable, tableKey, toolTarget, toolVisible, type TableHost } from './tableRoutes';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
const outside: TextPos = { section: 0, para: 0, offset: 0, cell: [] };

async function setup(opts: { lock?: boolean; fake?: FakeBackend } = {}) {
  const fake = opts.fake ?? new FakeBackend({ clock: () => 0 });
  const docId = fake.addTableSample('t.hwp').docId;
  if (opts.lock) fake.lockParagraph(docId, 1);
  const rejected: BackendError[] = [];
  const editor = new EditorSession(fake, docId, () => {}, undefined, (e) => rejected.push(e));
  const tables = new TableSession(fake, docId);
  tables.want([0], editor.revision);
  await wait();
  const said: string[] = [];
  const bars: string[] = [];
  const lists: string[] = [];
  const host: TableHost = {
    editor,
    tables,
    say: (m) => said.push(m),
    rejected: (e) => rejected.push(e),
    openBar: (t) => bars.push(t),
    openList: (g) => lists.push(g),
  };
  const t = tables.items.get(0)![0];
  const box = (r: number, c: number) => cellAt(tables.grid(t.at)!, r, c)!;
  /** 목록을 다시 묻는다(문서 보기가 수정 번호를 보고 하는 일). */
  const refresh = async () => {
    tables.want([0], editor.revision);
    await wait();
  };
  await editor.caretAt(box(1, 1).start);
  /** 금을 누를 때 덮개가 잡아 두는 것. */
  const listed = (): Listed => ({ revision: tables.revision, items: tables.items });
  const edits = () => fake.calls.filter((c) => c.name === 'doc_edit' && (c.args as { docId: string }).docId === docId).map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  return { fake, docId, editor, tables, host, said, bars, lists, rejected, t, box, refresh, edits, listed };
}

test('세션이 내려가면 보내기 전의 표 명령은 버리고, 보낸 것은 말하지도 고르지도 않는다', async () => {
  for (const waits of [true, false]) {
    const { fake, docId, editor, tables, host, t, said, rejected } = await setup();
    const h = holdAnswer(fake, 'docEdit');
    if (waits) editor.dispatch({ kind: 'type', text: '가' });
    const sent = sendTable(host, { kind: 'TableMerge', table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } }, '합침');
    await h.asked;
    editor.dispose();
    h.free();
    await drained(docId);
    expect(await sent).toBe(!waits);
    expect(fake.tableState(docId, t.at).cells).toHaveLength(waits ? 8 : 7);
    expect([said, rejected, tables.selection]).toEqual([[], [], null]);
  }
});

describe('머리말·꼬리말(N5)·각주(N6) 안', () => {
  test('머리말에 놓인 표: Tab은 옆 칸으로 가고 끝에서는 그대로다. 줄과 칸은 고치지 않는다', async () => {
    const { fake, docId, editor, host, said, edits } = await setup();
    fake.setMargin(docId, 'header', { paras: ['머리말'] });
    fake.setMarginCells(docId, 'header', [['가나'], ['다라'], ['']]);
    expect(await editor.enterZone(0, 'header', { x: 300 + 11, y: 30 })).toBe('in');
    const at = () => editor.caret && [editor.caret.zone, editor.caret.pos.cell.length, editor.caret.pos.cell[1]?.cell, editor.caret.pos.offset];
    expect(at()).toEqual(['header', 2, 0, 1]);
    expect([editor.inMarginCell, editor.inCell, editor.zone?.which]).toEqual([true, false, 'header']);
    await tableKey(host, { kind: 'prevCell' });
    expect(at()).toEqual(['header', 2, 0, 1]);
    // 빠르게 이어 누른 Tab과 그 뒤에 친 글: 글은 옮긴 칸에 들어간다.
    void tableKey(host, { kind: 'nextCell' });
    void tableKey(host, { kind: 'nextCell' });
    editor.dispatch({ kind: 'type', text: '마' });
    await editor.idle();
    expect(fake.marginTextOf(docId, 'headerCell2')).toEqual(['마']);
    await tableKey(host, { kind: 'nextCell' });
    expect(at()).toEqual(['header', 2, 2, 1]);
    await tableKey(host, { kind: 'prevCell' });
    expect(at()).toEqual(['header', 2, 1, 0]);
    await editor.idle();
    for (const kind of ['insertRowBelow', 'selectCell', 'openInsertList', 'openDeleteList'] as const) await tableKey(host, { kind });
    expect(await runTable(host, { name: '줄아래' })).toBe(false);
    expect(said).toEqual(Array(5).fill(ZONE_TEXT.tableShape));
    expect(edits()).toHaveLength(1);
    expect(editor.zone?.which).toBe('header');
  });

  /** 머리말의 표(칸 '가나', '다라')의 첫 칸에 들어간 문서. */
  async function inCell() {
    const s = await setup();
    s.fake.setMargin(s.docId, 'header', { paras: ['머리말'] });
    s.fake.setMarginCells(s.docId, 'header', [['가나'], ['다라']]);
    expect(await s.editor.enterZone(0, 'header', { x: 300 + 11, y: 30 })).toBe('in');
    expect(s.editor.inMarginCell).toBe(true);
    return s;
  }

  test('Tab으로 간 머리말 칸의 네모를 못 구해도 머리말 안이다', async () => {
    const { fake, docId, editor, host } = await inCell();
    // 핵심부는 그려지지 않은 자리의 네모로 null을 준다.
    fake.setMargin(docId, 'header', { paras: ['머리말'], hiddenOn: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] });
    fake.setMarginCells(docId, 'header', [['가나'], ['다라']]);
    await tableKey(host, { kind: 'nextCell' });
    expect([editor.caret?.rect, editor.caret?.pos.cell[1]?.cell]).toEqual([null, 1]);
    expect([editor.caret?.zone, editor.inMarginCell, editor.inCell]).toEqual(['header', true, false]);
    await editor.leaveZone();
    expect([editor.zoneKind, editor.caret?.pos.cell.length, editor.inCell]).toEqual([null, 1, true]);
  });

  test('머리말 칸에서 나가는 중에 누른 Ctrl+Enter는 본문의 쪽 나누기다', async () => {
    const { fake, docId, editor, host, said, edits } = await setup();
    await editor.caretAt(outside);
    fake.setMargin(docId, 'header', { paras: ['머리말'] });
    fake.setMarginCells(docId, 'header', [['가나'], ['다라']]);
    await editor.enterZone(0, 'header', { x: 300 + 11, y: 30 });
    void editor.leaveZone();
    // 받지 않으면 그 글쇠는 쪽 나누기로 간다(EditSurface).
    expect(tableKey(host, { kind: 'insertRowBelow' })).toBe(false);
    editor.dispatch({ kind: 'pageBreak' });
    await editor.idle();
    expect(said).toEqual([]);
    expect(edits().map((c) => c.map((e) => [e.kind, (e as { at: TextPos }).at.cell.length]))).toEqual([[['PageBreak', 0]]]);
  });

  test('머리말에 놓인 표의 배경과 테두리는 바꾸지 않고 까닭을 말한다', async () => {
    const { host, said, edits } = await inCell();
    expect(await runBar(host, '배경', '노랑')).toBe(false);
    expect(await runBar(host, '테두리', '모두')).toBe(false);
    expect(said).toHaveLength(2);
    for (const s of said) expect(s).toContain('배경과 테두리는 바꿀 수 없습니다');
    expect(edits()).toEqual([]);
  });

  test('표 명령은 기다리지 않고 까닭을 말하고, 칸 글쇠는 받지 않는다', async () => {
    const { fake, docId, editor, host, said, edits } = await setup();
    fake.setMargin(docId, 'header', { paras: ['머리말'] });
    await editor.enterZone(0, 'header');
    expect(await runBar(host, '표', '3x4')).toBe(false);
    expect(await runTable(host, { name: '줄아래' })).toBe(false);
    expect(said).toEqual([ZONE_TEXT.table, ZONE_TEXT.table]);
    await editor.idle();
    for (const kind of ['nextCell', 'prevCell', 'selectCell'] as const) expect(tableKey(host, { kind })).toBe(false);
    expect(edits()).toEqual([]);
    expect(editor.zone?.which).toBe('header');
  });

  test('각주 안에서도 표 명령은 각주의 말로 까닭을 말하고, 칸 글쇠는 받지 않는다', async () => {
    const { fake, docId, editor, host, said, edits } = await setup();
    fake.setNotes(docId, [{ mark: { para: 0, offset: 0 }, paras: ['  각주 글'] }]);
    await editor.caretAt({ section: 0, para: 0, offset: 3, cell: [{ control: 100, cell: 0, para: 0 }] });
    expect(editor.zoneKind).toBe('footnote');
    expect(await runBar(host, '표', '3x4')).toBe(false);
    expect(await runTable(host, { name: '줄아래' })).toBe(false);
    expect(said).toEqual([NOTE_TEXT.table, NOTE_TEXT.table]);
    await editor.idle();
    for (const kind of ['nextCell', 'prevCell', 'selectCell'] as const) expect(tableKey(host, { kind })).toBe(false);
    expect(edits()).toEqual([]);
  });
});

describe('table tool visibility', () => {
  const base = { picture: false, textSel: false, typing: false, dragging: false, suspended: false, target: true };

  test('tool shows for caret in cell, hides while typing', async () => {
    const { tables, editor, t } = await setup();
    const tgt = toolTarget(tables, editor.caret!.pos)!;
    expect(tgt.table.at).toEqual(t.at);
    expect(tgt.selection).toBeNull();
    expect(toolVisible(base)).toBe(true);
    expect(toolVisible({ ...base, typing: true })).toBe(false);
    expect(toolVisible({ ...base, dragging: true })).toBe(false);
    expect(toolVisible({ ...base, suspended: true })).toBe(false);
    expect(toolVisible({ ...base, target: false })).toBe(false);
    await editor.caretAt(outside);
    expect(toolTarget(tables, editor.caret!.pos)).toBeNull();
  });

  test('text selection wins over table tool, picture wins over both', async () => {
    const { tables, editor, t } = await setup();
    expect(toolVisible({ ...base, textSel: true })).toBe(false);
    expect(toolVisible({ ...base, picture: true })).toBe(false);
    // 칸 선택이면 커서가 표 밖이어도 그 표의 선택 도구다.
    await editor.caretAt(outside);
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    const tgt = toolTarget(tables, editor.caret!.pos)!;
    expect(tgt.selection?.range).toEqual({ top: 1, left: 0, bottom: 1, right: 1 });
    expect(tableTools({ table: tgt.table, selection: tgt.selection, caret: null, open: 'main' }).items[0].id).toBe('merge');
  });
});

describe('table routes', () => {
  test('selection follows result after delete', async () => {
    const { host, tables, editor, t, said, edits } = await setup();
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    expect(await runTable(host, { name: '합치기' })).toBe(true);
    expect(edits().at(-1)).toEqual([{ kind: 'TableMerge', table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } }]);
    expect(tables.selection).toEqual({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    expect(said.at(-1)).toBe(announceText.merged(2));
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 2, right: 2 } });
    expect(await runTable(host, { name: '줄지우기' })).toBe(true);
    expect(edits().at(-1)).toEqual([{ kind: 'TableDeleteRows', table: t.at, top: 1, bottom: 2 }]);
    // 결과에 칸 선택이 없으면 옛 선택을 버리고 결과 커서를 쓴다.
    expect(tables.selection).toBeNull();
    expect(editor.caret!.pos.cell).toHaveLength(1);
    expect(editor.hasSelection).toBe(false);
    expect(said.at(-1)).toBe(announceText.rowsDeleted(2));
  });

  test('tab moves to next cell, last cell adds row', async () => {
    const { host, editor, box, edits, refresh, t } = await setup();
    const p = tableKey(host, { kind: 'nextCell' });
    expect(p).not.toBe(false);
    await p;
    expect(editor.caret!.pos).toEqual(box(1, 2).start);
    await (tableKey(host, { kind: 'prevCell' }) as Promise<void>);
    expect(editor.caret!.pos).toEqual(box(1, 1).start);
    // 줄 처음 칸의 앞 칸은 앞 줄의 마지막 칸, 첫 칸의 앞은 그대로.
    await editor.caretAt(box(1, 0).start);
    await (tableKey(host, { kind: 'prevCell' }) as Promise<void>);
    expect(editor.caret!.pos).toEqual(box(0, 2).start);
    await editor.caretAt(box(0, 0).start);
    await (tableKey(host, { kind: 'prevCell' }) as Promise<void>);
    expect(editor.caret!.pos).toEqual(box(0, 0).start);
    const before = edits().length;
    await editor.caretAt(box(2, 2).start);
    await (tableKey(host, { kind: 'nextCell' }) as Promise<void>);
    expect(edits().slice(before)).toEqual([[{ kind: 'TableInsertRow', table: t.at, row: 2, below: true }]]);
    await refresh();
    expect(host.tables.grid(t.at)!.rows).toBe(4);
    // 새 줄 첫 칸.
    expect(editor.caret!.pos).toEqual(box(3, 0).start);
  });

  test('quick tabs without waiting each move one cell, typed text lands in the last one (e2e)', async () => {
    const { host, editor, box, edits } = await setup();
    // 앞 Tab이 커서를 옮기는 중에 다음 Tab과 글자가 온다.
    const a = tableKey(host, { kind: 'nextCell' }) as Promise<void>;
    const b = tableKey(host, { kind: 'nextCell' }) as Promise<void>;
    editor.dispatch({ kind: 'type', text: 'Z' });
    await Promise.all([a, b]);
    await editor.idle();
    // 글은 두 칸 뒤 칸 첫 자리에 들어간다.
    expect(edits().at(-1)).toEqual([{ kind: 'InsertText', at: box(2, 0).start, text: 'Z' }]);
  });

  test('two quick tabs in the last cell add one row and move into it once the new list arrives', async () => {
    const { host, editor, tables, box, edits, t } = await setup();
    await editor.caretAt(box(2, 2).start);
    const before = edits().length;
    const a = tableKey(host, { kind: 'nextCell' }) as Promise<void>;
    const b = tableKey(host, { kind: 'nextCell' }) as Promise<void>;
    editor.dispatch({ kind: 'type', text: 'Z' });
    await a;
    // 문서 보기가 하듯 고쳐진 뒤 목록을 다시 묻는다.
    tables.want([0], editor.revision);
    await b;
    await editor.idle();
    expect(edits().slice(before)).toEqual([
      [{ kind: 'TableInsertRow', table: t.at, row: 2, below: true }],
      [{ kind: 'InsertText', at: box(3, 1).start, text: 'Z' }],
    ]);
  });

  test('마지막 칸의 Tab이 줄을 넣는 동안 친 글은 옛 칸에 보이지 않는다', async () => {
    const { host, editor, box, fake } = await setup();
    await editor.caretAt(box(2, 2).start);
    const row = holdAnswer(fake, 'docEdit');
    const tab = tableKey(host, { kind: 'nextCell' }) as Promise<void>;
    editor.dispatch({ kind: 'type', text: 'Z' });
    await row.asked;
    expect(editor.preview).toBe('');
    row.free();
    await tab;
    await editor.idle();
    expect(editor.preview).toBe('Z');
  });

  test('ctrl+enter pressed while the row insert is still flying inserts below the new row (table list late)', async () => {
    const { host, editor, tables, box, edits, t, fake } = await setup();
    await editor.caretAt(box(2, 2).start);
    fake.setLatency(20);
    const before = edits().length;
    const a = tableKey(host, { kind: 'nextCell' }) as Promise<void>;
    const b = tableKey(host, { kind: 'insertRowBelow' }) as Promise<void>;
    await a;
    tables.want([0], editor.revision);
    await b;
    expect(edits().slice(before)).toEqual([
      [{ kind: 'TableInsertRow', table: t.at, row: 2, below: true }],
      [{ kind: 'TableInsertRow', table: t.at, row: 3, below: true }],
    ]);
  });

  describe('표를 고친 뒤 목록이 끝내 제때 오지 않았다', () => {
    /** (1,2)에서 칸을 넣고, 바뀐 표의 목록을 기다리는 문서. `no`면 묻기가 오류로 끝난다. */
    async function grown(no: boolean) {
      const s = await setup();
      s.editor.onSent = (cmds, r) => s.tables.follow(cmds, r);
      await s.editor.caretAt(s.box(1, 2).start);
      const real = s.fake.tables.bind(s.fake);
      let open = () => {};
      const gate = new Promise<void>((r) => (open = r));
      s.fake.tables = no
        ? () => Promise.reject(new BackendError({ code: 'NOT_FOUND', message: '묻기 실패' }))
        : async (id, pages) => {
            await gate;
            return real(id, pages);
          };
      expect(await runBar(s.host, '칸오른쪽', '')).toBe(true);
      s.tables.want([0], s.editor.revision);
      s.said.length = 0;
      /** 목록이 이제 온다. */
      const come = async () => {
        s.fake.tables = real;
        open();
        await wait();
      };
      return { ...s, come };
    }

    for (const no of [false, true]) {
      const how = no ? '묻기 실패' : '2초 넘게 늦음';
      test(`옛 목록으로 명령을 만들지 않고 알린다. 목록이 오면 다시 된다(${how})`, async () => {
        const { host, edits, said, come, tables, editor } = await grown(no);
        expect(await runBar(host, '칸오른쪽', '')).toBe(false);
        expect([edits().length, said]).toEqual([1, [TABLE_TEXT.late]]);
        await come();
        // 실패했으면 명령이 스스로 다시 묻는다.
        expect(await runBar(host, '칸오른쪽', '')).toBe(true);
        expect(edits().map((c) => (c[0] as { col: number }).col)).toEqual([2, 3]);
        expect(tables.selection).toBeNull();
        expect(editor.inCell).toBe(true);
      });

      test(`Tab은 딴 칸으로 가지 않고, F5는 딴 칸을 고르지 않는다(${how})`, async () => {
        const { host, editor, said, tables, edits } = await grown(no);
        const at = editor.caret!.pos;
        await tableKey(host, { kind: 'nextCell' });
        expect([editor.caret!.pos, said]).toEqual([at, [TABLE_TEXT.late]]);
        await tableKey(host, { kind: 'selectCell' });
        expect([tables.selection, said, edits().length]).toEqual([null, [TABLE_TEXT.late, TABLE_TEXT.late], 1]);
      });

      test(`고른 칸에도 하지 않고 고르기는 남는다(${how})`, async () => {
        const { host, said, tables, edits } = await grown(no);
        tables.selectCell(tables.items.get(0)![0].at, { row: 0, col: 2 });
        expect(await runBar(host, '배경', '노랑')).toBe(false);
        expect([edits().length, said]).toEqual([1, [TABLE_TEXT.late]]);
        expect(tables.selection?.range).toEqual({ top: 0, left: 2, bottom: 0, right: 2 });
      });
    }

    test('표를 넣거나 표 밖에서 하는 명령은 목록을 기다리지 않은 것과 같다', async () => {
      const { host, editor, edits, said } = await grown(true);
      expect(await runBar(host, '표', '2x2')).toBe(true);
      await editor.caretAt(outside);
      expect(await runBar(host, '줄아래', '')).toBe(false);
      expect(said.at(-1)).toBe(TABLE_TEXT.notInTable);
      expect(edits().map((c) => c[0].kind)).toEqual(['TableInsertCol', 'TableCreate']);
    });
  });

  test('f5 selects the caret cell, esc puts caret at anchor', async () => {
    const { host, tables, editor, t, box } = await setup();
    await (tableKey(host, { kind: 'selectCell' }) as Promise<void>);
    expect(tables.selection).toEqual({ table: t.at, range: { top: 1, left: 1, bottom: 1, right: 1 } });
    await (tableKey(host, { kind: 'extendSel', dir: 'down' }) as Promise<void>);
    expect(tables.selection!.range).toEqual({ top: 1, left: 1, bottom: 2, right: 1 });
    await (tableKey(host, { kind: 'moveSel', dir: 'left' }) as Promise<void>);
    expect(tables.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 0 });
    await editor.caretAt(box(2, 2).start);
    await (tableKey(host, { kind: 'clearSel' }) as Promise<void>);
    expect(tables.selection).toBeNull();
    expect(editor.caret!.pos).toEqual(box(1, 0).start);
  });

  test('merge and split keys', async () => {
    const { host, tables, t, bars, edits } = await setup();
    tables.adopt({ table: t.at, range: { top: 0, left: 0, bottom: 0, right: 1 } });
    // 합친 칸 하나: 풀기.
    await (tableKey(host, { kind: 'split' }) as Promise<void>);
    expect(edits().at(-1)).toEqual([{ kind: 'TableSplit', table: t.at, at: { row: 0, col: 0 }, into: null }]);
    // 여러 칸: 막대에 `/나누기 `를 넣어 연다.
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    await (tableKey(host, { kind: 'split' }) as Promise<void>);
    expect(bars).toEqual(['/나누기 ']);
    await (tableKey(host, { kind: 'merge' }) as Promise<void>);
    expect(edits().at(-1)).toEqual([{ kind: 'TableMerge', table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } }]);
  });

  test('delete key with cellSel sends DeleteRange per cell in one batch', async () => {
    const { host, tables, t, box, edits } = await setup();
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 2, right: 1 } });
    const before = edits().length;
    await (tableKey(host, { kind: 'clearCells' }) as Promise<void>);
    const sent = edits().slice(before);
    expect(sent).toHaveLength(1);
    expect(sent[0]).toEqual([
      { kind: 'DeleteRange', from: box(1, 0).start, to: box(1, 0).end },
      { kind: 'DeleteRange', from: box(1, 1).start, to: box(1, 1).end },
      { kind: 'DeleteRange', from: box(2, 0).start, to: box(2, 0).end },
      { kind: 'DeleteRange', from: box(2, 1).start, to: box(2, 1).end },
    ]);
    // 칸 선택은 그대로다.
    expect(tables.selection!.range).toEqual({ top: 1, left: 0, bottom: 2, right: 1 });
  });

  test('칸 지우기는 제 차례의 표로 한다: 앞서 친 글까지 지우고, 고르기가 사라졌으면 아무것도 지우지 않고 알린다', async () => {
    const { host, tables, editor, t, box, edits, said, rejected } = await setup();
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    editor.dispatch({ kind: 'type', text: '늦은 글' });
    const before = edits().length;
    await (tableKey(host, { kind: 'clearCells' }) as Promise<void>);
    const [, cleared] = edits().slice(before);
    // 가진 목록은 글을 치기 전 것이다.
    expect(cleared.map((c) => c.kind === 'DeleteRange' && c.to.offset)).toEqual([box(1, 0).end.offset, box(1, 1).end.offset + 4]);
    editor.dispatch({ kind: 'undo' });
    const sent = edits().length;
    tables.forget();
    await (tableKey(host, { kind: 'clearCells' }) as Promise<void>);
    expect([edits().length, said, rejected]).toEqual([sent, [TABLE_TEXT.lost], []]);
  });

  test('줄에 서 있는 동안 표가 지워졌으면 금 끌기도 표 명령도 보내지 않고 알린다', async () => {
    const { host, tables, t, edits, said, rejected, listed } = await setup();
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    const before = edits().length;
    const all = [
      runTable(host, { name: '표지우기' }),
      lineDrop(host, { kind: 'TableMoveLine', table: t.at, line: 1, delta: 750 }, listed()),
      runTable(host, { name: '합치기' }),
    ];
    expect(await Promise.all(all)).toEqual([true, false, false]);
    expect(edits().slice(before).map((c) => c[0].kind)).toEqual(['TableDelete']);
    expect([said.slice(1), rejected]).toEqual([[TABLE_TEXT.lineStale, TABLE_TEXT.lost], []]);
  });

  test('insert / delete lists open on alt keys', async () => {
    const { host, lists } = await setup();
    await (tableKey(host, { kind: 'openInsertList' }) as Promise<void>);
    await (tableKey(host, { kind: 'openDeleteList' }) as Promise<void>);
    expect(lists).toEqual(['insert', 'delete']);
  });

  test('release and type clears the selection and lets the key through', async () => {
    const { host, tables, t } = await setup();
    tables.adopt({ table: t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    expect(tableKey(host, { kind: 'releaseAndType' })).toBe(false);
    expect(tables.selection).toBeNull();
  });

  test('line drop sends TableMoveLine once, undo once', async () => {
    const { host, editor, box, edits, refresh, t, said, listed } = await setup();
    const w0 = [box(1, 0).w, box(1, 1).w];
    const before = edits().length;
    expect(await lineDrop(host, { kind: 'TableMoveLine', table: t.at, line: 1, delta: 750 }, listed())).toBe(true);
    expect(edits().slice(before)).toEqual([[{ kind: 'TableMoveLine', table: t.at, line: 1, delta: 750 }]]);
    expect(said.at(-1)).toBe(announceText.widthChanged);
    // 금 옮기기 뒤에도 커서는 그 칸에 남는다.
    expect(editor.caret!.pos).toEqual(box(1, 1).start);
    await refresh();
    expect(box(1, 0).w).toBeCloseTo(w0[0] + 10);
    expect(box(1, 1).w).toBeCloseTo(w0[1] - 10);
    editor.dispatch({ kind: 'undo' });
    await editor.idle();
    await refresh();
    expect(box(1, 0).w).toBeCloseTo(w0[0]);
    expect(box(1, 1).w).toBeCloseTo(w0[1]);
  });

  test('row drop and equalize keep the caret and the selection', async () => {
    const { host, tables, editor, box, refresh, t, said, listed } = await setup();
    const h0 = box(1, 0).h;
    const caret = editor.caret!.pos;
    expect(await lineDrop(host, { kind: 'TableRowHeight', table: t.at, top: 1, bottom: 1, height: 4500 }, listed())).toBe(true);
    expect(said.at(-1)).toBe(announceText.rowChanged);
    await refresh();
    expect(box(1, 0).h).toBeCloseTo(60);
    const sel = { table: t.at, range: { top: 1, left: 0, bottom: 2, right: 1 } };
    tables.adopt(sel);
    expect(await runBar(host, '줄', '높이 같게')).toBe(true);
    expect(said.at(-1)).toBe(announceText.equal.height);
    expect(editor.caret!.pos).toEqual(caret);
    expect(tables.selection?.range).toEqual(sel.range);
    await refresh();
    expect([box(1, 0).h, box(2, 0).h]).toEqual([(60 + h0) / 2, (60 + h0) / 2]);
    expect(await lineDrop(host, { kind: 'TableRowHeight', table: t.at, top: 1, bottom: 1, height: 300 }, listed())).toBe(true);
    expect(said.at(-1)).toBe(announceText.rowLowered);
  });

  test('a border that would move other lines says why, not an internal error', async () => {
    const { host, fake, editor, said, rejected } = await setup();
    const rev = editor.revision;
    const edit = fake.docEdit.bind(fake);
    fake.docEdit = (id, cmds) =>
      cmds[0].kind === 'TableBorder' ? Promise.reject(new BackendError({ code: 'BAD_ARGS', message: '내부 오류입니다(코드: BAD_ARGS).' })) : edit(id, cmds);
    expect(await runBar(host, '테두리', '없음')).toBe(false);
    expect([said, rejected, editor.revision]).toEqual([[TABLE_TEXT.borderCrossed], [], rev]);
  });

  test('a line dropped while an earlier edit is on its way is not sent to the shifted table', async () => {
    const { host, editor, tables, fake, refresh, t, box, said, edits, listed } = await setup();
    const h = box(2, 0).h;
    const from = listed();
    // 줄 넣기가 줄에 서 있는 사이 예전 표의 줄 2를 끌어 놓는다. 보내면 새로 생긴 줄 2가 커진다.
    fake.setLatency(20);
    const insert = runTable(host, { name: '줄위' });
    const drop = lineDrop(host, { kind: 'TableRowHeight', table: t.at, top: 2, bottom: 2, height: Math.round((h + 40) * 75) }, from);
    expect([await insert, await drop]).toEqual([true, false]);
    expect(edits().map((c) => c.map((x) => x.kind))).toEqual([['TableInsertRow']]);
    expect(said.at(-1)).toBe(TABLE_TEXT.lineStale);
    // 다시 온 목록에서 끌면 된다.
    fake.setLatency(0);
    await refresh();
    await wait(40);
    expect(tables.revision).toBe(editor.revision);
    expect(await lineDrop(host, { kind: 'TableRowHeight', table: t.at, top: 3, bottom: 3, height: Math.round((h + 40) * 75) }, listed())).toBe(true);
    await refresh();
    expect([editor.revision, box(3, 0).h]).toEqual([2, h + 40]);
  });

  test('an edit that leaves the dragged line as it was does not drop the drag', async () => {
    const { host, editor, t, box, said, edits, listed } = await setup();
    const row = (r: number, h: number): LineCmd => ({ kind: 'TableRowHeight', table: t.at, top: r, bottom: r, height: Math.round(h * 75) });
    const h = box(1, 0).h;
    const from = listed();
    // 칸에 친 글과 다른 줄의 높이는 이 줄의 금을 바꾸지 않는다. 문서 번호만 다르다.
    editor.dispatch({ kind: 'type', text: '가' });
    expect(await lineDrop(host, row(2, h + 10), from)).toBe(true);
    expect(await lineDrop(host, row(1, h + 40), from)).toBe(true);
    expect(await lineDrop(host, { kind: 'TableMoveLine', table: t.at, line: 1, delta: 750 }, from)).toBe(true);
    expect(edits().map((c) => c[0].kind)).toEqual(['InsertText', 'TableRowHeight', 'TableRowHeight', 'TableMoveLine']);
    // 그 줄이나 칸 너비가 그사이 바뀌었으면 옛 자리에서 끈 것이다.
    expect(await lineDrop(host, row(1, h + 20), from)).toBe(false);
    expect(said.at(-1)).toBe(TABLE_TEXT.lineStale);
    expect(await lineDrop(host, { kind: 'TableMoveLine', table: t.at, line: 2, delta: 750 }, from)).toBe(false);
    expect(edits()).toHaveLength(4);
  });

  test('a drag is not sent to another table that took the number, nor when the list does not come', async () => {
    const { host, editor, fake, box, t, said, edits, listed } = await setup();
    const cmd: LineCmd = { kind: 'TableRowHeight', table: t.at, top: 1, bottom: 1, height: Math.round((box(1, 0).h + 40) * 75) };
    const from = listed();
    editor.dispatch({ kind: 'type', text: '가' });
    await editor.idle();
    const real = fake.tables.bind(fake);
    // 앞에 똑같은 표가 하나 늘었다: 같은 번호가 이제 다른 표다.
    fake.tables = async (id, pages) => {
      const r = await real(id, pages);
      for (const p of r.pages) if (p.tables.length) p.tables = [...p.tables, { ...p.tables[0], at: { ...t.at, para: t.at.para + 1 } }];
      return r;
    };
    expect(await lineDrop(host, cmd, from)).toBe(false);
    fake.tables = () => Promise.reject(new BackendError({ code: 'NOT_FOUND', message: '닫힌 문서' }));
    expect(await lineDrop(host, cmd, from)).toBe(false);
    expect(said).toEqual([TABLE_TEXT.lineStale, TABLE_TEXT.lineStale]);
    fake.tables = real;
    // 목록을 다시 묻는 동안 친 글은 금을 옮긴 뒤에 들어간다.
    fake.setLatency(5);
    const drop = lineDrop(host, cmd, from);
    editor.dispatch({ kind: 'type', text: '나' });
    expect(await drop).toBe(true);
    await editor.idle();
    expect(edits().map((c) => c[0].kind)).toEqual(['InsertText', 'TableRowHeight', 'InsertText']);
  });

  test('nothing changed is said even when the session numbers lag behind the core', async () => {
    const { host, editor, tables, said } = await setup();
    // 조합을 지우고 탭을 다녀온 편집 세션은 옛 번호에서 시작한다. 표 목록의 번호는 핵심부의 것이다.
    await runBar(host, '배경', '노랑');
    tables.want([0], editor.revision);
    await wait();
    editor.revision = 0;
    await runBar(host, '배경', '노랑');
    expect(said).toEqual([announceText.fillChanged, announceText.unchanged]);
  });

  test('a command with nothing to do keeps the chosen cells for the next one', async () => {
    const { host, tables, t, edits, said } = await setup();
    const range = { top: 1, left: 0, bottom: 1, right: 2 };
    tables.adopt({ table: t.at, range });
    for (const text of ['위', '위', '여백 3']) expect(await runBar(host, '칸', text)).toBe(true);
    // 두 번째는 바뀐 것이 없다고 말한다.
    expect(said).toEqual([announceText.aligned.top, announceText.unchanged, announceText.padChanged]);
    expect(tables.selection?.range).toEqual(range);
    expect(edits().at(-1)).toMatchObject([{ kind: 'TablePad', range }]);
  });

  test('tab switch mid-op keeps sessions apart', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const a = await setup({ fake });
    const b = await setup({ fake });
    fake.setLatency(20);
    a.tables.adopt({ table: a.t.at, range: { top: 1, left: 0, bottom: 1, right: 1 } });
    const op = runTable(a.host, { name: '합치기' });
    // 결과를 받기 전에 다른 문서에서 칸을 고른다.
    b.tables.adopt({ table: b.t.at, range: { top: 2, left: 2, bottom: 2, right: 2 } });
    const revB = b.editor.revision;
    expect(await op).toBe(true);
    expect(a.edits()).toHaveLength(1);
    expect(b.edits()).toHaveLength(0);
    expect(a.tables.selection!.range).toEqual({ top: 1, left: 0, bottom: 1, right: 1 });
    expect(b.tables.selection!.range).toEqual({ top: 2, left: 2, bottom: 2, right: 2 });
    expect(b.editor.revision).toBe(revB);
    expect(b.said).toEqual([]);
  });

  test('locked table: tool lock line, command → 잠김 알림', async () => {
    const { host, tables, editor, said, rejected } = await setup({ lock: true });
    const tgt = toolTarget(tables, editor.caret!.pos)!;
    expect(tgt.table.locked).toBe(true);
    expect(tableTools({ table: tgt.table, selection: null, caret: editor.caret!.pos, open: 'main' }).items).toEqual([
      { id: 'locked', label: TABLE_TEXT.locked, disabled: true, readout: true },
    ]);
    expect(await runTable(host, { name: '줄아래' })).toBe(false);
    // 잠김은 표 글귀가 아니라 기존 길(편집 거절 알림)로 간다.
    expect(rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
    expect(said).toEqual([]);
  });

  test('/표 3x4 inserts at caret, announces 표 넣음', async () => {
    const { host, editor, said, edits } = await setup();
    await editor.caretAt(outside);
    const before = edits().length;
    expect(await runBar(host, '표', '3x4')).toBe(true);
    expect(edits().slice(before)).toEqual([[{ kind: 'TableCreate', at: outside, rows: 3, cols: 4 }]]);
    expect(said.at(-1)).toBe(announceText.created);
    // 인자 오류와 표 밖 명령은 보내지 않고 글귀만.
    expect(await runBar(host, '표', '0x1')).toBe(false);
    expect(said.at(-1)).toBe(TABLE_TEXT.tableSize);
    await editor.caretAt(outside);
    expect(await runBar(host, '줄위', '')).toBe(false);
    expect(said.at(-1)).toBe(TABLE_TEXT.notInTable);
    expect(edits()).toHaveLength(before + 1);
  });

  test('one-row delete shows the one-row text from the core code', async () => {
    const { host, fake, said, rejected } = await setup();
    fake.rejectNextEdit('TABLE_TOO_NARROW');
    expect(await runTable(host, { name: '칸오른쪽' })).toBe(false);
    expect(said.at(-1)).toBe(TABLE_TEXT.tooNarrow);
    expect(rejected).toEqual([]);
  });
});
