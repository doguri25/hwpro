// 미주의 글 고치기: 문서 끝의 미주를 눌러 치고, Esc로 본문의 그 번호에 돌아와 이어 치고, 저장본을 다시 열어 본다. 두 단에 걸친 미주를 끌어
// 고르기, 미주만 있는 쪽으로 가는 `/쪽 N`, 글만 고치는 미주에서 글자 도구가 뜨지 않는 것도 본다.
// 시험 문서는 testkit::endnote_fixture다: 짧은 본문 뒤에 "봄…", "여름…", "가을…"로 시작하는 미주 셋이 있다. endnote-long은 두 단이고 미주가
// 둘째 쪽까지 이어진다. 긴 미주는 한 글자를 칠 때마다 다시 놓는 데 오래 걸리므로, 치고 저장하고 되돌리는 장면은 짧은 endnote로 본다.
import type { Page } from '@playwright/test';
import { WEB_URL } from './env';
import { clickGlyph, editBox, expect, glyphBox, inspectFile, notice, openForEdit, pageGlyph, paperText, pillState, settled, test, workCopy, SAVED_PILL } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const band = (page: Page) => page.getByTestId('note-band');
const toolbar = (page: Page) => page.getByRole('toolbar', { name: '글자 도구' });
const flat = (page: Page) => paperText(page).then((t) => t.replace(/\s/g, ''));
const goTo = async (page: Page, n: number) => {
  await bar(page).fill(`/쪽 ${n}`);
  await bar(page).press('Enter');
  await expect(pageGlyph(page)).toHaveText(`${n}/2`);
};

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 미주를 눌러 치면 미주에, Esc로 나와 치면 본문에 들어가고, 저장본을 다시 열어도 있다. 되돌리면 받은 파일이다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `endnote.${ext}`, `endnote-${ext}`);
    await openForEdit(page, theme, path);
    const before = await inspectFile(request, path);
    const received = await flat(page);
    await clickGlyph(page, '봄');
    await expect(editBox(page)).toBeFocused();
    await expect(band(page)).toHaveText('미주');
    await page.keyboard.type('맞이');
    await expect.poll(() => flat(page)).toContain('봄맞이미주');
    await expect.poll(async () => (await inspectFile(request, path)).sha256).not.toBe(before.sha256);
    expect((await inspectFile(request, path)).paragraphs).toEqual(before.paragraphs);

    await page.keyboard.press('Escape');
    await expect(band(page)).toHaveCount(0);
    await page.keyboard.type('Q');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[1]).toBe('둘Q째 문단');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const seen = await flat(page);
    for (let i = 0; i < 6 && (await flat(page)) !== received; i++) {
      await page.keyboard.press('Control+z');
      await settled(page);
    }
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before.sha256);
    for (let i = 0; i < 6 && (await flat(page)) !== seen; i++) {
      await page.keyboard.press('Control+y');
      await settled(page);
    }
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[1]).toBe('둘Q째 문단');
    await expect(pillState(page)).toHaveText(SAVED_PILL);

    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toBe(seen);
    expect(seen).toContain('봄맞이미주');
  });
}

test('두 단에서 옆 단의 다음 미주로 끌면 그 미주의 끝까지, 앞 미주로 끌면 처음까지 고르고, 글자 도구는 뜨지 않는다', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  await openForEdit(page, theme, await workCopy(request, 'endnote-long.hwpx', 'endnote-drag'));
  const copied = async () => {
    await page.keyboard.press('Control+c');
    return page.evaluate(() => navigator.clipboard.readText());
  };
  const mid = (b: { x: number; y: number; w: number; h: number }) => [b.x + b.w / 2, b.y + b.h / 2] as const;
  const [spring, summer, autumn] = [await glyphBox(page, '봄'), await glyphBox(page, '여'), await glyphBox(page, '가')];
  // 셋째 미주는 옆 단에 있고 둘째 미주의 처음보다 높다. 높이로 앞뒤를 정하면 거꾸로 고른다.
  expect(autumn.x).toBeGreaterThan(summer.x + 100);
  expect(autumn.y).toBeLessThan(summer.y);

  await page.mouse.move(summer.x + summer.w - 1, summer.y + summer.h / 2);
  await page.mouse.down();
  await page.mouse.move(...mid(autumn), { steps: 8 });
  await page.mouse.up();
  await expect.poll(copied).toMatch(/^름 미주[^]*여름 끝$/);
  // 미주가 두 단에 걸쳐 있어 띠도 둘이고, 글은 첫 띠에만 있다.
  await expect(band(page)).toHaveText(['미주', '']);
  await expect(toolbar(page)).toHaveCount(0);

  await page.mouse.move(summer.x + summer.w - 1, summer.y + summer.h / 2);
  await page.mouse.down();
  await page.mouse.move(...mid(autumn), { steps: 4 });
  await page.mouse.move(...mid(spring), { steps: 4 });
  await page.mouse.up();
  await expect.poll(copied).toBe('여');
  await expect(toolbar(page)).toHaveCount(0);
  await expect(notice(page)).toHaveText('');

  // 본문의 글을 고르면 뜬다.
  await page.keyboard.press('Escape');
  await page.keyboard.press('Shift+Home');
  await expect(toolbar(page)).toBeVisible();
});

test('미주만 있는 쪽으로 가면 보기만 옮기고 커서는 본문에 남는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'endnote-long.hwp', 'endnote-goto');
  await openForEdit(page, theme, path);
  await clickGlyph(page, '셋');
  await goTo(page, 2);
  await expect(band(page)).toHaveCount(0);
  await expect(notice(page)).toHaveText('');
  await editBox(page).pressSequentially('Q');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[2]).toBe('셋Q째 문단');
  await goTo(page, 2);
  await goTo(page, 1);
  await editBox(page).pressSequentially('Z');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[0]).toBe('Z첫째 문단');
});
