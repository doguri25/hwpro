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
  backend.setLink(docId, 0, 10, 50, { address: 'https://예시.한국/길', url: 'https://%EC%98%88.kr', host: '예시.한국', odd: false });
  backend.setLink(docId, 0, 60, 90, { address: 'C:\\자료\\a.exe', url: null, host: null, odd: false });
  backend.setLink(docId, 0, 100, 150, { address: 'mailto:a@example.com', url: 'mailto:a@example.com', host: null, odd: false });
  backend.setLink(docId, 0, 160, 190, { address: 'https://example.com⁄a.example.net/', url: null, host: null, odd: true });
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
  const rows = () => [...(card()?.querySelectorAll('.row') ?? [])].map((r) => [...r.children].map((c) => c.textContent));
  const buttons = () => [...(card()?.querySelectorAll('button') ?? [])].map((b) => b.textContent?.trim());
  return { session, said, opened, target, back, ask, card, rows, buttons };
}

describe('링크 열기', () => {
  test('주소를 보이고 물은 뒤에만, 핵심부가 가려 준 주소로 연다', async () => {
    const t = setup();
    await t.ask(20);
    expect(t.rows()).toEqual([[LINK_TEXT.host, '예시.한국'], [LINK_TEXT.address, 'https://예시.한국/길']]);
    // 긴 주소는 주소 칸만 굴린다(자판으로도).
    expect([...t.card()!.querySelectorAll('dd')].map((d) => [d.classList.contains('long'), d.tabIndex])).toEqual([[false, -1], [true, 0]]);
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
    expect(t.rows()).toEqual([[LINK_TEXT.address, 'mailto:a@example.com']]);
  });

  test('가는 곳을 헷갈리게 적은 웹 주소는 까닭을 달리 말하고 열지 않는다', async () => {
    const t = setup();
    await t.ask(170);
    expect(t.card()?.textContent).toContain(LINK_TEXT.odd);
    expect(t.card()?.textContent).not.toContain(LINK_TEXT.why);
    expect(t.buttons()).toEqual([expect.stringContaining(LINK_TEXT.cancel)]);
    await t.session.open();
    expect(t.opened).not.toHaveBeenCalled();
  });

  test('책갈피로 가는 링크는 묻지 않고 그 자리로 간다. 문서에 없는 책갈피면 까닭을 보인다', async () => {
    const backend = new FakeBackend();
    const { docId } = backend.addEditable('a.hwp', ['글']);
    const to = { section: 0, para: 0, offset: 1, cell: [] };
    backend.setLink(docId, 0, 10, 50, { address: '#둘째 장', url: null, host: null, odd: false, to });
    const [room, go] = [vi.fn(() => true), vi.fn()];
    const session = new LinkSession(backend, async () => {}, () => {}, room, go);
    await session.ask(docId, 0, 20, 5);
    expect([go.mock.calls, room.mock.calls.length, session.shown]).toEqual([[[docId, to]], 0, null]);
    const t = setup();
    t.session.shown = { docId, address: '#없는 곳', url: null, host: null, odd: false };
    flushSync();
    expect(t.card()?.textContent).toContain(LINK_TEXT.gone);
    expect(t.card()?.textContent).toContain(LINK_TEXT.goneWhy);
    expect(t.card()?.textContent).not.toContain(LINK_TEXT.why);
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

  // [초점을 둔 곳, 꾸밈, 여는가]
  test.each<[string, KeyboardEventInit, boolean]>([
    ['dd.long', {}, true],
    ['section', {}, true],
    ['section', { repeat: true }, false],
    ['section', { shiftKey: true }, false],
    ['section', { isComposing: true }, false],
    // 단추 위의 Enter는 그 단추의 것이다(여기서는 누름으로 바꾸지 않는다).
    ['button:last-of-type', {}, false],
  ])('카드의 %s에서 친 Enter %o: 적힌 대로 한 번 연다 %s', async (css, init, opens) => {
    const t = setup();
    await t.ask(20);
    const el = t.target.querySelector<HTMLElement>(`[data-testid="link-card"] ${css}, ${css}[data-testid="link-card"]`)!;
    el.focus();
    expect(document.activeElement).toBe(el);
    el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, ...init }));
    flushSync();
    expect([t.opened.mock.calls.length, !!t.card(), t.back.mock.calls.length]).toEqual(opens ? [1, false, 1] : [0, true, 0]);
  });

  test('열 수 없는 주소에서는 Enter가 아무것도 열지 않는다', async () => {
    const t = setup();
    await t.ask(70);
    t.target.querySelector<HTMLElement>('dd.long')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    flushSync();
    expect([t.opened.mock.calls.length, !!t.card()]).toEqual([0, true]);
  });

  test('카드가 뜰 자리가 없으면 띄우지 않는다. 링크가 없는 자리에서는 묻지도 않는다', async () => {
    const backend = new FakeBackend();
    const { docId } = backend.addEditable('a.hwp', ['글']);
    backend.setLink(docId, 0, 10, 50, { address: 'https://a.example', url: 'https://a.example/', host: 'a.example', odd: false });
    const room = vi.fn(() => false);
    const session = new LinkSession(backend, async () => {}, () => {}, room);
    await session.ask(docId, 0, 5, 5);
    expect(room).not.toHaveBeenCalled();
    await session.ask(docId, 0, 20, 5);
    expect([room.mock.calls.length, session.shown]).toEqual([1, null]);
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
