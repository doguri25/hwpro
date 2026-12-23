import { describe, expect, test } from 'vitest';
import { tableIntent, type TableKeyState } from './tableKeys';

type K = Parameters<typeof tableIntent>[0];
const k = (key: string, m: Partial<K> = {}): K => ({ key, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...m });
const IN: TableKeyState = { inCell: true, cellSel: false, composing: false };
const SEL: TableKeyState = { inCell: true, cellSel: true, composing: false };
const OUT: TableKeyState = { inCell: false, cellSel: false, composing: false };

describe('tableIntent', () => {
  test('tab / shift+tab only in cell', () => {
    expect(tableIntent(k('Tab'), IN)).toEqual({ kind: 'nextCell' });
    expect(tableIntent(k('Tab', { shiftKey: true }), IN)).toEqual({ kind: 'prevCell' });
    // 칸을 고른 채로도(붙인 바로 뒤, F5) 초점이 편집면 밖으로 나가지 않는다.
    expect(tableIntent(k('Tab'), SEL)).toEqual({ kind: 'nextCell' });
    expect(tableIntent(k('Tab', { shiftKey: true }), SEL)).toEqual({ kind: 'prevCell' });
    expect(tableIntent(k('Tab'), OUT)).toBeNull();
    expect(tableIntent(k('Tab', { shiftKey: true }), OUT)).toBeNull();
    // 커서가 옮겨지는 중이면 어디에 놓일지 모른다: 제 차례에 정하게 넘긴다.
    expect(tableIntent(k('Tab'), { ...OUT, moving: true })).toEqual({ kind: 'nextCell' });
    expect(tableIntent(k('Tab', { shiftKey: true }), { ...OUT, moving: true })).toEqual({ kind: 'prevCell' });
    for (const m of [{ ctrlKey: true }, { ctrlKey: true, shiftKey: true }]) expect(tableIntent(k('Tab', m), { ...OUT, moving: true })).toBeNull();
    expect(tableIntent(k('F5'), { ...OUT, moving: true })).toBeNull();
  });

  test('ctrl+tab is never taken', () => {
    for (const st of [IN, SEL, OUT]) {
      expect(tableIntent(k('Tab', { ctrlKey: true }), st)).toBeNull();
      expect(tableIntent(k('Tab', { ctrlKey: true, shiftKey: true }), st)).toBeNull();
      expect(tableIntent(k('Tab', { metaKey: true }), st)).toBeNull();
    }
  });

  test('ctrl+enter in cell inserts row', () => {
    expect(tableIntent(k('Enter', { ctrlKey: true }), IN)).toEqual({ kind: 'insertRowBelow' });
    expect(tableIntent(k('Enter', { ctrlKey: true }), OUT)).toBeNull();
    expect(tableIntent(k('Enter'), IN)).toBeNull();
  });

  test('f5 selects cell, again does nothing', () => {
    expect(tableIntent(k('F5'), IN)).toEqual({ kind: 'selectCell' });
    expect(tableIntent(k('F5'), SEL)).toBeNull();
    expect(tableIntent(k('F5'), OUT)).toBeNull();
  });

  test('arrows move or extend only with cellSel', () => {
    expect(tableIntent(k('ArrowLeft'), SEL)).toEqual({ kind: 'moveSel', dir: 'left' });
    expect(tableIntent(k('ArrowDown'), SEL)).toEqual({ kind: 'moveSel', dir: 'down' });
    expect(tableIntent(k('ArrowRight', { shiftKey: true }), SEL)).toEqual({ kind: 'extendSel', dir: 'right' });
    expect(tableIntent(k('ArrowUp', { shiftKey: true }), SEL)).toEqual({ kind: 'extendSel', dir: 'up' });
    expect(tableIntent(k('ArrowLeft'), IN)).toBeNull();
  });

  test('esc clears selection', () => {
    expect(tableIntent(k('Escape'), SEL)).toEqual({ kind: 'clearSel' });
    expect(tableIntent(k('Escape'), IN)).toBeNull();
  });

  test('M/S by code, not while composing', () => {
    expect(tableIntent(k('m', { code: 'KeyM' }), SEL)).toEqual({ kind: 'merge' });
    expect(tableIntent(k('ㅡ', { code: 'KeyM' }), SEL)).toEqual({ kind: 'merge' });
    expect(tableIntent(k('ㄴ', { code: 'KeyS' }), SEL)).toEqual({ kind: 'split' });
    expect(tableIntent(k('s', { code: 'KeyS' }), SEL)).toEqual({ kind: 'split' });
    expect(tableIntent(k('ㅡ', { code: 'KeyM' }), { ...SEL, composing: true })).toBeNull();
    expect(tableIntent(k('m', { code: 'KeyM' }), IN)).toBeNull();
  });

  test('modifier chords are not merge/split (⌘S/Ctrl+S stay save)', () => {
    expect(tableIntent(k('s', { code: 'KeyS', metaKey: true }), SEL)).toBeNull();
    expect(tableIntent(k('s', { code: 'KeyS', ctrlKey: true }), SEL)).toBeNull();
    expect(tableIntent(k('m', { code: 'KeyM', altKey: true }), SEL)).toBeNull();
    expect(tableIntent(k('M', { code: 'KeyM', shiftKey: true }), SEL)).toEqual({ kind: 'releaseAndType' });
  });

  test('delete/backspace clears cells only with cellSel', () => {
    expect(tableIntent(k('Delete'), SEL)).toEqual({ kind: 'clearCells' });
    expect(tableIntent(k('Backspace'), SEL)).toEqual({ kind: 'clearCells' });
    expect(tableIntent(k('Delete'), IN)).toBeNull();
    expect(tableIntent(k('Backspace'), IN)).toBeNull();
  });

  test('alt+insert / alt+delete open lists', () => {
    expect(tableIntent(k('Insert', { altKey: true }), IN)).toEqual({ kind: 'openInsertList' });
    expect(tableIntent(k('Delete', { altKey: true }), IN)).toEqual({ kind: 'openDeleteList' });
    expect(tableIntent(k('Insert', { altKey: true }), OUT)).toBeNull();
    expect(tableIntent(k('Delete', { altKey: true }), OUT)).toBeNull();
    expect(tableIntent(k('Insert'), IN)).toBeNull();
  });

  test('printable key with cellSel → releaseAndType', () => {
    expect(tableIntent(k('a', { code: 'KeyA' }), SEL)).toEqual({ kind: 'releaseAndType' });
    expect(tableIntent(k('가'), SEL)).toEqual({ kind: 'releaseAndType' });
    expect(tableIntent(k(' '), SEL)).toEqual({ kind: 'releaseAndType' });
    expect(tableIntent(k('Process', { code: 'KeyK' }), SEL)).toEqual({ kind: 'releaseAndType' });
    expect(tableIntent(k('a', { code: 'KeyA' }), IN)).toBeNull();
    expect(tableIntent(k('a', { code: 'KeyA' }), { ...SEL, composing: true })).toBeNull();
    expect(tableIntent(k('c', { code: 'KeyC', ctrlKey: true }), SEL)).toBeNull();
    expect(tableIntent(k('Shift'), SEL)).toBeNull();
  });

  test('keys outside the table return null', () => {
    for (const key of ['Tab', 'F5', 'Escape', 'Delete', 'ArrowLeft', 'a']) {
      expect(tableIntent(k(key), OUT)).toBeNull();
    }
  });
});
