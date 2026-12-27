// 바뀐 곳 보기: 저장 상태를 누르거나 `/바뀐 곳`. 견줌은 진짜 핵심부가 받은 원본과 한다.
import { cmd, editBox, expect, openForEdit, test, workCopy, SAVED_PILL } from './fixtures';
import type { Page } from '@playwright/test';

const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' }).or(page.getByRole('combobox', { name: '입력 막대' }));
const state = (page: Page) => page.locator('.pill.current .state');
const card = (page: Page) => page.getByRole('region', { name: '저장 상태' });
const changes = (page: Page) => card(page).getByRole('group', { name: '바뀐 곳' });
const marks = (page: Page) => page.locator('.mark[data-kind]');

test('바뀐 곳: 원본 그대로, 고친 뒤 하나씩 옮기고 Esc로 닫는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `changes-${theme}`);
  await openForEdit(page, theme, path);
  await state(page).click();
  // 보관본이 없으면 "원본 그대로"라고 하지 않는다. 같은 내용을 앞서 저장한 적이 있으면(다른 테마의 시험) 견줄 수 있어 말한다.
  await expect(changes(page)).toContainText(/연 뒤로 고치지 않았습니다|원본 그대로/);
  await expect(marks(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(card(page)).toHaveCount(0);

  await editBox(page).focus();
  await editBox(page).pressSequentially('Z');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await editBox(page).pressSequentially('Q');
  // 알약의 "저장됨"은 앞 상태일 수 있다: 파일에 담길 때까지 본다.
  await expect.poll(async () => (await cmd<{ paragraphs: string[] }>(request, 'dev_inspect_file', { path })).paragraphs.join('')).toContain('Q');
  await expect(state(page)).toHaveText(SAVED_PILL);
  await state(page).click();
  await expect(changes(page)).toContainText('나머지 글은 원본 그대로');
  await expect(changes(page)).toContainText('모양만 바꾼 곳');
  const n = await marks(page).count();
  expect(n).toBeGreaterThan(0);
  await expect(changes(page)).toBeFocused();
  await expect(page.locator('.mark.now')).toHaveCount(1);
  await expect(changes(page)).toContainText(`1 / ${n}`);
  await page.keyboard.press('Enter');
  await expect(changes(page)).toContainText(`${n > 1 ? 2 : 1} / ${n}`);
  await page.keyboard.press('ArrowUp');
  await expect(changes(page)).toContainText(`1 / ${n}`);
  await shot(page, `changes-${theme}`);
  await page.keyboard.press('Escape');
  await expect(card(page)).toHaveCount(0);
  await expect(marks(page)).toHaveCount(0);

  // 막대의 명령으로도 열린다.
  await bar(page).fill('/바뀐 곳');
  await bar(page).press('Enter');
  await expect(changes(page)).toContainText('글이 바뀐 곳');
  await expect(bar(page)).toHaveValue('');
});

test('바뀐 곳: 새 문서는 까닭을 말한다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `changes-new-${theme}`));
  await bar(page).fill('/새문서');
  await bar(page).press('Enter');
  await expect(page.locator('.pill.current .name')).toContainText('새 문서');
  await state(page).click();
  await expect(changes(page)).toContainText('새로 만든 문서');
  await shot(page, `changes-new-${theme}`);
});
