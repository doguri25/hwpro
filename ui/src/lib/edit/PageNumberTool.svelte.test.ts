import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import type { EditCmd } from '../protocol';
import { EditorSession } from './editor.svelte';
import PageNumberTool from './PageNumberTool.svelte';
import source from './PageNumberTool.svelte?raw';
import { PAGE_NUMBER_TEXT } from './pageNumberText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

const tick = () => new Promise((r) => setTimeout(r, 30));

async function setup(opts: { near?: number; before?: EditCmd; locked?: boolean } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마바']).docId;
  if (opts.before) await fake.docEdit(id, [opts.before]);
  if (opts.locked) fake.lockParagraph(id, 0);
  const rejected: BackendError[] = [];
  const editor = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e));
  editor.dispatch({ kind: 'move', motion: 'docEnd', extend: false });
  await editor.idle();
  const target = document.createElement('div');
  document.body.append(target);
  const onclose = vi.fn();
  const comp = mount(PageNumberTool, {
    target,
    props: {
      backend: fake, docId: id, editor, page: 0, near: opts.near ?? 5,
      anchor: { left: 400, top: 500, width: 0, height: 0 }, view: { left: 0, top: 0, width: 800, height: 600 }, onclose,
    },
  });
  cleanup.push(() => void unmount(comp), () => editor.dispose());
  await tick();
  flushSync();
  const tool = target.querySelector<HTMLElement>('[role="toolbar"]')!;
  const btn = (name: string) => [...tool.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name)!;
  const on = () => [...tool.querySelectorAll('[aria-pressed="true"]')].map((b) => b.getAttribute('aria-label') ?? b.textContent);
  const click = async (name: string) => {
    btn(name).click();
    await editor.idle();
    await tick();
    flushSync();
  };
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const state = async () => {
    const { pos, style, dash } = await fake.docPageNumber(id, 0);
    return [pos, style, dash];
  };
  return { fake, id, editor, tool, btn, on, click, sent, state, onclose, rejected };
}
const key = (k: string) => {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true });
  document.activeElement!.dispatchEvent(e);
  flushSync();
  return e;
};

describe('쪽 번호 판', () => {
  test('고르면 바로 문서에 들어가고 판은 열려 있다. 커서는 그대로다', async () => {
    const { tool, btn, on, click, sent, state, editor, onclose } = await setup();
    expect(tool.getAttribute('aria-label')).toBe(PAGE_NUMBER_TEXT.tool);
    expect(on()).toEqual([]);
    expect(btn('없애기').getAttribute('aria-disabled')).toBe('true');
    const caret = editor.caret;
    await click('오른쪽 아래');
    expect(sent()).toEqual([[{ kind: 'SetPageNumber', section: 0, pos: 6, style: 0, dash: true }]]);
    expect(on()).toEqual(['오른쪽 아래', '- 1 -']);
    expect(btn('오른쪽 아래').textContent).toBe('- 1 -'); // 종이의 그 자리에 고른 모양이 보인다
    await click('①');
    expect(await state()).toEqual([6, 1, false]);
    await click('가운데 위');
    expect(await state()).toEqual([2, 1, false]);
    expect(editor.caret).toEqual(caret);
    expect(onclose).not.toHaveBeenCalled();
    await click('없애기');
    expect(await state()).toEqual([0, 0, false]);
    expect(on()).toEqual([]);
    const n = sent().length;
    await click('없애기'); // 없는 것은 보내지 않는다
    expect(sent()).toHaveLength(n);
  });

  test('마우스로 고른 칸이 초점을 받아 이어 화살표로 옮긴다', async () => {
    const { btn, click } = await setup();
    await click('왼쪽 위');
    expect(document.activeElement).toBe(btn('왼쪽 위'));
    key('ArrowRight');
    expect(document.activeElement).toBe(btn('가운데 위'));
  });

  test('모양부터 고르면 누른 자리에 넣는다', async () => {
    const { click, state } = await setup({ near: 4 });
    await click('1');
    expect(await state()).toEqual([4, 0, false]);
  });

  test('글쇠만으로: 지금 자리에서 시작해 화살표로 옮기고 눌러 고르고 Esc로 닫는다', async () => {
    const { tool, btn, onclose } = await setup({ before: { kind: 'SetPageNumber', section: 0, pos: 6, style: 2, dash: false } });
    expect(document.activeElement).toBe(btn('오른쪽 아래'));
    expect([...tool.querySelectorAll('button')].filter((b) => b.tabIndex === 0)).toHaveLength(1);
    key('ArrowLeft');
    expect(document.activeElement).toBe(btn('가운데 아래'));
    key('ArrowUp');
    expect(document.activeElement).toBe(btn('가운데 위'));
    key('End');
    expect(document.activeElement).toBe(btn('가'));
    key('ArrowDown');
    expect(document.activeElement).toBe(btn('없애기'));
    expect(btn('없애기').tabIndex).toBe(0);
    expect(key('Escape').defaultPrevented).toBe(true);
    expect(onclose.mock.calls).toEqual([[true]]);
  });

  test('바깥을 누르거나 초점이 나가면 닫고, 안을 누르면 종이로 올라가지 않는다', async () => {
    const { tool, btn, onclose } = await setup();
    const paper = vi.fn();
    tool.parentElement!.addEventListener('pointerdown', paper);
    btn('가운데 아래').dispatchEvent(new Event('pointerdown', { bubbles: true }));
    expect(paper).not.toHaveBeenCalled();
    expect(onclose).not.toHaveBeenCalled();
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    expect(onclose.mock.calls).toEqual([[false]]);
    const other = document.createElement('button');
    document.body.append(other);
    other.focus();
    expect(onclose).toHaveBeenCalledTimes(2);
  });

  test('바꿀 수 없으면 까닭만 보이고 Esc를 듣는다', async () => {
    const { tool, onclose } = await setup({ locked: true });
    expect(tool.querySelectorAll('button')).toHaveLength(0);
    expect(tool.textContent).toContain(PAGE_NUMBER_TEXT.locked);
    expect(document.activeElement).toBe(tool);
    key('Escape');
    expect(onclose).toHaveBeenCalledWith(true);
  });

  test('거절되면 고르기 전 모습으로 돌아온다(알림은 편집 세션이 한 번)', async () => {
    const { fake, click, on, rejected } = await setup({ before: { kind: 'SetPageNumber', section: 0, pos: 5, style: 0, dash: true } });
    fake.rejectNextEdit('NOT_EDITABLE');
    await click('가');
    expect(on()).toEqual(['가운데 아래', '- 1 -']);
    expect(rejected.map((e) => e.code)).toEqual(['NOT_EDITABLE']);
  });

  test('판에 없는 자리(바깥쪽)는 글로 알린다', async () => {
    const { tool, on } = await setup({ before: { kind: 'SetPageNumber', section: 0, pos: 8, style: 0, dash: false } });
    expect(on()).toEqual(['1']);
    expect(tool.querySelector('[role="note"]')?.textContent).toBe(PAGE_NUMBER_TEXT.outer[8]);
  });

  test('색은 토큰만 쓴다', () => {
    expect(source.slice(source.indexOf('<style>'))).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(/i);
  });
});
