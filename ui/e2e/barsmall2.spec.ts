// 화면만으로 되는 작은 기능: 대체 글꼴 알림, 서식 복사, 사진 형식, 화면 낭독기.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { clickGlyph, docIdByName, docTablesAll, expect, inspectFile, openForEdit, pagePoint, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';

const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

test('대체 글꼴: 이 컴퓨터에 없는 글꼴을 알약 곁에서 알린다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `fonts-${theme}`));
  const tag = page.getByRole('button', { name: /^대체 글꼴 \d+$/ });
  await expect(tag).toBeVisible();
  await tag.click();
  const list = page.getByRole('region', { name: '대체 글꼴' });
  await expect(list).toContainText('으로 보임');
  await expect(list).toContainText('저장하는 파일의 글꼴 이름은 바뀌지 않습니다.');
  await shot(page, `fonts-${theme}`);
  await page.keyboard.press('Escape');
  await expect(list).toHaveCount(0);
  await expect(tag).toBeFocused();
});

test('서식 복사: Alt+C로 기억하고 고른 곳에 입히며 되돌리기 한 번', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `painter-${theme}`));
  const line = (n: number) => page.locator('.slot[data-page="0"] svg text').nth(n);
  const note = page.locator('p.note');
  const boldCount = () => page.locator('.slot[data-page="0"] svg text[font-weight="bold"]').count();
  // 첫 문단을 굵게 만들고 가운데 정렬.
  await page.keyboard.press('Shift+End');
  await page.keyboard.press('Control+b');
  await page.keyboard.press('Control+Shift+C');
  await expect.poll(boldCount).toBeGreaterThan(0);
  const first = await boldCount();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Alt+c');
  await expect(note).toContainText('서식을 기억했습니다');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  const x = () => line(first).evaluate((el) => Number(el.getAttribute('x') ?? /translate\(([\d.]+)/.exec(el.getAttribute('transform') ?? '')?.[1]));
  const before = await x();
  await page.keyboard.press('Alt+c');
  await expect(note).toContainText('서식을 입혔습니다');
  await expect.poll(boldCount).toBeGreaterThan(first);
  await expect.poll(x).toBeGreaterThan(before + 50);
  await shot(page, `painter-${theme}`);
  await page.keyboard.press('Control+z');
  await expect.poll(boldCount).toBe(first);
  await expect.poll(x).toBe(before);
});

test('서식 복사: 고른 칸마다 입히며 되돌리기 한 번', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'tables.hwpx', `painter-cells-${theme}`);
  await openForEdit(page, theme, path);
  await expect(page.locator('.overlay .caret')).toBeAttached({ timeout: 30_000 });
  const docId = await docIdByName(request, path.slice(path.lastIndexOf('/') + 1));
  const table = async () => (await docTablesAll(request, docId)).tables.find((t) => t.depth === 0)!;
  const t = await table();
  const c = t.cells[0];
  const at = await pagePoint(page, { x: c.x + c.w / 2, y: c.y + c.h / 2 }, t.page);
  await page.mouse.click(at.x, at.y);
  await expect(page.getByRole('toolbar', { name: '표 도구' })).toBeVisible();
  // 첫 칸을 굵게 만들고 그 모양을 기억한다.
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await page.keyboard.press('Control+b');
  const bold = () => page.locator(`.slot[data-page="${t.page}"] svg text[font-weight="bold"]`).count();
  await expect.poll(bold).toBeGreaterThan(0);
  const first = await bold();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Alt+c');
  await expect(page.locator('p.note')).toContainText('서식을 기억했습니다');
  // 끌어서 표 전체를 고른다.
  const last = (await table()).cells.at(-1)!;
  const [a, b] = [await pagePoint(page, { x: c.x + c.w / 2, y: c.y + c.h / 2 }, t.page), await pagePoint(page, { x: last.x + last.w / 2, y: last.y + last.h / 2 }, t.page)];
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move(b.x, b.y, { steps: 6 });
  await page.mouse.up();
  await expect(page.getByTestId('table-cell-sel').first()).toBeVisible();
  await page.keyboard.press('Alt+c');
  await expect(page.locator('p.note')).toContainText('서식을 입혔습니다');
  await expect.poll(bold).toBeGreaterThan(first);
  await shot(page, `painter-cells-${theme}`);
  await page.keyboard.press('Control+z');
  await expect.poll(bold).toBe(first);
});

