// 말로 고치기(첫 바퀴 D3): 개발 서버의 가짜 AI 제공자(BITGEUL_AI_FAKE=1, 고른 문단마다 고른 글 뒤에 " (고침)")로
// 고르고 → 막대에 적고 Enter → 종이 위 네모와 제안 카드 → Enter로 반영 → Ctrl+Z 한 번에 돌아온다. 여러 곳은 한 곳씩 보고 뺀다.
// 카드는 초점을 글 칸에 둔 채 글쇠를 듣는다. 기다리는 동안 막대와 종이에 친 글은 남고, 제안은 그 문서에 남는다. 앞에 다른 카드가 있으면 제안 카드는 기다린다. 두 테마로 본다.
// 확인은 저장된 파일의 문단 글(dev_inspect_file)로 한다. `BITGEUL_SHOT_DIR`가 있으면 카드가 뜬 화면을 남긴다.
import type { APIRequestContext, Locator, Page } from '@playwright/test';
import { clickGlyph, editBox, expect, inspectFile, openDocs, openForEdit, paperSvg, screenState, test, workCopy } from './fixtures';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
/** 가운데 아래 알림. 카드에도 `p.note`가 있다. */
const notice = (page: Page) => page.locator('p.note.glass');
const card = (page: Page) => page.getByRole('region', { name: 'AI 제안' });

/** 카드가 글쇠를 듣는다: 적힌 글쇠가 보인다. 실제 초점은 글을 치던 칸(`at`)에 있다. */
async function hears(page: Page, at: Locator): Promise<void> {
  await expect(page.locator('[data-testid="ai-card"][data-listening]')).toBeAttached();
  await expect(card(page).locator('button.ok .keycap')).toBeVisible();
  await expect(at).toBeFocused();
}
/** 카드는 떠 있지만 듣지 않는다. */
async function idle(page: Page): Promise<void> {
  await expect(card(page)).toBeVisible();
  await expect(page.locator('[data-testid="ai-card"][data-listening]')).toHaveCount(0);
  await expect(card(page).locator('button.ok .keycap')).toBeHidden();
}

/** 카드가 막 그린 곳에는 Enter가 듣지 않는다(READ_MS). 사람이 읽는 만큼 기다린다. */
const read = (page: Page) => page.waitForTimeout(700);

/** 종이의 "빛글"을 고른다. */
async function pickWord(page: Page): Promise<void> {
  await clickGlyph(page, '빛', { side: 'before' });
  for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
}

/** 막대에 적은 부탁을 보낸다. 문단의 일부만 골랐으니 그 문단을 카드로 보고 보낸다. */
async function ask(page: Page): Promise<void> {
  await bar(page).press('Enter');
  await expect(page.getByTestId('send-card')).toBeVisible();
  await read(page);
  await page.keyboard.press('Enter');
}

async function expectPara(request: APIRequestContext, path: string, index: number, want: string): Promise<void> {
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[index], { message: `문단 ${index}` }).toBe(want);
}

test('ai_suggest_accept_undo', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-${theme}`);
  await openForEdit(page, theme, path);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await expect(card(page)).toBeVisible();
  await expect(card(page)).toContainText('빛글 (고침)');
  await expect(page.getByTestId('ai-mark').first()).toBeVisible();
  await expect(bar(page)).toHaveValue('');
  await hears(page, bar(page));
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-card-${theme}.png` });

  await read(page);
  await page.keyboard.press('Enter');
  await expect(card(page)).toBeHidden();
  await expect(page.getByTestId('ai-mark')).toHaveCount(0);
  await expectPara(request, path, 0, '빛글 (고침) 시험 1-1');

  await page.keyboard.press('Control+z');
  await expectPara(request, path, 0, '빛글 시험 1-1');
});

