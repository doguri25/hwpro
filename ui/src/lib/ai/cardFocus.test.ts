// 제안 카드의 초점과 글쇠 규칙 하나하나. 앱 전체에서 함께 듣는지는 cardKeys.svelte.test.ts가 본다.
import { afterEach, beforeEach, describe, expect, test } from 'vitest';
import { cardKey, FocusTrail, mayTake, stage, type CardKey } from './cardFocus';

const $ = <T extends HTMLElement>(css: string) => document.querySelector<T>(css)!;
let trail: FocusTrail;
let stop: () => void;
beforeEach(() => {
  document.body.innerHTML = `
    <button id="other">다른 단추</button><button id="state" data-rest>저장됨</button><p id="flat">글</p>
    <input id="bar" data-rest><input id="key">
    <div class="scroller" data-rest tabindex="0"><p id="page"></p><textarea id="paper" data-rest></textarea></div>
    <section id="card" tabindex="-1"><p id="text">고친 뒤</p><button id="ok">반영</button></section>`;
  trail = new FocusTrail();
  stop = trail.listen();
});
afterEach(() => stop());

describe('카드에 초점이 있을 때의 글쇠', () => {
  /** 그 자리에서 친 글쇠가 할 일. */
  function does(at: string, key: string, init: KeyboardEventInit = {}, tabbed = false): CardKey {
    let k: CardKey = null;
    $(at).addEventListener('keydown', (e) => (k = cardKey(e, tabbed)), { once: true });
    $(at).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...init }));
    return k;
  }
  const ctrl = { ctrlKey: true };
  // [글쇠, 꾸밈, 단추에서, 카드의 글에서]
  test.each<[string, KeyboardEventInit, CardKey, CardKey]>([
    ['가', {}, 'text', 'text'],
    ['Q', { shiftKey: true }, 'text', 'text'],
    ['😀', {}, 'text', 'text'],
    ['Process', { keyCode: 229 }, 'text', 'text'],
    ['ㅎ', { keyCode: 229 }, 'text', 'text'],
    [' ', {}, 'text', 'text'],
    // 단추의 Enter는 그 단추가 듣는다.
    ['Enter', {}, null, 'accept'],
    ['Enter', { repeat: true }, 'drop', 'drop'],
    ['Enter', { isComposing: true }, 'drop', 'drop'],
    ['Enter', { keyCode: 229 }, 'drop', 'drop'],
    ['Enter', { shiftKey: true }, 'drop', 'drop'],
    ['Enter', ctrl, 'drop', 'drop'],
    ['Escape', {}, 'close', 'close'],
    ['Escape', { keyCode: 229 }, 'drop', 'drop'],
    ['ArrowRight', {}, 'next', 'next'],
    ['ArrowLeft', {}, 'back', 'back'],
    ['ArrowLeft', { altKey: true }, null, null],
    ['Delete', {}, 'toggle', 'toggle'],
    ['Backspace', {}, 'toggle', 'toggle'],
    ['Delete', { repeat: true }, 'drop', 'drop'],
    ['Delete', ctrl, null, null],
    ['s', ctrl, null, null],
    ['v', { metaKey: true }, null, null],
    [' ', ctrl, null, null],
    ['Tab', {}, null, null],
    ['Shift', { shiftKey: true }, null, null],
    ['F5', {}, null, null],
    ['PageDown', {}, null, null],
  ])('%s %o', (key, init, button, text) => {
    expect([does('#ok', key, init), does('#text', key, init), does('#card', key, init)]).toEqual([button, text, text]);
  });

  test('Tab으로 간 단추에서만 Space가 그 단추를 누른다. 글자는 거기서도 글을 치던 곳으로 간다', () => {
    expect([does('#ok', ' ', {}, true), does('#text', ' ', {}, true), does('#ok', '가', {}, true)]).toEqual([null, 'text', 'text']);
  });
});

test('막 뜬 카드는 쉬는 곳의 초점만 가져간다', () => {
  const at = (css: string | null, composing = '') => {
    (document.activeElement as HTMLElement).blur();
    if (css) $(css).focus();
    return mayTake(composing);
  };
  expect([at(null), at('#bar'), at('#paper'), at('#state')]).toEqual([true, true, true, true]);
  expect([at('#other'), at('#key')]).toEqual([false, false]);
  $<HTMLInputElement>('#bar').value = '적던 말';
  expect([at('#bar'), at('#paper', '하')]).toEqual([false, false]);
});

test('사용자가 다른 곳을 누르거나 일하던 카드를 떠난 바로 그 일에서만 옮기는 중이다', async () => {
  const later = () => new Promise((r) => setTimeout(r));
  const press = (css: string) => ($(css).dispatchEvent(new MouseEvent('pointerdown', { bubbles: true })), trail.moving);
  for (const css of ['#page', '#bar', '#other']) {
    expect(press(css), css).toBe(true);
    await later();
    expect(trail.moving).toBe(false);
  }
  // 초점을 받지 않는 곳을 누르면 초점은 갈 곳을 잃을 뿐이다.
  expect(press('#flat')).toBe(false);
  // 손을 떼거나 다음 글쇠를 치면 타이머가 아직 돌지 않았어도 지난 일이다.
  for (const next of ['pointerup', 'keydown']) {
    trail.moved();
    expect(trail.moving).toBe(true);
    document.body.dispatchEvent(new Event(next, { bubbles: true }));
    expect(trail.moving, next).toBe(false);
  }
});

test('글을 치던 곳은 마지막으로 초점이 있던 막대나 종이다. 사라졌거나 다른 문서의 것이면 지금 종이다', () => {
  const back = (from: string) => {
    let paper = false;
    $(from).focus();
    trail.toText(() => (paper = true));
    return paper ? '지금 종이' : document.activeElement?.id;
  };
  expect(back('#ok')).toBe('지금 종이');
  $('#paper').focus();
  expect(back('#ok')).toBe('paper');
  $('#bar').focus();
  $('#key').focus();
  $('#state').focus();
  expect(back('#ok')).toBe('bar');
  $('#paper').focus();
  $('.scroller').setAttribute('inert', '');
  expect(back('#ok')).toBe('지금 종이');
  $('.scroller').remove();
  expect(back('#ok')).toBe('지금 종이');
});

test('Tab으로 옮긴 초점인지는 마지막 입력으로 안다', () => {
  const key = (k: string) => (document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })), trail.byTab);
  expect([key('Tab'), key('a'), key('Tab')]).toEqual([true, false, true]);
  $('#page').dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
  expect(trail.byTab).toBe(false);
});

test('앞의 것 때문에 기다리는 동안에도 다른 카드는 물러나 있다. 그 카드에서 일하고 있으면 그대로 둔다', () => {
  // [제안이 있다, 앞에 열린 것, 다른 카드에서 일한다] → [제안 카드가 뜬다, 다른 카드가 물러난다]
  for (const [here, ahead, working, up, aside] of [
    [false, false, false, false, false],
    [false, true, true, false, false],
    [true, false, false, true, true],
    [true, true, false, false, true],
    [true, false, true, false, false],
    [true, true, true, false, false],
  ]) {
    expect(stage(here, ahead, working)).toEqual({ up, aside });
  }
});
