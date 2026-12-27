// 용지와 여백(N4): 종이에서 본문의 네 변을 끌어 여백을 바꾸고, `/용지`(`/여백`) 판에서 종이·방향·여백을 고른다.
// 장면마다 시험 문서의 사본을 열고, 저장된 파일을 다시 열어 같은 값인지 본다. hwp·hwpx 둘 다.
import type { APIRequestContext, Page } from '@playwright/test';
import type { PageSetup } from '../src/lib/protocol';
import {
  clickGlyph,
  cmd,
  editBox,
  expect,
  glyphBox,
  inspectFile,
  notice,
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
const tool = (page: Page) => page.getByRole('toolbar', { name: '용지', exact: true });
const cell = (page: Page, name: string) => tool(page).getByRole('button', { name, exact: true });
const margin = (page: Page, side: string) => tool(page).getByRole('spinbutton', { name: `${side} 여백(mm)` });
const grip = (page: Page, side: string, index = 0) => page.locator(`[data-testid="margin-grip"][data-side="${side}"][data-page="${index}"]`);
const line = (page: Page, side: string, index = 0) => page.locator(`[data-testid="margin-line"][data-side="${side}"][data-page="${index}"]`);
const tag = (page: Page) => page.getByTestId('margin-tag');
const slot = (page: Page, index = 0) => page.locator(`.scroller .slot[data-page="${index}"]`);
const sha = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).sha256;
const mm = (hu: number) => Math.round((hu * 254) / 7200) / 10;

async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

