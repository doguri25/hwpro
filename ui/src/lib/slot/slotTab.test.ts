// 받은 양식의 채울 곳(누름틀)을 Tab으로 옮겨 다닌다. 앱 전체를 가짜 뒤끝으로 띄워 글쇠와 조합 사건을 넣는다.
import { describe, expect, test, vi } from 'vitest';
import type { FakeBackend } from '../backend.fake';
import type { DocId, EditCmd, SlotAt, TextPos } from '../protocol';
import { SLOT_TEXT } from '../edit/slotText';
import { clip, commit, compose, key, tabApps, type, type TestApp } from '../view/tabFixture';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));
const { setup } = tabApps();

const at = (para: number, offset: number, cell?: number): TextPos => ({ section: 0, para, offset, cell: cell === undefined ? [] : [{ control: 0, cell, para: 0 }] });
const NAME = '이름을 적으세요';
const TEAM = '소속을 적으세요';
const WHEN = '기간을 적으세요';
/** 표의 칸 번호: (1,1)은 3, (2,1)은 6. */
const [NAME_CELL, TEAM_CELL] = [3, 6];
const FAST = { edit: 0, ask: 0 };
const SLOW = { edit: 40, ask: 5 };

/** 이름(1,1)·소속(2,1) 칸과 본문 '기간은 까지'의 가운데가 채울 곳인 양식. `values`는 받을 때 든 값. */
const form = (values: { name?: string; team?: string; when?: string } = {}) => (fake: FakeBackend) => {
  const doc = fake.addTableSample('가.hwp');
  const m = (fake as unknown as { model(id: DocId): { paragraphs: string[]; tables: { cells: { text: string }[] }[] } }).model(doc.docId);
  const cells = m.tables[0].cells;
  ['', '', '이름', values.name ?? '', '', '소속', values.team ?? '', ''].forEach((t, i) => (cells[i].text = t));
  m.paragraphs[6] = `기간은 ${values.when ?? ''}까지`;
  fake.setSlots(doc.docId, [
    { at: at(1, 0, NAME_CELL), guide: NAME },
    { at: at(1, 0, TEAM_CELL), guide: TEAM },
    { at: at(6, 4), after: 2, guide: WHEN },
  ]);
  return doc;
};
const open = async (values = {}, delay = FAST) => {
  const s = await setup(delay, undefined, form(values));
  await s.calm();
  return s;
};
const tab = (s: TestApp, init: KeyboardEventInit = {}) => key(s.ta(), 'Tab', { keyCode: 9, ...init });
const back = (s: TestApp) => tab(s, { shiftKey: true });
const paste = (s: TestApp, text: string) => clip(s.ta(), 'paste', { 'text/plain': text });
/** [이름, 소속, 기간 문단]. */
const filled = (s: TestApp) => [s.texts()[1][1], s.texts()[2][1], s.fake.textOf(s.a)[6]];
const read = () => document.querySelector('[data-testid="save-live"]')!.textContent;
/** 커서 자리로 물은 수. 남은 수를 세는 물음(`from`이 null)은 앞 시험의 늦은 타이머가 이 가짜에 묻기도 한다. */
const asks = (s: TestApp) => s.fake.calls.filter((c) => c.name === 'doc_slot' && (c.args as { from: TextPos | null }).from !== null).length;
const rows = (s: TestApp) => s.texts().length;
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const run = async (s: TestApp, text: string) => {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  await s.calm();
  key(bar(), 'Enter');
  await s.calm(12);
};

