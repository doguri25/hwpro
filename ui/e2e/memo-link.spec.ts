// 받은 문서의 메모(`/메모`)와 링크 열기(Ctrl을 누른 채 누르기).
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { expect, glyphBox, notice, openForEdit, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { FIXTURE_DIR } from './env';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const caret = (page: Page) => page.locator('.overlay .caret');
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

test('메모: 열 때 알리고 /메모로 보며 그 자리로 간다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'memo-link.hwpx', `memo-${theme}`));
  await expect(notice(page)).toContainText('메모 2개가 있습니다');
  await bar(page).fill('/메모');
  await page.keyboard.press('Enter');
  const card = page.getByRole('region', { name: '메모 2개' });
  await expect(card).toBeVisible();
  await expect(card).toContainText('홍길동');
  await expect(card).toContainText('첫 메모');
  await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
  await shot(page, `memo-${theme}`);
  await page.keyboard.press('ArrowDown');
  await expect(card.getByRole('option', { selected: true })).toContainText('칸 메모');
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  // 커서가 그 칸에 있다: 친 글이 칸에 들어간다.
  await page.keyboard.type('새');
  await expect(page.getByRole('toolbar', { name: '표 도구' })).toBeVisible();
});

test('링크: Ctrl을 누른 채 누르면 주소를 보이고 묻는다. 파일 주소는 열지 않는다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'memo-link.hwpx', `link-${theme}`));
  // 여는 일은 브라우저 대신 기록만 한다.
  await page.evaluate(() => {
    const w = window as unknown as { opened: string[]; open: (url: string) => null };
    w.opened = [];
    w.open = (url) => (w.opened.push(url), null);
  });
  const opened = () => page.evaluate(() => (window as unknown as { opened: string[] }).opened);
  const card = page.getByTestId('link-card').getByRole('region');
  const press = async (ch: string, key?: 'Control') => {
    const b = await glyphBox(page, ch);
    if (key) await page.keyboard.down(key);
    await page.mouse.click(b.x + b.w / 2, b.y + b.h / 2);
    if (key) await page.keyboard.up(key);
  };
  await press('웹');
  await expect(caret(page)).toBeAttached();
  await expect(card).toHaveCount(0);
  await press('웹', 'Control');
  await expect(card.locator('dd')).toHaveText(['example.com', 'https://example.com/길?a=1']);
  await expect(card).toContainText('브라우저로 열까요?');
  await shot(page, `link-${theme}`);
  expect(await opened()).toEqual([]);
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  expect(await opened()).toEqual(['https://example.com/%EA%B8%B8?a=1']);
  await press('파', 'Control');
  await expect(card).toContainText('file:///home/a.hwp');
  await expect(card.getByRole('button', { name: /열기/ })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(card).toHaveCount(0);
  await press('마', 'Control');
  await expect(card).toHaveCount(0);
  expect(await opened()).toHaveLength(1);
});

// 받은 문서가 긴 주소로 진짜 가는 곳을 창 밖으로 밀어내지 못한다.
test('링크: 주소가 아주 길어도 가는 곳과 단추가 늘 창 안에 보인다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', `link-long-${theme}`);
  const host = `${'www.example.go.kr.'.repeat(4)}evil.example.com`;
  writeFileSync(join(FIXTURE_DIR, path), `[웹](https://${host}/${'a'.repeat(3000)}https://www.example.go.kr/) 글\n`);
  await openForEdit(page, theme, path);
  const card = page.getByTestId('link-card').getByRole('region');
  for (const size of [{ width: 960, height: 640 }, { width: 1100, height: 700 }, { width: 1440, height: 900 }, { width: 1240, height: 640 }]) {
    await page.setViewportSize(size);
    const b = await glyphBox(page, '웹');
    await page.keyboard.down('Control');
    await page.mouse.click(b.x + b.w / 2, b.y + b.h / 2);
    await page.keyboard.up('Control');
    await expect(card).toBeVisible();
    for (const part of [card, card.locator('dd').first(), card.locator('dd').last(), card.getByRole('button', { name: /열기/ }), card.getByRole('button', { name: /닫기/ })]) {
      const r = (await part.boundingBox())!;
      expect(r.y, JSON.stringify(size)).toBeGreaterThanOrEqual(0);
      expect(r.y + r.height, JSON.stringify(size)).toBeLessThanOrEqual(size.height);
    }
    await expect(card.locator('dd').first()).toHaveText(host);
    // 가는 곳은 잘리지 않고, 주소 칸은 처음부터 보인다.
    const [cut, top, more] = await card.evaluate((el) => {
      const [h, a] = [...el.querySelectorAll('dd')];
      return [h.scrollHeight - h.clientHeight, a.scrollTop, a.scrollHeight - a.clientHeight];
    });
    expect([cut <= 1, top, more > 0]).toEqual([true, 0, true]);
    await shot(page, `link-long-${size.width}-${theme}`);
    await page.keyboard.press('Escape');
    await expect(card).toHaveCount(0);
  }
});
