// 한글 조합: 크로미움 CDP(Input.imeSetComposition·Input.insertText)로 입력기를 흉내 낸다.
// 실제 입력기(ibus·fcitx5)는 scripts/check-ime.sh가 본다. 여기서는 화면부의 사건 처리와 핵심부 왕복을 본다.
import type { APIRequestContext, CDPSession, Page } from '@playwright/test';
import {
  clickGlyph,
  cmd,
  editBox,
  expect,
  inspectFile,
  lineOf,
  openDocs,
  openForEdit,
  paperSvg,
  paperCells,
  paperText,
  pillState,
  slowEdits,
  test,
  workCopy,
  SAVED_PILL,
} from './fixtures';

async function ime(page: Page): Promise<CDPSession> {
  return page.context().newCDPSession(page);
}

/** 조합 갱신 하나(커서는 조합 글 끝). */
async function compose(s: CDPSession, text: string): Promise<void> {
  await s.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
}

/** 조합 확정. */
async function commit(s: CDPSession, text: string): Promise<void> {
  await s.send('Input.insertText', { text });
}

async function paras(request: APIRequestContext, path: string): Promise<string[]> {
  return (await inspectFile(request, path)).paragraphs;
}

async function expectPara(request: APIRequestContext, path: string, index: number, want: string): Promise<void> {
  await expect.poll(async () => (await paras(request, path))[index], { message: `문단 ${index}` }).toBe(want);
}

async function openFour(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', scene: string): Promise<string> {
  const path = await workCopy(request, 'four-pages.hwp', scene);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '험');
  await expect(editBox(page)).toBeFocused();
  return path;
}

/** 조합 중 글이 화면에 보이는가(덧그림의 미리 보이는 글이나, 빠른 문서면 핵심부 임시 글이 그려진 종이). */
async function shownWhileComposing(page: Page, text: string): Promise<boolean> {
  const overlay = (await page.locator('.overlay .preview').allTextContents()).join('');
  return overlay.includes(text) || (await paperText(page)).includes(text);
}

test('composition updates then commit types 한글 once', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-commit');
  const s = await ime(page);
  for (const t of ['ㅎ', '하', '한', '한ㄱ', '한그', '한글']) await compose(s, t);
  await commit(s, '한글');
  await expectPara(request, path, 0, '빛글 시험한글 1-1');
  await expect.poll(() => paperText(page)).toContain('시험한글1-1');
  await s.detach();
});

test('empty composition cancels and leaves the text as it was', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-cancel');
  const s = await ime(page);
  await compose(s, 'ㅎ');
  await compose(s, '하');
  await compose(s, '');
  await expect(page.locator('.overlay .preview')).toHaveCount(0);
  // 취소 뒤 친 글자가 제자리에 들어가면 그 앞에 조합 글이 남지 않은 것이다.
  await page.keyboard.type('z');
  await expectPara(request, path, 0, '빛글 시험z 1-1');
  await s.detach();
});

test('clicking elsewhere while composing commits there first, then moves', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-click');
  const s = await ime(page);
  await compose(s, 'ㅎ');
  await compose(s, '하');
  await clickGlyph(page, '험', { nth: 1 });
  await page.keyboard.type('z');
  await expectPara(request, path, 1, '빛글 시험z 1-2');
  await expectPara(request, path, 0, '빛글 시험하 1-1');
  await s.detach();
});

test('ibus order: empty compositionend then compositionend 한 types 한 once', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-ibus');
  await editBox(page).evaluate((ta) => {
    const fire = (type: string, data: string) => ta.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
    fire('compositionstart', '');
    fire('compositionupdate', '한');
    fire('compositionend', '');
    ta.dispatchEvent(new InputEvent('input', { inputType: 'insertFromComposition', data: '한', bubbles: true }));
    fire('compositionend', '한');
  });
  await expectPara(request, path, 0, '빛글 시험한 1-1');
  expect((await paras(request, path)).join('\n')).not.toContain('한한');
});

