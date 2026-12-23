// 화면만으로 되는 작은 기능: 대체 글꼴 알림, 서식 복사, 사진 형식, 화면 낭독기.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { expect, openForEdit, test, workCopy } from './fixtures';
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
