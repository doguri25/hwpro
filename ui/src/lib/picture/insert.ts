// 그림 넣는 길 공통: 올린 그림을 커서 자리에 차례로 넣는다(그림마다 doc_edit 한 번 = 되돌리기 한 번).
import { BackendError } from '../backend';
import type { Backend, DocId, EditCmd, EditResult, PicInfo, PicRef, TextPos } from '../protocol';
import { blobBytes, isPictureCandidate, tooLarge } from './bytes';
import { preparePicture } from './convert';
import { ofFile, type PictureFile } from './files';
import { PICTURE_FORMAT_TEXT, PICTURE_SLOW_TEXT, PICTURE_TOO_LARGE_TEXT, partialText } from './pictureText';

export interface InsertOutcome {
  inserted: PicRef[];
  /** message가 빈 글이면 이미 다른 길(고침 거절 알림)로 알렸다. */
  failed: { name: string; message: string }[];
}

/** 그림을 넣는 데 쓰는 편집 세션의 한 면(EditorSession.applyBatch). */
export interface PictureEditor {
  applyBatch(cmds: EditCmd[]): Promise<EditResult | null>;
}

/** 넣을 것 하나: 바꿀 것은 바꿨고 올리기만 남았다. 바이트는 올릴 차례에 읽는다. */
export interface Ready {
  name: string;
  read(): Promise<Blob>;
}

/** 읽어서 올리기. 그만뒀으면 null. */
export type Upload = (item: Ready) => Promise<PicInfo | null>;

export const uploader =
  (backend: Backend, docId: DocId): Upload =>
  async (item) =>
    backend.picPut(docId, await blobBytes(await item.read()));

/**
 * 그림들을 at에 차례로 넣는다. 같은 `at`에 넣으면 rhwp가 앞 그림 뒤에 끼워 놓은 차례가 유지된다.
 * 올리기는 넣기 바로 앞에서 한 장씩 한다: 그림 표는 아직 넣지 않은 것을 몇 개만 남기므로 미리 올려 두면 밀려난다.
 * 하나가 실패하면 거기서 멈추고, 그 그림과 남은 것을 실패로 센다(앞의 것은 남는다).
 * 고침 거절의 글은 EditorSession이 `onRejected`로 이미 알렸으므로 여기서는 빈 글이다.
 */
export async function insertPictures(ed: PictureEditor, at: TextPos, items: Ready[], upload: Upload): Promise<InsertOutcome> {
  const out: InsertOutcome = { inserted: [], failed: [] };
  for (let i = 0; i < items.length; i++) {
    let info: PicInfo | null = null;
    let message = '';
    try {
      info = await upload(items[i]);
    } catch (e) {
      message = failText(e);
    }
    const r = info && (await ed.applyBatch([{ kind: 'InsertPicture', at, name: info.name, width: null, height: null, placement: 'inline' }]));
    if (!r) {
      items.slice(i).forEach((rest, n) => out.failed.push({ name: rest.name, message: n === 0 ? message : '' }));
      return out;
    }
    if (r.picture) out.inserted.push(r.picture);
  }
  return out;
}

function failText(e: unknown): string {
  return e instanceof BackendError ? e.message : '내부 오류입니다.';
}

/** 사진 하나를 바꾸는 데 기다리는 한도. */
const CONVERT_MAX_MS = 30_000;

/** 넣을 것과 실패. */
export interface Prepared {
  items: Ready[];
  failed: InsertOutcome['failed'];
}

function inTime<T>(p: Promise<T>, late: T): Promise<T> {
  let timer: ReturnType<typeof setTimeout>;
  return Promise.race([p, new Promise<T>((r) => (timer = setTimeout(() => r(late), CONVERT_MAX_MS)))]).finally(() => clearTimeout(timer));
}

/** 파일들을 바꾼다(올리지 않는다). 실패하면 거기서 멈추고 남은 것을 실패로 센다. `stop()`이 참이면 더 바꾸지 않는다. */
export async function prepareFiles(files: PictureFile[], onConvert?: () => void, stop?: () => boolean): Promise<Prepared> {
  const items: Ready[] = [];
  const failed: InsertOutcome['failed'] = [];
  for (let i = 0; i < files.length && !stop?.(); i++) {
    const f = files[i];
    let message: string | null = null;
    // 바꿔 넣는 형식은 원본이 커도 바꾼 뒤에 작아질 수 있다. 나머지는 읽기 전에 거른다.
    const convertible = /\.(webp|tiff?|heic|heif|avif)$/i.test(f.name) || /^image\/(webp|tiff|heic|heif|avif)$/i.test(f.type);
    if (tooLarge(f.size) && !convertible) message = PICTURE_TOO_LARGE_TEXT;
    else if (!isPictureCandidate(f.name, f.type)) message = PICTURE_FORMAT_TEXT;
    else {
      try {
        const ready = await inTime(preparePicture(f, undefined, onConvert), { error: PICTURE_SLOW_TEXT });
        if ('error' in ready) message = ready.error;
        else if (tooLarge(ready.blob?.size ?? f.size)) message = PICTURE_TOO_LARGE_TEXT;
        else {
          const { blob } = ready;
          items.push({ name: f.name, read: blob ? async () => blob : () => f.read() });
        }
      } catch (e) {
        message = failText(e);
      }
    }
    if (message !== null) {
      failed.push({ name: f.name, message });
      for (const rest of files.slice(i + 1)) failed.push({ name: rest.name, message: '' });
      break;
    }
  }
  return { items, failed };
}

/** 파일들을 올리고 넣는다. */
export async function insertFiles(backend: Backend, ed: PictureEditor, docId: DocId, at: TextPos, files: File[]): Promise<InsertOutcome> {
  const { items, failed } = await prepareFiles(files.map(ofFile));
  const out = await insertPictures(ed, at, items, uploader(backend, docId));
  out.failed.push(...failed);
  return out;
}

/** 알림 글. 모두 들어갔으면 null. 하나도 안 들어갔으면 첫 실패 글만(없으면 null). */
export function outcomeNotice(o: InsertOutcome): string | null {
  if (o.failed.length === 0) return null;
  const first = o.failed.find((f) => f.message !== '')?.message ?? '';
  if (o.inserted.length === 0) return first === '' ? null : first;
  return first === '' ? partialText(o.inserted.length, o.failed.length) : `${partialText(o.inserted.length, o.failed.length)} ${first}`;
}