// 멈춘 동안 누른 글쇠는 멈춤이 풀린 뒤에 온다. 그때 재면 카드를 보기도 전에 친 Enter가 읽고 친 것이 된다. 누른 때는 진짜 브라우저만 싣는다.
test('카드가 뜨며 화면이 멈춘 동안 친 Enter는 제안을 받지 않는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-stall-${theme}`);
  await openForEdit(page, theme, path);
  await pickWord(page);
  for (const when of ['그리기 앞', '그린 뒤']) {
    await page.evaluate((when) => {
      const stall = () => {
        console.log('멈춤');
        for (const from = performance.now(); performance.now() - from < 1500; );
      };
      const watch = new MutationObserver(() => {
        if (!document.querySelector('[data-testid="ai-card"]')) return;
        watch.disconnect();
        requestAnimationFrame(() => (when === '그리기 앞' ? stall() : setTimeout(() => setTimeout(stall))));
      });
      watch.observe(document.body, { childList: true, subtree: true });
    }, when);
    const stalled = page.waitForEvent('console', (m) => m.text() === '멈춤');
    await bar(page).fill('더 공손하게');
    await ask(page);
    await stalled;
    await page.keyboard.press('Enter');
    await hears(page, bar(page));
    await expect(card(page), when).toContainText('빛글 (고침)');
    await expectPara(request, path, 0, '빛글 시험 1-1');
    if (when === '그리기 앞') await page.keyboard.press('Escape');
  }
  // 읽은 뒤의 Enter는 듣는다.
  await read(page);
  await page.keyboard.press('Enter');
  await expectPara(request, path, 0, '빛글 (고침) 시험 1-1');
});

/** 답을 `ms`만큼 늦춘다. 돌려주는 약속은 요청이 나갔을 때 풀린다. */
async function slowAnswer(page: Page, ms: number): Promise<{ sent: Promise<void> }> {
  let tell = () => {};
  const sent = new Promise<void>((r) => (tell = r));
  await page.route(/\/cmd\/ai_suggest$/, async (route) => {
    tell();
    await new Promise((r) => setTimeout(r, ms));
    await route.continue().catch(() => {});
  });
  return { sent };
}

