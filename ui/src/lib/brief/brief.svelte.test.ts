import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { briefItem, parseCommand } from '../chrome/commands';
import { cardMarks } from '../features/cardMarks';
import FeatureLayer from '../features/FeatureLayer.svelte';
import type { DocDue, SelRect, TextPos } from '../protocol';
import { BriefSession } from './briefSession.svelte';
import { BRIEF_TEXT } from './briefText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const due = (text: string, para: number, label: string, span = false, sure = true): DocDue => ({
  start: at(para, 0), end: at(para, 2), text, label, span, sure,
});
const look = (text: string, para: number): DocDue => due(text, para, `${text}까지 전시`, false, false);
const DUES = [due('12. 5.', 0, '12. 5.까지 제출'), due('12. 7. ~ 12. 9.', 2, '신청 기간', true)];

let dead: (() => void)[] = [];
afterEach(() => {
  dead.forEach((f) => f());
  dead = [];
  vi.useRealTimers();
});

function setup(dues: DocDue[] = DUES, outside = 0) {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', ['가나다라', '마바사', '아자차']);
  backend.setDues(docId, dues, outside);
  const said: string[] = [];
  const revealed: SelRect[][] = [];
  const carets: TextPos[] = [];
  // `viewOnly`면 커서를 둘 수 없다(보기만 되는 문서).
  const work = { pending: false, settled: 0, viewOnly: false };
  const session = new BriefSession(backend, {
    say: (m) => said.push(m),
    settle: async () => { work.settled++; work.pending = false; },
    pending: () => work.pending,
    reveal: (r) => revealed.push(r),
    caretAt: (p) => !work.viewOnly && carets.push(p) > 0,
  });
  return { backend, docId, session, said, revealed, carets, work };
}

const asked = (b: FakeBackend) => b.calls.filter((c) => c.name === 'doc_dues').length;

describe('기한 세션', () => {
  test('열면 첫 기한의 자리를 보이고, 옮기면 따라간다. 묻기만 한다', async () => {
    const { backend, docId, session, said, revealed } = setup();
    expect(await session.open(docId)).toBe(true);
    await vi.waitFor(() => expect(revealed).toHaveLength(1));
    expect(session.rects[0]).toMatchObject({ page: 0, width: expect.any(Number) });
    session.select(9);
    await vi.waitFor(() => expect(revealed).toHaveLength(2));
    expect(session.at).toBe(1);
    expect(said).toEqual([]);
    expect(backend.calls.map((c) => c.name).filter((n) => !['doc_dues', 'doc_find_rects', 'doc_caret'].includes(n))).toEqual([]);
  });

  test('Enter는 그 자리에 커서를 두고 닫는다', async () => {
    const { docId, session, carets } = setup();
    await session.open(docId);
    session.select(1);
    expect(session.go()).toBe(true);
    expect([carets, session.shown, session.docId]).toEqual([[at(2, 0)], null, null]);
  });

  test('기한이 없으면 카드 없이 알리고, 살피지 않은 글이 있으면 덧붙인다', async () => {
    const none = setup([]);
    expect(await none.session.open(none.docId)).toBe(true);
    expect([none.said, none.session.shown, none.session.docId]).toEqual([[BRIEF_TEXT.none], null, null]);
    const hidden = setup([], 3);
    await hidden.session.open(hidden.docId);
    expect(hidden.said).toEqual([`${BRIEF_TEXT.none} ${BRIEF_TEXT.unseen}`]);
  });

  test('읽지 못하면 알리고 false', async () => {
    const { backend, docId, session, said } = setup();
    backend.docDues = async () => { throw new Error('x'); };
    expect(await session.open(docId)).toBe(false);
    expect([said, session.docId]).toEqual([[BRIEF_TEXT.failed], null]);
  });

  test('문서를 고치면 조용해진 뒤 자리를 다시 읽고, 다 없어지면 닫는다', async () => {
    const { backend, docId, session, revealed } = setup();
    await session.open(docId);
    await vi.waitFor(() => expect(revealed).toHaveLength(1));
    vi.useFakeTimers();
    backend.setDues(docId, [due('12. 5.', 1, '옮긴 줄')]);
    session.docChanged(docId, 1);
    session.docChanged(docId, 2);
    expect(session.rects).toEqual([]);
    await vi.advanceTimersByTimeAsync(700);
    expect(asked(backend)).toBe(2);
    expect(session.current?.label).toBe('옮긴 줄');
    expect(revealed).toHaveLength(1);
    backend.setDues(docId, []);
    session.docChanged(docId, 3);
    await vi.advanceTimersByTimeAsync(700);
    expect([session.shown, session.docId]).toEqual([null, null]);
  });
});

describe('커서를 둘 수 없는 문서', () => {
  test('Enter는 그 자리를 다시 보이고 카드를 닫지 않는다', async () => {
    const { docId, session, revealed, carets, work } = setup();
    work.viewOnly = true;
    await session.open(docId);
    session.select(1);
    await vi.waitFor(() => expect(revealed.length).toBeGreaterThan(0));
    const before = revealed.length;
    expect(session.go()).toBe(false);
    await vi.waitFor(() => expect(revealed.length).toBe(before + 1));
    expect([carets, session.at, session.shown !== null]).toEqual([[], 1, true]);
  });
});

