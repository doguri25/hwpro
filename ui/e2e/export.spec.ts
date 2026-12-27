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

test('the print card grays duplex, and a silent printer service closes it with a note', async ({ page, request, theme }) => {
  const printers = [{ name: 'Office_Laser', isDefault: true, duplex: false }, { name: 'Color_Inkjet', isDefault: false, duplex: true }];
  const headers = { 'access-control-allow-origin': '*' };
  const answer = (body: unknown) => ({ status: 200, contentType: 'application/json', headers, body: JSON.stringify(body) });
  const failure = (code: string, message: string) => ({ status: 400, contentType: 'application/json', headers, body: JSON.stringify({ error: { code, message } }) });
  let silent = false;
  await page.route(`${DEV_URL}/cmd/print_list`, (r) =>
    r.fulfill(silent ? failure('PRINTER_SILENT', '프린터 목록을 읽지 못했습니다. 잠시 뒤 다시 열어 주세요.') : answer({ printers })));
  await page.route(`${DEV_URL}/cmd/print_duplex`, (r) => {
    const name = (r.request().postDataJSON() as { printer: string }).printer;
    return r.fulfill(answer({ duplex: printers.find((p) => p.name === name)?.duplex ?? null, duplexNone: false }));
  });
  await page.route(`${DEV_URL}/cmd/doc_print`, (r) =>
    r.fulfill(failure('PRINT_UNSURE', '프린터가 답하지 않아 보냈는지 알 수 없습니다. 인쇄 대기열을 확인해 주세요.')));
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `print-silent-${theme}`));
  await bar(page).fill('/인쇄');
  await bar(page).press('Enter');
  const card = page.getByTestId('print-card');
  await expect(card.getByRole('checkbox')).toBeDisabled();
  await expect(card.getByTestId('print-duplex-why')).toHaveText('이 프린터는 양면을 지원하지 않습니다.');
  await card.getByRole('combobox').selectOption('Color_Inkjet');
  await expect(card.getByRole('checkbox')).toBeEnabled();
  await card.locator('#print-copies').press('Enter');
  await expect(card).toBeHidden();
  await expect(note(page)).toHaveText('프린터가 답하지 않아 보냈는지 알 수 없습니다. 인쇄 대기열을 확인해 주세요.');
  silent = true;
  await bar(page).fill('/인쇄');
  await bar(page).press('Enter');
  // 보냈는지 모른다는 글은 바로 다음 알림 뒤에도 이어 보인다.
  await expect(note(page)).toContainText('프린터 목록을 읽지 못했습니다. 잠시 뒤 다시 열어 주세요.');
  await expect(note(page)).toContainText('보냈는지 알 수 없습니다');
  await expect(card).toBeHidden();
});