test('여러 곳을 한 곳씩 보고 하나를 빼면 나머지만 반영되고, Ctrl+Z 한 번에 돌아온다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-many-${theme}`);
  await openForEdit(page, theme, path);
  // 첫 문단 처음부터 셋째 문단 끝까지. 느린 문서여도 누른 글쇠가 모두 닿은 뒤의 선택을 보낸다.
  await clickGlyph(page, '빛', { side: 'before' });
  await expect(page.locator('.overlay .caret')).toBeAttached();
  await page.route(/\/cmd\/doc_move$/, async (route) => {
    await new Promise((r) => setTimeout(r, 150));
    await route.continue().catch(() => {});
  });
  for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowDown');
  await page.keyboard.press('Shift+End');
  await bar(page).fill('더 공손하게');
  await bar(page).press('Enter');
  await expect(card(page)).toContainText('AI 제안 1 / 3 3곳을 이렇게 고칠까요?');
  await expect(page.getByTestId('ai-mark')).toHaveCount(3);
  const ok = card(page).locator('button.ok');
  await expect(ok).toHaveText(/다음/);
  await hears(page, bar(page));
  // 카드와 표시가 있는 동안 글자 도구는 겹쳐 뜨지 않는다.
  await expect(page.getByRole('toolbar', { name: '글자 도구' })).toHaveCount(0);

  // 아직 보지 않은 곳이 있으면 Enter는 다음 곳으로 간다. 빠르게 두 번 누른 것은 한 번이다.
  await read(page);
  await ok.dblclick();
  await expect(card(page)).toContainText('2 / 3');
  await hears(page, bar(page));
  await page.keyboard.press('Delete');
  await expect(card(page)).toContainText('AI 제안 2 / 3 2곳을 이렇게 고칠까요?');
  await expect(page.locator('[data-testid="ai-mark"].excluded')).toHaveCount(1);
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-many-${theme}.png` });
  await page.keyboard.press('ArrowRight');
  await expect(card(page)).toContainText('3 / 3');
  // 종이 위 표시를 눌러 빼고 다시 넣는다. 카드는 그대로 듣는다.
  const third = page.locator('[data-testid="ai-mark"][data-index="2"]').first();
  await third.click();
  await expect(card(page)).toContainText('AI 제안 3 / 3 1곳을 이렇게 고칠까요?');
  await third.click();
  await expect(ok).toHaveText(/반영/);
  await hears(page, bar(page));
  await read(page);
  await page.keyboard.press('Enter');
  await expect(card(page)).toBeHidden();
  await expect(page.getByText('AI 제안 3곳 가운데 2곳을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.')).toBeVisible();
  await expectPara(request, path, 0, '빛글 시험 1-1 (고침)');
  await expectPara(request, path, 1, '빛글 시험 1-2');
  await expectPara(request, path, 2, '빛글 시험 1-3 (고침)');

  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expectPara(request, path, 0, '빛글 시험 1-1');
  await expectPara(request, path, 2, '빛글 시험 1-3');
});

test('기다리는 동안 막대에 적은 글과 종이에서 조합하던 글자는 남는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-wait-${theme}`);
  await openForEdit(page, theme, path);
  let asked = 0;
  page.on('request', (r) => (asked += r.url().endsWith('/cmd/ai_suggest') ? 1 : 0));
  const slow = await slowAnswer(page, 1500);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await slow.sent;
  await bar(page).fill('다음에 부탁할 말');
  await expect(card(page)).toBeVisible();
  await expect(bar(page)).toHaveValue('다음에 부탁할 말');
  await expect(bar(page)).toBeFocused();
  await idle(page);
  // 막대의 Enter는 새 부탁을 보내지 않고 카드를 부른다. 제안과 적은 글은 남는다.
  await read(page);
  await page.keyboard.press('Enter');
  await hears(page, bar(page));
  await expect(notice(page)).toHaveText('받은 AI 제안이 있습니다. 먼저 반영하거나 닫아 주세요.');
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-pending-${theme}.png` });
  await expect(bar(page)).toHaveValue('다음에 부탁할 말');
  expect(asked).toBe(1);
  // 막대의 Esc는 카드만 닫는다.
  await page.keyboard.press('Escape');
  await expect(card(page)).toBeHidden();
  await expect(bar(page)).toHaveValue('다음에 부탁할 말');

  // 종이로 돌아가 한글을 조합하면 부탁을 거두고 알린다. 조합은 이어지고, 늦게 온 답은 뜨지 않는다.
  await page.unroute(/\/cmd\/ai_suggest$/);
  const again = await slowAnswer(page, 1500);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await again.sent;
  await clickGlyph(page, '험');
  const cdp = await page.context().newCDPSession(page);
  for (const text of ['ㅎ', '하']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await expect(notice(page)).toHaveText('문서가 바뀌어 AI에 한 부탁을 거두었습니다. 다시 부탁해 주세요.');
  await expect(card(page)).toBeHidden();
  await cdp.send('Input.imeSetComposition', { text: '한', selectionStart: 1, selectionEnd: 1 });
  await cdp.send('Input.insertText', { text: '한' });
  await page.keyboard.type('Q');
  await expectPara(request, path, 0, '빛글 시험한Q 1-1');
  await expect(bar(page)).toHaveValue('더 공손하게');
});

test('부탁과 제안은 그 문서에 남는다: 다른 문서들을 거쳐 돌아와도 받을 수 있다', async ({ page, request, theme }) => {
  const files = [];
  for (const [n, src] of [['c', 'edit-table.hwp'], ['b', 'four-pages.hwp'], ['a', 'four-pages.hwp']]) files.push(await workCopy(request, src!, `ai-away-${n}-${theme}`));
  const [c, b, a] = files as [string, string, string];
  const name = (path: string) => path.slice(path.lastIndexOf('/') + 1);
  await openDocs(page, theme, files, { effects: 'plain' });
  const go = async (path: string) => {
    await page.getByRole('tab', { name: name(path) }).click();
    await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
    await expect(paperSvg(page).locator('text').first()).toBeAttached();
  };
  await expect(page.getByRole('tab')).toHaveCount(3);
  await go(a);
  let answer = () => {};
  const held = new Promise<void>((r) => (answer = r));
  let asked = 0;
  await page.route(/\/cmd\/ai_suggest$/, async (route) => {
    asked++;
    await held;
    await route.continue().catch(() => {});
  });
  // 치다 지운 조합: 글은 그대로여도 문서의 수정 번호가 올랐다. 그래도 제안은 버려지지 않는다.
  const cdp = await page.context().newCDPSession(page);
  await clickGlyph(page, '시');
  for (const text of ['ㅎ', '']) {
    const sent = page.waitForResponse(/\/cmd\/doc_compose$/);
    await cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
    await sent;
  }
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await expect.poll(() => asked).toBe(1);

  // 다른 문서에서는 어느 문서의 일인지 보이고, 그 막대는 바쁘지 않다. Esc는 저쪽 요청을 끊지 않는다.
  await go(b);
  await expect(notice(page)).toHaveText(`${name(a)}: AI가 고칠 곳을 찾고 있습니다…`);
  await expect(page.locator('.bar')).toHaveAttribute('aria-busy', 'false');
  await bar(page).fill('적다 만 말');
  await bar(page).press('Escape');
  await expect(bar(page)).toHaveValue('');
  // 저 문서가 기다리는 동안에도 여기서는 오른쪽 누르기 메뉴가 뜬다.
  await clickGlyph(page, '빛');
  await page.keyboard.press('Shift+F10');
  await expect(page.getByRole('toolbar', { name: '편집 메뉴' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('toolbar', { name: '편집 메뉴' })).toHaveCount(0);
  // 여기서 또 부탁하면 까닭을 알리고 적은 글을 둔다. 답이 온 뒤에도 같다.
  await pickWord(page);
  await bar(page).fill('짧게');
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText(`${name(a)}: AI의 답을 기다리고 있습니다. 답이 온 뒤에 다시 보내 주세요.`);
  answer();
  await expect(notice(page)).toHaveText(`${name(a)}: AI 제안이 왔습니다. 이 문서로 돌아오면 볼 수 있습니다.`);
  await expect(card(page)).toBeHidden();
  await expect(page.getByTestId('ai-mark')).toHaveCount(0);
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText(`${name(a)}: 받은 AI 제안이 있습니다. 먼저 반영하거나 닫아 주세요.`);
  await expect(bar(page)).toHaveValue('짧게');
  expect(asked).toBe(1);

  await go(c);
  await go(a);
  await expect(card(page)).toContainText('빛글 (고침)');
  await expect(page.locator('[data-testid="ai-card"][data-listening]')).toBeAttached();
  await read(page);
  await page.keyboard.press('Enter');
  await expect(card(page)).toBeHidden();
  await expectPara(request, a, 0, '빛글 (고침) 시험 1-1');
  // 제안을 둔 채 그 문서를 닫으면 함께 거둔다: 다른 문서에서 다시 부탁할 수 있다.
  await go(b);
  await expect(bar(page)).toHaveValue('짧게');
  await pickWord(page);
  await ask(page);
  await expect(card(page)).toBeVisible();
  await page.keyboard.press('Control+w');
  await expect(page.getByRole('tab')).toHaveCount(2);
  await go(a);
  await pickWord(page);
  await bar(page).fill('짧게');
  await ask(page);
  await expect(card(page)).toBeVisible();
  expect(asked).toBe(3);
});

test('설정이 떠 있는 동안 온 제안은 설정을 닫은 뒤에 뜬다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-behind-${theme}`);
  await openForEdit(page, theme, path);
  const slow = await slowAnswer(page, 1500);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await slow.sent;
  await bar(page).fill('/설정');
  await page.keyboard.press('Enter');
  const island = page.getByTestId('settings-island');
  await expect(island).toBeVisible();
  await expect(notice(page)).toHaveText('AI 제안이 왔습니다. 앞에 열린 것을 닫으면 볼 수 있습니다.');
  await expect(card(page)).toHaveCount(0);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(island).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(island).toBeHidden();
  await hears(page, editBox(page));
  await expect(page.getByTestId('ai-mark').first()).toBeVisible();
  await read(page);
  await page.keyboard.press('Enter');
  await expectPara(request, path, 0, '빛글 (고침) 시험 1-1');
});

