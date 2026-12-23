// 그림 넣는 길 공통: 올린 그림을 커서 자리에 차례로 넣는다(그림마다 doc_edit 한 번 = 되돌리기 한 번).
import { BackendError } from '../backend';
import type { Backend, DocId, EditCmd, EditResult, PicInfo, PicRef, TextPos } from '../protocol';
import { blobBytes, isPictureCandidate, tooLarge } from './bytes';
import { preparePicture } from './convert';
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

/**
 * 올린 그림들을 at에 차례로 넣는다. 같은 `at`에 넣으면 rhwp가 앞 그림 뒤에 끼워 놓은 차례가 유지된다.
 * 하나가 실패하면 거기서 멈추고, 그 그림과 남은 것을 실패로 센다(앞의 것은 남는다).
 * 고침 거절의 글은 EditorSession이 `onRejected`로 이미 알렸으므로 여기서는 빈 글이다.
 */
export async function insertPictures(ed: PictureEditor, at: TextPos, infos: PicInfo[]): Promise<InsertOutcome> {
  const out: InsertOutcome = { inserted: [], failed: [] };
  for (let i = 0; i < infos.length; i++) {
    const r = await ed.applyBatch([{ kind: 'InsertPicture', at, name: infos[i].name, width: null, height: null, placement: 'inline' }]);
    if (!r) {
      for (const rest of infos.slice(i)) out.failed.push({ name: rest.name, message: '' });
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

/** 올린 그림들과 실패. */
export interface Prepared {
  infos: PicInfo[];
  failed: InsertOutcome['failed'];
}

function inTime<T>(p: Promise<T>, late: T): Promise<T> {
  let timer: ReturnType<typeof setTimeout>;
  return Promise.race([p, new Promise<T>((r) => (timer = setTimeout(() => r(late), CONVERT_MAX_MS)))]).finally(() => clearTimeout(timer));
}

/** 파일들을 바꾸고 올린다. 실패하면 거기서 멈추고 남은 것을 실패로 센다. */
export async function prepareFiles(backend: Backend, docId: DocId, files: File[], onConvert?: () => void): Promise<Prepared> {
  const infos: PicInfo[] = [];
  const failed: InsertOutcome['failed'] = [];
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    let message: string | null = null;
    // 바꿔 넣는 형식은 원본이 커도 바꾼 뒤에 작아질 수 있다. 나머지는 읽기 전에 거른다.
    const convertible = /\.(webp|tiff?|heic|heif|avif)$/i.test(f.name) || /^image\/(webp|tiff|heic|heif|avif)$/i.test(f.type);
    if (tooLarge(f) && !convertible) message = PICTURE_TOO_LARGE_TEXT;
    else if (!isPictureCandidate(f.name, f.type)) message = PICTURE_FORMAT_TEXT;
    else {
      try {
        const ready = await inTime(preparePicture(f, undefined, onConvert), { error: PICTURE_SLOW_TEXT });
        if ('error' in ready) message = ready.error;
        else if (tooLarge(ready.blob)) message = PICTURE_TOO_LARGE_TEXT;
        else infos.push(await backend.picPut(docId, await blobBytes(ready.blob)));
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
  return { infos, failed };
}

/** 파일들을 올리고 넣는다. */
export async function insertFiles(backend: Backend, ed: PictureEditor, docId: DocId, at: TextPos, files: File[]): Promise<InsertOutcome> {
  const { infos, failed } = await prepareFiles(backend, docId, files);
  const out = await insertPictures(ed, at, infos);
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
