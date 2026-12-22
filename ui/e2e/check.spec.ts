// 공문 표기 검사(두 번째 바퀴 K1): `/검사` → 카드와 종이 위 표시 → Enter로 하나씩, "모두 고치기"로 한 번에 → 저장된 파일.
// 두 테마로 본다. 확인은 저장된 파일의 문단 글(dev_inspect_file)로 한다. `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { clickGlyph, expect, foreignRequests, inspectFile, openForEdit, test, workCopy, type Theme } from './fixtures';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const card = (page: Page) => page.getByRole('region', { name: /^표기 검사/ });
/** 가운데 아래 알림(카드의 까닭 줄도 `p.note`라 역할로 가른다). */
const notice = (page: Page) => page.locator('p.note[role="status"]');
const marks = (page: Page) => page.getByTestId('check-mark');
const button = (page: Page, name: RegExp) => card(page).getByRole('button', { name });

async function run(page: Page): Promise<void> {
  await bar(page).fill('/검사');
  await page.keyboard.press('Enter');
}

async function shot(page: Page, name: string, theme: Theme): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}-${theme}.png` });
}

async function expectPara(request: APIRequestContext, path: string, index: number, want: string): Promise<void> {
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs[index], { message: `문단 ${index}` }).toBe(want);
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: fix one by one, then all at once, one undo brings all back`, async ({ page, request, theme, guard }) => {
    const path = await workCopy(request, `letter.${ext}`, `check-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    const before = (await inspectFile(request, path)).paragraphs;
    await run(page);

    await expect(card(page)).toHaveAttribute('aria-label', '표기 검사 1 / 11');
    await expect(card(page)).toContainText('날짜 표기');
    await expect(card(page)).toContainText('2026. 11. 2.');
    await expect(bar(page)).toHaveValue('');
    await expect(button(page, /고치기 ?Enter/)).toBeFocused();
    await expect(marks(page)).toHaveCount(11);
    await expect(page.locator('.check-mark.current')).toHaveCount(1);
    // 줄마다 여백에 빛 띠 하나: 날짜·요일·시각이 있는 줄도 하나다.
    await expect(page.locator('.canvas .mark')).toHaveCount(7);
    if (ext === 'hwp') await shot(page, 'k1-card', theme);

    // Enter: 지금 것만 고치고 다음으로.
    await page.keyboard.press('Enter');
    await expect(card(page)).toHaveAttribute('aria-label', '표기 검사 1 / 10');
    await expect(card(page)).toContainText('2026년 12월 1일');
    await expectPara(request, path, 3, '1. 초등교육과-1234(2026. 11. 2.)호와 관련입니다.');

    // →: 고치지 않고 다음. 요일은 확실하지 않아 살펴보라고 한다.
    await page.keyboard.press('ArrowRight');
    await expect(card(page)).toContainText('요일');
    await expect(card(page)).toContainText('살펴보고');
    if (ext === 'hwp') await shot(page, 'k1-unsure', theme);

    // 모두 고치기: 확실한 것만.
    await button(page, /확실한 6곳 모두 고치기/).click();
    await expect(notice(page)).toContainText('6곳을 고쳤습니다.');
    await expect(card(page)).toHaveAttribute('aria-label', '표기 검사 1 / 4');
    await expect(button(page, /모두 고치기/)).toHaveCount(0);
    await expectPara(request, path, 5, '  가. 때: 2026. 12. 1.(수) 15:20');
    await expectPara(request, path, 14, '2026. 12. 1.');
    await expectPara(request, path, 16, '      명단 1부.  끝.');
    if (ext === 'hwp') await shot(page, 'k1-after', theme);

    // 카드에서 되돌리면 한 번에 돌아오고 다시 검사한다.
    await page.keyboard.press('Control+z');
    await expect(card(page)).toHaveAttribute('aria-label', /\/ 10$/);
    await expectPara(request, path, 5, before[5]);
    await expectPara(request, path, 14, before[14]);

    // Esc: 카드와 표시만 닫는다.
    await page.keyboard.press('Escape');
    await expect(card(page)).toBeHidden();
    await expect(marks(page)).toHaveCount(0);
    expect(foreignRequests(guard.requests())).toEqual([]);
  });
}

test('enter to the end leaves nothing to fix', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'letter.hwpx', `check-end-${theme}`);
  await openForEdit(page, theme, path);
  await run(page);
  for (let left = 11; left > 0; left--) {
    await expect(card(page)).toHaveAttribute('aria-label', `표기 검사 1 / ${left}`);
    await expect(button(page, /고치기 ?Enter/)).toBeFocused();
    await page.keyboard.press('Enter');
  }
  await expect(card(page)).toBeHidden();
  await expect(notice(page)).toContainText('모두 고쳤습니다.');
  await expectPara(request, path, 15, '붙임  1. 계획서 1부.');
  await expectPara(request, path, 16, '      2. 명단 1부.  끝.');
  // 다시 검사하면 0건.
  await run(page);
  await expect(notice(page)).toHaveText('고칠 표기를 찾지 못했습니다.');
  await expect(card(page)).toBeHidden();
  await shot(page, 'k1-nothing', theme);
});

test('locked paragraph is shown, skipped and counted', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'letter-locked.hwpx', `check-locked-${theme}`);
  await openForEdit(page, theme, path);
  await run(page);
  await expect(card(page)).toContainText('잠긴 문단이라 고칠 수 없습니다.');
  await expect(button(page, /고치기 ?Enter/)).toHaveCount(0);
  await expect(button(page, /다음/)).toBeFocused();
  await expect(page.locator('.check-mark.locked')).toHaveCount(1);
  await shot(page, 'k1-locked', theme);
  await button(page, /모두 고치기/).click();
  await expect(notice(page)).toContainText('6곳을 고쳤습니다.');
  await expect(notice(page)).toContainText('잠긴 1곳은 그대로입니다.');
  await expectPara(request, path, 3, '1. 초등교육과-1234(2026.11.2.)호와 관련입니다.');
  await expectPara(request, path, 7, '  다. 대상: 5학년 23명');
});

test('typing while the card is open checks again and keeps the caret', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'letter.hwp', `check-typing-${theme}`);
  await openForEdit(page, theme, path);
  await run(page);
  await expect(marks(page)).toHaveCount(11);
  // 버전(2026.12.1) 앞의 "2. 문의"를 손으로 "3. 문의"로 고친다.
  await clickGlyph(page, '문', { side: 'before' });
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Backspace');
  await page.keyboard.type('3');
  await expect(card(page)).toHaveAttribute('aria-label', /\/ 10$/);
  await expect(marks(page)).toHaveCount(10);
  await page.keyboard.type('3');
  await expectPara(request, path, 9, '33. 문의: 031-2026-1201, 버전 2026.12.1');
});
