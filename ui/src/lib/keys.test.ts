import { describe, expect, test } from 'vitest';
import { keyAction, keysFor, shortcutLetter } from './keys';
import { formatKey } from './format/shortcuts';
import { editIntent } from './edit/editKeys';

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

describe('shortcutLetter: 한글 입력 상태에서는 e.code로 물러선다', () => {
  test('ASCII 글자·숫자 key는 그대로(소문자)', () => {
    expect(shortcutLetter({ key: 'W' })).toBe('w');
    expect(shortcutLetter({ key: 's', code: 'KeyS' })).toBe('s');
    expect(shortcutLetter({ key: '3', code: 'Digit3' })).toBe('3');
  });
  test('key가 ASCII면 key가 이긴다(드보락 등 배열 존중)', () => {
    expect(shortcutLetter({ key: 'z', code: 'KeyW' })).toBe('z');
  });
  test('자모·Process면 code의 글자', () => {
    expect(shortcutLetter({ key: 'ㅋ', code: 'KeyZ' })).toBe('z');
    expect(shortcutLetter({ key: 'Process', code: 'KeyZ' })).toBe('z');
    expect(shortcutLetter({ key: 'ㄴ', code: 'KeyS' })).toBe('s');
    expect(shortcutLetter({ key: 'Process', code: 'Digit0' })).toBe('0');
  });
  test('그 밖은 null', () => {
    expect(shortcutLetter({ key: 'ㅋ' })).toBeNull();
    expect(shortcutLetter({ key: 'Enter', code: 'Enter' })).toBeNull();
    expect(shortcutLetter({ key: 'ㅋ', code: 'Numpad1' })).toBeNull();
    expect(shortcutLetter({ key: '=', code: 'Equal' })).toBeNull();
  });
});

describe('keyAction: 지금 저장과 한글 입력 상태', () => {
  test('Mod+S는 save(Shift면 사본)', () => {
    expect(keyAction(ev('s', { ctrlKey: true }), other)).toBe('save');
    expect(keyAction(ev('S', { metaKey: true }), mac)).toBe('save');
    expect(keyAction(ev('s', { ctrlKey: true, shiftKey: true }), other)).toBe('copy');
    expect(keyAction(ev('s', { metaKey: true }), other)).toBeNull();
    expect(keyAction(ev('s'), other)).toBeNull();
  });
  test('자모로 와도 code로 동작한다', () => {
    expect(keyAction(ev('ㅈ', { code: 'KeyW', ctrlKey: true }), other)).toBe('close');
    expect(keyAction(ev('ㅐ', { code: 'KeyO', ctrlKey: true }), other)).toBe('open');
    expect(keyAction(ev('ㄴ', { code: 'KeyS', ctrlKey: true }), other)).toBe('save');
    expect(keyAction(ev('Process', { code: 'KeyS', metaKey: true }), mac)).toBe('save');
    expect(keyAction(ev('Process', { code: 'Digit2', ctrlKey: true }), other)).toEqual({ index: 1 });
    expect(keyAction(ev('Process', { code: 'Digit0', ctrlKey: true }), other)).toBe('zoomReset');
  });
  test('key가 ASCII면 code를 보지 않는다', () => {
    expect(keyAction(ev('z', { code: 'KeyW', ctrlKey: true }), other)).toBeNull();
  });
});

describe('keyAction: 찾기', () => {
  test('Mod+F는 find, 한글 입력 상태에서도', () => {
    expect(keyAction(ev('f', { ctrlKey: true }), other)).toBe('find');
    expect(keyAction(ev('ㄹ', { code: 'KeyF', metaKey: true }), mac)).toBe('find');
    expect(keyAction(ev('F', { ctrlKey: true, shiftKey: true }), other)).toBeNull();
    expect(keyAction(ev('f', { metaKey: true }), other)).toBeNull();
  });
});

describe('keyAction: 모양 단축키는 가로채지 않는다', () => {
  test('Ctrl/Cmd+B·I·U, Ctrl+Shift+L/C/R/M, Alt+Shift+E 등은 null', () => {
    for (const m of [mac, other]) {
      const mod = m ? { metaKey: true } : { ctrlKey: true };
      for (const k of ['b', 'i', 'u']) expect(keyAction(ev(k, mod), m)).toBeNull();
      for (const k of ['L', 'C', 'R', 'M']) expect(keyAction(ev(k, { ...mod, shiftKey: true }), m)).toBeNull();
      expect(keyAction(ev('E', { shiftKey: true }), m)).toBeNull();
      expect(keyAction(ev('l'), m)).toBeNull();
      expect(keyAction(ev('F6'), m)).toBeNull();
    }
  });
});

