// 작은 기능들: 쪽 수 알림, 쪽으로 가기, 기호 넣기, 한자 바꾸기, 한컴 표시 문구, 탭의 첫 쪽 그림, 인쇄 카드의 기억.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { editBox, expect, inspectFile, openDocs, openForEdit, pagePoint, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';
import { DEV_URL } from './env';

const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' }).or(page.getByRole('combobox', { name: '입력 막대' }));
const command = async (page: Page, text: string) => {
  await bar(page).fill(text);
  await bar(page).press('Enter');
};
const note = (page: Page) => page.locator('p.note');

test('a changed page count is announced once', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `pages-note-${theme}`));
  await command(page, '/쪽나누기');
  await expect(note(page)).toHaveText('4쪽이던 문서가 5쪽이 됐습니다.');
  await shot(page, `pagecount-${theme}`);
});

test('/쪽 3 and Alt+G jump to a page and typing goes there', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `goto-${theme}`);
  await openForEdit(page, theme, path);
  const current = page.locator('.stage .glyph:not(.vertical)');
  await command(page, '/쪽 3');
  await expect(current).toHaveText(/^3\/4$/);
  await expect(bar(page)).toHaveValue('');
  await editBox(page).pressSequentially('Z');
  await expect(page.locator('.slot[data-page="2"] svg text').filter({ hasText: /^Z$/ })).toBeAttached();
  await shot(page, `goto-${theme}`);

  await page.keyboard.press('Alt+g');
  await expect(bar(page)).toHaveValue('/쪽 ');
  await expect(bar(page)).toBeFocused();
  await bar(page).pressSequentially('9');
  await bar(page).press('Enter');
  await expect(note(page)).toHaveText('4쪽까지 있습니다.');
  await bar(page).fill('/쪽 1');
  await bar(page).press('Enter');
  await expect(current).toHaveText(/^1\/4$/);
  // `/쪽`만 치면 모두 보기.
  await command(page, '/쪽');
  await expect(page.getByRole('document', { name: '문서 쪽 보기' })).toHaveAttribute('data-view-mode', 'grid');
});

for (const kind of ['typing', 'composing'] as const)
  test(`${kind} before the jump is answered shows on that page and the view stays there`, async ({ page, request, theme }) => {
    await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `goto-slow-${kind}-${theme}`));
    // 큰 문서처럼 커서 자리의 답이 늦다.
    await page.route(/\/cmd\/doc_hit$/, async (route) => {
      await new Promise((r) => setTimeout(r, 1000));
      await route.continue();
    });
    await command(page, '/쪽 3');
    const current = page.locator('.stage .glyph:not(.vertical)');
    await expect(current).toHaveText(/^3\/4$/);
    await expect(editBox(page)).toBeFocused();
    // 옮겨 온 그 자리에서 벗어난 적이 있는지 본다. 옮기며 생긴 스크롤 알림은 다음 그리기에 늦게 올 수 있어, 알림의 수가 아니라 자리로 견준다.
    const seen = await page.evaluateHandle(() => {
      const tops: number[] = [];
      const box = document.querySelector('.scroller:not(.hidden)')!;
      const here = box.scrollTop;
      box.addEventListener('scroll', () => box.scrollTop !== here && tops.push(box.scrollTop));
      return tops;
    });
    if (kind === 'typing') await page.keyboard.type('Z');
    else {
      // 입력기가 조합하면 웹뷰가 입력칸을 스스로 끌어올 수 있다: 입력칸은 아직 옛 커서 자리(1쪽)에 있다.
      const cdp = await page.context().newCDPSession(page);
      for (const text of ['ㅎ', '하', '핳']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
      await cdp.send('Input.insertText', { text: '핳' });
    }
    const want = kind === 'typing' ? /^Z$/ : /^핳$/;
    await expect(page.locator('.slot[data-page="2"] svg text').filter({ hasText: want })).toBeAttached();
    await expect(current).toHaveText(/^3\/4$/);
    expect(await seen.jsonValue()).toEqual([]);
  });

test('the first key after scrolling away from the pressed place brings the caret back', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `press-scroll-${theme}`));
  const p = await pagePoint(page, { x: 200, y: 200 });
  const placed = page.waitForResponse(/\/cmd\/doc_hit$/);
  await page.mouse.click(p.x, p.y);
  await placed;
  await expect(editBox(page)).toBeFocused();
  const current = page.locator('.stage .glyph:not(.vertical)');
  await page.mouse.wheel(0, 2600);
  await expect(current).toHaveText(/^3\/4$/);
  await page.keyboard.type('Z');
  await expect(current).toHaveText(/^1\/4$/);
  await expect(page.locator('.slot[data-page="0"] svg text').filter({ hasText: /^Z$/ })).toBeAttached();
});

