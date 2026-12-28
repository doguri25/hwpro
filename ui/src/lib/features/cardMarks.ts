import type { DocId, SelRect } from '../protocol';

interface Card {
  shown: unknown;
  docId: DocId | null;
  rects: SelRect[];
}

/** 종이에 칠할 네모: 앞에 뜬 카드(차례가 앞선 것)의 것뿐이다. 그 네모가 비었어도 뒤에 숨은 카드의 것을 칠하지 않는다. */
export function cardMarks(cards: Card[], docId: DocId): SelRect[][] {
  const rects = cards.find((c) => c.shown && c.docId === docId)?.rects;
  return rects && rects.length > 0 ? [rects] : [];
}
