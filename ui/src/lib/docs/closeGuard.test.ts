// 닫기를 누른 뒤 그 문서를 쓰고 있는지 가르는 규칙.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { CloseGuard } from './closeGuard.svelte';

let guard: CloseGuard;
let paper: HTMLTextAreaElement;
let button: HTMLButtonElement;
let rest: HTMLElement;
beforeEach(() => {
  document.body.innerHTML = '<header class="top"><button>취소</button></header><div class="scroller"><textarea></textarea></div><input id="other"><span tabindex="-1"></span>';
  paper = document.querySelector('textarea')!;
  button = document.querySelector('button')!;
  rest = document.querySelector('span')!;
  guard = new CloseGuard(false);
});
afterEach(() => vi.useRealTimers());

/** 사건 하나를 보내고, 그 문서를 쓴 것으로 보는지와 글자를 종이로 보냈는지. */
function seen(el: Element, e: Event, moved = false) {
  let sent = false;
  el.addEventListener(e.type, () => guard.note(e, 'd1', moved ? null : () => (sent = true)), { once: true });
  el.dispatchEvent(e);
  const used = guard.used('d1');
  guard.forget('d1');
  return { used, sent };
}
const key = (k: string, init: KeyboardEventInit = {}) => new KeyboardEvent('keydown', { key: k, ...init });
const USED = { used: true, sent: false };
const NOT = { used: false, sent: false };

describe('문서를 쓰는 것', () => {
  test('종이나 막대에서 글쇠를 쓰거나 누르면 쓰는 것이다. 초점이 떨어진 글쇠도 친다', () => {
    for (const e of [key('가'), key('Enter'), key('ArrowDown'), key('v', { ctrlKey: true }), key('Process', { keyCode: 229 }), new MouseEvent('pointerdown'), new Event('paste'), new CompositionEvent('compositionstart')]) {
      expect(seen(paper, e), `${e.type} ${(e as KeyboardEvent).key ?? ''}`).toEqual(USED);
    }
    expect(seen(paper, new InputEvent('beforeinput', { inputType: 'insertText', data: '😀' }))).toEqual(USED);
    expect(seen(document.body, key('a'))).toEqual(USED);
  });

  test('꾸밈 글쇠, 탭·저장·닫기 글쇠, 누를 때 조합하던 글자의 확정은 아니다', () => {
    for (const e of [key('Shift'), key('Control', { ctrlKey: true }), key('Tab', { ctrlKey: true }), key('w', { ctrlKey: true }), key('s', { ctrlKey: true }), key('2', { ctrlKey: true })]) {
      expect(seen(paper, e), e.key).toEqual(NOT);
    }
    for (const t of ['insertFromComposition', 'insertCompositionText', 'deleteCompositionText']) expect(seen(paper, new InputEvent('beforeinput', { inputType: t })), t).toEqual(NOT);
  });

  test('카드와 알약을 누르는 것은 아니다. 거기서 친 글자는 종이로 보낸다. 물으려고 옮겨 온 문서면 보내지 않는다', () => {
    for (const e of [new MouseEvent('pointerdown'), key(' '), key('Enter'), key('Tab'), key('Escape')]) expect(seen(button, e), (e as KeyboardEvent).key).toEqual(NOT);
    expect(seen(button, key('a'))).toEqual({ used: true, sent: true });
    expect(seen(button, key('ㅎ', { keyCode: 229 }))).toEqual({ used: true, sent: true });
    expect(seen(button, key('a'), true)).toEqual(NOT);
  });
});

describe('닫힌 뒤의 초점', () => {
  test('곧바로 닫히면 두고, 기다린 뒤에 닫히면 빈 자리에 둔다. 상관없는 카드의 초점은 돌려준다', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    paper.focus();
    guard.pressed('d1');
    guard.leaving('d1', rest);
    expect(document.activeElement).toBe(paper);
    guard.leaving('d2', rest);
    expect(document.activeElement).toBe(rest);
    paper.focus();
    await vi.advanceTimersByTimeAsync(300);
    guard.leaving('d1', rest);
    await Promise.resolve();
    await vi.advanceTimersByTimeAsync(10);
    expect(document.activeElement).toBe(rest);
    const other = document.querySelector<HTMLElement>('#other')!;
    other.focus();
    guard.leaving('d1', rest);
    await vi.advanceTimersByTimeAsync(10);
    expect(document.activeElement).toBe(other);
  });
});
