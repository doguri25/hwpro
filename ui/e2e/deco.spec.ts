// 한글 문서의 취소선과 형광펜: 글쇠·막대 명령·후보 목록, 다음 글 모양, 조합 중 글쇠, 표 칸, 되돌리기, 저장 뒤 다시 읽기.
// 값은 저장된 파일을 새로 열어 읽는다(`savedFormat`). `BITGEUL_SHOT_DIR`가 있으면 두 테마의 그림을 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { WEB_URL } from './env';
import { clickGlyph, editBox, expect, inspectFile, notice, openForEdit, paperHas, paperSel, savedFormat, test, workCopy, type FmtPos } from './fixtures';
import type { CharMix } from '../src/lib/protocol';

type Range = { start: FmtPos; end: FmtPos };
/** 문단 0 "첫 문단 글", 칸 0의 첫 문단 "칸 첫째". */
const P0: Range = { start: { para: 0, offset: 0 }, end: { para: 0, offset: 6 } };
const cell = [{ control: 0, cell: 0, para: 0 }];
const CELL: Range = { start: { para: 6, offset: 0, cell }, end: { para: 6, offset: 4, cell } };

const bar = (page: Page) => page.locator('input[aria-label="입력 막대"]');
const rows = (page: Page) => page.getByTestId('command-list').getByRole('option');

async function expectSaved(request: APIRequestContext, path: string, r: Range, want: Partial<CharMix>, message: string): Promise<void> {
  await expect
    .poll(
      async () => {
        try {
          return (await savedFormat(request, path, r.start, r.end)).chars;
        } catch (e) {
          if (String(e).includes('BAD_POSITION')) return undefined; // 쓸 글이 아직 저장되기 전
          throw e;
        }
      },
      { message },
    )
    .toMatchObject(want);
}

async function selectLine(page: Page, ch: string, nth = 0): Promise<void> {
  await clickGlyph(page, ch, { nth, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
}

/** 막대에 명령을 쳐서 보내고 알림을 확인한다. */
async function command(page: Page, text: string, says: string): Promise<void> {
  await page.keyboard.press('Control+f');
  await expect(bar(page)).toBeFocused();
  await bar(page).fill(text);
  await page.keyboard.press('Enter');
  await expect(notice(page)).toHaveText(says);
}

const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: strike by key, highlighter by command, off again, undo`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `format.${ext}`, `deco-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    await expectSaved(request, path, P0, { strike: false, shade: 'none' }, '처음');
    await selectLine(page, '첫');
    await page.keyboard.press('Control+Shift+X');
    await expect(notice(page)).toHaveText('취소선 켬');
    await expectSaved(request, path, P0, { strike: true, shade: 'none' }, '취소선');
    await command(page, '/형광펜 노랑', '형광펜 노랑');
    await expectSaved(request, path, P0, { strike: true, shade: '#ffff00' }, '형광펜');
    await expect.poll(() => paperHas(page, '#ffff00')).toBe(true);

    // 목록이 지금 값을 보인다.
    await page.keyboard.press('Control+f');
    await bar(page).fill('/');
    await expect(rows(page).filter({ hasText: '/취소선' })).toContainText('켬');
    await expect(rows(page).filter({ hasText: '/형광펜' })).toContainText('노랑');
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');

    // 잘못 적으면 까닭만 말하고 그대로 둔다. 막대는 고쳐 쓰도록 남는다.
    await command(page, '/형광펜 검정', '형광펜 색은 노랑·연두·하늘·분홍·주황·회색이나 #rrggbb로 적어 주세요. 검정과 흰색은 쓸 수 없습니다.');
    await expect(bar(page)).toHaveValue('/형광펜 검정');
    await bar(page).fill('/형광펜 없음');
    await page.keyboard.press('Enter');
    await expect(notice(page)).toHaveText('형광펜을 지웠습니다.');
    await expectSaved(request, path, P0, { strike: true, shade: 'none' }, '형광펜 없음');
    await command(page, '/형광펜 없음', '지울 형광펜이 없습니다.');
    await command(page, '/취소선', '취소선 끔');
    await expectSaved(request, path, P0, { strike: false, shade: 'none' }, '취소선 끔');

    // 지울 것이 없던 명령은 기록에 없다: 두 번 되돌리면 형광펜이 돌아온다.
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expectSaved(request, path, P0, { strike: true, shade: '#ffff00' }, '되돌리기 두 번');
  });
}

