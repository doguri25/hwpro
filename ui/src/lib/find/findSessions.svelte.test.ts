import { afterEach, describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, EditResult } from '../protocol';
import { FindSessions, replaceAll, replaceNotice, startFindValue, type ReplaceOutcome } from './findSessions.svelte';
import { STALE_NOTICE } from './findText';

const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
});

function make() {
  const fake = new FakeBackend({ clock: () => 0 });
  const set = new FindSessions(fake, () => null);
  cleanup.push(() => set.dispose());
  return { fake, set };
}

describe('FindSessions: 탭마다 세션', () => {
  test('one session per tab, same object while pages stay', () => {
    const { set } = make();
    const pages = [{}];
    const a = set.session('d1', pages);
    expect(set.session('d1', pages)).toBe(a);
    expect(set.session('d2', pages)).not.toBe(a);
    expect(set.get('d1')).toBe(a);
  });

  test('new pages (reopened) drop the old session', () => {
    const { set } = make();
    const a = set.session('d1', [{}]);
    a.setInput('"가');
    const b = set.session('d1', [{}]);
    expect(b).not.toBe(a);
    // 옛 세션은 내려갔다: 더 받지 않는다.
    a.setInput('"나');
    expect(a.query).toBeNull();
  });

  test('받은 원본으로 되돌려 다시 열면 빼 둔 곳이 풀렸다고 말한다', async () => {
    const { fake, set } = make();
    const id = fake.addEditable('a.hwp', ['시험', '시험', '시험']).docId;
    const old = set.session(id, [{}]);
    old.setInput('"시험" "검사"');
    await wait(160);
    old.toggle(0);
    old.toggle(2);
    const s = set.session(id, [{}]);
    s.setInput('"시험" "검사"');
    await wait(160);
    expect([s.excluded.size, s.whereText]).toEqual([0, '빼 둔 2곳이 풀렸습니다']);
    // 다른 말을 찾으면 잊는다.
    s.setInput('"시" "검"');
    await wait(160);
    expect(s.whereText).toBe('');
  });

  test('sync disposes sessions of closed tabs', () => {
    const { set } = make();
    const a = set.session('d1', [{}]);
    set.session('d2', [{}]);
    set.sync(['d2']);
    expect(set.get('d1')).toBeUndefined();
    a.setInput('"가');
    expect(a.query).toBeNull();
    expect(set.get('d2')).toBeDefined();
  });
});

describe('shouldReveal: 새 찾을 말의 첫 결과에서 한 번', () => {
  test('once per query, again after clear', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['시험', '시험']).docId;
    const set = new FindSessions(fake, () => null);
    cleanup.push(() => set.dispose());
    const s = set.session(id, [{}]);
    expect(set.shouldReveal(s)).toBe(false);
    s.setInput('"시험');
    expect(set.shouldReveal(s)).toBe(false); // 아직 결과 없음
    await wait(160);
    expect(set.shouldReveal(s)).toBe(true);
    expect(set.shouldReveal(s)).toBe(false);
    const r = await fake.docEdit(id, [{ kind: 'InsertText', at: { section: 0, para: 1, offset: 0, cell: [] }, text: '가' }]);
    s.docChanged(r.revision);
    await wait(10);
    expect(s.result?.revision).toBe(r.revision);
    expect(set.shouldReveal(s)).toBe(false); // 다시 찾은 결과는 보이지 않는다
    s.clear();
    expect(set.shouldReveal(s)).toBe(false);
    s.setInput('"시험');
    await wait(160);
    expect(set.shouldReveal(s)).toBe(true);
  });
});

test('찾는 법만 바꿔도 새 찾기라 지금 곳을 다시 보인다', async () => {
  const { fake, set } = make();
  const id = fake.addEditable('a.hwp', ['AI ai']).docId;
  const s = set.session(id, [{}]);
  for (const raw of ['"ai"', '"ai" 대소문자']) {
    s.setInput(raw);
    await wait(160);
    expect(set.shouldReveal(s), raw).toBe(true);
    expect(set.shouldReveal(s), raw).toBe(false);
  }
});

