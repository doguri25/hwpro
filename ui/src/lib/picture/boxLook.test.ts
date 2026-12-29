import { describe, expect, test } from 'vitest';
import { TABLE_TEXT } from '../table/tableText';
import { parseBoxLook } from './boxLook';
import { BOX_LOOK_TEXT } from './pictureText';

describe('/글상자 뒤의 글', () => {
  test('비었으면 새로 넣거나 고르는 것이다', () => {
    expect([parseBoxLook(''), parseBoxLook('  ')]).toEqual([null, null]);
  });
  test('선은 종류·굵기·색을 차례 없이 읽고, 없음이면 없앤다', () => {
    const line = (style: string | null, width: number | null, color: string | null) => ({ edge: { line: { style, width, color } } });
    expect(parseBoxLook('선 점선 0.5 빨강')).toEqual(line('dot', 7, expect.stringMatching(/^#/) as never));
    expect(parseBoxLook('선  0.5 mm  이중선')).toEqual(line('double', 7, null));
    expect(parseBoxLook('선 긴 파선')).toEqual(line('longDash', null, null));
    expect(parseBoxLook('선 #0000FF')).toEqual(line(null, null, '#0000ff'));
    expect(parseBoxLook('선 없음')).toEqual({ edge: { line: null } });
    expect([parseBoxLook('선'), parseBoxLook('선 물결'), parseBoxLook('선 없음 0.5'), parseBoxLook('선 바깥')]).toEqual(Array(4).fill({ error: BOX_LOOK_TEXT.lineArg }));
    expect(parseBoxLook('선 0.33')).toEqual({ error: TABLE_TEXT.borderWidth });
  });
  test('배경은 표의 배경과 같은 이름이나 #rrggbb, 글자색의 이름을 읽는다', () => {
    expect(parseBoxLook('배경 노랑')).toEqual({ fill: { color: '#fff2cc' } });
    expect(parseBoxLook('배경 #A1B2C3')).toEqual({ fill: { color: '#a1b2c3' } });
    expect(parseBoxLook('배경 없음')).toEqual({ fill: { color: null } });
    expect([parseBoxLook('배경'), parseBoxLook('배경 #12')]).toEqual(Array(2).fill({ error: BOX_LOOK_TEXT.fillArg }));
    expect(parseBoxLook('크게')).toEqual({ error: BOX_LOOK_TEXT.what });
  });
});
