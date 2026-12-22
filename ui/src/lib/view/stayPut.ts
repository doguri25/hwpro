// 용지가 바뀌어 쪽 높이와 글 자리가 달라질 때 보던 자리를 지키는 계산(그리기와 스크롤은 DocView). 모두 스크롤 내용 px.
import { currentPage, type Slot } from './layout';

/** 바뀌기 전에 재 둔 자리. */
export interface Spot {
  /** 커서가 화면에 있었으면 화면 위 끝에서 잰 높이. */
  caretY: number | null;
  /** 보던 쪽(큰 쪽 번호가 말하는 쪽: 화면 가운데 선이 지나는 쪽). */
  page: number;
  /** 그 쪽의 위 끝이 화면 위 끝에서 떨어진 만큼. 이미 지나쳤으면 음수. */
  y: number;
  /** 가운데 선이 그 쪽의 어디를 지나는가(위 끝 0, 아래 끝 1). */
  middle: number;
}

type Line = { top: number; height: number } | null;

/** 지금 보는 자리. 쪽이 없으면 null. */
export function spotOf(slots: Slot[], caret: Line, scrollTop: number, viewHeight: number): Spot | null {
  const page = currentPage(slots, scrollTop, viewHeight);
  const slot = slots.find((s) => s.index === page);
  if (!slot) return null;
  const seen = !!caret && caret.top >= scrollTop && caret.top + caret.height <= scrollTop + viewHeight;
  return {
    caretY: seen ? caret.top - scrollTop : null,
    page,
    y: slot.top - scrollTop,
    middle: (scrollTop + viewHeight / 2 - slot.top) / slot.height,
  };
}

/**
 * 바뀐 배치에서 그 자리를 지키는 scrollTop. 커서가 보였으면 커서를 같은 높이에, 아니면 보던 쪽을(위 끝이 보였으면 그 높이에) 두고
 * 가운데 선이 그 쪽을 벗어나지 않게 한다. 그 쪽이 없어졌으면 마지막 쪽을 본다.
 */
export function topOf(spot: Spot, slots: Slot[], caret: Line, viewHeight: number): number | null {
  if (spot.caretY !== null && caret) return Math.max(0, caret.top - spot.caretY);
  const slot = slots.find((s) => s.index === spot.page) ?? slots[slots.length - 1];
  if (!slot) return null;
  const half = viewHeight / 2;
  const top = spot.y >= 0 ? slot.top - spot.y : slot.top + spot.middle * slot.height - half;
  return Math.max(0, Math.min(Math.max(top, slot.top - half), slot.top + slot.height - half));
}
