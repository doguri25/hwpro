// 글자·문단 모양(M3d): 단축키, 입력 막대의 명령 목록, 글자 도구, 스타일, 여러 문단, 표 칸, 잠긴 문단, 다음 글 모양,
// 한글 조합 중 굵게, 되돌리기·다시 하기, 저장 뒤 다시 열기.
// 장면마다 시험 문서(format.*, format-locked.*)의 사본(work/…)을 열고, 값은 **저장된 파일을 새로 열어** `doc_format`으로 읽어 확인한다
// (fixtures의 `savedFormat`). 화면의 지금 값(글자 도구의 눌림)은 같은 장면에서 따로 본다.
import type { APIRequestContext, Page } from '@playwright/test';
import {
  clickGlyph,
  cmd,
  docUrl,
  editBox,
  expect,
  glyphBox,
  inspectFile,
  notice,
  openDocId,
  openForEdit,
  savedFormat,
  screenState,
  paperSvg,
  test,
  workCopy,
  type FmtPos,
} from './fixtures';
import { WEB_URL } from './env';
import type { DocCatalog, FormatState } from '../src/lib/protocol';

/** format.hwp·format.hwpx의 글(testkit `format_fixture`): 문단 0 "첫 문단 글", 1 "하나둘셋넷다섯", 2 "둘째 문단 글", 3 "셋째 문단 글", 5 "다섯째 문단". */
const P0 = { start: { para: 0, offset: 0 }, end: { para: 0, offset: 6 } } as const;
const P1 = { start: { para: 1, offset: 0 }, end: { para: 1, offset: 7 } } as const;
const P0TO2 = { start: { para: 0, offset: 0 }, end: { para: 2, offset: 7 } } as const;
/** 칸 0의 첫 문단 "칸 첫째". */
const CELL0 = [{ control: 0, cell: 0, para: 0 }];
const CELL_P0 = { start: { para: 6, offset: 0, cell: CELL0 }, end: { para: 6, offset: 4, cell: CELL0 } } as const;

type Range = { start: FmtPos; end: FmtPos };

const fmt = (request: APIRequestContext, path: string, r: Range) => savedFormat(request, path, r.start, r.end);

/** 저장된 파일의 값이 `pick`한 것이 `want`가 될 때까지(자동 저장을 기다린다). */
async function expectSaved<T>(
  request: APIRequestContext,
  path: string,
  r: Range,
  pick: (s: FormatState) => T,
  want: T,
  message: string,
): Promise<void> {
  await expect
    .poll(
      async () => {
        try {
          return pick(await fmt(request, path, r));
        } catch (e) {
          // 쓸 글이 아직 저장되기 전이면 그 범위가 파일에 없다. 그것만 기다린다.
          if (String(e).includes('BAD_POSITION')) return undefined;
          throw e;
        }
      },
      { message },
    )
    .toEqual(want);
}

/**
 * 글쇠를 누르고 그 명령이 끝나 알림(읽어 주기 글)이 뜰 때까지 기다린다. 알림 글귀까지 확인하려고 글쇠마다 끝을
 * 기다린다(잇달아 눌러도 누른 차례대로 들어가는 것은 아래 「three shortcuts…」 장면이 본다).
 */
async function press(page: Page, combo: string, says: string): Promise<void> {
  await page.keyboard.press(combo);
  await expect(notice(page)).toContainText(says);
}

