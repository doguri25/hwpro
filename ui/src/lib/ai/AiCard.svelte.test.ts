import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { PagePlace } from '../edit/geometry';
import type { EditCmd, TextPos } from '../protocol';
import AiCard from './AiCard.svelte';
import AiEdits from './AiEdits.svelte';
import { AiSession, READ_MS, type AiEditor } from './aiSession.svelte';
import { AI_TEXT } from './aiText';
import type { Cause } from './cardFocus';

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
  await new Promise((r) => setTimeout(r));
  clock += read;
}

/** 문단마다 한 곳씩인 제안을 띄운 카드와 종이 위 표시. 글을 치는 칸은 막대와 종이 둘이고, 글쇠는 거기서 친다. */
async function card(paras = ['가 하나', '나 하나', '다 하나'], { cause = 'came' as Cause, lost = false, dropped = 0, more = 0, whole = false } = {}) {
  const backend = new FakeBackend();
  const docId = backend.addEditable('a.hwp', paras).docId;
  const said: string[] = [];
  const editor = {
    revision: 0,
    composing: '',
    owes: false,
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
  const [bar, paper] = [document.createElement('input'), document.createElement('textarea')];
  const target = document.createElement('div');
  document.body.append(bar, paper, target);
  if (!lost) bar.focus();
  const last = paras.length - 1;
  await ai.send('고쳐', { docId, range: () => ({ from: at(0, 0), to: at(last, [...paras[last]].length) }), editor });
  const onaccept = vi.fn(() => void ai.accept());
  const attext = () => [bar, paper].includes(document.activeElement as never);
  const comp: { call(): void; enter(): void; hear(e: KeyboardEvent): boolean } = mount(AiCard, { target, props: { session: ai, cause, attext, onaccept, onpaper: () => paper.focus() } });
  for (const el of [bar, paper]) el.addEventListener('keydown', (e) => void (comp.hear(e as KeyboardEvent) && e.preventDefault()));
  const marks = mount(AiEdits, { target, props: { places, session: ai } });
  cleanup.push(() => void unmount(comp), () => void unmount(marks));
  await settle();
  const key = async (k: string, init: KeyboardEventInit = {}, read = READ_MS) => {
    const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
    const el = document.activeElement ?? target;
    el.dispatchEvent(e);
    // 단추 위의 Enter와 Space는 브라우저가 누름으로 바꾼다(jsdom은 하지 않는다).
    if ((k === 'Enter' || k === ' ') && !e.defaultPrevented && el instanceof HTMLButtonElement) el.click();
    await settle(read);
    return e;
  };
  /** 누른다. 막지 않으면 초점은 누른 곳으로 간다(초점을 받지 않는 곳이면 사라진다). */
  const press = async (el: HTMLElement) => {
    el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true }));
    if (el.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))) {
      const to = el.closest<HTMLElement>('button, input, textarea, [tabindex]');
      if (to) to.focus();
      else (document.activeElement as HTMLElement).blur();
    }
    el.click();
    await settle();
  };
  const buttons = () => [...target.querySelectorAll('button')].map((b) => [...b.querySelectorAll('span')].map((x) => x.textContent).join(' '));
  const button = (n: number) => target.querySelectorAll<HTMLButtonElement>('button')[n];
  const title = () => [target.querySelector('.label')?.textContent, target.querySelector('h2')?.textContent].join(': ');
  const text = async () => backend.textOf(docId).join('\n');
  /** 듣는 중인가. 글쇠 표시도 그때만 보인다. */
  const listening = () => {
    flushSync();
    const on = target.querySelector<HTMLElement>('.ai-card')!.dataset.listening !== undefined;
    const caps = [...target.querySelectorAll('.keycap, .hint')].map((e) => !e.classList.contains('off'));
    expect(new Set(caps), '글쇠 표시').toEqual(new Set([on]));
    return on;
  };
  return { ai, bar, paper, target, comp, editor, onaccept, key, press, button, buttons, title, text, listening, said, mark: () => [...target.querySelectorAll<HTMLElement>('[data-testid="ai-mark"]')] };
}

