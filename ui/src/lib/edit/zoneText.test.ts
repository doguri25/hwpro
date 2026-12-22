import { describe, expect, it } from 'vitest';
import type { ZoneInfo } from '../protocol';
import { ZONE_TEXT, zoneBandText, zoneTools, type ZoneToolId } from './zoneText';

const base: ZoneInfo = {
  docId: '1', revision: 1, page: 0, which: 'header', exists: true, caret: null, rect: { x: 0, y: 0, width: 100, height: 40 }, apply: 'both', section: 0,
  inherited: false, hidden: false, locked: false, later: false, canMake: false, oddEven: false, firstHidden: 'off', canArrange: true,
};
const on = (z: Partial<ZoneInfo>): ZoneToolId[] => zoneTools({ ...base, ...z }).filter((t) => t.why === null).map((t) => t.id);
const tool = (z: Partial<ZoneInfo>, id: ZoneToolId) => zoneTools({ ...base, ...z }).find((t) => t.id === id)!;

describe('띠의 단추(zoneTools)', () => {
  it('차례와 이름', () => {
    expect(zoneTools(base).map((t) => t.label)).toEqual(['홀짝 따로', '첫 쪽 감추기', '쪽 번호', '전체 쪽수', '지우기']);
  });

  it.each<[string, Partial<ZoneInfo>, ZoneToolId[]]>([
    ['보통이면 모두', {}, ['oddEven', 'firstHidden', 'page', 'pages', 'drop']],
    ['감춘 쪽·이어받은 것도 모두', { hidden: true, inherited: true, firstHidden: 'on' }, ['oddEven', 'firstHidden', 'page', 'pages', 'drop']],
    ['구역이 첫 쪽을 감춘다', { firstHidden: 'fixed' }, ['oddEven', 'page', 'pages', 'drop']],
    ['정리할 수 없으면 쪽 번호 둘', { canArrange: false }, ['page', 'pages']],
    ['핵심부가 정리를 말하지 않아도 쪽 번호 둘', { canArrange: undefined, oddEven: undefined, firstHidden: undefined }, ['page', 'pages']],
    ['잠김', { locked: true, canArrange: false }, []],
    ['여럿이라 못 고침', { locked: true, later: true, canArrange: false }, []],
    ['만들기 전이면 쪽 번호 둘', { exists: false, apply: null, canMake: true, canArrange: false }, ['page', 'pages']],
  ])('%s', (_, z, want) => {
    expect(on(z)).toEqual(want);
  });

  it('켜고 끄는 단추만 눌림을 갖고, 만들기 전에는 눌리지 않은 것이다', () => {
    expect(zoneTools(base).map((t) => t.pressed)).toEqual([false, false, undefined, undefined, undefined]);
    expect(tool({ oddEven: true, apply: 'odd' }, 'oddEven').pressed).toBe(true);
    expect(tool({ firstHidden: 'on' }, 'firstHidden').pressed).toBe(true);
    expect(tool({ firstHidden: 'fixed' }, 'firstHidden').pressed).toBe(true);
    expect(zoneTools({ ...base, exists: false, oddEven: true, firstHidden: 'on' }).map((t) => t.pressed)).toEqual([false, false, undefined, undefined, undefined]);
  });

  it('꺼진 까닭', () => {
    expect(tool({ exists: false }, 'drop').why).toBe('머리말에 글을 친 뒤에 할 수 있습니다.');
    expect(tool({ firstHidden: 'fixed' }, 'firstHidden').why).toBe('이 구역은 첫 쪽의 머리말을 감추도록 정해져 있습니다.');
    expect(tool({ canArrange: false }, 'drop').why).toBe('원본 서식을 지키려고 이 머리말은 지울 수 없습니다.');
    expect(tool({ which: 'footer', locked: true, canArrange: false }, 'page').why).toBe('원본 서식을 지키려고 이 꼬리말은 고칠 수 없습니다.');
  });
});

describe('띠의 말(zoneBandText)', () => {
  it.each<[Partial<ZoneInfo>, string]>([
    [{ exists: false, apply: null }, '머리말 · 글을 치면 만들어집니다'],
    [{ exists: false, apply: null, which: 'footer' }, '꼬리말 · 글을 치면 만들어집니다'],
    [{}, '머리말 · 모든 쪽에 똑같이 바뀝니다'],
    [{ apply: 'odd' }, '머리말 · 홀수 쪽에 똑같이 바뀝니다'],
    [{ apply: 'even', which: 'footer' }, '꼬리말 · 짝수 쪽에 똑같이 바뀝니다'],
    [{ inherited: true }, '머리말 · 앞 구역과 함께 바뀝니다'],
    [{ hidden: true, inherited: true }, '머리말 · 이 쪽에서는 감춰져 있습니다'],
    [{ locked: true, hidden: true }, `머리말 · ${ZONE_TEXT.locked('header')}`],
  ])('%o', (z, want) => {
    expect(zoneBandText({ ...base, ...z })).toBe(want);
  });
});

it('지운 뒤·합친 뒤의 말', () => {
  expect(ZONE_TEXT.dropped('header', false)).toBe('머리말을 지웠습니다. Ctrl+Z로 되돌립니다.');
  expect(ZONE_TEXT.dropped('footer', true)).toBe('꼬리말을 앞 구역과 함께 지웠습니다. Ctrl+Z로 되돌립니다.');
  expect(ZONE_TEXT.joined('header')).toBe('지금 고치던 머리말이 모든 쪽에 쓰이고 다른 쪽 것은 사라졌습니다. Ctrl+Z로 되돌립니다.');
});