for (const how of ['the input method commits first', 'the press commits'] as const)
  test(`pressing another page while composing puts the caret there and the view stays (${how})`, async ({ page, request, theme }) => {
    // 답이 느린 문서에서는 조합하던 글이 종이에 그려지지 않아 다른 길로 간다: 붐비는 기계에서도 빠른 것으로 재게 한다.
    await page.addInitScript(() => {
      const now = performance.now.bind(performance);
      performance.now = () => now() / 20;
    });
    await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `press-composing-${how.length}-${theme}`));
    const current = page.locator('.stage .glyph:not(.vertical)');
    const p = await pagePoint(page, { x: 200, y: 200 });
    const placed = page.waitForResponse(/\/cmd\/doc_hit$/);
    await page.mouse.click(p.x, p.y);
    await placed;
    const cdp = await page.context().newCDPSession(page);
    for (const text of ['ㅎ', '하', '핳']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
    await expect(page.locator('.slot[data-page="0"] svg text').filter({ hasText: /^핳$/ })).toBeAttached();
    await expect(page.locator('.overlay .preview')).toHaveCount(0);
    await page.mouse.wheel(0, 2600);
    await expect(current).toHaveText(/^3\/4$/);
    const top = () => page.evaluate(() => document.querySelector('.scroller:not(.hidden)')!.scrollTop);
    const was = await top();
    if (how === 'the input method commits first') await cdp.send('Input.insertText', { text: '핳' });
    const hit = page.waitForResponse(/\/cmd\/doc_hit$/);
    await page.mouse.click(p.x, p.y);
    await hit;
    await page.keyboard.type('Z');
    await expect(page.locator('.slot[data-page="2"] svg text').filter({ hasText: /^Z$/ })).toBeAttached();
    expect(await top()).toBe(was);
    await expect(current).toHaveText(/^3\/4$/);
  });

test('a page that went away and came back is painted', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `page-again-${theme}`));
  const added = page.locator('.slot[data-page="4"]');
  await page.keyboard.press('Control+End');
  await page.keyboard.press('Control+Enter');
  await expect(added.locator('svg')).toBeAttached();
  await expect(page.locator('.overlay .caret')).toBeInViewport();
  // 보고 있는 쪽을 가장 먼저 다시 묻는다: 되돌려 없어진 쪽을 물어 거절된다.
  await page.locator('.scroller:not(.hidden)').hover();
  await page.mouse.wheel(0, 5000);
  await expect(page.locator('.stage .glyph:not(.vertical)')).toHaveText(/^5\/5$/);
  const refused = page.waitForResponse(async (r) => /\/cmd\/page_svg$/.test(r.url()) && (await r.text()).includes('PAGE_OUT_OF_RANGE'));
  await page.keyboard.press('Control+z');
  await refused;
  await expect(added).toHaveCount(0);
  await page.keyboard.press('Control+Enter');
  await page.keyboard.type('Z');
  await expect(added.locator('svg text').filter({ hasText: /^Z$/ })).toBeAttached();
  await expect(added).not.toContainText('그리지 못했습니다');
  await expect(page.locator('.overlay .preview')).toHaveCount(0);
});

test('/기호 inserts a symbol at the caret, newest first, and one undo takes it back', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `symbol-${theme}`));
  const list = page.getByTestId('command-list');
  const typed = (ch: string) => page.locator('.slot[data-page="0"] svg text').filter({ hasText: new RegExp(`^${ch}$`) });
  await bar(page).fill('/기호');
  await expect(list.getByRole('option').first()).toContainText('○');
  await shot(page, `symbols-${theme}`);
  await bar(page).fill('/기호 화살표');
  await bar(page).press('Enter');
  await expect(bar(page)).toHaveValue('');
  await expect(typed('→')).toBeAttached();
  await expect(editBox(page)).toBeFocused();
  // 최근 쓴 것이 앞에. 누르기로도 들어간다.
  await bar(page).fill('/특수문자');
  await expect(list.getByRole('option').first()).toContainText('→');
  await list.getByRole('option', { name: /참고/ }).click();
  await expect(typed('※')).toBeAttached();
  await page.keyboard.press('Control+z');
  await expect(typed('※')).toHaveCount(0);
  await command(page, '/기호 없는말');
  await expect(note(page)).toHaveText("'없는말'에 맞는 기호가 없습니다.");
});

