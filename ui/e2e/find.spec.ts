// 찾기·바꾸기: 입력 막대에 따옴표로 찾고(차례 옮기기·감싸 돌기·Esc), "찾을 말" "바꿀 말"로 미리 본 곳만 한 번에 바꾸고
// 되돌리기 한 번에 모두 돌아오는지, Mod+F, 먼 곳 보이기, 탭마다 따로인 찾기, 보기만 문서, 표 칸, 미리 보기 중 누르기,
// 찾는 중 고치기, 조합 중 Enter.
// 바꾼 뒤 확인은 화면 글이 아니라 저장된 파일(dev_inspect_file)로 한다.
import type { APIRequestContext, CDPSession, Page } from '@playwright/test';
import {
  cdpKey,
  clickGlyph,
  editBox,
  expect,
  glyphBox,
  inspectFile,
  notice,
  openDocs,
  openForEdit,
  paperSvg,
  paperText,
  pillState,
  settled,
  test,
  workCopy,
  SAVED_PILL,
} from './fixtures';

/** edit-locked.*·four-pages.*: 문단마다 "빛글 시험 {쪽}-{줄}". `word`로 "시험" 자리를 바꾼 글. */
const P = (word: string, page: number, line: number) => `빛글 ${word} ${page}-${line}`;
/** edit-locked.*: 1쪽 10문단, 문단 1만 잠김. */
const LOCKED_DOC = Array.from({ length: 10 }, (_, i) => P('시험', 1, i + 1));

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const count = (page: Page) => page.getByTestId('find-count');
const live = (page: Page) => page.getByTestId('find-live');
const marks = (page: Page) => page.getByTestId('find-mark');

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

async function fileParas(request: APIRequestContext, path: string): Promise<string[]> {
  return (await inspectFile(request, path)).paragraphs;
}

