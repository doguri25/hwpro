// 한컴 표 글쇠 → 표 의도. 표에 없는 글쇠는 null로 둬서 지금 길(editIntent·keyAction)로 간다.
// Ctrl+Tab은 앱 탭 바꾸기(keys.ts)라 어떤 경우에도 가져가지 않는다. 맥의 ⌘ 글쇠(⌘S 저장 등)도 가져가지 않는다.
import type { Motion } from '../protocol';

type KeyEv = Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'> & { code?: string };

export type Dir = Extract<Motion, 'left' | 'right' | 'up' | 'down'>;

export type TableIntent =
  | { kind: 'nextCell' }
  | { kind: 'prevCell' }
  | { kind: 'insertRowBelow' }
  | { kind: 'selectCell' }
  | { kind: 'moveSel'; dir: Dir }
  | { kind: 'extendSel'; dir: Dir }
  | { kind: 'clearSel' }
  | { kind: 'merge' }
  | { kind: 'split' }
  | { kind: 'clearCells' }
  | { kind: 'openInsertList' }
  | { kind: 'openDeleteList' }
  | { kind: 'releaseAndType' };

/** 칸을 고른 채 누르면 가진 목록의 칸 짜임으로 무엇을 할지 정하는 글쇠. */
export const BY_LIST: ReadonlySet<TableIntent['kind'] | undefined> = new Set(['moveSel', 'extendSel', 'nextCell', 'prevCell', 'clearSel', 'split'] as const);

export type TableKeyState = {
  /** 커서가 표 칸 안. */
  inCell: boolean;
  /** 앞선 누르기·이동·고침이 아직 도는 중이라 커서가 어디에 놓일지 모른다. */
  moving?: boolean;
  /** 칸 선택이 있다. */
  cellSel: boolean;
  /** 한글 조합 중(조합이 이미 시작돼 있다). */
  composing: boolean;
};

const DIRS: Record<string, Dir> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' };

export function tableIntent(e: KeyEv, state: TableKeyState): TableIntent | null {
  const { inCell, cellSel, composing } = state;
  if (composing) return null;
  const { key, shiftKey } = e;
  const bare = !e.ctrlKey && !e.metaKey && !e.altKey;
  // 칸으로 가는 중에 누른 Tab을 여기서 정하면 칸 안에 탭 글자가 들어가고(Tab) 초점이 편집기 밖으로 나간다(Shift+Tab):
  // 표 길이 제 차례의 커서로 정한다.
  if (!inCell && !cellSel) return state.moving && key === 'Tab' && bare ? { kind: shiftKey ? 'prevCell' : 'nextCell' } : null;

  // Alt+Insert·Alt+Delete: 칸 안에서 넣기·지우기 목록. 칸 선택 중에도 칸 안이다.
  if (e.altKey && !e.ctrlKey && !e.metaKey && !shiftKey && inCell) {
    if (key === 'Insert') return { kind: 'openInsertList' };
    if (key === 'Delete') return { kind: 'openDeleteList' };
    return null;
  }

  if (cellSel) {
    if (!bare) return null;
    const dir = DIRS[key];
    if (dir) return shiftKey ? { kind: 'extendSel', dir } : { kind: 'moveSel', dir };
    switch (key) {
      case 'Escape': return shiftKey ? null : { kind: 'clearSel' };
      // 받지 않으면 초점이 편집면 밖으로 나간다(칸을 붙인 바로 뒤에도 칸이 골라져 있다).
      case 'Tab': return { kind: shiftKey ? 'prevCell' : 'nextCell' };
      case 'Delete':
      case 'Backspace': return shiftKey ? null : { kind: 'clearCells' };
    }
    // M·S는 key가 'ㅡ'·'ㄴ'·'Process'여도 e.code로 읽는다. 다만 앱의 웹뷰에서는 한글 상태의 글쇠가 code 없이 오거나(우분투) 자모가 먼저
    // 들어간 뒤에 온다(맥): 그때는 자모가 커서 칸에 들어간다. 들어온 'ㄴ'을 S로 듣지 않는다: '나'의 첫 글자와 가릴 수 없다.
    if (!shiftKey) {
      if (e.code === 'KeyM') return { kind: 'merge' };
      if (e.code === 'KeyS') return { kind: 'split' };
    }
    // 그 밖의 글자·조합 시작: 선택을 풀고 커서 칸에 입력.
    if (key.length === 1 || key === 'Process') return { kind: 'releaseAndType' };
    return null;
  }

  // 아래는 칸 안, 칸 선택 없음.
  if (key === 'Tab') {
    if (!bare) return null;
    return shiftKey ? { kind: 'prevCell' } : { kind: 'nextCell' };
  }
  if (key === 'Enter') return e.ctrlKey && !e.metaKey && !e.altKey && !shiftKey ? { kind: 'insertRowBelow' } : null;
  if (key === 'F5') return bare && !shiftKey ? { kind: 'selectCell' } : null;
  return null;
}