test('copied with its look, struck and painted text stays so where it is pasted', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  const path = await workCopy(request, 'format.hwpx', `deco-rich-${theme}`);
  await openForEdit(page, theme, path);
  await selectLine(page, '첫');
  await page.keyboard.press('Control+Shift+X');
  await expect(notice(page)).toHaveText('취소선 켬');
  await command(page, '/형광펜 연두', '형광펜 연두');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Control+c');
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe('첫 문단 글');
  await clickGlyph(page, '째');
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Control+Alt+v');
  await page.keyboard.type('ab');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[3]).toBe('첫 문단 글ab');
  const at = (offset: number): FmtPos => ({ para: 3, offset });
  const { shade } = (await savedFormat(request, path, P0.start, P0.end)).chars;
  expect(shade).toMatch(/^#/);
  await expectSaved(request, path, { start: at(0), end: at(6) }, { strike: true, shade }, '붙인 글');
  await expectSaved(request, path, { start: at(6), end: at(8) }, { strike: false, shade: 'none' }, '이어 친 글');
  await shot(page, `deco-rich-${theme}`);
});

test('typing "/형광펜 " lists the colours and picking one paints the selection in a cell', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `deco-cell-${theme}`);
  await openForEdit(page, theme, path);
  await selectLine(page, '첫', 1); // 칸 "칸 첫째"
  await page.keyboard.press('Control+f');
  await bar(page).fill('/형광펜 ');
  await expect(rows(page)).toHaveCount(7);
  await expect(rows(page).last()).toContainText('없음');
  await shot(page, `deco-list-${theme}`);
  await rows(page).filter({ hasText: '하늘' }).click();
  await expect(notice(page)).toHaveText('형광펜 하늘');
  await expect(bar(page)).toHaveValue('');
  await expectSaved(request, path, CELL, { shade: '#bfe3ff' }, '칸 안 형광펜');
  await expectSaved(request, path, P0, { shade: 'none' }, '본문은 그대로');
});