describe('AiCard', () => {
  test('한 곳이면 전과 같다: 반영과 취소뿐이고 글쇠 안내가 없다', async () => {
    const c = await card(['가 하나']);
    expect(c.title()).toBe('AI 제안: 이렇게 고칠까요?');
    expect(c.buttons()).toEqual(['반영 Enter', '취소 Esc']);
    expect(c.target.textContent).not.toContain('Delete');
    expect(c.target.querySelector('del')).toBeNull();
    expect(c.target.querySelector('ins')?.textContent).toBe(' (고침)');
    expect([document.activeElement, c.listening()], '초점은 치던 칸에 둔 채 듣는다').toEqual([c.bar, true]);
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)');
    expect(c.ai.shown).toBeNull();
  });

  test('여러 곳이면 한 곳씩 보이고, 다 보기 전의 Enter는 다음 곳으로 간다', async () => {
    const c = await card(undefined, { dropped: 2, more: 30 });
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

  test('스쳐 지나간 곳은 본 것이 아니다: 누르고 있는 화살표는 한 칸만 가고, 빠르게 넘긴 뒤의 Enter는 읽지 않은 곳으로 간다', async () => {
    const c = await card();
    for (let i = 0; i < 6; i++) await c.key('ArrowRight', { repeat: true }, 30);
    expect(c.title()).toContain('1 / 3');
    for (const at of ['2 / 3', '3 / 3', '1 / 3']) {
      await c.key('ArrowRight', {}, 100);
      expect(c.title()).toContain(at);
    }
    await settle();
    for (const at of ['2 / 3', '3 / 3']) {
      await c.key('Enter');
      expect([c.title(), await c.text()]).toEqual([expect.stringContaining(at), '가 하나\n나 하나\n다 하나']);
    }
    await c.key('Enter');
    expect(await c.text()).toContain('다 하나 (고침)');
  });

  test('막대에서 부르면 막대에 초점을 둔 채 듣고, 그때부터 읽는 시간을 잰다', async () => {
    const c = await card(['가 하나'], { cause: 'left' });
    c.bar.value = '다음에 부탁할 말';
    expect([document.activeElement, c.listening()]).toEqual([c.bar, false]);
    c.comp.call();
    expect([document.activeElement, c.listening()]).toEqual([c.bar, true]);
    await c.key('Enter');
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
    expect(c.ai.shown).toBeNull();
  });

  // [글쇠, 꾸밈, 카드가 받는다, 그 뒤에도 듣는다]
  test.each<[string, KeyboardEventInit, boolean, boolean]>([
    ['Enter', { repeat: true }, true, true],
    ['ArrowRight', { repeat: true }, true, true],
    // 입력기가 쥔 Enter는 글을 끝맺는 것이다.
    ['Enter', { isComposing: true }, false, false],
    ['Enter', { keyCode: 229 }, false, false],
    ['Enter', { shiftKey: true }, false, false],
    ['Enter', { ctrlKey: true }, false, false],
    ['r', {}, false, false],
    ['ㅎ', { keyCode: 229 }, false, false],
    [' ', {}, false, false],
    ['v', { ctrlKey: true }, false, false],
    ['ArrowDown', {}, false, false],
    // 꾸밈 글쇠만 누른 것은 아직 아무것도 아니다.
    ['Shift', { shiftKey: true }, false, true],
    ['Control', { ctrlKey: true }, false, true],
  ])('듣는 동안 글 칸에서 친 %s %o: 카드에 적히지 않은 글쇠는 그 칸의 것이고 듣기를 끈다', async (k, init, taken, on) => {
    const c = await card(['가 하나']);
    expect((await c.key(k, init)).defaultPrevented).toBe(taken);
    expect([document.activeElement, c.listening(), c.onaccept.mock.calls.length, await c.text()]).toEqual([c.bar, on, 0, '가 하나']);
    // 듣지 않으면 어느 글쇠도 받지 않는다.
    if (!on) for (const key of ['Enter', 'Escape', 'Delete', 'Backspace', 'ArrowLeft']) expect((await c.key(key)).defaultPrevented, key).toBe(false);
  });

  test.each(['beforeinput', 'compositionstart'])('글쇠 없이 들어오는 글(%s)도 듣기를 끈다', async (kind) => {
    const c = await card(['가 하나']);
    c.bar.dispatchEvent(new Event(kind, { bubbles: true }));
    expect(c.listening()).toBe(false);
  });

  test('카드 어디를 눌러도 초점은 치던 칸에 남고 적힌 글쇠가 듣는다. 다른 곳을 누르면 듣지 않는다', async () => {
    const c = await card(['가 하나'.repeat(20), '나 하나'.repeat(20)], { whole: true });
    const el = (css: string) => c.target.querySelector<HTMLElement>(css)!;
    for (const at of [c.bar, c.paper]) {
      for (const css of ['section', 'dd.long', 'h2', '.note']) {
        await c.press(at);
        expect(c.listening()).toBe(false);
        await c.press(el(css));
        expect([document.activeElement, c.listening()], css).toEqual([at, true]);
        for (const [k, title] of [['ArrowRight', '2 / 2'], ['ArrowLeft', '1 / 2'], ['Delete', '1곳을'], ['Delete', '2곳을']]) {
          await c.key(k);
          expect(c.title(), `${css} ${k}`).toContain(title);
        }
      }
    }
    // 종이 위 제안 표시는 카드의 것이다.
    await c.press(c.mark()[1]);
    expect([document.activeElement, c.listening(), c.ai.out.has(1)]).toEqual([c.paper, true, true]);
    // 갈 곳을 잃은 초점은 종이로 간다.
    c.paper.blur();
    await c.press(el('section'));
    expect(document.activeElement).toBe(c.paper);
    // 단추를 눌러도 초점은 그대로다.
    await c.press(c.button(1));
    expect([document.activeElement, c.ai.shown]).toEqual([c.paper, null]);
  });

  test('Tab으로 스스로 간 단추에서만 Space가 그 단추를 누른다. 적힌 다른 글쇠도 거기서 듣는다', async () => {
    const c = await card(['가 하나', '나 하나'], { cause: 'left' });
    c.comp.enter();
    expect([document.activeElement, c.listening()]).toEqual([c.button(0), true]);
    await c.key(' ');
    expect(c.title()).toContain('2 / 2');
    await c.key('ArrowLeft');
    await c.key('Delete');
    expect([c.title(), document.activeElement]).toEqual([expect.stringContaining('1 / 2: 1곳을'), c.button(0)]);
    await c.key('Enter', { repeat: true });
    expect(await c.text()).toBe('가 하나\n나 하나');
    // 취소에 있으면 Enter는 취소다.
    c.button(1).focus();
    await c.key('Enter');
    expect([c.ai.shown, c.onaccept.mock.calls.length, await c.text()]).toEqual([null, 1, '가 하나\n나 하나']);
    const d = await card(['가 하나']);
    d.comp.enter();
    await d.key('Escape');
    expect(d.ai.shown).toBeNull();
    // 단추를 떠나 글 칸이 아닌 곳으로 가면 듣지 않는다.
    const e = await card(['가 하나']);
    const other = document.createElement('button');
    document.body.append(other);
    e.comp.enter();
    other.focus();
    expect(e.listening()).toBe(false);
  });

  // 화면이 멈춘 동안 누른 글쇠는 줄을 섰다가 멈춤이 풀린 뒤에 온다. 읽은 만큼은 누른 때로 잰다. [누른 때, 온 때(그린 뒤 ms), 읽고 눌렀다]
  describe.each<[string, number, number, boolean]>([
    ['그리기 전에 누른 것이 늦게 왔다', -300, 800, false],
    ['읽기 전에 누른 것이 늦게 왔다', READ_MS - 1, 800, false],
    ['읽고 누른 것이 늦게 왔다', READ_MS, 800, true],
    ['곧바로 왔다', 800, 800, true],
    // X 서버의 때는 49.7일마다 처음으로 돌아간다. 믿지 못할 때면 온 때로 본다.
    ['누른 때가 터무니없이 이르다', -(2 ** 32), 800, true],
    ['누른 때가 온 때보다 늦다', 90_000, 800, true],
  ])('%s', (_, pressed, came, read) => {
    const send = (el: HTMLElement, e: Event, at: number) => {
      Object.defineProperty(e, 'timeStamp', { value: at });
      el.dispatchEvent(e);
      return e;
    };
    const down = (k: string) => new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true });
    type Card = Awaited<ReturnType<typeof card>>;
    test.each<[string, (c: Card, at: number) => void]>([
      ['글 칸의 Enter', (c, at) => void send(c.bar, down('Enter'), at)],
      ['Tab으로 간 단추의 Enter', (c, at) => {
        c.comp.enter();
        if (!send(c.button(0), down('Enter'), at).defaultPrevented) c.button(0).click();
      }],
      ['마우스로 누른 단추', (c, at) => {
        send(c.button(0), new PointerEvent('pointerdown', { bubbles: true, cancelable: true }), at);
        c.button(0).click();
      }],
    ])('%s', async (_, hit) => {
      const c = await card(['가 하나']);
      c.ai.drawn();
      const drawn = clock;
      clock += came;
      hit(c, drawn + pressed);
      await settle(0);
      expect(await c.text()).toBe(read ? '가 하나 (고침)' : '가 하나');
      if (read) return;
      // 버린 뒤로 다시 읽을 만큼 지나야 듣는다.
      hit(c, clock);
      await settle();
      expect(await c.text()).toBe('가 하나');
      hit(c, clock);
      await settle();
      expect(await c.text()).toBe('가 하나 (고침)');
    });

    test('→로 떠난 곳', async () => {
      const c = await card(['가 하나', '나 하나']);
      await c.key('ArrowRight', {}, 0);
      await c.key('ArrowLeft');
      // 첫 곳은 읽었다. 둘째 곳을 그린 뒤를 본다.
      await c.key('ArrowRight', {}, 0);
      const drawn = clock;
      clock += came;
      send(c.bar, down('ArrowRight'), drawn + pressed);
      await settle();
      expect(c.title()).toContain('1 / 2');
      expect(c.buttons()[0], '읽지 않은 곳이 남았으면 다음이다').toBe(read ? '반영 Enter' : '다음 Enter');
    });
  });

  test('누르고 있는 글쇠의 되풀이는 읽는 시간을 다시 재지 않는다(GTK3는 처음 누른 때를 그대로 싣는다)', async () => {
    const c = await card(['가 하나']);
    const e = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
    Object.defineProperty(e, 'timeStamp', { value: clock - READ_MS - 100 });
    c.bar.dispatchEvent(e);
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)');
  });

  test('카드를 화면에 다 그린 뒤부터 잰다: 그리는 데 오래 걸려도 그사이는 읽은 것이 아니다', async () => {
    const c = await card(['가 하나', '나 하나']);
    c.bar.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }));
    flushSync();
    // 그리기 직전의 일(requestAnimationFrame)이 끝난 뒤 화면을 그리느라 멈춘다.
    requestAnimationFrame(() => (clock += 2 * READ_MS));
    await settle(0);
    expect(c.title()).toContain('2 / 2');
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나\n나 하나');
    await c.key('Enter');
    expect(await c.text()).toBe('가 하나 (고침)\n나 하나 (고침)');
  });

  test.each<[Cause, boolean]>([['came', true], ['left', false]])('갈 곳을 잃은 초점은 뜰 때(%s) 종이로 간다. 듣는가: %s', async (cause, on) => {
    const c = await card(['가 하나'], { cause, lost: true });
    expect([document.activeElement, c.listening()]).toEqual([c.paper, on]);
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
  });
});
