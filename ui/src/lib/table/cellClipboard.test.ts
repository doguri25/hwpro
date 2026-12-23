import { beforeEach, describe, expect, test } from 'vitest';
import type { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import type { CellRange, DocTables, EditCmd, TextPos } from '../protocol';
import { CellClipboard, FILL_MAX, noteCopy } from './cellClipboard';
import { cellAt } from './grid';
import { tableKey, type TableHost } from './tableRoutes';
import { TableSession } from './tableSession.svelte';
import { TABLE_TEXT } from './tableText';

const wait = (ms = 10) => new Promise<void>((r) => setTimeout(r, ms));
const body = (para: number, offset = 0): TextPos => ({ section: 0, para, offset, cell: [] });
const at = (top: number, left: number, bottom = top, right = left): CellRange => ({ top, left, bottom, right });

beforeEach(() => noteCopy('', false));

/**
 * 3×3 표(첫 줄 앞 두 칸은 합침)가 문단 1에 있는 문서: 합침 합침 C / D E F / G H I.
 * 문서 보기처럼 수정 번호가 바뀔 때마다 표 목록을 다시 묻는다.
 */
async function setup(opts: { lock?: number[] } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const docId = fake.addTableSample('t.hwp').docId;
  if (opts.lock) {
    fake.lockParagraph(docId, 1);
    fake.openCells = new Set(opts.lock);
  }
  const rejected: BackendError[] = [];
  const said: string[] = [];
  let tables: TableSession;
  const editor: EditorSession = new EditorSession(fake, docId, () => tables.want([0], editor.revision), undefined, (e) => rejected.push(e));
  tables = new TableSession(fake, docId);
  tables.want([0], editor.revision);
  await wait();
  const host: TableHost = { editor, tables, say: (m) => said.push(m), rejected: (e) => rejected.push(e) };
  const clip = new CellClipboard(host, fake, docId);
  const ref = tables.items.get(0)![0].at;
  const box = (r: number, c: number) => cellAt(tables.grid(ref)!, r, c)!;
  const select = (r: CellRange) => tables.adopt({ table: ref, range: r });
  await editor.caretAt(box(1, 1).start);
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await editor.idle();
      await wait();
    }
  };
  /** 표마다 칸 글을 줄로(합친 칸의 나머지 자리는 빠진다). */
  const texts = (n = 0) => {
    const t = fake.tableState(docId, fake.tableRefs(docId)[n]);
    return Array.from({ length: t.rows }, (_, r) => t.cells.filter((c) => c.row === r).map((c) => c.text));
  };
  const edits = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const paste = async (text: string, html = '') => {
    if (!clip.paste({ text, html })) editor.dispatch({ kind: 'paste', text });
    await settle();
  };
  return { fake, docId, editor, tables, host, clip, ref, box, select, settle, texts, edits, paste, said, rejected };
}
const ORIGIN = [['합침', 'C'], ['D', 'E', 'F'], ['G', 'H', 'I']];

