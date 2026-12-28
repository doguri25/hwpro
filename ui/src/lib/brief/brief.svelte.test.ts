import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { briefItem, parseCommand } from '../chrome/commands';
import { cardMarks } from '../features/cardMarks';
import FeatureLayer from '../features/FeatureLayer.svelte';
import { AiPreview } from '../ai/aiPreview.svelte';
import { AI_ERROR_TEXT } from '../ai/aiText';
import type { BriefAsk, DocBrief, DocDue, EditCmd, SelRect, TextPos } from '../protocol';
import { BriefAi } from './briefAi.svelte';
import { apart, briefRows, matchDues } from './briefRows';
import { BriefSession } from './briefSession.svelte';
import { BRIEF_TEXT, briefErrorText } from './briefText';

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

function setup(dues: DocDue[] = DUES, outside = 0, paras = ['가나다라', '마바사', '아자차']) {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', paras);
  backend.setDues(docId, dues, outside);
  const said: string[] = [];
  const revealed: SelRect[][] = [];
  const carets: TextPos[] = [];
  // `viewOnly`면 커서를 둘 수 없다(보기만 되는 문서).
  // `revision`: 화면이 아는 수정 번호. `inputs`: 글쇠와 누름의 수. `bar`: 막대에 적힌 글. `focus`: 초점이 간 곳.
  const work = { pending: false, settled: 0, viewOnly: false, revision: 0, inputs: 0, bar: '', focus: [] as string[] };
  const settle = async () => { work.settled++; work.pending = false; };
  const view = new AiPreview(backend);
  const ai = new BriefAi(backend, view, {
    say: (m) => said.push(m),
    settle,
    mark: () => {
      const was = work.inputs;
      return () => work.inputs === was;
    },
    barText: () => work.bar,
    opened: () => work.focus.push('막대'),
    left: () => work.focus.push('카드'),
    answered: (id, r) => session.answered(id, r),
  });
  const session: BriefSession = new BriefSession(
    backend,
    {
      say: (m) => said.push(m),
      settle,
      pending: () => work.pending,
      revision: () => work.revision,
      reveal: (r) => revealed.push(r),
      caretAt: (p) => !work.viewOnly && carets.push(p) > 0,
      seen: () => true,
    },
    ai,
  );
  return { backend, docId, session, said, revealed, carets, work, view, ai };
}

const quote = (text: string, para: number, offset = 0) => ({ start: at(para, offset), end: at(para, offset + [...text].length), text });
const ask = (what: string, more: Partial<BriefAsk> = {}): BriefAsk => ({ what, ruled: false, grounded: true, ...more });
const answer = (asks: BriefAsk[], more: Partial<DocBrief> = {}): DocBrief => ({ docId: 'd', revision: 0, gist: '', asks, others: [], more: 0, outside: 0, ...more });
const sends = (b: FakeBackend) => b.calls.filter((c) => c.name === 'ai_brief').length;
const asked = (b: FakeBackend) => b.calls.filter((c) => c.name === 'doc_dues').length;