test('기록 부채를 접은 뒤에 카드가 뜨고, 종이에서 친 글쇠는 문서를 고치지 않고 카드를 부른다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-paper-${theme}`);
  await openForEdit(page, theme, path);
  const slow = await slowAnswer(page, 1500);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await slow.sent;
  await bar(page).fill('/기록');
  await page.keyboard.press('Enter');
  const fan = page.getByRole('listbox', { name: '지난 모습' });
  await expect(fan).toBeVisible();
  await expect(notice(page)).toHaveText('AI 제안이 왔습니다. 앞에 열린 것을 닫으면 볼 수 있습니다.');
  await expect(card(page)).toHaveCount(0);
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-waiting-${theme}.png` });
  await page.keyboard.press('Escape');
  await expect(fan).toHaveCount(0);
  await hears(page, editBox(page));

  await bar(page).fill('/쪽 1');
  await page.keyboard.press('Enter');
  await expect(editBox(page)).toBeFocused();
  await idle(page);
  if (dir) await page.screenshot({ path: `${dir}/ai-paper-${theme}.png` });
  for (const key of ['Delete', 'Enter']) {
    await clickGlyph(page, '시');
    await idle(page);
    await page.keyboard.press(key);
    await hears(page, editBox(page));
  }
  await expect(card(page)).toContainText('빛글 (고침)');
  await expectPara(request, path, 0, '빛글 시험 1-1');
  await read(page);
  // 카드의 글을 눌러도 카드가 듣고, 초점은 종이에 남는다.
  await clickGlyph(page, '시');
  await idle(page);
  await card(page).locator('h2').click();
  await hears(page, editBox(page));
  if (dir) await page.screenshot({ path: `${dir}/ai-pressed-${theme}.png` });
  await read(page);
  await page.keyboard.press('Enter');
  await expectPara(request, path, 0, '빛글 (고침) 시험 1-1');
});

test('카드가 듣는 동안에도 치던 글은 막대나 종이에 들어간다. Space는 반영하지 않는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-typing-${theme}`);
  await openForEdit(page, theme, path);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await hears(page, bar(page));
  await read(page);
  // 이어 친 글은 치던 막대로 간다. 제안은 남고 카드는 듣지 않는다.
  await page.keyboard.type('a b');
  await expect(bar(page)).toHaveValue('a b');
  await expect(bar(page)).toBeFocused();
  await expect(card(page)).toContainText('빛글 (고침)');
  await idle(page);
  // 한글을 조합해도 같다.
  await card(page).locator('h2').click();
  await hears(page, bar(page));
  const cdp = await page.context().newCDPSession(page);
  for (const text of ['ㄱ', '그']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await cdp.send('Input.insertText', { text: '그' });
  await expect(bar(page)).toHaveValue('a b그');
  await idle(page);
  await bar(page).fill('');
  // 저장 카드를 두고 종이를 누르면 카드가 닫히고, 초점은 누른 곳에 남는다.
  await page.keyboard.press('Enter');
  await hears(page, bar(page));
  await page.locator('button.state').click();
  await expect(page.locator('.savecard')).toBeVisible();
  await expect(card(page)).toHaveCount(0);
  await clickGlyph(page, '시');
  await expect(page.locator('.savecard')).toHaveCount(0);
  await idle(page);
  await expect(editBox(page)).toBeFocused();
  // 종이에서 카드를 부른 뒤에 친 글은 종이에 들어가고, 제안은 거둔다.
  await page.keyboard.press('Enter');
  await hears(page, editBox(page));
  await read(page);
  await page.keyboard.press('Space');
  await page.keyboard.type('XY');
  await expect(notice(page)).toHaveText('문서가 바뀌어 제안을 버렸습니다');
  await expect(card(page)).toHaveCount(0);
  const first = async () => (await inspectFile(request, path)).paragraphs[0];
  await expect.poll(first).toMatch(/^빛글 .* XY.*1-1$/);
  expect(await first()).not.toContain('고침');
});

