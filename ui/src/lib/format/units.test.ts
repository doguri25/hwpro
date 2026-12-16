import { describe, expect, test } from 'vitest';
import {
  colorName,
  huToPt,
  parseColor,
  parseIndentHu,
  parseLevel,
  parseLineSpacing,
  parseMarginHu,
  parsePercent,
  parseSizeHu,
  ptText,
  ptToHu,
} from './units';

describe('pt <-> HU', () => {
  test('rounds to 0.1pt like Math.round(pt*10)*10', () => {
    expect(ptToHu(12)).toBe(1200);
    expect(ptToHu(12.5)).toBe(1250);
    expect(ptToHu('12.04')).toBe(1200);
    expect(ptToHu('12.05')).toBe(1210); // 부동소수 오차 없이 반올림(12.05*10 = 120.4999…)
    expect(ptToHu('12.06')).toBe(1210);
    expect(ptToHu('0.04')).toBe(0);
    expect(ptToHu('0.05')).toBe(10);
    expect(ptToHu(0)).toBe(0);
  });
  test('negative rounds symmetrically', () => {
    expect(ptToHu('-1.25')).toBe(-130);
    expect(ptToHu('-1.24')).toBe(-120);
    expect(ptToHu(-10)).toBe(-1000);
  });
  test('huToPt and text', () => {
    expect(huToPt(1250)).toBe(12.5);
    expect(ptText(1000)).toBe('10pt');
    expect(ptText(1050)).toBe('10.5pt');
    expect(ptText(-1000)).toBe('-10pt');
    expect(ptText(0)).toBe('0pt');
  });
});

describe('size 1~4096pt', () => {
  test('boundaries', () => {
    expect(parseSizeHu('1')).toBe(100);
    expect(parseSizeHu('0.95')).toBe(100); // 0.95pt는 0.1pt 단위로 1pt가 된다
    expect(parseSizeHu('0.94')).toBeNull(); // 90 HU
    expect(parseSizeHu('0')).toBeNull();
    expect(parseSizeHu('4096')).toBe(409_600);
    expect(parseSizeHu('4096.04')).toBe(409_600);
    expect(parseSizeHu('4096.05')).toBeNull();
    expect(parseSizeHu('4097')).toBeNull();
  });
  test('accepts pt suffix and rejects junk', () => {
    expect(parseSizeHu('12pt')).toBe(1200);
    expect(parseSizeHu(' 12 pt ')).toBe(1200);
    expect(parseSizeHu('12.5')).toBe(1250);
    expect(parseSizeHu('')).toBeNull();
    expect(parseSizeHu('abc')).toBeNull();
    expect(parseSizeHu('-5')).toBeNull();
    expect(parseSizeHu('1e3')).toBeNull();
    expect(parseSizeHu('12%')).toBeNull();
  });
});

describe('percent values', () => {
  test('spacing -50..50', () => {
    expect(parsePercent('-50', -50, 50)).toBe(-50);
    expect(parsePercent('−50', -50, 50)).toBe(-50); // 수학 빼기 부호
    expect(parsePercent('50%', -50, 50)).toBe(50);
    expect(parsePercent('51', -50, 50)).toBeNull();
    expect(parsePercent('-51', -50, 50)).toBeNull();
    expect(parsePercent('+5', -50, 50)).toBe(5);
  });
  test('integers only', () => {
    expect(parsePercent('1.5', -50, 50)).toBeNull();
    expect(parsePercent('', -50, 50)).toBeNull();
    expect(parsePercent('x', -50, 50)).toBeNull();
  });
  test('ratio 50..200', () => {
    expect(parsePercent('50', 50, 200)).toBe(50);
    expect(parsePercent('49', 50, 200)).toBeNull();
    expect(parsePercent('200', 50, 200)).toBe(200);
    expect(parsePercent('201', 50, 200)).toBeNull();
  });
});

