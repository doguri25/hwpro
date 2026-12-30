// 양식 채우기(`/채우기`): 자료를 붙여 넣으면 이름이 맞는 빈칸에 값이 들고 → 나머지는 보낼 글을 보고 Enter → 고른 것만 한 번에 저장된다.
// 개발 서버의 가짜 AI는 `이름은 값` 꼴만 찾고, '보낸 사람'에는 자료에 없는 말을 붙인다. `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import type { Page } from '@playwright/test';
import { cmd, expect, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';

test.beforeEach(async ({ request }) => void (await cmd(request, 'ai_off_clear', {})));

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const card = (page: Page) => page.getByTestId('form-card');
const sendCard = (page: Page) => page.getByTestId('send-card');
const field = (page: Page, name: string) => card(page).getByRole('textbox', { name, exact: true });
const MATERIAL = '신청일: 3월 2일\n연락처는 010-1234-5678, 직위는 교사.\n보낸 사람은 홍길동\n\n이름\t학년\n가온\t3\n나린\t5';

async function open(page: Page): Promise<void> {
  await page.keyboard.press('Control+f');
  await bar(page).fill('/채우기');
  await page.keyboard.press('Enter');
  await expect(card(page)).toBeVisible();
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 붙여 넣고, 나머지는 AI로 찾아, 고른 것만 한 번에 넣는다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `apply-form.${ext}`, `form-${ext}-${theme}`);
    const before = (await inspectFile(request, path)).paragraphs;
    await openForEdit(page, theme, path);
    await open(page);
    await page.getByTestId('form-source').fill(MATERIAL);
    await expect(field(page, '이름 / 1')).toHaveValue('가온');
    await expect(field(page, '학년 / 2')).toHaveValue('5');
    await expect(field(page, '신청일')).toHaveValue('3월 2일');
    await expect(field(page, '성명')).toHaveValue('');
    if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/form-card-${theme}.png` });

    await page.getByTestId('form-ask').click();
    await expect(sendCard(page)).toContainText('연락처는 〔전화1〕');
    await expect(sendCard(page)).toContainText('신청 사유');
    await expect(sendCard(page)).not.toContainText('새봄초');
    if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/form-send-${theme}.png` });
    for (let k = 0; k < 10 && (await sendCard(page).count()); k++) {
      await page.waitForTimeout(700);
      await page.keyboard.press('Enter');
    }
    await expect(field(page, '연락처')).toHaveValue('010-1234-5678');
    await expect(field(page, '보낸 사람')).toHaveValue('홍길동 드림');
    // 자료에 없는 글이 든 값은 골라 두지 않는다.
    await expect(card(page).getByRole('checkbox', { name: '보낸 사람 넣기' })).not.toBeChecked();
    await field(page, '성명').fill('홍길동');
    await field(page, '성명').press('Control+Enter');
    await expect(card(page)).toHaveCount(0);
    await expect(notice(page)).toHaveText('8곳을 채웠습니다. Ctrl+Z로 되돌릴 수 있습니다.');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toContain('신청일: 3월 2일');
    const after = (await inspectFile(request, path)).paragraphs;
    expect(after.filter((p) => p.startsWith('보낸 사람'))).toEqual(before.filter((p) => p.startsWith('보낸 사람')));

    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(before);
  });
}

