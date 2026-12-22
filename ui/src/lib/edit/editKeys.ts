// 글쇠 → 편집 의도. 창 단축키(keys.ts: Mod+W/O/숫자/확대, Ctrl+Tab)는 null로 둬서 위로 올려 보낸다.
import { shortcutLetter } from '../keys';
import type { Motion } from '../protocol';
import type { Intent } from './intentQueue';

type KeyEv = Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'> & { code?: string };

const ARROWS: Record<string, Motion> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };

/**
 * Mod는 맥이면 Cmd, 아니면 Ctrl(Mod+S 지금 저장도 창 단축키라 null). 'copy'는 기본 동작을 막지 않고 copy 사건에서 처리한다는 뜻.
 * `inCell`(커서가 표 칸 안)이면 Tab은 표 길(다음 칸, table/tableKeys)의 몫이라 탭 글자를 만들지 않는다(칸 안 탭 글자는 넣지 않는다).
 * 'swallow'는 아무 일도 하지 않고 기본 동작만 막는다는 뜻(칸 안 F5).
 * `inZone`(커서가 머리말·꼬리말 안)이면 Mod+A가 그 안을 모두 고른다. 본문의 Mod+A는 지금처럼 받지 않는다.
 * Mod+Enter는 쪽 나누기다. 칸 안에서는 나눌 수 없다: 표 길(아래 줄 넣기)이 먼저 받고, 받지 않은 것(맥 Cmd+Enter)은 삼킨다.
 */
export function editIntent(e: KeyEv, isMac: boolean, ctx: { inCell?: boolean; inZone?: boolean } = {}): Intent | 'copy' | 'swallow' | null {
  if (e.altKey) return null;
  const mod = isMac ? e.metaKey : e.ctrlKey;
  const other = isMac ? e.ctrlKey : e.metaKey;
  if (other) return null;
  const { key, shiftKey } = e;

  if (!mod) {
    switch (key) {
      case 'Enter': return { kind: 'enter' };
      case 'Backspace': return { kind: 'backspace' };
      case 'Delete': return { kind: 'delete' };
      case 'Tab': return shiftKey || ctx.inCell ? null : { kind: 'type', text: '\t' };
      // 칸 안 F5는 칸 고르기(표 길)다. 표 정보가 아직 실리지 않아 표 길이 받지 못한 순간에도 브라우저(새로 고침)로 보내지 않는다.
      case 'F5': return ctx.inCell && !shiftKey ? 'swallow' : null;
      case 'Home': return { kind: 'move', motion: 'lineStart', extend: shiftKey };
      case 'End': return { kind: 'move', motion: 'lineEnd', extend: shiftKey };
    }
    const motion = ARROWS[key];
    return motion ? { kind: 'move', motion, extend: shiftKey } : null;
  }

  if (key === 'Home') return { kind: 'move', motion: 'docStart', extend: shiftKey };
  if (key === 'End') return { kind: 'move', motion: 'docEnd', extend: shiftKey };
  if (key === 'Enter') return shiftKey ? null : ctx.inCell ? 'swallow' : { kind: 'pageBreak' };
  // 한글 입력 상태에서는 key가 자모·'Process'로 온다. 글자는 shortcutLetter로 읽는다(창 단축키와 같은 규칙).
  switch (shortcutLetter(e)) {
    case 'z': return shiftKey ? { kind: 'redo' } : { kind: 'undo' };
    case 'y': return !isMac && !shiftKey ? { kind: 'redo' } : null;
    case 'c': return shiftKey ? null : 'copy';
    case 'x': return shiftKey ? null : { kind: 'cut' };
    case 'a': return ctx.inZone && !shiftKey ? { kind: 'selectAll' } : null;
  }
  return null;
}