/** 글 `ch`(`nth`번째)가 있는 줄 전체를 고른다(줄 처음으로 가서 줄 끝까지 넓힌다). */
async function selectLine(page: Page, ch: string, nth = 0): Promise<void> {
  await clickGlyph(page, ch, { nth, side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
}

/** 시험 문서의 사본을 열고 값을 읽는 데 쓸 처음 값도 돌려준다. */
async function openFormat(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', file: string, scene: string) {
  const path = await workCopy(request, file, scene);
  await openForEdit(page, theme, path);
  return path;
}

const toolbar = (page: Page) => page.getByRole('toolbar', { name: '글자 도구' });
const toolBtn = (page: Page, name: string) => toolbar(page).getByRole('button', { name, exact: true });
/** 입력 막대(찾기 방식에서는 combobox 역할이 없으므로 이름표로 찾는다). */
const bar = (page: Page) => page.locator('input[aria-label="입력 막대"]');
const list = (page: Page) => page.getByTestId('command-list');

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: shortcuts bold italic underline size align`, async ({ page, request, theme }) => {
    const path = await openFormat(page, request, theme, `format.${ext}`, `fmt-keys-${ext}`);
    const before = await fmt(request, path, P0);
    expect(before.chars.bold).toBe(false);
    await selectLine(page, '첫');
    await press(page, 'Control+b', '굵게 켬');
    await press(page, 'Control+i', '기울임 켬');
    await press(page, 'Control+u', '밑줄 켬');
    await press(page, 'Alt+Shift+E', '크기 11pt'); // +1pt
    await press(page, 'Control+Shift+C', '가운데 정렬');
    await expectSaved(request, path, P0, (s) => [s.chars.bold, s.chars.italic, s.chars.underline], [true, true, true], '굵게·기울임·밑줄');
    await expectSaved(request, path, P0, (s) => s.chars.size, before.charsFirst.size + 100, '크기 +1pt');
    await expectSaved(request, path, P0, (s) => s.paras.align, 'center', '가운데');
    // 다른 문단은 그대로다.
    const p3 = await fmt(request, path, { start: { para: 3, offset: 0 }, end: { para: 3, offset: 7 } });
    expect(p3.chars.bold).toBe(false);
    expect(p3.paras.align).toBe(before.paras.align);
    // 같은 글쇠로 끈다(범위 전체가 켜져 있으니 끈다).
    await press(page, 'Control+b', '굵게 끔');
    await expectSaved(request, path, P0, (s) => s.chars.bold, false, '굵게 끄기');
  });
}

test('command list: alt+t lists paragraph commands only, ctrl+f then / runs /굵게 and /크기 14', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-list');
  await selectLine(page, '첫');
  // Alt+T: 막대가 `/`로 열리고 문단 명령만 보인다(글자 명령은 없다).
  await page.keyboard.press('Alt+t');
  await expect(bar(page)).toBeFocused();
  await expect(bar(page)).toHaveValue('/');
  await expect(list(page)).toBeVisible();
  await expect(list(page).getByRole('option', { name: /\/가운데/ })).toBeVisible();
  await expect(list(page).getByRole('option', { name: /\/굵게/ })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(list(page)).toHaveCount(0);

  // 막대를 열어(Ctrl+F) `/`부터 치면 모든 명령이 보이고, 이름 앞부분으로 거른다. Enter는 고른 줄을 실행하고 막대를 닫는다.
  await page.keyboard.press('Control+f');
  await expect(bar(page)).toBeFocused();
  // Ctrl+F는 고른 글을 따옴표와 함께 채워 주므로, 비우고 명령을 쓴다.
  await bar(page).fill('/굵');
  await expect(list(page).getByRole('option')).toHaveCount(1);
  await expect(list(page).getByRole('option').first()).toContainText('/굵게');
  await page.keyboard.press('Enter');
  await expect(bar(page)).toHaveValue('');
  await expect(editBox(page)).toBeFocused();
  await expectSaved(request, path, P0, (s) => s.chars.bold, true, '/굵게');

  // 인자를 쳐서 보낸다. 지금 선택은 그대로다.
  await page.keyboard.press('Control+f');
  await bar(page).fill('/크기 14');
  await page.keyboard.press('Enter');
  await expect(bar(page)).toHaveValue('');
  await expectSaved(request, path, P0, (s) => s.chars.size, 1400, '/크기 14');

  // 범위 밖 값은 알리고 문서를 바꾸지 않는다.
  await page.keyboard.press('Control+f');
  await bar(page).fill('/크기 5000');
  await page.keyboard.press('Enter');
  await expect(notice(page)).toHaveText('크기는 1pt부터 4096pt까지 넣을 수 있습니다.');
  await page.keyboard.press('Escape');
  expect((await fmt(request, path, P0)).chars.size).toBe(1400);
});

// 모양 단축키를 앞 명령이 끝나기 전에 잇달아 눌러도 모두 들어간다(모양 명령도 편집 세션의 의도 줄에서 누른 차례를 지킨다).
test('three shortcuts pressed back to back all apply', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-rapid');
  await selectLine(page, '첫');
  await page.keyboard.press('Control+b');
  await page.keyboard.press('Control+i');
  await page.keyboard.press('Control+u');
  await expectSaved(request, path, P0, (s) => [s.chars.bold, s.chars.italic, s.chars.underline], [true, true, true], '글쇠 셋을 잇달아');
});

test('char tool shows after a mouse drag, bold button, color row, esc closes the row, alt+l in and esc out', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-tool');
  const first = await glyphBox(page, '하');
  const last = await glyphBox(page, '셋');
  const y = first.y + first.h / 2;
  await page.mouse.move(first.x + 1, y);
  await page.mouse.down();
  await page.mouse.move((first.x + last.x) / 2, y, { steps: 3 });
  await page.mouse.move(last.x + last.w - 1, y, { steps: 3 });
  await page.mouse.up();
  await expect(toolbar(page)).toBeVisible();
  const four = { start: { para: 1, offset: 0 }, end: { para: 1, offset: 4 } };
  await expect(toolBtn(page, '굵게')).toHaveAttribute('aria-pressed', 'false');

  // 굵게: 마우스로 눌러도 편집면의 초점과 선택이 남는다.
  await toolBtn(page, '굵게').click();
  await expectSaved(request, path, four, (s) => s.chars.bold, true, '도구의 굵게');
  await expect(toolBtn(page, '굵게')).toHaveAttribute('aria-pressed', 'true');
  await expect(editBox(page)).toBeFocused();
  expect((await fmt(request, path, { start: { para: 1, offset: 4 }, end: { para: 1, offset: 7 } })).chars.bold).toBe(false);

  // 색 줄: 열고 Esc로 닫으면 도구는 남는다. 다시 열어 빨강을 고르면 색 줄이 닫히고 색이 입힌다.
  await toolBtn(page, '색').click();
  await expect(toolBtn(page, '빨강')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(toolBtn(page, '빨강')).toHaveCount(0);
  await expect(toolbar(page)).toBeVisible();
  await toolBtn(page, '색').click();
  await toolBtn(page, '빨강').click();
  await expect(toolBtn(page, '빨강')).toHaveCount(0);
  await expectSaved(request, path, four, (s) => s.chars.color?.toLowerCase(), '#ff0000', '도구의 색');

  // Alt+L로 도구에 들어가고 Esc로 편집면으로 나온다.
  await page.keyboard.press('Alt+l');
  await expect(toolBtn(page, '굵게')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(editBox(page)).toBeFocused();
  await expect(toolbar(page)).toBeVisible();
});

test('style: F6 opens the style list and picking one styles the caret paragraph', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-style');
  const catalog = await cmd<DocCatalog>(request, 'doc_catalog', { docId: await openDocId(request) });
  const before = await fmt(request, path, P0);
  const target = catalog.styles.find((s) => s.id !== before.style && s.name !== '바탕글') ?? catalog.styles[1];
  expect(target, '문서에 고를 스타일이 있다').toBeTruthy();
  await clickGlyph(page, '첫', { side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('F6');
  await expect(bar(page)).toBeFocused();
  await expect(bar(page)).toHaveValue('/스타일 ');
  await expect(list(page)).toBeVisible();
  const row = list(page).locator(`[data-id="arg:스타일:${target.name}"]`);
  await expect(row).toBeAttached();
  await row.click();
  await expectSaved(request, path, P0, (s) => s.style, target.id, '스타일 번호');
  // 다음 문단은 그대로다.
  expect((await fmt(request, path, P1)).style).toBe(before.style);
  await expect(bar(page)).toHaveValue('');
});

test('multi paragraph: center three paragraphs, one undo restores them all', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-multi');
  const before = await fmt(request, path, P0TO2);
  expect(before.paras.align, '처음에는 세 문단의 정렬이 같다').not.toBeNull();
  expect(before.paras.align).not.toBe('center');
  await clickGlyph(page, '첫', { side: 'before' });
  await page.keyboard.press('Shift+ArrowDown');
  await page.keyboard.press('Shift+ArrowDown');
  await page.keyboard.press('Shift+End');
  await page.keyboard.press('Control+Shift+C');
  await expectSaved(request, path, P0TO2, (s) => s.paras.align, 'center', '세 문단 가운데');
  expect((await fmt(request, path, { start: { para: 3, offset: 0 }, end: { para: 3, offset: 7 } })).paras.align).toBe(before.paras.align);
  await page.keyboard.press('Control+z');
  await expectSaved(request, path, P0TO2, (s) => s.paras.align, before.paras.align, '되돌리기 한 번에 세 문단');
});

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: inside a table cell`, async ({ page, request, theme }) => {
    const path = await openFormat(page, request, theme, `format.${ext}`, `fmt-cell-${ext}`);
    await selectLine(page, '첫', 1); // 칸 "칸 첫째"(두 번째 '첫')
    await press(page, 'Control+b', '굵게 켬');
    await press(page, 'Control+Shift+R', '오른쪽 정렬');
    await expectSaved(request, path, CELL_P0, (s) => s.chars.bold, true, '칸 안 굵게');
    await expectSaved(request, path, CELL_P0, (s) => s.paras.align, 'right', '칸 안 오른쪽');
    // 같은 칸의 다음 문단과 본문 문단 0은 그대로다.
    const cell1 = [{ control: 0, cell: 0, para: 1 }];
    const next = await fmt(request, path, { start: { para: 6, offset: 0, cell: cell1 }, end: { para: 6, offset: 4, cell: cell1 } });
    expect(next.chars.bold).toBe(false);
    expect(next.paras.align).not.toBe('right');
    expect((await fmt(request, path, P0)).chars.bold).toBe(false);
  });
}

