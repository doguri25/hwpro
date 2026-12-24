// 제안 카드와 초점의 규칙: 카드가 스스로 초점을 가져가도 되는 때와, 종이에서 친 글쇠를 카드로 보내는 때를 여기서만 정한다.
// 보지 않은 제안이 들어가거나 버려지지 않게, 사용자가 다른 일을 하던 초점은 그대로 둔다.
// 입력 막대와 종이(편집면과 그 스크롤 상자)에는 `data-rest`를 단다: 할 일이 없으면 카드가 초점을 가져가도 되는 곳이다.

/** 글을 치고 있다(칸에 적어 둔 글이 있거나 종이에서 조합하는 중). 초점을 빼앗으면 치던 글이 끊긴다. */
export function typing(composing: string): boolean {
  const el = document.activeElement;
  const field = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
  return (field && el.value !== '') || composing !== '';
}

/** 초점이 갈 곳을 잃었거나, 카드 안이거나, 쉬는 곳에 있다. 다른 카드나 도구의 단추에 있으면 false. */
export function mayTake(box: Element | undefined): boolean {
  const el = document.activeElement;
  return !el || el === document.body || !!box?.contains(el) || el.matches('[data-rest]');
}

/** 카드에도 적혀 있는 글쇠: 카드가 떠 있을 때 종이에서 치면 문서를 고치지 않고 카드로 간다. */
export function forCard(e: KeyboardEvent): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return false;
  return e.key === 'Enter' || e.key === 'Delete' || e.key === 'Backspace' || e.key === 'Escape';
}
