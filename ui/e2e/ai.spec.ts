// 말로 고치기(첫 바퀴 D3): 개발 서버의 가짜 AI 제공자(BITGEUL_AI_FAKE=1, 고른 문단마다 고른 글 뒤에 " (고침)")로
// 고르고 → 막대에 적고 Enter → 종이 위 네모와 제안 카드 → Enter로 반영 → Ctrl+Z 한 번에 돌아온다. 여러 곳은 한 곳씩 보고 뺀다.
// 기다리는 동안 막대와 종이에 친 글은 남는다. 두 테마로 본다.
// 확인은 저장된 파일의 문단 글(dev_inspect_file)로 한다. `BITGEUL_SHOT_DIR`가 있으면 카드가 뜬 화면을 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { clickGlyph, editBox, expect, inspectFile, openDocs, openForEdit, paperSvg, screenState, test, workCopy } from './fixtures';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const card = (page: Page) => page.getByRole('region', { name: 'AI 제안' });

async function expectPara(request: APIRequestContext, path: string, index: number, want: string): Promise<void> {
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[index], { message: `문단 ${index}` }).toBe(want);
}

test('ai_suggest_accept_undo', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `ai-${theme}`);
  await openForEdit(page, theme, path);
  // "빛글"을 고른다.
  await clickGlyph(page, '빛', { side: 'before' });
  for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();

  await bar(page).fill('더 공손하게');
  await bar(page).press('Enter');
  await expect(card(page)).toBeVisible();
  await expect(card(page)).toContainText('빛글 (고침)');
  await expect(page.getByTestId('ai-mark').first()).toBeVisible();
  await expect(bar(page)).toHaveValue('');
  await expect(card(page).getByRole('button', { name: /반영/ })).toBeFocused();
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-card-${theme}.png` });

  await page.keyboard.press('Enter');
  await expect(card(page)).toBeHidden();
  await expect(page.getByTestId('ai-mark')).toHaveCount(0);
  await expectPara(request, path, 0, '빛글 (고침) 시험 1-1');

  await page.keyboard.press('Control+z');
  await expectPara(request, path, 0, '빛글 시험 1-1');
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
  await expect(ok).toBeFocused();
  // 카드와 표시가 있는 동안 글자 도구는 겹쳐 뜨지 않는다.
  await expect(page.getByRole('toolbar', { name: '글자 도구' })).toHaveCount(0);

  // 아직 보지 않은 곳이 있으면 Enter는 다음 곳으로 간다.
  await page.keyboard.press('Enter');
  await expect(card(page)).toContainText('2 / 3');
  await page.keyboard.press('Delete');
  await expect(card(page)).toContainText('AI 제안 2 / 3 2곳을 이렇게 고칠까요?');
  await expect(page.locator('[data-testid="ai-mark"].excluded')).toHaveCount(1);
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/ai-many-${theme}.png` });
  await page.keyboard.press('ArrowRight');
  await expect(card(page)).toContainText('3 / 3');
  // 종이 위 표시를 눌러 빼고 다시 넣는다. 초점은 카드에 남는다.
  const third = page.locator('[data-testid="ai-mark"][data-index="2"]').first();
  await third.click();
  await expect(card(page)).toContainText('AI 제안 3 / 3 1곳을 이렇게 고칠까요?');
  await third.click();
  await expect(ok).toHaveText(/반영/);
  await expect(ok).toBeFocused();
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
  const select = async () => {
    await clickGlyph(page, '빛', { side: 'before' });
    for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowRight');
  };
  const slow = await slowAnswer(page, 1500);
  await select();
  await bar(page).fill('더 공손하게');
  await bar(page).press('Enter');
  await slow.sent;
  await bar(page).fill('다음에 부탁할 말');
  await expect(card(page)).toBeVisible();
  await expect(bar(page)).toHaveValue('다음에 부탁할 말');
  await expect(bar(page)).toBeFocused();
  // 막대의 Esc는 카드만 닫는다.
  await page.keyboard.press('Escape');
  await expect(card(page)).toBeHidden();
  await expect(bar(page)).toHaveValue('다음에 부탁할 말');

  // 종이로 돌아가 한글을 조합하는 동안 답이 온다: 제안은 버리고 조합은 이어진다.
  await page.unroute(/\/cmd\/ai_suggest$/);
  const again = await slowAnswer(page, 1500);
  await select();
  await bar(page).fill('더 공손하게');
  await bar(page).press('Enter');
  await again.sent;
  await clickGlyph(page, '험');
  const cdp = await page.context().newCDPSession(page);
  for (const text of ['ㅎ', '하']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await expect(page.getByText('문서가 바뀌어 제안을 버렸습니다', { exact: false })).toBeVisible();
  await expect(card(page)).toBeHidden();
  await cdp.send('Input.imeSetComposition', { text: '한', selectionStart: 1, selectionEnd: 1 });
  await cdp.send('Input.insertText', { text: '한' });
  await page.keyboard.type('Q');
  await expectPara(request, path, 0, '빛글 시험한Q 1-1');
  await expect(bar(page)).toHaveValue('더 공손하게');
});

test('기다리는 동안 다른 문서를 보고 와도 제안을 받을 수 있다', async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwp', `ai-away-a-${theme}`);
  const b = await workCopy(request, 'edit-table.hwp', `ai-away-b-${theme}`);
  await openDocs(page, theme, [b, a], { effects: 'plain' });
  const tab = (path: string) => page.getByRole('tab', { name: path.slice(path.lastIndexOf('/') + 1) });
  await expect(page.getByRole('tab')).toHaveCount(2);
  await tab(a).click();
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  const slow = await slowAnswer(page, 1500);
  await clickGlyph(page, '빛', { side: 'before' });
  for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await bar(page).fill('더 공손하게');
  const answered = page.waitForResponse(/\/cmd\/ai_suggest$/);
  await bar(page).press('Enter');
  await slow.sent;
  await tab(b).click();
  await answered;
  // 다른 문서 위에는 카드도 표시도 없다. 그 문서의 막대에서 Esc를 눌러도 저쪽 제안은 남는다.
  await page.waitForTimeout(300);
  await expect(card(page)).toBeHidden();
  await expect(page.getByTestId('ai-mark')).toHaveCount(0);
  await bar(page).fill('적다 만 말');
  await bar(page).press('Escape');
  await expect(bar(page)).toHaveValue('');
  await tab(a).click();
  await expect(card(page)).toContainText('빛글 (고침)');
  await expect(card(page).locator('button.ok')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(card(page)).toBeHidden();
  await expectPara(request, a, 0, '빛글 (고침) 시험 1-1');
});
