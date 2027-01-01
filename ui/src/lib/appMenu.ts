// 맥의 메뉴 막대에서 고른 일(src-tauri/src/app_menu.rs). 글쇠로 한 것과 같은 동작으로 바꾼다.
import type { KeyAction } from './keys';
import type { FeatureCommand } from './chrome/commands';

/** Rust가 메뉴를 골랐다고 알리는 이벤트. 페이로드는 아래 이름 하나다. */
export const APP_MENU = 'bitgeul://menu';

/** 메뉴의 이름 → 할 일. 모르는 이름이면 null. */
export function menuAction(id: string): { key: KeyAction } | { feature: FeatureCommand } | null {
  switch (id) {
    case 'newDoc':
      return { key: { kind: 'newDoc' } };
    case 'open':
    case 'close':
    case 'save':
    case 'copy':
    case 'pdf':
    case 'print':
      return { key: id };
    case 'recent':
    case 'settings':
      return { feature: { kind: id, arg: '' } };
    default:
      return null;
  }
}
