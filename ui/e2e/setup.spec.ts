// 앱이 쓰는 폴더 보기와 기본 앱으로 쓸지 묻기. 개발 서버에는 운영체제를 건드리는 것이 없어야 하므로, 여는 일과 기본 앱의 답은
// 여기서 가로채 준다(핵심부의 규칙은 cargo 시험이 본다).
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import type { Page } from '@playwright/test';
import { DEV_URL } from './env';
import { expect, foreignRequests, openForEdit, test, workCopy } from './fixtures';

const answer = (body: unknown) => ({ contentType: 'application/json', headers: { 'access-control-allow-origin': '*' }, body: JSON.stringify(body) });

async function command(page: Page, text: string): Promise<void> {
  await page.getByRole('textbox', { name: '입력 막대' }).fill(text);
  await page.keyboard.press('Enter');
}

async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

test('settings island shows what the app keeps here and asks to open the folder', async ({ page, request, theme, guard }) => {
  const asked: string[] = [];
  await page.route(`${DEV_URL}/cmd/data_open`, async (r) => {
    asked.push(r.request().postData() ?? '');
    await r.fulfill(answer({ opened: false }));
  });
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `storage-${theme}`));
  await command(page, '/설정');
  const section = page.getByTestId('storage-section');
  await expect(section.getByTestId('storage-items')).toContainText('파일');
  await expect(section).not.toContainText(/[/\\]/);
  await section.getByTestId('storage-open').click();
  await expect(section.getByTestId('storage-note')).toHaveText('아직 둔 것이 없습니다.');
  expect(asked).toEqual(['{}']);
  await section.getByTestId('storage-note').scrollIntoViewIfNeeded();
  await shot(page, `settings-storage-${theme}`);
  expect(foreignRequests(guard.requests())).toEqual([]);
});
