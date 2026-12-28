// 미주의 글 고치기: 문서 끝의 미주를 눌러 치고, Esc로 본문의 그 번호에 돌아와 이어 치고, 저장본을 다시 열어 본다. 두 단에 걸친 미주를 끌어
// 고르기, 미주만 있는 쪽으로 가는 `/쪽 N`, 글만 고치는 미주에서 글자 도구가 뜨지 않는 것도 본다. `/미주`로 넣고 번호 뒤 Backspace와
// `/미주지우기`로 지우는 것은 받은 문서와 새 문서에서 본다.
// 시험 문서는 testkit::endnote_fixture다: 짧은 본문 뒤에 "봄…", "여름…", "가을…"로 시작하는 미주 셋이 있다. endnote-long은 두 단이고 미주가
// 둘째 쪽까지 이어진다. 긴 미주는 한 글자를 칠 때마다 다시 놓는 데 오래 걸리므로, 치고 저장하고 되돌리는 장면은 짧은 endnote로 본다.
import type { Page } from '@playwright/test';
import { WEB_URL } from './env';
import { clickGlyph, editBox, expect, glyphBox, inspectFile, lineOf, notice, openForEdit, pageGlyph, paperText, pillState, settled, test, untitledFiles, workCopy, SAVED_PILL } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const band = (page: Page) => page.getByTestId('note-band');
const toolbar = (page: Page) => page.getByRole('toolbar', { name: '글자 도구' });
const flat = (page: Page) => paperText(page).then((t) => t.replace(/\s/g, ''));
const command = async (page: Page, text: string) => {
  await bar(page).fill(text);
  await bar(page).press('Enter');
};
/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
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

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: /미주로 넣고 쓴 뒤 Esc로 나와 이어 치면 번호 뒤에 들어간다. 다시 열어도 같고, 지우고 되돌리면 받은 파일이다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `endnote.${ext}`, `endnote-make-${ext}`);
    await openForEdit(page, theme, path);
    const [before, received] = [await inspectFile(request, path), await flat(page)];
    // 첫째 문단의 끝. 뒤에 있던 미주들의 번호가 하나씩 밀린다.
    await clickGlyph(page, '첫');
    await page.keyboard.press('End');
    await command(page, '/미주');
    await expect(band(page)).toHaveText('미주');
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('Zed');
    await expect.poll(() => flat(page)).toContain('1)Zed2)봄미주3)여름미주');
    const [caret, box] = [await page.locator('.overlay .caret').boundingBox(), await bar(page).boundingBox()];
    expect(caret!.y + caret!.height).toBeLessThan(box!.y);
    await shot(page, `endnote-make-${ext}-${theme}`);

    await page.keyboard.press('Escape');
    await expect(band(page)).toHaveCount(0);
    const cdp = await page.context().newCDPSession(page);
    for (const t of ['ㅎ', '하', '한']) await cdp.send('Input.imeSetComposition', { text: t, selectionStart: 1, selectionEnd: 1 });
    await expect.poll(() => lineOf(page, '첫')).toMatch(/^첫째문단1\)한$/);
    await cdp.send('Input.insertText', { text: '한' });
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[0]).toBe('첫째 문단한');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const seen = await flat(page);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toBe(seen);

    // 번호 뒤 Backspace는 미주를 지운다.
    await clickGlyph(page, '첫');
    await page.keyboard.press('End');
    await page.keyboard.press('Backspace');
    await expect.poll(() => lineOf(page, '첫')).toBe('첫째문단1)');
    await page.keyboard.press('Backspace');
    await expect(notice(page)).toContainText('미주를 지웠습니다.');
    await expect.poll(() => flat(page)).toBe(received);
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(before.paragraphs);

    // 안에서는 명령으로 지운다. 되돌리기 한 번에 돌아온다.
    await clickGlyph(page, '봄');
    await expect(band(page)).toHaveText('미주');
    await command(page, '/미주지우기');
    await expect(band(page)).toHaveCount(0);
    await expect.poll(() => flat(page)).toContain('1)여름미주2)가을미주');
    await page.keyboard.press('Control+z');
    await expect.poll(() => flat(page)).toBe(received);
  });
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 미주를 넣은 뒤 미주가 든 문단을 걸쳐 지우면 뒤 번호가 당겨지고 저장된다. 번호로 끝나는 문단에 이으면 번호 뒤에서 이어 친다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `endnote.${ext}`, `endnote-cut-${ext}`);
    await openForEdit(page, theme, path);
    const [before, received] = [(await inspectFile(request, path)).sha256, await flat(page)];
    await clickGlyph(page, '첫');
    await page.keyboard.press('End');
    await command(page, '/미주');
    await expect(band(page)).toHaveText('미주');
    await page.keyboard.type('Zed');
    await page.keyboard.press('Escape');
    await expect(band(page)).toHaveCount(0);
    await page.keyboard.press('Enter');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs.slice(0, 2)).toEqual(['첫째 문단', '']);
    await page.keyboard.press('Backspace');
    // 되돌렸다 다시 해도 커서는 번호 뒤다.
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs.slice(0, 2)).toEqual(['첫째 문단', '']);
    await page.keyboard.press('Control+Shift+z');
    await page.keyboard.type('N');
    await expect.poll(() => lineOf(page, '첫')).toBe('첫째문단1)N');
    // 번호 앞에서부터 골라 지운 것을 되돌리면 번호 앞이다.
    for (const key of ['ArrowLeft', 'ArrowLeft', 'Shift+ArrowRight', 'Shift+ArrowRight', 'Delete']) await page.keyboard.press(key);
    await expect.poll(() => lineOf(page, '첫')).toBe('첫째문단1)');
    await page.keyboard.press('Control+z');
    await page.keyboard.type('M');
    await expect.poll(() => lineOf(page, '첫')).toBe('첫째문단M1)N');
    await page.keyboard.press('Control+z');
    await expect.poll(() => lineOf(page, '첫')).toBe('첫째문단1)N');
    await page.keyboard.press('End');

    // 첫째 문단 끝부터 셋째 문단까지 고르면 사이의 둘째 문단과 함께 봄 미주가 사라진다.
    await page.keyboard.press('Shift+ArrowDown');
    await page.keyboard.press('Shift+ArrowDown');
    await page.keyboard.press('Backspace');
    await expect.poll(() => flat(page)).toContain('1)Zed2)여름미주3)가을미주');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs.length).toBe(2);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await shot(page, `endnote-cut-${ext}-${theme}`);
    const seen = await flat(page);
    for (let k = 0; k < 6; k++) await page.keyboard.press('Control+z');
    await expect.poll(() => flat(page)).toBe(received);
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
    for (let k = 0; k < 6; k++) await page.keyboard.press('Control+Shift+z');
    await expect.poll(() => flat(page)).toBe(seen);
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs.length).toBe(2);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toBe(seen);
  });
}

