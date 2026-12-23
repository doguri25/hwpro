import { describe, expect, test } from 'vitest';
import { keyAction } from '../keys';
import { FORMAT_KEYS, formatKey, type FormatAction } from './shortcuts';

type E = Parameters<typeof formatKey>[0];

/** 'Ctrl+Shift+L' 같은 표시 글자를 합성 키 이벤트로 바꾼다. mac이면 Ctrl 자리는 Cmd, Alt 자리는 Option. */
function fromLabel(label: string, code: string, mac: boolean, key?: string): E {
  const parts = label.split('+');
  const last = parts[parts.length - 1];
  const has = (n: string) => parts.includes(n);
  const isF = /^F\d+$/.test(last);
  return {
    key: key ?? (isF ? last : last.toLowerCase()),
    code,
    ctrlKey: !mac && has('Ctrl'),
    metaKey: mac && has('Cmd'),
    altKey: has(mac ? 'Option' : 'Alt'),
    shiftKey: has('Shift'),
    isComposing: false,
  };
}
const ev = (key: string, code: string, o: Partial<E> = {}): E => ({
  key,
  code,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  isComposing: false,
  ...o,
});

describe('FORMAT_KEYS 표', () => {
  test('모든 항목이 win·mac 두 쪽에서 같은 동작으로 풀린다', () => {
    expect(FORMAT_KEYS.length).toBeGreaterThan(20);
    for (const k of FORMAT_KEYS) {
      expect(formatKey(fromLabel(k.win, k.code, false), false), k.win).toEqual(k.action);
      expect(formatKey(fromLabel(k.mac, k.code, true), true), k.mac).toEqual(k.action);
    }
  });
  test.each(FORMAT_KEYS)('$win maps (한글 입력 상태 key여도 code로 먹는 조합)', (k) => {
    // Alt/Option 조합은 key가 무엇이든 code만 본다.
    if (k.win.startsWith('Alt') || k.win.startsWith('F')) {
      expect(formatKey(fromLabel(k.win, k.code, false, 'ı'), false)).toEqual(k.action);
      expect(formatKey(fromLabel(k.mac, k.code, true, 'ı'), true)).toEqual(k.action);
    }
    expect(typeof k.hancom).toBe('string');
  });
  test('같은 조합이 두 번 나오지 않는다', () => {
    const w = FORMAT_KEYS.map((k) => k.win);
    const m = FORMAT_KEYS.map((k) => k.mac);
    expect(new Set(w).size).toBe(w.length);
    expect(new Set(m).size).toBe(m.length);
  });
});

