// 제안 카드가 글쇠를 듣는 규칙 하나하나. 앱 전체에서 함께 듣는지는 cardKeys.svelte.test.ts가 본다.
import { beforeEach, expect, test } from 'vitest';
import { callsCard, cardKey, mayListen, stage, type CardKey, type Cause } from './cardFocus';

const ctrl = { ctrlKey: true };
// [글쇠, 꾸밈, 듣는 카드가 할 일, 듣지 않는 카드도 종이에서 부른다]
test.each<[string, KeyboardEventInit, CardKey | null, boolean]>([
  ['Enter', {}, 'accept', true],
  ['Escape', {}, 'close', true],
  ['Delete', {}, 'toggle', true],
  ['Backspace', {}, 'toggle', true],
  // 부르지 않은 카드가 종이의 커서를 붙들지 않는다.
  ['ArrowRight', {}, 'next', false],
  ['ArrowLeft', {}, 'back', false],
  ...['Enter', 'Delete', 'Backspace', 'Escape'].map((k): [string, KeyboardEventInit, CardKey, boolean] => [k, { repeat: true }, 'drop', true]),
  ['ArrowRight', { repeat: true }, 'drop', false],
  ['ArrowLeft', { repeat: true }, 'drop', false],
  // 입력기가 쥔 글쇠
  ['Enter', { isComposing: true }, null, false],
  ['Enter', { keyCode: 229 }, null, false],
  ['Escape', { keyCode: 229 }, null, false],
  ['Process', { keyCode: 229 }, null, false],
  // 꾸밈이 붙으면 줄 바꾸기, 쪽 나누기, 낱말 지우기 따위다.
  ['Enter', { shiftKey: true }, null, false],
  ['Enter', ctrl, null, false],
  ['Delete', ctrl, null, false],
  ['Backspace', { altKey: true }, null, false],
  ['ArrowLeft', { metaKey: true }, null, false],
  ...['가', 'Q', ' ', 'r', 'Tab', 'ArrowUp', 'PageDown', 'Shift'].map((k): [string, KeyboardEventInit, null, boolean] => [k, {}, null, false]),
])('글쇠 %s %o', (key, init, does, calls) => {
  const e = new KeyboardEvent('keydown', { key, ...init });
  expect([cardKey(e), callsCard(e)]).toEqual([does, calls]);
});

beforeEach(() => {
  document.body.innerHTML = '<button id="state">저장됨</button><input id="bar"><textarea id="paper"></textarea>';
});

// [뜬 까닭, 초점, 막대에 적어 둔 글, 종이에서 조합하는 글] → 스스로 듣는가
test.each<[Cause, string | null, string, string, boolean]>([
  ['came', 'bar', '', '', true],
  ['came', 'paper', '', '', true],
  ['came', null, '', '', true],
  // Tab으로 막 간 단추: 거기서 누르려던 Space가 있다.
  ['came', 'state', '', '', false],
  // 앞의 것이 닫히며 돌려놓은 단추
  ['freed', 'state', '', '', true],
  ['freed', 'bar', '', '', true],
  ['freed', null, '', '', true],
  ['left', 'bar', '', '', false],
  ['left', 'paper', '', '', false],
  ['left', null, '', '', false],
  ['came', 'bar', '적던 말', '', false],
  ['freed', 'bar', '적던 말', '', false],
  // 막대에 글이 남았어도 종이에 있으면 치던 글이 아니다.
  ['came', 'paper', '적던 말', '', true],
  ['came', 'paper', '', '하', false],
])('막 뜬 카드: %s, 초점 %s, 막대 "%s", 조합 "%s"', (cause, at, bar, composing, want) => {
  document.querySelector<HTMLInputElement>('#bar')!.value = bar;
  if (at) document.getElementById(at)!.focus();
  expect(mayListen(cause, at === 'bar' || at === 'paper', composing)).toBe(want);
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
