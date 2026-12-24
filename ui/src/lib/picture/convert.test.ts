import { describe, expect, it, vi } from 'vitest';
import { ofFile } from './files';
import { jpegOrientation, needsConvert, preparePicture, PICTURE_UNOPENABLE_TEXT } from './convert';

const bytes = (...parts: (number[] | string)[]) =>
  new Uint8Array(parts.flatMap((p) => (typeof p === 'string' ? [...p].map((c) => c.charCodeAt(0)) : p)));
const jpeg = (orientation: number) =>
  bytes([0xff, 0xd8, 0xff, 0xe1, 0, 34], 'Exif', [0, 0], 'MM', [0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0, 0, 0, 0, 0], [0xff, 0xd9]);
const file = (b: Uint8Array, name = 'a') => ofFile(new File([b as BlobPart], name));

describe('사진 형식 넓히기', () => {
  it('EXIF 회전을 읽는다', () => {
    expect(jpegOrientation(jpeg(6))).toBe(6);
    expect(jpegOrientation(jpeg(1))).toBe(1);
    expect(jpegOrientation(bytes([0xff, 0xd8, 0xff, 0xd9]))).toBe(1);
  });

  it('핵심부가 못 받는 형식과 돌려야 하는 JPEG만 바꾼다', () => {
    expect(needsConvert(bytes('RIFF', [0, 0, 0, 0], 'WEBP'))).toBe(true);
    expect(needsConvert(bytes('II', [42, 0]))).toBe(true);
    expect(needsConvert(bytes('MM', [0, 42]))).toBe(true);
    expect(needsConvert(bytes([0, 0, 0, 24], 'ftypheic'))).toBe(true);
    expect(needsConvert(jpeg(6))).toBe(true);
    expect(needsConvert(jpeg(1))).toBe(false);
    expect(needsConvert(bytes([0x89], 'PNG'))).toBe(false);
    expect(needsConvert(bytes('GIF89a'))).toBe(false);
  });

  it('그대로 넣을 것은 건드리지 않고, 바꿀 것은 바꾸며, 못 풀면 말한다', async () => {
    const out = new Blob(['x'], { type: 'image/png' });
    const convert = vi.fn(async () => out);
    const png = file(bytes([0x89], 'PNG'));
    expect(await preparePicture(png, convert)).toEqual({ blob: null });
    expect(convert).not.toHaveBeenCalled();
    const webp = file(bytes('RIFF', [0, 0, 0, 0], 'WEBP'));
    expect(await preparePicture(webp, convert)).toEqual({ blob: out });
    expect(await preparePicture(webp, async () => null)).toEqual({ error: PICTURE_UNOPENABLE_TEXT });
    expect(
      await preparePicture(webp, async () => {
        throw new Error('x');
      }),
    ).toEqual({ error: PICTURE_UNOPENABLE_TEXT });
  });

  it('JPEG와 단계가 많은 회색 그림은 JPEG로, 색이 적거나 투명한 것은 PNG로', async () => {
    const run = async (bytesIn: Uint8Array, pixel: (i: number) => number[]) => {
      const types: string[] = [];
      vi.stubGlobal('createImageBitmap', async () => ({ width: 16, height: 16, close: () => {} }));
      const ctx = { drawImage: () => {}, fillRect: () => {}, getImageData: () => ({ data: new Uint8ClampedArray(Array.from({ length: 256 }, (_, i) => pixel(i)).flat()) }) };
      vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(ctx as never);
      vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((done, type) => (types.push(type!), done(new Blob(['x'], { type }))));
      await preparePicture(file(bytesIn));
      vi.restoreAllMocks();
      vi.unstubAllGlobals();
      return types;
    };
    const gray = (i: number) => [i, i, i, 255];
    const webp = bytes('RIFF', [0, 0, 0, 0], 'WEBP');
    expect(await run(jpeg(6), gray)).toEqual(['image/jpeg']);
    expect(await run(jpeg(6), () => [255, 255, 255, 255])).toEqual(['image/jpeg']);
    expect(await run(webp, gray)).toEqual(['image/jpeg']);
    expect(await run(webp, (i) => (i % 2 ? [0, 0, 0, 255] : [255, 255, 255, 255]))).toEqual(['image/png']);
    expect(await run(webp, (i) => [i, i, i, i % 2 ? 0 : 255])).toEqual(['image/png']);
  });
});
