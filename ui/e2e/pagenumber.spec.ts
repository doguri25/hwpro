// 쪽 번호(N2): 종이 아래 여백을 누르거나 `/쪽번호`로 판을 열어 넣고·바꾸고·없애기, 글쇠만으로 고르기, 되돌리기, 막는 형식.
// 장면마다 시험 문서의 사본을 열고, 저장된 파일을 다시 열어 종이에 번호가 있는지 본다. hwp·hwpx 둘 다.
import type { APIRequestContext, Page } from '@playwright/test';
import {
  clickGlyph,
  editBox,
  expect,
  inspectFile,
  openDocs,
  openForEdit,
  pageGlyph,
  paperText,
  pillState,
  screenState,
  test,
  workCopy,
  SAVED_PILL,
} from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const list = (page: Page) => page.getByRole('listbox');
const tool = (page: Page) => page.getByRole('toolbar', { name: '쪽 번호' });
const cell = (page: Page, name: string) => tool(page).getByRole('button', { name, exact: true });
const sha = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).sha256;

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

/** `index`쪽 종이의 아래 여백(가로 `ratio` 자리)이 보이게 내린 뒤 누른다. */
async function clickFooter(page: Page, index: number, ratio = 0.5): Promise<void> {
  const slot = page.locator(`.scroller .slot[data-page="${index}"]`);
  // 멀리 있는 쪽은 가까이 가야 생긴다: 쪽 높이로 어림해 내린 뒤 맞춘다.
  await page.locator('.scroller').evaluate((el, i) => {
    const s = el.querySelector('.slot')!.getBoundingClientRect();
    if (!el.querySelector(`.slot[data-page="${i}"]`)) el.scrollTop = i * s.height;
  }, index);
  await expect(slot).toBeAttached();
  await page.locator('.scroller').evaluate((el, i) => {
    const s = el.querySelector(`.slot[data-page="${i}"]`)!.getBoundingClientRect();
    el.scrollTop += s.bottom - el.getBoundingClientRect().bottom + 140; // 입력 막대 위로
  }, index);
  await expect(slot.locator('svg')).toBeAttached();
  const b = (await slot.boundingBox())!;
  await page.mouse.click(b.x + b.width * ratio, b.y + b.height * 0.955);
}

