// 머리말·꼬리말에 들어가 고치기(N5): 위 여백을 두 번 눌러 들어가고, 한글을 치면 다른 쪽의 머리말도 함께 바뀌고, Esc로 나온 뒤
// 저장된 파일을 다시 열어 본다. 핵심부가 머리말의 글을 고칠 수 있어야(N5 ②) 통과한다.
import type { Page } from '@playwright/test';
import { clickGlyph, editBox, expect, glyphBox, inspectFile, notice, openForEdit, paperSel, paperText, pillState, savedFormat, settled, test, workCopy, SAVED_PILL } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const band = (page: Page) => page.getByTestId('zone-band');
const numberTool = (page: Page) => page.getByRole('toolbar', { name: '쪽 번호' });
const flat = (page: Page, index: number) => paperText(page, index).then((t) => t.replace(/\s/g, ''));

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

/** `ch` 글자의 왼쪽 끝을 두 번 누른다. */
async function doubleClickGlyph(page: Page, ch: string): Promise<void> {
  const b = await glyphBox(page, ch);
  await page.mouse.dblclick(b.x + 1, b.y + b.h / 2);
}

test('두 번 눌러 들어가 한글을 치면 둘째 쪽에도 보이고, Esc로 나온 뒤 저장본에도 있다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-header.hwp', 'zone');
  await openForEdit(page, theme, path);
  // 둘째 쪽을 만든다: 본문 끝에서 쪽을 나누고 글을 친다.
  await clickGlyph(page, '단');
  await page.keyboard.press('Control+Enter');
  await page.keyboard.type('둘째');
  await expect.poll(async () => (await inspectFile(request, path)).pageCount).toBe(2);
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await page.locator('.scroller').evaluate((el) => (el.scrollTop = 0));
  const before = (await inspectFile(request, path)).sha256;

  // 들어갔다 그냥 나오면 문서가 바뀌지 않는다.
  await doubleClickGlyph(page, '머');
  await expect(band(page)).toContainText('머리말 · 모든 쪽에 똑같이 바뀝니다');
  await expect(editBox(page)).toBeFocused();
  await shot(page, `zone-${theme}`);
  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  await page.waitForTimeout(600); // 저장이 있었다면 그사이에 끝난다
  expect((await inspectFile(request, path)).sha256).toBe(before);

  // 들어가서 친다.
  await doubleClickGlyph(page, '머');
  await expect(band(page)).toBeVisible();
  await page.keyboard.type('새 ');
  await expect.poll(() => flat(page, 0)).toContain('새머리말글');
  await expect.poll(() => flat(page, 1)).toContain('새머리말글');

  // Esc: 들어오기 전 본문 자리로 돌아가 이어 쓴다.
  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  await page.keyboard.type('끝');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs.join('|')).toBe('본문 첫 문단|둘째끝');
  await expect(pillState(page)).toHaveText(SAVED_PILL);

  // 저장된 파일을 다시 연다.
  await openForEdit(page, theme, path);
  await expect.poll(() => flat(page, 0)).toContain('새머리말글');
  await expect.poll(() => flat(page, 0)).toContain('본문첫문단');
});

test('둘째 쪽 머리말에서 다른 여백을 오른쪽 단추로 눌렀다가 이어 쳐도 둘째 쪽에 머문다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-header.hwp', 'zone-right');
  await openForEdit(page, theme, path);
  await clickGlyph(page, '단');
  await page.keyboard.press('Control+Enter');
  await page.keyboard.type('둘째');
  await expect.poll(async () => (await inspectFile(request, path)).pageCount).toBe(2);
  await expect.poll(() => flat(page, 1)).toContain('둘째');

  // 둘째 쪽의 머리말에 들어간다.
  const head = await glyphBox(page, '머', { index: 1 });
  await page.mouse.dblclick(head.x + 1, head.y + head.h / 2);
  await expect(band(page)).toBeVisible();
  const paper = page.locator(paperSel(1));
  const caretIn = async () => {
    const [p, c] = [(await paper.boundingBox())!, (await page.locator('.caret').boundingBox())!];
    return c.y > p.y && c.y < p.y + p.height;
  };
  expect(await caretIn()).toBe(true);

  // 종이 맨 아래 띠: 글도 꼬리말도 없어 핵심부가 가까운 본문을 답하는 자리.
  await page.locator('.scroller').evaluate((el) => (el.scrollTop = el.scrollHeight));
  const p = (await paper.boundingBox())!;
  const near = page.waitForResponse((r) => r.url().includes('doc_hit'));
  await page.mouse.click(p.x + p.width / 2, p.y + p.height - 6, { button: 'right' });
  expect(await (await near).json()).toMatchObject({ pos: { cell: [] } });
  await expect(page.getByRole('toolbar', { name: '편집 메뉴' })).toBeVisible();
  await expect(band(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('toolbar', { name: '편집 메뉴' })).toHaveCount(0);
  await page.keyboard.type('새');
  await expect.poll(() => flat(page, 1)).toContain('새머리말글');
  await settled(page);
  expect(await caretIn()).toBe(true);
});

