// 설정 섬: `/설정`으로 열고, 꾸러미와 허가서 글을 펼쳤다 접고, Esc로 닫는다(두 번째 바퀴 L1).
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { expect, foreignRequests, openForEdit, test, workCopy } from './fixtures';

test('settings island shows the licence notices and folds them back', async ({ page, request, theme, guard }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `settings-${theme}`));
  const bar = page.getByRole('textbox', { name: '입력 막대' });
  await bar.fill('/설정');
  await page.keyboard.press('Enter');
  const island = page.getByTestId('settings-island');
  await expect(island).toBeVisible();

  const text = page.getByTestId('licenses-text');
  const toggle = page.getByTestId('licenses-toggle');
  await expect(text).toHaveCount(0);
  await toggle.click();
  await expect(text).toBeFocused();
  // 앱이 싣는 바로 그 글이다: 엔진, 글꼴, 음성 모델이 모두 들어 있다.
  for (const needle of ['rhwp 0.9.2', 'SIL OPEN FONT LICENSE', 'whisper.cpp']) await expect(text).toContainText(needle);
  await toggle.scrollIntoViewIfNeeded();
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/settings-licenses-${theme}.png` });

  // Esc는 글만 접고, 한 번 더 누르면 섬이 닫힌다.
  await text.press('Escape');
  await expect(text).toHaveCount(0);
  await expect(island).toBeVisible();
  await expect(toggle).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(island).toHaveCount(0);
  expect(foreignRequests(guard.requests())).toEqual([]);
});