let checkSeq = 0;
/** 저장된 파일을 다른 이름으로 복사해 새로 열고 그 쪽의 용지를 묻는다(화면이 연 문서와 따로). */
async function savedSetup(request: APIRequestContext, path: string, page = 0): Promise<PageSetup> {
  const copy = `work/setup-check-${++checkSeq}${path.slice(path.lastIndexOf('.'))}`;
  await cmd(request, 'dev_alter_file', { path: copy, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_copy_fixture', { src: path, dst: copy });
  const { docId } = await cmd<{ docId: string }>(request, 'doc_open_path', { path: copy });
  try {
    await expect.poll(async () => (await cmd<{ status: { state: string } }>(request, 'doc_status', { docId })).status.state).toBe('ready');
    return await cmd<PageSetup>(request, 'doc_page_setup', { docId, page });
  } finally {
    await cmd(request, 'doc_close', { docId }).catch(() => {});
  }
}

/** 쪽 그림에 그려진 글자의 자리(다시 접히면 달라진다). */
const placed = (page: Page, index = 0) =>
  slot(page, index).locator('svg').first().evaluate((el) =>
    [...el.querySelectorAll('text')].map((t) => {
      const [r, p] = [t.getBoundingClientRect(), el.getBoundingClientRect()];
      return `${t.textContent}@${Math.round(r.left - p.left)},${Math.round(r.top - p.top)}`;
    }).join(' '),
  );

/** 그 쪽 가운데로 포인터를 옮겨 여백 띠가 놓이게 하고, `side` 띠의 가운데로 간다. */
async function toGrip(page: Page, side: string, index = 0): Promise<{ x: number; y: number; perMm: number }> {
  const s = (await slot(page, index).boundingBox())!;
  const view = (await page.locator('.scroller').boundingBox())!;
  const midY = (Math.max(s.y, view.y) + Math.min(s.y + s.height, view.y + view.height)) / 2;
  await page.mouse.move(s.x + s.width / 2, midY);
  await expect(grip(page, side, index)).toBeAttached();
  const g = (await grip(page, side, index).boundingBox())!;
  const at = side === 'left' || side === 'right' ? { x: g.x + g.width / 2, y: midY } : { x: g.x + g.width / 2, y: g.y + g.height / 2 };
  await page.mouse.move(at.x, at.y);
  await expect(line(page, side, index)).toHaveAttribute('data-on', 'true');
  return { ...at, perMm: s.width / 210 };
}

/** 문서를 고치는 요청 수를 센다. */
function countEdits(page: Page): () => number {
  let n = 0;
  page.on('request', (r) => {
    if (/\/cmd\/doc_edit$/.test(r.url())) n++;
  });
  return () => n;
}

const LONG = '여백을 바꾸면 줄이 다시 나뉘는 본문 글입니다. '.repeat(8).trim();

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 왼쪽 여백을 끌면 글이 다시 접히고, 되돌리면 처음 그림이다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagesetup-drag-${ext}`);
    await openForEdit(page, theme, path);
    await clickGlyph(page, '험', { nth: 2 });
    await page.keyboard.insertText(LONG);
    await expect.poll(async () => (await paperText(page)).replace(/\s/g, '')).toContain('본문글입니다.');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await page.waitForTimeout(400);
    const [before, text, original] = [await placed(page), await paperText(page), await sha(request, path)];
    const edits = countEdits(page);

    const at = await toGrip(page, 'left');
    // 띠는 종이에 실제로 그려진 본문의 바로 바깥이고, 커서 모양으로 끌 수 있음을 안다.
    const g = (await grip(page, 'left').boundingBox())!;
    expect(Math.abs(g.x + g.width - (await glyphBox(page, '빛')).x)).toBeLessThan(3);
    expect(await grip(page, 'left').evaluate((el) => getComputedStyle(el).cursor)).toBe('ew-resize');
    expect(await grip(page, 'top').evaluate((el) => getComputedStyle(el).cursor)).toBe('ns-resize');
    await page.mouse.down();
    await expect(tag(page)).toHaveText(`왼쪽 30mm`);
    await page.mouse.move(at.x + 20 * at.perMm, at.y + 10, { steps: 6 });
    await expect(tag(page)).toHaveText('왼쪽 50mm');
    expect(await placed(page)).toBe(before); // 끄는 동안은 금만 움직인다
    expect(edits()).toBe(0);
    await page.mouse.up();
    await expect(tag(page)).toHaveCount(0);
    await expect.poll(() => placed(page)).not.toBe(before);
    expect(edits()).toBe(1);
    expect((await paperText(page)).length).toBeGreaterThan(0);
    await expect.poll(() => sha(request, path)).not.toBe(original);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const saved = await savedSetup(request, path);
    expect([mm(saved.margins.left), mm(saved.margins.right), mm(saved.margins.top)]).toEqual([50, 30, 20]);
    // 금은 새 본문 자리에 있다.
    await page.mouse.move(at.x + 100, at.y);
    await expect.poll(async () => Math.abs((await grip(page, 'left').boundingBox())!.x + 8 - (await glyphBox(page, '빛')).x)).toBeLessThan(3);

    await page.keyboard.press('Control+z');
    await expect.poll(() => placed(page)).toBe(before);
    expect(await paperText(page)).toBe(text);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(mm((await savedSetup(request, path)).margins.left)).toBe(30);
  });

  test(`${ext}: 끌다가 Esc면 그대로이고, 본문 첫 글자 바로 안쪽은 커서를 놓는다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagesetup-esc-${ext}`);
    await openForEdit(page, theme, path);
    const original = await sha(request, path);
    const before = await placed(page);
    await clickGlyph(page, '험', { nth: 2 });
    const edits = countEdits(page);
    const at = await toGrip(page, 'left');
    await page.mouse.down();
    await page.mouse.move(at.x - 60, at.y, { steps: 4 });
    await expect(tag(page)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(tag(page)).toHaveCount(0);
    await page.mouse.up();
    // 제자리에서 눌렀다 놓기만 한 것도.
    const again = await toGrip(page, 'left');
    await page.mouse.down();
    await page.mouse.up();
    await page.waitForTimeout(300);
    expect([edits(), await placed(page), await sha(request, path)]).toEqual([0, before, original]);
    // 여백 띠를 누른 것은 커서를 옮기지 않는다: 이어 치면 있던 자리에 들어간다.
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('Z');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[2]).toMatch(/^빛글 시험Z/);

    // 본문 상자의 1px 안쪽(왼쪽 끝·위 끝)은 띠의 몫이 아니다.
    await toGrip(page, 'left');
    const g = (await grip(page, 'left').boundingBox())!;
    const top = (await grip(page, 'top').boundingBox())!;
    expect(again.x).toBeLessThan(g.x + g.width);
    await page.mouse.click(g.x + g.width + 1, top.y + top.height + 1);
    await expect(line(page, 'left')).not.toHaveAttribute('data-on', 'true');
    await page.keyboard.type('Q');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[0]).toMatch(/^Q/);
  });

  test(`${ext}: /용지와 글쇠만으로 가로로 바꾸고, 다시 열어도 같은 값이다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagesetup-panel-${ext}`);
    await openForEdit(page, theme, path);
    const original = await sha(request, path);
    const first = await savedSetup(request, path);
    for (const q of ['/용', '/여백']) {
      await bar(page).fill(q);
      await expect(list(page).getByRole('option', { name: /크기·방향·여백 바꾸기/ })).toHaveCount(1);
      await expect(list(page).getByRole('option', { name: /여백 바꾸기/ })).toContainText('용지');
    }
    await bar(page).fill('/용지');
    await bar(page).press('Enter');
    await expect(cell(page, 'A4')).toBeFocused();
    await expect(cell(page, 'A4')).toHaveAttribute('aria-pressed', 'true');
    await expect(bar(page)).toHaveValue('');
    expect(await sha(request, path)).toBe(original); // 여는 것만으로는 바뀌지 않는다
    // 판이 열려 있는 동안 네 변의 금이 모두 옅게 보인다.
    for (const side of ['left', 'right', 'top', 'bottom']) await expect(line(page, side)).toHaveClass(/faint/);

    for (let i = 0; i < 7; i++) await page.keyboard.press('ArrowRight');
    await expect(cell(page, '가로')).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(cell(page, '가로')).toHaveAttribute('aria-pressed', 'true');
    await expect.poll(async () => { const b = (await slot(page).boundingBox())!; return b.width > b.height; }).toBe(true);
    await expect(tool(page)).toBeVisible();
    await page.keyboard.press('ArrowRight');
    await expect(margin(page, '위')).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(margin(page, '위')).toHaveValue('21');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    await expect(margin(page, '위')).toHaveValue('19');
    // 칸은 마우스로도 누를 수 있다.
    await margin(page, '왼쪽').click({ clickCount: 2 });
    await expect(margin(page, '왼쪽')).toBeFocused();
    await page.keyboard.type('12.5');
    await margin(page, '왼쪽').press('Enter');
    await expect(margin(page, '왼쪽')).toHaveValue('12.5');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await expect.poll(async () => mm((await savedSetup(request, path)).margins.left)).toBe(12.5);
    const saved = await savedSetup(request, path);
    expect([saved.landscape, saved.width, saved.height, mm(saved.margins.top)]).toEqual([true, first.width, first.height, 19]);
    // Esc로 닫으면 있던 자리로 돌아간다.
    await page.keyboard.press('Escape');
    await expect(tool(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();

    // 저장된 파일을 다시 열어 `/여백`으로 보면 같은 값이다.
    await openForEdit(page, theme, path);
    await bar(page).fill('/여백');
    await bar(page).press('Enter');
    await expect(cell(page, '가로')).toHaveAttribute('aria-pressed', 'true');
    await expect(margin(page, '위')).toHaveValue('19');
    await expect(margin(page, '왼쪽')).toHaveValue('12.5');
    // 바깥(본문)을 누르면 닫힌다.
    const b = (await slot(page).boundingBox())!;
    await page.mouse.click(b.x + b.width * 0.5, b.y + b.height * 0.7);
    await expect(tool(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
  });

  test(`${ext}: 둘째 쪽을 보다가 바꾸고 되돌려도 보던 쪽에 머문다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagesetup-stay-${ext}`);
    await openForEdit(page, theme, path);
    await clickGlyph(page, '험', { nth: 2 }); // 커서는 첫 쪽에 두고
    const caretY = async () => (await page.locator('.overlay .caret').boundingBox())!.y;
    const word = await glyphBox(page, '험', { nth: 2 });
    await expect.poll(async () => Math.abs((await caretY()) - word.y)).toBeLessThan(12);
    // 커서가 보이면 커서를 같은 높이에 둔다.
    const line = await caretY();
    await bar(page).fill('/용지');
    await bar(page).press('Enter');
    await cell(page, 'B5').click();
    await expect.poll(async () => { const b = (await slot(page).boundingBox())!; return Math.round((b.height / b.width) * 100); }).toBe(Math.round((257 / 182) * 100));
    await page.waitForTimeout(300);
    await page.keyboard.press('Escape');
    await expect(editBox(page)).toBeFocused();
    expect(Math.abs((await caretY()) - line)).toBeLessThanOrEqual(1);
    await page.keyboard.press('Control+z');
    await page.waitForTimeout(500);
    expect(Math.abs((await caretY()) - line)).toBeLessThanOrEqual(1);

    await page.locator('.scroller').evaluate((el) => {
      const b = el.querySelector('.slot[data-page="1"]')!.getBoundingClientRect();
      el.scrollTop += b.top - el.getBoundingClientRect().top - 96;
    });
    await expect(pageGlyph(page)).toHaveText('2/4');
    const seen = async () => Math.round((await slot(page, 1).boundingBox())!.y);
    const was = await seen();
    await bar(page).fill('/용지');
    await bar(page).press('Enter');
    await expect(tool(page)).toBeVisible();
    for (const name of ['A5', '가로', 'B4']) {
      await cell(page, name).click();
      await expect(cell(page, name)).toHaveAttribute('aria-pressed', 'true');
      await expect(pillState(page)).toHaveText(SAVED_PILL);
      await page.waitForTimeout(300); // 커서를 따라가는 스크롤이 있었다면 그사이에 일어난다
      expect(Math.abs((await seen()) - was), name).toBeLessThanOrEqual(1);
      await expect(pageGlyph(page)).toHaveText(/^2\//);
    }
    await page.keyboard.press('Escape');
    await expect(editBox(page)).toBeFocused();
    for (const keys of ['Control+z', 'Control+z', 'Control+z', 'Control+Shift+z']) {
      await page.keyboard.press(keys);
      await expect(pillState(page)).toHaveText(SAVED_PILL);
      await page.waitForTimeout(300);
      expect(Math.abs((await seen()) - was), keys).toBeLessThanOrEqual(1);
    }
    // 이어서 치면 그제야 커서로 간다.
    await page.keyboard.type('Z');
    await expect(pageGlyph(page)).toHaveText(/^1\//);
  });
}

test('아래 여백의 띠는 여백 몫이고 그 아래는 쪽 번호 자리다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', 'pagesetup-foot');
  await openForEdit(page, theme, path);
  await page.locator('.scroller').evaluate((el) => {
    const b = el.querySelector('.slot[data-page="0"]')!.getBoundingClientRect();
    el.scrollTop += b.bottom - el.getBoundingClientRect().bottom + 140;
  });
  const at = await toGrip(page, 'bottom');
  await page.mouse.down();
  await page.mouse.up();
  await page.waitForTimeout(200);
  const numbers = page.getByRole('toolbar', { name: '쪽 번호' });
  await expect(numbers).toHaveCount(0);
  await page.mouse.click(at.x, at.y + 24);
  await expect(numbers).toBeVisible();
  // 쪽 번호 판이 열린 채 아래 여백을 끌면 그 판은 닫히고 아래 여백만 바뀐다.
  await page.keyboard.press('Escape');
  await toGrip(page, 'bottom');
  await page.mouse.down();
  await page.mouse.move(at.x, at.y - 10 * at.perMm, { steps: 4 });
  await expect(tag(page)).toHaveText('아래 25mm');
  await page.mouse.up();
  await expect.poll(async () => mm((await savedSetup(request, path)).margins.bottom)).toBe(25);
  expect(mm((await savedSetup(request, path)).margins.footer)).toBe(15);
});

test('여백을 끌어 본문보다 넓은 표가 생기면 알리고, 판에도 적힌다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-table.hwpx', 'pagesetup-wide');
  await openForEdit(page, theme, path);
  const at = await toGrip(page, 'right');
  await page.mouse.down();
  await page.mouse.move(at.x - 40 * at.perMm, at.y, { steps: 5 });
  await expect(tag(page)).toHaveText('오른쪽 70mm');
  await page.mouse.up();
  const text = '본문보다 넓은 표가 1개 있습니다. 표는 그대로 두었습니다.';
  await expect(notice(page)).toContainText(text);
  await bar(page).fill('/용지');
  await bar(page).press('Enter');
  await expect(tool(page).getByRole('note')).toHaveText(text);
  await expect(margin(page, '오른쪽')).toHaveValue('70');
  await shot(page, `note-${theme}`);
  await cell(page, 'A3').click();
  await expect(tool(page).getByRole('note')).toHaveCount(0);
});

test('용지를 고르면 답을 기다리지 않고 켜지고, 겹쳐 고른 것은 마지막 것만 간다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', 'pagesetup-slow');
  await openForEdit(page, theme, path);
  await page.route(/\/cmd\/doc_edit$/, async (route) => {
    await new Promise((r) => setTimeout(r, 1000));
    await route.continue().catch(() => {});
  });
  const edits = countEdits(page);
  await bar(page).fill('/용지');
  await bar(page).press('Enter');
  await cell(page, 'A5').click();
  await expect(cell(page, 'A5')).toHaveAttribute('aria-pressed', 'true', { timeout: 500 });
  for (const name of ['B5', 'A3', 'B4', '레터']) await cell(page, name).click();
  await expect(cell(page, '레터')).toHaveAttribute('aria-pressed', 'true', { timeout: 500 });
  await expect.poll(async () => (await savedSetup(request, path)).width).toBe(61200);
  expect(edits()).toBe(2);
  await expect(cell(page, '레터')).toHaveAttribute('aria-pressed', 'true');
});

test('마크다운 문서에는 용지 명령도 여백 금도 없다', async ({ page, theme }) => {
  await openDocs(page, theme, ['md-sample.md'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await bar(page).fill('/');
  await expect(list(page).getByRole('option').first()).toBeVisible();
  await expect(list(page).getByRole('option', { name: /용지/ })).toHaveCount(0);
  await bar(page).fill('/용지');
  await bar(page).press('Enter');
  await page.waitForTimeout(200);
  await expect(tool(page)).toHaveCount(0);
  await bar(page).fill('');
  await expect(slot(page).locator('svg').first()).toBeAttached();
  const b = (await slot(page).boundingBox())!;
  for (let x = 0; x < b.width / 2; x += 6) await page.mouse.move(b.x + x, b.y + 300);
  await page.waitForTimeout(200);
  await expect(page.locator('[data-margin-grip]')).toHaveCount(0);
});

// 두 테마의 모습: 판, 끄는 중의 금과 딱지, 가로로 바꾼 뒤.
for (const look of ['aurora', 'holo'] as const) {
  test.describe(look, () => {
    test.use({ theme: look, deviceScaleFactor: 2 });
    test('판과 끄는 중과 가로의 모습', async ({ page, request, theme }) => {
      const path = await workCopy(request, 'edit-long.hwp', `pagesetup-look-${look}`);
      await openDocs(page, theme, [path]);
      await expect(editBox(page)).toBeAttached();
      await expect(slot(page).locator('svg').first()).toBeAttached();
      await page.waitForTimeout(1200); // 종이가 떠오르는 움직임이 끝난 뒤
      const at = await toGrip(page, 'left');
      await page.waitForTimeout(250);
      await shot(page, `hover-${look}`);
      await page.mouse.down();
      await page.mouse.move(at.x - 10 * at.perMm, at.y, { steps: 5 });
      await expect(tag(page)).toHaveText('왼쪽 20mm');
      await page.waitForTimeout(250);
      await shot(page, `drag-${look}`);
      await page.keyboard.press('Escape');
      await page.mouse.up();
      await bar(page).fill('/용지');
      await bar(page).press('Enter');
      await expect(cell(page, 'A4')).toBeFocused();
      await page.mouse.move(40, 500);
      await page.waitForTimeout(300);
      // 판은 알약 줄·입력 막대와 겹치지 않고 화면 안에 다 들어온다.
      const panel = (await tool(page).boundingBox())!;
      const pills = (await page.locator('.pill.current').first().boundingBox())!;
      expect(panel.y).toBeGreaterThanOrEqual(pills.y + pills.height);
      expect(panel.x).toBeGreaterThanOrEqual(0);
      expect(panel.x + panel.width).toBeLessThanOrEqual(1440);
      expect(panel.y + panel.height).toBeLessThan((await page.locator('.bar').first().boundingBox())!.y);
      await shot(page, `panel-${look}`);
      await cell(page, '가로').click();
      await expect.poll(async () => { const b = (await slot(page).boundingBox())!; return b.width > b.height; }).toBe(true);
      await expect(pillState(page)).toHaveText(SAVED_PILL);
      await page.waitForTimeout(700);
      await shot(page, `landscape-${look}`);
    });
  });
}
