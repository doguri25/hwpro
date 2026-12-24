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
    await r.fulfill(answer({ opened: true }));
  });
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `storage-${theme}`));
  await command(page, '/설정');
  const section = page.getByTestId('storage-section');
  await expect(section.getByTestId('storage-items')).toContainText('파일');
  await expect(section).not.toContainText(/[/\\]/);
  await section.getByTestId('storage-open').click();
  await expect.poll(() => asked).toEqual(['{}']);
  await expect(section.getByTestId('storage-note')).toHaveCount(0);
  await section.getByTestId('storage-open').scrollIntoViewIfNeeded();
  await shot(page, `settings-storage-${theme}`);
  expect(foreignRequests(guard.requests())).toEqual([]);
});

// 개발 서버에는 운영체제를 만지는 것이 없어 `defaults_*`의 답을 여기서 만든다.
async function fakeDefaults(page: Page): Promise<string[]> {
  const asked: string[] = [];
  let now = { supported: true, isDefault: false, canUndo: false, ask: true, opens: [] as string[], manual: [] as string[] };
  await page.route(`${DEV_URL}/cmd/defaults_*`, async (r) => {
    const name = r.request().url().split('/').pop()!;
    asked.push(name);
    if (name === 'defaults_asked') now = { ...now, ask: false };
    if (name === 'defaults_set') now = { ...now, isDefault: true, canUndo: true, ask: false, opens: ['hwp', 'hwpx'] };
    // 우분투의 흔한 결과: hwp는 다른 앱으로 넘어가고 hwpx는 열 앱이 없어 남는다.
    if (name === 'defaults_unset') now = { ...now, isDefault: false, ask: false, opens: ['hwpx'], manual: ['hwpx'] };
    await r.fulfill(answer(now));
  });
  return asked;
}

test('asks once, quietly, whether to open hwp with this app; settings turns it off and on', async ({ page, request, theme, guard }) => {
  const asked = await fakeDefaults(page);
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `defaults-${theme}`));
  const pill = page.getByTestId('default-pill');
  await expect(pill).toContainText('hwp와 hwpx를 늘 빛글로 열까요?', { timeout: 20_000 });
  await shot(page, `default-ask-${theme}`);
  expect(asked).toEqual(['defaults_status', 'defaults_asked']);
  await pill.getByRole('button', { name: '그렇게 하기' }).click();
  await expect(pill).toHaveCount(0);
  await expect(page.getByText('이제 hwp와 hwpx를 빛글로 엽니다.')).toBeVisible();
  await command(page, '/설정');
  const section = page.getByTestId('defaults-section');
  await expect(section.getByTestId('defaults-state')).toHaveText('hwp와 hwpx를 빛글로 엽니다.');
  await section.scrollIntoViewIfNeeded();
  await shot(page, `default-settings-${theme}`);
  await section.getByRole('button', { name: '기본 앱에서 빼기' }).click();
  await expect(section.getByRole('button', { name: '기본 앱으로 쓰기' })).toBeVisible();
  await expect(section.getByTestId('defaults-state')).toHaveText('hwp와 hwpx를 늘 빛글로 열도록 정해 두지 않았습니다. 지금은 hwpx가 빛글로 열립니다.');
  await expect(section.getByTestId('defaults-note')).toContainText('hwpx는 빛글 대신 열 앱을 정하지 못해');
  await expect(page.getByText('이제 hwp와 hwpx를 빛글로 엽니다.')).toHaveCount(0);
  await shot(page, `default-settings-left-${theme}`);
  expect(asked.filter((n) => n === 'defaults_asked')).toHaveLength(1);
  expect(foreignRequests(guard.requests())).toEqual([]);
});
