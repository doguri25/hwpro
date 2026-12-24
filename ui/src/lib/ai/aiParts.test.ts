import { describe, expect, test } from 'vitest';
import type { AiChange, AiEdit } from '../backend';
import type { TextPos } from '../protocol';
import { chips, marksOf, partsOf, type Part } from './aiParts';

const at = (offset: number): TextPos => ({ section: 0, para: 0, offset, cell: [] });
const edit = (from: number, expect: string, text: string): AiEdit => ({ start: at(from), end: at(from + [...expect].length), text, expect });
const change = (from: number, find: string, replace: string, edits: AiEdit[]): AiChange => ({
  start: at(from),
  end: at(from + [...find].length),
  find,
  replace,
  reason: '',
  edits,
});
/** 바뀐 조각은 [ ]로. */
const show = (p: Part[]) => p.map((x) => (x.changed ? `[${x.text}]` : x.text)).join('');

describe('카드의 바뀐 글자', () => {
  test('바뀐 글자만 표시한다', () => {
    const p = partsOf(change(5, '12. 1.까지 냅니다', '12. 23.까지 냅니다', [edit(9, '1', '23')]));
    expect([show(p.before), show(p.after)]).toEqual(['12. [1].까지 냅니다', '12. [23].까지 냅니다']);
  });

  test('넣기만 하면 붙들어 둔 글자는 바뀐 것이 아니다', () => {
    const after = partsOf(change(0, '가나😀', '가나😀 다', [edit(2, '😀', '😀 다')]));
    expect([show(after.before), show(after.after)]).toEqual(['가나😀', '가나😀[ 다]']);
    const before = partsOf(change(0, '가나', '새 가나', [edit(0, '가', '새 가')]));
    expect([show(before.before), show(before.after)]).toEqual(['가나', '[새 ]가나']);
  });

  test('지우기와 여러 곳', () => {
    const p = partsOf(change(0, '아주 큰 집', '큰 집들', [edit(0, '아주 ', ''), edit(5, '집', '집들')]));
    expect([show(p.before), show(p.after)]).toEqual(['[아주 ]큰 집', '큰 집[들]']);
  });

  test('긴 글은 바뀐 글자 둘레만 보인다: 그대로인 긴 글은 …로 줄인다', () => {
    const word = '가나다라 ';
    const find = word.repeat(20) + '사흘' + ' 마바사아'.repeat(20) + '하고' + ' 자차카타'.repeat(20);
    const from = find.indexOf('사흘');
    const p = partsOf(change(7, find, '', [edit(7 + from, '사흘', '일주일'), edit(7 + find.indexOf('하고'), '하고', '하며')]));
    expect(show(p.before)).toBe(`…${word.repeat(4)}[사흘]${' 마바사아'.repeat(4)}…${' 마바사아'.repeat(5).trimStart()}[하고]${' 자차카타'.repeat(4)}…`);
    expect(show(p.after)).toBe(show(p.before).replace('사흘', '일주일').replace('하고', '하며'));
    // 넣기만 하는 곳도 고치기 전에 그 둘레가 보인다(앞뒤 줄이 같은 자리에서 준다).
    const ins = partsOf(change(0, find, '', [edit(from, '사흘', '일주일'), edit(find.indexOf('하고'), '하', '진행하')]));
    expect(show(ins.before)).toBe(show(p.before).replace('[하고]', '하고'));
    expect(show(ins.after)).toBe(show(ins.before).replace('사흘', '일주일').replace('하고', '[진행]하고'));
    // 줄인 만큼보다 짧으면 그대로 둔다. 띄어쓰기가 없는 글도 줄인다.
    expect(show(partsOf(change(0, '가'.repeat(26) + '나', '', [edit(26, '나', '다')])).before)).toBe('가'.repeat(26) + '[나]');
    expect(show(partsOf(change(0, '가'.repeat(90) + '나', '', [edit(90, '나', '다')])).before)).toBe('…' + '가'.repeat(24) + '[나]');
  });
});

describe('종이 위 표시', () => {
  test('넣기만 하는 곳은 지우는 글자가 없다', () => {
    const marks = marksOf([
      change(0, '가나', '가다', [edit(1, '나', '다')]),
      change(3, '라마', '라마바', [edit(4, '마', '마바')]),
      change(6, '사', '아사', [edit(6, '사', '아사')]),
      change(8, '자 ', '자', [edit(9, ' ', '')]),
    ]);
    expect(marks.map((m) => [m.i, m.caret, m.put])).toEqual([
      [0, null, '다'],
      [1, 'after', '바'],
      [2, 'before', '아'],
      [3, null, ''],
    ]);
  });

  const box = (left: number, top = 100) => ({ left, top, width: 20, height: 20 });

  test('딱지는 짧은 글만, 같은 줄에서 겹치지 않게', () => {
    expect(chips([{ box: box(10), put: '23' }])).toEqual([{ left: 10, top: 100, text: '23' }]);
    // 지우기만, 긴 글은 딱지가 없다(카드가 보인다).
    expect(chips([{ box: box(10), put: '' }, { box: box(10), put: '가'.repeat(21) }])).toEqual([]);
    // 빈칸만 넣는 띄어쓰기도 무엇을 넣는지 보인다.
    expect(chips([{ box: box(10), put: '  ' }])).toEqual([{ left: 10, top: 100, text: '빈칸' }]);
    const near = chips([{ box: box(10), put: '가나다라' }, { box: box(40), put: '마' }, { box: box(200), put: '바' }, { box: box(40, 140), put: '사' }]);
    expect(near.map((c) => c.text)).toEqual(['가나다라', '바', '사']);
  });
});