describe('칸 붙여넣기', () => {
  test('고른 칸 왼쪽 위부터 나눠 넣고, 되돌리기 한 번에 모두 돌아온다. 붙인 칸들이 골라져 있다', async () => {
    const s = await setup();
    s.select(at(1, 1));
    await s.paste('1\t2\n3\t4\n');
    expect(s.texts()).toEqual([['합침', 'C'], ['D', '1', '2'], ['G', '3', '4']]);
    expect(s.edits()).toHaveLength(1);
    expect(s.tables.selection).toEqual({ table: s.ref, range: at(1, 1, 2, 2) });
    expect(s.editor.caret?.pos).toEqual({ ...s.box(1, 1).start, offset: 1 });
    expect(s.said).toEqual([]);
    s.editor.dispatch({ kind: 'undo' });
    await s.settle();
    expect(s.texts()).toEqual(ORIGIN);
  });

  test('커서만 칸 안이면 그 칸부터 넣고, 표 밖 값은 넣지 않았다고 알린다', async () => {
    const s = await setup();
    await s.editor.caretAt(s.box(2, 1).start);
    await s.paste('1\t2\t3\n4\t5\t6');
    expect(s.texts()).toEqual([['합침', 'C'], ['D', 'E', 'F'], ['G', '1', '2']]);
    expect(s.said).toEqual(['표 밖의 4칸은 넣지 않았습니다.']);
    expect(s.tables.selection?.range).toEqual(at(2, 1, 2, 2));
  });

  test('한 칸짜리 글은 고른 칸마다, 줄바꿈은 문단으로', async () => {
    const s = await setup();
    s.select(at(1, 0, 2, 1));
    await s.paste('가\n나');
    expect(s.texts()).toEqual([['합침', 'C'], ['가\n나', '가\n나', 'F'], ['가\n나', '가\n나', 'I']]);
    expect(s.edits()).toHaveLength(1);
  });

  test('합친 칸에는 왼쪽 위 자리의 값만', async () => {
    const s = await setup();
    s.select(at(0, 0, 0, 1));
    await s.paste('1\t2\t3');
    expect(s.texts()[0]).toEqual(['1', '3']);
    expect(s.said).toEqual(['합친 칸에 가린 1칸은 넣지 않았습니다.']);
  });

  test('칸 안이어도 묶음이 아닌 글이나 글을 골랐을 때는 지금처럼 글로', async () => {
    const s = await setup();
    await s.paste('글');
    expect(s.texts()[1]).toEqual(['D', '글E', 'F']);
    expect(s.tables.selection).toBeNull();
  });

  test('잠긴 칸은 건너뛰고 알린다. 모두 잠겼으면 보내지 않는다', async () => {
    const s = await setup({ lock: [2, 4] }); // D(2)와 F(4)만 열림
    s.select(at(1, 0));
    await s.paste('1\t2\t3');
    expect(s.texts()[1]).toEqual(['1', 'E', '3']);
    expect(s.said).toEqual(['잠긴 1칸은 넣지 않았습니다.']);
    s.select(at(2, 0));
    await s.paste('1\t2');
    expect(s.edits()).toHaveLength(1);
    expect(s.said[1]).toBe('잠긴 2칸은 넣지 않았습니다.');
  });

  test('글만 고칠 수 있는 칸이 섞여 거절되면 문단을 나누는 칸을 빼고 다시 넣는다', async () => {
    const s = await setup();
    s.select(at(1, 0));
    s.fake.rejectNextEdit('PART_LOCKED');
    await s.paste('1\t"가\n나"\t3');
    expect(s.texts()[1]).toEqual(['1', 'E', '3']);
    expect(s.said).toEqual(['잠긴 1칸은 넣지 않았습니다.']);
    expect(s.rejected).toEqual([]);
    // 그래도 안 되면 하나도 넣지 않고 까닭을 말한다.
    s.fake.rejectNextEdit('PART_LOCKED');
    await s.paste('5\t6');
    expect(s.texts()[1]).toEqual(['1', 'E', '3']);
    expect(s.said[1]).toBe(TABLE_TEXT.pasteAllLocked);
  });

  test('바로 뒤에 친 글은 붙인 다음에 들어가고, 고른 칸이 풀려도 고른 칸에 붙는다', async () => {
    const s = await setup();
    s.fake.setLatency(5);
    s.select(at(1, 1, 2, 2));
    s.clip.paste({ text: '1\t2', html: '' });
    // 글을 치면 칸 고르기가 풀린다(편집면).
    s.clip.touch();
    s.tables.clear();
    s.editor.dispatch({ kind: 'type', text: '뒤' });
    await wait(100);
    await s.settle();
    expect(s.texts()).toEqual([['합침', 'C'], ['D', '1뒤', '2'], ['G', '1', '2']]);
    expect(s.tables.selection).toBeNull();
  });

  test('앞선 글쇠가 도는 중이면 제 차례의 커서와 칸 선택으로 정한다', async () => {
    const s = await setup();
    s.fake.setLatency(5);
    void tableKey(s.host, { kind: 'nextCell' }); // E → F
    s.clip.paste({ text: '1\t2', html: '' });
    void s.editor.caretAt(s.box(1, 0).start);
    void tableKey(s.host, { kind: 'selectCell' });
    s.clip.paste({ text: '셋', html: '' });
    await wait(150);
    await s.settle();
    expect(s.texts()[1]).toEqual(['셋', 'E', '1']);
    expect(s.said).toEqual(['표 밖의 1칸은 넣지 않았습니다.']);
  });

  test('너무 많은 칸이나 긴 글은 하나도 넣지 않고 알린다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    await s.editor.applyBatch([{ kind: 'TableCreate', at: body(6), rows: 60, cols: 20 }]);
    await s.settle();
    const ref = s.fake.tableRefs(s.docId)[1];
    s.tables.want([0, 1], s.editor.revision);
    await wait();
    s.tables.adopt({ table: ref, range: at(0, 0, 59, 19) });
    const before = s.edits().length;
    await s.paste('값');
    expect(s.said).toEqual([TABLE_TEXT.pasteTooMany(FILL_MAX)]);
    s.tables.adopt({ table: ref, range: at(0, 0, 9, 19) });
    await s.paste('가'.repeat(6000));
    expect(s.said[1]).toBe(TABLE_TEXT.pasteTooLong);
    expect(s.edits()).toHaveLength(before);
  });

  test('화면 밖 쪽의 칸까지 읽어 넣는다(긴 표)', async () => {
    const s = await setup();
    const whole = s.fake.tables.bind(s.fake);
    // 표의 줄마다 한 쪽씩: 문서 보기는 첫 쪽과 다음 쪽만 안다.
    s.fake.tables = async (docId, pages): Promise<DocTables> => {
      const r = await whole(docId, [0]);
      return { ...r, pages: pages.map((page) => ({ page, tables: r.pages[0].tables.flatMap((t) => (page < 12 ? [{ ...t, page, cells: t.cells.filter((c) => page === c.row * 5) }] : [])) })) };
    };
    s.tables.reload();
    await wait();
    expect(s.tables.grid(s.ref)!.cells).toHaveLength(2);
    s.select(at(0, 2));
    await s.paste('1\n2\n3'.replace(/\n/g, '\n'), '<table><tr><td>1</td></tr><tr><td>2</td></tr><tr><td>3</td></tr></table>');
    expect(s.texts()).toEqual([['합침', '1'], ['D', 'E', '2'], ['G', 'H', '3']]);
  });
});

