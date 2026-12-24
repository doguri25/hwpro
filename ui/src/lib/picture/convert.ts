// 핵심부가 받는 것은 PNG·JPG·GIF·BMP다. 그 밖(WebP·TIFF·HEIC·AVIF)은 브라우저가 풀 수 있으면 PNG나 JPEG로 바꿔
// 지금 길로 넣는다. 회전 정보(EXIF)가 있는 JPEG도 바로 세워 다시 만든다.
import { PICTURE_MAX_BYTES } from '../protocol';
import { blobBytes } from './bytes';
import type { PictureFile } from './files';

export const PICTURE_UNOPENABLE_TEXT = '이 컴퓨터에서 열 수 없는 형식입니다. PNG나 JPG로 바꿔 주세요.';

/** JPEG의 EXIF 회전 값(1~8). 없으면 1. */
export function jpegOrientation(b: Uint8Array): number {
  if (b[0] !== 0xff || b[1] !== 0xd8) return 1;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  for (let i = 2; i + 4 <= b.length && b[i] === 0xff && b[i + 1] !== 0xda; ) {
    const len = v.getUint16(i + 2);
    const tiff = i + 10;
    if (b[i + 1] === 0xe1 && tiff + 8 <= b.length && String.fromCharCode(...b.subarray(i + 4, i + 8)) === 'Exif') {
      const little = b[tiff] === 0x49;
      const ifd = tiff + v.getUint32(tiff + 4, little);
      if (ifd + 2 > b.length) return 1;
      const count = v.getUint16(ifd, little);
      for (let k = 0; k < count; k++) {
        const at = ifd + 2 + k * 12;
        if (at + 10 > b.length) break;
        if (v.getUint16(at, little) === 0x0112) return v.getUint16(at + 8, little);
      }
      return 1;
    }
    i += 2 + len;
  }
  return 1;
}

/** 내용으로 보아 바꿔야 하는가. */
export function needsConvert(b: Uint8Array): boolean {
  const text = (from: number, to: number) => String.fromCharCode(...b.subarray(from, to));
  if (text(0, 4) === 'RIFF' && text(8, 12) === 'WEBP') return true;
  if ((text(0, 2) === 'II' && b[2] === 42 && b[3] === 0) || (text(0, 2) === 'MM' && b[2] === 0 && b[3] === 42)) return true;
  if (text(4, 8) === 'ftyp' && /^(hei|hev|mif1|msf1|avi)/.test(text(8, 12))) return true;
  return jpegOrientation(b) > 1;
}

/** 내용으로 보아 그림인가(넣을 수 있거나 바꿔 볼 형식). 핵심부가 올린 바이트로 다시 본다. */
export function isPictureHead(b: Uint8Array): boolean {
  const starts = (...head: number[]) => head.every((x, i) => b[i] === x);
  return starts(0x89, 0x50, 0x4e, 0x47) || starts(0xff, 0xd8, 0xff) || starts(0x47, 0x49, 0x46, 0x38) || starts(0x42, 0x4d) || needsConvert(b);
}

/** 바꾸기. 풀지 못하면 null. */
export type Convert = (file: Blob) => Promise<Blob | null>;

/** 넣을 수 있게 바꾼다. 그대로 넣을 수 있는 것이면 `blob`이 null이다(올릴 차례에 읽는다). */
export async function preparePicture(file: PictureFile, convert: Convert = browserConvert, onConvert?: () => void): Promise<{ blob: Blob | null } | { error: string }> {
  // 머리(EXIF 포함)만 읽고 가린다.
  if (!needsConvert(await file.head())) return { blob: null };
  onConvert?.();
  const source = await file.read();
  try {
    const blob = await convert(source);
    return blob ? { blob } : { error: PICTURE_UNOPENABLE_TEXT };
  } catch {
    return { error: PICTURE_UNOPENABLE_TEXT };
  }
}

interface Decoded {
  image: CanvasImageSource;
  width: number;
  height: number;
  close(): void;
}

/** `createImageBitmap`이 못 푸는 것(WebKit의 HEIC 등)은 `<img>`로 한 번 더. 둘 다 EXIF 회전을 따른다. */
async function decode(file: Blob): Promise<Decoded> {
  try {
    const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
    return { image: bitmap, width: bitmap.width, height: bitmap.height, close: () => bitmap.close() };
  } catch {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.src = url;
    try {
      await img.decode();
    } catch (e) {
      URL.revokeObjectURL(url);
      throw e;
    }
    return { image: img, width: img.naturalWidth, height: img.naturalHeight, close: () => URL.revokeObjectURL(url) };
  }
}

/** 작게 뽑아 본 점들: 투명한 데가 있거나 색이 적으면 그림(PNG), 아니면 사진(JPEG). 단계가 많은 회색은 흑백 사진이다. */
function looksDrawn(d: Decoded): boolean {
  const scale = Math.min(1, 256 / Math.max(d.width, d.height));
  const c = canvasOf(Math.max(1, Math.round(d.width * scale)), Math.max(1, Math.round(d.height * scale)));
  c.ctx.imageSmoothingEnabled = false;
  c.ctx.drawImage(d.image, 0, 0, c.el.width, c.el.height);
  const px = c.ctx.getImageData(0, 0, c.el.width, c.el.height).data;
  const colors = new Set<number>();
  let gray = true;
  for (let i = 0; i < px.length; i += 4) {
    if (px[i + 3]! < 255) return true;
    colors.add((px[i]! << 16) | (px[i + 1]! << 8) | px[i + 2]!);
    gray &&= px[i] === px[i + 1] && px[i] === px[i + 2];
    if (colors.size > 1024) return false;
  }
  return !(gray && colors.size > 64);
}

function canvasOf(width: number, height: number) {
  const el = document.createElement('canvas');
  el.width = width;
  el.height = height;
  const ctx = el.getContext('2d');
  if (!ctx) throw new Error('canvas');
  return { el, ctx };
}

const browserConvert: Convert = async (file) => {
  // JPEG는 이미 손실 압축이고 투명이 없다: PNG로 바꾸면 몇 배로 커진다.
  const jpeg = new Uint8Array(await blobBytes(file.slice(0, 2)));
  const d = await decode(file);
  try {
    const { el, ctx } = canvasOf(d.width, d.height);
    const encode = (type: string) => new Promise<Blob | null>((done) => el.toBlob(done, type, 0.92));
    if (!(jpeg[0] === 0xff && jpeg[1] === 0xd8) && looksDrawn(d)) {
      ctx.drawImage(d.image, 0, 0);
      const png = await encode('image/png');
      if (png && png.size <= PICTURE_MAX_BYTES) return png;
    }
    // JPEG에는 투명이 없다: 흰 바탕에 그린다.
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, el.width, el.height);
    ctx.drawImage(d.image, 0, 0);
    return await encode('image/jpeg');
  } finally {
    d.close();
  }
};
