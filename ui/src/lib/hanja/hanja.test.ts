import { beforeEach, describe, expect, test } from 'vitest';
import { filterItems } from '../chrome/commandList';
import { hanjaRows, HanjaTable, loadHanja, pickWord, rememberForm } from './hanja';

beforeEach(() => localStorage.clear());

const table = await loadHanja();
const small = new HanjaTable('\n가 家/집_가 價/값_가,_값어치\n가격 價格 加擊\n격 格/격식_격 擊/칠_격\n집 輯/모을_집\n녀 女/계집_녀\n여자 女子\n자 子/아들_자\n');
const pick = (word: string, caret: number | null) => {
  const p = pickWord(table, word, caret);
  return p && [p.word, p.from, p.to, p.sound ?? p.options[0].hanja];
};

describe('낱말표', () => {
  test('공문에 쓰는 낱말의 한자가 있고 자주 쓰는 글자는 뜻이 적혀 있다', () => {
    for (const [w, h] of [['학교', '學校'], ['교육', '敎育'], ['계획', '計劃'], ['운영', '運營'], ['안전', '安全'], ['역사', '歷史'], ['여자', '女子'], ['학부모', '學父母']] as const)
      expect(table.find(w).map((o) => o.hanja), w).toContain(h);
    expect(table.find('학교')[0]).toEqual({ hanja: '學校', hint: '배울 학 · 학교 교' });
    expect(table.find('김').map((o) => o.hanja)).toContain('金');
    expect(table.find('없는말')).toEqual([]);
  });

  test('줄마다 소리와 한자의 글자 수가 같고 겹치는 소리가 없다', async () => {
    const lines = (await import('./hanja.txt?raw')).default.trimEnd().split('\n');
    const size = (s: string) => [...s].length;
    const bad = lines.filter((l) => {
      const [sound, ...words] = l.split(' ');
      return words.length === 0 || !/^[가-힣]{1,4}$/.test(sound) || words.some((w) => size(w.split('/')[0]) !== size(sound) || (size(sound) === 1) !== w.includes('/'));
    });
    expect(bad).toEqual([]);
    expect(new Set(lines.map((l) => l.split(' ')[0])).size).toBe(lines.length);
  });
});

describe('바꿀 낱말', () => {
  test('커서에 닿은 가장 긴 낱말이고, 조사는 뺀다', () => {
    expect(pick('학교', 2)).toEqual(['학교', 0, 2, '學校']);
    expect(pick('학교는', 3)).toEqual(['학교', 0, 2, '學校']);
    expect(pick('학교는', 2)).toEqual(['학교', 0, 2, '學校']);
    expect(pick('학부모', 3)?.[0]).toBe('학부모');
    expect(pick('2027학년도', 7)?.[0]).toMatch(/^학년/);
  });

  test('낱말이 없으면 커서 앞의 한 글자, 그것도 없으면 없다', () => {
    expect(pickWord(small, '우리가', 3)?.word).toBe('가');
    expect(pickWord(small, '우리', 2)).toBeNull();
    expect(pickWord(small, 'abc', 3)).toBeNull();
  });

  test('고른 글은 통째로만 본다', () => {
    expect(pick('학교', null)).toEqual(['학교', 0, 2, '學校']);
    expect(pick('학교는', null)).toBeNull();
  });

  test('한자면 이어진 한자를 한글로 바꾼다', () => {
    expect(pick('學校에서', 1)).toEqual(['學校', 0, 2, '학교']);
    expect(pickWord(small, '학생(女子)', 5)).toMatchObject({ from: 3, to: 5, sound: '여자' });
    expect(pickWord(small, '家格', null)?.sound).toBe('가격');
    expect(pickWord(small, '龍', null)).toBeNull();
  });
});

describe('목록', () => {
  const find = (q: string) => hanjaRows(pickWord(small, '가격', null)!, q).map((r) => r.text);

  test('한자만 넣는 꼴과 괄호에 넣는 꼴이 있고, 지난번에 고른 꼴이 앞에 온다', () => {
    expect(find('')).toEqual(['價格', '加擊', '가격(價格)', '가격(加擊)']);
    rememberForm('paren');
    expect(find('')).toEqual(['가격(價格)', '가격(加擊)', '價格', '加擊']);
  });

  test('뜻으로 거르고, 막대의 목록이 다시 거르지 않는다', () => {
    expect(find('값')).toEqual(['價格', '가격(價格)']);
    expect(find('괄호 값')).toEqual(['가격(價格)']);
    expect(find('없는 뜻')).toEqual([]);
    const items = hanjaRows(pickWord(small, '가격', null)!, '값').map((r) => r.item);
    expect(items[0]).toMatchObject({ label: '價格', hint: '값 가 · 격식 격' });
    expect(filterItems(items, '/한자 값')).toEqual(items);
  });
});
