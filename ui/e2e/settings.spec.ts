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

// 유리 테두리(`.glass::before`)는 상자 안쪽에 그려진다. 그 상자가 스스로 굴러가면 테두리도 함께 올라가 내용을 가로지른다.
// 그래서 굴러가는 것은 늘 유리 안의 다른 상자여야 한다.
test('glass edges stay put while the content scrolls', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `glass-${theme}`));
  const bar = page.getByLabel('입력 막대');
  const dir = process.env.SHOT_DIR;
  /** 스스로 굴러가는 유리 상자의 수, 그리고 유리 안에서 굴러간 것 가운데 가장 많이 굴러간 만큼. */
  const glass = () =>
    page.evaluate(() => {
      const rolls = (el: Element) => /auto|scroll/.test(getComputedStyle(el).overflowY);
      const inside = [...document.querySelectorAll('.glass *')].filter(rolls);
      return { rolling: [...document.querySelectorAll('.glass')].filter(rolls).length, moved: Math.max(0, ...inside.map((el) => el.scrollTop)) };
    });

  await bar.fill('/');
  await expect(page.getByTestId('command-list')).toBeVisible();
  await page.keyboard.press('End');
  if (dir) await page.screenshot({ path: `${dir}/command-list-scrolled-${theme}.png` });
  let now = await glass();
  expect(now.rolling).toBe(0);
  expect(now.moved).toBeGreaterThan(0);
  await page.keyboard.press('Escape');

  await bar.fill('/설정');
  await page.keyboard.press('Enter');
  const island = page.getByTestId('settings-island');
  await expect(island).toBeFocused();
  // 섬에 초점이 있으면 글쇠로 굴러간다.
  await page.keyboard.press('PageDown');
  await expect.poll(async () => (await glass()).moved).toBeGreaterThan(100);
  if (dir) await page.screenshot({ path: `${dir}/settings-scrolled-${theme}.png` });
  now = await glass();
  expect(now.rolling).toBe(0);
});
