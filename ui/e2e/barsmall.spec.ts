// 작은 기능들: 쪽 수 알림, 쪽으로 가기, 기호 넣기, 한컴 표시 문구, 탭의 첫 쪽 그림, 인쇄 카드의 기억.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { editBox, expect, openForEdit, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';

const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' }).or(page.getByRole('combobox', { name: '입력 막대' }));
const command = async (page: Page, text: string) => {
  await bar(page).fill(text);
  await bar(page).press('Enter');
};
const note = (page: Page) => page.locator('p.note');

test('a changed page count is announced once', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `pages-note-${theme}`));
  await command(page, '/쪽나누기');
  await expect(note(page)).toHaveText('4쪽이던 문서가 5쪽이 됐습니다.');
  await shot(page, `pagecount-${theme}`);
});
