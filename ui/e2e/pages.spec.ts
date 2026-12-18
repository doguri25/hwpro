// 여러 쪽 보기: 확대를 줄이면 한 쪽 → 두 쪽 → 모두 보기로 저절로 바뀌고, 모두 보기에서 쪽을 누르면 그 쪽의 한 쪽 보기로 돌아온다.
import { expect, openDocs, pageGlyph, screenState, test } from './fixtures';

test('view_zoom_out_to_grid_click_back', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  const scroller = page.locator('.scroller');
  const slot = (n: number) => page.locator(`.scroller .slot[data-page="${n}"]`);
  await expect(slot(0).locator('svg').first()).toBeAttached();
  await expect(scroller).toHaveAttribute('data-view-mode', 'single');
  const w0 = (await slot(0).boundingBox())!.width;

  // 확대를 줄인다(Ctrl+-). 먼저 두 쪽 보기: 0쪽과 1쪽이 같은 줄에 나란히 놓인다.
  const seen = new Set<string>();
  for (let i = 0; i < 30; i++) {
    await page.keyboard.press('Control+-');
    seen.add((await scroller.getAttribute('data-view-mode')) ?? '');
    if ((await scroller.getAttribute('data-view-mode')) === 'grid') break;
  }
  await expect(scroller).toHaveAttribute('data-view-mode', 'grid');
  expect(seen.has('double'), '모두 보기 앞에 두 쪽 보기를 거친다').toBe(true);

  // 모두 보기: 네 쪽이 모두 놓이고 쪽 수는 그대로, 종이는 처음보다 훨씬 작다.
  await expect(slot(3)).toBeVisible();
  const b = await Promise.all([0, 1, 2, 3].map(async (n) => (await slot(n).boundingBox())!));
  expect(b[0].width).toBeLessThan(w0 / 3);
  expect(Math.abs(b[0].y - b[1].y)).toBeLessThan(1); // 격자: 첫 줄에 여러 쪽
  expect(b[1].x).toBeGreaterThan(b[0].x + b[0].width - 1);
  await expect(pageGlyph(page)).toHaveText(/\/4$/);

  // 모두 보기에서는 글을 입력하지 못한다(편집 입력칸이 없다).
  await expect(page.getByRole('textbox', { name: '문서 편집' })).toHaveCount(0);

  // 쪽을 누르면 그 쪽이 한 쪽 보기로 돌아온다(3쪽).
  await slot(2).click({ position: { x: 20, y: 20 } });
  await expect(scroller).toHaveAttribute('data-view-mode', 'single');
  await expect(slot(2)).toBeVisible();
  const back = (await slot(2).boundingBox())!;
  expect(back.width).toBeGreaterThan(w0 * 0.8);
  const sc = (await scroller.boundingBox())!;
  const mid = back.y + back.height / 2;
  // 화면 가운데 근처(쪽이 화면보다 크면 위쪽이 화면에 든다).
  expect(back.y < sc.y + sc.height && back.y + back.height > sc.y).toBe(true);
  if (back.height < sc.height) expect(Math.abs(mid - (sc.y + sc.height / 2))).toBeLessThan(sc.height * 0.2);
  await expect(pageGlyph(page)).toHaveText('3/4');
  await expect(page.getByRole('textbox', { name: '문서 편집' })).toHaveCount(1);
});