test('with only a caret the next text gets the highlighter', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `deco-pending-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '글');
  await expect(editBox(page)).toBeFocused();
  await command(page, '/형광펜 없음', '커서 자리에는 지울 형광펜이 없습니다. 지울 글을 골라 주세요.');
  await expect(bar(page)).toHaveValue('/형광펜 없음');
  await command(page, '/형광펜 분홍', '형광펜 분홍');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('abc');
  await expectSaved(request, path, { start: { para: 0, offset: 6 }, end: { para: 0, offset: 9 } }, { shade: '#ffcfe1' }, '친 글');
  await expectSaved(request, path, P0, { shade: 'none' }, '앞의 글');

  // 칠한 글 안에 커서만 두고 지우면 그 칠만 지워지고 커서는 그 자리에 있다.
  await page.keyboard.press('ArrowLeft');
  await command(page, '/형광펜 없음', '형광펜을 지웠습니다.');
  await expectSaved(request, path, { start: { para: 0, offset: 0 }, end: { para: 0, offset: 9 } }, { shade: 'none' }, '이어진 칠');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('d');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[0]).toBe('첫 문단 글abdc');
});

test('looks chosen for several picked cells go into every one of them, and off again', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `deco-cells-${theme}`);
  await openForEdit(page, theme, path);
  const inCell = (cell: number, para: number, end: number): Range => {
    const at = [{ control: 0, cell, para }];
    return { start: { para: 6, offset: 0, cell: at }, end: { para: 6, offset: end, cell: at } };
  };
  // 칸 0("칸 첫째"…)·칸 1("칸2")·칸 2·칸 3: 커서는 칸 0에 있고 네 칸을 고른다.
  const cells: Range[] = [inCell(0, 0, 4), inCell(0, 2, 4), inCell(1, 0, 2), inCell(2, 0, 2), inCell(3, 0, 2)];
  const all = async (want: Partial<CharMix>, message: string) => {
    for (const r of cells) await expectSaved(request, path, r, want, `${message} ${JSON.stringify(r.start.cell)}`);
  };
  const picked = page.getByTestId('table-cell-sel');
  /** 명령 목록에 보이는 지금 값을 확인하고 그 줄을 고른다. */
  const pickRow = async (name: string, now: string, says: string) => {
    await page.keyboard.press('Control+f');
    await bar(page).fill(`/${name}`);
    await expect(rows(page).first().locator('.value')).toHaveText(now);
    await shot(page, `deco-cells-list-${theme}`);
    await rows(page).first().click();
    await expect(notice(page)).toHaveText(says);
    await expect(picked).toHaveCount(4);
  };
  // 커서 칸은 이미 굵다: 네 칸을 고르면 '여러 값'이고 켜는 쪽으로 간다.
  await selectLine(page, '첫', 1);
  await page.keyboard.press('Control+b');
  await expect(notice(page)).toHaveText('굵게 켬');
  await clickGlyph(page, '첫', { nth: 1, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('F5');
  await expect(picked).toHaveCount(1);
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowDown');
  await expect(picked).toHaveCount(4);
  await command(page, '/형광펜 연두', '형광펜 연두');
  await all({ shade: '#cdf2e4' }, '형광펜');
  await expect(picked).toHaveCount(4);
  await pickRow('굵게', '여러 값', '굵게 켬');
  await all({ shade: '#cdf2e4', bold: true }, '굵게');
  await shot(page, `deco-cells-${theme}`);
  await pickRow('굵게', '켬', '굵게 끔');
  await command(page, '/형광펜 없음', '형광펜을 지웠습니다.');
  await all({ shade: 'none', bold: false }, '끔');
  await expect(picked).toHaveCount(4);
  // 하나씩 되돌아온다: 지운 형광펜이 네 칸에 한꺼번에.
  await page.keyboard.press('Control+z');
  await all({ shade: '#cdf2e4', bold: false }, '되돌리기');
  await expectSaved(request, path, P0, { shade: 'none', bold: false }, '본문은 그대로');
});

test('emptying picked cells leaves the caret in its own cell', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `deco-empty-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '첫', { nth: 1, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  for (const key of ['F5', 'Shift+ArrowRight', 'Shift+ArrowDown']) await page.keyboard.press(key);
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(4);
  await page.keyboard.press('Delete');
  await page.keyboard.type('xy');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs.filter((t) => /칸|xy/.test(t))).toEqual(['xy']);
  await expectSaved(request, path, { start: CELL.start, end: { ...CELL.end, offset: 2 } }, { bold: false }, '커서 칸의 글');
});

