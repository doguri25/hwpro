// 마크다운 원문 보기(`/원문`)를 앱 전체를 띄워 본다. 읽기만 하고, 펼친 채 종이에서 계속 고친다.
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { isDocSource } from '../protocol';
import { key, tabApps } from '../view/tabFixture';
import { SOURCE_TEXT } from './sourceText';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const card = () => document.querySelector<HTMLElement>('[data-testid="source-card"]');
const list = () => card()!.querySelector<HTMLElement>('ol')!;
const rows = () => [...card()!.querySelectorAll<HTMLElement>('li .line')].map((e) => e.textContent);
const marked = (cls: string) => [...card()!.querySelectorAll<HTMLElement>(`li.${cls} .line`)].map((e) => e.textContent);

beforeEach(() => localStorage.clear());

async function open(name = '글.md', paras = ['첫째', '둘째', '셋째']) {
  const s = await setup({ edit: 2, ask: 1 });
  const { docId } = s.fake.addEditable(name, paras);
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  const command = async (text: string) => {
    bar().focus();
    bar().value = text;
    bar().dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    key(bar(), 'Enter');
    await s.calm();
  };
  return { ...s, docId, command };
}

describe('원문 보기', () => {
  test('기호가 보이는 글이 펼쳐지고, 고친 줄을 짚고, Esc로 닫힌다. 문서는 그대로다', async () => {
    const s = await open();
    s.fake.setSource(s.docId, [1]);
    const was = [s.fake.textOf(s.docId), await s.fake.docStatus(s.docId)];
    expect(isDocSource(await s.fake.docSource(s.docId))).toBe(true);
    await s.command('/원문');
    expect(rows()).toEqual(['첫째', '', '둘째', '', '셋째']);
    expect(marked('changed')).toEqual(['둘째']);
    expect(document.activeElement).toBe(list());
    key(list(), 'Escape');
    await s.calm();
    expect(card()).toBeNull();
    expect([s.fake.textOf(s.docId), await s.fake.docStatus(s.docId)]).toEqual(was);
  });

  test('줄에서 Enter를 치면 종이의 그 문단으로 가고 패널은 남는다', async () => {
    const s = await open();
    await s.command('/원문');
    key(list(), 'End');
    key(list(), 'Enter');
    await s.calm();
    expect(card()).not.toBeNull();
    expect(document.activeElement).not.toBe(list());
    expect(marked('here')).toEqual(['셋째']);
    // 빈 줄은 그 뒤 문단으로 간다.
    list().focus();
    key(list(), 'Home');
    key(list(), 'ArrowDown');
    key(list(), 'Enter');
    await s.calm();
    expect(marked('here')).toEqual(['둘째']);
  });

  test('한글 문서에서는 줄이 없고, 적으면 까닭을 말한다', async () => {
    const s = await open('글.hwpx');
    await s.command('/원문');
    expect(card()).toBeNull();
    expect(document.body.textContent).toContain(SOURCE_TEXT.notMd);
    expect(s.fake.calls.some((c) => c.name === 'doc_source')).toBe(false);
  });
});