/** 막대 글을 바꾸고 막대에 초점이 있게 한다(fill은 초점을 옮긴다). */
async function typeBar(page: Page, text: string): Promise<void> {
  await bar(page).fill(text);
  await expect(bar(page)).toBeFocused();
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: find counts, steps and wraps`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-locked.${ext}`, `find-step-${ext}`);
    await openForEdit(page, theme, path);
    await typeBar(page, '"시험');
    await expect(count(page)).toHaveText('1 / 10');
    await expect(marks(page)).toHaveCount(10);
    await expect(page.locator('.find-mark.current')).toHaveCount(1);
    await expect(page.locator('.find-mark.current')).toHaveAttribute('data-index', '0');
    await bar(page).press('Enter');
    await expect(count(page)).toHaveText('2 / 10');
    await expect(live(page)).toHaveText('2번째, 모두 10곳');
    await bar(page).press('Shift+Enter');
    await expect(count(page)).toHaveText('1 / 10');
    await bar(page).press('Shift+Enter');
    await expect(count(page)).toHaveText('10 / 10');
    await expect(live(page)).toHaveText('10번째, 모두 10곳');
    await expect(page.locator('.find-mark.current')).toHaveAttribute('data-index', '9');
    // 끝에서 다음은 처음으로 돈다. 막대 오른쪽 단추도 다음 찾기다.
    await page.getByRole('button', { name: '다음 찾기' }).click();
    await expect(count(page)).toHaveText('1 / 10');

    await typeBar(page, '"없는말');
    await expect(count(page)).toHaveText('없음');
    await expect(live(page)).toHaveText('찾은 곳이 없습니다.');
    await expect(marks(page)).toHaveCount(0);

    await typeBar(page, '"시험');
    await expect(count(page)).toHaveText('1 / 10');
    await bar(page).press('Escape');
    await expect(bar(page)).toHaveValue('');
    await expect(marks(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
  });

  test(`${ext}: replace all skips locked and excluded, one undo brings all back`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-locked.${ext}`, `find-replace-${ext}`);
    await openForEdit(page, theme, path);
    expect(await fileParas(request, path)).toEqual(LOCKED_DOC);
    await typeBar(page, '"시험" "검사"');
    await expect(page.locator('.chip', { hasText: '바꾸기' })).toBeVisible();
    await expect(marks(page)).toHaveCount(10);
    await expect(page.locator('.find-mark.locked')).toHaveCount(1);
    await expect(page.locator('.find-mark.locked')).toHaveAttribute('data-index', '1');
    // 바뀔 곳마다 취소선, 잠긴 곳에는 없다.
    await expect(page.locator('.find-strike')).toHaveCount(9);
    // 잠기지 않은 둘째 곳 = 문단 2를 뺀다.
    const third = page.locator('[data-testid="find-mark"]:not(.locked)').nth(1);
    await expect(third).toHaveAttribute('data-index', '2');
    await third.click();
    await expect(page.locator('.find-mark.excluded')).toHaveCount(1);
    await expect(page.locator('.find-mark.excluded')).toHaveAttribute('data-index', '2');
    await expect(page.locator('.find-strike')).toHaveCount(8);
    await expect(bar(page)).toBeFocused();

    await bar(page).press('Enter');
    await expect(notice(page)).toHaveText('8곳을 바꿨습니다. 잠긴 1곳은 그대로입니다.');
    await expect(bar(page)).toHaveValue('');
    await expect(marks(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
    const want = LOCKED_DOC.map((t, i) => (i === 1 || i === 2 ? t : P('검사', 1, i + 1)));
    await expect.poll(() => fileParas(request, path), { message: '바꾼 파일' }).toEqual(want);
    await expect(pillState(page)).toHaveText(SAVED_PILL);

    // 되돌리기 한 번에 모두.
    await page.keyboard.press('Control+z');
    await expect.poll(() => fileParas(request, path), { message: '되돌린 파일' }).toEqual(LOCKED_DOC);
    await settled(page);
  });

  test(`${ext}: finds and replaces text inside table cells`, async ({ page, request, theme }) => {
    // edit-table.*: "표 앞 문단", 2×2 표(칸 "칸1"(+ 안쪽 표 "안칸")·"칸2"·"칸3"·"칸4"), "표 뒤 문단".
    const path = await workCopy(request, `edit-table.${ext}`, `find-cell-${ext}`);
    await openForEdit(page, theme, path);
    const before = await fileParas(request, path);
    expect(before).toEqual(expect.arrayContaining(['칸1', '칸2', '칸3', '칸4', '안칸']));
    await typeBar(page, '"칸');
    await expect(count(page)).toHaveText('1 / 5');
    await expect(marks(page)).toHaveCount(5);
    await expect(page.locator('.find-mark.locked')).toHaveCount(0);

    await typeBar(page, '"칸" "셀"');
    await expect(page.locator('.find-strike')).toHaveCount(5);
    await bar(page).press('Enter');
    await expect(notice(page)).toHaveText('5곳을 바꿨습니다.');
    const want = before.map((t) => (['칸1', '칸2', '칸3', '칸4', '안칸'].includes(t) ? t.replace('칸', '셀') : t));
    await expect.poll(() => fileParas(request, path), { message: '바꾼 파일' }).toEqual(want);

    await page.keyboard.press('Control+z');
    await expect.poll(() => fileParas(request, path), { message: '되돌린 파일' }).toEqual(before);
    await settled(page);
  });
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 머리말·꼬리말·각주까지 한 번에 바꾸고, 이어 친 글은 있던 자리에 들어간다`, async ({ page, request, theme }) => {
    // wide.*: 세 쪽, 문단마다 "빛글 시험 …", 모든 쪽에 "시험 머리말"·"시험 꼬리말", 첫 쪽에 각주 둘("시험 각주"·"둘째 시험 각주").
    const path = await workCopy(request, `wide.${ext}`, `find-wide-${ext}`);
    await openForEdit(page, theme, path);
    const before = (await inspectFile(request, path)).sha256;
    const flat = (index: number) => paperText(page, index).then((t) => t.replace(/\s/g, ''));
    await clickGlyph(page, '빛');

    await typeBar(page, '"시험" "실습"');
    await expect(count(page)).toHaveText(/ 34$/);
    await expect(page.getByTestId('find-where')).toHaveText('본문 30곳 · 머리말 1곳 · 꼬리말 1곳 · 각주 2곳 · 다른 쪽 20곳');
    // 머리말은 보이는 쪽마다 표시된다. 차례는 첫 본문 다음이다.
    const heads = page.locator('[data-testid="find-mark"][data-index="1"]');
    const onHead = async (index: number) => {
      const b = await glyphBox(page, '시', { index });
      const boxes = await heads.evaluateAll((els) => els.map((el) => el.getBoundingClientRect()).map((r) => [r.left, r.top, r.bottom]));
      return boxes.some(([left, top, bottom]) => Math.abs(left - b.x) < 4 && top < b.y + b.h / 2 && b.y + b.h / 2 < bottom);
    };
    await expect.poll(() => onHead(0), { message: '첫 쪽 머리말의 표시' }).toBe(true);
    for (const i of [0, 3, 5, 13]) await expect(page.locator(`[data-testid="find-mark"][data-index="${i}"]`), `${i}번째 표시`).toHaveCount(1);
    await shot(page, `find-wide-${ext}-${theme}`);
    const slot = page.locator('.scroller .slot[data-page="1"]');
    await slot.evaluate((el) => el.scrollIntoView());
    await expect.poll(() => onHead(1), { message: '둘째 쪽 머리말의 표시' }).toBe(true);
    // 다른 쪽의 수는 보고 있는 쪽을 따른다. 바꾼 뒤의 알림도 그 쪽을 기준으로 세므로, 첫 쪽으로 돌아온 것을 앱이 안 뒤에 바꾼다.
    const away = (n: number) => expect(page.getByTestId('find-where')).toContainText(`다른 쪽 ${n}곳`);
    await away(22);
    await page.locator('.scroller').evaluate((el) => (el.scrollTop = 0));
    await away(20);

    await bar(page).press('Enter');
    await expect(notice(page)).toHaveText('34곳을 바꿨습니다(머리말 1곳, 꼬리말 1곳, 각주 2곳). 이 가운데 다른 쪽의 것이 20곳입니다.');
    await shot(page, `find-wide-done-${ext}-${theme}`);
    await expect.poll(() => flat(0)).toContain('둘째실습각주');
    await expect.poll(() => flat(0)).toContain('실습머리말');

    // 커서는 있던 본문 글 자리에 있다. 머리말에 들어가면 모든 쪽에 찍힌다.
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('Q');
    await expect.poll(async () => (await fileParas(request, path))[0]).toBe('빛Q글 실습 1-1');
    expect(await flat(0)).toContain('실습머리말');

    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).sha256, { message: '되돌린 파일' }).toBe(before);
    await expect.poll(() => flat(0)).toContain('시험머리말');
    await settled(page);
  });
}