test('locked paragraphs in the range are skipped and the notice says how many', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format-locked.hwp', 'fmt-locked');
  const whole = (para: number): Range => ({ start: { para, offset: 0 }, end: { para, offset: 9 } });
  await clickGlyph(page, '빛', { side: 'before' });
  await page.keyboard.press('Shift+ArrowDown');
  await page.keyboard.press('Shift+ArrowDown');
  await page.keyboard.press('Shift+End');
  await page.keyboard.press('Control+b');
  await expect(notice(page)).toContainText('잠긴 문단 1개는 그대로 두었습니다.');
  await expectSaved(request, path, whole(0), (s) => s.chars.bold, true, '열린 문단 0');
  await expectSaved(request, path, whole(2), (s) => s.chars.bold, true, '열린 문단 2');
  expect((await fmt(request, path, whole(1))).chars.bold, '잠긴 문단 1').toBe(false);
});

// 커서만 있을 때 Ctrl+B 바로 뒤에 친 글도 글자마다 굵다: 단축키의 지금 값 묻기가 끝날 때까지 친 글은 의도 줄에서 기다렸다가
// 다음 글 모양을 싣고 들어간다. 아래 장면은 알림("굵게 켬")을 기다린 뒤 친다.
test('caret bold then type right away: every letter is bold', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-pending-fast');
  await clickGlyph(page, '글');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Control+b');
  await page.keyboard.type('abc');
  await expectSaved(request, path, { start: { para: 0, offset: 6 }, end: { para: 0, offset: 9 } }, (s) => s.chars.bold, true, '바로 친 글 굵게');
});

