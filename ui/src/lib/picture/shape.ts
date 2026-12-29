// 그림 자르기와 돌리기, 뒤집기의 셈(순수 함수). 네모는 모두 쪽 px다. 자른 몫은 만분율이고 그림을 바로 세웠을 때의 변으로 적혀 있어, 90도씩 돌린
// 그림에서는 보이는 변과 짝을 맞춘다. 비스듬히 기울인 그림의 테는 바깥 네모라 테를 끌어 자르지 않는다.
import type { Rect } from '../chrome/contextTool';
import { PICTURE_CROP_FULL, PICTURE_MIN_PX, type EditCmd, type PicCrop, type PicFlip, type PicItem } from '../protocol';
import type { Handle } from './handles';
import { SHAPE_TEXT } from './pictureText';

/** 네 변의 차례(시계 방향). 90도 돌리면 하나씩 밀린다. */
const SIDES = ['left', 'top', 'right', 'bottom'] as const;
export const WHOLE: PicCrop = { left: 0, top: 0, right: 0, bottom: 0 };

const isWhole = (c: PicCrop): boolean => SIDES.every((s) => c[s] === 0);

/** 테를 끌어 자를 수 없는 까닭. 자를 수 있으면 null. */
export function noCrop(item: PicItem): 'box' | 'tilted' | 'unknown' | null {
  if (item.box || !item.shape) return 'box';
  if (!item.shape.crop) return 'unknown';
  return item.shape.angle % 90 === 0 ? null : 'tilted';
}

/** 잘린 데가 있는가. */
export const isCropped = (item: PicItem): boolean => !!item.shape?.crop && !isWhole(item.shape.crop);

/** 그림의 변 `i`가 돌린 뒤 보이는 변. */
const seenAt = (item: PicItem, i: number): number => (i + (item.shape?.angle ?? 0) / 90) % 4;

/** 자르지 않았다면 그림이 차지할 네모. 테를 끌어 자를 수 없는 그림이면 null. */
export function wholeRect(item: PicItem): Rect | null {
  if (noCrop(item)) return null;
  const cut = [0, 0, 0, 0];
  SIDES.forEach((s, i) => { cut[seenAt(item, i)] = item.shape!.crop![s] / PICTURE_CROP_FULL; });
  const width = item.width / (1 - cut[0] - cut[2]);
  const height = item.height / (1 - cut[1] - cut[3]);
  return { left: item.x - width * cut[0], top: item.y - height * cut[1], width, height };
}

/** 손잡이를 끌어 남길 네모. 원래 그림 밖으로 나가지 않고, 가장 작은 크기보다 조금 앞에서 멈춘다(만분율로 바꾸며 조금 더 잘릴 수 있다). */
export function cropTo(start: Rect, h: Handle, dx: number, dy: number, whole: Rect): Rect {
  const [w, t] = [start.width, start.height].map((side) => Math.min(side, PICTURE_MIN_PX + 0.5));
  let [left, top, right, bottom] = [start.left, start.top, start.left + start.width, start.top + start.height];
  if (h.includes('w')) left = Math.max(whole.left, Math.min(left + dx, right - w));
  if (h.includes('e')) right = Math.min(whole.left + whole.width, Math.max(right + dx, left + w));
  if (h.includes('n')) top = Math.max(whole.top, Math.min(top + dy, bottom - t));
  if (h.includes('s')) bottom = Math.min(whole.top + whole.height, Math.max(bottom + dy, top + t));
  return { left, top, width: right - left, height: bottom - top };
}

/** 남길 네모 → 자르기 명령. 끌지 않은 변의 값은 그대로 둔다. 바뀐 것이 없으면 null. */
export function cropCommand(item: PicItem, end: Rect): EditCmd | null {
  const whole = wholeRect(item);
  if (!whole) return null;
  const edges = (r: Rect) => [r.left, r.top, r.left + r.width, r.top + r.height];
  const [now, to, all] = [edges({ left: item.x, top: item.y, width: item.width, height: item.height }), edges(end), edges(whole)];
  const was = item.shape!.crop!;
  const crop = { ...was };
  SIDES.forEach((s, i) => {
    const seen = seenAt(item, i);
    if (Math.abs(to[seen] - now[seen]) < 0.05) return;
    const size = seen % 2 === 0 ? whole.width : whole.height;
    crop[s] = Math.max(0, Math.round((Math.abs(to[seen] - all[seen]) / size) * PICTURE_CROP_FULL));
  });
  return SIDES.every((s) => crop[s] === was[s]) ? null : { kind: 'ShapePicture', target: item.at, crop };
}

