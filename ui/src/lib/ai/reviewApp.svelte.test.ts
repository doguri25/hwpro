// 긴 문서의 맞춤법 검토를 이어 보는 길을 앱 전체로 본다(가짜 뒷단): 알림에 적힌 `/맞춤법 이어서`를 치고 Enter를 누르거나 목록의 줄을 누르면 남은
// 곳이 보내는 내용 카드에 뜬다. 기다리는 채 다른 문서로 가면 어느 문서를 살피는지 알림에 나온다.
import { beforeEach, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { key, tabApps } from '../view/tabFixture';
import { aiClock } from './aiClock';
import { AI_TEXT } from './aiText';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pass = aiClock();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const parts = () => [...document.querySelectorAll('[data-testid="send-part"]')].map((e) => e.textContent!.trim());

beforeEach(() => localStorage.clear());

function hands(s: Awaited<ReturnType<typeof setup>>) {
  const put = async (text: string) => {
    bar().focus();
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    await s.calm();
  };
  const drawn = async () => {
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    await s.calm();
    pass();
  };
  return { put, drawn };
}

test.each(['Enter', '누름'])('/맞춤법 이어서: %s', async (how) => {
  const s = await setup({ edit: 0, ask: 0 });
  const { docId } = s.fake.addEditable('긴글.hwp', ['첫 문단입니다.', '둘째 문단입니다.', '셋째 문단입니다.']);
  s.fake.reviewMost = 2;
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  const { put, drawn } = hands(s);
  await put('/맞춤법');
  key(bar(), 'Enter');
  await s.calm();
  await drawn();
  expect(parts()).toEqual(['첫 문단입니다.', '둘째 문단입니다.']);
  key(bar(), 'Enter');
  await s.calm();
  await put('/맞춤법 이어서');
  if (how === 'Enter') key(bar(), 'Enter');
  else [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')].find((o) => o.textContent!.includes('이어서'))!.click();
  await s.calm();
  await drawn();
  expect(parts()).toEqual(['셋째 문단입니다.']);
  expect(bar().value).toBe('');
});

test('검토를 기다리는 채 다른 탭으로 가면 알림에 살피는 문서의 이름이 붙고, 돌아오면 뗀다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  const { docId } = s.fake.addEditable('긴글.hwp', ['첫 문단입니다. 몇일', '둘째 문단입니다.']);
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  const { put, drawn } = hands(s);
  let come!: () => void;
  const gate = new Promise<void>((r) => (come = r));
  const real = s.fake.aiSuggest.bind(s.fake);
  s.fake.aiSuggest = async (...a) => real(...a).then((r) => gate.then(() => r));
  await put('/맞춤법');
  key(bar(), 'Enter');
  await s.calm();
  await drawn();
  key(bar(), 'Enter');
  await s.calm();
  expect(s.notice()).toBe(AI_TEXT.reviewing);
  await s.go('나.hwp');
  await s.calm();
  expect(s.notice()).toBe(`긴글.hwp: ${AI_TEXT.reviewing}`);
  await s.go('긴글.hwp');
  await s.calm();
  expect(s.notice()).toBe(AI_TEXT.reviewing);
  come();
  await s.calm();
});