describe('line spacing', () => {
  test('percent 0..500', () => {
    expect(parseLineSpacing('160')).toEqual({ kind: 'percent', value: 160 });
    expect(parseLineSpacing('160%')).toEqual({ kind: 'percent', value: 160 });
    expect(parseLineSpacing('0')).toEqual({ kind: 'percent', value: 0 });
    expect(parseLineSpacing('500')).toEqual({ kind: 'percent', value: 500 });
    expect(parseLineSpacing('501')).toBeNull();
    expect(parseLineSpacing('-1')).toBeNull();
    expect(parseLineSpacing('160.5')).toBeNull();
  });
  test('pt is fixed in HU, 0..4096pt', () => {
    expect(parseLineSpacing('20pt')).toEqual({ kind: 'fixed', value: 2000 });
    expect(parseLineSpacing('12.5pt')).toEqual({ kind: 'fixed', value: 1250 });
    expect(parseLineSpacing('0pt')).toEqual({ kind: 'fixed', value: 0 });
    expect(parseLineSpacing('4096pt')).toEqual({ kind: 'fixed', value: 409_600 });
    expect(parseLineSpacing('4097pt')).toBeNull();
    expect(parseLineSpacing('-1pt')).toBeNull();
  });
  test('junk', () => {
    expect(parseLineSpacing('')).toBeNull();
    expect(parseLineSpacing('abc')).toBeNull();
    expect(parseLineSpacing('20pt%')).toBeNull();
  });
});

describe('indent and margins', () => {
  test('indent -200..200pt, negative is hanging', () => {
    expect(parseIndentHu('10')).toBe(1000);
    expect(parseIndentHu('-10')).toBe(-1000);
    expect(parseIndentHu('−10pt')).toBe(-1000);
    expect(parseIndentHu('200')).toBe(20_000);
    expect(parseIndentHu('-200')).toBe(-20_000);
    expect(parseIndentHu('200.05')).toBeNull();
    expect(parseIndentHu('-201')).toBeNull();
    expect(parseIndentHu('')).toBeNull();
  });
  test('margin 0..200pt', () => {
    expect(parseMarginHu('0')).toBe(0);
    expect(parseMarginHu('200')).toBe(20_000);
    expect(parseMarginHu('200.1')).toBeNull();
    expect(parseMarginHu('-1')).toBeNull();
    expect(parseMarginHu('-0.04')).toBe(0); // 0.1pt 단위로 0
  });
});

describe('level 1..7', () => {
  test('boundaries', () => {
    expect(parseLevel('1')).toBe(1);
    expect(parseLevel('7')).toBe(7);
    expect(parseLevel('0')).toBeNull();
    expect(parseLevel('8')).toBeNull();
    expect(parseLevel('2.5')).toBeNull();
    expect(parseLevel('')).toBeNull();
  });
});

describe('color', () => {
  test('names', () => {
    expect(parseColor('빨강')).toBe('#ff0000');
    expect(parseColor('검정')).toBe('#000000');
    expect(parseColor('파랑')).toBe('#0000ff');
    expect(parseColor('초록')).toBe('#008000');
    expect(parseColor('회색')).toBe('#808080');
    expect(parseColor('흰색')).toBe('#ffffff');
    expect(parseColor(' 빨강 ')).toBe('#ff0000');
  });
  test('hex lowercases, #rgb refused', () => {
    expect(parseColor('#C00000')).toBe('#c00000');
    expect(parseColor('#abc')).toBeNull();
    expect(parseColor('c00000')).toBeNull();
    expect(parseColor('#gggggg')).toBeNull();
    expect(parseColor('#c000000')).toBeNull();
    expect(parseColor('보라')).toBeNull();
    expect(parseColor('')).toBeNull();
  });
  test('colorName', () => {
    expect(colorName('#ff0000')).toBe('빨강');
    expect(colorName('#FF0000')).toBe('빨강');
    expect(colorName('#c00000')).toBeNull();
  });
});
