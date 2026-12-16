// 작은 확인 카드의 초점 가두기: Tab·Shift+Tab이 카드 안 단추들 사이에서만 돈다.

/** 카드 안에서 초점을 받을 수 있는 단추들(사용 중지된 것은 뺀다). */
function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>('button:not([disabled])'));
}

/** Tab이면 카드 안에서 돌리고 true(기본 동작을 막았다). 아니면 false. */
export function trapTab(e: KeyboardEvent, root: HTMLElement | undefined | null): boolean {
  if (e.key !== 'Tab' || !root) return false;
  const items = focusables(root);
  if (items.length === 0) return false;
  const i = items.indexOf(document.activeElement as HTMLElement);
  const next = e.shiftKey ? (i <= 0 ? items.length - 1 : i - 1) : i < 0 || i >= items.length - 1 ? 0 : i + 1;
  e.preventDefault();
  items[next].focus();
  return true;
}