/** 쪽마다 종이에 그려진 글의 끝(쪽 번호는 본문 뒤에 그려진다). */
const tail = (page: Page, index: number) => paperText(page, index).then((t) => t.replace(/\s/g, '').slice(-3));

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 아래 여백을 눌러 넣고, 이어 바꾸고, 없애면 원본 파일로 돌아온다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagenumber-${ext}`);
    await openForEdit(page, theme, path);
    const original = await sha(request, path);
    await clickGlyph(page, '험', { nth: 2 }); // 셋째 문단 "빛글 시험" 뒤에 커서

    await clickFooter(page, 0);
    await expect(tool(page)).toBeVisible();
    await expect(cell(page, '가운데 아래')).toBeFocused();
    expect(await sha(request, path)).toBe(original); // 여는 것만으로는 바뀌지 않는다
    await cell(page, '가운데 아래').click();
    await expect.poll(() => tail(page, 0)).toBe('-1-');
    await expect(tool(page)).toBeVisible();
    await expect(cell(page, '- 1 -')).toHaveAttribute('aria-pressed', 'true');
    // 넣은 번호가 판에 가리지 않는다(판은 아래 여백 위에 선다).
    const paper = (await page.locator('.scroller .slot[data-page="0"]').boundingBox())!;
    const panel = (await tool(page).boundingBox())!;
    expect(panel.y + panel.height).toBeLessThan(paper.y + paper.height * 0.9);

    // 이어서 모양과 자리를 바꿔 본다. 하나만 남는다.
    await cell(page, '①').click();
    await expect.poll(() => tail(page, 0)).toMatch(/[^-]①$/);
    await cell(page, '오른쪽 아래').click();
    await expect(cell(page, '오른쪽 아래')).toHaveAttribute('aria-pressed', 'true');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect((await paperText(page, 0)).match(/①/g)).toHaveLength(1);

    // Esc로 닫으면 커서가 있던 자리에 이어 쓴다.
    await page.keyboard.press('Escape');
    await expect(tool(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('Z');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[2]).toBe('빛글 시험Z 1-3');
    await page.keyboard.press('Backspace');

    // 저장된 파일을 다시 열어도 쪽마다 번호가 있다.
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[2]).toBe('빛글 시험 1-3');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await openForEdit(page, theme, path);
    await expect.poll(() => tail(page, 0)).toMatch(/①$/);
    await clickFooter(page, 2);
    await expect.poll(() => tail(page, 2)).toMatch(/③$/);
    await expect(cell(page, '오른쪽 아래')).toBeFocused(); // 지금 자리에서 시작한다
    await expect(cell(page, '①')).toHaveAttribute('aria-pressed', 'true');

    // 없애면 원본 바이트 그대로다. 종이도 보던 자리에 있다.
    const top = await page.locator('.scroller').evaluate((el) => el.scrollTop);
    await cell(page, '없애기').click();
    await expect.poll(() => sha(request, path)).toBe(original);
    await expect.poll(() => tail(page, 2)).not.toMatch(/③$/);
    expect(await page.locator('.scroller').evaluate((el) => el.scrollTop)).toBe(top);
    await expect(cell(page, '없애기')).toHaveAttribute('aria-disabled', 'true');
    // 바깥(본문)을 누르면 닫히고 편집면이 초점을 받는다.
    const third = (await page.locator('.scroller .slot[data-page="2"]').boundingBox())!;
    await page.mouse.click(third.x + third.width * 0.2, third.y + third.height * 0.6);
    await expect(tool(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
  });

  test(`${ext}: /쪽번호와 글쇠만으로 고르고 한 번에 되돌린다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagenumber-keys-${ext}`);
    await openForEdit(page, theme, path);
    const original = await sha(request, path);
    await bar(page).fill('/쪽');
    await expect(list(page).getByRole('option', { name: /쪽번호/ })).toBeVisible();
    await bar(page).fill('/쪽번호');
    await bar(page).press('Enter');
    await expect(cell(page, '가운데 아래')).toBeFocused();
    await expect(bar(page)).toHaveValue('');
    // 종이 아래쪽까지 내려가 있고 막대에 가리지 않는다.
    const paper = (await page.locator('.scroller .slot[data-page="0"]').boundingBox())!;
    expect(paper.y + paper.height).toBeLessThanOrEqual((await page.locator('.bar').first().boundingBox())!.y);
    await page.keyboard.press('ArrowUp');
    await page.keyboard.press('ArrowRight');
    await expect(cell(page, '오른쪽 위')).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(cell(page, '오른쪽 위')).toHaveAttribute('aria-pressed', 'true');
    await expect.poll(() => sha(request, path)).not.toBe(original);
    await expect.poll(async () => (await paperText(page, 0)).replace(/\s/g, '')).toContain('-1-');
    await page.keyboard.press('Escape');
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.press('Control+z');
    await expect.poll(() => sha(request, path)).toBe(original);
  });

  test(`${ext}: 넷째 쪽에서 넣고 되돌리고 다시 해도 보던 쪽에 머문다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagenumber-stay-${ext}`);
    await openForEdit(page, theme, path);
    const original = await sha(request, path);
    await clickFooter(page, 3);
    await cell(page, '가운데 아래').click();
    await expect.poll(() => tail(page, 3)).toBe('-4-');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await page.keyboard.press('Escape');
    await expect(editBox(page)).toBeFocused();
    const top = () => page.locator('.scroller').evaluate((el) => el.scrollTop);
    const seen = await top();
    expect(seen).toBeGreaterThan(0);

    await page.keyboard.press('Control+z');
    await expect.poll(() => sha(request, path)).toBe(original);
    await expect.poll(() => tail(page, 3)).not.toBe('-4-');
    await page.waitForTimeout(300); // 커서를 따라가는 스크롤이 있었다면 그사이에 일어난다
    expect(await top()).toBe(seen);
    await page.keyboard.press('Control+Shift+z');
    await expect.poll(() => tail(page, 3)).toBe('-4-');
    await page.waitForTimeout(300);
    expect(await top()).toBe(seen);
    await expect(pageGlyph(page)).toHaveText('4/4');
  });

  test(`${ext}: 본문의 빈 곳을 누르거나 여백에서 끌면 판이 뜨지 않는다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-table.${ext}`, `pagenumber-body-${ext}`);
    await openForEdit(page, theme, path);
    const slot = page.locator('.scroller .slot[data-page="0"]');
    await clickFooter(page, 0);
    await expect(tool(page)).toBeVisible();
    await page.keyboard.press('Escape');
    // 글보다 한참 아래지만 본문 안: 지금처럼 커서가 간다.
    const b = (await slot.boundingBox())!;
    await page.mouse.click(b.x + b.width * 0.5, b.y + b.height * 0.8);
    await expect(editBox(page)).toBeFocused();
    await page.mouse.move(b.x + b.width * 0.5, b.y + b.height * 0.955);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width * 0.4, b.y + b.height * 0.7, { steps: 4 });
    await page.mouse.up();
    await page.waitForTimeout(300);
    await expect(tool(page)).toHaveCount(0);
  });
}

test('마크다운 문서에서는 쪽번호 명령도 아래 여백 판도 없다', async ({ page, theme }) => {
  await openDocs(page, theme, ['md-sample.md'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await bar(page).fill('/');
  await expect(list(page).getByRole('option').first()).toBeVisible();
  await expect(list(page).getByRole('option', { name: /쪽번호/ })).toHaveCount(0);
  await bar(page).fill('');
  await expect(page.locator('.scroller .slot svg').first()).toBeAttached();
  await clickFooter(page, 0);
  await page.waitForTimeout(300);
  await expect(tool(page)).toHaveCount(0);
});

// 두 테마의 모습: 판이 종이와 겹쳐도 읽히고, 고른 번호가 종이에 바로 보인다.
for (const look of ['aurora', 'holo'] as const) {
  test.describe(look, () => {
    test.use({ theme: look });
    test('판과 넣은 뒤의 모습', async ({ page, request, theme }) => {
      const path = await workCopy(request, 'four-pages.hwpx', `pagenumber-look-${look}`);
      await openDocs(page, theme, [path]);
      await expect(editBox(page)).toBeAttached();
      await expect(pageGlyph(page)).toHaveText('1/4');
      await clickFooter(page, 0);
      await expect(cell(page, '가운데 아래')).toBeFocused();
      await shot(page, `tool-${look}`);
      await cell(page, '가운데 아래').click();
      await expect.poll(() => tail(page, 0)).toBe('-1-');
      await expect(pillState(page)).toHaveText(SAVED_PILL);
      await page.waitForTimeout(700); // 종이가 떠오르는 움직임이 끝난 뒤
      await shot(page, `picked-${look}`);
      await page.keyboard.press('Escape');
      await expect(tool(page)).toHaveCount(0);
      await shot(page, `after-${look}`);
    });
  });
}

test('누른 자리의 답이 늦게 와도 그사이 넘긴 화면이 되돌아가지 않는다', async ({ page, request, theme }) => {
  await page.route(/\/cmd\/doc_hit$/, async (r) => {
    await new Promise((f) => setTimeout(f, 300));
    await r.continue().catch(() => {});
  });
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', 'pagenumber-late'));
  const top = () => page.locator('.scroller').evaluate((el) => el.scrollTop);
  const answered = page.waitForResponse(/\/cmd\/doc_format$/); // 커서가 놓인 뒤에 묻는다
  await clickGlyph(page, '험', { nth: 2 });
  await page.locator('.scroller').evaluate((el) => (el.scrollTop += 900));
  const at = await top();
  await answered;
  await expect(page.locator('.scroller .slot[data-page="1"] svg')).toBeAttached();
  expect(await top()).toBe(at);
  // 글을 치면 커서를 따라 돌아온다.
  await page.keyboard.type('Z');
  await expect.poll(top).toBeLessThan(at - 100);
});
