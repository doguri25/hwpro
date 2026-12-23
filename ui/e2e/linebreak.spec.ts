// 문단 안 줄 나눔(Shift+Enter).
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { cmd, docIdByName, expect, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';

const caret = (page: Page) => page.locator('.overlay .caret');
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
const at = async (page: Page) => (await caret(page).boundingBox())!;

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: Shift+Enter는 문단을 나누지 않고 줄만 나눈다. 저장되고 따로 되돌아간다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `letter.${ext}`, `break-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    const before = (await inspectFile(request, path)).paragraphs;
    await page.keyboard.press('Control+End');
    await expect(caret(page)).toBeAttached();
    const from = await at(page);
    await page.keyboard.type('앞');
    await page.keyboard.press('Shift+Enter');
    await expect.poll(async () => (await at(page)).y).toBeGreaterThan(from.y + 5);
    // 커서는 다음 줄 머리에 선다.
    expect((await at(page)).x).toBeLessThan(from.x);
    await page.keyboard.type('뒤');
    const want = [...before.slice(0, -1), `${before.at(-1)}앞\n뒤`];
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(want);
    if (ext === 'hwpx') await shot(page, `break-${theme}`);
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs.at(-1)).toBe(`${before.at(-1)}앞`);
    // 줄 머리에서 Backspace는 줄 나눔만 지운다.
    await page.keyboard.press('Shift+Enter');
    await page.keyboard.press('Backspace');
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(before);
  });
}

test('마크다운에서는 줄 나눔이 안 된다고 말하고 문단을 나누지 않는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', `break-md-${theme}`);
  await openForEdit(page, theme, path);
  const id = await docIdByName(request, path.slice(path.lastIndexOf('/') + 1));
  const rev = async () => (await cmd<{ revision: number }>(request, 'doc_find', { docId: id, query: '가' })).revision;
  const was = await rev();
  await page.keyboard.press('Shift+Enter');
  await expect(notice(page)).toContainText('줄만 나눌 수 없습니다');
  expect(await rev()).toBe(was);
});