describe('keyAction: 새 문서', () => {
  test('Ctrl+N, Cmd+N, Alt+N은 새 문서(한글 입력 상태에서도 code로)', () => {
    expect(keyAction(ev('n', { code: 'KeyN', ctrlKey: true }), other)).toEqual({ kind: 'newDoc' });
    expect(keyAction(ev('n', { code: 'KeyN', metaKey: true }), mac)).toEqual({ kind: 'newDoc' });
    expect(keyAction(ev('ㅜ', { code: 'KeyN', ctrlKey: true }), other)).toEqual({ kind: 'newDoc' });
    expect(keyAction(ev('ㅜ', { code: 'KeyN', altKey: true }), other)).toEqual({ kind: 'newDoc' });
    expect(keyAction(ev('˜', { code: 'KeyN', altKey: true }), mac)).toEqual({ kind: 'newDoc' });
  });
  test('Alt+G는 쪽으로 가기(한글 입력 상태·맥 Option도 code로)', () => {
    expect(keyAction(ev('ㅎ', { code: 'KeyG', altKey: true }), other)).toBe('goPage');
    expect(keyAction(ev('©', { code: 'KeyG', altKey: true }), mac)).toBe('goPage');
    expect(keyAction(ev('G', { code: 'KeyG', altKey: true, shiftKey: true }), other)).toBeNull();
  });
  test('Alt+Shift+N(자간 좁게)·Ctrl+Shift+N·Ctrl+Alt+N은 새 문서가 아니다', () => {
    expect(keyAction(ev('N', { code: 'KeyN', altKey: true, shiftKey: true }), other)).toBeNull();
    expect(keyAction(ev('N', { code: 'KeyN', ctrlKey: true, shiftKey: true }), other)).toBeNull();
    expect(keyAction(ev('n', { code: 'KeyN', ctrlKey: true, altKey: true }), other)).toBeNull();
    expect(keyAction(ev('n', { code: 'KeyN', metaKey: true, altKey: true }), mac)).toBeNull();
  });
  test('맥에서 Ctrl+N, 비맥에서 Meta+N은 무시. 조합 중이면 null. N 없는 Alt는 null', () => {
    expect(keyAction(ev('n', { code: 'KeyN', ctrlKey: true }), mac)).toBeNull();
    expect(keyAction(ev('n', { code: 'KeyN', metaKey: true }), other)).toBeNull();
    expect(keyAction(ev('n', { code: 'KeyN', ctrlKey: true, isComposing: true }), other)).toBeNull();
    expect(keyAction(ev('x', { code: 'KeyX', altKey: true }), other)).toBeNull();
    expect(keyAction(ev('n', { code: 'KeyN' }), other)).toBeNull();
  });
});

