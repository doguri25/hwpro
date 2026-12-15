import { describe, expect, test } from 'vitest';
import { keyAction } from '../keys';
import { editIntent } from './editKeys';

type K = Parameters<typeof editIntent>[0];
const k = (key: string, m: Partial<K> = {}): K => ({ key, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...m });
/** 플랫폼별 Mod 글쇠. */
const mod = (mac: boolean): Partial<K> => (mac ? { metaKey: true } : { ctrlKey: true });

describe.each([
  ['linux', false],
  ['mac', true],
])('editIntent (%s)', (_n, mac) => {
  test('enter backspace delete', () => {
    expect(editIntent(k('Enter'), mac)).toEqual({ kind: 'enter' });
    expect(editIntent(k('Backspace'), mac)).toEqual({ kind: 'backspace' });
    expect(editIntent(k('Delete'), mac)).toEqual({ kind: 'delete' });
  });

  test('tab types a tab only without modifiers', () => {
    expect(editIntent(k('Tab'), mac)).toEqual({ kind: 'type', text: '\t' });
    expect(editIntent(k('Tab', { shiftKey: true }), mac)).toBeNull();
    expect(editIntent(k('Tab', { ctrlKey: true }), mac)).toBeNull();
  });

  test('arrows move and shift extends', () => {
    const names = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' } as const;
    for (const [key, motion] of Object.entries(names)) {
      expect(editIntent(k(key), mac)).toEqual({ kind: 'move', motion, extend: false });
      expect(editIntent(k(key, { shiftKey: true }), mac)).toEqual({ kind: 'move', motion, extend: true });
    }
  });

  test('home end and mod+home end', () => {
    expect(editIntent(k('Home'), mac)).toEqual({ kind: 'move', motion: 'lineStart', extend: false });
    expect(editIntent(k('End', { shiftKey: true }), mac)).toEqual({ kind: 'move', motion: 'lineEnd', extend: true });
    expect(editIntent(k('Home', mod(mac)), mac)).toEqual({ kind: 'move', motion: 'docStart', extend: false });
    expect(editIntent(k('End', { ...mod(mac), shiftKey: true }), mac)).toEqual({ kind: 'move', motion: 'docEnd', extend: true });
  });

  test('undo and redo', () => {
    expect(editIntent(k('z', mod(mac)), mac)).toEqual({ kind: 'undo' });
    expect(editIntent(k('Z', { ...mod(mac), shiftKey: true }), mac)).toEqual({ kind: 'redo' });
    expect(editIntent(k('z', { ...mod(mac), shiftKey: true }), mac)).toEqual({ kind: 'redo' });
  });

  test('ctrl+y redoes only off mac', () => {
    expect(editIntent(k('y', { ctrlKey: true }), mac)).toEqual(mac ? null : { kind: 'redo' });
    expect(editIntent(k('y', { metaKey: true }), mac)).toBeNull();
  });

  test('copy cut paste', () => {
    expect(editIntent(k('c', mod(mac)), mac)).toBe('copy');
    expect(editIntent(k('x', mod(mac)), mac)).toEqual({ kind: 'cut' });
    expect(editIntent(k('v', mod(mac)), mac)).toBeNull();
  });

  test('the other platform modifier is ignored', () => {
    const other: Partial<K> = mac ? { ctrlKey: true } : { metaKey: true };
    for (const key of ['z', 'c', 'x', 'Home', 'ArrowLeft', 'Enter']) expect(editIntent(k(key, other), mac)).toBeNull();
  });

  test('alt combinations and plain letters are not ours', () => {
    expect(editIntent(k('ArrowLeft', { altKey: true }), mac)).toBeNull();
    expect(editIntent(k('a'), mac)).toBeNull();
    expect(editIntent(k('F5'), mac)).toBeNull();
    expect(editIntent(k('Escape'), mac)).toBeNull();
  });

  test('window shortcuts pass through', () => {
    const events: K[] = [
      k('w', mod(mac)), k('W', mod(mac)), k('o', mod(mac)),
      k('1', mod(mac)), k('9', mod(mac)), k('0', mod(mac)),
      k('=', mod(mac)), k('+', { ...mod(mac), shiftKey: true }), k('-', mod(mac)), k('_', { ...mod(mac), shiftKey: true }),
      k('Tab', { ctrlKey: true }), k('Tab', { ctrlKey: true, shiftKey: true }),
    ];
    for (const e of events) {
      expect(editIntent(e, mac), JSON.stringify(e)).toBeNull();
      // 같은 사건을 keyAction은 실제로 받는다(맥의 Ctrl+Tab·Cmd+키 모두).
      expect(keyAction({ ...e, isComposing: false }, mac), JSON.stringify(e)).not.toBeNull();
    }
  });
});
