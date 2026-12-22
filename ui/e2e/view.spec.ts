// 쪽 보기: 가상화(DOM의 svg 수 상한), 끝까지 스크롤, 확대, 쪽 번호, 작은 창.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { UI_ROOT } from './env';
import { cmd, expect, openDocs, pageGlyph, screenState, tabs, test } from './fixtures';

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

// 보안: 문서가 쪽 그림의 맨 바깥 svg에 style·transform·class를 실어 쪽 칸을 벗어나 화면을 덮으려 해도 칸 안에 갇힌다.
// 개발 서버가 보낸 page_svg 응답의 맨 바깥 태그만 시험 안에서 바꿔 끼운다(제품 코드에 시험 입구를 두지 않는다).
test('hostile root svg style/transform/class cannot escape the page box', async ({ page, theme }) => {
  await page.route('**/cmd/page_svg', async (route) => {
    const res = await route.fetch();
    const body = await res.json();
    body.svg = body.svg.replace(
      /^<svg /,
      '<svg style="position:fixed;inset:0;z-index:2147483647;width:100vw;height:100vh;background:red" transform="scale(40)" class="screen" ',
    );
    await route.fulfill({ response: res, json: body });
  });
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  const slot = page.locator('.scroller .slot[data-page="0"]');
  await expect(slot.locator('svg text').first()).toBeAttached();
  const svg = slot.locator('svg').first();
  for (const a of ['style', 'transform', 'class']) {
    const v = await svg.getAttribute(a);
    // style은 쪽 칸이 스스로 정한 display:block만 남는다.
    expect(v, a).toBe(a === 'style' ? 'display:block' : null);
  }
  const r = await page.evaluate(() => {
    const s = document.querySelector('.scroller .slot[data-page="0"]')!;
    const sheet = s.querySelector('.sheet')!.getBoundingClientRect();
    const sv = s.querySelector('svg')!.getBoundingClientRect();
    const fixed = [...document.querySelectorAll('.scroller svg')].filter((n) => getComputedStyle(n).position === 'fixed').length;
    // 쪽 칸 오른쪽 바깥(종이 옆 어두운 무대)에서 집히는 것이 쪽 그림이 아니어야 한다.
    const hit = document.elementFromPoint(Math.min(window.innerWidth - 2, sheet.right + 30), sheet.top + 100);
    return { sheet: sheet.toJSON(), sv: sv.toJSON(), fixed, hitInSvg: !!hit?.closest('svg') };
  });
  expect(r.fixed).toBe(0);
  expect(r.sv.left).toBeGreaterThanOrEqual(r.sheet.left - 0.5);
  expect(r.sv.right).toBeLessThanOrEqual(r.sheet.right + 0.5);
  expect(r.sv.top).toBeGreaterThanOrEqual(r.sheet.top - 0.5);
  expect(r.sv.bottom).toBeLessThanOrEqual(r.sheet.bottom + 0.5);
  expect(r.hitInSvg).toBe(false);
  // 시험이 끝날 때 아직 가는 중인 page_svg 요청이 있으면 route.fetch가 "Test ended"로 실패한다. 길목을 먼저 걷는다.
  await page.unrouteAll({ behavior: 'ignoreErrors' });
});

// 핵심부가 쪽을 그리다 패닉해 문서를 failed로 바꾸면, 화면의 탭도 실패가 되어 열기 실패 카드가 뜬다. 다른 탭은 그대로.
// 패닉은 개발 서버 응답을 시험 안에서 바꿔 끼워 흉내 낸다(문서 하나의 page_svg가 ENGINE_PANIC, 그 뒤 그 문서의 doc_status가 failed).
test('engine panic while drawing a page turns only that tab failed', async ({ page, request, theme }) => {
  const MESSAGE = '이 문서를 처리하다 문제가 생겼습니다. 다른 문서는 영향이 없습니다.';
  let panicDoc = '';
  let panicked = false;
  await page.route('**/cmd/page_svg', async (route) => {
    const req = JSON.parse(route.request().postData() ?? '{}');
    if (!panicDoc || req.docId !== panicDoc) return route.continue();
    panicked = true;
    await route.fulfill({ status: 400, json: { error: { code: 'ENGINE_PANIC', message: MESSAGE } } });
  });
  await page.route('**/cmd/doc_status', async (route) => {
    const req = JSON.parse(route.request().postData() ?? '{}');
    const res = await route.fetch();
    if (!panicked || req.docId !== panicDoc) return route.fulfill({ response: res });
    const body = await res.json();
    body.status = { state: 'failed', error: { code: 'ENGINE_PANIC', message: MESSAGE } };
    await route.fulfill({ response: res, json: body });
  });
  await openDocs(page, theme, ['four-pages.hwpx', 'four-pages.hwp'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  const docs = await cmd<{ docId: string; name: string }[]>(request, 'doc_list');
  panicDoc = docs.find((d) => d.name === 'four-pages.hwp')!.docId;
  // 다른 탭으로 갔다가 돌아오면 쪽 보기가 새로 떠서 page_svg를 다시 부른다.
  await tabs(page).filter({ hasText: 'four-pages.hwpx' }).click();
  await tabs(page).filter({ hasText: /four-pages\.hwp(?!x)/ }).click();
  await expect(screenState(page)).toHaveAttribute('data-state', 'failed');
  await expect(page.getByRole('alert')).toContainText(MESSAGE);
  await expect(page.locator('.scroller')).toHaveCount(0);
  await expect(tabs(page).filter({ hasText: /four-pages\.hwp(?!x)/ })).toContainText('열지 못함');
  // 다른 문서는 그대로 열려 그려진다.
  await tabs(page).filter({ hasText: 'four-pages.hwpx' }).click();
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  await page.unrouteAll({ behavior: 'ignoreErrors' });
});

test('첫 쪽 종이는 한 번 보인 뒤 다시 사라지지 않는다(그림이 도착해도 깜빡이지 않음)', async ({ page, theme }) => {
  // 프레임마다 첫 쪽 종이(.sheet)의 실제 밝기(자신과 조상 opacity의 곱)와 그림 유무를 모은다.
  await page.addInitScript(() => {
    const w = window as unknown as { __paper: { o: number; svg: boolean }[] };
    w.__paper = [];
    const tick = () => {
      const sheet = document.querySelector('.scroller .slot[data-page="0"] .sheet');
      if (sheet) {
        let o = 1;
        for (let el: Element | null = sheet; el && el !== document.body; el = el.parentElement) o *= Number(getComputedStyle(el).opacity);
        w.__paper.push({ o, svg: !!sheet.querySelector('svg') });
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'full' });
  await expect(page.locator('.scroller .slot[data-page="0"] svg').first()).toBeAttached();
  await page.waitForTimeout(1000); // 연출(0.4초 + 여유)이 끝날 때까지
  const seen = await page.evaluate(() => (window as unknown as { __paper: { o: number; svg: boolean }[] }).__paper);
  expect(seen.length).toBeGreaterThan(5);
  expect(seen.some((s) => s.svg), '그림이 붙은 뒤의 표본').toBe(true);
  // 밝기는 올라가기만 한다: 지금까지 본 가장 밝은 값보다 눈에 띄게 어두워지는 표본이 없어야 한다.
  let peak = 0;
  for (const [i, s] of seen.entries()) {
    expect.soft(s.o, `${i}번째 표본: 밝아지던 종이가 다시 흐려짐(앞선 최고 ${peak})`).toBeGreaterThanOrEqual(peak - 0.02);
    peak = Math.max(peak, s.o);
  }
  expect(seen.at(-1)!.o).toBeGreaterThanOrEqual(0.99);
});
