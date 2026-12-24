import { afterEach, describe, expect, it, vi } from 'vitest';
// @ts-expect-error 화면 코드는 node 형을 싣지 않는다(시험에서만 쓴다).
import v8 from 'node:v8';
// @ts-expect-error
import vm from 'node:vm';
import { FakeBackend } from '../backend.fake';
import { EditorSession } from '../edit/editor.svelte';
import { ofPicked } from './files';
import { insertLate } from './lateInsert';
import { PICTURE_TOO_LARGE_TEXT } from './pictureText';

describe('insertLate', () => {
  it('넣고 난 뒤에는 붙인 파일을 붙들지 않는다(세션과 그만두기 신호가 살아 있어도)', async () => {
    v8.setFlagsFromString('--expose_gc');
    const gc = vm.runInNewContext('gc') as () => void;
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가나다']);
    const ed = new EditorSession(fake, docId, () => {});
    const quit = new AbortController();
    const host = { say: () => {}, shown: () => true, select: () => {} };
    const refs: WeakRef<File>[] = [];
    for (let i = 0; i < 5; i++) {
      // 따로 선 함수에서 만들어 시험의 변수가 파일을 붙들지 않게 한다.
      await (() => {
        const file = new File([new Uint8Array([1, 2, 3, i])], `${i}.png`, { type: 'image/png' });
        refs.push(new WeakRef(file));
        return insertLate(host, ed, fake, docId, [file], async (here) => here, quit.signal);
      })();
    }
    for (let i = 0; i < 3; i++) {
      await new Promise((r) => setTimeout(r, 0));
      gc();
    }
    expect(refs.filter((r) => r.deref()).length).toBe(0);
    expect(ed.left).toBe(false);
  });
});

