import { beforeEach, describe, expect, test } from 'vitest';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import { drained, EditorSession } from '../edit/editor.svelte';
import type { CellRange, DocTables, EditCmd, PicItem, TableRef, TextPos } from '../protocol';
import type { Copied } from '../edit/clipboard';
import { noteCopy } from '../edit/copies';
import { holdAnswer } from '../edit/holdAnswer';
import { CellClipboard, FILL_MAX } from './cellClipboard';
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

  test('정해 둔 다음 글 모양은 줄에서 기다린 붙이기에도 실린다. 붙인 뒤에는 풀린다', async () => {
    const looks = (s: Awaited<ReturnType<typeof setup>>) => s.edits().at(-1)!.map((c) => (c.kind === 'FormatChars' ? c.props : c.kind));
    // 앞서 친 Enter의 답이 오기 전에 붙인다.
    const s = await setup();
    await s.editor.addPending({ bold: true });
    s.editor.dispatch({ kind: 'enter' });
    await s.paste('글');
    expect(looks(s)).toEqual(['InsertText', { bold: true }]);
    expect(s.editor.pending).toBeNull();
    // 메뉴로 붙여 클립보드를 읽는 동안 기다린다.
    const m = await setup();
    await m.editor.addPending({ italic: true });
    expect(m.clip.paste({ text: '', html: '' }, wait().then(() => '글'))).toBe(true);
    await m.settle();
    expect(looks(m)).toEqual(['InsertText', { italic: true }]);
    expect(m.editor.pending).toBeNull();
    // 표로 붙은 뒤에도 풀린다.
    const c = await setup();
    await c.editor.addPending({ bold: true });
    c.editor.dispatch({ kind: 'enter' });
    await c.paste('1\t2');
    expect(c.texts()[1]).toEqual(['D', '1', '2']);
    expect(c.editor.pending).toBeNull();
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

describe('붙인 값이 닿는 곳만 바뀐다', () => {
  test('칸 안에 줄이 둘인 웹 표를 붙여도 아랫줄 칸은 그대로다', async () => {
    const s = await setup();
    s.select(at(1, 0));
    await s.paste('가\n나\t다', '<table><tr><td>가<br>나</td><td>다</td></tr></table>');
    expect(s.texts()).toEqual([['합침', 'C'], ['가\n나', '다', 'F'], ['G', 'H', 'I']]);
  });

  test('워드의 칸 폭 줄이나 넘치게 적은 colspan이 붙어 와도 옆과 아래 칸은 그대로다', async () => {
    const s = await setup();
    s.select(at(1, 0));
    await s.paste('제목\t비고\r\n', '<table><tr><td colspan=2><p>제목</p></td><td><p>비고</p></td></tr><tr height=0><td width=80></td><td width=80></td><td width=80></td></tr></table>');
    expect(s.texts()).toEqual([['합침', 'C'], ['제목', '', '비고'], ['G', 'H', 'I']]);
    const t = await setup();
    t.select(at(1, 0));
    await t.paste('이름\n별칭\t값\n합계', '<table><tr><td>이름<br>별칭</td><td>값</td></tr><tr><td colspan="100%">합계</td></tr></table>');
    expect(t.texts()).toEqual([['합침', 'C'], ['이름\n별칭', '값', 'F'], ['합계', '', 'I']]);
    expect(t.tables.selection?.range).toEqual(at(1, 0, 2, 1));
    expect(t.said).toEqual([]);
  });

  test('들여쓴 문장은 커서 자리에 글로 들어가고 옆 칸은 그대로다', async () => {
    const s = await setup();
    await s.editor.caretAt(s.box(1, 0).start);
    await s.paste('\t들여쓴 문장', '<p>들여쓴 문장</p>');
    expect(s.texts()[1]).toEqual(['\t들여쓴 문장D', 'E', 'F']);
  });

  test('글이 같은 칸은 건드리지 않는다(모양과 안의 것이 남는다). 모두 같으면 보내지 않는다', async () => {
    const s = await setup();
    s.select(at(1, 0, 1, 2));
    await s.paste('D\tE\tF');
    expect(s.edits()).toEqual([]);
    expect(s.tables.selection?.range).toEqual(at(1, 0, 1, 2));
    await s.paste('D\t새\tF');
    expect(s.texts()[1]).toEqual(['D', '새', 'F']);
    expect(s.edits()).toHaveLength(1);
    expect(new Set(s.edits()[0].map((c) => JSON.stringify('from' in c ? c.from.cell : 'at' in c ? (c.at as TextPos).cell : null)))).toEqual(new Set([JSON.stringify(s.box(1, 1).start.cell)]));
  });

  test('글이 같은 칸은 잠겨 있어도 잠긴 칸으로 세지 않는다', async () => {
    const s = await setup({ lock: [2, 4] });
    s.select(at(1, 0));
    await s.paste('1\tE\t3');
    expect(s.texts()[1]).toEqual(['1', 'E', '3']);
    expect(s.said).toEqual([]);
  });

  /** 둘째 문단(번호 1)의 2×2 표 가운데 (1,1) 칸에 2×2 표가 든 문서. `words`면 그 칸에 글도 넣는다. */
  async function nested(words: boolean) {
    const s = await setup();
    const docId = s.fake.addNestedTableSample('n.hwp').docId;
    let tables: TableSession;
    const editor: EditorSession = new EditorSession(s.fake, docId, () => tables.want([0], editor.revision));
    tables = new TableSession(s.fake, docId);
    tables.want([0], editor.revision);
    await wait();
    const ref = tables.items.get(0)!.find((t) => t.at.cell.length === 0)!.at;
    const clip = new CellClipboard({ ...s.host, editor, tables }, s.fake, docId);
    const box = (r: number, c: number) => cellAt(tables.grid(ref)!, r, c)!;
    if (words) {
      const start = box(1, 1).start;
      const para = (n: number): TextPos => ({ ...start, cell: [{ ...start.cell[0], para: n }] });
      await editor.applyBatch([
        { kind: 'InsertText', at: start, text: '예산 내역' },
        { kind: 'SplitParagraph', at: { ...start, offset: 5 } },
        { kind: 'SplitParagraph', at: para(1) },
        { kind: 'InsertText', at: para(2), text: '비고' },
      ]);
      await wait(20);
    }
    const before = s.edits().length;
    return { ...s, docId, editor, tables, clip, ref, box, sent: () => s.edits().slice(before).flat() };
  }

  test('안에 표가 든 칸은 잘라내도 지우지 않고 알린다', async () => {
    const n = await nested(false);
    n.tables.adopt({ table: n.ref, range: at(1, 0, 1, 1) });
    n.clip.watch();
    await wait(120);
    const store: Record<string, string> = {};
    expect(n.clip.copyNow({ setData: (t: string, v: string) => (store[t] = v) } as unknown as DataTransfer, true)).toBe(true);
    await n.editor.idle();
    expect(n.sent()).toEqual([{ kind: 'DeleteRange', from: n.box(1, 0).start, to: { ...n.box(1, 0).start, offset: 1 } }]);
    expect(n.said).toEqual(['안에 표나 그림이 든 1칸은 지우지 않았습니다.']);
  });

  test('안에 표가 든 칸은 메뉴로 잘라내거나 덮어써도 그대로 두고 알린다', async () => {
    const n = await nested(true);
    n.tables.adopt({ table: n.ref, range: at(1, 1) });
    let wrote = '';
    await n.clip.copyLater(true, async (t) => void (wrote = t)).done;
    await wait(20);
    expect(wrote).toBe('"예산 내역\n\n비고"');
    expect(n.sent()).toEqual([]);
    expect(n.said).toEqual(['안에 표나 그림이 든 1칸은 지우지 않았습니다.']);
    n.tables.adopt({ table: n.ref, range: at(1, 0, 1, 1) });
    n.clip.paste({ text: '100\t200', html: '' });
    await n.editor.idle();
    expect(n.fake.tableState(n.docId, n.ref).cells.map((c) => c.text)).toEqual(['가', '나', '100', '예산 내역\n\n비고']);
    expect(n.said[1]).toBe('안에 표나 그림이 든 1칸은 넣지 않았습니다.');
  });

  test('글 가운데에 그림이 든 칸도 그대로 둔다. 칸 맨 앞의 그림은 핵심부가 지키므로 글만 바꾼다', async () => {
    const s = await setup();
    await s.editor.applyBatch([{ kind: 'InsertText', at: { ...s.box(1, 1).start, offset: 1 }, text: '현장' }]);
    await s.settle();
    const pic = (anchor: TextPos) => ({ at: { section: 0, para: 1, cell: anchor.cell, control: 0 }, anchor, page: 0 }) as unknown as PicItem;
    s.fake.docPictures = async (docId, pages) => ({
      docId, revision: s.editor.revision,
      pages: pages.map((page) => ({ page, pictures: page === 0 ? [pic(s.box(1, 0).start), pic({ ...s.box(1, 1).start, offset: 1 })] : [] })),
    });
    s.select(at(1, 0));
    await s.paste('1\t2\t3');
    expect(s.texts()[1]).toEqual(['1', 'E현장', '3']);
    expect(s.said).toEqual(['안에 표나 그림이 든 1칸은 넣지 않았습니다.']);
    s.select(at(1, 0, 1, 2));
    await s.clip.copyLater(true, async () => {}).done;
    await s.settle();
    expect(s.texts()[1]).toEqual(['', 'E현장', '']);
    expect(s.said[1]).toBe('안에 표나 그림이 든 1칸은 지우지 않았습니다.');
  });
});

// 탭을 바꾸면 하던 일을 다 한 뒤에 내려간다(view/tabSwitch.test.ts). 그 밖에 내려가는 때는 문서가 닫히거나 멈춘 때뿐이다.
test('붙이는 동안 세션이 내려가도 멈춰 있지 않고, 말하지 않는다', async () => {
  for (const when of [0, 5, 30]) {
    const s = await setup();
    await s.editor.caretAt(body(6));
    s.fake.setLatency(10);
    s.clip.paste({ text: '1\t2', html: '' });
    await wait(when);
    s.editor.dispose();
    s.fake.docEdit = () => Promise.reject(new BackendError({ code: 'UNKNOWN_DOC', message: '' }));
    await drained(s.docId);
    await wait(30);
    expect(s.said).toEqual([]);
    expect(s.rejected).toEqual([]);
  }
});

describe('칸을 모양째 붙이기', () => {
  /** 고른 칸을 사건 안에서 복사(잘라내기)하고 클립보드에 실린 것을 준다. */
  async function copy(s: { tables: TableSession; clip: CellClipboard; ref: TableRef; editor: EditorSession }, r: CellRange, cut = false) {
    s.tables.adopt({ table: s.ref, range: r });
    s.clip.watch();
    await wait(120);
    const store: Record<string, string> = {};
    expect(s.clip.copyNow({ setData: (t: string, v: string) => (store[t] = v) } as unknown as DataTransfer, cut)).toBe(true);
    s.tables.clear();
    return { text: store['text/plain'], html: store['text/html'] };
  }
  const YELLOW = '#fff2cc';
  const paint = (s: { editor: EditorSession; ref: TableRef }, range: CellRange) => s.editor.applyBatch([{ kind: 'TableFill', table: s.ref, range, color: YELLOW }]);
  const fills = (s: Awaited<ReturnType<typeof setup>>) => s.fake.tableState(s.docId, s.ref).cells.map((c) => c.fill);

  test('배경까지 붙고 되돌리기 한 번에 돌아온다. 붙은 칸이 골라지고 커서는 첫 칸 글의 끝이다', async () => {
    const s = await setup();
    await paint(s, at(1, 0));
    await s.settle();
    const c = await copy(s, at(1, 0, 1, 1));
    const before = s.edits().length;
    s.select(at(2, 1));
    await s.paste(c.text, c.html);
    expect(s.texts()).toEqual([['합침', 'C'], ['D', 'E', 'F'], ['G', 'D', 'E']]);
    expect(fills(s)).toEqual([null, null, YELLOW, null, null, null, YELLOW, null]);
    expect(s.edits().slice(before).flat().map((x) => x.kind)).toEqual(['TablePaste']);
    expect(s.tables.selection?.range).toEqual(at(2, 1, 2, 2));
    expect(s.editor.caret?.pos).toEqual({ ...s.box(2, 1).start, offset: 1 });
    expect(s.said).toEqual([]);
    s.editor.dispatch({ kind: 'undo' });
    await s.settle();
    expect([s.texts(), fills(s)[6]]).toEqual([ORIGIN, null]);
  });

  test('합친 칸을 나눠진 칸들에 붙이면 가려 있던 자리는 비운다', async () => {
    const s = await setup();
    const c = await copy(s, at(0, 0, 1, 1));
    s.select(at(1, 1));
    await s.paste(c.text, c.html);
    expect(s.texts()).toEqual([['합침', 'C'], ['D', '합침', ''], ['G', 'D', 'E']]);
  });

  test('잘라낸 칸도 모양째 붙는다. 지우기는 기억한 뒤에 한다', async () => {
    const s = await setup();
    await paint(s, at(1, 0));
    await s.settle();
    const c = await copy(s, at(1, 0), true);
    await s.settle();
    expect(s.texts()[1]).toEqual(['', 'E', 'F']);
    s.select(at(2, 2));
    await s.paste(c.text, c.html);
    expect([s.texts()[2], fills(s)[7]]).toEqual([['G', 'H', 'D'], YELLOW]);
  });

  test('칸 하나를 떠 와 커서만 두면 빈칸은 그 칸이 되고, 글이 있는 칸에는 글로 끼운다', async () => {
    const s = await setup();
    await paint(s, at(1, 0));
    await s.editor.applyBatch([{ kind: 'DeleteRange', from: s.box(2, 2).start, to: s.box(2, 2).end }]);
    await s.settle();
    const c = await copy(s, at(1, 0));
    await s.editor.caretAt(s.box(2, 2).start);
    await s.paste(c.text, c.html);
    expect([s.texts()[2][2], fills(s)[7]]).toEqual(['D', YELLOW]);
    await s.editor.caretAt(s.box(2, 1).end);
    s.tables.clear();
    await s.paste(c.text, c.html);
    expect([s.texts()[2][1], fills(s)[6]]).toEqual(['HD', null]);
  });

  test('본문에는 모양까지 같은 새 표를 한 번에 만든다. 글만 든 칸 하나는 글이다', async () => {
    const s = await setup();
    await paint(s, at(0, 0));
    await s.settle();
    const c = await copy(s, at(0, 0, 1, 2));
    const before = s.edits().length;
    await s.editor.caretAt(body(6, 0));
    await s.paste(c.text, c.html);
    expect(s.edits().slice(before).flat().map((x) => x.kind)).toEqual(['TablePasteNew']);
    const t = s.fake.tableState(s.docId, s.fake.tableRefs(s.docId)[1]);
    expect(t.cells.map((x) => [x.text, x.colSpan, x.fill])).toEqual([['합침', 2, YELLOW], ['C', 1, null], ['D', 1, null], ['E', 1, null], ['F', 1, null]]);
    const one = await copy(s, at(1, 0));
    await s.editor.caretAt(body(0, 0));
    await s.paste(one.text, one.html);
    expect(s.fake.tableRefs(s.docId)).toHaveLength(2);
    expect(s.fake.textOf(s.docId)[0]).toBe('D표 앞 문단입니다.');
  });

  test('글 없이 표만 든 칸도 붙는다: 빈칸에는 그 표가, 본문에는 한 칸짜리 표가 생긴다', async () => {
    const s = await setup();
    const docId = s.fake.addNestedTableSample('n.hwp').docId;
    let tables: TableSession;
    const editor: EditorSession = new EditorSession(s.fake, docId, () => tables.want([0], editor.revision));
    tables = new TableSession(s.fake, docId);
    tables.want([0], editor.revision);
    await wait();
    const ref = tables.items.get(0)!.find((t) => t.at.cell.length === 0)!.at;
    const clip = new CellClipboard({ ...s.host, editor, tables }, s.fake, docId);
    const c = await copy({ tables, clip, ref, editor }, at(1, 1));
    expect(c.text).toBe('');
    // 다른 문서의 빈칸.
    await s.editor.applyBatch([{ kind: 'DeleteRange', from: s.box(2, 2).start, to: s.box(2, 2).end }]);
    await s.settle();
    await s.editor.caretAt(s.box(2, 2).start);
    await s.paste(c.text, c.html);
    expect(s.fake.tableState(s.docId, s.ref).cells[7].inner).toBe(1);
    await editor.caretAt(body(8, 0));
    expect(clip.paste(c)).toBe(true);
    await editor.idle();
    const refs = s.fake.tableRefs(docId);
    expect(refs).toHaveLength(2);
    expect(s.fake.tableState(docId, refs[1])).toMatchObject({ rows: 1, cols: 1, cells: [{ inner: 1 }] });
  });

  test('글 없이 표나 그림만 든 칸은 모양째 붙일 수 없으면 있던 글을 지우지 않고 알린다', async () => {
    const s = await setup();
    const docId = s.fake.addNestedTableSample('n.hwp').docId;
    let tables: TableSession;
    const editor: EditorSession = new EditorSession(s.fake, docId, () => tables.want([0], editor.revision));
    tables = new TableSession(s.fake, docId);
    tables.want([0], editor.revision);
    await wait();
    const ref = tables.items.get(0)!.find((t) => t.at.cell.length === 0)!.at;
    const clip = new CellClipboard({ ...s.host, editor, tables }, s.fake, docId);
    const c = await copy({ tables, clip, ref, editor }, at(1, 1));
    // 글이 있는 칸에 커서만 두었다: 글로 끼울 것이 없다.
    await s.editor.caretAt(s.box(2, 1).end);
    await s.paste(c.text, c.html);
    expect([s.texts(), s.said]).toEqual([ORIGIN, [TABLE_TEXT.pasteOnlyObjects]]);
    // 그 뒤 다른 칸을 기억했다.
    await s.fake.docCopyCells(s.docId, s.editor.revision, s.ref, at(2, 0));
    s.select(at(2, 2));
    await s.paste(c.text, c.html);
    await s.editor.caretAt(body(6, 0));
    s.tables.clear();
    await s.paste(c.text, c.html);
    expect(s.texts()).toEqual(ORIGIN);
    expect(s.fake.tableRefs(s.docId)).toHaveLength(1);
    expect(s.said.slice(1)).toEqual([TABLE_TEXT.pasteLeftObjects, TABLE_TEXT.pasteLeftObjects]);
  });

  test('그 뒤 다른 칸을 기억했거나 잠긴 칸이 있으면 글만 넣고 알린다', async () => {
    const s = await setup();
    await paint(s, at(1, 0));
    await s.settle();
    const c = await copy(s, at(1, 0));
    await s.fake.docCopyCells(s.docId, s.editor.revision, s.ref, at(2, 0));
    s.select(at(2, 1));
    await s.paste(c.text, c.html);
    expect([s.texts()[2], fills(s)[6]]).toEqual([['G', 'D', 'I'], null]);
    expect(s.said).toEqual([TABLE_TEXT.pasteBare]);
    const l = await setup({ lock: [2, 3, 5, 6] });
    const d = await copy(l, at(1, 0));
    l.select(at(1, 1));
    await l.paste(d.text, d.html);
    expect(l.texts()[1]).toEqual(['D', 'D', 'F']);
    expect(l.said).toEqual([TABLE_TEXT.pasteBare]);
  });

  test('기억하지 못했으면(다루지 못하는 형식) 말없이 글만 넣는다', async () => {
    const s = await setup();
    s.fake.docCopyCells = async () => null;
    const c = await copy(s, at(1, 0, 1, 1));
    s.select(at(2, 0));
    await s.paste(c.text, c.html);
    expect(s.texts()[2]).toEqual(['D', 'E', 'I']);
    expect(s.said).toEqual([]);
  });

  test('바쁠 때 한 복사도 모양째다. 곧바로 붙여도 그렇다', async () => {
    const s = await setup();
    await paint(s, at(1, 0));
    await s.settle();
    s.select(at(1, 0));
    const { text, done } = s.clip.copyLater(false, () => wait(5));
    s.editor.dispatch({ kind: 'type', text: '' });
    s.select(at(2, 0));
    s.clip.paste({ text: '옛 글', html: '' }, () => text);
    await done;
    await s.settle();
    expect([s.texts()[2][0], fills(s)[5]]).toEqual(['D', YELLOW]);
  });
});

describe('붙이는 동안 세션이 내려가면(시작한 붙이기는 끝까지 간다)', () => {
  /** 커서를 `caret`에 두거나 칸 `sel`을 고르고 붙인다. `start`가 시킨 답을 붙든 채 세션을 내리고, 풀어 다 보낸 뒤를 돌려준다. */
  async function leaveAt(start: (s: Awaited<ReturnType<typeof setup>>) => ReturnType<typeof holdAnswer>, sel: CellRange | null = null, opts = {}, text = '1\t2') {
    const s = await setup(opts);
    if (sel) s.select(sel);
    else await s.editor.caretAt(body(6));
    const h = start(s);
    s.clip.paste({ text, html: '' });
    await h.asked;
    const seen = { caret: s.editor.caret, revision: s.editor.revision, preview: s.editor.preview, picked: s.tables.selection };
    s.editor.dispose();
    let sent = false;
    const all = drained(s.docId).then(() => (sent = true));
    await wait();
    expect(sent).toBe(false);
    h.free();
    await all;
    // 화면 상태와 알림은 그대로다.
    expect({ caret: s.editor.caret, revision: s.editor.revision, preview: s.editor.preview, picked: s.tables.selection }).toEqual(seen);
    expect([s.said, s.rejected]).toEqual([[], []]);
    return s;
  }
  const NO = (code: 'EDIT_FAILED' | 'PART_LOCKED' | 'UNKNOWN_DOC') => new BackendError({ code, message: '' });

  test('새 표를 만드는 중이거나 채우는 중이어도 표와 글이 모두 들어간다', async () => {
    for (const nth of [1, 2]) {
      const s = await leaveAt((x) => holdAnswer(x.fake, 'docEdit', nth));
      expect(s.texts(1)).toEqual([['1', '2']]);
    }
  });

  test('채우기가 거절되면 빈 표를 거두고 글로 넣는다', async () => {
    const s = await leaveAt((x) => holdAnswer(x.fake, 'docEdit', 2, NO('EDIT_FAILED')));
    expect(s.fake.tableRefs(s.docId)).toHaveLength(1);
    expect(s.fake.textOf(s.docId)[6]).toBe('1\t2표 뒤 문단입니다.');
  });

  test('새 표가 거절되면 글로 넣는다', async () => {
    const s = await leaveAt((x) => holdAnswer(x.fake, 'docEdit', 1, NO('EDIT_FAILED')));
    expect(s.fake.textOf(s.docId)[6]).toBe('1\t2표 뒤 문단입니다.');
  });

  test('있는 표에 붙일 칸을 묻는 중이어도 그 칸들에 들어간다', async () => {
    const texts = [['합침', 'C'], ['D', '1', '2'], ['G', 'H', 'I']];
    expect((await leaveAt((x) => holdAnswer(x.fake, 'docText'), at(1, 1))).texts()).toEqual(texts);
    expect((await leaveAt((x) => ((x.tables.revision = -1), holdAnswer(x.fake, 'tables')), at(1, 1))).texts()).toEqual(texts);
  });

  test('잠긴 칸을 빼고 다시 하는 것까지 간다', async () => {
    const s = await leaveAt((x) => holdAnswer(x.fake, 'docEdit', 1, NO('PART_LOCKED')), at(1, 1), {}, '1\t"2\n3"');
    expect(s.texts()[1]).toEqual(['D', '1', 'F']);
  });

  test('문서가 닫혔으면 그만둔다', async () => {
    const s = await leaveAt((x) => holdAnswer(x.fake, 'docEdit', 1, NO('UNKNOWN_DOC')));
    expect(s.edits()).toEqual([]);
  });

  test('앞에 친 글을 기다리던 것도 그 뒤에 들어간다', async () => {
    const s = await leaveAt((x) => {
      const h = holdAnswer(x.fake, 'docEdit');
      x.editor.dispatch({ kind: 'type', text: '앞' });
      return h;
    });
    expect(s.fake.textOf(s.docId)[6]).toBe('앞표 뒤 문단입니다.');
    expect(s.texts(1)).toEqual([['1', '2']]);
  });

  test('앞에서 칸의 글을 고치면 고친 뒤의 칸에 넣는다', async () => {
    const s = await setup();
    const h = holdAnswer(s.fake, 'docEdit');
    s.editor.dispatch({ kind: 'type', text: '새' });
    s.clip.paste({ text: '1\t2', html: '' });
    s.editor.dispose();
    h.free();
    await drained(s.docId);
    expect(s.texts()[1]).toEqual(['D', '1', '2']);
  });

  test('클립보드를 아직 읽는 중이면 시작하지 않고, 답을 기다리지도 않는다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    const read = Promise.withResolvers<string>();
    s.clip.paste({ text: '', html: '' }, read.promise);
    await wait();
    s.editor.dispose();
    await drained(s.docId);
    read.resolve('1\t2');
    await wait();
    expect(s.edits()).toEqual([]);
  });

  // 글 붙이기는 앞선 복사를 끝까지 기다린다: 서식까지 붙이기도 온 것이 글이면 그렇다.
  test('서식까지 붙이기가 기다리던 글은 내려간 뒤에 와도 모양까지 넣고, 온 것이 칸이면 그만둔다', async () => {
    for (const cells of [false, true]) {
      const s = await setup();
      await s.editor.caretAt(body(6));
      const text = s.fake.textOf(s.docId)[0];
      const kept = await s.fake.docCopyRich(s.docId, s.editor.revision, body(0), body(0, [...text].length));
      const read = Promise.withResolvers<Copied>();
      s.clip.paste({ text: '', html: '' }, read.promise, true);
      await wait();
      s.editor.dispose();
      read.resolve(cells ? { text: '1\t2', cells } : { text, cells, rich: Promise.resolve(kept) });
      await drained(s.docId);
      expect(s.edits()).toEqual(cells ? [] : [[{ kind: 'PasteRich', at: body(6), clip: kept!.clip }]]);
    }
  });
});

describe('본문에 붙이기', () => {
  test('문서에 넣을 수 없는 제어 글자가 섞여도 빈 표만 남지 않는다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    await s.paste('1\t2\n3\tit\u0092s');
    expect(s.texts(1)).toEqual([['1', '2'], ['3', 'its']]);
    expect(s.rejected).toEqual([]);
  });

  test('채우기가 거절되면 만든 표를 거두고 글로 넣고 알린다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    const edit = s.fake.docEdit.bind(s.fake);
    let n = 0;
    s.fake.docEdit = (docId, cmds) => (++n === 2 ? Promise.reject(new BackendError({ code: 'EDIT_FAILED', message: '' })) : edit(docId, cmds));
    s.clip.paste({ text: '1\t2', html: '' });
    s.editor.dispatch({ kind: 'type', text: '뒤' });
    await s.settle();
    expect(s.fake.tableRefs(s.docId)).toHaveLength(1);
    expect(s.fake.textOf(s.docId)[6]).toBe('1\t2뒤표 뒤 문단입니다.');
    expect(s.said).toEqual([TABLE_TEXT.pasteAsText]);
    expect(s.rejected).toEqual([]);
  });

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

  test('표를 막은 자리에도 글은 들어가면(누름틀의 값 가운데) 글로 넣었다고 알리고, 잠긴 곳이면 말없이 그 거절에 맡긴다', async () => {
    const s = await setup();
    await s.editor.caretAt(body(6));
    s.fake.rejectNextEdit('PART_LOCKED');
    await s.paste('1\t2');
    // 탭이 들면 저장하지 못하는 문서가 있다.
    expect(s.fake.textOf(s.docId)[6]).toBe('1 2표 뒤 문단입니다.');
    expect(s.said).toEqual([TABLE_TEXT.pasteAsText]);
    expect(s.rejected).toEqual([]);
    s.fake.lockParagraph(s.docId, 6);
    await s.paste('3\t4');
    expect(s.fake.textOf(s.docId)[6]).toBe('1 2표 뒤 문단입니다.');
    expect(s.said).toHaveLength(1);
    expect(s.rejected.map((e) => e.code)).toEqual(['PART_LOCKED']);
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

  test('합친 칸 하나를 복사하면 한 칸짜리 글이라 붙인 칸의 옆과 아래는 그대로다', async () => {
    const s = await setup();
    s.select(at(0, 0, 0, 1));
    s.clip.watch();
    await wait(120);
    const { store, data } = board();
    expect(s.clip.copyNow(data, false)).toBe(true);
    expect(store['text/plain']).toBe('합침');
    expect(store['text/html']).toContain('<tr><td>합침</td></tr>');
    s.select(at(1, 0));
    await s.paste(store['text/plain'], store['text/html']);
    expect(s.texts()).toEqual([['합침', 'C'], ['합침', 'E', 'F'], ['G', 'H', 'I']]);
    // 두 칸을 고르면 칸마다 들어간다.
    s.select(at(2, 1, 2, 2));
    await s.paste(store['text/plain'], store['text/html']);
    expect(s.texts()[2]).toEqual(['G', '합침', '합침']);
    // 세로로 합친 칸을 글만 싣는 길(메뉴)로 복사해도 아래 칸이 남는다.
    await s.editor.applyBatch([{ kind: 'TableMerge', table: s.ref, range: at(0, 2, 2, 2) }]);
    await s.settle();
    s.select(at(0, 2, 2, 2));
    let wrote = '';
    await s.clip.copyLater(false, async (t) => void (wrote = t)).done;
    s.select(at(1, 0));
    await s.paste(wrote);
    expect(s.texts()[2][0]).toBe('G');
    expect(s.texts()[1][0]).toBe(s.texts()[0][1]);
  });

  test('첫 열이 비었거나 표시뿐인 범위도, 고른 칸 여럿과 줄·칸 수가 맞으면 HTML 없이 칸마다 나뉜다', async () => {
    const cases: [string, string[][]][] = [
      ['\t1월\n\t10\n', [['', '1월'], ['', '10']]],
      ['○\t×\n○\t○\n', [['○', '×'], ['○', '○']]],
      ['-\t1,000\n-\t2,000\n', [['-', '1,000'], ['-', '2,000']]],
      ['1.\t목적\n', [['1.', '목적'], ['1.', '목적']]],
    ];
    for (const menu of [true, false])
      for (const [text, want] of cases) {
        const s = await setup();
        const put = async () => {
          s.clip.paste(menu ? { text: '', html: '' } : { text, html: '' }, menu ? Promise.resolve(text) : null);
          await s.settle();
        };
        s.select(at(1, 0, 2, 1));
        await put();
        expect([menu, s.texts().slice(1).map((r) => r.slice(0, 2))]).toEqual([menu, want]);
        // 한 칸만 골랐거나 수가 맞지 않으면 글이다.
        for (const range of [at(1, 2), at(1, 2, 2, 2)]) {
          s.select(range);
          await put();
          expect([menu, s.texts()[1][2]]).toEqual([menu, menu ? text.replace(/\n$/, '') : text]);
        }
      }
  });

  test('맨 아래가 빈칸인 한 열도 칸 수대로 붙는다(사건, 글만 싣는 길)', async () => {
    for (const later of [false, true]) {
      const s = await setup();
      await s.editor.applyBatch([{ kind: 'DeleteRange', from: s.box(2, 0).start, to: s.box(2, 0).end }]);
      await s.settle();
      s.select(at(1, 0, 2, 0));
      const { store, data } = board();
      if (later) await s.clip.copyLater(false, async (t) => void (store['text/plain'] = t)).done;
      else {
        s.clip.watch();
        await wait(120);
        s.clip.copyNow(data, false);
      }
      s.select(at(1, 1, 2, 1));
      await s.paste(store['text/plain'], store['text/html']);
      expect(s.texts().slice(1)).toEqual([['D', 'D', 'F'], ['', '', 'I']]);
    }
  });

  test('잘라낸 글이 그대로인 칸에 붙여 고친 것이 없어도, 뒤늦게 지우지 않는다', async () => {
    const s = await setup();
    s.fake.setLatency(3);
    s.select(at(1, 0, 1, 1));
    const { text, done } = s.clip.copyLater(true, () => wait(60));
    s.clip.paste({ text: '', html: '' }, text);
    await done;
    await wait(40);
    await s.settle();
    expect(s.texts()[1]).toEqual(['D', 'E', 'F']);
  });

  test('곧바로 붙이면 방금 복사한 칸이 붙는다(클립보드에 쓰기 전)', async () => {
    const s = await setup();
    s.fake.setLatency(3);
    s.select(at(1, 0, 1, 1));
    let wrote: () => void = () => {};
    const { text, done } = s.clip.copyLater(false, () => new Promise((r) => (wrote = r)));
    // 화살표로 다른 칸을 고른 뒤 붙인다: 복사는 그 전에 고른 칸의 것이다.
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