describe('Tab으로 채울 곳을 옮긴다', () => {
  test('열 때 한 번 알리고, 커서를 놓기 전의 Tab은 첫 빈 곳으로 간다', async () => {
    const s = await open({ name: '홍길동' });
    expect(s.notice()).toBe(SLOT_TEXT.opened(2));
    expect(tab(s).defaultPrevented).toBe(true);
    await s.calm();
    expect(s.notice()).toBe('');
    expect(read()).toBe(SLOT_TEXT.at(2, 3, TEAM));
    type(s.ta(), '교무부');
    await s.calm();
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 까지']);
  });

  test.each([
    ['빈 곳', { name: '홍길동', team: '교무부' }, 1, []],
    ['값을 갈아 끼울 때', { team: '교무부', when: '3월' }, 3, [{ kind: 'DeleteRange', from: at(6, 4), to: at(6, 6) }]],
  ] as const)('각주 번호 바로 뒤에서 시작하는 채울 곳에 친 글은 번호 뒤에 든다: %s', async (_, values, tabs, first) => {
    const s = await open(values);
    s.fake.setNotes(s.a, [{ mark: { para: 6, offset: 4 }, paras: ['  하나'] }]);
    for (let i = 0; i < tabs; i++) {
      tab(s);
      await s.calm();
    }
    type(s.ta(), '5');
    await s.calm();
    const cmds = s.fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
    expect(cmds).toEqual([[...first, { kind: 'InsertTextAfter', at: at(6, 4), control: 100, text: '5' }]]);
    expect([filled(s)[2], s.fake.notesOf(s.a)[0].offset]).toEqual(['기간은 5까지', 4]);
  });

  test('차례로 채우고, 앞으로 돌아가면 값을 통째로 골라 바로 친 글로 갈아 끼운다', async () => {
    const s = await open();
    for (const text of ['홍길동', '교무부', '3월']) {
      tab(s);
      await s.calm();
      type(s.ta(), text);
      await s.calm();
    }
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 3월까지']);
    back(s);
    await s.calm();
    expect(read()).toBe(SLOT_TEXT.at(2, 3, TEAM));
    type(s.ta(), '연구부');
    await s.calm();
    expect(filled(s)).toEqual(['홍길동', '연구부', '기간은 3월까지']);
  });

  test('쉬지 않고 Tab을 세 번 누르고 친 글도 셋째 채울 곳에 들어간다', async () => {
    for (const delay of [FAST, { edit: 12, ask: 2 }, SLOW, { edit: 3, ask: 30 }]) {
      const s = await open({}, delay);
      tab(s);
      tab(s);
      tab(s);
      type(s.ta(), '3월');
      await s.calm(12);
      expect(filled(s), JSON.stringify(delay)).toEqual(['', '', '기간은 3월까지']);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('쉬지 않고 채우며 옮겨도 글이 섞이지 않는다', async () => {
    const s = await open({}, SLOW);
    for (const text of ['홍길동', '교무부', '3월']) {
      tab(s);
      type(s.ta(), text);
    }
    await s.calm(12);
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 3월까지']);
  });

  test('쉬지 않고 붙이며 옮겨도 값이 저마다 제 채울 곳에 든다', async () => {
    const s = await open({}, SLOW);
    const n = rows(s);
    tab(s);
    type(s.ta(), '홍길동');
    tab(s);
    paste(s, '교무부');
    tab(s);
    paste(s, '3월');
    await s.calm(12);
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 3월까지']);
    expect([s.texts()[1], s.texts()[2], rows(s)]).toEqual([['이름', '홍길동', ''], ['소속', '교무부', ''], n]);
  });

  test('칸 묶음을 붙이자마자 누른 Tab은 고른 칸에서 다음 칸으로 간다', async () => {
    const s = await open({}, SLOW);
    s.pressCell(1, 0);
    await s.calm(12);
    const n = asks(s);
    paste(s, '가\t나\n다\t라');
    tab(s);
    type(s.ta(), '글');
    await s.calm(12);
    expect(asks(s)).toBe(n);
    expect([s.texts()[1], s.texts()[2]]).toEqual([['가', '글나', ''], ['다', '라', '']]);
  });

  test('마지막에서는 그대로 두고 남은 수를 알리며, 표에 줄을 넣지 않는다', async () => {
    const s = await open();
    s.pressBody(6);
    await s.calm();
    const n = rows(s);
    for (let i = 0; i < 4; i++) key(s.ta(), 'ArrowRight');
    await s.calm();
    tab(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.last(3, 3, false));
    type(s.ta(), '3월');
    tab(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.last(2, 2, true));
    expect(s.notice()).toContain('/채울곳으로 갑니다.');
    expect(filled(s)).toEqual(['', '', '기간은 3월까지']);
    expect(rows(s)).toBe(n);
  });

  test('다 채우면 그렇게 알리고, 처음에서 Shift+Tab은 그대로 두고 알린다', async () => {
    const s = await open({ team: '교무부', when: '3월' });
    back(s);
    await s.calm();
    type(s.ta(), '홍길동');
    back(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.first);
    tab(s);
    tab(s);
    tab(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.last(0, 0, true));
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 3월까지']);
  });

  test('마지막에서 갈 빈 곳이 있을 때만 가는 길을 알린다', () => {
    const go = '/채울곳으로 갑니다.';
    expect(SLOT_TEXT.last(2, 2, true)).toBe(`마지막 채울 곳입니다. 빈 곳이 2군데 남았습니다. ${go}`);
    expect(SLOT_TEXT.last(1, 1, true)).toContain(go);
    // 남은 하나가 지금 선 곳이다.
    expect(SLOT_TEXT.last(1, 1, false)).toBe('마지막 채울 곳입니다. 빈 곳이 1군데 남았습니다.');
    // 남은 것이 이번에 채운 틀에 맞붙은 틀뿐이다.
    expect(SLOT_TEXT.last(1, 0, true)).toBe(SLOT_TEXT.held(1));
    expect(SLOT_TEXT.last(0, 0, true)).toBe('채울 곳을 모두 채웠습니다.');
  });

  test('다 채운 양식에 다녀와 누른 Tab은 첫 채울 곳의 값을 고르고, 글을 바꾸지 않는다', async () => {
    const s = await open({ name: '홍길동', team: '교무부' });
    tab(s);
    await s.calm();
    type(s.ta(), '3월');
    await s.calm();
    s.go('나.hwp');
    await s.calm();
    s.go('가.hwp');
    await s.calm();
    const before = s.fake.textOf(s.a);
    tab(s);
    await s.calm();
    expect(s.fake.textOf(s.a)).toEqual(before);
    expect(read()).toBe(SLOT_TEXT.at(1, 3, NAME));
    type(s.ta(), '성춘향');
    await s.calm();
    expect(filled(s)).toEqual(['성춘향', '교무부', '기간은 3월까지']);
  });

  test('묻지 못하면 글도 커서도 그대로다', async () => {
    const s = await open();
    const { docSlot } = s.fake;
    s.fake.docSlot = () => Promise.reject(new Error('묻지 못함'));
    const before = s.fake.textOf(s.a);
    const n = rows(s);
    for (const press of [() => {}, () => s.pressBody(0), () => s.pressCell(2, 2)]) {
      press();
      await s.calm();
      expect(tab(s).defaultPrevented).toBe(true);
      await s.calm();
    }
    expect([s.fake.textOf(s.a), rows(s)]).toEqual([before, n]);
    s.fake.docSlot = docSlot;
  });

  test('알림을 보고 다른 곳을 누른 뒤의 Tab도 커서 뒤의 첫 빈 곳으로 간다', async () => {
    for (const [press, want] of [
      [(s: TestApp) => s.pressBody(0), SLOT_TEXT.at(1, 3, NAME)],
      [(s: TestApp) => s.pressCell(2, 0), SLOT_TEXT.at(2, 3, TEAM)],
      // 표의 마지막 칸: 줄이 늘지 않는다.
      [(s: TestApp) => s.pressCell(2, 2), SLOT_TEXT.at(3, 3, WHEN)],
    ] as const) {
      const s = await open();
      const n = rows(s);
      const before = s.fake.textOf(s.a);
      press(s);
      await s.calm();
      tab(s);
      await s.calm();
      expect([read(), rows(s)]).toEqual([want, n]);
      expect(s.fake.textOf(s.a)).toEqual(before);
      // 한 번 옮긴 뒤에는 전과 같다.
      s.pressBody(0);
      await s.calm();
      tab(s);
      type(s.ta(), '글');
      await s.calm();
      expect(s.fake.textOf(s.a)[0]).toBe('\t글표 앞 문단입니다.');
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('표의 여느 칸에서 처음 누른 Tab은 표 밖이나 문서 앞쪽의 빈 곳으로 가지 않고 다음 칸으로 간다', async () => {
    /** 제목(표 앞)과 기간(표 뒤) 가운데 `slots`만 빈 양식. 표에는 채울 곳이 없다. */
    const around = (...slots: ('title' | 'when')[]) => (fake: FakeBackend) => {
      const doc = form({ name: '홍길동', team: '교무부' })(fake);
      const all = { title: { at: at(0, 0), after: 10, guide: '제목' }, when: { at: at(6, 4), after: 2, guide: WHEN } };
      fake.setSlots(doc.docId, slots.map((k) => all[k]));
      return doc;
    };
    // (빈 곳, 누를 칸, 글이 드는 칸, 늘어난 줄)
    for (const [slots, [r, c], [r2, c2], more] of [
      [['when'], [2, 0], [2, 1], 0],
      [['title'], [2, 1], [2, 2], 0],
      // 마지막 칸이라도 되돌아가지 않는다: 전처럼 줄을 넣는다.
      [['title'], [2, 2], [3, 0], 1],
    ] as const) {
      const s = await setup(FAST, undefined, around(...slots));
      await s.calm();
      const n = rows(s);
      const before = s.fake.textOf(s.a);
      s.pressCell(r, c);
      await s.calm();
      tab(s);
      type(s.ta(), '글');
      await s.calm();
      expect([s.texts()[r2][c2], rows(s), s.fake.textOf(s.a)]).toEqual([expect.stringContaining('글'), n + more, before]);
      await s.close();
      document.body.innerHTML = '';
    }
    // 본문에서는 앞의 빈 곳으로 간다. 탭 글자를 넣지 않는다.
    const s = await setup(FAST, undefined, around('title'));
    await s.calm();
    const before = s.fake.textOf(s.a);
    s.pressBody(6);
    await s.calm();
    tab(s);
    await s.calm();
    expect([read(), s.fake.textOf(s.a)]).toEqual([SLOT_TEXT.at(1, 1, '제목'), before]);
  });

  test('칸이 하나뿐인 표(상자)에서 처음 누른 Tab은 본문처럼 채울 곳으로 가고 줄을 넣지 않는다', async () => {
    for (const [slot, to] of [[{ at: at(0, 0), after: 10, guide: '제목' }, '제목'], [{ at: at(6, 4), after: 2, guide: WHEN }, WHEN]] as const) {
      const s = await setup(FAST, undefined, (fake) => {
        const doc = form()(fake);
        const m = (fake as unknown as { model(id: DocId): { tables: { rows: number; cols: number; cells: { colSpan: number; text: string }[] }[] } }).model(doc.docId);
        const [t] = m.tables;
        [t.rows, t.cols, t.cells] = [1, 1, [{ ...t.cells[0], colSpan: 1, text: '상자의 글' }]];
        fake.setSlots(doc.docId, [slot]);
        return doc;
      });
      await s.calm();
      const before = s.fake.textOf(s.a);
      s.pressCell(0, 0);
      await s.calm();
      tab(s);
      await s.calm();
      expect([read(), s.texts(), s.fake.textOf(s.a)]).toEqual([SLOT_TEXT.at(1, 1, to), [['상자의 글']], before]);
      // 옮긴 뒤에는 여느 표처럼 줄을 넣는다.
      s.pressCell(0, 0);
      await s.calm();
      tab(s);
      await s.calm();
      expect(rows(s)).toBe(2);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('옮긴 적이 없어도 한 번 고친 뒤의 Tab과 Shift+Tab은 전과 같다', async () => {
    const s = await open({}, SLOW);
    s.pressCell(2, 0);
    await s.calm(12);
    back(s);
    await s.calm(12);
    expect(read()).not.toContain('채울 곳');
    s.pressBody(0);
    // 고침의 답을 기다리지 않고 누른다.
    type(s.ta(), '글');
    tab(s);
    type(s.ta(), '끝');
    await s.calm(12);
    expect(s.fake.textOf(s.a)[0]).toBe('글\t끝표 앞 문단입니다.');
    expect(filled(s)).toEqual(['', '', '기간은 까지']);
  });

  test('한 번 옮긴 뒤에는 채울 곳 밖의 칸에서 다음 칸으로 가고, 본문에서는 탭 글자를 넣는다', async () => {
    const s = await open();
    tab(s);
    await s.calm();
    s.pressCell(2, 0);
    await s.calm();
    tab(s);
    type(s.ta(), '교무부');
    await s.calm();
    expect(filled(s)).toEqual(['', '교무부', '기간은 까지']);
    s.pressBody(0);
    await s.calm();
    tab(s);
    type(s.ta(), '글');
    await s.calm();
    expect(s.fake.textOf(s.a)[0]).toBe('\t글표 앞 문단입니다.');
  });

  test('칸을 고른 채면 지금처럼 고르기를 풀고 다음 칸으로 간다', async () => {
    const s = await open();
    s.pressCell(1, 1);
    await s.calm();
    key(s.ta(), 'F5');
    await s.calm();
    const n = asks(s);
    tab(s);
    await s.calm();
    expect(asks(s)).toBe(n);
  });

  test('값이 든 채 받은 곳 바로 뒤에 맞붙은 빈 곳에도 앞뒤로 다 선다', async () => {
    const [FIRST, LAST] = ['글을 적으세요', '성을 적으세요'];
    const s = await setup(FAST, undefined, (fake) => {
      const doc = form({ name: '홍' })(fake);
      fake.setSlots(doc.docId, [
        { at: at(1, 0, 0), guide: FIRST },
        { at: at(1, 0, NAME_CELL), guide: LAST },
        { at: at(1, 1, NAME_CELL), guide: NAME },
        { at: at(6, 4), after: 2, guide: WHEN },
      ]);
      return doc;
    });
    await s.calm();
    const go = async (press: (s: TestApp) => unknown, times: number) => {
      const seen: (string | null)[] = [];
      for (let i = 0; i < times; i++) {
        press(s);
        await s.calm();
        seen.push(read());
      }
      return seen;
    };
    const all = [FIRST, LAST, NAME, WHEN].map((guide, i) => SLOT_TEXT.at(i + 1, 4, guide));
    expect(await go(tab, 4)).toEqual(all);
    expect(await go(back, 3)).toEqual([all[2], all[1], all[0]]);
    // 고른 글이 있을 때만 그 시작을 보낸다.
    const starts = s.fake.calls.filter((c) => c.name === 'doc_slot').map((c) => c.args as { from: TextPos | null; start?: TextPos });
    expect(starts.filter((c) => c.start).map((c) => [c.start, c.from])).toEqual([1, 2].map(() => [at(1, 0, NAME_CELL), at(1, 1, NAME_CELL)]));
    // 값을 고른 채 찾는 빈 곳도 바로 뒤의 것이다.
    await go(tab, 1);
    await run(s, '/채울곳');
    expect(read()).toBe(all[2]);
  });

  test('본문에서 굵게를 누르고 친 Tab과 글은 굵고, 채울 곳으로 옮겨 가면 풀린다', async () => {
    const bold = (s: TestApp) => {
      s.fake.calls.splice(0);
      key(s.ta(), 'b', { ctrlKey: true, code: 'KeyB' });
    };
    /** 굵게 만든 범위의 [처음, 끝]. */
    const ranges = (s: TestApp) =>
      s.fake.calls
        .filter((c) => c.name === 'doc_edit')
        .flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds)
        .flatMap((c) => (c.kind === 'FormatChars' && c.props.bold ? [[c.start.para, c.start.offset, c.end.offset]] : []));
    for (const delay of [FAST, SLOW]) {
      const s = await open({}, delay);
      tab(s);
      type(s.ta(), '홍길동');
      await s.calm(12);
      s.pressBody(0);
      await s.calm(12);
      bold(s);
      await s.calm(12);
      tab(s);
      await s.calm(12);
      type(s.ta(), '가');
      await s.calm(12);
      expect(s.fake.textOf(s.a)[0]).toBe('\t가표 앞 문단입니다.');
      expect(ranges(s)).toEqual([[0, 0, 1], [0, 1, 2]]);
      // 기간의 틀에서 굵게를 누르고 앞의 채울 곳으로 간다.
      s.pressBody(6);
      for (let i = 0; i < 4; i++) key(s.ta(), 'ArrowRight');
      await s.calm(12);
      bold(s);
      await s.calm(12);
      back(s);
      await s.calm(12);
      type(s.ta(), '교무부');
      await s.calm(12);
      expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 까지']);
      expect(ranges(s)).toEqual([]);
      // 다음 칸으로 가거나 줄을 넣어도 풀린다.
      const n = rows(s);
      for (const [r, c] of [[2, 0], [2, 2]]) {
        s.pressCell(r, c);
        await s.calm(12);
        bold(s);
        await s.calm(12);
        tab(s);
        type(s.ta(), '끝');
        await s.calm(12);
        expect(ranges(s)).toEqual([]);
      }
      expect([filled(s)[1], rows(s), s.texts()[n][0]]).toEqual(['끝교무부', n + 1, '끝']);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('머리말 안에서는 채울 곳으로 가지 않는다', async () => {
    const s = await open();
    s.pressTwice(300, 40);
    await s.calm(12);
    const n = asks(s);
    tab(s);
    await s.calm(12);
    expect(asks(s)).toBe(n);
    expect(filled(s)).toEqual(['', '', '기간은 까지']);
    expect(document.querySelector('.zone-band')?.textContent).toContain('머리말');
  });

  test('받을 때 빈 곳이 없던 문서에서는 알리지 않고 Tab이 칸을 옮긴다', async () => {
    const s = await open({ name: '홍길동', team: '교무부', when: '3월' });
    expect(s.notice()).toBe('');
    s.pressCell(1, 1);
    await s.calm();
    const n = asks(s);
    tab(s);
    type(s.ta(), '비고');
    await s.calm();
    expect(asks(s)).toBe(n);
    expect(s.texts()[1]).toEqual(['이름', '홍길동', '비고']);
  });
});

describe('한글을 조합하다가 Tab을 누른다', () => {
  for (const [what, delay] of [['바로', FAST], ['느리게', SLOW]] as const)
    test(`입력기가 넘긴 Tab은 마지막 글자를 그 자리에 확정하고 옮긴다(${what})`, async () => {
      const s = await open({}, delay);
      tab(s);
      compose(s.ta(), '하');
      compose(s.ta(), '한', false);
      tab(s);
      // 우분투의 웹뷰는 확정된 글을 뒤늦게 다시 알린다.
      commit(s.ta(), '한');
      compose(s.ta(), '글');
      tab(s);
      commit(s.ta(), '글');
      await s.calm(12);
      expect(filled(s)).toEqual(['한', '글', '기간은 까지']);
    });

  test('입력기가 쓴 Tab(229)은 두고, 뒤이은 제 이름의 Tab으로 한 번만 옮긴다', async () => {
    const s = await open({}, SLOW);
    tab(s);
    compose(s.ta(), '한');
    expect(tab(s, { keyCode: 229 }).defaultPrevented).toBe(false);
    commit(s.ta(), '한');
    tab(s);
    type(s.ta(), '글');
    await s.calm(12);
    expect(filled(s)).toEqual(['한', '글', '기간은 까지']);
  });

  test('붙이는 동안 누른 Tab은 그 뒤에 시작한 조합을 끊지 않는다', async () => {
    const s = await open({}, SLOW);
    tab(s);
    type(s.ta(), '홍길동');
    tab(s);
    paste(s, '교무부');
    tab(s);
    compose(s.ta(), '하');
    await s.calm(12);
    compose(s.ta(), '한', false);
    await s.calm();
    commit(s.ta(), '한');
    await s.calm(12);
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 한까지']);
  });

  test('값을 고른 채 옮기자마자 조합하면 그 값을 갈아 끼운다', async () => {
    const s = await open({ when: '3월' }, SLOW);
    tab(s);
    tab(s);
    tab(s);
    compose(s.ta(), '하');
    compose(s.ta(), '한', false);
    commit(s.ta(), '한');
    await s.calm(12);
    expect(filled(s)).toEqual(['', '', '기간은 한까지']);
  });
});

describe('/채울곳', () => {
  test('목록에 남은 수를 보이고, 고르면 커서 뒤의 첫 빈 곳으로 간다. 끝까지 없으면 처음부터 찾는다', async () => {
    const s = await open({ team: '교무부' });
    bar().focus();
    bar().value = '/채울';
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    await s.calm();
    expect([...document.querySelectorAll('[role="option"]')].map((o) => o.textContent).join('|')).toContain(SLOT_TEXT.left(2));
    await run(s, '/채울곳');
    type(s.ta(), '홍길동');
    await s.calm();
    await run(s, '/누름틀');
    type(s.ta(), '3월');
    await s.calm();
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 3월까지']);
    await run(s, '/채울곳');
    expect(s.notice()).toBe(SLOT_TEXT.none);
  });

  test('커서를 놓기 전이면 문서 맨 앞의 빈 곳부터 간다', async () => {
    const s = await setup(FAST, undefined, (fake) => {
      const doc = form({ name: '홍길동', team: '교무부' })(fake);
      fake.setSlots(doc.docId, [{ at: at(0, 0), after: 10, guide: '제목' }, { at: at(6, 4), after: 2, guide: WHEN }]);
      return doc;
    });
    await s.calm();
    await run(s, '/채울곳');
    expect(read()).toBe(SLOT_TEXT.at(1, 2, '제목'));
    await run(s, '/채울곳');
    expect(read()).toBe(SLOT_TEXT.at(2, 2, WHEN));
  });

  test('표의 칸에서도 커서 뒤에 없으면 처음부터 찾는다', async () => {
    const s = await open({ team: '교무부', when: '3월' });
    s.pressCell(2, 0);
    await s.calm();
    await run(s, '/채울곳');
    expect(read()).toBe(SLOT_TEXT.at(1, 3, NAME));
  });

  test('남은 것이 이번에 채운 틀에 맞붙은 빈 틀뿐이면 옮기지 않고 다시 열라고 알린다', async () => {
    const s = await setup(FAST, undefined, (fake) => {
      const doc = form({ name: '홍길동' })(fake);
      fake.setSlots(doc.docId, [{ at: at(1, 0, NAME_CELL), guide: NAME, fresh: true }, { at: at(1, 3, NAME_CELL), guide: TEAM }]);
      return doc;
    });
    await s.calm();
    await run(s, '/채울곳');
    expect(s.notice()).toBe(SLOT_TEXT.held(1));
    expect(read()).not.toContain(TEAM);
    // Tab은 칠 수 있는 첫 곳의 값을 고른다.
    s.ta().focus();
    tab(s);
    await s.calm();
    expect(read()).toBe(SLOT_TEXT.at(1, 2, NAME));
    tab(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.held(1));
  });

  test('커서를 옮기는 물음만 옮긴다고 알린다', async () => {
    const s = await open();
    const told = () => [...new Set(s.fake.calls.splice(0).filter((c) => c.name === 'doc_slot').map((c) => (c.args as { enter: boolean }).enter))];
    expect(told()).toEqual([false]);
    tab(s);
    await s.calm();
    expect(told()).toEqual([true]);
    type(s.ta(), '홍길동');
    await s.calm();
    await s.flush(700);
    await s.calm();
    expect(told()).toEqual([false]);
    await run(s, '/채울곳');
    expect(told()).toEqual([true]);
  });

  test('남은 수는 고치기가 그치면 다시 세고, 되돌리면 다시 는다', async () => {
    const s = await open({ team: '교무부' });
    const value = async () => {
      bar().focus();
      bar().value = '/채울';
      bar().dispatchEvent(new Event('input', { bubbles: true }));
      await s.calm();
      const t = [...document.querySelectorAll('[role="option"]')].map((o) => o.textContent).join('|');
      bar().value = '';
      bar().dispatchEvent(new Event('input', { bubbles: true }));
      s.ta().focus();
      return t;
    };
    tab(s);
    type(s.ta(), '홍길동');
    await s.calm();
    await s.flush(700);
    await s.calm();
    expect(await value()).toContain(SLOT_TEXT.left(1));
    key(s.ta(), 'z', { ctrlKey: true });
    await s.calm();
    await s.flush(700);
    await s.calm();
    expect(await value()).toContain(SLOT_TEXT.left(2));
  });
});

test('가짜 뒤끝은 핵심부처럼 답한다', async () => {
  const s = await open({ team: '교무부' });
  const ask = (from: TextPos | null, dir: 1 | -1, empty: boolean) => s.fake.docSlot(s.a, from, dir, empty, false);
  const brief = (a: SlotAt | null) => a && [a.index, a.moved, a.filled, a.left, a.total, a.start.offset, a.end.offset];
  const way = (a: SlotAt | null) => a && [a.index, a.skips];
  expect(brief(await ask(null, 1, true))).toEqual([1, true, false, 2, 3, 0, 0]);
  expect(brief(await ask(at(1, 0, NAME_CELL), 1, false))).toEqual([2, true, true, 2, 3, 0, 3]);
  expect(brief(await ask(at(1, 2, TEAM_CELL), -1, false))).toEqual([1, true, false, 2, 3, 0, 0]);
  expect(brief(await ask(at(6, 4), 1, false))).toEqual([3, false, false, 2, 3, 4, 4]);
  expect(await ask(at(0, 0), 1, false)).toBeNull();
  expect(brief(await ask(at(1, 0, NAME_CELL), 1, true))).toEqual([3, true, false, 2, 3, 4, 4]);
  expect(brief(await ask(at(6, 4), 1, true))).toEqual([1, true, false, 2, 3, 0, 0]);
  expect(way(await ask(at(0, 0), 1, true))).toEqual([1, false]);
  expect(way(await ask(at(1, 0, 5), 1, true))).toEqual([3, true]);
  expect(way(await ask(at(1, 0, 7), 1, true))).toEqual([3, false]);
  expect(way(await ask(at(6, 5), 1, true))).toEqual([1, false]);
  await s.fake.docEdit(s.a, [{ kind: 'InsertText', at: at(6, 4), text: '3월' }]);
  expect(way(await ask(at(1, 0, 7), 1, true))).toEqual([1, true]);
  // 맞붙은 틀: 값이 든 채 받은 것 뒤의 빈 틀에는 칠 수 있다. 빈 것이나 이번에 채운 것 뒤에는 칠 수 없다.
  const beside = (fresh: boolean) => s.fake.setSlots(s.a, [{ at: at(1, 0, TEAM_CELL), guide: NAME, fresh }, { at: at(1, 3, TEAM_CELL), guide: TEAM }, { at: at(6, 4), guide: WHEN }]);
  const from = at(1, 3, TEAM_CELL);
  const picked = (dir: 1 | -1, empty: boolean, start?: TextPos) => s.fake.docSlot(s.a, from, dir, empty, false, start);
  beside(false);
  expect(brief(await picked(1, false))).toEqual([3, true, true, 1, 3, 4, 8]);
  expect(brief(await picked(-1, false))).toEqual([1, true, true, 1, 3, 0, 3]);
  expect(brief(await picked(1, false, at(1, 0, TEAM_CELL)))).toEqual([2, true, false, 1, 3, 3, 3]);
  expect(brief(await picked(-1, false, at(1, 0, TEAM_CELL)))).toEqual([1, false, true, 1, 3, 0, 3]);
  expect(brief(await picked(1, true, at(1, 0, TEAM_CELL)))).toEqual([2, true, false, 1, 3, 3, 3]);
  expect(brief(await picked(1, false, at(1, 1, TEAM_CELL)))).toEqual([3, true, true, 1, 3, 4, 8]);
  beside(true);
  expect(brief(await picked(1, false))).toEqual([3, true, true, 1, 3, 4, 8]);
  expect(brief(await picked(-1, false))).toEqual([1, false, true, 1, 3, 0, 3]);
  expect((await picked(1, true))?.moved).toBe(false);
});
