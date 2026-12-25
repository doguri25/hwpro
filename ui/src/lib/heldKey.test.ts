import { afterEach, expect, test, vi } from 'vitest';
import { heldOutside, repeats } from './heldKey';

afterEach(() => {
  vi.restoreAllMocks();
  window.dispatchEvent(new KeyboardEvent('keyup'));
});

type Step = 'focus' | 'up' | [key: string, at: number, repeat?: boolean];
/** 차례대로 보내고 글쇠마다 새로 누름(-), 되풀이(r), 밖에서 누른 채 온 되풀이(o)를 적는다. */
function play(steps: Step[], platform = 'Linux x86_64'): string {
  vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform);
  let got = '';
  const see = (e: KeyboardEvent) => (got += heldOutside(e) ? 'o' : repeats(e) ? 'r' : '-');
  document.body.addEventListener('keydown', see);
  for (const s of steps) {
    if (s === 'focus') window.dispatchEvent(new Event('focus'));
    else if (s === 'up') document.body.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true }));
    else {
      const e = new KeyboardEvent('keydown', { key: s[0], repeat: s[2] ?? false, bubbles: true });
      Object.defineProperty(e, 'timeStamp', { value: s[1] });
      document.body.dispatchEvent(e);
    }
  }
  document.body.removeEventListener('keydown', see);
  return got;
}

// 차례는 실제 앱(WebKitGTK, 입력기 없음·ibus·fcitx5)에서 적은 것이다(docs/dev/M2-조사.md 7.7).
test.each<[string, Step[], string]>([
  ['누르고 있으면 되풀이다', [['Enter', 0], ['Enter', 660, true], ['Enter', 700, true]], '-rr'],
  ['누른 채 떠나 밖에서 뗐다: 돌아와 처음 누른 것은 되풀이가 아니다', [['Enter', 0], 'focus', ['Enter', 900, true], 'up', ['Enter', 1500]], '---'],
  ['그 글쇠를 그대로 누르고 있으면 다시 되풀이다', [['Enter', 0], 'focus', ['Enter', 900, true], ['Enter', 1560, true]], '--r'],
  ['밖에서 누른 채 들어왔다: 첫 하나 뒤로는 남의 되풀이다', ['focus', ['Enter', 0], ['Enter', 40, true], ['Enter', 80, true], ['Enter', 400, true], 'up', ['Enter', 500], ['Enter', 1200, true]], '-ooo-r'],
  // GTK3의 Wayland 쪽은 되풀이를 스스로 만들며 처음 누른 때를 그대로 싣는다(소스로 본 것).
  ['Wayland: 돌아와 처음 누른 글쇠를 누르고 있으면 되풀이다', ['focus', ['Backspace', 0], ['Backspace', 0, true], ['Backspace', 0, true]], '-rr'],
  ['돌아와 다른 글쇠를 먼저 누르면 뒤의 되풀이는 그대로 믿는다', ['focus', ['a', 0], ['Enter', 20], ['Enter', 90, true]], '--r'],
])('%s', (_name, steps, want) => {
  expect(play(steps)).toBe(want);
});

test('다른 운영체제는 되풀이를 바르게 알리므로 그대로 믿는다', () => {
  expect(play(['focus', ['Enter', 0, true], ['Enter', 40, true]], 'Win32')).toBe('rr');
});