test('아래 여백을 두 번 누르면 쪽 번호 판이 남지 않고, 꼬리말이 없으면 만들기 전 띠가 선다. Esc로 나오면 그대로다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-header.hwp', 'zone-none');
  await openForEdit(page, theme, path);
  const before = (await inspectFile(request, path)).sha256;
  await page.locator('.scroller').evaluate((el) => {
    const s = el.querySelector('.slot[data-page="0"]')!.getBoundingClientRect();
    el.scrollTop += s.bottom - el.getBoundingClientRect().bottom + 140; // 입력 막대 위로
  });
  const b = (await page.locator('.scroller .slot[data-page="0"]').boundingBox())!;
  await page.mouse.dblclick(b.x + b.width * 0.5, b.y + b.height * 0.955);
  await expect(band(page)).toContainText('꼬리말 · 글을 치면 만들어집니다');
  await page.waitForTimeout(300);
  await expect(numberTool(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  expect((await inspectFile(request, path)).sha256).toBe(before);
});

test('/머리말로 들어가고, 그 안에서 /표 3x4는 까닭을 말한다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-header.hwp', 'zone-bar');
  await openForEdit(page, theme, path);
  const before = (await inspectFile(request, path)).sha256;
  await bar(page).fill('/머리말');
  await bar(page).press('Enter');
  await expect(band(page)).toBeVisible();
  await expect(bar(page)).toHaveValue('');
  await expect(editBox(page)).toBeFocused();
  await bar(page).fill('/표 3x4');
  await bar(page).press('Enter');
  await expect(notice(page)).toContainText('머리말·꼬리말에서는 아직 표를 넣거나 고칠 수 없습니다');
  expect((await inspectFile(request, path)).sha256).toBe(before);
});

test('머리말에서 조합하고, 모두 골라 덮어 치고, Enter로 나눈 뒤 모두 되돌리면 처음과 같다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-header.hwp', 'zone-ime');
  await openForEdit(page, theme, path);
  await doubleClickGlyph(page, '머');
  await expect(band(page)).toBeVisible();
  const cdp = await page.context().newCDPSession(page);
  const compose = (text: string) => cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });

  for (const t of ['ㅎ', '하', '한']) await compose(t);
  // 조합 중에는 빠르면 종이에, 느리면 덧그림에 보인다(본문과 같다. ime.spec.ts).
  await expect
    .poll(async () => (await page.locator('.overlay .preview').allTextContents()).join('').includes('한') || (await flat(page, 0)).includes('한머리말글'))
    .toBe(true);
  await cdp.send('Input.insertText', { text: '한' });
  await expect.poll(() => flat(page, 0)).toContain('한머리말글');

  // 모두 고르기는 머리말 안에서만: 덮어 쳐도 본문은 그대로다.
  await page.keyboard.press('Control+a');
  await page.keyboard.type('가나');
  await expect.poll(() => flat(page, 0)).not.toContain('머리말글');
  expect(await flat(page, 0)).toContain('가나');
  await page.keyboard.press('Enter');
  await page.keyboard.type('다라');
  await expect.poll(() => flat(page, 0)).toContain('다라');
  expect((await inspectFile(request, path)).paragraphs).toEqual(['본문 첫 문단']);
  await expect(band(page)).toBeVisible();

  for (let i = 0; i < 12; i++) await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page, 0)).toBe('머리말글본문첫문단');
});

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 머리말을 모두 골라 굵게와 가운데로 바꾸면 저장본에도 있고, 되돌리면 받은 파일과 같다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-header.${ext}`, `zone-format-${ext}`);
    await openForEdit(page, theme, path);
    const before = (await inspectFile(request, path)).sha256;
    const look = async () => {
      const at = (offset: number) => ({ para: 0, offset, cell: [{ control: 2, cell: 0, para: 0 }] });
      const f = await savedFormat(request, path, at(0), at(3));
      return [f.chars.bold, f.paras.align];
    };
    const was = await look();
    const left = (await glyphBox(page, '머')).x;
    await doubleClickGlyph(page, '머');
    await expect(band(page)).toBeVisible();
    await page.keyboard.press('Control+a');
    const tool = page.getByRole('toolbar', { name: '글자 도구' });
    await expect(tool).toBeVisible();
    await shot(page, `zone-format-${ext}-${theme}`);
    await tool.getByRole('button', { name: '굵게', exact: true }).click();
    await expect.poll(look).toEqual([true, was[1]]);
    await expect(tool.getByRole('button', { name: '굵게', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await bar(page).fill('/가운데');
    await bar(page).press('Enter');
    await expect.poll(look).toEqual([true, 'center']);
    expect((await glyphBox(page, '머')).x).toBeGreaterThan(left + 50);
    await expect(band(page)).toBeVisible();
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
  });
}
