import { webkitGtk } from './platform';

/**
 * 누르고 있는 글쇠의 되풀이를 가린다. WebKitGTK는 창 밖에서 떼거나 누른 글쇠를 모른다(docs/dev/M2-조사.md 7.7).
 * - 누른 채 창을 떠나 밖에서 뗐으면, 돌아와 처음 누른 같은 글쇠가 `repeat`로 온다.
 * - 밖에서 누른 채 들어왔으면, 그 첫 되풀이가 `repeat` 없이 온다.
 * 그래서 창에 돌아온 뒤 첫 글쇠는 새로 누른 것으로 보고, 그 뒤로 사람이 새로 눌렀다면 되풀이가 시작될 수 없는 사이에 되풀이가
 * 따라오면 밖에서 누른 채 온 것으로 본다. 때가 그대로인 되풀이는 GTK3가 Wayland에서 스스로 만든 것이다: 처음 누른 때를 그대로 싣고,
 * 밖에서 누른 채 온 글쇠는 되풀이하지 않는다.
 */
const SOON_MS = 150;

let entered = false;
let first: KeyboardEvent | null = null;
let outside = false;

window.addEventListener('focus', () => (entered = webkitGtk()));
window.addEventListener('keydown', (e) => {
  if (entered || !e.repeat) {
    first = entered ? e : null;
    entered = outside = false;
  } else if (first !== null && e.key === first.key) {
    const gap = e.timeStamp - first.timeStamp;
    if (gap > 0 && gap < SOON_MS) outside = true;
  }
}, true);
window.addEventListener('keyup', () => {
  first = null;
  outside = false;
}, true);

/** 되풀이로 온 글쇠인가. */
export const repeats = (e: KeyboardEvent): boolean => e.repeat && e !== first;

/** 이 창에서 누르지 않은 글쇠의 되풀이인가. */
export const heldOutside = (e: KeyboardEvent): boolean => outside && e.repeat;
