// 메모를 적는 카드와 공문 카드가 함께 떠 있을 때를 앱 전체로 본다(가짜 뒷단): 종이에는 앞에 뜬 카드의 글만 칠하고, 가려진 공문 카드에 온
// 답은 알린다.
import { beforeEach, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { DocDue, DocId, TextPos } from '../protocol';
import { aiClock } from '../ai/aiClock';
import { BRIEF_TEXT } from '../brief/briefText';
import { key, tabApps } from '../view/tabFixture';

vi.setConfig({ testTimeout: 30_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pass = aiClock();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const field = () => document.querySelector<HTMLTextAreaElement>('[data-testid="memo-card"] textarea');
const briefCard = () => document.querySelector<HTMLElement>('[data-testid="brief-card"]');
const boxes = (sel: string) => [...document.querySelectorAll<HTMLElement>(sel)].map((m) => [m.style.left, m.style.top, m.style.width].join(' '));
const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const PARAS = ['발신 교육지원청', '1. 자료를 12. 5.까지 제출', '2. 학급에 안내', '예산 삼억 기한 내일', '끝 문단'];
const DUE: DocDue = { start: at(1, 7), end: at(1, 13), text: '12. 5.', label: PARAS[1], span: false, sure: true };

beforeEach(() => localStorage.clear());

async function open() {
  let docId = '' as DocId;
  const s = await setup({ edit: 0, ask: 0 }, async (fake) => {
    docId = fake.addEditable('다.hwpx', PARAS).docId;
    fake.setDues(docId, [DUE], 0);
    fake.setBrief(docId, { asks: [{ what: '자료 내기', due: DUE, ruled: true, grounded: true }] });
  });
  s.go('다.hwpx');
  await s.calm();
  /** 넷째 문단의 '삼억'을 고른다. */
  const pick = async () => {
    s.pressBody(3);
    await s.calm();
    s.ta().focus();
    for (let i = 0; i < 3; i++) key(s.ta(), 'ArrowRight');
    for (let i = 0; i < 2; i++) key(s.ta(), 'ArrowRight', { shiftKey: true });
    await s.calm();
  };
  const run = async (text: string) => {
    bar().focus();
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    key(bar(), 'Enter');
    await s.calm();
  };
  const hit = async (k: string) => {
    key(document.activeElement as HTMLElement, k);
    await s.calm();
  };
  return { ...s, docId, pick, run, hit };
}

test('메모를 적는 카드가 뜨면 달 글을 칠한다. 뒤에 공문 카드가 있어도 그 기한을 칠하지 않는다', async () => {
  const s = await open();
  await s.pick();
  const picked = boxes('.overlay .sel');
  expect(picked).toHaveLength(1);
  await s.run('/공문');
  const due = boxes('.canvas .ai-mark');
  expect(due).toHaveLength(1);
  await s.pick();
  await s.run('/메모');
  expect([!!field(), !!briefCard()]).toEqual([true, false]);
  expect(boxes('.canvas .ai-mark')).toEqual(picked);
  // 종이의 다른 곳을 눌러 고른 표시가 사라져도 달 글은 남는다.
  s.pressBody(0);
  await s.calm();
  expect([boxes('.overlay .sel'), boxes('.canvas .ai-mark')]).toEqual([[], picked]);
  // 메모 카드를 닫으면 뒤의 공문 카드와 그 기한이 돌아온다.
  field()!.focus();
  await s.hit('Escape');
  expect([!!field(), !!briefCard(), boxes('.canvas .ai-mark')]).toEqual([false, true, due]);
});

test('메모를 적느라 공문 카드가 가려진 동안 온 답은 알린다', async () => {
  const s = await open();
  let answer!: () => void;
  const gate = new Promise<void>((r) => (answer = r));
  const ask = s.fake.aiBrief.bind(s.fake);
  s.fake.aiBrief = async (...a) => (await gate, ask(...a));
  await s.run('/요약');
  await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
  await s.calm();
  pass();
  await s.hit('Enter');
  expect(briefCard()?.textContent).toContain(BRIEF_TEXT.waiting);
  await s.pick();
  await s.run('/메모');
  expect([!!field(), !!briefCard()]).toEqual([true, false]);
  // 가려진 동안의 Esc는 종이에서도 막대에서도 답을 거두지 않는다.
  s.ta().focus();
  await s.hit('Escape');
  bar().focus();
  await s.hit('Escape');
  expect(s.fake.calls.filter((c) => c.name === 'ai_cancel')).toEqual([]);
  expect(bar().closest('.bar')!.getAttribute('aria-busy')).toBe('true');
  answer();
  await s.calm();
  expect(s.notice()).toContain(BRIEF_TEXT.arrived);
  field()!.focus();
  await s.hit('Escape');
  expect(briefCard()?.textContent).toContain('자료 내기');
});

test('공문 카드가 보이는 채 온 답은 따로 알리지 않는다', async () => {
  const s = await open();
  await s.run('/요약');
  await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
  await s.calm();
  pass();
  await s.hit('Enter');
  expect(briefCard()?.textContent).toContain('자료 내기');
  expect(s.notice() ?? '').not.toContain(BRIEF_TEXT.arrived);
});
