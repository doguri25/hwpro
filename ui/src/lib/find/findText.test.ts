import { expect, test } from 'vitest';
import type { FindMatch, FindZone } from '../protocol';
import { countText, liveText, lockedKept, nothingToReplaceNotice, placeText, replacedNotice, STALE_NOTICE, tallyOf, unreadNotice, whereText } from './findText';

const m = (zone: FindZone | undefined, page: number | null, more: Partial<FindMatch> = {}): FindMatch => {
  const at = { section: 0, para: 0, offset: 0, cell: [] };
  return { start: at, end: at, text: '글', page, lastPage: page, locked: false, ...(zone ? { zone } : {}), ...more };
};

test('count text', () => {
  expect(countText(2, 12, 'ready')).toBe('3 / 12');
  expect(countText(0, 12345, 'ready')).toBe('1 / 12,345');
  expect(countText(-1, 0, 'ready')).toBe('없음');
  expect(countText(-1, 0, 'searching')).toBe('…');
  expect(countText(-1, 0, 'idle')).toBe('');
});

test('live text', () => {
  expect(liveText(-1, 12, false)).toBe('12곳을 찾았습니다.');
  expect(liveText(-1, 0, false)).toBe('찾은 곳이 없습니다.');
  expect(liveText(2, 12, true)).toBe('3번째, 모두 12곳');
});

test('notices', () => {
  expect(replacedNotice(10, false)).toBe('10곳을 바꿨습니다.');
  expect(lockedKept(2)).toBe('잠긴 2곳은 그대로입니다.');
  expect(lockedKept(0)).toBe('');
  expect(replacedNotice(2000, true)).toBe('2,000곳을 바꿨습니다. 남은 곳은 다시 찾았습니다.');
  expect(nothingToReplaceNotice(3)).toBe('바꿀 수 있는 곳이 없습니다. 잠긴 3곳은 그대로입니다.');
  expect(nothingToReplaceNotice(0)).toBe('바꿀 수 있는 곳이 없습니다.');
  expect(STALE_NOTICE).toBe('문서가 바뀌어 다시 찾았습니다. 확인하고 Enter를 다시 눌러 주세요.');
});

test('그릇마다의 수와 다른 쪽·안 보이는 것·잠긴 것을 센다', () => {
  const all = [m(undefined, 0), m('header', 0, { lastPage: 9 }), m('footnote', 4), m(undefined, 7), m('header', null, { hidden: true }), m('caption', 4, { locked: true })];
  const t = tallyOf(all, [3, 4]);
  expect(t.places.map((p) => [p.place, p.count])).toEqual([['body', 2], ['header', 2], ['footnote', 1], ['caption', 1]]);
  // 머리말은 보이는 쪽에도 그려지므로 다른 쪽이 아니다.
  expect([t.away, t.hidden, t.locked]).toEqual([2, 1, 1]);
  expect(tallyOf(all, null).away).toBe(0);
  expect(whereText(t, {}, 6, 6)).toBe('본문 2곳 · 머리말 2곳 · 각주 1곳 · 캡션 1곳 · 다른 쪽 2곳 · 안 보이는 1곳 · 잠긴 1곳');
  expect(liveText(0, 6, false, t)).toBe('6곳을 찾았습니다. 본문 2곳, 머리말 2곳, 각주 1곳, 캡션 1곳, 안 보이는 1곳, 잠긴 1곳.');
});

test('본문뿐이고 다 보이면 글줄이 없다', () => {
  const t = tallyOf([m(undefined, 0), m(undefined, 0)], [0, 0]);
  expect(whereText(t, {}, 2, 2)).toBe('');
  expect(liveText(0, 2, false, t)).toBe('2곳을 찾았습니다.');
  // 켠 찾는 법과 자른 것은 늘 말한다.
  expect(whereText(t, { ignoreSpace: true, matchCase: true, wholeWord: true }, 2, 2500)).toBe('띄어쓰기 무시 · 대소문자 가림 · 온 낱말 · 앞 2곳만 표시');
});