describe('keyAction: 첫 바퀴 기능 글쇠', () => {
  test('key_action_pdf_print_record', () => {
    for (const m of [mac, other]) {
      const mod = m ? { metaKey: true } : { ctrlKey: true };
      // PDF: Mod+Shift+E(한글 입력 상태에서도 code로), 인쇄: Mod+P, 녹음: Mod+Alt(Option)+R(code로만).
      expect(keyAction(ev('E', { ...mod, shiftKey: true, code: 'KeyE' }), m)).toBe('pdf');
      expect(keyAction(ev('ㄸ', { ...mod, shiftKey: true, code: 'KeyE' }), m)).toBe('pdf');
      expect(keyAction(ev('p', { ...mod, code: 'KeyP' }), m)).toBe('print');
      expect(keyAction(ev('ㅔ', { ...mod, code: 'KeyP' }), m)).toBe('print');
      expect(keyAction(ev(m ? '®' : 'r', { ...mod, altKey: true, code: 'KeyR' }), m)).toBe('record');
      // 조합 중에는 끼어들지 않는다.
      expect(keyAction(ev('p', { ...mod, code: 'KeyP', isComposing: true }), m)).toBeNull();
      expect(keyAction(ev('E', { ...mod, shiftKey: true, code: 'KeyE', isComposing: true }), m)).toBeNull();
      expect(keyAction(ev('r', { ...mod, altKey: true, code: 'KeyR', isComposing: true }), m)).toBeNull();
      // 이웃 조합은 아니다: Shift 붙은 P, Alt 붙은 P·Shift+E, Shift 붙은 녹음, 모디파이어 없는 Alt+R, Alt+Shift+E(글자 크게).
      expect(keyAction(ev('P', { ...mod, shiftKey: true, code: 'KeyP' }), m)).toBeNull();
      expect(keyAction(ev('p', { ...mod, altKey: true, code: 'KeyP' }), m)).toBeNull();
      expect(keyAction(ev('E', { ...mod, altKey: true, shiftKey: true, code: 'KeyE' }), m)).toBeNull();
      expect(keyAction(ev('R', { ...mod, altKey: true, shiftKey: true, code: 'KeyR' }), m)).toBeNull();
      expect(keyAction(ev('r', { altKey: true, code: 'KeyR' }), m)).toBeNull();
      expect(keyAction(ev('E', { altKey: true, shiftKey: true, code: 'KeyE' }), m)).toBeNull();
      // 다른 플랫폼의 모디파이어로는 아니다.
      const wrong = m ? { ctrlKey: true } : { metaKey: true };
      expect(keyAction(ev('p', { ...wrong, code: 'KeyP' }), m)).toBeNull();
      expect(keyAction(ev('E', { ...wrong, shiftKey: true, code: 'KeyE' }), m)).toBeNull();
      // 새 글쇠는 모양·편집 글쇠가 쓰지 않는다(겹치지 않음).
      const fresh = [
        ev('E', { ...mod, shiftKey: true, code: 'KeyE' }),
        ev('p', { ...mod, code: 'KeyP' }),
        ev('r', { ...mod, altKey: true, code: 'KeyR' }),
      ];
      for (const e of fresh) {
        expect(formatKey({ ...e, altKey: e.altKey ?? false }, m)).toBeNull();
        expect(editIntent({ ...e, altKey: e.altKey ?? false }, m)).toBeNull();
      }
      // 기존 글쇠는 그대로다.
      expect(keyAction(ev('s', { ...mod, code: 'KeyS' }), m)).toBe('save');
      expect(keyAction(ev('f', { ...mod, code: 'KeyF' }), m)).toBe('find');
      expect(keyAction(ev('w', { ...mod, code: 'KeyW' }), m)).toBe('close');
      expect(keyAction(ev('o', { ...mod, code: 'KeyO' }), m)).toBe('open');
      expect(keyAction(ev('n', { ...mod, code: 'KeyN' }), m)).toEqual({ kind: 'newDoc' });
      expect(keyAction(ev('3', { ...mod, code: 'Digit3' }), m)).toEqual({ index: 2 });
      expect(keyAction(ev('=', mod), m)).toBe('zoomIn');
      expect(keyAction(ev('_', { ...mod, shiftKey: true }), m)).toBe('zoomOut');
      expect(keyAction(ev('0', mod), m)).toBe('zoomReset');
      expect(keyAction(ev('Tab', { ctrlKey: true }), m)).toBe('next');
      for (const k of ['L', 'C', 'R', 'M']) {
        expect(keyAction(ev(k, { ...mod, shiftKey: true, code: `Key${k}` }), m)).toBeNull();
        expect(formatKey({ ...ev(k, { ...mod, shiftKey: true, code: `Key${k}` }), altKey: false }, m)).toEqual({
          t: 'align',
          value: { L: 'left', C: 'center', R: 'right', M: 'justify' }[k],
        });
      }
      expect(formatKey({ ...ev('E', { altKey: true, shiftKey: true, code: 'KeyE' }), altKey: true }, m)).toEqual({ t: 'step', key: 'size', by: 100 });
      expect(formatKey({ ...ev('b', { ...mod, code: 'KeyB' }), altKey: false }, m)).toEqual({ t: 'toggle', key: 'bold' });
    }
  });
});

describe('keysFor', () => {
  test('names the key of this computer', () => {
    expect(keysFor('Ctrl+Z로 되돌릴 수 있습니다.', true)).toBe('Cmd+Z로 되돌릴 수 있습니다.');
    expect(keysFor('Ctrl+Z로 되돌릴 수 있습니다.', false)).toBe('Ctrl+Z로 되돌릴 수 있습니다.');
    expect(keysFor('Ctrl+Tab · Ctrl+Shift+Tab · Ctrl+Shift+E', true)).toBe('Ctrl+Tab · Ctrl+Shift+Tab · Cmd+Shift+E');
  });
});