describe('본문에 붙이기', () => {
  test('묶음은 새 표가 되고(되돌리기 두 번), 뒤에 친 글은 그 뒤에 들어간다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    await s.paste('1\t2\n3\t"가\n나"');
    expect(s.fake.tableRefs(s.docId)).toHaveLength(2);
    expect(s.texts(1)).toEqual([['1', '2'], ['3', '가\n나']]);
    expect(s.tables.selection).toEqual({ table: s.fake.tableRefs(s.docId)[1], range: at(0, 0, 1, 1) });
    s.editor.dispatch({ kind: 'undo' });
    s.editor.dispatch({ kind: 'undo' });
    await s.settle();
    expect(s.fake.tableRefs(s.docId)).toHaveLength(1);
  });

  test('표를 만들 수 없으면 글로 넣고 알린다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    s.fake.rejectNextEdit('ODT_EDIT_UNSUPPORTED');
    await s.paste('1\t2');
    expect(s.fake.textOf(s.docId)[6]).toBe('1\t2표 뒤 문단입니다.');
    expect(s.said).toEqual([TABLE_TEXT.pasteAsText]);
    await s.paste(Array.from({ length: 2 }, () => '가\t'.repeat(20) + '나').join('\n'));
    expect(s.said[1]).toBe(TABLE_TEXT.pasteBigAsText);
    expect(s.fake.tableRefs(s.docId)).toHaveLength(1);
    expect(s.rejected).toEqual([]);
  });

  test('머리말 안에서는 글로 넣는다', async () => {
    const s = await setup();
    s.fake.setMargin(s.docId, 'header', { paras: ['머리말'] });
    await s.editor.enterZone(0, 'header');
    await s.paste('1\t2');
    expect(s.fake.tableRefs(s.docId)).toHaveLength(1);
    expect(s.edits().flat().some((c) => c.kind === 'TableCreate')).toBe(false);
    expect(s.said).toEqual([]);
    expect(s.edits()).toHaveLength(1);
  });

  test('글을 골랐으면 그 글을 갈아 넣는다(표를 만들지 않는다)', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    s.editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    await s.editor.idle();
    await s.paste('1\t2');
    expect(s.fake.textOf(s.docId)[6]).toBe('1\t2 뒤 문단입니다.');
  });
});