test('caret bold then type: the next text is bold, and turning it off lasts past enter', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-pending');
  await clickGlyph(page, '글'); // 문단 0 "첫 문단 글"의 끝
  await expect(editBox(page)).toBeFocused();
  await press(page, 'Control+b', '굵게 켬');
  await page.keyboard.type('abc');
  const abc = { start: { para: 0, offset: 6 }, end: { para: 0, offset: 9 } };
  await expectSaved(request, path, abc, (s) => s.chars.bold, true, '친 글 굵게');
  expect((await fmt(request, path, P0)).chars.bold, '앞의 글').toBe(false);
  // Enter 뒤에도 굵다. 끄고 Enter를 치면 그다음 문단에 친 글은 굵지 않다.
  await page.keyboard.press('Enter');
  await page.keyboard.type('y');
  await press(page, 'Control+b', '굵게 끔');
  await page.keyboard.press('Enter');
  await page.keyboard.type('z');
  await expect.poll(async () => (await savedText(request, path)).slice(0, 3)).toEqual(['첫 문단 글abc', 'y', 'z']);
  const at = (para: number) => ({ start: { para, offset: 0 }, end: { para, offset: 1 } });
  expect((await fmt(request, path, at(1))).chars.bold, '이어 친 문단').toBe(true);
  expect((await fmt(request, path, at(2))).chars.bold, '끄고 친 문단').toBe(false);
});

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 굵은 제목 끝에서 굵게를 끄고 Enter를 친 다음 붙인 글은 굵지 않다`, async ({ page, request, context, theme }) => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
    const path = await openFormat(page, request, theme, `format.${ext}`, `fmt-pending-paste-${ext}`);
    await selectLine(page, '첫');
    await press(page, 'Control+b', '굵게 켬');
    await page.keyboard.press('End');
    await press(page, 'Control+b', '굵게 끔');
    await page.keyboard.press('Enter');
    await page.evaluate(() => navigator.clipboard.writeText('본문\n둘째\n셋째'));
    await page.keyboard.press('Control+v');
    await page.keyboard.type('z');
    await expect.poll(async () => (await savedText(request, path)).slice(0, 5)).toEqual(['첫 문단 글', '본문', '둘째', '셋째z', '하나둘셋넷다섯']);
    const bold = async (para: number, to: number) => (await fmt(request, path, { start: { para, offset: 0 }, end: { para, offset: to } })).chars.bold;
    expect([await bold(0, 6), await bold(1, 2), await bold(2, 2), await bold(3, 3)]).toEqual([true, false, false, false]);
    // 되돌리기 두 번(이어 친 글, 붙인 것)이면 빈 문단으로 돌아온다.
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await savedText(request, path)).slice(0, 3)).toEqual(['첫 문단 글', '', '하나둘셋넷다섯']);
  });
}

test('ime then bold: ctrl+b during a composition commits it once, the next text is bold', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-ime');
  await clickGlyph(page, '글');
  await expect(editBox(page)).toBeFocused();
  const s = await page.context().newCDPSession(page);
  for (const t of ['ㅎ', '하']) await s.send('Input.imeSetComposition', { text: t, selectionStart: t.length, selectionEnd: t.length });
  await press(page, 'Control+b', '굵게 켬');
  // 조합 글 "하"는 한 번만 들어가고 굵지 않다. 뒤에 치는 글이 굵다.
  await expect.poll(async () => (await savedText(request, path))[0]).toBe('첫 문단 글하');
  await page.keyboard.type('x');
  await expect.poll(async () => (await savedText(request, path))[0]).toBe('첫 문단 글하x');
  await expectSaved(request, path, { start: { para: 0, offset: 7 }, end: { para: 0, offset: 8 } }, (st) => st.chars.bold, true, '조합 뒤 친 글');
  expect((await fmt(request, path, { start: { para: 0, offset: 6 }, end: { para: 0, offset: 7 } })).chars.bold).toBe(false);
  await s.detach();
});

async function savedText(request: APIRequestContext, path: string): Promise<string[]> {
  return (await inspectFile(request, path)).paragraphs;
}

test('undo and redo of a format', async ({ page, request, theme }) => {
  const path = await openFormat(page, request, theme, 'format.hwp', 'fmt-undo');
  await selectLine(page, '첫');
  await page.keyboard.press('Control+b');
  await expectSaved(request, path, P0, (s) => s.chars.bold, true, '굵게');
  await page.keyboard.press('Control+z');
  await expectSaved(request, path, P0, (s) => s.chars.bold, false, '되돌리기');
  await page.keyboard.press('Control+Shift+z');
  await expectSaved(request, path, P0, (s) => s.chars.bold, true, '다시 하기');
});

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: save and reopen keeps the values`, async ({ page, request, theme }) => {
    const path = await openFormat(page, request, theme, `format.${ext}`, `fmt-reopen-${ext}`);
    const before = await fmt(request, path, P1);
    await selectLine(page, '하');
    await press(page, 'Control+b', '굵게 켬');
    await press(page, 'Alt+Shift+E', '크기 11pt');
    await press(page, 'Control+Shift+R', '오른쪽 정렬');
    await expectSaved(request, path, P1, (s) => [s.chars.bold, s.chars.size, s.paras.align], [true, before.charsFirst.size + 100, 'right'], '저장된 값');

    // 화면으로 다시 연다: 같은 파일을 새로 열면 글자 도구의 굵게가 눌려 있다.
    await page.goto(docUrl(theme, [path], { effects: 'plain' }));
    await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
    await expect(paperSvg(page).locator('text').first()).toBeAttached();
    await selectLine(page, '하');
    await expect(toolbar(page)).toBeVisible();
    await expect(toolBtn(page, '굵게')).toHaveAttribute('aria-pressed', 'true');
    await expect(page.locator('p.note')).not.toHaveClass(/\bon\b/);
  });
}
