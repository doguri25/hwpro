// 파일·붙여 넣은 것에서 그림 바이트를 얻는 도우미. 형식 판단은 핵심부가 내용으로 한다(여기서는 후보만 고른다).
import { PICTURE_MAX_BYTES } from '../protocol';

const PICTURE_EXTS = new Set(['png', 'jpg', 'jpeg', 'jfif', 'gif', 'bmp', 'webp', 'heic', 'heif', 'avif', 'svg', 'tif', 'tiff']);

/** 이름의 확장자나 `type`이 그림처럼 보이는가. 형식이 되는지는 핵심부가 가린다(webp 등은 일부러 후보로 둬 거절 글귀를 받는다). */
export function isPictureCandidate(name: string, type: string): boolean {
  if (type.toLowerCase().startsWith('image/')) return true;
  const dot = name.lastIndexOf('.');
  return dot >= 0 && PICTURE_EXTS.has(name.slice(dot + 1).toLowerCase());
}

/** 올리기에 너무 큰가(읽기 전에 거른다). */
export function tooLarge(bytes: number): boolean {
  return bytes > PICTURE_MAX_BYTES;
}

export async function blobBytes(blob: Blob): Promise<Uint8Array> {
  if (typeof blob.arrayBuffer === 'function') return new Uint8Array(await blob.arrayBuffer());
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(new Uint8Array(r.result as ArrayBuffer));
    r.onerror = () => reject(r.error);
    r.readAsArrayBuffer(blob);
  });
}