test('composing text shows while composing and the overlay clears after the paper is drawn', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-preview');
  const s = await ime(page);
  await compose(s, 'ㅎ');
  await compose(s, '하');
  await expect.poll(() => shownWhileComposing(page, '하'), { message: '조합 중 글' }).toBe(true);
  await commit(s, '하');
  await expect.poll(() => paperText(page)).toContain('시험하1-1');
  await expect(page.locator('.overlay .preview')).toHaveCount(0);
  await expectPara(request, path, 0, '빛글 시험하 1-1');
  await s.detach();
});

test('composing in a paragraph that holds a table keeps the table', async ({ page, request, theme }) => {
  // edit-objects.hwp 문단 4: 글 없이 표만 있는 문단("파하" 문단 바로 앞).
  const path = await workCopy(request, 'edit-objects.hwp', 'ime-table');
  await openForEdit(page, theme, path);
  const count = (await paras(request, path)).length;
  await clickGlyph(page, '파', { side: 'before' });
  await page.keyboard.press('ArrowLeft');
  const s = await ime(page);
  for (const t of ['ㅎ', '하', '한']) await compose(s, t);
  await commit(s, '한');
  await expect.poll(async () => (await paras(request, path)).includes('한'), { message: '넣은 글' }).toBe(true);
  await expect.poll(() => paperCells(page)).toBe(4);
  expect((await paras(request, path)).length).toBe(count);
  await s.detach();
});

test('ctrl+s while composing commits the composition and saves', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-save');
  const s = await ime(page);
  await compose(s, 'ㅎ');
  await compose(s, '하');
  await page.keyboard.press('Control+s');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await expectPara(request, path, 0, '빛글 시험하 1-1');
  expect((await paras(request, path))[0]).toBe('빛글 시험하 1-1');
  await s.detach();
});

test('switching tabs while composing commits the composition once into the first document', async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwp', 'ime-switch');
  const b = await workCopy(request, 'edit-long.hwp', 'ime-switch');
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(page.getByRole('tab')).toHaveCount(2);
  const nameA = a.slice(a.lastIndexOf('/') + 1);
  const nameB = b.slice(b.lastIndexOf('/') + 1);
  await page.getByRole('tab', { name: nameA }).click();
  await expect(page.getByRole('tab', { name: nameA })).toHaveAttribute('aria-selected', 'true');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await clickGlyph(page, '험');
  await expect(editBox(page)).toBeFocused();
  await slowEdits(page, 150);
  const s = await ime(page);
  await compose(s, 'ㅎ');
  await compose(s, '하');
  await page.getByRole('tab', { name: nameB }).click();
  await expect(page.getByRole('tab', { name: nameB })).toHaveAttribute('aria-selected', 'true');
  await expectPara(request, a, 0, '빛글 시험하 1-1');
  // 한 번만(늦게 온 확정이 또 들어가지 않는다): 잠시 뒤에도 그대로.
  await page.waitForTimeout(500);
  expect((await paras(request, a))[0]).toBe('빛글 시험하 1-1');
  await s.detach();
});

test('첫 조합의 답이 느려 종이에 앞 글자가 남아도 눈에는 지금 조합하는 글자 하나만 보인다', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-slow-first');
  await slowEdits(page, 80);
  const s = await ime(page);
  await compose(s, 'ㅎ');
  // 답이 늦은 것을 본 뒤로는 조합을 보내지 않는다: 종이에는 ㅎ이 남고 그 위에 미리 보이는 글이 덮인다.
  await expect.poll(() => paperText(page)).toContain('ㅎ');
  await compose(s, '하');
  await compose(s, '한');
  await expect.poll(() => lineOf(page, '빛')).toBe('빛글시험한1-1');
  expect(await paperText(page)).toContain('ㅎ');
  await commit(s, '한');
  await expect.poll(() => lineOf(page, '빛')).toBe('빛글시험한1-1');
  await expectPara(request, path, 0, '빛글 시험한 1-1');
  await s.detach();
});

test('ctrl+w while composing commits once, saves and closes', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'ime-close');
  await slowEdits(page, 150);
  const s = await ime(page);
  await compose(s, 'ㅎ');
  await compose(s, '하');
  await page.keyboard.press('Control+w');
  await expect(page.getByRole('tab')).toHaveCount(0);
  await expect.poll(() => cmd<unknown[]>(request, 'doc_list')).toEqual([]);
  expect((await paras(request, path))[0]).toBe('빛글 시험하 1-1');
  await s.detach();
});
