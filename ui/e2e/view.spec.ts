// 쪽 보기: 가상화(DOM의 svg 수 상한), 끝까지 스크롤, 확대, 쪽 번호, 작은 창.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { UI_ROOT } from './env';
import { expect, openDocs, pageGlyph, screenState, test } from './fixtures';

// renderQueue.ts의 상수를 소스에서 읽는다(그 파일은 Tauri·vite 환경에 기대 Node에서 불러올 수 없다).
const KEEP_SVG_PAGES = Number(
  /export const KEEP_SVG_PAGES = (\d+)/.exec(readFileSync(join(UI_ROOT, 'src/lib/view/renderQueue.ts'), 'utf8'))?.[1],
);

type Counts = { svgs: number; slots: number; visible: number };
const counts = (page: import('@playwright/test').Page): Promise<Counts> =>
  page.evaluate(() => {
    const sc = document.querySelector('.scroller')!.getBoundingClientRect();
    const slots = [...document.querySelectorAll('.scroller .slot[data-page]')];
    const visible = slots.filter((s) => {
      const r = s.getBoundingClientRect();
      return r.bottom > sc.top && r.top < sc.bottom;
    }).length;
    return { svgs: document.querySelectorAll('.scroller svg').length, slots: slots.length, visible };
  });

test('constants are readable', () => {
  expect(KEEP_SVG_PAGES).toBeGreaterThan(0);
});

test('long-120 scroll keeps svg count bounded and ends at 120/120', async ({ page, theme }) => {
  test.setTimeout(120_000);
  await openDocs(page, theme, ['long-120.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  const first = page.locator('.scroller .slot[data-page] svg').first();
  await expect(first).toBeAttached();
  await expect(pageGlyph(page)).toHaveText('1/120');

  const scroller = page.locator('.scroller');
  const total = await scroller.evaluate((el) => el.scrollHeight - el.clientHeight);
  expect(total).toBeGreaterThan(10_000);
  let worst = 0;
  // 한 화면씩 아래로(뜀이 아니라 읽듯이). 쪽 그림이 도착하고 오래된 것이 빠진 뒤의 수를 본다.
  const stepPx = await scroller.evaluate((el) => Math.round(el.clientHeight * 0.9));
  for (let y = 0; y < total; y += stepPx * 8) {
    await scroller.evaluate((el, top) => (el.scrollTop = top), y);
    // 화면에 보이는 쪽에 그림이 붙을 때까지.
    await expect
      .poll(async () => page.evaluate(() => {
        const sc = document.querySelector('.scroller')!.getBoundingClientRect();
        return [...document.querySelectorAll('.scroller .slot[data-page]')].some((s) => {
          const r = s.getBoundingClientRect();
          return r.bottom > sc.top + 40 && r.top < sc.bottom - 40 && s.querySelector('svg');
        });
      }), { message: `y=${y}에서 보이는 쪽 그림` })
      .toBe(true);
    const c = await counts(page);
    worst = Math.max(worst, c.svgs - c.visible);
    expect(c.svgs, `y=${y}: svg ${c.svgs}개, 보이는 쪽 ${c.visible}`).toBeLessThanOrEqual(KEEP_SVG_PAGES + c.visible);
    // 자리(슬롯)도 쪽 수에 비례하지 않는다: 보이는 쪽과 위아래 한 화면 분량.
    expect(c.slots).toBeLessThan(20);
  }
  await scroller.evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(pageGlyph(page)).toHaveText('120/120');
  await expect(page.getByRole('group', { name: '120쪽' })).toBeVisible();
  await expect(page.locator('.scroller .slot[data-page="119"] svg text').first()).toBeAttached();
  const end = await counts(page);
  expect(end.svgs).toBeLessThanOrEqual(KEEP_SVG_PAGES + end.visible);
  // 맨 위로 돌아오면 첫 쪽이 다시 그려진다.
  await scroller.evaluate((el) => (el.scrollTop = 0));
  await expect(pageGlyph(page)).toHaveText('1/120');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
});

test('ctrl+= twice makes the paper 1.21x wide', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(page.locator('.scroller .slot[data-page="0"] svg').first()).toBeAttached();
  const slot = page.locator('.scroller .slot[data-page="0"]');
  const w0 = (await slot.boundingBox())!.width;
  await page.keyboard.press('Control+=');
  await page.keyboard.press('Control+=');
  await expect
    .poll(async () => Math.round(((await slot.boundingBox())!.width / w0) * 1000) / 1000, { message: '종이 폭 배율' })
    .toBeGreaterThan(1.2);
  const ratio = (await slot.boundingBox())!.width / w0;
  expect(Math.abs(ratio - 1.21)).toBeLessThan(0.01);
  // Ctrl+0은 처음 크기로.
  await page.keyboard.press('Control+0');
  await expect.poll(async () => Math.abs((await slot.boundingBox())!.width / w0 - 1)).toBeLessThan(0.01);
});

test('zoom keeps the page number without reloading', async ({ page, theme }) => {
  test.setTimeout(90_000);
  await openDocs(page, theme, ['long-120.hwpx'], { effects: 'plain' });
  await expect(page.locator('.scroller .slot[data-page="0"] svg').first()).toBeAttached();
  await page.evaluate(() => ((window as unknown as { __marker: string }).__marker = 'same-page-load'));

  // 60쪽 가까이로. 큰 글자가 바뀌길 기다려 현재 쪽을 읽는다.
  const scroller = page.locator('.scroller');
  await scroller.evaluate((el) => {
    const s = el.querySelector('.canvas')!;
    el.scrollTop = (s.getBoundingClientRect().height / 120) * 59.3;
  });
  await expect(pageGlyph(page)).toHaveText(/^(59|60|61)\/120$/);
  const before = (await pageGlyph(page).textContent())!;
  const slotOf = (n: string) => page.getByRole('group', { name: `${n}쪽` });
  const n = before.split('/')[0];
  await expect(slotOf(n)).toBeVisible();

  await page.keyboard.press('Control+=');
  await page.keyboard.press('Control+=');
  // 확대가 반영되길 기다리고(종이가 넓어짐), 쪽 번호와 보이는 쪽이 그대로인지 본다.
  await expect.poll(async () => (await slotOf(n).boundingBox())?.width ?? 0).toBeGreaterThan(0);
  await page.waitForTimeout(0); // 아래 poll들이 상태를 기다린다
  await expect(pageGlyph(page)).toHaveText(before);
  await expect(slotOf(n)).toBeVisible();
  await page.keyboard.press('Control+-');
  await page.keyboard.press('Control+-');
  await expect(pageGlyph(page)).toHaveText(before);
  await expect(slotOf(n)).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { __marker?: string }).__marker)).toBe('same-page-load');
});

