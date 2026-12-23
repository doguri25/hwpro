// 겉모습: 시스템 밝기를 따르는 자동 테마, 설정의 "겉모습" 구역, `/테마`·`/효과`, 다시 켜도 남기.
// `BITGEUL_SHOT_DIR`가 있으면 두 테마의 첫 화면·연 문서·설정 섬을 남긴다.
import { expect, openForEdit, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';

const root = (page: Page) => page.locator('html');
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
const command = async (page: Page, text: string) => {
  const bar = page.getByRole('textbox', { name: '입력 막대' }).or(page.getByRole('combobox', { name: '입력 막대' }));
  await bar.fill(text);
  await bar.press('Enter');
};

test('auto theme follows the system and a saved choice survives a reload', async ({ page, request, theme }) => {
  const scheme = theme === 'holo' ? 'light' : 'dark';
  await page.emulateMedia({ colorScheme: scheme });
  await page.goto('/?effects=plain');
  await expect(root(page)).toHaveAttribute('data-theme', theme);
  await shot(page, `welcome-${theme}`);
  await page.emulateMedia({ colorScheme: scheme === 'light' ? 'dark' : 'light' });
  await expect(root(page)).toHaveAttribute('data-theme', theme === 'holo' ? 'aurora' : 'holo');
  await page.emulateMedia({ colorScheme: scheme });

  // 주소 값이 앞선다.
  const other = theme === 'holo' ? 'aurora' : 'holo';
  await openForEdit(page, other, await workCopy(request, 'four-pages.hwpx', `looks-${theme}`));
  await expect(root(page)).toHaveAttribute('data-theme', other);

  await command(page, '/설정');
  const island = page.getByTestId('settings-island');
  await expect(island).toBeVisible();
  const look = page.getByTestId('look-section');
  await look.getByRole('radio', { name: theme === 'holo' ? '홀로그램' : '오로라' }).click();
  await expect(root(page)).toHaveAttribute('data-theme', theme);
  await look.getByRole('radio', { name: '잔잔' }).click();
  await expect(root(page)).toHaveAttribute('data-effects', 'calm');
  await shot(page, `settings-${theme}`);
  await island.press('Escape');
  await shot(page, `doc-${theme}`);

  // 다시 켜면(주소에 값 없이) 고른 것이 남는다.
  await page.emulateMedia({ colorScheme: scheme === 'light' ? 'dark' : 'light' });
  await page.goto('/');
  await expect(root(page)).toHaveAttribute('data-theme', theme);
  await expect(root(page)).toHaveAttribute('data-effects', 'calm');
});

test('the bar switches theme and effects', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `looks-bar-${theme}`));
  const other = theme === 'holo' ? 'aurora' : 'holo';
  await command(page, '/테마');
  await expect(root(page)).toHaveAttribute('data-theme', other);
  await command(page, `/테마 ${theme === 'holo' ? '홀로그램' : '오로라'}`);
  await expect(root(page)).toHaveAttribute('data-theme', theme);
  await command(page, '/효과 전체');
  await expect(root(page)).toHaveAttribute('data-effects', 'full');
  await command(page, '/효과 정지');
  await expect(root(page)).toHaveAttribute('data-effects', 'plain');
  await command(page, '/');
  await shot(page, `bar-list-${theme}`);
});
