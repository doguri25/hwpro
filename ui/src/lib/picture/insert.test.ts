import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import type { TextPos } from '../protocol';
import { insertFiles, insertPictures, outcomeNotice, uploader } from './insert';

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

  test('upload failure after good files keeps them and counts the rest', async () => {
    const { fake, id, ed } = setup();
    const bad = new File([new Uint8Array([1, 2, 3])], 'x.png', { type: 'image/png' });
    const o = await insertFiles(fake, ed, id, at, [pngFile('a.png'), bad, pngFile('c.png', 5, 5)]);
    expect(o.inserted).toHaveLength(1);
    expect(o.failed.map((f) => f.name)).toEqual(['x.png', 'c.png']);
    expect(outcomeNotice(o)).toBe('그림 1개를 넣었습니다. 2개는 넣지 못했습니다. 이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.');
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
    expect(outcomeNotice({ inserted: [ref, ref], failed: [{ name: 'a', message: '문구' }] })).toBe('그림 2개를 넣었습니다. 1개는 넣지 못했습니다. 문구');
    expect(outcomeNotice({ inserted: [], failed: [{ name: 'a', message: '문구' }] })).toBe('문구');
    expect(outcomeNotice({ inserted: [ref], failed: [{ name: 'a', message: '' }] })).toBe('그림 1개를 넣었습니다. 1개는 넣지 못했습니다.');
    expect(outcomeNotice({ inserted: [], failed: [{ name: 'a', message: '' }] })).toBeNull();
  });
});