test('받은 파일에 미주를 넣었다가 되돌리면 받은 바이트다. 표 칸과 미주 안에서는 넣기 전에 까닭을 말한다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'endnote.hwpx', 'endnote-refused');
  await openForEdit(page, theme, path);
  const [before, received] = [(await inspectFile(request, path)).sha256, await flat(page)];
  await clickGlyph(page, '첫');
  await command(page, '/미주');
  await expect(band(page)).toHaveText('미주');
  await expect.poll(async () => (await inspectFile(request, path)).sha256).not.toBe(before);
  await command(page, '/미주');
  await expect(notice(page)).toContainText('미주 안에는 미주를 넣을 수 없습니다');
  await editBox(page).focus();
  await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page)).toBe(received);
  await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
  await expect(band(page)).toHaveCount(0);

  await command(page, '/표 2x2');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('T');
  await expect.poll(() => flat(page)).toContain('T');
  await command(page, '/미주');
  await expect(notice(page)).toContainText('여기에는 아직 미주를 넣을 수 없습니다');
});

for (const ext of ['hwpx', 'hwp']) {
  test(`새 문서(${ext})에도 미주를 넣는다`, async ({ page, request, theme }) => {
    await page.goto(`/?theme=${theme}&effects=plain`);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expect(editBox(page)).toBeFocused();
    if (ext === 'hwp') {
      await command(page, '/새문서 hwp');
      await expect(page.locator('[role="tab"][aria-selected="true"]')).toContainText('새 문서 2');
      await expect(editBox(page)).toBeFocused();
    }
    await page.keyboard.type('ABC');
    await expect.poll(() => flat(page)).toContain('ABC');
    await command(page, '/미주');
    await expect(band(page)).toHaveText('미주');
    await page.keyboard.type('Zed');
    await page.keyboard.press('Escape');
    await page.keyboard.type('D');
    await expect.poll(() => lineOf(page, 'A')).toBe('ABC1)D');
    await expect.poll(() => flat(page)).toBe('ABC1)D1)Zed');
    await expect(pillState(page)).toHaveText('새 문서 · 자동 저장됨');
    await expect.poll(async () => (await untitledFiles(request)).at(-1)?.file.paragraphs).toEqual(['ABCD']);
    await shot(page, `endnote-new-${ext}-${theme}`);
  });
}
