// 표 칸에 달린 각주(M5 15절): 쪽 아래의 그 각주를 눌러 글과 모양을 고치고, Esc로 칸 안의 번호 뒤에 돌아오고, 칸에 각주를 넣고 지운다.
// 문서는 `testkit::cell_note_fixture`: 2×2 표의 칸 글 "칸1"~"칸4"(칸1 안에 "안칸" 표). 각주 1 본문, 2 안쪽 표의 칸, 3 칸2, 4 칸4, 5 본문.
import type { Page } from '@playwright/test';
import { clickGlyph, editBox, expect, inspectFile, lineOf, notice, openForEdit, paperCells, paperText, pillState, savedFormat, settled, test, workCopy, SAVED_PILL } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const band = (page: Page) => page.getByTestId('note-band');
const flat = (page: Page) => paperText(page).then((t) => t.replace(/\s/g, ''));

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

/** 쪽 아래의 각주가 보이게 넘긴다(입력 막대 위로). */
async function toFoot(page: Page): Promise<void> {
  await page.locator('.scroller').evaluate((el) => {
    const s = el.querySelector('.slot[data-page="0"]')!.getBoundingClientRect();
    el.scrollTop += s.bottom - el.getBoundingClientRect().bottom + 140;
  });
}

/** 표 둘째 줄의 글(칸3과 칸4, 각주 번호까지). 안쪽 표가 있어 "칸" 글자는 칸3이 넷째다. */
const cells34 = (page: Page) => lineOf(page, '칸', 3);

/** 표가 보이게 위로 넘기고, `nth`번째 "칸" 글자를 눌러 그 칸 줄의 끝에 선다. 0 칸1, 1 안칸, 2 칸2, 3 칸3, 4 칸4. */
async function intoCell(page: Page, nth: number): Promise<void> {
  await page.locator('.scroller').evaluate((el) => (el.scrollTop = 0));
  await clickGlyph(page, '칸', { nth });
  await page.keyboard.press('End');
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 칸의 각주를 눌러 치고 나누고 굵게 하고, Esc 뒤에 치면 칸 안의 번호 뒤다. 저장본에도 있다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `cell-note.${ext}`, `cell-note-${ext}`);
    await openForEdit(page, theme, path);
    const [before, first, cells] = [(await inspectFile(request, path)).sha256, await flat(page), await paperCells(page)];
    await toFoot(page);
    await clickGlyph(page, '셋');
    await expect(editBox(page)).toBeFocused();
    await expect(band(page)).toHaveText('각주');
    await page.keyboard.press('End');
    await page.keyboard.type('을 고침');
    await expect.poll(() => flat(page)).toContain('주셋째을고침');
    await page.keyboard.press('Enter');
    await page.keyboard.type('넷째');
    await expect.poll(() => flat(page)).toContain('고침넷째');
    await page.keyboard.press('Control+a');
    const bold = page.getByRole('toolbar', { name: '글자 도구' }).getByRole('button', { name: '굵게', exact: true });
    await bold.click();
    await expect(bold).toHaveAttribute('aria-pressed', 'true');
    await shot(page, `cell-note-${ext}-${theme}`);

    await page.keyboard.press('Escape');
    await expect(band(page)).toHaveCount(0);
    await page.keyboard.type('Q');
    await expect.poll(() => cells34(page)).toMatch(/^칸3칸4\D?Q4$/);
    expect(await paperCells(page)).toBe(cells);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const step = [{ control: 0, cell: 3, para: 0 }, { control: 0, cell: 0, para: 1 }];
    const saved = () => savedFormat(request, path, { para: 1, offset: 0, cell: step }, { para: 1, offset: 4, cell: step }).then((f) => f.chars.bold);
    await expect.poll(saved).toBe(true);
    await settled(page);
    const seen = await flat(page);

    // 되돌리면 받은 파일이고, 다시 하면 고친 것이다.
    for (let i = 0; i < 6; i++) await page.keyboard.press('Control+z');
    await expect.poll(() => flat(page)).toBe(first);
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
    for (let i = 0; i < 6; i++) await page.keyboard.press('Control+Shift+z');
    await expect.poll(() => flat(page)).toBe(seen);
    await expect.poll(async () => (await inspectFile(request, path)).sha256).not.toBe(before);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toBe(seen);
  });

  test(`${ext}: 칸에서 /각주로 넣고 이어 쓰고, 단추와 번호 뒤 Backspace로 지운다. 번호가 차례대로 바뀐다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `cell-note.${ext}`, `cell-note-make-${ext}`);
    await openForEdit(page, theme, path);
    const first = await flat(page);
    await intoCell(page, 3);
    await bar(page).fill('/각주');
    await bar(page).press('Enter');
    await expect(band(page)).toHaveCount(1);
    await page.keyboard.type('Zed');
    await expect.poll(() => flat(page)).toContain('Zed');
    await page.keyboard.press('Escape');
    await expect(band(page)).toHaveCount(0);
    await page.keyboard.type('W');
    await expect.poll(() => cells34(page)).toMatch(/^칸34\D?W칸5\D?4$/);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await shot(page, `cell-note-make-${ext}-${theme}`);
    await settled(page);
    const seen = await flat(page);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toBe(seen);

    // 단추로 지운다: 칸에 돌아오고 이어 칠 수 있다.
    await toFoot(page);
    await clickGlyph(page, 'Z');
    await page.getByRole('button', { name: '이 각주 지우기' }).click();
    await expect(notice(page)).toContainText('각주를 지웠습니다.');
    await expect.poll(() => flat(page)).not.toContain('Zed');
    await page.keyboard.press('Delete');
    await expect.poll(() => flat(page)).toBe(first);
    await expect(pillState(page)).toHaveText(SAVED_PILL);

    // 번호 뒤 Backspace와 되돌리기 한 번.
    const kept = (await inspectFile(request, path)).sha256;
    await intoCell(page, 2);
    await page.keyboard.press('ArrowLeft');
    await page.keyboard.press('Backspace');
    await expect.poll(() => flat(page)).not.toContain('둘째칸각주');
    await expect.poll(() => cells34(page)).toMatch(/^칸3칸3\D?4$/);
    await page.keyboard.press('Control+z');
    await expect.poll(() => flat(page)).toBe(first);
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(kept);
  });
}

test('칸 안 표의 각주는 고치지 않는다: 눌러도 들어가지 않고, 넣으려 하면 까닭을 말한다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'cell-note.hwp', 'cell-note-shut');
  await openForEdit(page, theme, path);
  const before = (await inspectFile(request, path)).sha256;
  await intoCell(page, 1);
  await bar(page).fill('/각주');
  await bar(page).press('Enter');
  await expect(notice(page)).toContainText('여기에는 아직 각주를 넣을 수 없습니다');
  await toFoot(page);
  await clickGlyph(page, '안', { nth: 1 });
  await expect(band(page)).toHaveCount(0);
  expect((await inspectFile(request, path)).sha256).toBe(before);
});
