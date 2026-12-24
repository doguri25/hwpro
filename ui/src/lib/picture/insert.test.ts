import { describe, expect, test } from 'vitest';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import type { TextPos } from '../protocol';
import { ofFile } from './files';
import { insertFiles, insertPictures, outcomeNotice, prepareFiles, uploader } from './insert';
import { PICTURE_FORMAT_TEXT } from './pictureText';

const at: TextPos = { section: 0, para: 0, offset: 1, cell: [] };

function png(w: number, h: number, salt = 0): Uint8Array {
  const b = new Uint8Array(33 + salt);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const v = new DataView(b.buffer);
  v.setUint32(16, w);
  v.setUint32(20, h);
  return b;
}
const pngFile = (name: string, w = 100, h = 50, salt = 0) => new File([png(w, h, salt) as BlobPart], name, { type: 'image/png' });

function setup() {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', ['가나다', '라마']).docId;
  const rejected: string[] = [];
  const ed = new EditorSession(fake, id, () => {}, undefined, (e) => rejected.push(e.code));
  return { fake, id, ed, rejected };
}

const ready = (name: string, w: number) => ({ name, read: async () => new Blob([png(w, 10) as BlobPart]) });

describe('insertPictures', () => {
  test('한 장씩 올려 바로 넣고, 거절되면 거기서 멈춘다', async () => {
    const { fake, id, ed, rejected } = setup();
    const [a, b, c] = [ready('a', 10), ready('b', 20), ready('c', 30)];
    const up = uploader(fake, id);
    const ok = await insertPictures(ed, at, [a, b], up);
    expect(ok.inserted).toHaveLength(2);
    expect(ok.failed).toEqual([]);
    expect(fake.calls.map((x) => x.name)).toEqual(['pic_put', 'doc_edit', 'pic_put', 'doc_edit']);
    fake.failNextPicture('PICTURE_UNRENDERABLE');
    const o = await insertPictures(ed, at, [a, b, c], up);
    expect(o.inserted).toEqual([]);
    expect(o.failed.map((f) => f.name)).toEqual(['a', 'b', 'c']);
    expect(rejected).toEqual(['PICTURE_UNRENDERABLE']);
    expect(fake.calls.filter((x) => x.name === 'pic_put')).toHaveLength(3);
  });
});

describe('prepareFiles', () => {
  test('앱이 준 파일은 이름이 아니라 내용으로 가린다', async () => {
    const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 16, 0x4a, 0x46, 0x49, 0x46, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0xff, 0xd9]);
    const bytes = (s: string) => Uint8Array.from(s, (c) => c.charCodeAt(0));
    const picked = [
      { name: '사진.jfif', bytes: jpeg },
      { name: '사진.jpe', bytes: jpeg },
      { name: '이름만', bytes: png(4, 4) },
      { name: 'a.dib', bytes: bytes('BM' + ' '.repeat(60)) },
      { name: 'b.사본', bytes: bytes('GIF89a' + ' '.repeat(20)) },
      { name: '글.txt', bytes: bytes('GIF 이야기는 아니다'.replace(/[^\x00-\xff]/g, '?')) },
      { name: '빈 파일', bytes: new Uint8Array() },
    ];
    const read: string[] = [];
    const files = picked.map((f) => ({
      name: f.name, type: '', size: f.bytes.length,
      head: async () => f.bytes,
      read: async () => {
        read.push(f.name);
        return new Blob([f.bytes as BlobPart]);
      },
    }));
    const { items, failed } = await prepareFiles(files);
    expect(items.map((i) => i.name)).toEqual(['사진.jfif', '사진.jpe', '이름만', 'a.dib', 'b.사본']);
    expect(failed).toEqual(['글.txt', '빈 파일'].map((name) => ({ name, message: PICTURE_FORMAT_TEXT })));
    expect(read).toEqual([]);
  });

  test('머리를 읽지 못한 파일은 그것만 까닭과 함께 빠진다', async () => {
    const lost = { name: '없음', type: '', size: 3, head: () => Promise.reject(new BackendError({ code: 'NOT_FOUND', message: '파일을 찾지 못했습니다.' })), read: async () => new Blob() };
    const { items, failed } = await prepareFiles([lost, ofFile(pngFile('a.png'))]);
    expect([items.map((i) => i.name), failed]).toEqual([['a.png'], [{ name: '없음', message: '파일을 찾지 못했습니다.' }]]);
  });
});

