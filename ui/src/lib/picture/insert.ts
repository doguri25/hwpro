// 그림 넣는 길 공통: 올린 그림을 커서 자리에 차례로 넣는다(그림마다 doc_edit 한 번 = 되돌리기 한 번).
import { BackendError } from '../backend';
import type { Backend, DocId, EditCmd, EditResult, PicInfo, PicRef, TextPos } from '../protocol';
import { blobBytes, isPictureCandidate, tooLarge } from './bytes';
import { isPictureHead, preparePicture } from './convert';
import { ofFile, type PictureFile } from './files';
import { PICTURE_FORMAT_TEXT, PICTURE_SLOW_TEXT, PICTURE_TOO_LARGE_TEXT, noneText, partialText, skippedText } from './pictureText';

export interface InsertOutcome {
  inserted: PicRef[];
  /** message가 빈 글이면 까닭을 이미 다른 길로 알렸다(고침 거절, 그만두기). */
  failed: { name: string; message: string }[];
}

/** 그림을 넣는 데 쓰는 편집 세션의 한 면. 던지면 그 그림만의 잘못이고, null이면 넣기를 그만둔다(까닭은 세션이 알렸다). */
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
 * 읽거나 올리지 못한 것은 그것만 건너뛴다. 그만뒀거나 고침이 거절되면(잠긴 자리처럼 뒤의 것도 같다) 멈추고 남은 것을 모두
 * 실패로 센다. 거절의 글은 EditorSession이 `onRejected`로 이미 알렸으므로 여기서는 빈 글이다.
 */
export async function insertPictures(ed: PictureEditor, at: TextPos, items: Ready[], upload: Upload): Promise<InsertOutcome> {
  const out: InsertOutcome = { inserted: [], failed: [] };
  for (const [i, item] of items.entries()) {
    try {
      const info = await upload(item);
      const r = info && (await ed.applyBatch([{ kind: 'InsertPicture', at, name: info.name, width: null, height: null, placement: 'inline' }]));
      if (!r) {
        out.failed.push(...items.slice(i).map(({ name }) => ({ name, message: '' })));
        return out;
      }
      if (r.picture) {
        out.inserted.push(r.picture);
        // 마크다운의 그림은 제 문단을 새로 연다: 다음 그림은 그 뒤다.
        if (at.cell.length === 0 && r.picture.para !== at.para) at = { ...at, para: r.picture.para, offset: 0 };
      }
    } catch (e) {
      out.failed.push({ name: item.name, message: failText(e) });
    }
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

/** 앱의 고르기 창은 '모든 파일'로 어떤 이름이든 준다: 이름과 종류로 모르면 내용을 본다. */
async function prepareOne(f: PictureFile, onConvert?: () => void): ReturnType<typeof preparePicture> {
  if (!isPictureCandidate(f.name, f.type) && !isPictureHead(await f.head())) return { error: PICTURE_FORMAT_TEXT };
  return preparePicture(f, undefined, onConvert);
}

/** 파일들을 바꾼다(올리지 않는다). 바꾸지 못한 것은 그것만 실패로 적는다. `stop()`이 참이면 더 바꾸지 않는다. */
export async function prepareFiles(files: PictureFile[], onConvert?: () => void, stop?: () => boolean): Promise<Prepared> {
  const items: Ready[] = [];
  const failed: InsertOutcome['failed'] = [];
  for (const f of files) {
    if (stop?.()) break;
    let message: string | null = null;
    // 바꿔 넣는 형식은 원본이 커도 바꾼 뒤에 작아질 수 있다. 나머지는 읽기 전에 거른다.
    const convertible = /\.(webp|tiff?|heic|heif|avif)$/i.test(f.name) || /^image\/(webp|tiff|heic|heif|avif)$/i.test(f.type);
    if (tooLarge(f.size) && !convertible) message = PICTURE_TOO_LARGE_TEXT;
    else {
      try {
        const ready = await inTime(prepareOne(f, onConvert), { error: PICTURE_SLOW_TEXT });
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
    if (message !== null) failed.push({ name: f.name, message });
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

/** 알림 글: 넣지 못한 것의 이름과 까닭. 모두 들어갔거나, 하나도 못 넣은 까닭을 이미 알렸으면 null. */
export function outcomeNotice({ inserted, failed }: InsertOutcome): string | null {
  if (failed.length === 0) return null;
  const why = failed.filter((f) => f.message !== '');
  if (inserted.length > 0) return [partialText(inserted.length, failed.length), skippedText(why)].join(' ').trimEnd();
  if (why.length < failed.length) return null;
  return failed.length === 1 ? failed[0].message : `${noneText(failed.length)} ${skippedText(why)}`;
}