describe('기한 세션', () => {
  test('열면 첫 기한의 자리를 보이고, 옮기면 따라간다. 묻기만 한다', async () => {
    const { backend, docId, session, said, revealed } = setup();
    expect(await session.open(docId)).toBe(true);
    await vi.waitFor(() => expect(revealed).toHaveLength(1));
    expect(session.rects[0]).toMatchObject({ page: 0, width: expect.any(Number) });
    session.select(1);
    await vi.waitFor(() => expect(revealed).toHaveLength(2));
    // 맨 끝은 AI 줄이고, 종이에 보일 자리가 없다.
    session.select(9);
    expect([session.at, session.row]).toEqual([2, { kind: 'ai' }]);
    await tick();
    expect([session.rects, revealed.length]).toEqual([[], 2]);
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

  test('기한이 없어도 카드를 띄운다: AI 줄만 있다', async () => {
    const none = setup([]);
    expect(await none.session.open(none.docId)).toBe(true);
    expect([none.said, none.session.rows, none.session.at]).toEqual([[], [{ kind: 'ai' }], 0]);
  });

  test('읽지 못하면 알리고 false', async () => {
    const { backend, docId, session, said } = setup();
    backend.docDues = async () => { throw new Error('x'); };
    expect(await session.open(docId)).toBe(false);
    expect([said, session.docId]).toEqual([[BRIEF_TEXT.failed], null]);
  });

  test('문서를 고치면 조용해진 뒤 자리를 다시 읽고, 다 없어지면 AI 줄만 남는다', async () => {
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
    expect([session.rows, session.at]).toEqual([[{ kind: 'ai' }], 0]);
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
  // 메모를 적는 카드는 목록 없이 뜬다.
  expect(cardMarks([{ ...card(false, [rect]), draft: {} }, card(true, [])], 'd')).toEqual([[rect]]);
  expect(cardMarks([{ ...card(false, []), draft: {} }, card(true, [rect])], 'd')).toEqual([]);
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
    const { section, key, carets, back, session, backend } = await card(DUES, 2);
    const rows = () => [...section()!.querySelectorAll('[role="option"]:not(.ai)')];
    expect(section()!.querySelector('h2')!.textContent).toBe('기한 2곳');
    expect(rows().map((r) => [r.querySelector('strong')!.textContent, r.querySelector('.text')!.textContent])).toEqual([
      ['12. 5.', '12. 5.까지 제출'],
      ['12. 7. ~ 12. 9.', '신청 기간'],
    ]);
    // 맨 아래에 AI 줄 하나. 문서를 연 것만으로는 아무것도 짜거나 보내지 않는다.
    expect(section()!.querySelector('li.ai')!.textContent!.trim()).toBe(BRIEF_TEXT.ask);
    expect(backend.calls.filter((c) => c.name.startsWith('ai_'))).toEqual([]);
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
    const rows = () => [...section()!.querySelectorAll('[role="option"]:not(.ai)')];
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
    key('ArrowUp');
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

  test('AI의 답이 오면 기한 아래에 할 일과 담당·낼 곳이 붙고, 기한이 없거나 근거가 없는 할 일은 그 뒤에 온다', async () => {
    const t = await card([...DUES, look('12. 1.', 1)]);
    const text = (e: Element | null | undefined) => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
    t.session.answered(t.docId, answer(
      [
        ask('자료 내기', { due: DUES[0], ruled: true, who: quote('교무부 홍길동', 1), where: quote('공문으로', 1) }),
        ask('명단 내기', { due: due('12월 넷째 주', 1, ''), quote: quote('명단은 12월 넷째 주까지', 1), ruled: false }),
        ask('알리기', { quote: quote('학급에 안내', 2) }),
        // 핵심부는 근거 없는 할 일에 기한을 달지 않는다. 달려 와도 적지 않는다.
        ask('결과 내기', { grounded: false, due: due('12. 30.', 2, '지어낸 기한'), who: quote('아무개', 0) }),
      ],
      { others: [DUES[1]], from: quote('빛글교육지원청', 0), title: quote('자료 제출 안내', 0), gist: '자료를 내라는 문서입니다.', more: 3 },
    ));
    flushSync();
    expect(text(t.section()!.querySelector('h2'))).toBe('기한 2곳 / 할 일 4가지');
    expect([text(t.section()!.querySelector('.about')), text(t.section()!.querySelector('.gist'))]).toEqual(['빛글교육지원청 · 자료 제출 안내', 'AI 요약 자료를 내라는 문서입니다.']);
    expect([...t.section()!.querySelectorAll('[role="option"]')].map(text)).toEqual([
      '12. 5. 12. 5.까지 제출 할 일 자료 내기 담당 교무부 홍길동 낼 곳 공문으로',
      `12. 7. ~ 12. 9. ${BRIEF_TEXT.other} 신청 기간`,
      `12월 넷째 주 ${BRIEF_TEXT.picked} 명단은 12월 넷째 주까지 할 일 명단 내기`,
      '알리기 학급에 안내',
      `결과 내기 ${BRIEF_TEXT.ungrounded}`,
      '12. 1. 12. 1.까지 전시',
      BRIEF_TEXT.again,
    ]);
    expect(text(t.section()!.querySelector('#brief-ai'))).toBe(`요약과 할 일은 AI가 적었습니다. 맞는지 문서에서 확인하세요. ${BRIEF_TEXT.more(3)}`);
    t.session.docChanged(t.docId, 1);
    flushSync();
    expect(text(t.section()!.querySelector('#brief-ai'))).toContain(BRIEF_TEXT.changed);
  });

  test('고친 뒤 제 기한을 잃은 할 일에는 문서가 바뀌기 전의 기한이라고 적는다', async () => {
    const t = await card();
    const line = (what: string) => [...t.section()!.querySelectorAll('[role="option"]')].map((e) => e.textContent!.replace(/\s+/g, ' ').trim()).find((l) => l.includes(what));
    t.session.answered(t.docId, answer([ask('자료 내기', { due: DUES[0], ruled: true, where: quote('공문으로', 1) })], { others: [DUES[1]] }));
    flushSync();
    expect(line('자료 내기')).toBe('12. 5. 12. 5.까지 제출 할 일 자료 내기 낼 곳 공문으로');
    t.backend.setDues(t.docId, [due('12. 8.', 0, '12. 8.까지 제출'), DUES[1]]);
    vi.useFakeTimers();
    t.session.docChanged(t.docId, (await t.backend.docEdit(t.docId, [{ kind: 'InsertText', at: at(0, 0), text: '새' }])).revision);
    await vi.advanceTimersByTimeAsync(700);
    flushSync();
    expect(line('자료 내기')).toBe(`12. 5. ${BRIEF_TEXT.before} 12. 5.까지 제출 할 일 자료 내기 낼 곳 공문으로`);
    expect(line('12. 8.')).toBe('12. 8. 12. 8.까지 제출');
  });

  test('할 일도 기한도 없으면 그렇게 말한다', async () => {
    const t = await card([]);
    expect(t.section()!.querySelector('h2')!.textContent).toBe('기한은 찾지 못했습니다');
    t.session.answered(t.docId, answer([]));
    flushSync();
    expect(t.section()!.querySelector('#brief-ai')!.textContent).toBe(`${BRIEF_TEXT.nothing} ${BRIEF_TEXT.none}`);
    t.session.answered(t.docId, answer([ask('알리기', { quote: quote('가', 0) })]));
    flushSync();
    expect(t.section()!.querySelector('h2')!.textContent).toBe('할 일 1가지');
    expect(t.section()!.querySelector('#brief-ai')!.textContent).toBe(`${BRIEF_TEXT.written(1, false)} ${BRIEF_TEXT.none}`);
  });

  test('요약에는 할 일이 없어도 AI가 적었다는 딱지와 말이 있다. 말은 목록의 설명이라 낭독기에도 들린다', async () => {
    const t = await card([]);
    t.session.answered(t.docId, answer([], { from: quote('빛글교육지원청', 0), gist: '총무과로 직접 내라는 문서입니다.' }));
    flushSync();
    expect(t.section()!.querySelector('.gist b')!.textContent).toBe('AI 요약');
    expect(t.section()!.querySelector('.gist')!.textContent).toBe('AI 요약 총무과로 직접 내라는 문서입니다.');
    // 문서에서 잘라 낸 글에는 딱지가 없다.
    expect(t.section()!.querySelector('.about')!.textContent).toBe('빛글교육지원청');
    expect(t.section()!.querySelector('#brief-ai')!.textContent).toBe(`${BRIEF_TEXT.nothing} 요약은 AI가 적었습니다. 맞는지 문서에서 확인하세요. ${BRIEF_TEXT.none}`);
    expect(t.section()!.querySelector('ul')!.getAttribute('aria-describedby')).toContain('brief-ai');
  });

  test('AI 줄은 한 번 누르면 보낼 글을 보인다. 보이는 동안 카드는 물러났다가 돌아온다', async () => {
    const t = await card();
    const ai = () => t.section()!.querySelector<HTMLElement>('li.ai')!;
    ai().click();
    await vi.waitFor(() => expect(t.view.card).not.toBeNull());
    flushSync();
    expect([t.section(), sends(t.backend)]).toEqual([null, 0]);
    t.view.close();
    t.layer.focusBrief();
    await tick();
    expect(document.activeElement).toBe(t.section()!.querySelector('ul'));
    // 다른 줄은 두 번 눌러야 간다.
    t.section()!.querySelector<HTMLElement>('#due-0')!.click();
    expect(t.carets).toEqual([]);
  });

  test('답을 기다리는 동안의 Esc는 그만두기고, 카드는 남는다', async () => {
    const t = await card();
    await t.session.ask(t.docId);
    t.backend.setLatency(200);
    const going = t.ai.send();
    await vi.waitFor(() => expect(sends(t.backend)).toBe(1));
    flushSync();
    expect(t.section()!.querySelector('li.ai')!.textContent!.trim()).toBe(BRIEF_TEXT.waiting);
    t.key('Escape');
    expect([t.said, t.section()!.querySelector('li.ai')!.textContent!.trim()]).toEqual([[BRIEF_TEXT.cancelled], BRIEF_TEXT.ask]);
    await going;
    expect(t.session.brief).toBeNull();
    t.key('Escape');
    expect(t.section()).toBeNull();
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

// ---- AI로 할 일 정리하기 ----

describe('줄 짓기', () => {
  const rows = (dues: DocDue[], brief: DocBrief | null, changed = false) =>
    briefRows(dues, brief, changed).map((r) => (r.kind === 'due' ? [r.due.text, r.asks.map((a) => a.what), r.other] : r.kind === 'ask' ? [r.ask.what] : r.kind));

  test('할 일은 규칙이 찾은 기한 아래에 붙고, 기한이 없는 것과 근거가 없는 것은 그 뒤에 온다. 살펴볼 날짜와 AI 줄은 그대로 끝에 있다', () => {
    const dues = [...DUES, look('12. 1.', 1)];
    const brief = answer([
      ask('결과 내기', { grounded: false }),
      ask('안내하기', { quote: quote('안내', 2) }),
      ask('신청하기', { due: DUES[1], ruled: true }),
      ask('내기', { due: DUES[0], ruled: true }),
      ask('명단 내기', { due: due('12월 넷째 주', 1, '명단'), ruled: false }),
      ask('또 내기', { due: DUES[0], ruled: true }),
    ]);
    expect(rows(dues, brief)).toEqual([
      ['12. 5.', ['내기', '또 내기'], false],
      ['12. 7. ~ 12. 9.', ['신청하기'], false],
      ['안내하기'],
      ['명단 내기'],
      ['결과 내기'],
      ['12. 1.', [], false],
      'ai',
    ]);
    expect(rows(dues, null)).toEqual([['12. 5.', [], false], ['12. 7. ~ 12. 9.', [], false], ['12. 1.', [], false], 'ai']);
  });

  test('AI의 기한이 규칙의 답과 다르면 둘 다 보인다. AI가 빠뜨린 기한에는 딱지가 붙는다', () => {
    const wrong = due('12. 9.', 0, '12. 5.까지 제출');
    expect(rows(DUES, answer([ask('내기', { due: wrong })], { others: DUES }))).toEqual([['12. 5.', [], true], ['12. 7. ~ 12. 9.', [], true], ['내기'], 'ai']);
    // 글이 같아도 규칙이 기한으로 보지 않은 곳의 날짜면 규칙의 줄에 붙이지 않는다.
    expect(rows(DUES, answer([ask('내기', { due: due('12. 5.', 2, '12. 5.에 개관') })]))).toEqual([['12. 5.', [], false], ['12. 7. ~ 12. 9.', [], false], ['내기'], 'ai']);
    // 근거를 찾지 못한 할 일은 무엇을 달고 오든 규칙의 줄에 붙지 않는다.
    expect(rows(DUES, answer([ask('내기', { due: DUES[0], ruled: true, grounded: false })]))[2]).toEqual(['내기']);
  });

  test('문서가 그대로면 자리로 붙인다. 똑같은 기한이 여럿이어도, 살펴볼 날짜여도 제 것에 붙는다', () => {
    const form = (para: number, sure = true) => due('12. 5.', para, '제출기한: 12. 5.', false, sure);
    expect(matchDues([form(3), form(1)], [form(1), form(3)], false)).toEqual([1, 0]);
    // 할 일이 붙지 않은 살펴볼 날짜는 답에 없다.
    expect(matchDues([form(3, false)], [form(1, false), form(3, false)], false)).toEqual([1]);
    expect(matchDues([form(2)], [form(1), form(3)], false)).toEqual([-1]);
  });

  test('칸이 다르면 멀다', () => {
    expect(apart(at(3, 0), { ...at(3, 0), cell: [{ control: 0, cell: 1, para: 0 }] } as TextPos)).toBeGreaterThan(apart(at(3, 0), at(300, 0)));
  });

  describe('답을 받은 뒤 문서가 바뀌면', () => {
    const A = due('12. 5.', 0, '1. 실적 자료를 12. 5.까지 제출');
    const B = due('12. 5.', 1, '2. 참가비를 12. 5.까지 납부');
    const at2 = (d: DocDue, para: number, label = d.label): DocDue => ({ ...due(d.text, para, label, d.span, d.sure) });
    const form = (para: number, day = 5) => due(`12. ${day}.`, para, `제출기한: 12. ${day}.`);
    /** `was`의 기한들이 지금 목록 `now`의 몇째에 붙는가. */
    const pairs = (now: DocDue[], was: DocDue[]) => matchDues(was, now, true);

    test('날짜를 고치거나 문단을 지운 기한의 할 일은 같은 날짜의 다른 기한에 붙지 않는다', () => {
      expect(pairs([due('12. 8.', 0, '1. 실적 자료를 12. 8.까지 제출'), B], [A, B])).toEqual([-1, 1]);
      expect(pairs([at2(B, 0)], [A, B])).toEqual([-1, 0]);
      // 남은 문단의 글까지 고쳤으면 누구의 것인지 모른다.
      expect(pairs([at2(B, 0, '2. 참가비를 꼭 12. 5.까지 납부')], [A, B])).toEqual([-1, -1]);
      // 기한이던 날짜가 살펴볼 날짜가 되었으면 같은 줄이 아니다.
      expect(pairs([look('12. 5.', 0)], [due('12. 5.', 0, '12. 5.까지 전시')])).toEqual([-1]);
      // 살펴볼 날짜의 할 일도 다른 살펴볼 날짜로 옮기지 않는다.
      expect(pairs([due('12. 5.', 0, '공사는 12. 5.까지', false, false)], [look('12. 5.', 0)])).toEqual([-1]);
    });

    test('날짜를 여럿 고쳐 새 날짜가 남의 옛 날짜와 같아져도 붙지 않는다', () => {
      const [a, b] = [due('12. 5.', 0, '실적 자료를 12. 5.까지'), due('12. 8.', 1, '참가비를 12. 8.까지')];
      expect(pairs([due('12. 2.', 0, '실적 자료를 12. 2.까지'), due('12. 5.', 1, '참가비를 12. 5.까지')], [a, b])).toEqual([-1, -1]);
      // 맞바꿈, 이름표뿐인 둘째 줄, 옛 날짜로 새로 넣은 것.
      expect(pairs([form(1, 8), form(3, 5)], [form(1, 5), form(3, 8)])).toEqual([-1, -1]);
      expect(pairs([form(1, 2), form(3, 5)], [form(1, 5), form(3, 8)])).toEqual([-1, -1]);
      expect(pairs([due('12. 7.', 0, '실적 자료를 12. 7.까지'), due('12. 5.', 1, '명단을 12. 5.까지'), at2(b, 2)], [a, b])).toEqual([-1, 2]);
    });

    test('같은 문단의 다른 글만 고쳤거나 문단이 밀렸으면 제 기한에 남는다', () => {
      expect(pairs([at2(A, 0, `○${A.label}`), B], [A, B])).toEqual([0, 1]);
      expect(pairs([at2(A, 2, `○${A.label}`), at2(B, 3, `○${B.label}`)], [A, B])).toEqual([0, 1]);
      expect(pairs([form(3), form(5)], [form(1), form(3)])).toEqual([0, 1]);
      // AI가 준 차례는 문서 차례가 아니다.
      expect(pairs([form(3), form(5)], [form(3), form(1)])).toEqual([1, 0]);
      const cell = (para: number): DocDue => ({ ...form(4), start: { ...at(4, 0), cell: [{ control: 0, cell: para, para: 0 }] } });
      expect(pairs([cell(2), cell(5)], [cell(5), cell(2)])).toEqual([1, 0]);
      // 같은 꼴이 여럿이어도 날짜 하나만 고쳤으면 나머지는 남는다. 살펴볼 날짜가 늘어도 그렇다.
      expect(pairs([form(1, 9), form(3)], [form(1), form(3)])).toEqual([-1, 1]);
      expect(pairs([form(1), form(3), look('12. 1.', 5)], [form(1), form(3)])).toEqual([0, 1]);
    });

    test('똑같은 기한이 여럿인데 수가 달라졌으면 어느 것이 없어졌는지 모르므로 붙이지 않는다', () => {
      // 앞의 것을 지우면 뒤의 것이 바로 그 자리로 온다.
      expect(pairs([form(1)], [form(1), form(3)])).toEqual([-1, -1]);
      expect(pairs([form(1), form(3), form(5)], [form(1), form(3)])).toEqual([-1, -1]);
      expect(pairs([form(1), form(3)], [form(1)])).toEqual([-1]);
      // 날짜가 다르면 지우기만 했을 때와 더하기만 했을 때는 안다. 날짜까지 고쳤으면 모른다.
      expect(pairs([form(1, 8), form(3, 11)], [form(1), form(3, 8), form(5, 11)])).toEqual([-1, 0, 1]);
      expect(pairs([form(1, 2), form(3), form(5, 8)], [form(1), form(3, 8)])).toEqual([1, 2]);
      expect(pairs([form(1, 2), form(3, 5)], [form(1), form(3, 8), form(5, 11)])).toEqual([-1, -1, -1]);
    });

    test('붙을 줄이 없어진 할 일은 제 줄로 떨어지고, 할 일이 둘이던 기한도 그대로 짝짓는다', () => {
      const brief = answer([ask('실적 자료 내기', { due: A, ruled: true }), ask('참가비 내기', { due: B, ruled: true }), ask('영수증 내기', { due: B, ruled: true })]);
      expect(rows([at2(B, 0)], brief, true)).toEqual([['12. 5.', ['참가비 내기', '영수증 내기'], false], ['실적 자료 내기'], 'ai']);
      expect(rows([A, B], brief)).toEqual([['12. 5.', ['실적 자료 내기'], false], ['12. 5.', ['참가비 내기', '영수증 내기'], false], 'ai']);
      // AI가 할 일을 붙이지 않은 기한(`others`)의 줄도 남의 할 일을 받지 않는다.
      expect(rows([at2(B, 0)], answer([ask('실적 자료 내기', { due: A, ruled: true })], { others: [B] }), true)).toEqual([['12. 5.', [], true], ['실적 자료 내기'], 'ai']);
    });
  });
});

const LETTER = ['1. 자료를 12. 5.까지 제출', '2. 신청 기간: 12. 7. ~ 12. 9.', '3. 학급에 안내', '문의 010-1234-5678'];
const LETTER_DUES = [due('12. 5.', 0, '1. 자료를 12. 5.까지 제출'), due('12. 7. ~ 12. 9.', 1, '신청 기간', true)];
const REPLY = [ask('자료 내기', { due: LETTER_DUES[0], ruled: true, who: quote('자료', 0, 3) }), ask('알리기', { quote: quote('학급에 안내', 2, 3) })];
const sent = (b: FakeBackend) => b.briefSent.map((r) => r.parts.map((p) => p.text));

async function letter(over: { dues?: DocDue[]; asks?: BriefAsk[]; outside?: number } = {}) {
  const t = setup(over.dues ?? LETTER_DUES, over.outside, LETTER);
  t.backend.setBrief(t.docId, { asks: over.asks ?? REPLY });
  await t.session.open(t.docId);
  const press = async () => {
    t.session.select(99);
    t.session.go();
    await vi.waitFor(() => expect(t.view.card).not.toBeNull());
  };
  /** 문서를 고친다. */
  const change = (r: { revision: number } | null) => t.session.docChanged(t.docId, (t.work.revision = r!.revision));
  const edit = async (...cmds: EditCmd[]) => change(await t.backend.docEdit(t.docId, cmds));
  const put = (para: number, text: string) => edit({ kind: 'InsertText', at: at(para, 0), text });
  const undo = async () => change(await t.backend.docUndo(t.docId));
  return { ...t, press, edit, put, undo };
}

describe('할 일 정리하기', () => {
  test('AI 줄의 Enter는 보낼 글을 보이기만 한다. 카드에 보인 글이 그대로 나가고, 답은 기한에 붙는다', async () => {
    const t = await letter({ outside: 2 });
    await t.press();
    const shown = t.view.card!.ready;
    expect([sends(t.backend), t.work.focus, t.session.aside]).toEqual([0, ['막대'], true]);
    expect(shown.parts.map((p) => p.text)).toEqual([...LETTER.slice(0, 3), '문의 〔전화1〕']);
    expect([shown.masked, shown.outside]).toEqual([1, 2]);
    await t.ai.send();
    expect(sent(t.backend)).toEqual([shown.parts.map((p) => p.text)]);
    expect([t.view.card, t.work.focus.at(-1), t.ai.waiting]).toEqual([null, '카드', null]);
    expect(t.session.rows.map((r) => (r.kind === 'due' ? r.asks.length : r.kind))).toEqual([1, 0, 'ask', 'ai']);
    // AI 줄에서 기다렸으니 처음부터 보인다.
    expect(t.session.at).toBe(0);
    // 고르지 않고 말로 고치기의 "처음" 안내는 이것으로 본 것이 되지 않는다.
    expect(localStorage.getItem('bitgeul.ai.sendSeen')).toBeNull();
  });

  test('카드를 보인 뒤 보낼 글이 바뀌었으면 보내지 않고 새것을 보인다', async () => {
    const t = await letter();
    await t.press();
    const old = t.view.card;
    await t.put(2, '새 ');
    await t.ai.send();
    expect(sent(t.backend)).toEqual([]);
    expect(t.view.card).not.toBe(old);
    expect(t.view.card!.ready.parts[2].text).toBe('새 3. 학급에 안내');
    expect(t.ai.waiting).toBeNull();
    await t.ai.send();
    expect(sent(t.backend)).toEqual([['1. 자료를 12. 5.까지 제출', '2. 신청 기간: 12. 7. ~ 12. 9.', '새 3. 학급에 안내', '문의 〔전화1〕']]);
  });

  test('바뀌었다가 같은 글로 돌아왔으면 그대로 보낸다', async () => {
    const t = await letter();
    await t.press();
    await t.put(2, '새 ');
    await t.undo();
    await t.ai.send();
    expect(sent(t.backend)).toHaveLength(1);
    expect(t.session.brief?.revision).toBe(t.work.revision);
  });

  test('달라진 글을 보일 때 다른 일을 하고 있으면 카드로 가로막지 않는다', async () => {
    const t = await letter();
    await t.press();
    await t.put(2, '새 ');
    const going = t.ai.send();
    t.work.inputs++;
    await going;
    expect([sent(t.backend), t.view.card, t.said]).toEqual([[], null, [briefErrorText('AI_STALE', '')]]);
  });

  test('보내기 직전에 카드가 닫혔으면(돌아가기, 이어 친 글) 보내지 않는다', async () => {
    const t = await letter();
    await t.press();
    const going = t.ai.send();
    t.view.close();
    await going;
    expect([sends(t.backend), t.ai.waiting, t.said]).toEqual([0, null, []]);
    // 카드가 없으면 아무것도 하지 않는다.
    await t.ai.send();
    expect(sends(t.backend)).toBe(0);
  });

  test('두 번 눌러도 한 번 나간다', async () => {
    const t = await letter();
    await t.press();
    await Promise.all([t.ai.send(), t.ai.send()]);
    expect(sends(t.backend)).toBe(1);
  });

  test('짜는 동안 다른 일을 시작했으면 카드를 띄우지 않는다', async () => {
    const t = await letter();
    const going = t.session.ask(t.docId);
    t.work.inputs++;
    expect([await going, t.view.card, t.work.focus]).toEqual([false, null, []]);
  });

  test('못 짜면 까닭을 말한다: 끈 문서, 키 없음, 너무 긴 문서, 글이 없는 문서', async () => {
    for (const code of ['AI_NO_KEY', 'AI_OFF', 'AI_TOO_LONG'] as const) {
      const t = await letter();
      t.backend.prepareRejects.push(code);
      expect(await t.session.ask(t.docId)).toBe(false);
      expect([t.said, t.view.card]).toEqual([[code === 'AI_TOO_LONG' ? '문서가 길어 한 번에 요약할 수 없습니다(60,000자까지).' : AI_ERROR_TEXT[code]], null]);
    }
    const none = setup([], 0, ['', ' ']);
    expect(await none.session.ask(none.docId)).toBe(false);
    expect(none.said).toEqual([BRIEF_TEXT.blank]);
  });

  test('기다리는 동안 그만두면 늦게 온 답을 버린다', async () => {
    const t = await letter();
    await t.press();
    t.backend.setLatency(200);
    const going = t.ai.send();
    await vi.waitFor(() => expect(sends(t.backend)).toBe(1));
    expect([t.session.waiting, t.view.card]).toEqual([true, null]);
    expect(t.session.giveUp('다른 문서')).toBe(false);
    expect(t.session.giveUp(t.docId)).toBe(true);
    await going;
    expect([t.session.brief, t.session.waiting, t.said]).toEqual([null, false, [BRIEF_TEXT.cancelled]]);
    expect(t.backend.calls.filter((c) => c.name === 'ai_cancel').map((c) => c.args)).toEqual([{ target: 'brief' }]);
  });

  test('보낸 뒤의 오류는 까닭을 말하고, 받아 둔 답은 남는다', async () => {
    const t = await letter();
    await t.press();
    await t.ai.send();
    const kept = t.session.brief;
    await t.press();
    t.backend.aiRejects.push('AI_LIMIT');
    await t.ai.send();
    expect([t.said, t.session.brief, t.session.waiting]).toEqual([[briefErrorText('AI_LIMIT', '')], kept, false]);
  });
});

describe('받은 답', () => {
  async function answered(over: Parameters<typeof letter>[0] = {}) {
    const t = await letter(over);
    await t.press();
    await t.ai.send();
    return t;
  }
  const rowOf = (t: { session: BriefSession }, what: string) => t.session.rows.findIndex((r) => r.kind === 'ask' && r.ask.what === what);

  test('닫았다 다시 열거나 다른 문서에 다녀와도 남아 있고, 다시 보내지 않는다. 닫힌 문서의 것은 지운다', async () => {
    const t = await answered();
    t.session.close();
    const other = t.backend.addEditable('b.hwp', ['다른 글']);
    await t.session.open(other.docId);
    expect(t.session.brief).toBeNull();
    await t.session.open(t.docId);
    expect([t.session.brief?.asks.length, t.session.at, sends(t.backend)]).toEqual([2, 0, 1]);
    t.session.forget(t.docId);
    expect(t.session.shown).toBeNull();
    await t.session.open(t.docId);
    expect([t.session.brief, sends(t.backend)]).toEqual([null, 1]);
  });

  test('카드를 닫은 뒤에 온 답은 알린다', async () => {
    const t = await letter();
    await t.press();
    const going = t.ai.send();
    t.session.close();
    await going;
    expect(t.said).toEqual([BRIEF_TEXT.arrived]);
  });

  test('문서가 그대로면 그 자리로 간다', async () => {
    const t = await answered();
    t.session.select(rowOf(t, '알리기'));
    expect(t.session.go()).toBe(true);
    expect(t.carets).toEqual([at(2, 3)]);
  });

  test('고친 뒤에는 그 글을 다시 찾아 처음 자리에 가장 가까운 곳으로 간다. 다시 보내지 않는다', async () => {
    const t = await answered();
    await t.put(2, '학급에  안내 말고 ');
    expect(t.session.changed).toBe(true);
    t.session.select(rowOf(t, '알리기'));
    expect(await t.session.go()).toBe(true);
    // 처음 자리는 3이었다. 같은 글이 이제 0과 14에 있다(빈칸 수는 보지 않는다).
    expect(t.carets).toEqual([at(2, 0)]);
    expect(sends(t.backend)).toBe(1);
  });

  test('고친 뒤에도 기한 줄은 할 일을 단 채 새 자리로 간다', async () => {
    const t = await answered();
    t.backend.setDues(t.docId, [due('12. 5.', 1, '1. 자료를 12. 5.까지 제출')]);
    await t.put(0, '새');
    t.session.select(0);
    expect(await t.session.go()).toBe(true);
    expect(t.carets).toEqual([at(1, 0)]);
    await t.session.open(t.docId);
    expect(t.session.rows[0]).toMatchObject({ kind: 'due', asks: [{ what: '자료 내기' }] });
  });

  test('문서가 그대로면 적힌 기한으로, 바뀌었으면 근거 글의 처음으로 간다. 날짜만으로는 찾지 않는다', async () => {
    const paras = ['1. 자료를 12. 5.까지 제출', '2. 신청 기간: 12. 7. ~ 12. 9.', '3. 학급에 안내', '문의 010-1234-5678'];
    const picked = { ...due('12. 5.', 0, ''), start: at(0, 7), end: at(0, 13) };
    const t = await answered({ asks: [ask('자료 내기', { due: picked, quote: quote(paras[0], 0) })] });
    t.session.select(rowOf(t, '자료 내기'));
    expect(t.session.go()).toBe(true);
    expect(t.carets).toEqual([at(0, 7)]);
    // 근거 앞에 같은 날짜가 더 가까이 생겨도 근거로 간다.
    await t.put(0, '12. 5. 자로 ');
    await t.session.open(t.docId);
    t.session.select(rowOf(t, '자료 내기'));
    expect(await t.session.go()).toBe(true);
    expect(t.carets.at(-1)).toEqual(at(0, 10));
    // 근거 글이 지워졌으면 같은 날짜가 남아 있어도 찾을 수 없다고 한다.
    await t.edit({ kind: 'DeleteRange', from: at(0, 10), to: at(0, 14) });
    await t.session.open(t.docId);
    t.session.select(rowOf(t, '자료 내기'));
    expect([await t.session.go(), t.said, t.carets.length]).toEqual([false, [BRIEF_TEXT.lost], 2]);
    await vi.waitFor(() => expect(t.session.rects).toEqual([]));
  });

  test('줄 나눔과 탭이 든 근거 글도 고친 뒤에 찾아간다', async () => {
    for (const text of ['가정통신문을\n학급에 안내', '\n가정통신문을\n학급에 안내', '가정통신문을\t학급에\t안내', '가정통신문을\r\n학급에 안내']) {
      const t = setup([], 0, ['안내', `3. ${text}`]);
      t.backend.setBrief(t.docId, { asks: [ask('안내하기', { due: { ...due('학급', 1, ''), start: at(1, 10), end: at(1, 12) }, quote: quote(text, 1, 3) })] });
      await t.session.open(t.docId);
      await t.session.ask(t.docId);
      await t.ai.send();
      t.session.docChanged(t.docId, (t.work.revision = (await t.backend.docEdit(t.docId, [{ kind: 'InsertText', at: at(1, 0), text: '새 ' }]))!.revision));
      t.session.select(0);
      expect([text, await t.session.go(), t.said]).toEqual([text, true, []]);
      expect(t.carets).toEqual([at(1, text.startsWith('\n') ? 6 : 5)]);
    }
  });

  test('지운 글이면 알리고 남는다', async () => {
    const t = await answered();
    await t.edit({ kind: 'DeleteRange', from: at(2, 0), to: at(2, 9) });
    t.session.select(rowOf(t, '알리기'));
    expect(await t.session.go()).toBe(false);
    expect([t.said, t.carets, t.session.shown !== null]).toEqual([[BRIEF_TEXT.lost], [], true]);
  });

  test('근거를 찾지 못한 할 일은 자리로 가지 않는다', async () => {
    const t = await answered({ asks: [ask('결과 내기', { grounded: false })] });
    t.session.select(rowOf(t, '결과 내기'));
    expect([t.session.go(), t.said, t.carets, t.session.rects]).toEqual([false, [BRIEF_TEXT.ungrounded], [], []]);
  });

  test('다른 줄을 보고 있을 때 온 답은 그 줄에 남고 종이를 옮기지 않는다', async () => {
    const t = await letter();
    await t.press();
    const going = t.ai.send();
    t.session.select(1);
    await vi.waitFor(() => expect(t.session.rects).toHaveLength(1));
    const was = t.revealed.length;
    await going;
    await vi.waitFor(() => expect(t.session.rects).toHaveLength(1));
    expect([t.session.at, t.session.current?.text, t.revealed.length]).toEqual([1, '12. 7. ~ 12. 9.', was]);
  });
});

test('살피지 않았다는 말은 본문과 표 밖의 글을 말한다', () => {
  expect(BRIEF_TEXT.unseen).toBe('본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등)은 살피지 않았습니다.');
});

test('`/공문`은 막대의 기능 명령이고 목록 줄은 늘 켜져 있다', () => {
  expect(parseCommand('/공문')).toEqual({ kind: 'brief', arg: '' });
  expect(briefItem()).toEqual({ id: 'brief', name: '공문', hint: BRIEF_TEXT.commandHint });
});