describe('insertFiles', () => {
  test('uploads and inserts in order', async () => {
    const { fake, id, ed } = setup();
    const o = await insertFiles(fake, ed, id, at, [pngFile('a.png', 10, 10), pngFile('b.png', 20, 10)]);
    expect(o.inserted).toHaveLength(2);
    expect(o.failed).toEqual([]);
    expect(outcomeNotice(o)).toBeNull();
  });

  test('drop_rejects_by_content_not_extension', async () => {
    const { fake, id, ed } = setup();
    const webp = new File([new TextEncoder().encode('RIFF\0\0\0\0WEBPVP8 ') as BlobPart], 'fake.png', { type: 'image/png' });
    const o = await insertFiles(fake, ed, id, at, [webp]);
    expect(o.inserted).toEqual([]);
    expect(o.failed).toEqual([{ name: 'fake.png', message: '이 컴퓨터에서 열 수 없는 형식입니다. PNG나 JPG로 바꿔 주세요.' }]);
    expect(outcomeNotice(o)).toBe('이 컴퓨터에서 열 수 없는 형식입니다. PNG나 JPG로 바꿔 주세요.');
  });

  test('나쁜 것만 건너뛰고 나머지를 차례대로 넣는다', async () => {
    const { fake, id, ed } = setup();
    const bad = new File([new Uint8Array([1, 2, 3])], 'x.png', { type: 'image/png' });
    const o = await insertFiles(fake, ed, id, at, [pngFile('a.png'), bad, pngFile('c.png', 5, 5)]);
    expect(o.inserted).toHaveLength(2);
    expect(o.failed.map((f) => f.name)).toEqual(['x.png']);
    expect(outcomeNotice(o)).toBe('그림 2개를 넣었습니다. 1개는 넣지 못했습니다. x.png: 이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.');
  });

  test('앞의 svg나 가운데의 풀 수 없는 heic 때문에 멀쩡한 것이 빠지지 않는다', async () => {
    const svg = new File(['<svg xmlns="http://www.w3.org/2000/svg"/>'], '로고.svg', { type: 'image/svg+xml' });
    const heic = new File([new TextEncoder().encode('\0\0\0\x18ftypheic\0\0\0\0') as BlobPart], 'IMG_0002.HEIC', { type: '' });
    for (const [files, bad] of [[[svg, pngFile('a.png', 11), pngFile('b.png', 22)], '로고.svg'], [[pngFile('a.png', 11), heic, pngFile('b.png', 22)], 'IMG_0002.HEIC']] as const) {
      const { fake, id, ed, rejected } = setup();
      const o = await insertFiles(fake, ed, id, at, [...files]);
      expect(o.failed.map((f) => [f.name, f.message !== ''])).toEqual([[bad, true]]);
      const pics = (await fake.docPictures(id, [0])).pages.flatMap((p) => p.pictures);
      expect(pics.map((p) => p.width / p.height)).toEqual([11 / 50, 22 / 50]);
      expect(outcomeNotice(o)).toMatch(new RegExp(`^그림 2개를 넣었습니다\\. 1개는 넣지 못했습니다\\. ${bad.replace('.', '\\.')}: `));
      expect(rejected).toEqual([]);
    }
  });

  test('non-picture name and too large are refused before reading', async () => {
    const { fake, id, ed } = setup();
    const doc = new File([new Uint8Array([1])], 'a.hwp', { type: '' });
    expect((await insertFiles(fake, ed, id, at, [doc])).failed[0].message).toContain('PNG·JPG·GIF·BMP만');
    const big = { name: 'big.png', type: 'image/png', size: 20 * 1024 * 1024 + 1 } as File;
    expect((await insertFiles(fake, ed, id, at, [big])).failed[0].message).toBe('그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.');
    expect(fake.calls.filter((c) => c.name === 'pic_put')).toHaveLength(0);
  });
});

describe('outcomeNotice', () => {
  const ref = { section: 0, para: 0, cell: [], control: 0 };
  test('texts', () => {
    expect(outcomeNotice({ inserted: [ref, ref], failed: [] })).toBeNull();
    const f = (name: string, message = '문구') => ({ name, message });
    expect(outcomeNotice({ inserted: [ref, ref], failed: [f('a')] })).toBe('그림 2개를 넣었습니다. 1개는 넣지 못했습니다. a: 문구');
    // 까닭이 같으면 이름을 모으고, 이름이 많거나 길면 줄인다.
    expect(outcomeNotice({ inserted: [], failed: [f('a'), f('b'), f('c')] })).toBe('그림 3개를 넣지 못했습니다. a, b 외 1개: 문구');
    expect(outcomeNotice({ inserted: [ref], failed: [f('a'), f('b', '다른 문구.'), f('c')] })).toBe('그림 1개를 넣었습니다. 3개는 넣지 못했습니다. a, c: 문구 b: 다른 문구.');
    expect(outcomeNotice({ inserted: [ref], failed: [f('a'), f('b', '둘.'), f('c', '셋.'), f('d', '넷.')] })).toBe('그림 1개를 넣었습니다. 4개는 넣지 못했습니다. a: 문구 b: 둘. (외 2개)');
    expect(outcomeNotice({ inserted: [ref], failed: [f(`${'가'.repeat(40)}.jpeg`)] })).toBe(`그림 1개를 넣었습니다. 1개는 넣지 못했습니다. ${'가'.repeat(14)}…${'가'.repeat(4)}.jpeg: 문구`);
    // 거절의 까닭을 이미 알렸으면 하나도 넣지 못한 때에 그 말을 덮지 않는다.
    expect(outcomeNotice({ inserted: [], failed: [f('b', ''), f('a')] })).toBeNull();
    expect(outcomeNotice({ inserted: [], failed: [{ name: 'a', message: '문구' }] })).toBe('문구');
    expect(outcomeNotice({ inserted: [ref], failed: [{ name: 'a', message: '' }] })).toBe('그림 1개를 넣었습니다. 1개는 넣지 못했습니다.');
    expect(outcomeNotice({ inserted: [], failed: [{ name: 'a', message: '' }] })).toBeNull();
  });
});
