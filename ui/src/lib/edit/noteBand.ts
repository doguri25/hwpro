// 고치는 각주나 미주를 알리는 띠의 자리(N6 ①). 핵심부가 준 글 네모만으로 정한다.
import type { CaretRect, SelRect } from '../protocol';

/** 한 쪽(단)에 놓인 각주 조각의 왼쪽 금(쪽 px). */
export interface NoteMark {
  page: number;
  x: number;
  top: number;
  height: number;
}

/** 글과 금 사이(쪽 px). */
const GAP = 6;
/** 번호가 차지하는 너비의 어림(글자 높이의 배수). 네모는 번호 뒤에서 시작해 번호의 왼쪽 끝을 모른다. */
const NUMBER = 1.8;

/**
 * `start`는 번호 바로 뒤의 커서, `rects`는 각주 글 전체의 네모(차례대로). 다음 쪽이나 옆 단으로 이어지면 조각마다 금 하나다. 빈
 * 각주면 커서 높이의 금 하나.
 */
export function noteMarks(start: CaretRect | null, rects: readonly SelRect[]): NoteMark[] {
  const out: { page: number; x: number; top: number; bottom: number }[] = [];
  const add = (page: number, x: number, top: number, bottom: number) => {
    const last = out.at(-1);
    // 줄은 아래로만 이어진다. 쪽이 바뀌거나 위로 올라가면 새 조각이다.
    if (last && last.page === page && bottom > last.top) {
      last.x = Math.min(last.x, x);
      last.top = Math.min(last.top, top);
      last.bottom = Math.max(last.bottom, bottom);
    } else out.push({ page, x, top, bottom });
  };
  if (start) add(start.page, start.x - start.height * NUMBER, start.y, start.y + start.height);
  for (const r of rects) add(r.page, r.x, r.y, r.y + r.height);
  return out.map((m) => ({ page: m.page, x: m.x - GAP, top: m.top, height: m.bottom - m.top }));
}
