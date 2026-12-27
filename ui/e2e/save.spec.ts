// 저장: 자동 저장과 알약 상태, 저장할 곳 필요(읽기 전용·다른 프로그램이 바꿈·임시 폴더), 다른 곳에 저장,
// 받은 원본으로 되돌리기, 지금 저장(Ctrl+S), 잃지 않는 닫기(확인 카드), hwpx 자동 저장.
// 개발 서버는 조용한 시간 200ms(BITGEUL_SAVE_QUIET_MS)로 돈다. 장면마다 시험 문서의 사본(work/…)을 연다.
import type { APIRequestContext, Page } from '@playwright/test';
import {
  clickGlyph,
  cmd,
  editBox,
  expect,
  inspectFile,
  openDocs,
  openForEdit,
  paperText,
  pillState,
  screenState,
  slowEdits,
  tabs,
  test,
  workCopy,
  SAVED_PILL,
} from './fixtures';

const P11 = '빛글 시험 1-1';
const READ_ONLY = '읽기 전용이라 그 자리에 저장할 수 없습니다. 다른 곳에 저장해 주세요.';
const CHANGED = '다른 프로그램이 이 파일을 바꿨습니다. 덮어쓰지 않았습니다. 다른 곳에 저장해 주세요.';
const TEMP = '메일 첨부 같은 임시 폴더의 파일입니다. 남겨 둘 곳에 저장해 주세요.';
const CLOSE_CARD = '저장되지 않은 고침이 있습니다';

interface Summary {
  docId: string;
  name: string;
}

async function para0(request: APIRequestContext, path: string): Promise<string> {
  return (await inspectFile(request, path)).paragraphs[0];
}

async function docId(request: APIRequestContext, name: string): Promise<string> {
  const d = (await cmd<Summary[]>(request, 'doc_list')).find((x) => path_name(x.name) === name);
  if (!d) throw new Error(`열린 문서에 ${name}이 없다`);
  return d.docId;
}

const path_name = (p: string) => p.slice(p.lastIndexOf('/') + 1);

/** 첫 문단 "빛글 시험" 뒤를 누르고(입력칸에 초점이 온 것을 본 뒤) `text`를 친다. */
async function typeAtFirst(page: Page, text: string): Promise<void> {
  await clickGlyph(page, '험');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type(text);
}

const closeCard = (page: Page) => page.getByRole('alertdialog', { name: CLOSE_CARD });
const closeBtn = (page: Page, name: string) => page.getByRole('button', { name: `${name} 닫기` });

test('autosave turns the pill to 저장됨 and writes the file', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'autosave');
  await openForEdit(page, theme, path);
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('고치는 중');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  expect(await para0(request, path)).toBe('빛글 시험abc 1-1');
});

test('ctrl+s saves right away', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'savenow');
  await openForEdit(page, theme, path);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('고치는 중');
  await page.keyboard.press('Control+s');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  expect(await para0(request, path)).toBe('빛글 시험abc 1-1');
});

test('read-only file needs a location, shows the reason, then save-as saves', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'readonly');
  await cmd(request, 'dev_alter_file', { path, op: 'makeReadOnly' });
  const before = await inspectFile(request, path);
  await openForEdit(page, theme, path);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('저장할 곳 필요');
  await pillState(page).click();
  const card = page.getByRole('region', { name: '저장 상태' });
  await expect(card).toContainText(READ_ONLY);
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);

  const other = path.replace(/\.hwp$/, '-다른곳.hwp');
  await cmd(request, 'dev_alter_file', { path: other, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_save_as', { docId: await docId(request, path_name(path)), path: other });
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  expect(await para0(request, other)).toBe('빛글 시험abc 1-1');
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
});

test('a file changed on disk is not overwritten', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'changed');
  await openForEdit(page, theme, path);
  await cmd(request, 'dev_alter_file', { path, op: 'appendByte' });
  const before = await inspectFile(request, path);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('저장할 곳 필요');
  await pillState(page).click();
  await expect(page.getByRole('region', { name: '저장 상태' })).toContainText(CHANGED);
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
});

test('a file in the mail temp folder needs a location', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'mailtmp', 'mail-tmp');
  await openForEdit(page, theme, path);
  const before = await inspectFile(request, path);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('저장할 곳 필요');
  await pillState(page).click();
  await expect(page.getByRole('region', { name: '저장 상태' })).toContainText(TEMP);
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
});

test('revert to the received original after two saves, then typing works in the same tab', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'revert');
  const original = await inspectFile(request, path);
  await openForEdit(page, theme, path);
  await typeAtFirst(page, 'a');
  await expect.poll(() => para0(request, path)).toBe('빛글 시험a 1-1');
  await page.keyboard.type('b');
  await expect.poll(() => para0(request, path)).toBe('빛글 시험ab 1-1');
  await expect(pillState(page)).toHaveText(SAVED_PILL);

  await pillState(page).click();
  await page.getByRole('button', { name: '받은 원본으로 되돌리기' }).click();
  await page.getByRole('button', { name: '되돌리기', exact: true }).click();
  await expect.poll(async () => (await inspectFile(request, path)).sha256, { message: '파일 = 받은 원본' }).toBe(original.sha256);
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect.poll(() => paperText(page)).toContain('빛글시험1-1빛글시험1-2');
  await expect(tabs(page)).toHaveCount(1);

  // 같은 탭에서 바로 고친다(편집 세션이 다시 연 문서로 새로 만들어진다).
  await typeAtFirst(page, 'z');
  await expect.poll(() => para0(request, path)).toBe('빛글 시험z 1-1');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
});

