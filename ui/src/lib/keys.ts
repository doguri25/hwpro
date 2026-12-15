// 창 전체 단축키 해석. 키 이벤트를 하나의 동작으로 바꾸는 순수 함수(화면과 무관).
export type KeyAction = 'next' | 'prev' | 'close' | 'open' | { index: number } | 'zoomIn' | 'zoomOut' | 'zoomReset';

/**
 * Ctrl+Tab 다음, Ctrl+Shift+Tab 앞(맥도 Ctrl: Cmd+Tab은 운영체제 몫),
 * Cmd/Ctrl+1~9 그 번째 탭(index는 0부터), W 닫기, O 열기, = + - _ 0 확대·축소·기본.
 * 한글 조합 중이면 null. Cmd/Ctrl은 맥이면 Cmd, 아니면 Ctrl만 뜻한다.
 */
export function keyAction(
  e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'isComposing'>,
  isMac: boolean,
): KeyAction | null {
  if (e.isComposing) return null;

  if (e.key === 'Tab') {
    if (!e.ctrlKey || e.metaKey) return null;
    return e.shiftKey ? 'prev' : 'next';
  }

  const mod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  if (!mod) return null;

  // 확대 키는 Shift로 만들어지는 글쇠(+, _)라서 Shift를 막지 않는다.
  if (e.key === '=' || e.key === '+') return 'zoomIn';
  if (e.key === '-' || e.key === '_') return 'zoomOut';

  if (e.shiftKey) return null;
  if (e.key === '0') return 'zoomReset';
  if (e.key >= '1' && e.key <= '9' && e.key.length === 1) return { index: Number(e.key) - 1 };
  const k = e.key.toLowerCase();
  if (k === 'w') return 'close';
  if (k === 'o') return 'open';
  return null;
}