test('차례를 옮기면 자리 이름이 보이고, 띄어쓰기 무시로 찾는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'wide.hwp', 'find-names');
  await openForEdit(page, theme, path);
  await typeBar(page, '"시험머리말');
  await expect(count(page)).toHaveText('없음');
  await expect(page.getByTestId('find-where')).toContainText('띄어쓰기 무시');
  await typeBar(page, '"시험머리말" 띄어쓰기 무시');
  await expect(count(page)).toHaveText('1 / 1 · 머리말');
  await expect(page.locator('.find-mark.current').first()).toBeVisible();
  await typeBar(page, '"각주"');
  await expect(count(page)).toHaveText('1 / 2 · 각주');
  await bar(page).press('Enter');
  await expect(live(page)).toHaveText('2번째, 각주, 모두 2곳');
  // 쪽 아래의 각주가 입력 막대에 가리지 않는다.
  await expect
    .poll(async () => (await page.locator('.find-mark.current').boundingBox())!.y + 14 < (await bar(page).boundingBox())!.y - 20, { message: '막대 위에 보인다' })
    .toBe(true);
  await shot(page, `find-note-${theme}`);
});

test('뒤쪽 쪽에서 머리말의 찾은 곳으로 가도 보던 쪽에 머물고, 걸친 문단 안의 것은 놓인 쪽으로 센다', async ({ page, request, theme }) => {
  // wide-long.hwp: 머리말 "시험 머리말 둘째 머리말", 첫 쪽에서 셋째 쪽까지 걸친 문단의 처음과 끝에 "별말".
  const path = await workCopy(request, 'wide-long.hwp', 'find-far-head');
  await openForEdit(page, theme, path);
  await typeBar(page, '"별말"');
  await expect(count(page)).toHaveText('1 / 2');
  await expect(page.getByTestId('find-where')).toHaveText('다른 쪽 1곳');
  await bar(page).press('Enter');
  await expect(live(page)).toHaveText('2번째, 모두 2곳');
  await expect(page.locator('.scroller .slot[data-page="2"]')).toBeInViewport();
  await expect(page.getByTestId('find-where')).toHaveText('다른 쪽 1곳');

  const slot = page.locator('.scroller .slot[data-page="5"]');
  // 화면에서 먼 쪽은 자리도 아직 없다. 한 화면씩 내려간다.
  const down = async () => {
    if ((await slot.count()) > 0) return true;
    await page.locator('.scroller:not(.hidden)').evaluate((el) => (el.scrollTop += el.clientHeight));
    return false;
  };
  await expect.poll(down).toBe(true);
  await slot.evaluate((el) => el.scrollIntoView());
  await typeBar(page, '"머리말"');
  await expect(count(page)).toHaveText('1 / 2 · 머리말');
  const current = page.locator('.find-mark.current');
  /** 보던 쪽 머리말의 찾은 곳이 지금 화면에 있는가. */
  const inSlot = async () => {
    const s = (await slot.boundingBox())!;
    const ys = await current.evaluateAll((els) => els.map((el) => el.getBoundingClientRect().top));
    return ys.some((y) => y > 0 && y > s.y && y < s.y + 200);
  };
  await expect.poll(inSlot).toBe(true);
  for (const at of [2, 1, 2]) {
    await bar(page).press('Enter');
    await expect(live(page)).toHaveText(`${at}번째, 머리말, 모두 2곳`);
    await settled(page);
    await expect.poll(inSlot).toBe(true);
  }
});

