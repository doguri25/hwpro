// 그림 자르기와 돌리기의 셈과 글.
import { describe, expect, test } from 'vitest';
import type { PicCrop, PicItem, PicShape } from '../protocol';
import { SHAPE_TEXT } from './pictureText';
import { cropCommand, cropTo, flipSeen, isCropped, noCrop, parseCrop, parseFlip, parseTurn, tooSmall, wholeRect, WHOLE } from './shape';

type Shape = Omit<PicShape, 'flip'> & Partial<PicShape>;
const item = (shape?: Shape, o: Partial<PicItem> = {}): PicItem => ({
  at: { section: 0, para: 0, cell: [], control: 0 }, anchor: { section: 0, para: 0, offset: 0, cell: [] },
  page: 0, x: 100, y: 200, width: 80, height: 60, placement: 'wrap', z: 1, natural: [80, 60], locked: false, over: [], ...(shape ? { shape: { flip: { horz: false, vert: false }, ...shape } } : {}), ...o,
});
const crop = (left = 0, top = 0, right = 0, bottom = 0) => ({ left, top, right, bottom });

describe('자르기', () => {
  test('자를 수 없는 까닭과 원래 그림의 네모', () => {
    expect([item({ crop: WHOLE, angle: 0 }), item({ crop: WHOLE, angle: 270 }), item({ crop: WHOLE, angle: 30 }), item({ crop: null, angle: 0 }), item(undefined, { box: true })].map(noCrop)).toEqual([null, null, 'tilted', 'unknown', 'box']);
    expect(wholeRect(item({ crop: WHOLE, angle: 0 }))).toEqual({ left: 100, top: 200, width: 80, height: 60 });
    // 왼쪽 5분의 1과 아래 4분의 1이 잘린 80×60이면 원래는 100×80이다.
    expect(wholeRect(item({ crop: crop(2_000, 0, 0, 2_500), angle: 0 }))).toEqual({ left: 80, top: 200, width: 100, height: 80 });
    // 오른쪽으로 90도 돌리면 왼쪽 변은 위에, 아래 변은 왼쪽에 있다.
    expect(wholeRect(item({ crop: crop(2_500, 0, 0, 2_000), angle: 90 }))).toEqual({ left: 80, top: 180, width: 100, height: 80 });
    expect(wholeRect(item({ crop: WHOLE, angle: 45 }))).toBeNull();
    expect([WHOLE, crop(1)].map((c) => isCropped(item({ crop: c, angle: 0 })))).toEqual([false, true]);
  });

  test('손잡이는 원래 그림 안에서만 움직이고 가장 작은 크기보다 조금 앞에서 멈춘다', () => {
    const [start, whole] = [{ left: 100, top: 200, width: 80, height: 60 }, { left: 80, top: 200, width: 100, height: 80 }];
    expect(cropTo(start, 'w', 20, 99, whole)).toEqual({ left: 120, top: 200, width: 60, height: 60 });
    expect(cropTo(start, 'w', -50, 0, whole)).toEqual({ left: 80, top: 200, width: 100, height: 60 });
    expect(cropTo(start, 'se', 50, 50, whole)).toEqual({ left: 100, top: 200, width: 80, height: 80 });
    expect(cropTo(start, 'nw', 500, 500, whole)).toEqual({ left: 171.5, top: 251.5, width: 8.5, height: 8.5 });
    // 이미 그보다 작으면 그대로다.
    const small = { left: 100, top: 200, width: 8.25, height: 60 };
    expect(cropTo(small, 'e', -50, 0, whole)).toEqual(small);
    // 만분율로 바꾸며 조금 더 잘려도 핵심부가 받는 크기다.
    for (const width of [80, 333.3, 777.7, 1234.5]) {
      const it = item({ crop: WHOLE, angle: 0 }, { width });
      const all = { left: it.x, top: it.y, width, height: it.height };
      const cmd = cropCommand(it, cropTo(all, 'w', width, 0, all));
      expect(tooSmall(it, (cmd as { crop: PicCrop }).crop), String(width)).toBe(false);
    }
  });

  test('남긴 네모를 바로 세운 변의 몫으로 바꾸고, 끌지 않은 변은 그대로 둔다', () => {
    const it = item({ crop: crop(2_000, 0, 0, 2_501), angle: 0 });
    expect(cropCommand(it, { left: 130, top: 200, width: 50, height: 60 })).toEqual({ kind: 'ShapePicture', target: it.at, crop: crop(5_000, 0, 0, 2_501) });
    expect(cropCommand(it, { left: 100, top: 200, width: 80, height: 60 })).toBeNull();
    // 돌린 그림의 위를 자르면 그림의 왼쪽이 잘린다. 왼쪽을 자르면 아래가 잘린다.
    const turned = item({ crop: WHOLE, angle: 90 });
    expect(cropCommand(turned, { left: 100, top: 215, width: 80, height: 45 })).toMatchObject({ crop: crop(2_500) });
    expect(cropCommand(turned, { left: 120, top: 200, width: 60, height: 60 })).toMatchObject({ crop: crop(0, 0, 0, 2_500) });
    expect(cropCommand(item({ crop: WHOLE, angle: 180 }), { left: 120, top: 200, width: 60, height: 60 })).toMatchObject({ crop: crop(0, 0, 2_500) });
  });

  test('막대의 글: 적은 변만 바뀌고, 없음은 자르기 전으로', () => {
    const now = crop(1_000, 0, 0, 2_000);
    expect(parseCrop(' 위 10 왼쪽 5 ', now)).toEqual(crop(500, 1_000, 0, 2_000));
    expect(parseCrop('위10%, 오른쪽 2.5%', now)).toEqual(crop(1_000, 1_000, 250, 2_000));
    expect(parseCrop('없음', now)).toEqual(WHOLE);
    for (const bad of ['', '위', '위 많이', '가운데 10', '위 100', '위 -5', '10']) expect(parseCrop(bad, now), bad).toEqual({ error: SHAPE_TEXT.cropArg });
    expect(parseCrop('위 80', now)).toEqual({ error: SHAPE_TEXT.cropAll });
    expect(tooSmall(item({ crop: WHOLE, angle: 0 }), crop(0, 9_000))).toBe(true);
    expect(tooSmall(item({ crop: WHOLE, angle: 0 }), crop(0, 8_000))).toBe(false);
    // 눕힌 그림은 보이는 높이가 그림의 너비다.
    expect(tooSmall(item({ crop: WHOLE, angle: 90 }), crop(8_700))).toBe(true);
  });
});