describe('칸 복사·잘라내기', () => {
  /** 복사 사건의 클립보드 흉내. */
  const board = () => {
    const store: Record<string, string> = {};
    return { store, data: { setData: (t: string, v: string) => (store[t] = v) } as unknown as DataTransfer };
  };

  test('읽어 두었으면 사건 안에서 글과 표를 함께 쓴다', async () => {
    const s = await setup();
    s.select(at(0, 0, 1, 2));
    const { store, data } = board();
    expect(s.clip.copyNow(data, false)).toBe(false);
    s.clip.watch();
    await wait(120);
    expect(s.clip.copyNow(data, false)).toBe(true);
    expect(store['text/plain']).toBe('합침\t\tC\nD\tE\tF');
    expect(store['text/html']).toContain('<td colspan="2">합침</td><td>C</td>');
    // 문서가 달라지면 옛 글을 쓰지 않는다.
    await s.editor.applyBatch([{ kind: 'InsertText', at: s.box(1, 0).start, text: '새' }]);
    expect(s.clip.copyNow(data, false)).toBe(false);
  });

  test('곧바로 붙이면 방금 복사한 칸이 붙는다(클립보드에 쓰기 전)', async () => {
    const s = await setup();
    s.fake.setLatency(3);
    s.select(at(1, 0, 1, 1));
    let wrote: () => void = () => {};
    const { text, done } = s.clip.copyLater(false, () => new Promise((r) => (wrote = r)));
    // 화살표로 다른 칸을 고른 뒤 붙인다: 복사는 그 전에 고른 칸의 것이다.
    s.clip.touch();
    s.select(at(2, 1));
    s.clip.paste({ text: '옛 글', html: '' }, text);
    await wait(100);
    await s.settle();
    expect(s.texts()[2]).toEqual(['G', 'D', 'E']);
    wrote();
    expect(await done).toBe(true);
  });

  test('앞선 F5가 도는 중에 복사해도 그 칸을 복사한다. 칸을 고르지 않았으면 글 선택이다', async () => {
    const s = await setup();
    s.fake.setLatency(3);
    void s.editor.caretAt(s.box(2, 2).start);
    void tableKey(s.host, { kind: 'selectCell' });
    expect(s.clip.copies).toBe(true);
    const wrote: string[] = [];
    expect(await s.clip.copyLater(false, async (t) => void wrote.push(t)).done).toBe(true);
    s.tables.clear();
    void s.editor.caretAt(body(6));
    s.editor.dispatch({ kind: 'move', motion: 'right', extend: true });
    expect(await s.clip.copyLater(false, async (t) => void wrote.push(t)).done).toBe(true);
    void s.editor.caretAt(body(6));
    expect(await s.clip.copyLater(false, async (t) => void wrote.push(t)).done).toBe(false);
    expect(wrote).toEqual(['I', '표']);
  });

  test('잘라내기는 쓴 뒤에 한 묶음으로 지우고, 못 썼으면 지우지 않는다', async () => {
    const s = await setup();
    s.select(at(1, 0, 2, 0));
    await expect(s.clip.copyLater(true, () => Promise.reject(new Error('막힘'))).done).rejects.toThrow('막힘');
    await s.settle();
    expect(s.texts()).toEqual(ORIGIN);
    let wrote = '';
    await s.clip.copyLater(true, async (t) => void (wrote = t)).done;
    await s.settle();
    expect(wrote).toBe('D\nG');
    expect(s.texts()).toEqual([['합침', 'C'], ['', 'E', 'F'], ['', 'H', 'I']]);
    expect(s.edits()).toHaveLength(1);
    expect(s.tables.selection?.range).toEqual(at(1, 0, 2, 0));
    s.editor.dispatch({ kind: 'undo' });
    await s.settle();
    expect(s.texts()).toEqual(ORIGIN);
  });

  test('잘라내고 같은 칸에 곧바로 붙이면 글이 그대로 남는다', async () => {
    const s = await setup();
    s.fake.setLatency(3);
    s.select(at(1, 0, 1, 1));
    const { text, done } = s.clip.copyLater(true, () => wait(5));
    s.clip.paste({ text: '', html: '' }, text);
    await done;
    await wait(80);
    await s.settle();
    expect(s.texts()[1]).toEqual(['D', 'E', 'F']);
  });
});
