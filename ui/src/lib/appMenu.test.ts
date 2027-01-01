import { describe, expect, test } from 'vitest';
import { APP_MENU, menuAction } from './appMenu';
import { onAppMenu } from './native';
import rust from '../../../src-tauri/src/app_menu.rs?raw';

describe('맥의 메뉴 막대', () => {
  test('Rust의 메뉴에 있는 이름을 모두 안다', () => {
    const ids = [...rust.matchAll(/ours\((?:"(\w+)"|([A-Z]+))/g)].map((m) => m[1] ?? new RegExp(`const ${m[2]}: &str = "(\\w+)"`).exec(rust)![1]);
    expect(ids).toEqual(['settings', 'newDoc', 'open', 'recent', 'close', 'save', 'copy', 'pdf', 'print']);
    for (const id of ids) expect(menuAction(id), id).not.toBeNull();
    expect(rust).toContain(`"${APP_MENU}"`);
  });
  test('글쇠와 같은 동작으로 바꾼다', () => {
    expect(menuAction('open')).toEqual({ key: 'open' });
    expect(menuAction('newDoc')).toEqual({ key: { kind: 'newDoc' } });
    expect(menuAction('recent')).toEqual({ feature: { kind: 'recent', arg: '' } });
    expect(menuAction('없는 것')).toBeNull();
  });
  test('브라우저에서는 듣지 않는다', () => {
    let called = 0;
    onAppMenu(() => void called++)();
    expect(called).toBe(0);
  });
});
