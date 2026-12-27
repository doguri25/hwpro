// 쪽 나누기(N1): Ctrl+Enter로 넣고 Backspace로 지우기, 되돌리기 한 번, 여러 쪽 보기의 쪽 수, `/쪽나누기`, 막는 곳의 알림(표 칸·잠긴 문단).
// 장면마다 시험 문서의 사본을 열고, 저장된 파일을 다시 열어(dev_inspect_file) 쪽 수와 문단 글로 확인한다. hwp·hwpx 둘 다.
import type { APIRequestContext, Page } from '@playwright/test';
import {
  clickGlyph,
  editBox,
  expect,
  inspectFile,
  notice,
  openDocs,
  openForEdit,
  pageGlyph,
  paperText,
  pillState,
  screenState,
  settled,
  test,
  workCopy,
  SAVED_PILL,
} from './fixtures';

// 목록이 열리면 입력 막대의 역할이 combobox로 바뀌므로 이름으로 찾는다.
const bar = (page: Page) => page.getByLabel('입력 막대');
const list = (page: Page) => page.getByRole('listbox');
/** four-pages.*: 쪽마다 10문단 "빛글 시험 {쪽}-{줄}". */
const P = (page: number, line: number) => `빛글 시험 ${page}-${line}`;

/** 저장된 파일을 다시 연 쪽 수와 문단 글이 기대와 같아질 때까지. */
async function expectFile(request: APIRequestContext, path: string, pageCount: number, paras: Record<number, string>): Promise<void> {
  await expect
    .poll(async () => {
      const f = await inspectFile(request, path);
      return { pageCount: f.pageCount, paras: Object.fromEntries(Object.keys(paras).map((i) => [i, f.paragraphs[Number(i)]])) };
    })
    .toEqual({ pageCount, paras });
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: ctrl+enter starts a new page, backspace takes it back, and the pages view follows`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagebreak-${ext}`);
    await openForEdit(page, theme, path);
    const original = (await inspectFile(request, path)).sha256;
    await expect(pageGlyph(page)).toHaveText('1/4');

    // 셋째 문단 "빛글 시험" 뒤에서 나눈다: 뒤 글이 둘째 쪽 맨 위로 간다.
    await clickGlyph(page, '험', { nth: 2 });
    await page.keyboard.press('Control+Enter');
    await expect(pageGlyph(page)).toHaveText(/\/5$/);
    await expectFile(request, path, 5, { 2: '빛글 시험', 3: ' 1-3', 4: P(1, 4) });
    await expect.poll(() => paperText(page, 0)).toMatch(/빛글시험$/);
    // 커서가 새 쪽 맨 위에 있다: 바로 치면 그 글 앞에 들어간다.
    await page.keyboard.type('Z');
    await expectFile(request, path, 5, { 3: 'Z 1-3' });
    await expect(pillState(page)).toHaveText(SAVED_PILL);

    // 모두 보기에 다섯 쪽이 놓인다. 거기서는 글쇠로 나누지 않는다.
    const scroller = page.locator('.scroller');
    for (let i = 0; i < 30 && (await scroller.getAttribute('data-view-mode')) !== 'grid'; i++) await page.keyboard.press('Control+-');
    await expect(scroller).toHaveAttribute('data-view-mode', 'grid');
    await expect(page.locator('.scroller .slot')).toHaveCount(5);
    await page.keyboard.press('Control+Enter');
    await expect(pageGlyph(page)).toHaveText(/\/5$/);
    await page.locator('.scroller .slot[data-page="1"]').click({ position: { x: 20, y: 20 } });
    await expect(scroller).toHaveAttribute('data-view-mode', 'single');

    // 새 쪽 맨 위에서 Backspace: 먼저 쪽 나눔만 없어지고(문단은 그대로), 한 번 더 누르면 앞 문단과 합쳐진다.
    await expect(editBox(page)).toBeAttached();
    await clickGlyph(page, 'Z', { side: 'before', index: 1 });
    await page.keyboard.press('Backspace');
    await expect(pageGlyph(page)).toHaveText(/\/4$/);
    await expectFile(request, path, 4, { 2: '빛글 시험', 3: 'Z 1-3' });
    await page.keyboard.press('Backspace');
    await expectFile(request, path, 4, { 2: '빛글 시험Z 1-3', 3: P(1, 4) });
    // 네 번 되돌리면(합치기·나눔 지우기·글·나누기) 원본 파일로 돌아온다.
    for (let i = 0; i < 4; i++) await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(original);
    await expect(pageGlyph(page)).toHaveText(/\/4$/);
  });

  test(`${ext}: /쪽나누기 splits at the caret and one undo restores the file`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `four-pages.${ext}`, `pagebreak-bar-${ext}`);
    await openForEdit(page, theme, path);
    const original = (await inspectFile(request, path)).sha256;
    // 문단 맨 앞이면 문단을 나누지 않고 그 문단부터 새 쪽이 된다.
    await clickGlyph(page, '빛', { nth: 4, side: 'before' });
    await bar(page).fill('/쪽');
    await expect(list(page).getByRole('option', { name: /쪽나누기/ })).toBeVisible();
    await bar(page).fill('/쪽나누기');
    await bar(page).press('Enter');
    await expect(pageGlyph(page)).toHaveText(/\/5$/);
    await expectFile(request, path, 5, { 3: P(1, 4), 4: P(1, 5), 5: P(1, 6) });
    // 편집면으로 초점이 돌아와 되돌리기 한 번이면 원본이다.
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(original);
  });

  test(`${ext}: before a locked paragraph the page breaks after the previous one, and inside it nothing happens`, async ({ page, request, theme }) => {
    // edit-locked.*: 문단 1 "빛글 시험 1-2"만 잠김.
    const path = await workCopy(request, `edit-locked.${ext}`, `pagebreak-locked-${ext}`);
    await openForEdit(page, theme, path);
    const before = await inspectFile(request, path);
    await clickGlyph(page, '험', { nth: 1 });
    await page.keyboard.press('Control+Enter');
    await expect(notice(page)).toHaveText('이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.');
    await settled(page);
    expect((await inspectFile(request, path)).sha256).toBe(before.sha256);

    await clickGlyph(page, '빛', { nth: 1, side: 'before' });
    await page.keyboard.press('Control+Enter');
    await expect(notice(page)).toContainText('앞 문단 끝에서 쪽을 나눴습니다');
    await expectFile(request, path, 2, { 0: P(1, 1), 1: '', 2: P(1, 2) });
    await expect(pillState(page)).toHaveText(SAVED_PILL);
  });

  test(`${ext}: inside a table cell /쪽나누기 changes nothing and says why`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-table.${ext}`, `pagebreak-cell-${ext}`);
    await openForEdit(page, theme, path);
    const before = await inspectFile(request, path);
    await clickGlyph(page, '3'); // "칸3" 끝
    await bar(page).fill('/쪽나누기');
    await bar(page).press('Enter');
    await expect(notice(page)).toHaveText('표 안에서는 쪽을 나눌 수 없습니다. 표 밖을 누르고 다시 나누세요.');
    await settled(page);
    expect(await inspectFile(request, path)).toEqual(before);
  });
}

test('마크다운 문서에서는 쪽나누기 명령이 보이지 않는다', async ({ page, theme }) => {
  await openDocs(page, theme, ['md-sample.md'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await bar(page).fill('/');
  await expect(list(page).getByRole('option').first()).toBeVisible();
  await expect(list(page).getByRole('option', { name: /쪽나누기/ })).toHaveCount(0);
});
