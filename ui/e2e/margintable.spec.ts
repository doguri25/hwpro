// 머리말·꼬리말에 놓인 표의 칸(M5 14절): 칸을 두 번 눌러 들어가 글과 모양을 고치고, Tab으로 옆 칸에 간다. 표의 줄과 칸은 고치지 않는다.
// 문서는 `testkit::margin_table_fixture`: 머리말 글 아래 2×3 표(칸 글 "머{줄}{칸}"), 꼬리말에 같은 꼴("꼬…"), 본문에 같은 꼴("본…").
import type { Page } from '@playwright/test';
import { editBox, expect, glyphBox, inspectFile, notice, openForEdit, paperCells, paperText, pillState, savedFormat, test, workCopy, SAVED_PILL } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const band = (page: Page) => page.getByTestId('zone-band');
const flat = (page: Page) => paperText(page).then((t) => t.replace(/\s/g, ''));

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

/** `ch` 글자(`nth`번째)의 왼쪽 끝을 누른다. */
async function press(page: Page, ch: string, nth: number, twice = false): Promise<void> {
  const b = await glyphBox(page, ch, { nth });
  await (twice ? page.mouse.dblclick(b.x + 1, b.y + b.h / 2) : page.mouse.click(b.x + 1, b.y + b.h / 2));
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 머리말 표의 칸에 치고 Tab으로 옮기고 굵게 하면 저장본에도 있다. 꼬리말의 칸도 고치고 되돌린다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `margin-table.${ext}`, `margin-table-${ext}`);
    await openForEdit(page, theme, path);
    const before = (await inspectFile(request, path)).sha256;
    const cells = await paperCells(page);

    // "머리말 글"의 머가 0번이고 칸은 1번부터다.
    await press(page, '머', 1, true);
    await expect(band(page)).toContainText('머리말 · 모든 쪽에 똑같이 바뀝니다');
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('하나');
    await expect.poll(() => flat(page)).toContain('하나머00');
    // 빠르게 이어 눌러도 뒤에 친 글은 옮긴 칸에 들어간다.
    await page.keyboard.press('Tab');
    await page.keyboard.type('둘');
    await page.keyboard.press('Tab');
    await page.keyboard.press('Shift+Tab');
    await page.keyboard.type('셋');
    await expect.poll(() => flat(page)).toContain('셋둘머01');
    await shot(page, `margin-table-${ext}-${theme}`);

    // 마지막 칸의 Tab은 줄을 넣지 않는다.
    for (let i = 0; i < 6; i++) await page.keyboard.press('Tab');
    await page.keyboard.type('끝');
    await expect.poll(() => flat(page)).toContain('끝머12');
    expect(await paperCells(page)).toBe(cells);
    await expect(band(page)).toBeVisible();

    // 모두 고르기는 그 칸 안이다.
    await page.keyboard.press('Control+a');
    const tool = page.getByRole('toolbar', { name: '글자 도구' });
    await tool.getByRole('button', { name: '굵게', exact: true }).click();
    await expect(tool.getByRole('button', { name: '굵게', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const text = (await inspectFile(request, path)).paragraphs.join('|');
    expect(text).toContain('본00');

    // Esc로 나오면 본문이고, 다시 열어도 그대로다.
    await page.keyboard.press('Escape');
    await expect(band(page)).toHaveCount(0);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toContain('하나머00');
    expect(await flat(page)).toContain('셋둘머01');
    expect(await flat(page)).toContain('끝머12');
    expect(await flat(page)).toContain('본문첫문단');

    // 꼬리말의 칸을 누르고 친 뒤 되돌린다.
    const saved = (await inspectFile(request, path)).sha256;
    expect(saved).not.toBe(before);
    await page.locator('.scroller').evaluate((el) => {
      const s = el.querySelector('.slot[data-page="0"]')!.getBoundingClientRect();
      el.scrollTop += s.bottom - el.getBoundingClientRect().bottom + 140; // 입력 막대 위로
    });
    await press(page, '꼬', 4, true);
    await expect(band(page)).toContainText('꼬리말');
    await page.keyboard.type('발');
    await expect.poll(() => flat(page)).toContain('발꼬11');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(saved);
  });

  test(`${ext}: 한 번에 친 글과 모양을 되돌리면 받은 파일과 바이트까지 같다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `margin-table.${ext}`, `margin-table-undo-${ext}`);
    await openForEdit(page, theme, path);
    const before = (await inspectFile(request, path)).sha256;
    await press(page, '머', 2, true);
    await expect(band(page)).toBeVisible();
    await page.keyboard.type('가나');
    await page.keyboard.press('Enter');
    await page.keyboard.type('다라');
    await expect.poll(() => flat(page)).toContain('다라머01');
    await bar(page).fill('/가운데');
    await bar(page).press('Enter');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const look = async () => {
      const at = { para: 0, offset: 0, cell: [{ control: 2, cell: 0, para: 1 }, { control: 0, cell: 1, para: 1 }] };
      return (await savedFormat(request, path, at, at)).paras.align;
    };
    await expect.poll(look).toBe('center');
    for (let i = 0; i < 8; i++) await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
  });
}

test('표의 줄과 칸은 고치지 않고 까닭을 말하고, 띠의 지우기는 머리말을 통째로 지운다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'margin-table.hwp', 'margin-table-shut');
  await openForEdit(page, theme, path);
  const before = (await inspectFile(request, path)).sha256;
  await press(page, '머', 1, true);
  await expect(band(page)).toBeVisible();
  const why = '머리말·꼬리말에 든 표는 아직 칸에 든 글과 그 글자·문단 모양만 고칠 수 있습니다';
  await page.keyboard.press('Control+Enter');
  await expect(notice(page)).toContainText(why);
  for (const line of ['/줄아래', '/배경 노랑']) {
    await bar(page).fill(line);
    await bar(page).press('Enter');
    await expect(notice(page)).toContainText(why);
  }
  expect((await inspectFile(request, path)).sha256).toBe(before);
  await page.getByRole('group', { name: '머리말 정리' }).getByRole('button', { name: '지우기' }).click();
  await expect(band(page)).toHaveCount(0);
  await expect.poll(() => flat(page)).not.toContain('머00');
  expect(await flat(page)).toContain('꼬00');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page)).toContain('머00');
  await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
});
