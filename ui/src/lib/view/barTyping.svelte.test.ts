// 막대에서 낸 명령이 끝나기 전에 이어 친 글: 명령 뒤에 서서 종이에 들어간다. 하지 못한 명령은 막대에 되돌아온다. 앱 전체로 본다(느린 가짜 뒷단).
import { beforeEach, expect, test, vi } from 'vitest';
import { flushSync, tick } from 'svelte';
import { key, tabApps, type } from './tabFixture';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));

beforeEach(() => localStorage.clear());

const { setup } = tabApps();
type App = Awaited<ReturnType<typeof setup>>;
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const SLOW = { edit: 60, ask: 5 };

function put(text: string): void {
  bar().dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}
async function say(s: App, text: string): Promise<void> {
  bar().focus();
  put(text);
  await s.calm();
}
/** 초점이 있는 곳에 한 글자씩 친다. */
async function typeOn(s: App, text: string): Promise<void> {
  for (const ch of text) {
    // 브라우저는 글쇠 사이마다 밀린 작은 일을 한다.
    await tick();
    await tick();
    key(document.activeElement as HTMLElement, ch);
    if (document.activeElement === bar()) put(bar().value + ch);
    else type(document.activeElement as HTMLElement, ch);
    await s.flush(8);
  }
}
const row = () => document.querySelector<HTMLElement>('[role="option"]');

async function open(file: string, paras: string[], para = 0) {
  const s = await setup(SLOW, async (fake) => void fake.addEditable(file, paras));
  const { docId } = (await s.fake.docList()).find((d) => d.name === file)!;
  s.go(file);
  await s.calm();
  s.pressBody(para);
  await s.calm();
  key(s.ta(), 'End');
  await s.calm();
  return { s, docId };
}

test.each([
  ['다.hwpx', '/가운데'], ['다.hwpx', '/크기 20'], ['다.hwpx', '/쪽나누기'], ['다.md', '/제목 2'], ['다.md', '/할일'],
])('%s: %s 뒤에 쉬지 않고 친 글이 종이에 차례대로 들어간다', async (file, command) => {
  for (const how of ['Enter', '누름'] as const) {
    const { s, docId } = await open(file, ['첫 문단', '둘째 문단']);
    await say(s, command);
    if (how === 'Enter') key(bar(), 'Enter');
    else if (row()) row()!.click();
    else continue;
    await typeOn(s, '이어 친 글');
    await s.calm();
    const text = (await s.fake.textOf(docId)).join('\n');
    expect([how, bar().value, text.replace(/^☐ /, '')]).toEqual([how, '', command === '/쪽나누기' ? '첫 문단\n이어 친 글\n둘째 문단' : '첫 문단이어 친 글\n둘째 문단']);
    await s.close();
  }
});

test('표 명령 뒤에 친 글도 그 뒤에 선다', async () => {
  const s = await setup(SLOW);
  s.pressCell(1, 1);
  await s.calm();
  await say(s, '/칸 가운데');
  key(bar(), 'Enter');
  await typeOn(s, '이어');
  await s.calm();
  expect([bar().value, s.texts()[1][1].includes('이어')]).toEqual(['', true]);
  await say(s, '/줄아래');
  key(bar(), 'Enter');
  await typeOn(s, '새줄');
  await s.calm();
  expect([bar().value, s.texts()[2].includes('새줄')]).toEqual(['', true]);
});

test('하지 못한 명령은 막대에 되돌아오고 초점도 막대에 있다. 그사이 글을 쳤으면 종이에 둔다', async () => {
  const { s, docId } = await open('다.hwpx', ['첫 문단', '둘째 문단']);
  for (const command of ['/줄아래', '/크기 20만']) {
    await say(s, command);
    key(bar(), 'Enter');
    await s.calm();
    expect([command, bar().value, document.activeElement === bar(), s.notice() !== '']).toEqual([command, command, true, true]);
  }
  expect(await s.fake.textOf(docId)).toEqual(['첫 문단', '둘째 문단']);
  await say(s, '/줄아래');
  key(bar(), 'Enter');
  await typeOn(s, '이어');
  await s.calm();
  expect([await s.fake.textOf(docId), bar().value, document.activeElement === bar()]).toEqual([['첫 문단이어', '둘째 문단'], '/줄아래', false]);
});
