// 자동 업데이트 화면: `/업데이트` → `지금 확인` → 알약 → 누르기. 개발 서버의 가짜(`BITGEUL_UPDATE_FAKE=1`)를 쓴다.
// 브라우저에는 다시 켜기가 없으므로 설치 명령까지 보고, 알약이 남는 것을 확인한다.
import { cmd, expect, openForEdit, test, workCopy } from './fixtures';

// 가짜의 상태는 개발 서버에 남는다. 장면마다 처음으로 되돌린다(시험 손잡이, 앱에는 없다).
test.beforeEach(async ({ request }) => void (await cmd(request, 'test_update_fake')));
test.afterEach(async ({ request }) => void (await cmd(request, 'test_update_fake')));

test('update_pill_after_manual_check', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'edit-table.hwpx', `update-${theme}`));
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

// 가짜의 "바뀌었습니다"는 따로 켠다(다른 장면에는 뜨지 않는다).
test('update_arrived_pill_opens_notes', async ({ page, request, theme }) => {
  await cmd(request, 'test_update_fake', { arrived: true });
  await openForEdit(page, theme, await workCopy(request, 'edit-table.hwpx', `arrived-${theme}`));
  const pill = page.getByTestId('update-pill');
  await expect(pill).toContainText(/(로|으로) 바뀌었습니다 · 바뀐 것 보기/);
  await expect(page.getByTestId('update-live')).toContainText('바뀌었습니다');
  if (process.env.SHOT_DIR) await page.screenshot({ path: `${process.env.SHOT_DIR}/arrived-pill-${theme}.png` });
  await pill.getByRole('button', { name: '바뀌었습니다' }).click();
  const section = page.getByTestId('update-section');
  await expect(section).toBeFocused();
  await expect(section).toContainText('이번 판에서 바뀐 것');
  await expect(section.getByTestId('update-notes').locator('li').first()).toBeVisible();
  await expect(pill).toHaveCount(0);
  if (process.env.SHOT_DIR) await page.screenshot({ path: `${process.env.SHOT_DIR}/arrived-section-${theme}.png` });
});

// 가짜의 "깔 수 없는 자리"도 따로 켠다. 옮기는 명령까지 보고, 설정 구역의 단추와 두 알약의 차례를 확인한다.
test('update_misplaced_pill_and_section', async ({ page, request, theme }) => {
  await cmd(request, 'test_update_fake', { misplaced: true, arrived: true });
  await openForEdit(page, theme, await workCopy(request, 'edit-table.hwpx', `misplaced-${theme}`));
  const pill = page.getByTestId('update-pill');
  const label = '응용 프로그램으로 옮기고 다시 켜기';
  await expect(pill).toHaveCount(1);
  await expect(pill).toContainText(label);
  await expect(page.getByTestId('update-live')).toHaveText(label);
  if (process.env.SHOT_DIR) await page.screenshot({ path: `${process.env.SHOT_DIR}/misplaced-pill-${theme}.png` });
  let moved = page.waitForResponse((r) => r.url().endsWith('/cmd/update_relocate') && r.ok());
  await pill.getByRole('button', { name: label }).click();
  await moved;
  await pill.getByRole('button', { name: '옮기기 알림 숨기기' }).click();
  await expect(pill).toHaveCount(0);

  await page.getByLabel('입력 막대').fill('/업데이트');
  await page.keyboard.press('Enter');
  const section = page.getByTestId('update-section');
  await expect(section).toContainText('지금 자리에서는 새 버전을 깔 수 없습니다.');
  if (process.env.SHOT_DIR) await page.screenshot({ path: `${process.env.SHOT_DIR}/misplaced-section-${theme}.png` });
  moved = page.waitForResponse((r) => r.url().endsWith('/cmd/update_relocate') && r.ok());
  await section.getByRole('button', { name: label }).click();
  await moved;
});
