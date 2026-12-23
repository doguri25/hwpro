// 종이의 오른쪽 단추 메뉴의 판정(켜고 끄기, 고른 글 안팎, 메뉴 글쇠). 화면과 무관한 순수 함수.
import type { ToolItem } from '../chrome/contextTool';
import type { SelRect } from '../protocol';
import { selBoxes, type PagePlace } from './geometry';
import { PAPER_MENU_TEXT as T } from './paperMenuText';

export type PaperMenuId = 'cut' | 'copy' | 'paste' | 'selectAll';

/**
 * `editable`: 편집 세션이 있다(타자를 받는 문서). `hasSelection`: 비지 않은 글 선택이나 고른 칸이 있다. `draft`: 아직 없는 머리말·꼬리말에 서 있다
 * (고를 글이 없다. 붙여넣으면 만들어진다).
 */
export function paperMenuItems(s: { editable: boolean; hasSelection: boolean; draft?: boolean }): ToolItem[] {
  return [
    { id: 'cut', label: T.cut, disabled: !(s.editable && s.hasSelection) },
    { id: 'copy', label: T.copy, disabled: !s.hasSelection },
    { id: 'paste', label: T.paste, disabled: !s.editable },
    { id: 'selectAll', label: T.selectAll, disabled: !s.editable || !!s.draft },
  ];
}

/** 스크롤 내용 좌표의 점이 고른 글이나 칸의 네모(여러 줄·여러 쪽) 안인가. */
export function inSelection(places: PagePlace[], rects: SelRect[], x: number, y: number): boolean {
  return selBoxes(places, rects).some((b) => x >= b.left && x <= b.left + b.width && y >= b.top && y <= b.top + b.height);
}

/** 메뉴를 여는 글쇠: 메뉴 키 또는 Shift+F10. */
export function isMenuKey(e: Pick<KeyboardEvent, 'key' | 'shiftKey' | 'ctrlKey' | 'metaKey' | 'altKey'>): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey) return false;
  return e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey);
}