test('closing right after typing saves before closing', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'closesave');
  await openForEdit(page, theme, path);
  await typeAtFirst(page, 'abc');
  await page.keyboard.press('Control+w');
  await expect(tabs(page)).toHaveCount(0);
  // 알약은 먼저 치워지고 핵심부의 닫기 답은 뒤에 온다.
  await expect.poll(() => cmd<unknown[]>(request, 'doc_list')).toEqual([]);
  expect(await para0(request, path)).toBe('빛글 시험abc 1-1');
});

test('close card: cancel keeps the tab, discard closes and leaves the file', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', 'closecard');
  await cmd(request, 'dev_alter_file', { path, op: 'makeReadOnly' });
  const before = await inspectFile(request, path);
  const name = path_name(path);
  await openForEdit(page, theme, path);
  await typeAtFirst(page, 'abc');
  // 알약이 "저장할 곳 필요"로 바뀌며 닫기 단추 자리가 밀린다. 바뀐 뒤에 누른다(아래 숨은 탭 시험과 같다).
  await expect(pillState(page)).toHaveText('저장할 곳 필요');

  await closeBtn(page, name).click({ force: true });
  const card = closeCard(page);
  await expect(card).toBeVisible();
  await expect(card).toContainText(`${READ_ONLY} 닫으면 고친 내용이 사라집니다.`);
  await card.getByRole('button', { name: '취소' }).click();
  await expect(card).toHaveCount(0);
  await expect(tabs(page)).toHaveCount(1);
  await expect(page.getByRole('tab', { name })).toBeFocused();

  // Mod+W도 같은 카드.
  await page.keyboard.press('Control+w');
  await expect(card).toBeVisible();
  await card.getByRole('button', { name: '저장하지 않고 닫기' }).click();
  await expect(tabs(page)).toHaveCount(0);
  // 알약은 먼저 치워지고 핵심부의 닫기 답은 뒤에 온다.
  await expect.poll(() => cmd<unknown[]>(request, 'doc_list')).toEqual([]);
  const after = await inspectFile(request, path);
  expect(after.sha256).toBe(before.sha256);
  expect(after.paragraphs[0]).toBe(P11);
});

test("another tab's close button moves to that tab and asks there", async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwp', 'closeother');
  const b = await workCopy(request, 'edit-long.hwp', 'closeother');
  await cmd(request, 'dev_alter_file', { path: a, op: 'makeReadOnly' });
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  const nameA = path_name(a);
  const nameB = path_name(b);
  await page.getByRole('tab', { name: nameA }).click();
  await expect(page.getByRole('tab', { name: nameA })).toHaveAttribute('aria-selected', 'true');
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('저장할 곳 필요');

  await page.getByRole('tab', { name: nameB }).click();
  await expect(page.getByRole('tab', { name: nameB })).toHaveAttribute('aria-selected', 'true');
  await closeBtn(page, nameA).click({ force: true });
  await expect(page.getByRole('tab', { name: nameA })).toHaveAttribute('aria-selected', 'true');
  await expect(closeCard(page)).toBeVisible();
  await closeCard(page).getByRole('button', { name: '취소' }).click();
  await expect(tabs(page)).toHaveCount(2);
});

test("closing a hidden tab right after typing there saves before closing", async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwp', 'closehidden');
  const b = await workCopy(request, 'edit-long.hwp', 'closehidden');
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  const nameA = path_name(a);
  const nameB = path_name(b);
  await page.getByRole('tab', { name: nameA }).click();
  await expect(page.getByRole('tab', { name: nameA })).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  await clickGlyph(page, '험');
  await expect(editBox(page)).toBeFocused();
  await slowEdits(page, 150);
  await page.keyboard.type('abcdefghij', { delay: 0 });
  await page.getByRole('tab', { name: nameB }).click();
  await closeBtn(page, nameA).click({ force: true });
  await expect(tabs(page)).toHaveCount(1);
  await expect(page.getByRole('tab', { name: nameB })).toHaveAttribute('aria-selected', 'true');
  await expect(closeCard(page)).toHaveCount(0);
  await expect.poll(async () => (await cmd<Summary[]>(request, 'doc_list')).map((d) => path_name(d.name))).toEqual([nameB]);
  expect(await para0(request, a)).toBe('빛글 시험abcdefghij 1-1');
});

test('hwpx: typing autosaves and the saved file holds the text', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', 'hwpx');
  await openForEdit(page, theme, path);
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('고치는 중');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  const after = await inspectFile(request, path);
  expect(after.paragraphs[0]).toBe('빛글 시험abc 1-1');
  expect(after.paragraphs[1]).toBe('빛글 시험 1-2');
  expect(after.pageCount).toBe(4);
});

test('after saving the pill counts changed text; typing hides it; a failed save shows none', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwp', `changedcount-${theme}`);
  await openForEdit(page, theme, path);
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await typeAtFirst(page, 'abc');
  await expect(pillState(page)).toHaveText('저장됨 · 글 바뀐 곳 1');
  await page.keyboard.type('d');
  await expect(pillState(page)).toHaveText('고치는 중');
  await expect(pillState(page)).toHaveText('저장됨 · 글 바뀐 곳 1');
  // 알약을 누르면 지금처럼 저장 카드가 열린다.
  await pillState(page).click();
  await expect(page.getByRole('region', { name: '저장 상태' })).toBeVisible();
  await page.keyboard.press('Escape');

  // 다른 프로그램이 파일을 바꾸면 저장하지 못하고, 수를 붙이지 않는다.
  await cmd(request, 'dev_alter_file', { path, op: 'appendByte' });
  await typeAtFirst(page, 'e');
  await expect(pillState(page)).toHaveText('저장할 곳 필요');
  await expect(pillState(page)).not.toContainText('바뀐 곳');
});