test('Ctrl/Cmd+F puts the selection in the bar', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'find-modf');
  await openForEdit(page, theme, path);
  // 첫 문단 "시험"을 고른다(글자 3부터 둘).
  await clickGlyph(page, '시', { side: 'before' });
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.keyboard.press('Control+f');
  await expect(bar(page)).toBeFocused();
  await expect(bar(page)).toHaveValue('"시험');
  await expect(count(page)).toHaveText(/ 40$/);
  // 이미 찾기 방식이면 막대 글 전체를 고른다.
  await bar(page).press('End');
  await page.keyboard.press('Control+f');
  await expect(bar(page)).toBeFocused();
  await expect
    .poll(() => bar(page).evaluate((el: HTMLInputElement) => [el.selectionStart, el.selectionEnd]))
    .toEqual([0, '"시험'.length]);
  await expect(bar(page)).toHaveValue('"시험');
});

test('a match far away scrolls into view', async ({ page, theme }) => {
  await openDocs(page, theme, ['long-120.hwpx'], { effects: 'plain' });
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await typeBar(page, '"120-10');
  await expect(count(page)).toHaveText('1 / 1');
  await expect(page.locator('.scroller .slot[data-page="119"]')).toBeInViewport();
  await expect(marks(page)).toHaveCount(1);
  await expect(marks(page).first()).toBeInViewport();
});

test('tabs keep their own find', async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwp', 'find-tabs');
  const b = await workCopy(request, 'edit-locked.hwpx', 'find-tabs');
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(page.getByRole('tab')).toHaveCount(2);
  const nameA = a.slice(a.lastIndexOf('/') + 1);
  const nameB = b.slice(b.lastIndexOf('/') + 1);
  const pick = async (name: string) => {
    await page.getByRole('tab', { name }).click();
    await expect(page.getByRole('tab', { name })).toHaveAttribute('aria-selected', 'true');
    await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  };

  await pick(nameA);
  await typeBar(page, '"시험');
  await expect(count(page)).toHaveText('1 / 40');
  await bar(page).press('Enter');
  await expect(count(page)).toHaveText('2 / 40');

  await pick(nameB);
  await expect(bar(page)).toHaveValue('');
  await expect(marks(page)).toHaveCount(0);
  await typeBar(page, '"1-1');
  // "1-1"과 "1-10".
  await expect(count(page)).toHaveText('1 / 2');

  await pick(nameA);
  await expect(bar(page)).toHaveValue('"시험');
  await expect(count(page)).toHaveText('2 / 40');
  await pick(nameB);
  await expect(bar(page)).toHaveValue('"1-1');
  await expect(count(page)).toHaveText('1 / 2');
});

test('view-only document finds but replace shows reason', async ({ page, request, theme }) => {
  // edit-all-locked.hwpx: 문단이 모두 잠겼다. 찾기가 기준을 만들며 보기만으로 바뀐다.
  const path = await workCopy(request, 'edit-all-locked.hwpx', 'find-viewonly');
  await openForEdit(page, theme, path);
  const before = await inspectFile(request, path);
  await typeBar(page, '"시험');
  await expect(count(page)).toHaveText('1 / 10');
  await expect(marks(page)).toHaveCount(10);
  await expect(page.locator('.find-mark.locked')).toHaveCount(10);
  await expect(pillState(page)).toHaveText('보기만');

  await typeBar(page, '"시험" "검사"');
  await expect(page.locator('.find-strike')).toHaveCount(0);
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText('이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다.');
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
});

