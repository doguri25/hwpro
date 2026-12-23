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
    for (const inCell of [false, true]) expect(editIntent(k('Enter', { shiftKey: true }), mac, { inCell })).toEqual({ kind: 'enter', soft: true });
    expect(editIntent(k('Backspace'), mac)).toEqual({ kind: 'backspace' });
    expect(editIntent(k('Delete'), mac)).toEqual({ kind: 'delete' });
  });

  test('mod+enter breaks the page outside a table cell', () => {
    expect(editIntent(k('Enter', mod(mac)), mac)).toEqual({ kind: 'pageBreak' });
    // 칸 안에서는 나눌 수 없다: 표 길이 받지 않은 것은 삼킨다(줄 바꿈으로도 새지 않는다).
    expect(editIntent(k('Enter', mod(mac)), mac, { inCell: true })).toBe('swallow');
    expect(editIntent(k('Enter', { ...mod(mac), shiftKey: true }), mac)).toBeNull();
    expect(editIntent(k('Enter', { ...mod(mac), altKey: true }), mac)).toBeNull();
  });

  test('tab types a tab only without modifiers', () => {
    expect(editIntent(k('Tab'), mac)).toEqual({ kind: 'type', text: '\t' });
    expect(editIntent(k('Tab', { shiftKey: true }), mac)).toBeNull();
    expect(editIntent(k('Tab', { ctrlKey: true }), mac)).toBeNull();
  });

  test('tab in a table cell makes no tab character (table path takes it)', () => {
    expect(editIntent(k('Tab'), mac, { inCell: true })).toBeNull();
    expect(editIntent(k('Tab'), mac, { inCell: false })).toEqual({ kind: 'type', text: '\t' });
    // 칸 안 F5는 표 정보가 아직 없어도 브라우저로 보내지 않는다. 칸 밖 F5·Shift+F5는 그대로 둔다.
    expect(editIntent(k('F5'), mac, { inCell: true })).toBe('swallow');
    expect(editIntent(k('F5'), mac, { inCell: false })).toBeNull();
    expect(editIntent(k('F5', { shiftKey: true }), mac, { inCell: true })).toBeNull();
    // 다른 글쇠는 칸 안에서도 같다.
    expect(editIntent(k('Enter'), mac, { inCell: true })).toEqual({ kind: 'enter' });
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

  test('Mod+A는 모두 고른다(한글 입력 상태에서도)', () => {
    expect(editIntent(k('a', mod(mac)), mac)).toEqual({ kind: 'selectAll' });
    expect(editIntent(k('ㅁ', { ...mod(mac), code: 'KeyA' }), mac, { inCell: true })).toEqual({ kind: 'selectAll' });
    expect(editIntent(k('A', { ...mod(mac), shiftKey: true }), mac)).toBeNull();
  });

  test('the other platform modifier is ignored', () => {
    const other: Partial<K> = mac ? { ctrlKey: true } : { metaKey: true };
    for (const key of ['z', 'c', 'x', 'Home', 'ArrowLeft', 'Enter']) expect(editIntent(k(key, other), mac)).toBeNull();
  });

  test('낱말 이동과 지우기: 맥은 Option, 우분투는 Ctrl', () => {
    const word: Partial<K> = mac ? { altKey: true } : { ctrlKey: true };
    for (const shiftKey of [false, true]) {
      expect(editIntent(k('ArrowLeft', { ...word, shiftKey }), mac)).toEqual({ kind: 'move', motion: 'wordLeft', extend: shiftKey });
      expect(editIntent(k('ArrowRight', { ...word, shiftKey }), mac)).toEqual({ kind: 'move', motion: 'wordRight', extend: shiftKey });
      expect(editIntent(k('Backspace', { ...word, shiftKey }), mac)).toEqual({ kind: 'backspace', by: 'wordLeft' });
      expect(editIntent(k('Delete', { ...word, shiftKey }), mac)).toEqual({ kind: 'delete', by: 'wordRight' });
    }
    // 다른 꾸밈 글쇠가 섞이면 우리 것이 아니다.
    for (const more of [{ ctrlKey: true, altKey: true }, { metaKey: true, altKey: true }, { ctrlKey: true, metaKey: true }]) {
      for (const key of ['ArrowLeft', 'ArrowUp', 'Backspace', 'Delete']) expect(editIntent(k(key, more), mac)).toBeNull();
    }
    for (const key of ['ArrowUp', 'ArrowDown']) expect(editIntent(k(key, word), mac)).toBeNull();
  });

  test('줄과 문서의 처음·끝, 줄 처음까지 지우기는 맥의 Cmd', () => {
    const names = { ArrowLeft: 'lineStart', ArrowRight: 'lineEnd', ArrowUp: 'docStart', ArrowDown: 'docEnd' } as const;
    for (const [key, motion] of Object.entries(names)) {
      for (const shiftKey of [false, true]) {
        expect(editIntent(k(key, { metaKey: true, shiftKey }), mac)).toEqual(mac ? { kind: 'move', motion, extend: shiftKey } : null);
      }
    }
    expect(editIntent(k('Backspace', { metaKey: true }), mac)).toEqual(mac ? { kind: 'backspace', by: 'lineStart' } : null);
    expect(editIntent(k('Delete', { metaKey: true }), mac)).toBeNull();
  });

  test('alt combinations and plain letters are not ours', () => {
    if (!mac) for (const key of ['ArrowLeft', 'Backspace', 'Delete']) expect(editIntent(k(key, { altKey: true }), mac)).toBeNull();
    expect(editIntent(k('Home', { altKey: true }), mac)).toBeNull();
    expect(editIntent(k('n', { altKey: true }), mac)).toBeNull();
    expect(editIntent(k('a'), mac)).toBeNull();
    expect(editIntent(k('F5'), mac)).toBeNull();
    expect(editIntent(k('Escape'), mac)).toBeNull();
  });

  test('window shortcuts pass through', () => {
    const events: K[] = [
      k('w', mod(mac)), k('W', mod(mac)), k('o', mod(mac)), k('s', mod(mac)),
      k('ㅈ', { ...mod(mac), code: 'KeyW' }), k('ㄴ', { ...mod(mac), code: 'KeyS' }), k('Process', { ...mod(mac), code: 'KeyO' }),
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

  test('한글 입력 상태: 자모·Process로 와도 code로 받는다', () => {
    expect(editIntent(k('ㅋ', { ...mod(mac), code: 'KeyZ' }), mac)).toEqual({ kind: 'undo' });
    expect(editIntent(k('Process', { ...mod(mac), code: 'KeyZ' }), mac)).toEqual({ kind: 'undo' });
    expect(editIntent(k('ㅋ', { ...mod(mac), shiftKey: true, code: 'KeyZ' }), mac)).toEqual({ kind: 'redo' });
    expect(editIntent(k('ㅊ', { ...mod(mac), code: 'KeyC' }), mac)).toBe('copy');
    expect(editIntent(k('ㅌ', { ...mod(mac), code: 'KeyX' }), mac)).toEqual({ kind: 'cut' });
    expect(editIntent(k('ㅛ', { ctrlKey: true, code: 'KeyY' }), mac)).toEqual(mac ? null : { kind: 'redo' });
    // key가 ASCII면 key가 이긴다(드보락): z 글쇠가 W 자리에 있어도 되돌리기다.
    expect(editIntent(k('z', { ...mod(mac), code: 'KeyW' }), mac)).toEqual({ kind: 'undo' });
    // Mod 없는 자모는 글쇠 의도가 아니다(입력기 몫).
    expect(editIntent(k('ㅋ', { code: 'KeyZ' }), mac)).toBeNull();
  });
});
