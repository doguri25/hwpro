// 자동 업데이트 화면: `/업데이트` → `지금 확인` → 알약 → 누르기. 개발 서버의 가짜(`BITGEUL_UPDATE_FAKE=1`)를 쓴다.
// 브라우저에는 다시 켜기가 없으므로 설치 명령까지 보고, 알약이 남는 것을 확인한다.
import { expect, openForEdit, test, workCopy } from './fixtures';

test('update_pill_after_manual_check', async ({ page, request, theme }) => {
  const doc = await workCopy(request, `update-${theme}.hwpx`);
  await openForEdit(page, doc, theme);
  await page.getByLabel('입력 막대').fill('/업데이트');
  await page.keyboard.press('Enter');
  const section = page.getByTestId('update-section');
  await expect(section).toBeVisible();
  await section.getByRole('button', { name: '지금 확인' }).click();
  const pill = page.getByTestId('update-pill');
  await expect(pill).toContainText('새 버전 준비됨 · 다시 켜기');
  const installed = page.waitForResponse((r) => r.url().endsWith('/cmd/update_install') && r.ok());
  await pill.getByRole('button', { name: '새 버전 준비됨' }).click();
  await installed;
  await expect(pill).toBeVisible();
});