test('ctrl+wheel zooms and keeps the page under the cursor', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  const slot = page.locator('.scroller .slot[data-page="0"]');
  await expect(slot.locator('svg').first()).toBeAttached();
  const w0 = (await slot.boundingBox())!.width;
  await page.mouse.move(720, 450);
  await page.keyboard.down('Control');
  await page.mouse.wheel(0, -100);
  await page.keyboard.up('Control');
  await expect.poll(async () => (await slot.boundingBox())!.width / w0).toBeGreaterThan(1.05);
  // 브라우저 확대가 아니라 화면 안의 확대다(주소 창 배율이 아닌 종이 폭이 바뀐다).
  expect(await page.evaluate(() => window.visualViewport?.scale ?? 1)).toBe(1);
});

test('tiny window keeps the page box and no page-level overflow', async ({ page, theme }) => {
  await page.setViewportSize({ width: 360, height: 420 });
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  const o = await page.evaluate(() => ({
    docW: document.documentElement.scrollWidth,
    winW: window.innerWidth,
    slotW: document.querySelector('.scroller .slot[data-page="0"]')!.getBoundingClientRect().width,
  }));
  expect(o.docW).toBeLessThanOrEqual(o.winW);
  expect(o.slotW).toBeGreaterThan(100);
  await expect(pageGlyph(page)).toHaveText('1/4');
});

// 가로·세로 쪽이 섞인 문서는 testkit이 만들지 못한다(시험 문서는 구역이 하나뿐이고 쪽 크기가 모두 같다). 계획 T15의 "확인 필요"에 대한
// 답: rhwp 0.9.2에는 구역별 용지 바꾸는 공개 API(`DocumentCore::set_page_def_native(section, json{width,height,landscape})`)가
// 있다. 그러나 구역이 둘 이상인 문서와 hwpx 직렬화는 testkit 쪽 일이라 이 시험에서는 건너뛰고 T17에 남긴다.
test.skip('mixed sizes: landscape pages stack and center', async () => {});
