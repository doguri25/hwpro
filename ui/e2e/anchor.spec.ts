// 링크와 책갈피 새로 만들기(`/링크`, `/책갈피`): 저장한 파일을 다시 열어 본다.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { clickGlyph, cmd, editBox, expect, glyphBox, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';
import type { APIRequestContext, Page } from '@playwright/test';

const bar = (page: Page) => page.getByLabel('입력 막대');
const card = (page: Page) => page.getByTestId('link-card').getByRole('region');
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
if (process.env.BITGEUL_SHOT_DIR) test.use({ deviceScaleFactor: 2 });

const sha = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).sha256;
async function savedOver(request: APIRequestContext, path: string, was: string): Promise<string> {
  await expect.poll(() => sha(request, path), { timeout: 15_000 }).not.toBe(was);
  return sha(request, path);
}
async function reopen(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', path: string): Promise<void> {
  for (const d of await cmd<{ docId: string }[]>(request, 'doc_list')) await cmd(request, 'doc_close', { docId: d.docId });
  await openForEdit(page, theme, path);
}
async function typeBar(page: Page, text: string): Promise<void> {
  await bar(page).fill(text);
  await page.keyboard.press('Enter');
}
/** Ctrl을 누른 채 그 글자를 누른다. */
async function follow(page: Page, ch: string): Promise<void> {
  const b = await glyphBox(page, ch);
  await page.keyboard.down('Control');
  await page.mouse.click(b.x + b.w / 2, b.y + b.h / 2);
  await page.keyboard.up('Control');
}

for (const ext of ['hwp', 'hwpx']) {
  test(`링크와 책갈피(${ext}): 걸고 저장하고 다시 열어 따라간다. 되돌리면 받은 파일이다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `memo-link.${ext}`, `anchor-${ext}-${theme}`);
    const original = await sha(request, path);
    const texts = (await inspectFile(request, path)).paragraphs;
    await openForEdit(page, theme, path);

    // "마지막"을 골라 주소를 건다. 고른 것은 그대로다.
    await clickGlyph(page, '막', { side: 'after' });
    await page.keyboard.press('Home');
    for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
    await expect(page.locator('.overlay .sel').first()).toBeAttached();
    await typeBar(page, '/링크 example.org/자료');
    await expect(notice(page)).toContainText('링크를 걸었습니다');
    await expect(bar(page)).toHaveValue('');
    await expect(editBox(page)).toBeFocused();
    await expect(page.locator('.overlay .sel').first()).toBeAttached();
    const linked = await savedOver(request, path, original);
    await shot(page, `anchor-link-${ext}-${theme}`);
    await page.keyboard.press('Control+z');
    await expect.poll(() => sha(request, path), { timeout: 15_000 }).toBe(original);
    await page.keyboard.press('Control+y');
    await expect.poll(() => sha(request, path), { timeout: 15_000 }).toBe(linked);

    // "문단" 앞에 책갈피를 달고, "마지막"의 링크를 그리로 돌린다.
    await clickGlyph(page, '문', { side: 'before' });
    await typeBar(page, '/책갈피 끝 자리');
    await expect(notice(page)).toContainText('책갈피를 달았습니다');
    const marked = await savedOver(request, path, linked);
    await clickGlyph(page, '막', { side: 'before' });
    await bar(page).fill('/링크 ');
    await expect(page.getByRole('option').first()).toContainText('https://example.org/자료');
    await expect(page.getByRole('option', { name: /#끝 자리/ })).toContainText('1쪽');
    await shot(page, `anchor-list-${ext}-${theme}`);
    await page.getByRole('option', { name: /#끝 자리/ }).click();
    await expect(notice(page)).toContainText('링크의 주소를 바꿨습니다');
    await savedOver(request, path, marked);
    expect((await inspectFile(request, path)).paragraphs).toEqual(texts);

    // 다시 열어 링크를 따라가면 그 자리에 커서가 서고, 친 글이 거기에 들어간다.
    await reopen(page, request, theme, path);
    await follow(page, '막');
    await expect(card(page)).toHaveCount(0);
    await expect(page.locator('.overlay .caret')).toBeAttached();
    await page.waitForTimeout(300);
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('새');
    const at = texts.findIndex((t) => t.startsWith('마지막 문'));
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[at], { timeout: 15_000 }).toBe(texts[at].replace('마지막 문', '마지막 새문'));

    // 책갈피를 지우면 그리로 가던 링크는 까닭을 말한다. 링크는 떼어도 글이 남는다.
    await typeBar(page, '/책갈피 지우기 끝 자리');
    await expect(notice(page)).toContainText('책갈피를 지웠습니다');
    await follow(page, '막');
    await expect(card(page)).toContainText('문서에 없는 책갈피입니다');
    await page.keyboard.press('Escape');
    await clickGlyph(page, '막', { side: 'before' });
    await typeBar(page, '/링크 없음');
    await expect(notice(page)).toContainText('링크를 뗐습니다');
    await follow(page, '막');
    await expect(card(page)).toHaveCount(0);
  });
}