test('emptying a cell picked with the arrow keys puts the typing in it', async ({ page, request, context, theme }) => {
  // 클립보드에 쓰지 못하면 잘라내기는 지우지 않는다.
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  const path = await workCopy(request, 'format.hwp', `deco-next-${theme}`);
  await openForEdit(page, theme, path);
  // 커서는 첫 칸의 글 가운데다.
  await clickGlyph(page, '첫', { nth: 1, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  const cells = async () => (await inspectFile(request, path)).paragraphs.filter((t) => /칸|xy|zw/.test(t));
  const was = await cells();
  expect(was).toEqual(expect.arrayContaining(['칸 첫째', '칸3', '칸4']));
  for (const key of ['F5', 'ArrowDown', 'Delete']) await page.keyboard.press(key);
  await page.keyboard.type('xy');
  await expect.poll(cells).toEqual(was.map((t) => (t === '칸3' ? 'xy' : t)));
  for (const key of ['F5', 'ArrowRight', 'Control+x']) await page.keyboard.press(key);
  await expect.poll(cells).toEqual(was.filter((t) => t !== '칸4').map((t) => (t === '칸3' ? 'xy' : t)));
  await page.keyboard.type('zw');
  await expect.poll(cells).toEqual(was.map((t) => (t === '칸3' ? 'xy' : t === '칸4' ? 'zw' : t)));
  await shot(page, `cells-next-${theme}`);
});

test('picked cells stay picked while the view is pages away', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `deco-far-${theme}`);
  await openForEdit(page, theme, path);
  const view = page.locator('.scroller');
  // 표 뒤에 쪽을 여럿 둔다.
  await clickGlyph(page, '첫', { nth: 0, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Control+End');
  for (let i = 0; i < 5; i++) {
    await page.keyboard.type('z');
    await page.keyboard.press('Control+Enter');
  }
  await expect.poll(async () => (await inspectFile(request, path)).pageCount).toBeGreaterThan(5);
  await view.evaluate((el) => (el.scrollTop = 0));
  await clickGlyph(page, '첫', { nth: 1, side: 'before' });
  await page.keyboard.press('F5');
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(2);
  await view.evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(page.locator(paperSel(5))).toBeVisible();
  await expect(page.locator(paperSel(0))).toHaveCount(0);
  const at = [{ control: 0, cell: 1, para: 0 }];
  const second: Range = { start: { para: 6, offset: 0, cell: at }, end: { para: 6, offset: 2, cell: at } };
  for (const on of [true, false, true]) {
    await page.keyboard.press('Control+b');
    await expect(notice(page)).toHaveText(`굵게 ${on ? '켬' : '끔'}`);
    for (const c of [CELL, second]) await expectSaved(request, path, c, { bold: on }, `굵게 ${on}`);
  }
  await expect(page.locator(paperSel(0))).toHaveCount(0);
  await view.evaluate((el) => (el.scrollTop = 0));
  await expect(page.locator(paperSel(0))).toBeVisible();
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(2);
});

test('a table whose cells take only text shuts the style row, not the others', async ({ page, request, theme }) => {
  const list = async (name: string, picture = '') => {
    await page.keyboard.press('Control+f');
    await bar(page).fill(`/${name}`);
    const row = rows(page).filter({ hasText: `/${name}` }).first();
    await expect(row).toBeVisible();
    const shut = await row.getAttribute('aria-disabled');
    if (picture) await shot(page, picture);
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    return shut === 'true';
  };
  await openForEdit(page, theme, await workCopy(request, 'edit-inner.hwp', `deco-style-${theme}`));
  await clickGlyph(page, '2', { side: 'before' }); // 칸 "칸2"
  await expect(editBox(page)).toBeFocused();
  await expect.poll(() => list('스타일', `deco-style-${theme}`)).toBe(true);
  expect(await list('굵게')).toBe(false);
  await openForEdit(page, theme, await workCopy(request, 'format.hwp', `deco-style-open-${theme}`));
  await clickGlyph(page, '첫', { nth: 1, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await expect.poll(() => list('스타일')).toBe(false);
});

test('ctrl+shift+x during a hangul composition keeps the last syllable and strikes only the next text', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `deco-ime-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '글');
  await expect(editBox(page)).toBeFocused();
  const s = await page.context().newCDPSession(page);
  for (const t of ['ㅎ', '하', '한']) await s.send('Input.imeSetComposition', { text: t, selectionStart: t.length, selectionEnd: t.length });
  await page.keyboard.press('Control+Shift+X');
  await expect(notice(page)).toHaveText('취소선 켬');
  const first = async () => (await inspectFile(request, path)).paragraphs[0];
  await expect.poll(first).toBe('첫 문단 글한');
  await page.keyboard.type('x');
  await expect.poll(first).toBe('첫 문단 글한x');
  await expectSaved(request, path, { start: { para: 0, offset: 7 }, end: { para: 0, offset: 8 } }, { strike: true }, '뒤에 친 글');
  await expectSaved(request, path, { start: { para: 0, offset: 0 }, end: { para: 0, offset: 7 } }, { strike: false }, '조합하던 글자까지');
  await s.detach();
});

test('all six colours stay readable on the paper', async ({ page, request, theme }) => {
  test.skip(!process.env.BITGEUL_SHOT_DIR, '그림을 남길 때만');
  await openForEdit(page, theme, await workCopy(request, 'format.hwp', `deco-shot-${theme}`));
  const spots: [string, number, string][] = [['첫', 0, '노랑'], ['하', 0, '연두'], ['둘', 1, '하늘'], ['셋', 1, '분홍'], ['다', 1, '주황'], ['첫', 1, '회색']];
  for (const [ch, nth, name] of spots) {
    await selectLine(page, ch, nth);
    await command(page, `/형광펜 ${name}`, `형광펜 ${name}`);
  }
  await selectLine(page, '둘', 1);
  await page.keyboard.press('Control+Shift+X');
  await expect(notice(page)).toHaveText('취소선 켬');
  // 고른 띠가 색을 덮지 않게 다른 줄에 커서를 두고, 견주어 볼 띠 하나는 남긴다(칸 "칸 둘째").
  await selectLine(page, '둘', 2);
  await page.keyboard.press('Escape');
  await shot(page, `deco-paper-${theme}`);
});