test('다시 읽어도 고른 날짜가 남는다', async () => {
  const { backend, docId, session } = setup([due('12. 5.', 0, '제출'), look('12. 20.', 2)]);
  await session.open(docId);
  session.select(1);
  vi.useFakeTimers();
  backend.setDues(docId, [due('12. 5.', 0, '제출'), due('12. 8.', 1, '신청'), look('12. 20.', 2)]);
  session.docChanged(docId, 1);
  await vi.advanceTimersByTimeAsync(1000);
  expect([session.at, session.current?.text]).toEqual([2, '12. 20.']);
});

test('잘린 목록은 빠진 날짜가 있다고 말한다', () => {
  expect(BRIEF_TEXT.capped(200)).toBe('기한을 먼저 담아 모두 200곳까지만 보입니다. 빠진 날짜가 있습니다.');
});

describe('고친 직후에 가기', () => {
  const moved = [due('12. 3.', 1, '새 줄'), due('12. 5.', 3, '12. 5.까지 제출'), due('12. 7. ~ 12. 9.', 5, '신청 기간', true)];

  test('다시 읽기 전이면 먼저 읽고, 같은 기한의 새 자리로 간다. 둘째 누름은 듣지 않는다', async () => {
    const { backend, docId, session, carets } = setup();
    await session.open(docId);
    backend.setDues(docId, moved);
    session.docChanged(docId, 1);
    const first = session.go();
    expect(session.go()).toBe(false);
    expect(carets).toEqual([]);
    expect(await first).toBe(true);
    expect([carets, session.shown]).toEqual([[at(3, 0)], null]);
    expect(asked(backend)).toBe(2);
  });

  test('편집의 답이 아직이면 그것을 기다린다', async () => {
    const { backend, docId, session, carets, work } = setup();
    await session.open(docId);
    backend.setDues(docId, moved);
    work.pending = true;
    expect(await session.go()).toBe(true);
    expect([carets, work.settled]).toEqual([[at(3, 0)], 2]);
  });

  test('그 기한이 없어졌으면 닫지 않고 새 목록을 보인다', async () => {
    const { backend, docId, session, carets, revealed } = setup();
    await session.open(docId);
    await vi.waitFor(() => expect(revealed).toHaveLength(1));
    backend.setDues(docId, [due('12. 7. ~ 12. 9.', 2, '신청 기간', true)]);
    session.docChanged(docId, 1);
    expect(await session.go()).toBe(false);
    expect([carets, session.current?.text]).toEqual([[], '12. 7. ~ 12. 9.']);
    await vi.waitFor(() => expect(revealed).toHaveLength(2));
  });
});

test('종이에 칠하는 것은 앞에 뜬 카드의 것뿐이다', () => {
  const rect = { page: 0, x: 0, y: 0, width: 1, height: 1 };
  const card = (shown: boolean, rects: SelRect[], docId = 'd') => ({ shown: shown ? {} : null, docId, rects });
  expect(cardMarks([card(true, []), card(true, [rect])], 'd')).toEqual([]);
  expect(cardMarks([card(false, []), card(true, [rect])], 'd')).toEqual([[rect]]);
  expect(cardMarks([card(true, [rect], 'other'), card(true, [rect])], 'd')).toEqual([[rect]]);
  expect(cardMarks([card(false, []), card(false, [])], 'd')).toEqual([]);
});

