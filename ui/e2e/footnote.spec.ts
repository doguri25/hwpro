// 이미 있는 각주의 글 고치기(N6 ①): 쪽 아래 각주를 한 번 눌러 치고, Esc로 본문의 그 번호에 돌아와 이어 치고, 저장본을 다시 열어 본다.
// 각주 넣기와 지우기(N6 ②): `/각주`로 넣어 쓰고 번호 뒤에 이어 쓰고, 번호 뒤 Backspace와 띠의 단추로 지운다.
import type { Page } from '@playwright/test';
import { clickGlyph, editBox, expect, glyphBox, inspectFile, notice, openForEdit, paperSel, paperSvg, paperText, pillState, test, workCopy } from './fixtures';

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

/** 시험 문서: 문단 1 "각주가 있는 문단"의 글자 3에 각주 "각주 글". 쪽에서 "글"은 각주에만 있다. */
async function open(page: Page, request: Parameters<typeof workCopy>[0], theme: Parameters<typeof openForEdit>[1], scene: string): Promise<string> {
  const path = await workCopy(request, 'edit-footnote.hwp', scene);
  await openForEdit(page, theme, path);
  await toFoot(page);
  return path;
}

test('각주를 한 번 누르고 치면 각주에 들어가고, Esc로 돌아와 치면 본문에 들어가고, 저장본에도 있다', async ({ page, request, theme }) => {
  const path = await open(page, request, theme, 'note');
  const number = await glyphBox(page, '글');
  await clickGlyph(page, '글');
  await expect(editBox(page)).toBeFocused();
  await expect(band(page)).toHaveCount(1);
  await expect(band(page)).toHaveText('각주');
  // 금은 그 줄의 왼쪽에 서고 글자를 덮지 않는다.
  const line = (await band(page).boundingBox())!;
  expect(line.x).toBeLessThan(number.x);
  expect(Math.abs(line.y + line.height / 2 - (number.y + number.h / 2))).toBeLessThan(6);

  await page.keyboard.type('을 고침');
  await expect.poll(() => flat(page)).toContain('각주글을고침');
  await shot(page, `note-${theme}`);
  const body = (await inspectFile(request, path)).paragraphs;
  expect(body).toEqual(['각주 앞', '각주가 있는 문단', '각주 뒤']);

  // Esc: 본문의 그 각주 번호 자리. 이어 치면 본문에 들어간다.
  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  await page.keyboard.type('Q');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(['각주 앞', '각주가Q 있는 문단', '각주 뒤']);
  await expect(pillState(page)).toHaveText('저장됨');
  const seen = await flat(page);

  await openForEdit(page, theme, path);
  await expect.poll(() => flat(page)).toBe(seen);
  expect(seen).toContain('각주글을고침');
});

test('각주에서 조합하고 나누고 모두 골라 지워도 번호는 남고, 모두 되돌리면 받은 파일과 같다', async ({ page, request, theme }) => {
  const path = await open(page, request, theme, 'note-ime');
  const [before, first] = [(await inspectFile(request, path)).sha256, await flat(page)];
  await clickGlyph(page, '글');
  await expect(band(page)).toHaveCount(1);
  const cdp = await page.context().newCDPSession(page);
  const compose = (text: string) => cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
  for (const t of ['ㅎ', '하', '한']) await compose(t);
  await cdp.send('Input.insertText', { text: '한' });
  await expect.poll(() => flat(page)).toContain('각주글한');
  await page.keyboard.press('Enter');
  await page.keyboard.type('둘째');
  await expect.poll(() => flat(page)).toContain('둘째');
  await expect.poll(async () => (await band(page).boundingBox())?.height ?? 0, { message: '띠가 두 줄로 늘어남' }).toBeGreaterThan(20);
  await shot(page, `note-lines-${theme}`);

  // 모두 고르기는 각주 안에서만, 지워도 번호는 남는다.
  await page.keyboard.press('Control+a');
  await page.keyboard.press('Backspace');
  const empty = first.replace('각주글', '');
  await expect.poll(() => flat(page)).toBe(empty);
  await page.keyboard.press('Backspace');
  await page.keyboard.type('새');
  await expect.poll(() => flat(page)).toBe(first.replace('각주글', '새'));
  await expect(band(page)).toHaveCount(1);

  for (let i = 0; i < 12; i++) await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page)).toBe(first);
  await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
});

test('각주에서 글을 골라도 글자 도구가 뜨지 않고, 모양과 표 명령은 까닭을 말한다. 본문의 번호를 누르면 본문이다', async ({ page, request, theme }) => {
  const path = await open(page, request, theme, 'note-refused');
  const before = (await inspectFile(request, path)).sha256;
  await clickGlyph(page, '글');
  await expect(band(page)).toHaveCount(1);
  await page.keyboard.press('Control+a');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.waitForTimeout(500); // 도구가 뜬다면 그사이에 뜬다
  await expect(page.getByRole('toolbar', { name: '글자 도구' })).toHaveCount(0);
  await page.keyboard.press('Control+b');
  await expect(notice(page)).toHaveText('각주의 글자와 문단 모양은 아직 바꿀 수 없습니다.');
  await bar(page).fill('/표 3x4');
  await bar(page).press('Enter');
  await expect(notice(page)).toContainText('각주에는 아직 표를 넣을 수 없습니다');
  expect((await inspectFile(request, path)).sha256).toBe(before);

  await page.locator('.scroller').evaluate((el) => (el.scrollTop = 0));
  await clickGlyph(page, '가');
  await expect(band(page)).toHaveCount(0);
});