/** 화면에서 만든 그림 파일을 `/그림`의 숨긴 파일 칸에 넣는다. 오른쪽 절반이 `alpha`만큼 투명하다. */
async function pick(page: Page, type: string, name: string) {
  const b64 = await page.evaluate(async (type) => {
    const c = document.createElement('canvas');
    c.width = 120;
    c.height = 80;
    const g = c.getContext('2d')!;
    g.fillStyle = '#c33';
    g.fillRect(0, 0, 60, 80);
    const blob = await new Promise<Blob>((done) => c.toBlob((b) => done(b!), type));
    let s = '';
    for (const x of new Uint8Array(await blob.arrayBuffer())) s += String.fromCharCode(x);
    return btoa(s);
  }, type);
  let buffer = Buffer.from(b64, 'base64');
  if (type === 'image/jpeg') {
    // EXIF 회전 6(시계로 90도)을 머리에 끼운다.
    const exif = Buffer.from([0xff, 0xe1, 0, 34, 0x45, 0x78, 0x69, 0x66, 0, 0, 0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
    buffer = Buffer.concat([buffer.subarray(0, 2), exif, buffer.subarray(2)]);
  }
  await page.locator('input[type="file"][accept*="image/webp"]').setInputFiles({ name, mimeType: type, buffer });
}

test('사진 형식: WebP와 돌려 찍은 사진이 바로 선 채 들어간다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `photo-${theme}`));
  const images = page.locator('.slot[data-page="0"] svg image');
  await pick(page, 'image/webp', 'a.webp');
  await expect(images).toHaveCount(1);
  await page.keyboard.press('Escape');
  await page.keyboard.press('ArrowDown');
  await pick(page, 'image/jpeg', 'b.jpg');
  await expect(images).toHaveCount(2);
  // 120×80을 돌리면 세로가 더 길다.
  const tall = await images.evaluateAll((els) => els.filter((e) => Number(e.getAttribute('height')) > Number(e.getAttribute('width'))).length);
  expect(tall).toBe(1);
  await shot(page, `photo-${theme}`);
  await page.locator('input[type="file"][accept*="image/webp"]').setInputFiles({ name: 'c.heic', mimeType: 'image/heic', buffer: Buffer.from('\0\0\0\x18ftypheic-broken') });
  await expect(page.locator('p.note')).toContainText('이 컴퓨터에서 열 수 없는 형식입니다.');
});

test('화면 낭독기: 커서를 옮기면 문단과 글자를 싣고 치는 동안에는 말이 없다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `reader-${theme}`));
  const live = page.getByTestId('caret-live');
  await page.keyboard.press('ArrowDown');
  await expect(live).toHaveText('빛글 시험 1-2');
  await page.keyboard.press('ArrowRight');
  await expect(live).toHaveText('글');
  await page.keyboard.press('End');
  await expect(live).toHaveText('문단 끝');
  await page.keyboard.type('abc');
  await expect(page.locator('.slot[data-page="0"] svg')).toContainText('c');
  await expect(live).toHaveText('문단 끝');
});

test('거절된 명령의 까닭은 명령 목록에 가리지 않는다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `refuse-${theme}`));
  const note = page.locator('p.note');
  const list = page.getByTestId('command-list');
  const bar = page.getByLabel('입력 막대');
  await bar.fill('/차례');
  await bar.press('Enter');
  await expect(note).toHaveClass(/\bon\b/);
  await expect(note).toContainText('차례');
  // 친 글이 막대에 남아 목록이 다시 떠 있다: 알림은 그 위에 있다.
  await expect(bar).toHaveValue('/차례');
  await expect(list).toBeVisible();
  const box = (l: typeof note) => l.evaluate((e) => (({ top, bottom }) => ({ top, bottom }))(e.getBoundingClientRect()));
  await expect.poll(async () => (await box(note)).bottom <= (await box(list)).top).toBe(true);
  await shot(page, `refuse-${theme}`);
  // 줄이 많은 목록에서도 화면 안에 있다.
  await bar.fill('/');
  await expect(note).toHaveClass(/\bon\b/);
  await expect.poll(async () => (await box(note)).bottom <= (await box(list)).top).toBe(true);
  expect((await box(note)).top).toBeGreaterThan(0);
  await shot(page, `refuse-all-${theme}`);
  // 목록이 닫히면 제자리로 온다.
  await bar.fill('');
  await expect(list).toHaveCount(0);
  await expect.poll(async () => (await box(note)).bottom > (await page.evaluate(() => innerHeight)) - 130).toBe(true);
});

test('명령이 끝나기 전에 쉬지 않고 친 글은 명령 뒤에 서서 종이에 들어간다', async ({ page, request, theme }) => {
  test.slow();
  const path = await workCopy(request, 'tables.hwpx', `typing-${theme}`);
  await openForEdit(page, theme, path);
  await expect(page.locator('.overlay .caret')).toBeAttached({ timeout: 30_000 });
  const bar = page.getByLabel('입력 막대');
  const all = async () => (await inspectFile(request, path)).paragraphs.join('|');
  // 큰 문서처럼 고침이 늦게 끝난다.
  await page.route('**/cmd/doc_edit', async (r) => {
    await new Promise((f) => setTimeout(f, 700));
    await r.continue();
  });
  const cases = [['/표 아래로', '아래말'], ['/가운데', '가운말'], ['/제목 줄', '제목말'], ['/번호', '번호말'], ['/크기 20', '크기말'], ['/줄아래', '새줄말']] as const;
  for (const [i, [command, word]] of cases.entries()) {
    await clickGlyph(page, '칸');
    await page.keyboard.press('End');
    await bar.click();
    await bar.fill(command);
    const first = page.getByRole('option').first();
    // 목록의 줄을 누르거나 Enter로 낸다.
    if (i % 2 === 0 && (await first.count())) await first.click();
    else await page.keyboard.press('Enter');
    for (const ch of word) {
      await page.keyboard.insertText(ch);
      await page.waitForTimeout(60);
    }
    await expect(bar).toHaveValue('');
    await expect.poll(all, { message: command, timeout: 15_000 }).toContain(word);
  }
  // 하지 못한 명령은 막대에 되돌아온다.
  await page.keyboard.press('Control+Home');
  await bar.click();
  await bar.fill('/크기 9만');
  await page.keyboard.press('Enter');
  await expect(page.locator('p.note')).toHaveClass(/\bon\b/);
  await expect(bar).toHaveValue('/크기 9만');
  await expect(bar).toBeFocused();
  await shot(page, `typing-${theme}`);
});
