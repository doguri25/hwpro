// 문단 안 줄 나눔(Shift+Enter).
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { FIXTURE_DIR } from './env';
import { clickGlyph, expect, glyphBox, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';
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

test('마크다운에서도 줄만 나눈다: 파일에는 그 줄에 굳은 줄바꿈 하나만 늘고, 되돌리면 받은 바이트다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', `break-md-${theme}`);
  const text = () => readFileSync(join(FIXTURE_DIR, path), 'utf8');
  const orig = text();
  await openForEdit(page, theme, path);
  const glyph = await glyphBox(page, '달');
  await clickGlyph(page, '달', { side: 'before' });
  // 커서가 누른 자리에 온 뒤에 잰다(연 직후에는 문서의 처음에 있다).
  await expect.poll(async () => Math.abs((await at(page)).x - glyph.x) < 3 && (await at(page)).y > glyph.y - glyph.h).toBe(true);
  const from = await at(page);
  await page.keyboard.press('Shift+Enter');
  await expect.poll(async () => (await at(page)).y).toBeGreaterThan(from.y + 5);
  await expect.poll(async () => (await at(page)).x).toBeLessThan(from.x);
  await expect(notice(page)).not.toContainText('나눌 수 없습니다');
  // 굳은 줄바꿈을 쓰지 않던 문서에는 역빗금 꼴로 적는다. 빈 줄이 생기지 않으므로 문단은 그대로 하나다.
  await expect.poll(text, { message: '저장된 원문' }).toBe(orig.replace('이번 달 독서', '이번 \\\n달 독서'));
  await page.keyboard.press('Control+z');
  await expect.poll(text, { message: '되돌린 원문' }).toBe(orig);
});