/** `needle` 글자가 놓인 줄의 글(각주 번호까지)을 왼쪽부터 읽는다. 느린 기계에서 덧그림으로 보이는 조합 글도 그 자리에 넣는다. */
async function lineOf(page: Page, needle: string): Promise<string> {
  return paperSvg(page).evaluate(
    (el, a) => {
      const svg = el.isConnected ? el : document.querySelector(a.sel);
      if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
      const all = [...svg.querySelectorAll('text'), ...document.querySelectorAll('.overlay .preview')].map((t) => ({ t: t.textContent ?? '', r: t.getBoundingClientRect() }));
      const at = all.find((o) => o.t === a.needle)?.r;
      if (!at) return '';
      return all.filter((o) => o.r.top < at.bottom && o.r.bottom > at.top).sort((x, y) => x.r.left - y.r.left).map((o) => o.t).join('').replace(/\s/g, '');
    },
    { needle, sel: paperSel(0) },
  );
}

test('/각주로 넣고 쓴 뒤 Esc로 나와 이어 치면 번호 뒤에 들어가고, 저장본을 다시 열어도 그 차례다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-footnote.hwp', 'note-make');
  await openForEdit(page, theme, path);
  const before = (await inspectFile(request, path)).sha256;
  // 문단 0 "각주 앞"의 끝. 뒤에 있던 각주 1은 2가 된다.
  await clickGlyph(page, '앞');
  await page.keyboard.press('End');
  await bar(page).fill('/각주');
  await bar(page).press('Enter');
  await expect(band(page)).toHaveCount(1);
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('Zed');
  await expect.poll(() => flat(page)).toContain('Zed');
  // 치는 글이 입력 막대에 가리지 않는다.
  const [caret, box] = [await page.locator('.overlay .caret').boundingBox(), await bar(page).boundingBox()];
  expect(caret!.y + caret!.height).toBeLessThan(box!.y);
  await shot(page, `make-${theme}`);

  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  // 첫 글자를 조합으로 친다: 미리 보기도 번호 뒤다.
  const cdp = await page.context().newCDPSession(page);
  for (const t of ['ㅎ', '하', '한']) await cdp.send('Input.imeSetComposition', { text: t, selectionStart: 1, selectionEnd: 1 });
  await expect.poll(() => lineOf(page, '앞')).toMatch(/^각주앞\D*1\D*한$/);
  await cdp.send('Input.insertText', { text: '한' });
  await page.keyboard.type('W');
  await expect.poll(() => lineOf(page, '앞')).toMatch(/^각주앞\D*1\D*한W$/);
  await expect.poll(() => lineOf(page, '문')).toMatch(/각주가\D*2\D*있는문단/);
  await shot(page, `make-on-${theme}`);
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(['각주 앞한W', '각주가 있는 문단', '각주 뒤']);
  await expect(pillState(page)).toHaveText('저장됨');
  const seen = await flat(page);

  await openForEdit(page, theme, path);
  await expect.poll(() => flat(page)).toBe(seen);
  expect(await lineOf(page, '앞')).toMatch(/^각주앞\D*1\D*한W$/);
  expect(await lineOf(page, '문')).toMatch(/각주가\D*2\D*있는문단/);
  expect((await inspectFile(request, path)).sha256).not.toBe(before);
});

test('번호 뒤 Backspace와 띠의 단추로 각주를 지우고, 되돌리기 한 번에 돌아온다', async ({ page, request, theme }) => {
  const path = await open(page, request, theme, 'note-drop');
  const [before, first] = [(await inspectFile(request, path)).sha256, await flat(page)];
  await clickGlyph(page, '글');
  await page.getByRole('button', { name: '이 각주 지우기' }).click();
  await expect(notice(page)).toContainText('각주를 지웠습니다.');
  await expect(band(page)).toHaveCount(0);
  await expect.poll(() => flat(page)).not.toContain('각주글');
  await expect.poll(async () => (await inspectFile(request, path)).sha256).not.toBe(before);
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page)).toBe(first);
  await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);

  // 본문: 번호 뒤로 한 칸 간 뒤 Backspace.
  await page.locator('.scroller').evaluate((el) => (el.scrollTop = 0));
  await clickGlyph(page, '가');
  await page.keyboard.press('Home');
  for (let i = 0; i < 4; i++) await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Backspace');
  await expect.poll(() => flat(page)).not.toContain('각주글');
  await expect.poll(() => lineOf(page, '문')).toBe('각주가있는문단');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(['각주 앞', '각주가 있는 문단', '각주 뒤']);
  await page.keyboard.press('Control+z');
  await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
});