describe('기한 카드', () => {
  async function card(dues = DUES, outside = 0) {
    const t = setup(dues, outside);
    await t.session.open(t.docId);
    const back = vi.fn();
    const target = document.body.appendChild(document.createElement('div'));
    const layer = mount(FeatureLayer, { target, props: { brief: t.session, activeDocId: t.docId, onfocusreturn: back } });
    dead.push(() => {
      void unmount(layer);
      target.remove();
    });
    flushSync();
    const section = () => target.querySelector<HTMLElement>('[data-testid="brief-card"]');
    const key = (k: string, more: KeyboardEventInit = {}) => {
      section()!.querySelector('ul')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...more }));
      flushSync();
    };
    return { ...t, target, section, key, back, layer };
  }

  test('두 층으로 보이고 초점을 받는다. ↑↓로 옮기고 Enter로 간다', async () => {
    const { section, key, carets, back, session } = await card(DUES, 2);
    const rows = () => [...section()!.querySelectorAll('[role="option"]')];
    expect(section()!.querySelector('h2')!.textContent).toBe('기한 2곳');
    expect(rows().map((r) => [r.querySelector('strong')!.textContent, r.querySelector('.text')!.textContent])).toEqual([
      ['12. 5.', '12. 5.까지 제출'],
      ['12. 7. ~ 12. 9.', '신청 기간'],
    ]);
    expect(section()!.textContent).toContain(BRIEF_TEXT.unseen);
    // 낭독기: 살피지 않았다는 말이 목록의 설명이다.
    const list = section()!.querySelector('ul')!;
    expect(list.getAttribute('aria-describedby')).toBe('brief-unseen');
    expect(section()!.querySelector('#brief-unseen')!.textContent).toBe(BRIEF_TEXT.unseen);
    expect(document.activeElement).toBe(section()!.querySelector('ul'));
    key('ArrowDown');
    expect(session.at).toBe(1);
    expect(rows()[1].getAttribute('aria-selected')).toBe('true');
    key('ArrowUp');
    expect(session.at).toBe(0);
    key('Enter');
    expect([carets, section()]).toEqual([[at(0, 0)], null]);
    expect(back).toHaveBeenCalledTimes(1);
  });

  test('살펴볼 날짜는 기한 아래에 따로 놓이고, ↑↓와 Enter는 이어진다. 제목은 기한만 센다', async () => {
    const { section, key, session, carets } = await card([look('12. 1.', 0), DUES[0], look('12. 3.', 1), DUES[1]]);
    const rows = () => [...section()!.querySelectorAll('[role="option"]')];
    const dates = () => rows().map((r) => r.querySelector('strong')!.textContent);
    expect(section()!.querySelector('h2')!.textContent).toBe('기한 2곳');
    expect(dates()).toEqual(['12. 5.', '12. 7. ~ 12. 9.', '12. 1.', '12. 3.']);
    // 낭독기: 둘째 단은 이름 있는 묶음이다.
    const group = section()!.querySelector('[role="group"]')!;
    expect(section()!.querySelector(`#${group.getAttribute('aria-labelledby')}`)!.textContent).toBe(BRIEF_TEXT.look);
    expect([...group.querySelectorAll('[role="option"]')].map((r) => r.id)).toEqual(['due-2', 'due-3']);
    expect(session.current?.text).toBe('12. 5.');
    key('ArrowDown');
    key('ArrowDown');
    expect([session.current?.text, rows()[2].getAttribute('aria-selected')]).toEqual(['12. 1.', 'true']);
    expect(section()!.querySelector('ul')!.getAttribute('aria-activedescendant')).toBe('due-2');
    key('End');
    key('Enter');
    expect(carets).toEqual([at(1, 0)]);
  });

  test('기한이 없고 살펴볼 날짜만 있어도 카드를 띄운다', async () => {
    const { section, said } = await card([look('12. 1.', 0)]);
    expect(section()!.querySelector('h2')!.textContent).toBe('기한은 찾지 못했습니다');
    expect(section()!.getAttribute('aria-label')).toBe('기한은 찾지 못했습니다');
    expect(section()!.querySelectorAll('[role="group"] [role="option"]')).toHaveLength(1);
    expect(said).toEqual([]);
  });

  test('살펴볼 날짜가 없으면 둘째 단도 없다', async () => {
    const { section } = await card();
    expect([section()!.querySelector('[role="group"]'), section()!.textContent!.includes(BRIEF_TEXT.look)]).toEqual([null, false]);
  });

  test('잘렸으면 빠진 날짜가 있다는 말이 목록의 설명이다', async () => {
    const t = setup();
    t.backend.setDues(t.docId, DUES, 0, 250);
    await t.session.open(t.docId);
    const target = document.body.appendChild(document.createElement('div'));
    const layer = mount(FeatureLayer, { target, props: { brief: t.session, activeDocId: t.docId } });
    await tick();
    flushSync();
    expect(target.querySelector('ul')!.getAttribute('aria-describedby')).toBe('brief-capped');
    expect(target.querySelector('#brief-capped')!.textContent).toBe(BRIEF_TEXT.capped(2));
    void unmount(layer);
    target.remove();
  });

  test('덧붙일 말이 없으면 목록에 설명이 없다', async () => {
    const { section } = await card();
    expect(section()!.querySelector('ul')!.hasAttribute('aria-describedby')).toBe(false);
  });

  test('한글을 짓는 중의 Enter와 이어 눌린 Enter는 듣지 않는다. Esc는 닫는다', async () => {
    const { section, key, carets, session, back } = await card();
    key('Enter', { isComposing: true });
    key('Enter', { repeat: true });
    expect([carets, session.shown !== null]).toEqual([[], true]);
    key('Escape');
    expect([section(), carets]).toEqual([null, []]);
    expect(back).toHaveBeenCalledTimes(1);
  });

  test('다른 탭의 문서를 보면 닫는다', async () => {
    const t = setup();
    await t.session.open(t.docId);
    const target = document.body.appendChild(document.createElement('div'));
    const layer = mount(FeatureLayer, { target, props: { brief: t.session, activeDocId: 'other' } });
    await tick();
    flushSync();
    expect(t.session.shown).toBeNull();
    void unmount(layer);
    target.remove();
  });
});

test('살피지 않았다는 말은 본문과 표 밖의 글을 말한다', () => {
  expect(BRIEF_TEXT.unseen).toBe('본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등)은 살피지 않았습니다.');
});

test('`/공문`은 막대의 기능 명령이고 목록 줄은 늘 켜져 있다', () => {
  expect(parseCommand('/공문')).toEqual({ kind: 'brief', arg: '' });
  expect(briefItem()).toEqual({ id: 'brief', name: '공문', hint: BRIEF_TEXT.commandHint });
});