test('알아듣지 못한 말은 막대 아래에 먼저 적고, 바꾸지 않은 까닭으로 말한다', () => {
  const t = tallyOf([m(undefined, 0)], [0, 0]);
  expect(whereText(t, {}, 1, 1, '나머지')).toBe('알아듣지 못한 말: 나머지');
  expect(whereText(t, { wholeWord: true }, 1, 1, '나머지')).toBe('알아듣지 못한 말: 나머지 · 온 낱말');
  expect(unreadNotice('나머지')).toBe('바꾸지 않았습니다. 알아듣지 못한 말이 있습니다: 나머지. 따옴표 뒤에 띄어쓰기 무시, 대소문자 가리기, 온 낱말을 적을 수 있습니다.');
  expect(unreadNotice('가'.repeat(50))).toContain(`: ${'가'.repeat(30)}…. `);
});

test('지금 차례의 자리 이름', () => {
  expect([undefined, m(undefined, 0), m('footnote', 0), m('footer', null, { hidden: true })].map(placeText)).toEqual(['', '', '각주', '안 보이는 꼬리말']);
  expect(liveText(2, 12, true, undefined, m('header', 0))).toBe('3번째, 머리말, 모두 12곳');
});

test('바꾼 뒤의 알림은 본문 밖과 못 본 것을 말한다', () => {
  const done = tallyOf([m(undefined, 0), m('header', 0), m('footnote', 5), m('footnote', 6), m('header', null, { hidden: true })], [0, 0]);
  expect(replacedNotice(5, false, done)).toBe(
    '5곳을 바꿨습니다(머리말 2곳, 각주 2곳). 이 가운데 다른 쪽의 것이 2곳, 어느 쪽에도 안 보이는 것이 1곳입니다.',
  );
  expect(replacedNotice(1, false, tallyOf([m(undefined, 0)], [0, 0]))).toBe('1곳을 바꿨습니다.');
});

test('여러 쪽에 걸친 표나 문단 안의 것은 네모가 놓인 쪽으로 센다', () => {
  const at = (page: number) => [{ page, x: 0, y: 0, width: 1, height: 1 }];
  const wide = { lastPage: 2 };
  const all = [m(undefined, 0, wide), m(undefined, 0, wide), m(undefined, 0, wide), m('header', 0, wide), m(undefined, 0, wide)];
  // 차례로: 보는 쪽, 셋째 쪽, 아직 모름, 쪽마다 그려지는 머리말(앞서 본 쪽의 네모), 네모가 없는 것.
  const rects = [at(0), at(2), undefined, at(2), []];
  const t = tallyOf(all, [0, 0], (i) => rects[i]);
  expect([t.away, t.unsure]).toEqual([1, 2]);
  expect(whereText(t, {}, 5, 5)).toBe('본문 4곳 · 머리말 1곳 · 다른 쪽 1곳 이상');
  expect(replacedNotice(5, false, t)).toBe('5곳을 바꿨습니다(머리말 1곳). 이 가운데 다른 쪽의 것이 1곳, 다른 쪽일 수 있는 것이 2곳입니다.');
  expect(tallyOf(all, [2, 2], (i) => rects[i]).away).toBe(1);
  // 쪽을 모르는 머리말은 다른 쪽으로 세지 않는다.
  expect(tallyOf([m('header', null)], [40, 41]).away).toBe(0);
});

test('받은 것이 전부가 아니면 앞의 몇 곳만 센 것임을 말한다', () => {
  const t = tallyOf([m(undefined, 0), m(undefined, 0), m('footnote', 0, { locked: true })], null);
  expect(liveText(0, 2500, false, t)).toBe('2,500곳을 찾았습니다. 앞 3곳 가운데 본문 2곳, 각주 1곳, 잠긴 1곳.');
  expect(liveText(0, 3, false, t)).toBe('3곳을 찾았습니다. 본문 2곳, 각주 1곳, 잠긴 1곳.');
  expect(liveText(0, 2500, false, tallyOf([m(undefined, 0)], null))).toBe('2,500곳을 찾았습니다. 앞 1곳만 표시합니다.');
});
