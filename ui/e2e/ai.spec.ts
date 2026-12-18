// 말로 고치기(첫 바퀴 D3) 연기 한 장면: 개발 서버의 가짜 AI 제공자(BITGEUL_AI_FAKE=1, 고른 글 뒤에 " (고침)")로
// 고르고 → 막대에 적고 Enter → 종이 위 네모와 제안 카드 → Enter로 반영 → Ctrl+Z 한 번에 돌아온다. 두 테마로 본다.
// 확인은 저장된 파일의 문단 글(dev_inspect_file)로 한다. `BITGEUL_SHOT_DIR`가 있으면 카드가 뜬 화면을 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { clickGlyph, expect, inspectFile, openForEdit, test, workCopy } from './fixtures';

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