test('F9 turns the word at the caret into hanja, /한자 turns it back, and the file keeps it', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `hanja-${theme}`);
  await openForEdit(page, theme, path);
  const first = async () => (await inspectFile(request, path)).paragraphs.join('\n');
  const list = page.getByTestId('command-list');
  await page.keyboard.type('학교는 ');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('F9');
  await expect(list.getByRole('option').first()).toContainText('學校');
  await expect(bar(page)).toBeFocused();
  await shot(page, `hanja-${theme}`);
  // Esc 한 번이면 문서로 돌아가, 이어 친 글이 종이에 들어간다.
  await page.keyboard.press('Escape');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('x');
  await expect.poll(first).toContain('학교는x ');
  await page.keyboard.press('Backspace');
  await page.keyboard.press('F9');
  await expect(list.getByRole('option').first()).toContainText('學校');
  await page.keyboard.press('Enter');
  await expect(editBox(page)).toBeFocused();
  await expect.poll(first).toContain('學校는 ');
  // 뜻으로 걸러 괄호 꼴로도 넣고, 한자는 한글로 돌아온다.
  await page.keyboard.press('Control+z');
  await expect.poll(first).toContain('학교는 ');
  await bar(page).fill('/한자 괄호 배울');
  await expect(list.getByRole('option').first()).toContainText('학교(學校)');
  await bar(page).press('Enter');
  await expect.poll(first).toContain('학교(學校)는 ');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('F9');
  await expect(list.getByRole('option')).toHaveCount(1);
  await page.keyboard.press('Enter');
  await expect.poll(first).toContain('학교(학교)는 ');
  await command(page, '/한자 없는뜻');
  await expect(note(page)).toHaveText(/맞는 뜻이 없습니다|한자가 없습니다/);
});

test('settings shows the Hancom document notice', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `hancom-${theme}`));
  await command(page, '/설정');
  const line = page.getByTestId('hancom-notice');
  await expect(line).toHaveText('본 제품은 한글과컴퓨터의 한글 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.');
  await line.scrollIntoViewIfNeeded();
  await shot(page, `hancom-${theme}`);
});

test('the tab preview shows the real first page and redraws after an edit', async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwpx', `thumb-a-${theme}`);
  const b = await workCopy(request, 'four-pages.hwpx', `thumb-b-${theme}`);
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(editBox(page)).toBeAttached();
  const tab = page.getByRole('tab', { selected: true });
  const thumb = page.getByTestId('page-thumb').locator('svg text');
  await tab.hover();
  await expect(thumb.first()).toBeAttached();
  await expect(thumb.filter({ hasText: /^Q$/ })).toHaveCount(0);
  await shot(page, `thumb-${theme}`);
  await page.mouse.move(700, 450);
  await expect(page.getByTestId('page-thumb')).toHaveCount(0);
  await editBox(page).focus();
  await editBox(page).pressSequentially('Q');
  await expect(page.locator('.slot[data-page="0"] svg text').filter({ hasText: /^Q$/ })).toBeAttached();
  await tab.hover();
  await expect(thumb.filter({ hasText: /^Q$/ })).toBeAttached();
});

test('the print card remembers printer and duplex, not copies', async ({ page, request, theme }) => {
  // 시험 기계에는 프린터가 없다: 목록과 찍기 명령만 화면 앞에서 대신 답한다.
  const printers = [{ name: 'Office_Laser', isDefault: false }, { name: 'Color_Inkjet', isDefault: true }];
  const answer = (body: unknown) => ({ status: 200, contentType: 'application/json', headers: { 'access-control-allow-origin': '*' }, body: JSON.stringify(body) });
  await page.route(`${DEV_URL}/cmd/print_list`, (r) => r.fulfill(answer({ printers })));
  await page.route(`${DEV_URL}/cmd/print_duplex`, (r) => r.fulfill(answer({ duplex: null, duplexNone: false })));
  await page.route(`${DEV_URL}/cmd/doc_print`, (r) => r.fulfill(answer({ job: '1' })));
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `print-${theme}`));
  await command(page, '/인쇄');
  const card = page.getByTestId('print-card');
  await expect(card.getByRole('combobox')).toHaveValue('Color_Inkjet');
  await card.getByRole('combobox').selectOption('Office_Laser');
  await card.getByRole('checkbox').check();
  await card.locator('#print-copies').fill('3');
  await card.locator('#print-copies').press('Enter');
  await expect(note(page)).toHaveText('Office_Laser로 보냈습니다');
  await command(page, '/인쇄');
  await expect(card.getByRole('combobox')).toHaveValue('Office_Laser');
  await expect(card.getByRole('checkbox')).toBeChecked();
  await expect(card.locator('#print-copies')).toHaveValue('1');
  await shot(page, `print-${theme}`);
});