test('돌리기: 이름은 지금 각도에서, 수는 그 각도로', () => {
  expect(['', '오른쪽', '왼쪽', '바로', '15', '-15', '30도', '360', '+5'].map((t) => parseTurn(t, 270))).toEqual([0, 0, 180, 0, 15, 345, 30, 0, 5]);
  for (const bad of ['조금', '1.5', '361', '--1', '십오']) expect(parseTurn(bad, 0), bad).toEqual({ error: SHAPE_TEXT.turnArg });
});

describe('뒤집기', () => {
  const none = { horz: false, vert: false };
  test('보이는 그대로 뒤집는다: 눕힌 그림은 다른 쪽을, 기울인 그림은 반대로 기울이며', () => {
    expect([0, 90, 180, 270].map((a) => flipSeen('horz', none, a))).toEqual([
      { flip: { horz: true, vert: false } }, { flip: { horz: false, vert: true } }, { flip: { horz: true, vert: false } }, { flip: { horz: false, vert: true } },
    ]);
    expect(flipSeen('vert', { horz: true, vert: true }, 0)).toEqual({ flip: { horz: true, vert: false } });
    expect(flipSeen('horz', none, 30)).toEqual({ flip: { horz: true, vert: false }, angle: 330 });
  });
  test('명령 뒤의 글', () => {
    expect(['', '좌우', ' 위 아래', '상하', '바로'].map(parseFlip)).toEqual(['horz', 'horz', 'vert', 'vert', 'none']);
    expect(parseFlip('30')).toEqual({ error: SHAPE_TEXT.flipArg });
  });
});
