// 앱에서 사진 넣기: Tauri 다리를 흉내 내 화면의 앱 길(파일 고르기 창, 끌어 놓기 알림)을 그대로 지나게 한다.
// 문서 명령은 개발 서버로 보내고, 파일은 화면이 만든 것을 앱이 들고 있는 셈 친다. Rust 쪽은 `src-tauri/src/pictures.rs`의 시험이 본다.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import type { Page } from '@playwright/test';
import { DEV_URL } from './env';
import { cmd, docIdByName, docPictures, expect, glyphBox, notice, openDocs, paperSvg, test, workCopy } from './fixtures';

interface Shim {
  files: { name: string; bytes: Uint8Array }[];
  asked: { name: string; args: Record<string, unknown> }[];
  emit(event: string, payload: unknown): void;
}
declare const app: Shim;

function shim(dev: string) {
  const callbacks = new Map<number, (v: unknown) => void>();
  const listeners: { event: string; handler: number }[] = [];
  const me: Shim = {
    files: [],
    asked: [],
    emit: (event, payload) => listeners.filter((l) => l.event === event).forEach((l) => callbacks.get(l.handler)?.({ event, id: l.handler, payload })),
  };
  const picked = () => ({ pick: 1, files: me.files.map((f) => ({ name: f.name, bytes: f.bytes.length })) });
  const invoke = async (name: string, args: Record<string, unknown> = {}) => {
    if (name === 'cmd') {
      const res = await fetch(`${dev}/cmd/${args.name}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(args.args ?? null) });
      const body = await res.json();
      if (!res.ok) throw body.error;
      if (args.name === 'pic_put' || args.name === 'doc_edit') me.asked.push({ name: String(args.name), args: {} });
      return body;
    }
    me.asked.push({ name, args });
    if (name === 'plugin:event|listen') return void listeners.push(args as { event: string; handler: number });
    if (name === 'picture_dialog' || name === 'pictures_from_drop') return picked();
    if (name === 'picture_read') return me.files[Number(args.index)].bytes.slice(0, (args.head as number | null) ?? undefined).buffer;
    return null;
  };
  let next = 0;
  Object.assign(window, {
    isTauri: true,
    app: me,
    __TAURI_INTERNALS__: {
      invoke,
      transformCallback: (f: (v: unknown) => void) => (callbacks.set(++next, f), next),
      unregisterCallback: (id: number) => callbacks.delete(id),
      metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
  });
}

/** 앱이 들고 있을 파일: 돌려 찍은 JPEG, WebP, 나머지는 크기가 다른 PNG. */
async function hold(page: Page, n: number) {
  await page.evaluate(async (n) => {
    const make = async (type: string, w: number, h: number) => {
      const c = document.createElement('canvas');
      [c.width, c.height] = [w, h];
      const g = c.getContext('2d')!;
      g.fillStyle = `hsl(${(w * 37) % 360} 60% 50%)`;
      g.fillRect(0, 0, w, h);
      return new Uint8Array(await (await new Promise<Blob>((done) => c.toBlob((b) => done(b!), type))).arrayBuffer());
    };
    const exif = [0xff, 0xe1, 0, 34, 0x45, 0x78, 0x69, 0x66, 0, 0, 0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0];
    const jpeg = await make('image/jpeg', 60, 30);
    app.files = [
      { name: '돌린 사진.jpg', bytes: new Uint8Array([...jpeg.subarray(0, 2), ...exif, ...jpeg.subarray(2)]) },
      { name: 'b.webp', bytes: await make('image/webp', 40, 30) },
    ];
    for (let i = 2; i < n; i++) app.files.push({ name: `${i}.png`, bytes: await make('image/png', 30 + i, 30) });
  }, n);
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 앱에서 끌어 놓은 사진 30장이 모두 차례대로, 바로 선 채 들어간다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `app-pics-${ext}-${theme}`);
    await cmd(request, 'doc_open_path', { path });
    await page.addInitScript(shim, DEV_URL);
    await openDocs(page, theme, [], { effects: 'plain' });
    await expect(paperSvg(page).locator('text').first()).toBeAttached();
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
    const id = await docIdByName(request, path.slice(path.lastIndexOf('/') + 1));

    await hold(page, 30);
    const g = await glyphBox(page, '빛');
    await page.evaluate((p) => app.emit('bitgeul://pictures-dropped', p), { dropId: 7, x: g.x + g.w + 1, y: g.y + g.h / 2, count: 30 });
    await expect.poll(async () => (await docPictures(request, id)).length, { timeout: 60_000 }).toBe(30);
    await expect(notice(page)).toContainText('사진을 넣었습니다');
    const all = (await docPictures(request, id)).sort((a, b) => a.at.control - b.at.control);
    // 60×30을 돌리면 세로가 더 길다. PNG는 놓은 차례대로 넓어진다.
    expect(all[0].height).toBeGreaterThan(all[0].width);
    expect(all[1].width).toBeGreaterThan(all[1].height);
    const widths = all.slice(2).map((p) => p.width);
    expect(widths).toEqual(widths.slice().sort((a, b) => a - b));
    expect(new Set(all.map((p) => p.at.para))).toEqual(new Set([0]));

    // 한 장씩: 올린 것은 바로 넣는다. 화면이 받은 것에 경로가 없고, 다 쓴 묶음은 놓는다.
    const asked = await page.evaluate(() => app.asked);
    const steps = asked.filter((a) => a.name === 'pic_put' || a.name === 'doc_edit').map((a) => a.name);
    expect(steps).toEqual(Array.from({ length: 30 }, () => ['pic_put', 'doc_edit']).flat());
    expect(asked.filter((a) => a.name === 'pictures_from_drop').map((a) => a.args)).toEqual([{ dropId: 7 }]);
    await expect.poll(() => page.evaluate(() => app.asked.filter((a) => a.name === 'pictures_done').length)).toBe(1);
    const dir = process.env.BITGEUL_SHOT_DIR;
    if (dir) await page.screenshot({ path: `${dir}/app-pics-${ext}-${theme}.png` });
  });
}

test('앱의 고르기 창(/그림)도 같은 길이다. 열 수 없는 형식은 까닭을 말한다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `app-dialog-${theme}`);
  await cmd(request, 'doc_open_path', { path });
  await page.addInitScript(shim, DEV_URL);
  await openDocs(page, theme, [], { effects: 'plain' });
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  const id = await docIdByName(request, path.slice(path.lastIndexOf('/') + 1));
  const run = async () => {
    await page.getByLabel('입력 막대').fill('/그림');
    await page.keyboard.press('Enter');
  };
  await hold(page, 9);
  await run();
  await expect.poll(async () => (await docPictures(request, id)).length, { timeout: 30_000 }).toBe(9);
  await page.evaluate(() => (app.files = [{ name: 'c.heic', bytes: new TextEncoder().encode('\0\0\0\x18ftypheic-broken') }]));
  await run();
  await expect(notice(page)).toContainText('이 컴퓨터에서 열 수 없는 형식입니다.');
  expect(await docPictures(request, id)).toHaveLength(9);
});
