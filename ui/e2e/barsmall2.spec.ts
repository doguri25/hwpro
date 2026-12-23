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