test('Ctrl/Cmd+F right after a keyboard selection waits for that selection', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'find-modf-late');
  await openForEdit(page, theme, path);
  await clickGlyph(page, '시', { side: 'before' });
  const glyph = await glyphBox(page, '시');
  const caret = page.locator('.overlay .caret');
  await expect
    .poll(async () => Math.abs(((await caret.boundingBox())?.x ?? -1e9) - glyph.x), { message: '누른 자리의 커서' })
    .toBeLessThan(4);
  // 선택 넓히기가 느린 문서처럼 늦게 끝난다: 글쇠 둘이 아직 줄에 있을 때 Ctrl+F가 온다.
  await page.route(/\/cmd\/doc_move$/, async (route) => {
    await new Promise((r) => setTimeout(r, 300));
    await route.continue().catch(() => {});
  });
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Control+f');
  // 막대는 바로 초점을 받고(그 사이 친 글이 문서로 가지 않는다), 선택이 끝나면 그 글이 들어온다.
  await expect(bar(page)).toBeFocused();
  await expect(bar(page)).toHaveValue('"시험');
  await expect(count(page)).toHaveText(/ 40$/);
});

test('Ctrl/Cmd+F right after a keyboard selection keeps what was typed meanwhile', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'find-modf-typed');
  await openForEdit(page, theme, path);
  await clickGlyph(page, '시', { side: 'before' });
  const glyph = await glyphBox(page, '시');
  const caret = page.locator('.overlay .caret');
  await expect
    .poll(async () => Math.abs(((await caret.boundingBox())?.x ?? -1e9) - glyph.x), { message: '누른 자리의 커서' })
    .toBeLessThan(4);
  await page.route(/\/cmd\/doc_move$/, async (route) => {
    await new Promise((r) => setTimeout(r, 300));
    await route.continue().catch(() => {});
  });
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Control+f');
  await expect(bar(page)).toBeFocused();
  // 선택 글이 오기 전에 사람이 친 말이 이긴다. 친 글은 문서에 들어가지 않는다.
  await page.keyboard.type('빛글');
  await expect(bar(page)).toHaveValue('"빛글');
  await expect(count(page)).toHaveText(/ 40$/);
  await expect(bar(page)).toHaveValue('"빛글');
  expect((await fileParas(request, path))[0]).toBe(P('시험', 1, 1));
});

test('clicking a mark during replace preview keeps the caret and the bar focus', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'find-click');
  await openForEdit(page, theme, path);
  // 첫 문단 "시험" 뒤에 커서.
  await clickGlyph(page, '험');
  const caret = page.locator('.overlay .caret');
  // 누른 자리의 커서가 올 때까지 기다린다(그 전에 문서 첫 자리 커서가 먼저 그려질 수 있다).
  const glyph = await glyphBox(page, '험');
  await expect
    .poll(async () => Math.abs(((await caret.boundingBox())?.x ?? -1e9) - (glyph.x + glyph.w)), { message: '누른 자리의 커서' })
    .toBeLessThan(4);
  const at = await caret.boundingBox();
  expect(at).not.toBeNull();

  await typeBar(page, '"시험" "검사"');
  await expect(page.locator('.chip', { hasText: '바꾸기' })).toBeVisible();
  // 다섯째 문단의 표시를 누른다(커서와 다른 줄).
  const fifth = page.locator('[data-testid="find-mark"][data-index="4"]');
  await fifth.click();
  await expect(fifth).toHaveClass(/\bexcluded\b/);
  await expect(bar(page)).toBeFocused();
  // 다시 누르면 다시 넣는다.
  await fifth.click();
  await expect(fifth).not.toHaveClass(/\bexcluded\b/);
  await expect(bar(page)).toBeFocused();

  // 바꾸지 않고 닫으면 커서는 처음 자리 그대로이고(막대에 초점이 있는 동안은 커서를 그리지 않는다), 친 글은 거기 들어간다.
  await bar(page).press('Escape');
  await expect(editBox(page)).toBeFocused();
  await expect(caret).toBeVisible();
  expect(await caret.boundingBox()).toEqual(at);
  await page.keyboard.type('Q');
  await expect.poll(async () => (await fileParas(request, path))[0], { message: '문단 0' }).toBe('빛글 시험Q 1-1');
  expect((await fileParas(request, path))[4]).toBe(P('시험', 1, 5));
});

