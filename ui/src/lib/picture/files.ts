// 넣을 그림 파일. 화면이 가진 것(웹 끌어 놓기·붙여 넣기)과 앱이 들고 있는 것(앱 끌어 놓기·고르기 창)을 같은 꼴로 다룬다.
// 앱이 들고 있는 것은 경로를 모르고 바이트도 미리 받지 않는다: 가릴 때 머리만, 올릴 차례에 전체를 하나씩 받는다.
import type { AppBackend } from '../backend';
import type { PickedPictures } from '../protocol';
import { blobBytes } from './bytes';

/** 형식과 회전 정보를 가리는 데 읽는 앞부분. */
export const HEAD_BYTES = 256 * 1024;

export interface PictureFile {
  name: string;
  type: string;
  size: number;
  head(): Promise<Uint8Array>;
  read(): Promise<Blob>;
}

/** 앱이 들고 있는 묶음. 다 쓰면 `done`으로 놓는다. 놓은 자리를 먼저 적으려고 목록은 나중에 와도 된다. */
export interface AppPictures {
  files: PictureFile[] | Promise<PictureFile[]>;
  done(): void;
}

export const ofFile = (f: File): PictureFile => ({
  name: f.name,
  type: f.type,
  size: f.size,
  head: () => blobBytes(f.slice(0, HEAD_BYTES)),
  read: async () => f,
});

export function ofPicked(backend: Pick<AppBackend, 'pictureRead' | 'picturesDone'>, { pick, files }: PickedPictures): AppPictures {
  return {
    files: files.map((f, i) => ({
      name: f.name,
      type: '',
      size: f.bytes,
      head: () => backend.pictureRead(pick, i, HEAD_BYTES),
      read: async () => new Blob([(await backend.pictureRead(pick, i, null)) as BlobPart]),
    })),
    done: () => void backend.picturesDone(pick).catch(() => {}),
  };
}
