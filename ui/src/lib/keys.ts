// 창 전체 단축키 해석. 키 이벤트를 하나의 동작으로 바꾸는 순수 함수(화면과 무관).
export type KeyAction =
  | 'next'
  | 'prev'
  | 'close'
  | 'open'
  | 'save'
  | 'copy'
  | 'find'
  | { index: number }
  | 'zoomIn'
  | 'zoomOut'
  | 'zoomReset'
  | { kind: 'newDoc' }
  // 첫 바퀴 기능 글쇠(P0). App이 `features/barCommands.ts`의 `runFeature`로 넘긴다.
  | 'pdf'
  | 'print'
  | 'record'
  | 'goPage';

/**
 * 단축키 글자. `key`가 ASCII 글자·숫자 하나면 그것(소문자). 아니면 `code`가 `KeyA`~`KeyZ`·`Digit0`~`Digit9`일 때
 * 그 글자(한글 입력 상태에서는 `key`가 'ㅋ'·'Process'로 온다). 그 밖은 null.
 * `key`가 ASCII면 `key`가 이긴다 — 드보락 같은 배열을 존중한다.
 */
export function shortcutLetter(e: { key: string; code?: string }): string | null {
  if (/^[A-Za-z0-9]$/.test(e.key)) return e.key.toLowerCase();
  const m = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(e.code ?? '');
  if (!m) return null;
  return (m[1] ?? m[2]).toLowerCase();
}

/** 글자를 치는 글쇠인가(입력기에 넘어간 229도 친다). 단추를 누르는 Space는 `space`를 줄 때만 친다. */
export function typesText(e: KeyboardEvent, space = false): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey || (e.key === ' ' && !space)) return false;
  return [...e.key].length === 1 || e.keyCode === 229;
}

/** 알림 글 속 글쇠 이름을 이 컴퓨터에 맞춘다: 맥이면 `Ctrl+`를 `Cmd+`로(탭 옮기기 `Ctrl+Tab`은 맥도 Ctrl이다). */
export function keysFor(text: string, isMac: boolean): string {
  return isMac ? text.replace(/Ctrl\+(?!(?:Shift\+)?Tab)/g, 'Cmd+') : text;
}

/**
 * Ctrl+Tab 다음, Ctrl+Shift+Tab 앞(맥도 Ctrl: Cmd+Tab은 운영체제 몫),
 * Cmd/Ctrl+1~9 그 번째 탭(index는 0부터), W 닫기, O 열기, N 새 문서(Shift 없이; Alt+N도 새 문서), S 지금 저장, F 찾기(Shift 없이), = + - _ 0 확대·축소·기본.
 * Alt(맥 Option)+G 쪽으로 가기. 첫 바퀴 기능: Cmd/Ctrl+Shift+E PDF 내보내기, Cmd/Ctrl+Shift+S 사본으로 저장, Cmd/Ctrl+P 인쇄, Cmd/Ctrl+Alt(맥 Option)+R 녹음.
 * 모양 글쇠(Ctrl+Shift+L·C·R·M, Alt+Shift+…, Ctrl+B·I·U)·표 글쇠·편집 글쇠(Z·Y·C·X)와 겹치지 않는다.
 * 한글 조합 중이면 null. Cmd/Ctrl은 맥이면 Cmd, 아니면 Ctrl만 뜻한다.
 * 글자 단축키는 `shortcutLetter`로 읽는다(한글 입력 상태에서도 먹는다). 확대 글쇠는 `key`만 본다.
 */
export function keyAction(
  e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'isComposing'> & { code?: string; altKey?: boolean },
  isMac: boolean,
): KeyAction | null {
  if (e.isComposing) return null;

  if (e.key === 'Tab') {
    if (!e.ctrlKey || e.metaKey) return null;
    return e.shiftKey ? 'prev' : 'next';
  }

  // Alt+N(맥은 Option+N)도 새 문서. mac Option은 key를 바꾸므로 code로만 본다. Alt+Shift+N(자간 좁게)은 모양 글쇠 몫이다.
  // Alt+G는 쪽으로 가기(막대에 `/쪽 `). 맥 Option+G는 글자(©)를 만들므로 이것도 code로 본다.
  if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey) return e.code === 'KeyN' ? { kind: 'newDoc' } : e.code === 'KeyG' ? 'goPage' : null;

  const mod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  if (!mod) return null;

  // 확대 키는 Shift로 만들어지는 글쇠(+, _)라서 Shift를 막지 않는다.
  if (e.key === '=' || e.key === '+') return 'zoomIn';
  if (e.key === '-' || e.key === '_') return 'zoomOut';

  // 녹음: Mod+Alt+R. 맥 Option은 key를 바꾸므로 code로만 본다.
  if (e.altKey) {
    if (!e.shiftKey && e.code === 'KeyR') return 'record';
  }

  if (e.shiftKey) {
    if (e.altKey) return null;
    const s = shortcutLetter(e);
    return s === 'e' ? 'pdf' : s === 's' ? 'copy' : null;
  }
  const k = shortcutLetter(e);
  if (k === null) return null;
  if (k === '0') return 'zoomReset';
  if (k >= '1' && k <= '9') return { index: Number(k) - 1 };
  if (k === 'w') return 'close';
  if (k === 'o') return 'open';
  if (k === 's') return 'save';
  if (k === 'f') return 'find';
  if (k === 'p') return e.altKey ? null : 'print';
  if (k === 'n') return e.altKey ? null : { kind: 'newDoc' };
  return null;
}
