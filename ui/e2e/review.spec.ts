// 맞춤법과 문장 검토(`/맞춤법`): 보낼 글을 카드로 보이고 → Enter → 한 곳씩 받아들이거나 넘기고 → 받아들인 것만 저장된다.
// 개발 서버의 가짜 AI는 흔한 잘못 몇 가지만 찾는다. `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import type { Page } from '@playwright/test';
import { clickGlyph, cmd, editBox, expect, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';

test.beforeEach(async ({ request }) => void (await cmd(request, 'ai_off_clear', {})));

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const sendCard = (page: Page) => page.getByTestId('send-card');
const card = (page: Page) => page.getByTestId('ai-card');
/** 막 뜬 카드에 친 Enter는 듣지 않는다. 사람이 읽는 만큼 기다린다. */
const read = (page: Page) => page.waitForTimeout(700);

async function typeLine(page: Page, text: string): Promise<void> {
  await clickGlyph(page, '첫', { side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.insertText(text);
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 고른 것이 없으면 문서 전체를 보고, 받아들인 것만 저장한다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `format.${ext}`, `review-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    await typeLine(page, '몇일 뒤에 오면 되요. ');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[0]).toContain('몇일 뒤에');
    await page.keyboard.press('Control+f');
    await bar(page).fill('/맞춤법');
    await page.keyboard.press('Enter');
    await expect(sendCard(page)).toBeVisible();
    await expect(sendCard(page)).toContainText('몇일 뒤에 오면 되요. 첫 문단 글');
    await expect(sendCard(page)).toContainText('칸 첫째');
    if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/review-send-${theme}.png` });
    for (let k = 0; k < 30 && (await sendCard(page).count()); k++) {
      await read(page);
      await page.keyboard.press('Enter');
    }
    await expect(card(page)).toContainText('맞춤법·문장 검토 1 / 2');
    await expect(card(page)).toContainText("맞춤법: '며칠'이 맞습니다.");
    if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/review-card-${theme}.png` });
    await read(page);
    await page.keyboard.press('Enter'); // 받아들인다
    await expect(card(page)).toContainText('맞춤법·문장 검토 2 / 2');
    await read(page);
    await page.keyboard.press('Delete'); // 넘긴다
    await expect(card(page)).toContainText('이 곳은 넘겼습니다.');
    await read(page);
    await page.keyboard.press('Enter');
    // 카드 안에도 같은 모양의 알림 줄이 있다.
    await expect(card(page)).toHaveCount(0);
    await expect(notice(page)).toHaveText('2곳 가운데 1곳을 고쳤습니다. Ctrl+Z로 되돌릴 수 있습니다.');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[0]).toBe('며칠 뒤에 오면 되요. 첫 문단 글');
  });
}

test('돌아가기를 누르면 아무것도 보내지 않는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `review-back-${theme}`);
  await openForEdit(page, theme, path);
  let sent = 0;
  page.on('request', (r) => void (r.url().endsWith('/cmd/ai_suggest') && sent++));
  await page.keyboard.press('Control+f');
  await bar(page).fill('/맞춤법');
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(sendCard(page)).toHaveCount(0);
  expect(sent).toBe(0);
});