test('카드 단추에서 찾기를 열고 친 Enter는 제안을 받지 않고 다음 곳으로 간다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-find-${theme}`);
  await openForEdit(page, theme, path);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await hears(page, bar(page));
  await editBox(page).focus();
  await page.keyboard.press('Shift+Tab');
  await expect(card(page).locator('button.ok')).toBeFocused();
  await read(page);
  await page.keyboard.press('Control+f');
  await expect(bar(page)).toBeFocused();
  await expect(bar(page)).toHaveValue('"빛글');
  await idle(page);
  const count = page.getByTestId('find-count');
  await expect(count).toHaveText(/^\d+ \/ \d+$/);
  const was = await count.textContent();
  await page.keyboard.press('Enter');
  await expect(count).not.toHaveText(was!);
  await expect(card(page)).toContainText('빛글 (고침)');
  await expectPara(request, path, 0, '빛글 시험 1-1');
});

test('답을 기다리는 문서를 고치면 곧바로 부탁을 거두고 알린다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-edit-while-${theme}`);
  await openForEdit(page, theme, path);
  const slow = await slowAnswer(page, 4000);
  await pickWord(page);
  await bar(page).fill('더 공손하게');
  await ask(page);
  await slow.sent;
  await clickGlyph(page, '시');
  await page.keyboard.type('X');
  await expect(notice(page)).toHaveText('문서가 바뀌어 AI에 한 부탁을 거두었습니다. 다시 부탁해 주세요.', { timeout: 2500 });
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-dropped-${theme}.png` });
  await page.waitForTimeout(4500);
  await expect(card(page)).toHaveCount(0);
});

test('띄어쓰기 없는 긴 주소도 카드 안에서 줄을 바꾼다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-long-${theme}`);
  await openForEdit(page, theme, path);
  const address = 'gildong.hong.the.second@education.example.go.kr';
  await page.route(/\/cmd\/ai_suggest$/, async (route) => {
    const res = await route.fetch();
    await route.fulfill({ response: res, body: (await res.text()).replaceAll(' (고침)', address) });
  });
  await pickWord(page);
  await bar(page).fill('메일 주소를 붙여 줘');
  await ask(page);
  const after = card(page).locator('dd.after');
  await expect(after).toContainText(address);
  const right = async (l: typeof after) => (await l.boundingBox().then((b) => b!.x + b!.width))!;
  expect(await right(after.locator('ins'))).toBeLessThanOrEqual((await right(card(page))) - 20);
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-long-${theme}.png` });
});
