import { describe, expect, test } from 'vitest';
import type { PicItem } from '../protocol';
import { pictureAction, pictureTools } from './pictureTools';

const item = (o: Partial<PicItem> = {}): PicItem => ({
  at: { section: 0, para: 0, cell: [], control: 0 },
  anchor: { section: 0, para: 0, offset: 0, cell: [] },
  page: 0, x: 0, y: 0, width: 100, height: 80,
  placement: 'wrap', z: 0, natural: [640, 480], locked: false, over: [], ...o,
});

describe('pictureTools', () => {
  test('marks current placement and disables natural without size', () => {
    const t = pictureTools(item()).items;
    expect(t.map((x) => x.label)).toEqual(['글자처럼', '둘러싸기', '글 위에', '원래 크기', '자르기', '돌리기·뒤집기', '캡션', '지우기']);
    expect(t.filter((x) => x.pressed).map((x) => x.id)).toEqual(['wrap']);
    expect(t[3].disabled).toBe(false);
    expect(t[7].danger).toBe(true);
    expect(pictureTools(item({ natural: null })).items[3].disabled).toBe(true);
    expect(pictureTools(item({ placement: 'front' })).items.find((x) => x.pressed)?.id).toBe('front');
  });
  test('마크다운의 그림은 지우기만 된다', () => {
    expect(pictureTools(item(), 'main', 'drop')).toEqual({ items: [{ id: 'remove', label: '지우기', danger: true }], sub: [] });
    expect(pictureTools(item(), 'main', 'size').items.map((i) => i.id)).toEqual(['natural', 'remove']);
  });
  test('pictureAction maps ids', () => {
    expect(pictureAction('inline')).toEqual({ placement: 'inline' });
    expect(pictureAction('front')).toEqual({ placement: 'front' });
    expect(pictureAction('natural')).toEqual({ natural: true });
    expect(pictureAction('remove')).toEqual({ remove: true });
    expect(() => pictureAction('x')).toThrow();
  });
  test('그림의 자르기와 돌리기', () => {
    const pic = item({ shape: { crop: { left: 0, top: 0, right: 0, bottom: 0 }, angle: 0, flip: { horz: false, vert: false } } });
    const cut = item({ shape: { crop: { left: 100, top: 0, right: 0, bottom: 0 }, angle: 90, flip: { horz: false, vert: false } } });
    const off = (it: PicItem, open: 'main' | 'crop' | 'turn' = 'main') => {
      const { items, sub } = pictureTools(it, open);
      return (open === 'main' ? items : sub).filter((x) => x.disabled).map((x) => x.id);
    };
    expect([off(pic), off(item({ shape: { crop: null, angle: 0, flip: { horz: false, vert: false } } })), off(item({ shape: { ...cut.shape!, angle: 15 } })), off(item())]).toEqual([[], ['crop'], ['crop'], ['crop', 'turn']]);
    expect([off(pic, 'crop'), off(cut, 'crop'), off(pic, 'turn'), off(cut, 'turn')]).toEqual([['cropNone'], [], ['upright'], []]);
    expect(pictureTools(pic, 'crop').items.filter((x) => x.pressed).map((x) => x.id)).toEqual(['wrap', 'crop']);
    const acts = (open: 'crop' | 'turn') => pictureTools(pic, open).sub.map((x) => pictureAction(x.id));
    expect(acts('crop')).toEqual([{ open: 'main' }, { crop: { left: 0, top: 0, right: 0, bottom: 0 } }]);
    expect(acts('turn')).toEqual([{ turn: 270 }, { turn: 90 }, { upright: true }, { flip: 'horz' }, { flip: 'vert' }, { bar: '/그림 돌리기 ' }, { open: 'main' }]);
  });
  test('글상자에는 원래 크기 대신 선과 배경이 있고, 지금 모양이 눌려 보인다', () => {
    const look = { line: { style: 'dot' as const, width: 1, color: '#000000' }, fill: '#fff2cc', fancy: false };
    const box = item({ box: true, natural: null, look });
    const on = (open: 'line' | 'fill', o = box) => pictureTools(o, open).sub.filter((x) => x.pressed).map((x) => x.label);
    expect(pictureTools(box)).toEqual({ items: expect.any(Array), sub: [] });
    expect(pictureTools(box, 'line').items.map((x) => [x.label, x.pressed ?? false])).toEqual([
      ['글자처럼', false], ['둘러싸기', true], ['글 위에', false], ['선', true], ['배경', false], ['지우기', false],
    ]);
    expect([on('line'), on('fill')]).toEqual([['점선'], ['노랑']]);
    const bare = item({ box: true, look: { line: null, fill: null, fancy: false } });
    expect([on('line', bare), on('fill', bare)]).toEqual([['없음'], ['없음']]);
    // 그러데이션이나 그림으로 칠한 것은 어느 색도, 없음도 아니다.
    expect(on('fill', item({ box: true, look: { line: null, fill: null, fancy: true } }))).toEqual([]);
    // 그림에는 둘째 줄이 없다.
    expect(pictureTools(item(), 'line').sub).toEqual([]);
  });
  test('선과 배경의 항목마다 할 일이 있다', () => {
    const box = item({ box: true, look: { line: null, fill: null, fancy: false } });
    const acts = (open: 'main' | 'line' | 'fill') => {
      const { items, sub } = pictureTools(box, open);
      return (open === 'main' ? items.slice(3, 5) : sub).map((x) => pictureAction(x.id));
    };
    expect(acts('main')).toEqual([{ open: 'line' }, { open: 'fill' }]);
    expect(acts('line')).toEqual([
      ...(['solid', 'dash', 'dot', 'double'] as const).map((style) => ({ look: { edge: { line: { style, width: null, color: null } } } })),
      { look: { edge: { line: null } } }, { bar: '/글상자 선 ' }, { open: 'main' },
    ]);
    expect(acts('fill').slice(4)).toEqual([{ look: { fill: { color: '#d9d9d9' } } }, { look: { fill: { color: null } } }, { bar: '/글상자 배경 ' }, { open: 'main' }]);
  });
});
