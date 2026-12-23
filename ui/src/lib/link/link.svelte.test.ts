import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import FeatureLayer from '../features/FeatureLayer.svelte';
import { LinkSession } from './linkSession.svelte';
import { LINK_TEXT } from './linkText';

let dead: (() => void)[] = [];
afterEach(() => {
  dead.forEach((f) => f());
  dead = [];
});

function setup(openUrl: (url: string) => Promise<void> = async () => {}) {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', ['글']);
  backend.setLink(docId, 0, 10, 50, { address: 'https://예시.한국', url: 'https://%EC%98%88.kr' });
  backend.setLink(docId, 0, 60, 90, { address: 'C:\\자료\\a.exe', url: null });
  backend.setLink(docId, 0, 100, 150, { address: 'mailto:a@example.com', url: 'mailto:a@example.com' });
  const said: string[] = [];
  const opened = vi.fn(openUrl);
  const session = new LinkSession(backend, opened, (m) => said.push(m));
  const target = document.body.appendChild(document.createElement('div'));
  const back = vi.fn();
  const layer = mount(FeatureLayer, { target, props: { link: session, activeDocId: docId, onfocusreturn: back } });
  dead.push(() => {
    void unmount(layer);
    target.remove();
  });
  const ask = async (x: number) => {
    await session.ask(docId, 0, x, 5);
    flushSync();
    await tick();
  };
  const card = () => target.querySelector('[data-testid="link-card"]');
  const buttons = () => [...(card()?.querySelectorAll('button') ?? [])].map((b) => b.textContent?.trim());
  return { session, said, opened, target, back, ask, card, buttons };
}

describe('링크 열기', () => {
  test('주소를 보이고 물은 뒤에만, 핵심부가 가려 준 주소로 연다', async () => {
    const t = setup();
    await t.ask(20);
    expect(t.card()?.textContent).toContain('https://예시.한국');
    expect(t.card()?.textContent).toContain(LINK_TEXT.web);
    expect(t.opened).not.toHaveBeenCalled();
    expect(document.activeElement?.textContent).toContain(LINK_TEXT.open);
    (document.activeElement as HTMLButtonElement).click();
    flushSync();
    expect(t.opened.mock.calls).toEqual([['https://%EC%98%88.kr']]);
    expect([t.card(), t.back.mock.calls.length]).toEqual([null, 1]);
  });

  test('웹과 메일이 아닌 주소는 보이기만 한다', async () => {
    const t = setup();
    await t.ask(70);
    expect(t.card()?.textContent).toContain('C:\\자료\\a.exe');
    expect(t.card()?.textContent).toContain(LINK_TEXT.why);
    expect(t.buttons()).toEqual([expect.stringContaining(LINK_TEXT.cancel)]);
    await t.session.open();
    expect(t.opened).not.toHaveBeenCalled();
    await t.ask(120);
    expect(t.card()?.textContent).toContain(LINK_TEXT.mail);
  });

  test('링크가 없는 자리를 누르면 아무것도 뜨지 않고, 떠 있던 카드는 거둔다', async () => {
    const t = setup();
    await t.ask(5);
    expect(t.card()).toBeNull();
    await t.ask(20);
    expect(t.card()).not.toBeNull();
    await t.ask(5);
    expect(t.card()).toBeNull();
  });

  test('Esc는 열지 않고 닫고, 누르고 있는 Enter로는 열지 않는다. 열지 못하면 알린다', async () => {
    const t = setup(async () => {
      throw new Error('x');
    });
    await t.ask(20);
    const held = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
    document.activeElement!.dispatchEvent(held);
    expect(held.defaultPrevented).toBe(true);
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    flushSync();
    expect([t.card(), t.opened.mock.calls.length, t.back.mock.calls.length]).toEqual([null, 0, 1]);
    await t.ask(20);
    await t.session.open();
    expect(t.said).toEqual([LINK_TEXT.failed]);
  });
});