test('자료를 다음 사람 것으로 바꾸면, 직접 적어 둔 값 곁에 자료의 값이 보인다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'apply-form.hwpx', `form-next-${theme}`));
  await open(page);
  const theirs = page.getByTestId('form-theirs');
  await page.getByTestId('form-source').fill('성명: 김하나');
  await expect(field(page, '성명')).toHaveValue('김하나');
  await field(page, '직위').fill('교감');
  await page.getByTestId('form-source').fill('성명: 이두리\n직위: 교사');
  await expect(field(page, '성명')).toHaveValue('이두리');
  await expect(field(page, '직위')).toHaveValue('교감');
  await expect(theirs).toHaveText(['자료에는 교사']);
  await theirs.scrollIntoViewIfNeeded();
  if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/form-next-${theme}.png` });
  await field(page, '직위').fill('교사');
  await expect(theirs).toHaveCount(0);
});

test('돌아가기를 누르면 아무것도 보내지 않고 적던 것이 남는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'apply-form.hwp', `form-back-${theme}`);
  await openForEdit(page, theme, path);
  let sent = 0;
  page.on('request', (r) => void (r.url().endsWith('/cmd/ai_fill') && sent++));
  await open(page);
  await page.getByTestId('form-source').fill('직위는 교사');
  await page.getByTestId('form-ask').click();
  await expect(sendCard(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(card(page)).toBeVisible();
  await expect(page.getByTestId('form-source')).toHaveValue('직위는 교사');
  expect(sent).toBe(0);
});

/** 핵심부의 답은 받아 두고, 돌려주는 것을 부를 때 화면에 건넨다. */
async function late(page: Page): Promise<() => void> {
  let go: () => void = () => {};
  const gate = new Promise<void>((r) => (go = r));
  await page.route('**/cmd/ai_fill', async (route) => {
    if (route.request().method() !== 'POST') return route.continue();
    const response = await route.fetch();
    await gate;
    await route.fulfill({ response });
  });
  return go;
}

async function ask(page: Page): Promise<void> {
  await page.getByTestId('form-ask').click();
  await expect(sendCard(page)).toBeVisible();
  for (let k = 0; k < 10 && (await sendCard(page).count()); k++) {
    await page.waitForTimeout(700);
    await page.keyboard.press('Enter');
  }
  await expect(sendCard(page)).toHaveCount(0);
}

/** 사람이 하듯: 칸을 눌러 모두 고르고 붙여 넣는다. */
async function paste(page: Page, text: string): Promise<void> {
  await page.getByTestId('form-source').click();
  await page.keyboard.press('Control+a');
  await page.keyboard.insertText(text);
}

test('답을 기다리는 사이 번호의 오타를 고치면 옛 번호가 들어오지 않고, 다시 찾으면 새 번호가 든다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'apply-form.hwpx', `form-typo-${theme}`);
  await openForEdit(page, theme, path);
  await open(page);
  const go = await late(page);
  const material = '성명: 김하나\n연락처는 010-1111-2222, 직위는 교사.';
  await paste(page, material);
  await ask(page);
  await paste(page, material.replace('2222', '3333'));
  await expect(field(page, '성명')).toHaveValue('김하나');
  go();
  await expect(page.getByTestId('form-note')).toHaveText('채울 내용이 바뀌어 AI의 답을 쓰지 않았습니다. 다시 찾아 주세요.');
  await expect(field(page, '연락처')).toHaveValue('');
  if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/form-changed-${theme}.png` });
  await ask(page);
  await expect(field(page, '연락처')).toHaveValue('010-1111-3333');
  await page.getByTestId('form-put').click();
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs.join('\n')).toContain('010-1111-3333');
  expect((await inspectFile(request, path)).paragraphs.join('\n')).not.toContain('2222');
});

test('답을 기다리는 사이 맞은 것을 먼저 넣어도, 다시 열면 AI가 찾은 나머지를 넣을 수 있다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'apply-form.hwpx', `form-early-${theme}`);
  await openForEdit(page, theme, path);
  await open(page);
  const go = await late(page);
  await paste(page, '성명: 김하나\n연락처는 010-1111-2222, 직위는 교감.');
  await expect(field(page, '성명')).toHaveValue('김하나');
  await ask(page);
  await page.getByTestId('form-put').click();
  await expect(card(page)).toHaveCount(0);
  go();
  await expect(notice(page)).toHaveText('AI가 값을 찾았습니다. /채우기를 치면 볼 수 있습니다.');
  await open(page);
  await expect(field(page, '연락처')).toHaveValue('010-1111-2222');
  await expect(field(page, '직위')).toHaveValue('교감');
  await page.getByTestId('form-put').click();
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs.join('\n')).toMatch(/김하나[\s\S]*010-1111-2222[\s\S]*교감/);
});
