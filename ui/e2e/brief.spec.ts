// 받은 공문의 기한(`/공문`): 규칙으로 찾아 목록으로 보이고 그 자리로 간다. 문서는 고치지 않는다.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { editBox, expect, foreignRequests, inspectFile, openForEdit, test, workCopy } from './fixtures';
import type { Page } from '@playwright/test';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

test.use({ deviceScaleFactor: 2 });

test('/공문: 기한을 목록으로 보고 Enter로 그 문단에 커서를 둔다', async ({ page, request, theme }) => {
  const sent: string[] = [];
  page.on('request', (r) => sent.push(r.url()));
  const path = await workCopy(request, 'brief.hwpx', `brief-${theme}`);
  const before = await inspectFile(request, path);
  await openForEdit(page, theme, path);
  await bar(page).fill('/공문');
  await page.keyboard.press('Enter');
  const card = page.getByRole('region', { name: '기한 3곳' });
  await expect(card).toBeVisible();
  await expect(card.locator('strong')).toHaveText(['2026. 12. 5.(토) 18:00', '12. 1.(화) ~ 12. 9.(수)', '12월 11일']);
  await expect(card.getByRole('option').nth(2)).toContainText('제출 기한');
  await expect(card).toContainText('본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등)은 살피지 않았습니다.');
  await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
  await shot(page, `brief-${theme}`);
  // 보기만 하고 닫으면 파일은 그대로다.
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
  await page.keyboard.press('ArrowDown');
  await expect(card.getByRole('option', { selected: true })).toContainText('신청 기간');
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  // 친 글은 그 문단의 날짜 앞에만 들어간다.
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('새');
  const after = before.paragraphs.map((t) => (t === '2. 신청 기간: 12. 1.(화) ~ 12. 9.(수)' ? '2. 신청 기간: 새12. 1.(화) ~ 12. 9.(수)' : t));
  expect(after).not.toEqual(before.paragraphs);
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs, { timeout: 15_000 }).toEqual(after);
  expect(foreignRequests(sent)).toEqual([]);
});

test('/공문: 칸의 기한으로도 간다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'brief.hwp', `brief-cell-${theme}`));
  await bar(page).fill('/공문');
  await page.keyboard.press('Enter');
  const card = page.getByRole('region', { name: '기한 3곳' });
  await expect(card).toBeVisible();
  // 맨 끝은 AI 줄이다.
  await page.keyboard.press('End');
  await page.keyboard.press('ArrowUp');
  await expect(card.getByRole('option', { selected: true })).toContainText('12월 11일');
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  await expect(page.getByRole('toolbar', { name: '표 도구' })).toBeVisible();
});

test('/공문: 마크다운에서도 된다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'brief.md', `brief-md-${theme}`));
  await bar(page).fill('/공문');
  await page.keyboard.press('Enter');
  const card = page.getByRole('region', { name: '기한 1곳' });
  await expect(card.locator('strong')).toHaveText(['12월 5일']);
  await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
  await page.keyboard.press('Escape');
  await expect(card).toHaveCount(0);
});

test('/공문: 기한 아래에 살펴볼 날짜가 따로 놓이고 이어서 간다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'brief-two.hwpx', `brief-two-${theme}`));
  await bar(page).fill('/공문');
  await page.keyboard.press('Enter');
  const card = page.getByRole('region', { name: '기한 2곳' });
  await expect(card.locator('strong')).toHaveText(['12. 5.(토)', '12. 7.(월) ~ 12. 11.(금)', '12. 9.(수)', '12. 15.(화)']);
  const look = card.getByRole('group', { name: '기한인지 살펴볼 날짜' });
  await expect(look.getByRole('option')).toContainText(['12. 9.(수)', '12. 15.(화)']);
  await page.keyboard.press('End');
  await page.keyboard.press('ArrowUp');
  await expect(look.getByRole('option', { selected: true })).toContainText('승강기');
  await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
  await shot(page, `brief-two-${theme}`);
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  await expect(editBox(page)).toBeFocused();
});