describe('startFindValue: Mod+F', () => {
  test('not in find mode: quote plus selection, caret at end', () => {
    expect(startFindValue('', '시험')).toEqual({ value: '"시험', selectAll: false });
    expect(startFindValue('굵게', null)).toEqual({ value: '"', selectAll: false });
    expect(startFindValue('', '가\n나')).toEqual({ value: '"', selectAll: false });
  });
  test('already in find mode: keep text and select it all', () => {
    expect(startFindValue('"시험', '다른')).toEqual({ value: '"시험', selectAll: true });
  });
});

describe('replaceAll', () => {
  const done: ReplaceOutcome = { kind: 'done', replaced: 1, same: 0, locked: 0, forgot: 0, tally: { places: [], away: 0, unsure: 0, hidden: 0, locked: 0 } };
  async function ready(paras: string[], input: string) {
    const { fake, set } = make();
    const id = fake.addEditable('a.hwp', paras).docId;
    const s = set.session(id, [{}]);
    s.setInput(input);
    await wait(160);
    return { fake, s, id };
  }

  test('settles first, then plans with the settled revision and sends one batch', async () => {
    const { fake, s, id } = await ready(['시험 하나', '시험 둘'], '"시험" "검사"');
    const order: string[] = [];
    const editor = {
      revision: s.result!.revision,
      left: false,
      applyBatch: async (cmds: EditCmd[], hold?: boolean): Promise<EditResult | null> => {
        order.push(hold ? 'hold' : 'batch');
        return fake.docEdit(id, cmds);
      },
    };
    const o = await replaceAll(s, editor, async () => {
      order.push('settle');
    });
    // 커서는 있던 자리에 두라고 한다.
    expect(order).toEqual(['settle', 'hold']);
    expect(o).toMatchObject({ kind: 'done', replaced: 2, same: 0, locked: 0, forgot: 0 });
    expect(replaceNotice(o)).toEqual({ did: '2곳을 바꿨습니다.', missed: '' });
    expect(replaceNotice({ ...done, replaced: 2, same: 30, locked: 2, forgot: 3 })).toEqual({
      did: '2곳을 바꿨습니다.',
      missed: '이미 같은 30곳은 그대로입니다. 잠긴 2곳은 그대로입니다. 앞의 고침 3번은 이제 되돌릴 수 없습니다.',
    });
  });

  test('stale revision sends nothing and says STALE_NOTICE', async () => {
    const { s } = await ready(['시험'], '"시험" "검사"');
    let sent = 0;
    const editor = { revision: 7, left: false, applyBatch: async () => (sent++, null) };
    const o = await replaceAll(s, editor, async () => {});
    expect(o).toEqual({ kind: 'stale' });
    expect(sent).toBe(0);
    expect(replaceNotice(o)).toEqual({ did: '', missed: STALE_NOTICE });
  });

  test('알아듣지 못한 말이 남으면 아무것도 보내지 않고 그 말을 알린다', async () => {
    const { s } = await ready(['시험'], '"시험" "검사" 온 낱말, 몰라');
    let sent = 0;
    const o = await replaceAll(s, { revision: s.result!.revision, left: false, applyBatch: async () => (sent++, null) }, async () => {});
    expect(o).toEqual({ kind: 'unread', rest: '몰라' });
    expect(sent).toBe(0);
    expect(replaceNotice(o)?.missed).toContain('알아듣지 못한 말이 있습니다: 몰라');
  });

  test('only locked: nothing sent, notice tells locked count', async () => {
    const { fake, set } = make();
    const id = fake.addEditable('a.hwp', ['시험']).docId;
    fake.lockParagraph(id, 0);
    const s = set.session(id, [{}]);
    s.setInput('"시험" "검사"');
    await wait(160);
    let sent = 0;
    const o = await replaceAll(s, { revision: s.result!.revision, left: false, applyBatch: async () => (sent++, null) }, async () => {});
    expect(o).toEqual({ kind: 'nothing', same: 0, locked: 1 });
    expect(sent).toBe(0);
    expect(replaceNotice(o)).toEqual({ did: '', missed: '바꿀 수 있는 곳이 없습니다. 잠긴 1곳은 그대로입니다.' });
  });

  test('모두 이미 같으면 보내지 않고 그렇게 말한다', async () => {
    const { s } = await ready(['시험 시험'], '"시험" "시험"');
    let sent = 0;
    const o = await replaceAll(s, { revision: s.result!.revision, left: false, applyBatch: async () => (sent++, null) }, async () => {});
    expect([o, sent]).toEqual([{ kind: 'nothing', same: 2, locked: 0 }, 0]);
    expect(replaceNotice(o)).toEqual({ did: '', missed: '바꿀 곳이 없습니다. 이미 같은 2곳은 그대로입니다.' });
  });

  test('빼 둔 곳이 풀렸으면 아무것도 보내지 않고 그 수를 알린다', async () => {
    const { fake, s, id } = await ready(['시험', '시험'], '"시험" "검사"');
    s.toggle(0);
    // 이 세션은 자리를 지켜 줄 편집 세션이 없다.
    const r = await fake.docEdit(id, [{ kind: 'InsertText', at: { section: 0, para: 1, offset: 0, cell: [] }, text: 'x' }]);
    s.docChanged(r.revision);
    await wait(0);
    let sent = 0;
    const o = await replaceAll(s, { revision: r.revision, left: false, applyBatch: async () => (sent++, null) }, async () => {});
    expect([o, sent]).toEqual([{ kind: 'freed', count: 1 }, 0]);
    expect(replaceNotice(o)).toEqual({ did: '', missed: '바꾸지 않았습니다. 빼 둔 1곳이 풀렸습니다. 확인하고 Enter를 다시 눌러 주세요.' });
  });

  test('나머지를 이어 받는 사이 글을 쳤거나 탭을 떠났으면 보내지 않고 말한다', async () => {
    const { s } = await ready(Array.from({ length: 21 }, () => '시험'.repeat(100)), '"시험" "검사"');
    const run = async (change: (e: { revision: number; left: boolean }) => void) => {
      let sent = 0;
      const editor = { revision: s.result!.revision, left: false, applyBatch: async () => (sent++, null) };
      let calls = 0;
      const o = await replaceAll(s, editor, async () => void (++calls === 2 && change(editor)));
      return [o, sent];
    };
    const o = await run((e) => (e.left = true));
    expect(o).toEqual([{ kind: 'left' }, 0]);
    expect(replaceNotice({ kind: 'left' })?.missed).toBe('바꾸지 않았습니다. 바꾸기 전에 탭을 떠났습니다.');
    expect(await run((e) => e.revision++)).toEqual([{ kind: 'stale' }, 0]);
  });

  test('바꾸느라 되돌리기 기록이 사라졌으면 그 수를 돌려준다', async () => {
    const { fake, s, id } = await ready(['시험'], '"시험" "검사"');
    const editor = { revision: s.result!.revision, left: false, applyBatch: async (cmds: EditCmd[]) => ({ ...(await fake.docEdit(id, cmds)), forgot: 4 }) };
    expect(await replaceAll(s, editor, async () => {})).toMatchObject({ kind: 'done', forgot: 4 });
  });

  test('second Enter while replacing is dropped', async () => {
    const { fake, s, id } = await ready(['시험'], '"시험" "검사"');
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let sent = 0;
    const editor = { revision: s.result!.revision, left: false, applyBatch: async (c: EditCmd[]) => (sent++, fake.docEdit(id, c)) };
    const first = replaceAll(s, editor, () => gate);
    expect(await replaceAll(s, editor, async () => {})).toEqual({ kind: 'busy' });
    release();
    expect((await first).kind).toBe('done');
    expect(sent).toBe(1);
    expect(replaceNotice({ kind: 'busy' })).toBeNull();
  });

  test('rejected batch has no notice of its own (onEditRejected tells)', async () => {
    const { s } = await ready(['시험'], '"시험" "검사"');
    const o = await replaceAll(s, { revision: s.result!.revision, left: false, applyBatch: async () => null }, async () => {});
    expect(o).toEqual({ kind: 'rejected' });
    expect(replaceNotice(o)).toBeNull();
  });
});
