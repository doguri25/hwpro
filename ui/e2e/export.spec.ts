// PDF 내보내기 카드(첫 바퀴 B4): `/pdf` → Enter 한 번 → 원본 옆에 PDF가 생기고 알림이 뜬다. 오로라 테마만 본다.
import type { APIRequestContext, Page } from '@playwright/test';
import { DEV_URL } from './env';
import { cmd, expect, openForEdit, test, workCopy } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const note = (page: Page) => page.locator('p.note');

/** 시험 문서 폴더의 파일이 있는지: 엔진이 열 수 없는 파일(PDF)이라도 있으면 `NOT_FOUND`가 아닌 다른 오류가 온다. */
async function fileExists(request: APIRequestContext, path: string): Promise<boolean> {
  const res = await request.post(`${DEV_URL}/cmd/dev_inspect_file`, { data: { path }, headers: { 'Content-Type': 'application/json' } });
  if (res.ok()) return true;
  const body = (await res.json()) as { error?: { code?: string } };
  return body.error?.code !== 'NOT_FOUND';
}

test('pdf_card_enter_exports_beside', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', 'pdfexport');
  const pdf = path.replace(/\.hwpx$/, '.pdf');
  await cmd(request, 'dev_alter_file', { path: pdf, op: 'remove' }).catch(() => {});
  await openForEdit(page, theme, path);

  await bar(page).fill('/pdf');
  await bar(page).press('Enter');
  const card = page.getByRole('dialog', { name: 'PDF로 내보내기' });
  await expect(card).toBeVisible();
  const name = pdf.slice(pdf.lastIndexOf('/') + 1);
  await expect(card.getByTestId('pdf-name')).toHaveText(name);
  await expect(card.getByTestId('pdf-place')).toHaveText('원본과 같은 폴더');
  await expect(card).toBeFocused();

  await page.keyboard.press('Enter');
  await expect(note(page)).toHaveText(`${name}로 내보냈습니다`);
  await expect(card).toBeHidden();
  expect(await fileExists(request, pdf)).toBe(true);
  await cmd(request, 'dev_alter_file', { path: pdf, op: 'remove' }).catch(() => {});
  expect(await fileExists(request, pdf)).toBe(false); // 확인 방법이 헛돌지 않는다는 반대 확인
});