/** 앱이 들고 있는 묶음: 화면은 이름과 크기만 알고, 바이트는 차례가 된 것만 하나씩 받는다. */
describe('앱에서 고른 사진', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  const png = (w: number) => {
    const b = new Uint8Array(33);
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
    const v = new DataView(b.buffer);
    v.setUint32(16, w);
    v.setUint32(20, 10);
    return b;
  };
  const text = (s: string) => new Uint8Array([...s].map((c) => c.charCodeAt(0)));
  /** 90도 돌려 찍은 JPEG의 앞부분. */
  const turned = new Uint8Array([
    0xff, 0xd8, 0xff, 0xe1, 0, 34, ...text('Exif'), 0, 0, ...text('MM'), 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0, 0xff, 0xd9,
  ]);

  async function drop(files: { name: string; bytes: Uint8Array }[], sizes: Record<number, number> = {}) {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가나다']);
    const ed = new EditorSession(fake, docId, () => {});
    fake.pickedFiles = files;
    const got = await fake.picturesFromDrop(1);
    for (const [i, bytes] of Object.entries(sizes)) got.files[Number(i)].bytes = bytes;
    const said: string[] = [];
    const host = { say: (m: string) => said.push(m), shown: () => true, select: () => {} };
    await insertLate(host, ed, fake, docId, ofPicked(fake, got), async (here) => here ?? { section: 0, para: 0, offset: 0, cell: [] }, new AbortController().signal);
    const pictures = (await fake.docPictures(docId, [0])).pages.flatMap((p) => p.pictures);
    return { fake, said, pictures, names: fake.calls.map((c) => c.name) };
  }

  it.each([9, 30])('%i장도 모두 들어간다: 한 장씩 읽어 올리고 바로 넣는다', async (n) => {
    const { fake, said, pictures, names } = await drop(Array.from({ length: n }, (_, i) => ({ name: `${i}.png`, bytes: png(10 + i) })));
    expect(said).toEqual([]);
    expect(pictures).toHaveLength(n);
    // 가릴 때는 머리만, 전체는 올릴 차례에 한 번씩.
    const reads = fake.calls.filter((c) => c.name === 'picture_read').map((c) => c.args as { index: number; head: number | null });
    expect(reads.filter((r) => r.head === null).map((r) => r.index)).toEqual(Array.from({ length: n }, (_, i) => i));
    const steps = names.filter((x) => ['picture_read', 'pic_put', 'doc_edit'].includes(x));
    expect(steps.slice(steps.indexOf('pic_put') - 1)).toEqual(Array.from({ length: n }, () => ['picture_read', 'pic_put', 'doc_edit']).flat());
    expect(names.filter((x) => x === 'pictures_done')).toHaveLength(1);
  });

  it('WebP와 돌려 찍은 JPEG는 바꿔 올린다', async () => {
    const drawn: { width: number; height: number }[] = [];
    vi.stubGlobal('createImageBitmap', async (_: Blob, o: ImageBitmapOptions) => {
      expect(o.imageOrientation).toBe('from-image');
      return { width: 30, height: 40, close: () => {} };
    });
    const ctx = { drawImage: () => {}, fillRect: () => {}, getImageData: () => ({ data: new Uint8ClampedArray(4 * 256) }) };
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(ctx as never);
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (this: HTMLCanvasElement, done) {
      drawn.push({ width: this.width, height: this.height });
      done(new Blob([png(this.width) as BlobPart]));
    });
    const webp = new Uint8Array([...text('RIFF'), 0, 0, 0, 0, ...text('WEBP')]);
    const { fake, said, pictures } = await drop([{ name: 'a.jpg', bytes: turned }, { name: 'b.webp', bytes: webp }, { name: 'c.png', bytes: png(7) }]);
    expect(pictures).toHaveLength(3);
    expect(drawn).toEqual([{ width: 30, height: 40 }, { width: 30, height: 40 }]);
    expect(said.at(-1)).toBe('사진을 넣었습니다.');
    // 바꾼 것은 다시 읽지 않는다.
    const whole = fake.calls.filter((c) => c.name === 'picture_read' && (c.args as { head: number | null }).head === null);
    expect(whole.map((c) => (c.args as { index: number }).index)).toEqual([0, 1, 2]);
  });

  it('너무 큰 파일은 읽지 않고 거절하며, 묶음은 놓는다', async () => {
    const { fake, said, pictures, names } = await drop([{ name: 'a.png', bytes: png(5) }, { name: 'b.jpg', bytes: turned }], { 1: 20 * 1024 * 1024 + 1 });
    expect(pictures).toHaveLength(1);
    expect(said).toEqual([`그림 1개를 넣었습니다. 1개는 넣지 못했습니다. b.jpg: ${PICTURE_TOO_LARGE_TEXT}`]);
    expect(fake.calls.some((c) => c.name === 'picture_read' && (c.args as { index: number }).index === 1)).toBe(false);
    expect(names).toContain('pictures_done');
  });

  it('쪽을 그릴 수 없게 하는 그림은 그것만 건너뛰고, 자리의 거절이면 거기서 멈춘다', async () => {
    for (const [code, count, calls] of [['PICTURE_UNRENDERABLE', 1, 2], ['PART_LOCKED', 0, 1]] as const) {
      const fake = new FakeBackend({ clock: () => 0 });
      const { docId } = fake.addEditable('a.hwp', ['가나다']);
      const rejected: string[] = [];
      const ed = new EditorSession(fake, docId, () => {}, undefined, (e) => rejected.push(e.code));
      fake.pickedFiles = [{ name: 'a.png', bytes: png(5) }, { name: 'b.png', bytes: png(6) }];
      const got = ofPicked(fake, await fake.picturesFromDrop(1));
      fake.failNextPicture(code);
      const said: string[] = [];
      const host = { say: (m: string) => said.push(m), shown: () => true, select: () => {} };
      await insertLate(host, ed, fake, docId, got, async (here) => here ?? { section: 0, para: 0, offset: 0, cell: [] }, new AbortController().signal);
      expect((await fake.docPictures(docId, [0])).pages.flatMap((p) => p.pictures)).toHaveLength(count);
      expect(fake.calls.filter((c) => c.name === 'pic_put')).toHaveLength(calls);
      expect(rejected).toEqual(count ? [] : ['PART_LOCKED']);
      expect(said).toEqual(count ? ['그림 1개를 넣었습니다. 1개는 넣지 못했습니다. a.png: 이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다.'] : []);
    }
  });

  it('고른 뒤 옮겨진 파일은 까닭을 말한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가나다']);
    const ed = new EditorSession(fake, docId, () => {});
    const said: string[] = [];
    const host = { say: (m: string) => said.push(m), shown: () => true, select: () => {} };
    const gone = ofPicked(fake, { pick: 3, files: [{ name: 'a.png', bytes: 0 }] });
    await insertLate(host, ed, fake, docId, gone, async () => ({ section: 0, para: 0, offset: 0, cell: [] }), new AbortController().signal);
    expect(said).toEqual(['파일을 찾을 수 없습니다. 옮겨졌거나 지워졌을 수 있습니다.']);
    expect(fake.calls.at(-1)).toEqual({ name: 'pictures_done', args: { pick: 3 } });
  });
});
