import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import type { EditCmd, TextPos } from '../protocol';
import AiCard from './AiCard.svelte';
import AiEdits from './AiEdits.svelte';
import { AiSession, READ_MS, type AiEditor } from './aiSession.svelte';
import { AI_TEXT } from './aiText';
import { FocusTrail } from './cardFocus';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const places: PagePlace[] = [{ page: 0, left: 0, top: 0, scale: 1, width: 794, height: 1123 }];
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

/** 시험의 시계. `settle`이 카드를 그리게 하고 읽을 만큼 보낸다. */
let clock = 0;

async function settle(read = READ_MS): Promise<void> {
  for (let i = 0; i < 8; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
  await new Promise((r) => requestAnimationFrame(r));
  clock += read;
}

/** 문단마다 한 곳씩인 제안을 띄운 카드와 종이 위 표시. `before`는 카드가 뜨기 전에 할 일(막대에 치는 중 따위). */
async function card(paras = ['가 하나', '나 하나', '다 하나'], before?: (bar: HTMLInputElement, editor: { composing: string }) => void, { dropped = 0, more = 0, whole = false } = {}) {
  const backend = new FakeBackend();
  const docId = backend.addEditable('a.hwp', paras).docId;
  const said: string[] = [];
  const editor = {
    revision: 0,
    composing: '',
    async tryBatch(cmds: EditCmd[]) {
      const result = await backend.docEdit(docId, cmds);
      editor.revision = result.revision;
      return { result, error: null };
    },
  } satisfies AiEditor;
  const suggest = backend.aiSuggest.bind(backend);
  backend.aiSuggest = async (...a) => {
    const r = await suggest(...a);
    // `whole`: 글을 통째로 갈음하는 제안.
    const changes = whole ? r.changes.map((c) => ({ ...c, edits: [{ start: c.start, end: c.end, text: `새 ${c.replace}`, expect: c.find }] })) : r.changes;
    return { ...r, changes, dropped, more };
  };
  const ai = new AiSession(backend, (t) => void said.push(t), { now: () => clock });
  const bar = document.createElement('input');
  bar.dataset.rest = '';
  const target = document.createElement('div');
  document.body.append(bar, target);
  const trail = new FocusTrail();
  cleanup.push(trail.listen());
  before?.(bar, editor);
  const last = paras.length - 1;
  await ai.send('고쳐', { docId, range: () => ({ from: at(0, 0), to: at(last, [...paras[last]].length) }), editor });
  const onaccept = vi.fn(() => void ai.accept());
  const onclose = vi.fn(() => ai.dismiss());
  const comp: { call(): void } = mount(AiCard, { target, props: { session: ai, trail, onaccept, onclose, onpaper: () => {} } });
  const marks = mount(AiEdits, { target, props: { places, session: ai } });
  cleanup.push(() => void unmount(comp), () => void unmount(marks));
  await settle();
  const key = async (k: string, init: KeyboardEventInit = {}, read = READ_MS) => {
    const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
    const el = document.activeElement ?? target;
    el.dispatchEvent(e);
    // 단추 위의 Enter는 브라우저가 누름으로 바꾼다(jsdom은 하지 않는다).
    if (k === 'Enter' && !e.defaultPrevented && el instanceof HTMLButtonElement) el.click();
    await settle(read);
    return e;
  };
  const buttons = () => [...target.querySelectorAll('button')].map((b) => [...b.querySelectorAll('span')].map((x) => x.textContent).join(' '));
  const title = () => [target.querySelector('.label')?.textContent, target.querySelector('h2')?.textContent].join(': ');
  const text = async () => backend.textOf(docId).join('\n');
  return { ai, bar, target, call: () => comp.call(), onaccept, onclose, key, buttons, title, text, said, mark: () => [...target.querySelectorAll<HTMLElement>('[data-testid="ai-mark"]')] };
}

describe('AiCard', () => {
  test('한 곳이면 전과 같다: 반영과 취소뿐이고 글쇠 안내가 없다', async () => {
    const c = await card(['가 하나']);
    expect(c.title()).toBe('AI 제안: 이렇게 고칠까요?');
    expect(c.buttons()).toEqual(['반영 Enter', '취소 Esc']);
    expect(c.target.textContent).not.toContain('Delete');
    expect(c.target.querySelector('del')).toBeNull();
    expect(c.target.querySelector('ins')?.textContent).toBe(' (고침)');
    expect(document.activeElement?.className).toContain('ok');
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)');
    expect(c.ai.shown).toBeNull();
  });

  test('여러 곳이면 한 곳씩 보이고, 다 보기 전의 Enter는 다음 곳으로 간다', async () => {
    const c = await card(undefined, undefined, { dropped: 2, more: 30 });
    expect(c.title()).toBe('AI 제안 1 / 3: 3곳을 이렇게 고칠까요?');
    expect(c.buttons()).toEqual(['다음 Enter', '취소 Esc']);
    expect(c.target.textContent).toContain(AI_TEXT.keys(false));
    expect(c.target.textContent).toContain('문서에 넣을 수 없는 제안 2곳은 버렸습니다. 한 번에 50곳까지만 보입니다. 아직 30곳이 더 있으니, 반영한 뒤');
    expect(c.target.querySelectorAll('dd')).toHaveLength(2);
    expect(c.target.querySelector('dd')?.textContent).toBe('가 하나');
    await c.key('Enter');
    expect(c.title()).toContain('2 / 3');
    await c.key('ArrowRight');
    expect(c.buttons()[0]).toBe('반영 Enter');
    expect(document.activeElement?.className).toContain('ok');
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)\n나 하나 (고침)\n다 하나 (고침)');
  });

  test('빠르게 이어 친 Enter는 읽지 못한 곳을 반영하지 않는다', async () => {
    const c = await card(['가 하나', '나 하나']);
    await c.key('Enter', {}, READ_MS - 1);
    expect(c.title()).toContain('2 / 2');
    expect(c.buttons()[0]).toBe('반영 Enter');
    await c.key('Enter');
    expect(c.ai.shown).not.toBeNull();
    expect(await c.text()).toBe('가 하나\n나 하나');
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)\n나 하나 (고침)');
  });

  test('막대에서 부르면 카드로 초점이 오고, 그때부터 읽는 시간을 잰다', async () => {
    const c = await card(['가 하나'], (bar) => {
      bar.value = '다음에 부탁할 말';
      bar.focus();
    });
    expect(document.activeElement).toBe(c.bar);
    c.call();
    expect(document.activeElement?.className).toContain('ok');
    (document.activeElement as HTMLButtonElement).click();
    await settle();
    expect(await c.text()).toBe('가 하나');
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)');
    expect(c.bar.value).toBe('다음에 부탁할 말');
  });

  test('Delete는 이 곳을 빼고 다시 넣는다(맥의 delete 글쇠도)', async () => {
    const c = await card();
    await c.key('ArrowLeft');
    expect((await c.key('Delete')).defaultPrevented).toBe(true);
    expect(c.title()).toBe('AI 제안 3 / 3: 2곳을 이렇게 고칠까요?');
    expect(c.target.textContent).toContain(AI_TEXT.skipped);
    expect(c.target.textContent).toContain(AI_TEXT.keys(true));
    // 누르고 있으면 넣었다 뺐다 하지 않는다.
    await c.key('Delete', { repeat: true });
    expect(c.ai.left).toBe(2);
    await c.key('Backspace');
    expect(c.ai.left).toBe(3);
    for (const k of ['Delete', 'ArrowLeft', 'Delete', 'ArrowLeft', 'Delete']) await c.key(k);
    expect(c.title()).toBe('AI 제안 1 / 3: 반영할 곳이 없습니다.');
    await c.key('Enter');
    expect(c.said.at(-1)).toBe(AI_TEXT.empty);
    expect(await c.text()).toBe('가 하나\n나 하나\n다 하나');
    expect((await c.key('Escape')).defaultPrevented).toBe(true);
    expect(c.onclose).toHaveBeenCalledTimes(1);
  });

  test('누르고 있는 Enter와 조합을 끝맺는 Enter는 반영하지 않는다', async () => {
    const c = await card(['가 하나']);
    for (const init of [{ repeat: true }, { isComposing: true }, { keyCode: 229 }]) {
      expect((await c.key('Enter', init)).defaultPrevented, JSON.stringify(init)).toBe(true);
    }
    expect(c.onaccept).not.toHaveBeenCalled();
    expect(await c.text()).toBe('가 하나');
  });

  test('카드의 글이나 빈 곳을 눌러도 적힌 글쇠가 듣는다', async () => {
    const c = await card(['가 하나'.repeat(20), '나 하나'.repeat(20)], undefined, { whole: true });
    const caps = () => [...c.target.querySelectorAll('.keycap, .hint')].every((e) => !e.classList.contains('off'));
    /** 누른 자리가 초점을 받는다: 긴 글은 그 줄, 나머지는 카드. */
    const press = async (css: string) => {
      const el = c.target.querySelector<HTMLElement>(css)!;
      el.focus();
      await settle();
      expect([document.activeElement, caps()]).toEqual([el, true]);
    };
    await press('section');
    await c.key('Enter', { repeat: true });
    expect(c.title()).toContain('1 / 2');
    await c.key('Enter');
    expect([c.title(), c.buttons()[0]]).toEqual([expect.stringContaining('2 / 2'), '반영 Enter']);
    for (const css of ['dd.long', 'section']) {
      for (const [k, title] of [['ArrowRight', '1 / 2'], ['ArrowLeft', '2 / 2'], ['Delete', '1곳을'], ['Delete', '2곳을']]) {
        await press(css);
        await c.key(k);
        expect(c.title(), `${css} ${k}`).toContain(title);
      }
    }
    // 막 그린 곳에서는 여기서도 듣지 않는다.
    await press('dd.long');
    c.ai.drawn();
    await c.key('Enter');
    expect(await c.text()).not.toContain('고침');
    await c.key('Enter');
    expect(await c.text()).toMatch(/^새 .*고침\)\n새 .*고침\)$/);
    // 취소에 초점이 있으면 Enter는 취소다.
    const d = await card(['가 하나']);
    d.target.querySelectorAll<HTMLElement>('button')[1].focus();
    await d.key('Enter');
    expect([d.onclose.mock.calls.length, d.onaccept.mock.calls.length]).toEqual([1, 0]);
  });

  test('Space는 글자다. Tab으로 스스로 간 단추에서만 그 단추를 누른다', async () => {
    const c = await card(['가 하나', '나 하나'], (bar) => bar.focus());
    const ok = () => c.target.querySelector<HTMLElement>('button.ok')!;
    const no = () => c.target.querySelectorAll<HTMLElement>('button')[1];
    /** Tab으로 옮긴다(jsdom은 옮기지 않는다). */
    const tab = async (to: HTMLElement) => {
      await c.key('Tab');
      to.focus();
    };
    const native = async (k: string) => {
      const at = document.activeElement;
      const e = await c.key(k);
      return !e.defaultPrevented && document.activeElement === at;
    };
    expect(document.activeElement).toBe(ok());
    expect(await native(' ')).toBe(false);
    expect(document.activeElement).toBe(c.bar);
    // Tab 다음에 카드가 스스로 가져온 초점도 Tab으로 간 것이 아니다.
    await c.key('Tab');
    c.call();
    expect(await native(' ')).toBe(false);
    c.call();
    await tab(no());
    expect(await native(' ')).toBe(true);
    await tab(ok());
    expect(await native(' ')).toBe(true);
    // 다음 곳으로 가도 그대로다.
    c.ai.next();
    await settle();
    expect(document.activeElement).toBe(ok());
    expect(await native(' ')).toBe(true);
    // 글자는 그래도 글을 치던 곳으로 간다.
    expect(await native('가')).toBe(false);
    expect(document.activeElement).toBe(c.bar);
  });

  test('글을 치는 중이면 초점을 빼앗지 않는다', async () => {
    const typing = await card(undefined, (bar) => {
      bar.value = '기다리며 적은 말';
      bar.focus();
    });
    expect(document.activeElement).toBe(typing.bar);
    typing.ai.next();
    await settle();
    expect(document.activeElement).toBe(typing.bar);
    // 비운 막대에 초점만 있으면 카드로 온다.
    const idle = await card(undefined, (bar) => bar.focus());
    expect(document.activeElement?.className).toContain('ok');
    expect(idle.target.contains(document.activeElement)).toBe(true);
    // 종이에서 한글을 조합하고 있다.
    const ime = await card(undefined, (bar, editor) => {
      bar.focus();
      editor.composing = '하';
    });
    expect(document.activeElement).toBe(ime.bar);
    // 다른 카드나 도구의 단추에 있다: 그 단추를 누르려던 Enter를 카드가 받지 않는다. 글쇠 표시도 감춘다.
    const busy = await card(undefined, (bar) => {
      delete bar.dataset.rest;
      bar.focus();
    });
    expect(document.activeElement).toBe(busy.bar);
    const caps = () => [...busy.target.querySelectorAll('.keycap')].map((e) => e.classList.contains('off'));
    expect(caps()).toEqual([true, true]);
    busy.call();
    flushSync();
    expect(caps()).toEqual([false, false]);
  });
});

