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
    const t = pictureTools(item());
    expect(t.map((x) => x.label)).toEqual(['글자처럼', '둘러싸기', '글 위에', '원래 크기', '지우기']);
    expect(t.filter((x) => x.pressed).map((x) => x.id)).toEqual(['wrap']);
    expect(t[3].disabled).toBe(false);
    expect(t[4].danger).toBe(true);
    expect(pictureTools(item({ natural: null }))[3].disabled).toBe(true);
    expect(pictureTools(item({ placement: 'front' })).find((x) => x.pressed)?.id).toBe('front');
  });
  test('pictureAction maps ids', () => {
    expect(pictureAction('inline')).toEqual({ placement: 'inline' });
    expect(pictureAction('front')).toEqual({ placement: 'front' });
    expect(pictureAction('natural')).toEqual({ natural: true });
    expect(pictureAction('remove')).toEqual({ remove: true });
    expect(() => pictureAction('x')).toThrow();
  });
});
