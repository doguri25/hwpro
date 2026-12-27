// 받은 양식의 채울 곳(누름틀)을 Tab으로 옮겨 다닌다. 앱 전체를 가짜 뒤끝으로 띄워 글쇠와 조합 사건을 넣는다.
import { describe, expect, test, vi } from 'vitest';
import type { FakeBackend } from '../backend.fake';
import type { DocId, SlotAt, TextPos } from '../protocol';
import { SLOT_TEXT } from '../edit/slotText';
import { commit, compose, key, tabApps, type, type TestApp } from '../view/tabFixture';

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
/** [이름, 소속, 기간 문단]. */
const filled = (s: TestApp) => [s.texts()[1][1], s.texts()[2][1], s.fake.textOf(s.a)[6]];
const read = () => document.querySelector('[data-testid="save-live"]')!.textContent;
const asks = (s: TestApp) => s.fake.calls.filter((c) => c.name === 'doc_slot').length;
const rows = (s: TestApp) => s.texts().length;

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

  test('마지막에서는 그대로 두고 남은 수를 알리며, 표에 줄을 넣지 않는다', async () => {
    const s = await open();
    s.pressBody(6);
    await s.calm();
    const n = rows(s);
    for (let i = 0; i < 4; i++) key(s.ta(), 'ArrowRight');
    await s.calm();
    tab(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.last(3));
    type(s.ta(), '3월');
    tab(s);
    await s.calm();
    expect(s.notice()).toBe(SLOT_TEXT.last(2));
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
    expect(s.notice()).toBe(SLOT_TEXT.last(0));
    expect(filled(s)).toEqual(['홍길동', '교무부', '기간은 3월까지']);
  });

  test('채울 곳 밖의 칸에서는 다음 칸으로 가고, 본문에서는 탭 글자를 넣는다', async () => {
    const s = await open();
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
  const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  const run = async (s: TestApp, text: string) => {
    bar().focus();
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    await s.calm();
    key(bar(), 'Enter');
    await s.calm(12);
  };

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
  const ask = (from: TextPos | null, dir: 1 | -1, empty: boolean) => s.fake.docSlot(s.a, from, dir, empty);
  const brief = (a: SlotAt | null) => a && [a.index, a.moved, a.filled, a.left, a.total, a.start.offset, a.end.offset];
  expect(brief(await ask(null, 1, true))).toEqual([1, true, false, 2, 3, 0, 0]);
  expect(brief(await ask(at(1, 0, NAME_CELL), 1, false))).toEqual([2, true, true, 2, 3, 0, 3]);
  expect(brief(await ask(at(1, 2, TEAM_CELL), -1, false))).toEqual([1, true, false, 2, 3, 0, 0]);
  expect(brief(await ask(at(6, 4), 1, false))).toEqual([3, false, false, 2, 3, 4, 4]);
  expect(await ask(at(0, 0), 1, false)).toBeNull();
  expect(brief(await ask(at(1, 0, NAME_CELL), 1, true))).toEqual([3, true, false, 2, 3, 4, 4]);
  expect(brief(await ask(at(6, 4), 1, true))).toEqual([1, true, false, 2, 3, 0, 0]);
});
