import { describe, expect, test } from 'vitest';
import { keyAction } from './keys';

type E = Parameters<typeof keyAction>[0];
const ev = (key: string, o: Partial<E> = {}): E => ({
  key,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  isComposing: false,
  ...o,
});
const mac = true;
const other = false;

describe('keyAction: 탭 넘기기', () => {
  test('Ctrl+Tab은 다음, Ctrl+Shift+Tab은 앞(맥도 Ctrl)', () => {
    for (const m of [mac, other]) {
      expect(keyAction(ev('Tab', { ctrlKey: true }), m)).toBe('next');
      expect(keyAction(ev('Tab', { ctrlKey: true, shiftKey: true }), m)).toBe('prev');
    }
  });
  test('Tab만이나 Cmd+Tab은 건드리지 않는다', () => {
    expect(keyAction(ev('Tab'), other)).toBeNull();
    expect(keyAction(ev('Tab', { metaKey: true }), mac)).toBeNull();
    expect(keyAction(ev('Tab', { metaKey: true }), other)).toBeNull();
  });
});

describe('keyAction: 모디파이어는 맥이면 Cmd, 아니면 Ctrl', () => {
  test('1~9는 {index: 0~8}', () => {
    expect(keyAction(ev('1', { ctrlKey: true }), other)).toEqual({ index: 0 });
    expect(keyAction(ev('9', { ctrlKey: true }), other)).toEqual({ index: 8 });
    expect(keyAction(ev('3', { metaKey: true }), mac)).toEqual({ index: 2 });
  });
  test('맥에서 Ctrl+숫자, 비맥에서 Meta+숫자는 무시', () => {
    expect(keyAction(ev('1', { ctrlKey: true }), mac)).toBeNull();
    expect(keyAction(ev('1', { metaKey: true }), other)).toBeNull();
  });
  test('W 닫기, O 열기(대문자·CapsLock 포함)', () => {
    expect(keyAction(ev('w', { ctrlKey: true }), other)).toBe('close');
    expect(keyAction(ev('W', { ctrlKey: true }), other)).toBe('close');
    expect(keyAction(ev('w', { metaKey: true }), mac)).toBe('close');
    expect(keyAction(ev('o', { ctrlKey: true }), other)).toBe('open');
    expect(keyAction(ev('o', { metaKey: true }), mac)).toBe('open');
  });
  test('Shift가 붙은 W·O·숫자는 다른 뜻이라 무시', () => {
    expect(keyAction(ev('w', { ctrlKey: true, shiftKey: true }), other)).toBeNull();
    expect(keyAction(ev('o', { metaKey: true, shiftKey: true }), mac)).toBeNull();
    expect(keyAction(ev('1', { ctrlKey: true, shiftKey: true }), other)).toBeNull();
  });
  test('= + - _ 0은 확대·축소·기본(Shift 허용)', () => {
    expect(keyAction(ev('=', { ctrlKey: true }), other)).toBe('zoomIn');
    expect(keyAction(ev('+', { ctrlKey: true, shiftKey: true }), other)).toBe('zoomIn');
    expect(keyAction(ev('-', { ctrlKey: true }), other)).toBe('zoomOut');
    expect(keyAction(ev('_', { ctrlKey: true, shiftKey: true }), other)).toBe('zoomOut');
    expect(keyAction(ev('0', { ctrlKey: true }), other)).toBe('zoomReset');
    expect(keyAction(ev('=', { metaKey: true }), mac)).toBe('zoomIn');
    expect(keyAction(ev('-', { metaKey: true }), mac)).toBe('zoomOut');
    expect(keyAction(ev('0', { metaKey: true }), mac)).toBe('zoomReset');
  });
});

describe('keyAction: 그 밖', () => {
  test('모디파이어 없이는 아무것도 아니다', () => {
    for (const k of ['1', 'w', 'o', '=', '-', '0', 'Enter', 'Escape', 'PageDown']) {
      expect(keyAction(ev(k), other)).toBeNull();
      expect(keyAction(ev(k), mac)).toBeNull();
    }
  });
  test('한글 조합 중에는 모두 null', () => {
    expect(keyAction(ev('Tab', { ctrlKey: true, isComposing: true }), other)).toBeNull();
    expect(keyAction(ev('w', { ctrlKey: true, isComposing: true }), other)).toBeNull();
    expect(keyAction(ev('=', { metaKey: true, isComposing: true }), mac)).toBeNull();
  });
});