describe('formatKey', () => {
  test('mac option uses code not key', () => {
    expect(
      formatKey(ev('ı', 'KeyB', { altKey: true, shiftKey: true }), true),
    ).toEqual({ t: 'toggle', key: 'bold' });
  });
  test('ctrl+1 and ctrl+0 are not format', () => {
    expect(formatKey(ev('1', 'Digit1', { ctrlKey: true }), false)).toBeNull();
    expect(formatKey(ev('0', 'Digit0', { ctrlKey: true }), false)).toBeNull();
    expect(formatKey(ev('1', 'Digit1', { metaKey: true }), true)).toBeNull();
  });
  test('ctrl+shift+c is center, ctrl+c is not', () => {
    expect(formatKey(ev('C', 'KeyC', { ctrlKey: true, shiftKey: true }), false)).toEqual({
      t: 'align',
      value: 'center',
    } satisfies FormatAction);
    expect(formatKey(ev('c', 'KeyC', { ctrlKey: true }), false)).toBeNull();
    expect(formatKey(ev('c', 'KeyC', { metaKey: true }), true)).toBeNull();
  });
  test('한글 입력 상태(key가 한글)에서도 Ctrl+B와 Ctrl+Shift+M이 먹는다', () => {
    expect(formatKey(ev('ㅠ', 'KeyB', { ctrlKey: true }), false)).toEqual({ t: 'toggle', key: 'bold' });
    expect(formatKey(ev('ㅡ', 'KeyM', { ctrlKey: true, shiftKey: true }), false)).toEqual({
      t: 'align',
      value: 'justify',
    });
  });
  test('altgr is not alt+shift', () => {
    expect(formatKey(ev('b', 'KeyB', { ctrlKey: true, altKey: true, shiftKey: true }), false)).toBeNull();
    expect(formatKey(ev('l', 'KeyL', { ctrlKey: true, altKey: true }), false)).toBeNull();
  });
  test('맥에서 Ctrl은 쓰지 않고, 다른 쪽 모디파이어도 섞이지 않는다', () => {
    expect(formatKey(ev('b', 'KeyB', { ctrlKey: true }), true)).toBeNull();
    expect(formatKey(ev('b', 'KeyB', { metaKey: true }), false)).toBeNull();
    expect(formatKey(ev('b', 'KeyB', { metaKey: true, altKey: true }), true)).toBeNull();
  });
  test('Alt+L은 글자 도구, Alt+T는 문단 명령 목록, F6은 스타일', () => {
    expect(formatKey(ev('l', 'KeyL', { altKey: true }), false)).toEqual({ t: 'tool' });
    expect(formatKey(ev('¬', 'KeyL', { altKey: true }), true)).toEqual({ t: 'tool' });
    expect(formatKey(ev('t', 'KeyT', { altKey: true }), false)).toEqual({ t: 'bar', text: '/' });
    expect(formatKey(ev('F6', 'F6'), false)).toEqual({ t: 'bar', text: '/스타일 ' });
    expect(formatKey(ev('F6', 'F6', { shiftKey: true }), false)).toBeNull();
  });
  test('단계 명령 값', () => {
    const alt = (code: string) => formatKey(ev('x', code, { altKey: true, shiftKey: true }), false);
    expect(alt('KeyE')).toEqual({ t: 'step', key: 'size', by: 100 });
    expect(alt('KeyR')).toEqual({ t: 'step', key: 'size', by: -100 });
    expect(alt('KeyW')).toEqual({ t: 'step', key: 'spacing', by: 1 });
    expect(alt('KeyN')).toEqual({ t: 'step', key: 'spacing', by: -1 });
    expect(alt('KeyK')).toEqual({ t: 'step', key: 'ratio', by: 1 });
    expect(alt('KeyJ')).toEqual({ t: 'step', key: 'ratio', by: -1 });
    expect(alt('KeyZ')).toEqual({ t: 'step', key: 'line', by: 1 });
    expect(alt('KeyA')).toEqual({ t: 'step', key: 'line', by: -1 });
  });
  test('한글 조합 중이면 null', () => {
    expect(formatKey(ev('b', 'KeyB', { ctrlKey: true, isComposing: true }), false)).toBeNull();
    expect(formatKey(ev('l', 'KeyL', { altKey: true, isComposing: true }), false)).toBeNull();
  });
  test('Alt+Shift만으로 다른 글쇠나 모디파이어 없는 글자는 null', () => {
    expect(formatKey(ev('b', 'KeyB'), false)).toBeNull();
    expect(formatKey(ev('q', 'KeyQ', { altKey: true, shiftKey: true }), false)).toBeNull();
    expect(formatKey(ev('b', 'KeyB', { shiftKey: true, ctrlKey: true, altKey: false }), false)).toBeNull();
  });
});

describe('취소선', () => {
  test('Ctrl(Cmd)+Shift+X. 한글 입력 상태에서도 듣고, Shift가 없으면(오려 두기) 아니다', () => {
    const strike = { t: 'toggle', key: 'strike' };
    expect(formatKey(ev('ㅌ', 'KeyX', { ctrlKey: true, shiftKey: true }), false)).toEqual(strike);
    expect(formatKey(ev('X', 'KeyX', { metaKey: true, shiftKey: true }), true)).toEqual(strike);
    expect(formatKey(ev('x', 'KeyX', { ctrlKey: true }), false)).toBeNull();
  });
});

describe('keyAction은 모양 조합을 가로채지 않는다', () => {
  test('keyAction leaves format keys alone', () => {
    for (const k of FORMAT_KEYS) {
      for (const m of [false, true]) {
        const e = fromLabel(m ? k.mac : k.win, k.code, m);
        expect(keyAction(e, m), m ? k.mac : k.win).toBeNull();
      }
    }
  });
});