/** 그렇게 자르면 너무 작아지는가(핵심부가 거절한다). 비스듬히 기울인 그림은 바깥 네모만 알아 여기서 모른다. */
export function tooSmall(item: PicItem, crop: PicCrop): boolean {
  const was = item.shape?.crop;
  if (!was || item.shape!.angle % 90 !== 0) return false;
  const lying = item.shape!.angle % 180 !== 0;
  const [w, h] = lying ? [item.height, item.width] : [item.width, item.height];
  const left = (a: number, b: number) => PICTURE_CROP_FULL - a - b;
  return (w * left(crop.left, crop.right)) / left(was.left, was.right) < PICTURE_MIN_PX || (h * left(crop.top, crop.bottom)) / left(was.top, was.bottom) < PICTURE_MIN_PX;
}

/** 보이는 그대로 왼쪽과 오른쪽(`horz`)이나 위와 아래(`vert`)를 바꾼 모양. 핵심부는 뒤집은 뒤 돌리므로, 눕힌 그림은 다른 쪽을 뒤집고 기울인 그림은 반대로 기울인다. */
export function flipSeen(way: keyof PicFlip, now: PicFlip, angle: number): { flip: PicFlip; angle?: number } {
  const lying = angle % 180 === 90;
  const own = lying ? (way === 'horz' ? 'vert' : 'horz') : way;
  return { flip: { ...now, [own]: !now[own] }, ...(angle % 90 === 0 ? {} : { angle: 360 - angle }) };
}

/** `/그림 뒤집기` 뒤의 글: 빈 글이나 `좌우`는 왼쪽과 오른쪽을, `위아래`는 위와 아래를 바꾸고, `바로`는 뒤집기 전으로. */
export function parseFlip(arg: string): keyof PicFlip | 'none' | { error: string } {
  const t = arg.replace(/\s+/g, '');
  if (t === '' || t === '좌우') return 'horz';
  if (t === '위아래' || t === '상하') return 'vert';
  return t === '바로' ? 'none' : { error: SHAPE_TEXT.flipArg };
}

const NAMES: Record<string, (typeof SIDES)[number]> = { 왼쪽: 'left', 위: 'top', 오른쪽: 'right', 아래: 'bottom' };

/** `/그림 자르기` 뒤의 글: `위 10 왼쪽 5`(원래 그림의 백분율, 적지 않은 변은 그대로) 또는 `없음`. */
export function parseCrop(arg: string, now: PicCrop): PicCrop | { error: string } {
  const t = arg.trim();
  if (t === '없음') return WHOLE;
  const crop = { ...now };
  const words = t.replace(/%/g, ' ').replace(/([가-힣])(\d)/g, '$1 $2').split(/[\s,]+/).filter(Boolean);
  if (words.length === 0 || words.length % 2) return { error: SHAPE_TEXT.cropArg };
  for (let i = 0; i < words.length; i += 2) {
    const side = Object.hasOwn(NAMES, words[i]) ? NAMES[words[i]] : undefined;
    if (!side || !/^\d{1,2}(\.\d{1,2})?$/.test(words[i + 1])) return { error: SHAPE_TEXT.cropArg };
    crop[side] = Math.round((Number(words[i + 1]) / 100) * PICTURE_CROP_FULL);
  }
  if (crop.left + crop.right >= PICTURE_CROP_FULL || crop.top + crop.bottom >= PICTURE_CROP_FULL) return { error: SHAPE_TEXT.cropAll };
  return crop;
}

/** `/그림 돌리기` 뒤의 글: 빈 글이나 `오른쪽`은 오른쪽으로 90도, `왼쪽`은 왼쪽으로 90도, `바로`는 바로 세우기, 수는 그 각도(음수는 왼쪽)로. */
export function parseTurn(arg: string, now: number): number | { error: string } {
  const t = arg.trim().replace(/\s*도$/, '');
  if (t === '' || t === '오른쪽') return (now + 90) % 360;
  if (t === '왼쪽') return (now + 270) % 360;
  if (t === '바로') return 0;
  if (!/^[+-]?\d{1,3}$/.test(t) || Math.abs(Number(t)) > 360) return { error: SHAPE_TEXT.turnArg };
  return (Number(t) + 360) % 360;
}
