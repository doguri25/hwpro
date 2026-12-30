// 모두 보기에는 커서가 보이지 않는다: 막대로 친 모양 명령과 기호는 까닭을 말하고 문서를 고치지 않는다. 앱 전체로 본다(가짜 뒷단).
import { beforeEach, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { FORMAT_TEXT } from '../format/formatText';
import { SYMBOL_GRID_TEXT } from '../symbols/symbols';
import { key, tabApps } from './tabFixture';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));

beforeEach(() => localStorage.clear());

const { setup } = tabApps();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const grid = () => document.querySelector('.scroller[data-view-mode="grid"]') !== null;

test.each([
  ['다.hwpx', ['/가운데', '/줄간격 200', '/굵게', '/크기 20', '/서식 붙이기'], FORMAT_TEXT.grid],
  ['다.md', ['/제목 2', '/글머리표', '/할일', '/굵게'], FORMAT_TEXT.grid],
  ['다.hwpx', ['/기호 가운뎃점'], SYMBOL_GRID_TEXT],
])('%s: 모두 보기에서 %j', async (file, commands, why) => {
  const s = await setup({ edit: 0, ask: 0 }, async (fake) => void fake.addEditable(file, ['첫 문단입니다.', '둘째 문단입니다.']));
  const { docId } = (await s.fake.docList()).find((d) => d.name === file)!;
  s.go(file);
  await s.calm();
  s.pressBody(0);
  await s.calm();
  const say = async (text: string) => {
    bar().focus();
    bar().dispatchEvent(new InputEvent('beforeinput', { bubbles: true, cancelable: true }));
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    await s.calm();
    key(bar(), 'Enter');
    await s.calm();
  };
  await say('/쪽');
  expect(grid()).toBe(true);
  for (const c of commands) {
    await say(c);
    expect([c, s.notice(), bar().value, grid()]).toEqual([c, why, c, true]);
  }
  expect(s.fake.calls.filter((c) => c.name === 'doc_edit')).toEqual([]);
  expect(await s.fake.textOf(docId)).toEqual(['첫 문단입니다.', '둘째 문단입니다.']);
  // 한 쪽 보기로 돌아가면 그대로 된다.
  await say('/쪽 1');
  expect(grid()).toBe(false);
  s.pressBody(0);
  await s.calm();
  await say(commands[0]);
  expect(s.fake.calls.filter((c) => c.name === 'doc_edit')).toHaveLength(1);
});
