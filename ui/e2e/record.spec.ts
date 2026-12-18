// 녹음 패널(첫 바퀴 E3a) 연기 한 장면: 문서 → `/녹음` → 패널이 뜨고 지난 시간이 늘어남 → 멈추기 → "녹음을 저장했습니다".
// 개발 서버는 사인파 원천이라 마이크 없이 된다. 받아 적은 글이 흐르는 것은 여기서 보지 않는다(전사는 따로 붙는다).
// `BITGEUL_SHOT_DIR`가 있으면 패널이 뜬 화면을 남긴다.
import type { Page } from '@playwright/test';
import { expect, openForEdit, test, workCopy } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');

test('record_start_panel_stop', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `rec-${theme}`);
  await openForEdit(page, theme, path);

  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = page.getByRole('region', { name: '녹음' });
  await expect(panel).toBeVisible();
  await expect(panel.getByTestId('rec-consent')).toHaveText('녹음은 이 컴퓨터에만 저장됩니다. 소리는 밖으로 보내지 않습니다.');
  await expect(page.getByTestId('rec-chip')).toContainText('녹음 중');
  // 지난 시간이 늘어난다(1초마다 받는다).
  await expect(panel.getByTestId('rec-clock')).not.toHaveText('00:00');
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/rec-panel-${theme}.png` });

  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toContainText('녹음을 저장했습니다');
  await expect(page.getByTestId('rec-chip')).toHaveCount(0);
  await panel.getByRole('button', { name: /닫기/ }).click();
  await expect(panel).toBeHidden();
});