describe('AiEdits', () => {
  test('바뀔 글자에 줄을 긋고 지금 곳에만 딱지를 붙인다. 누르면 빼고 넣는다', async () => {
    const c = await card();
    expect(c.mark()).toHaveLength(3);
    expect(c.target.querySelector('.ai-layer')?.getAttribute('aria-hidden')).toBe('true');
    const chip = () => [...c.target.querySelectorAll('.ai-new')].map((x) => x.textContent);
    expect(chip()).toEqual(['(고침)']);
    // 끝에 붙이기만 하는 곳이라 지우는 글자가 없다: 줄 대신 넣을 자리를 보인다.
    expect(c.target.querySelectorAll('.ai-strike')).toHaveLength(0);
    expect(c.target.querySelectorAll('.ai-caret')).toHaveLength(3);
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    c.mark()[2].dispatchEvent(down);
    expect(down.defaultPrevented, '카드의 초점이 빠지지 않는다').toBe(true);
    c.mark()[2].click();
    await settle();
    expect(c.ai.out.has(2)).toBe(true);
    expect(c.title()).toBe('AI 제안 3 / 3: 2곳을 이렇게 고칠까요?');
    expect(c.mark()[2].className).toContain('excluded');
    expect(chip()).toEqual([]);
    expect(c.target.querySelectorAll('.ai-caret')).toHaveLength(2);
    expect(document.activeElement?.className).toContain('ok');
  });
});
