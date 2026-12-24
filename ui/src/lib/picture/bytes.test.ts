import { describe, expect, test } from 'vitest';
import { PICTURE_MAX_BYTES } from '../protocol';
import { blobBytes, isPictureCandidate, tooLarge } from './bytes';

describe('bytes', () => {
  test('isPictureCandidate by name or type', () => {
    expect(isPictureCandidate('a.PNG', '')).toBe(true);
    expect(isPictureCandidate('x', 'image/jpeg')).toBe(true);
    expect(isPictureCandidate('a.webp', '')).toBe(true);
    expect(isPictureCandidate('a.hwp', '')).toBe(false);
    expect(isPictureCandidate('png', 'text/plain')).toBe(false);
    expect(isPictureCandidate('', '')).toBe(false);
  });

  test('blobBytes reads the bytes', async () => {
    expect(Array.from(await blobBytes(new Blob([new Uint8Array([1, 2, 3])])))).toEqual([1, 2, 3]);
  });

  test('tooLarge by size', () => {
    expect(tooLarge(PICTURE_MAX_BYTES)).toBe(false);
    expect(tooLarge(PICTURE_MAX_BYTES + 1)).toBe(true);
  });
});
