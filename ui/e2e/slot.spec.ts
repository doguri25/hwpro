// 받은 양식의 채울 곳(누름틀)을 Tab으로 옮겨 다니며 채운다. 문서는 `testkit::form_fixture`.
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { clickGlyph, cmd, editBox, expect, inspectFile, notice, openForEdit, pillState, test, workCopy } from './fixtures';
import type { APIRequestContext, Page } from '@playwright/test';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
/** 저장된 파일의 글에서 빈 문단을 뺀 것. */
const saved = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).paragraphs.filter((t) => t !== '');
const LABELS = ['신청서', '이름', '소속', '비고', '마지막 문단'];
const sorted = (texts: string[]) => [...texts].sort();

for (const ext of ['hwp', 'hwpx'])
  test(`양식(${ext}): 열면 알리고, Tab으로 칸과 본문을 차례로 채워 저장한다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `form.${ext}`, `slot-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    await expect(notice(page)).toContainText('채울 곳이 3군데 남았습니다. Tab을 누르면 차례로 갑니다.');
    await shot(page, `slot-open-${ext}-${theme}`);
    // 문서를 누르지 않아도 글쇠가 종이로 간다.
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.press('Tab');
    await page.keyboard.type('홍길동');
    await page.keyboard.press('Tab');
    await page.keyboard.type('교무부');
    // 글 사이의 틀은 안내문이 글과 겹쳐 종이에는 표지만 있고, 커서가 가면 안내문이 줄 위에 뜬다.
    const guide = page.locator('.slot-guide');
    await expect(page.locator('[data-rhwp-slot="0/3/4"] > path[fill="#ff0000"]')).toBeVisible();
    await expect(guide).toHaveCount(0);
    await page.keyboard.press('Tab');
    await expect(guide).toHaveText('기간을 적으세요');
    await shot(page, `slot-guide-${ext}-${theme}`);
    await page.keyboard.type('3월');
    await expect(guide).toHaveCount(0);
    await expect(page.locator('[data-rhwp-slot]')).toHaveCount(0);
    await page.keyboard.press('Tab');
    await expect(notice(page)).toContainText('채울 곳을 모두 채웠습니다.');
    // 표에 줄이 늘지 않았고, 저마다 제자리에 들어갔다.
    const want = sorted([...LABELS, '홍길동', '교무부', '기간은 3월까지']);
    await expect.poll(async () => sorted(await saved(request, path)), { timeout: 20_000 }).toEqual(want);
    // 앞으로 돌아가면 값을 통째로 고른다: 바로 치면 갈아 끼운다.
    await page.keyboard.press('Shift+Tab');
    await expect(page.locator('.overlay .sel').first()).toBeAttached();
    await shot(page, `slot-value-${ext}-${theme}`);
    await page.keyboard.type('연구부');
    await expect.poll(async () => sorted(await saved(request, path)), { timeout: 20_000 }).toEqual(sorted([...LABELS, '홍길동', '연구부', '기간은 3월까지']));
    // 다 채워 저장한 문서는 다시 열어도 알리지 않는다.
    await openForEdit(page, theme, path);
    await expect(pillState(page)).toBeAttached();
    expect(await cmd(request, 'dev_inspect_file', { path })).toMatchObject({ pageCount: 1 });
    await expect(notice(page)).not.toContainText('채울 곳이');
  });

test('쉬지 않고 Tab을 세 번 누르고 친 글은 셋째 채울 곳에 들어가고, /채울곳은 남은 곳으로 간다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'form.hwpx', `slot-fast-${theme}`);
  await openForEdit(page, theme, path);
  await expect(notice(page)).toContainText('3군데');
  await expect(editBox(page)).toBeFocused();
  for (let i = 0; i < 3; i++) await page.keyboard.press('Tab', { delay: 0 });
  await page.keyboard.type('3월');
  await expect.poll(async () => sorted(await saved(request, path)), { timeout: 20_000 }).toEqual(sorted([...LABELS, '기간은 3월까지']));
  await bar(page).fill('/채울');
  await expect(page.getByRole('option', { name: /채울곳/ })).toContainText('2군데 남음');
  await page.keyboard.press('Enter');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('홍길동');
  await expect.poll(async () => sorted(await saved(request, path)), { timeout: 20_000 }).toEqual(sorted([...LABELS, '홍길동', '기간은 3월까지']));
});

test('알림을 보고 제목을 누른 뒤의 Tab도 첫 빈 곳으로 가고, 마지막에서는 남은 곳으로 가는 길을 알린다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'form.hwpx', `slot-press-${theme}`);
  await openForEdit(page, theme, path);
  await expect(notice(page)).toContainText('3군데');
  await clickGlyph(page, '신', { side: 'before' });
  await page.keyboard.press('Tab');
  await page.keyboard.type('홍길동');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await page.keyboard.type('3월');
  await page.keyboard.press('Tab');
  await expect(notice(page)).toContainText('마지막 채울 곳입니다. 빈 곳이 1군데 남았습니다. /채울곳으로 갑니다.');
  await expect.poll(async () => sorted(await saved(request, path)), { timeout: 20_000 }).toEqual(sorted([...LABELS, '홍길동', '기간은 3월까지']));
});

test('한글을 조합하다가 Tab을 누르면 마지막 글자까지 그 자리에 들어간다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'form.hwpx', `slot-ime-${theme}`);
  await openForEdit(page, theme, path);
  await expect(notice(page)).toContainText('3군데');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Tab');
  const ime = await page.context().newCDPSession(page);
  const syllable = async (steps: string[]) => {
    for (const text of steps) await ime.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
  };
  await syllable(['ㅎ', '하', '한']);
  await page.keyboard.press('Tab');
  await syllable(['ㄱ', '그', '글']);
  await page.keyboard.press('Tab');
  await page.keyboard.type('3월');
  await expect.poll(async () => sorted(await saved(request, path)), { timeout: 20_000 }).toEqual(sorted([...LABELS, '한', '글', '기간은 3월까지']));
});