test('editing the document while finding updates the count', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'find-live-edit');
  await openForEdit(page, theme, path);
  await typeBar(page, '"시험');
  await expect(count(page)).toHaveText(/ 40$/);
  await clickGlyph(page, '험');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('시험');
  await expect.poll(async () => (await fileParas(request, path))[0], { message: '문단 0' }).toBe('빛글 시험시험 1-1');
  await expect(count(page)).toHaveText(/ 41$/);
  await page.keyboard.press('Control+z');
  await expect(count(page)).toHaveText(/ 40$/);
  await expect(bar(page)).toHaveValue('"시험');
});

test('문서를 고쳐도 빼 둔 곳과 지금 차례는 제자리다. 되돌려 자리를 잃으면 말하고 첫 Enter를 멈춘다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-locked.hwp', 'find-keep');
  await openForEdit(page, theme, path);
  const excluded = page.locator('.find-mark.excluded');
  await typeBar(page, '"시험" "검사"');
  await expect(marks(page)).toHaveCount(10);
  await page.locator('[data-testid="find-mark"][data-index="4"]').click();
  await expect(excluded).toHaveAttribute('data-index', '4');
  // 첫째 곳을 손으로 고치면 번호가 하나씩 밀린다. 표식 위를 누르면 빼기이므로 앞 글자에서 걸어간다.
  await clickGlyph(page, '글');
  await expect(editBox(page)).toBeFocused();
  for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Backspace');
  await page.keyboard.press('Backspace');
  await page.keyboard.type('연습');
  await expect(marks(page)).toHaveCount(9);
  await expect(excluded).toHaveCount(1);
  await expect(excluded).toHaveAttribute('data-index', '3');
  await expect(count(page)).toHaveText('9곳');
  await bar(page).click();
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText('7곳을 바꿨습니다. 잠긴 1곳은 그대로입니다.');
  const want = LOCKED_DOC.map((t, i) => (i === 0 ? P('연습', 1, 1) : i === 1 || i === 4 ? t : P('검사', 1, i + 1)));
  await expect.poll(() => fileParas(request, path), { message: '바꾼 파일' }).toEqual(want);

  await typeBar(page, '"검사" "시험"');
  await expect(marks(page)).toHaveCount(7);
  await marks(page).nth(2).click();
  await expect(excluded).toHaveCount(1);
  await clickGlyph(page, '습');
  await page.keyboard.type('X');
  await expect.poll(async () => (await fileParas(request, path))[0], { message: '문단 0' }).toBe('빛글 연습X 1-1');
  await expect(excluded).toHaveCount(1);
  await page.keyboard.press('Control+z');
  await expect(excluded).toHaveCount(0);
  await expect(page.getByTestId('find-where')).toHaveText('빼 둔 1곳이 풀렸습니다');
  await bar(page).click();
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText('바꾸지 않았습니다. 빼 둔 1곳이 풀렸습니다. 확인하고 Enter를 다시 눌러 주세요.');
  await expect(bar(page)).toHaveValue('"검사" "시험"');
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText('7곳을 바꿨습니다.');
});

test('enter while composing hangul in the bar does not step', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-locked.hwp', 'find-ime');
  await openForEdit(page, theme, path);
  await typeBar(page, '"빛글 ');
  await expect(count(page)).toHaveText('1 / 10');
  const s: CDPSession = await page.context().newCDPSession(page);
  // 크로미움 CDP로 입력기 조합을 흉내 낸다(ime.spec.ts와 같은 길).
  await s.send('Input.imeSetComposition', { text: '시', selectionStart: 1, selectionEnd: 1 });
  await expect(bar(page)).toHaveValue('"빛글 시');
  await expect(count(page)).toHaveText('1 / 10');
  // 조합 중의 Enter(입력기가 쥔 글쇠는 keyCode 229).
  await cdpKey(page, { key: 'Enter', code: 'Enter', keyCode: 229 });
  await s.send('Input.insertText', { text: '시' });
  await expect(bar(page)).toHaveValue('"빛글 시');
  await expect(count(page)).toHaveText('1 / 10');
  await expect(live(page)).toHaveText('10곳을 찾았습니다. 잠긴 1곳.');
  // 조합이 끝난 뒤의 Enter는 옮긴다.
  await bar(page).press('Enter');
  await expect(count(page)).toHaveText('2 / 10');
  await s.detach();
});
