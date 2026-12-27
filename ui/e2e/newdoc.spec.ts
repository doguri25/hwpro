// 새 문서 만들기(M3f): '+' 알약·첫 화면·Ctrl+N·Alt+N·/새문서로 빈 문서를 만들고, 이름을 정하기 전에도 이름 없는 폴더에
// 자동 저장되는지, 닫기 갈래(손대지 않음·취소·버리기·이름 정하기), 이름 정하기, 다시 켜기 흉내(dev_restart)를 본다. hwp·hwpx 둘 다.
// 이름 없는 파일은 경로 없이 `untitledFiles()`(파일 이름과 다시 연 글)로만 본다. 브라우저에는 저장할 곳을 고르는 창이 없으므로
// 이름 정하기는 `이름 정하기`를 눌러 알림을 본 뒤 개발 명령 `dev_save_as`(work/ 아래)로 한다.
// 장면마다 `clean`이 이름 없는 문서를 버리고 폴더를 비우므로 번호는 늘 1부터다.
import type { APIRequestContext, CDPSession, Page } from '@playwright/test';
import {
  cmd,
  docIdByName,
  docTablesAll,
  editBox,
  expect,
  inspectFile,
  newDocCmd,
  notice,
  pagePoint,
  paperText,
  paperSvg,
  pillState,
  reopenTables,
  restart,
  tabs,
  test,
  untitledFiles,
  workCopy,
  type Theme,
  SAVED_PILL,
} from './fixtures';

const SAVED = '새 문서 · 자동 저장됨';
const CLOSE_TITLE = '이름을 정하지 않은 문서입니다';
const NO_DIALOG = '저장할 곳을 고르는 창은 앱에서만 열립니다.';
const restored = (n: number) => `이름을 정하지 않은 문서 ${n}개를 다시 열었습니다.`;

const FORMATS = ['hwpx', 'hwp'] as const;
type Fmt = (typeof FORMATS)[number];

const plusPill = (page: Page) => page.getByRole('button', { name: '새 문서', exact: true });
const bar = (page: Page) => page.getByLabel('입력 막대');
const closeCard = (page: Page) => page.getByRole('alertdialog', { name: CLOSE_TITLE });
const cardBtn = (page: Page, name: string) => closeCard(page).getByRole('button', { name, exact: true });
const closeBtn = (page: Page, name: string) => page.getByRole('button', { name: `${name} 닫기` });
const saveCard = (page: Page) => page.locator('section[aria-label="저장 상태"]');
const currentTab = (page: Page) => page.locator('[role="tab"][aria-selected="true"]');

/** 이름 없는 파일 이름의 모양(`{만든ms}-{번호}.{확장자}`). */
const fileNameRe = (n: number, ext: Fmt) => new RegExp(`^\\d+-${n}\\.${ext}$`);

/** 앱 첫 화면(문서 없음)을 연다. */
async function home(page: Page, theme: Theme): Promise<void> {
  await page.goto(`/?theme=${theme}&effects=plain`);
}

/** 문서가 준비되고 쪽 그림·숨은 입력칸·커서가 붙을 때까지. */
async function ready(page: Page): Promise<void> {
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page)).toBeAttached();
  await expect(editBox(page)).toBeAttached();
  await expect(page.locator('.overlay .caret')).toBeAttached({ timeout: 30_000 });
}

/** 새로 만든 탭(이름 `name`)이 고르고 준비되어 종이에 초점이 갔는지. */
async function expectNewTab(page: Page, name: string): Promise<void> {
  await expect(currentTab(page)).toContainText(name);
  await ready(page);
  await expect(editBox(page)).toBeFocused();
}

/** 초점이 없는 빈 종이(새로 고침 뒤 등)에 커서를 둔다: 본문 왼쪽 위(쪽 px)를 누른다. */
async function focusPaper(page: Page): Promise<void> {
  await ready(page);
  const p = await pagePoint(page, { x: 160, y: 160 });
  await page.mouse.click(p.x, p.y);
  await expect(editBox(page)).toBeFocused();
}

/**
 * 글을 치고 이름 없는 자리에 자동 저장될 때까지. 빈 새 문서도 처음부터 `새 문서 · 자동 저장됨`이므로 `고치는 중`을 먼저 본다
 * (그러지 않으면 마지막 글자가 핵심부에 닿기 전에 지나간다).
 */
async function typeSaved(page: Page, text: string): Promise<void> {
  await page.keyboard.type(text);
  await expect(pillState(page)).toHaveText('고치는 중');
  await expect(pillState(page)).toHaveText(SAVED);
}

async function barCmd(page: Page, text: string): Promise<void> {
  await bar(page).fill(text);
  await bar(page).press('Enter');
}

/** 받은 문서 하나를 연 화면(‘+’ 알약은 탭이 있을 때 보인다). */
async function withReceived(page: Page, request: APIRequestContext, theme: Theme, scene: string): Promise<string> {
  const path = await workCopy(request, 'four-pages.hwp', scene);
  await page.goto(`/?theme=${theme}&effects=plain&open=${encodeURIComponent(path)}`);
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  return path.slice(path.lastIndexOf('/') + 1);
}

/** 이름 정하기(브라우저 길): `work/<scene>.<ext>`에 `dev_save_as`로 저장하고 그 경로를 준다. */
async function devName(request: APIRequestContext, docId: string, scene: string, ext: Fmt): Promise<string> {
  const path = `work/${scene}.${ext}`;
  await cmd(request, 'dev_alter_file', { path, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_save_as', { docId, path });
  return path;
}

test.describe('new document', () => {
  test('welcome 새 문서 makes 새 문서 1 with focus on the paper', async ({ page, request, theme }) => {
    await home(page, theme);
    await expect(tabs(page)).toHaveCount(0);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expectNewTab(page, '새 문서 1');
    await expect(tabs(page)).toHaveCount(1);
    // 손대지 않은 새 문서는 이름 없는 폴더에 파일이 없다.
    expect(await untitledFiles(request)).toEqual([]);
  });

  test("'+' pill makes 새 문서 1; typing autosaves into the untitled folder", async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-plus');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 1');
    await expect(tabs(page)).toHaveCount(2);
    await typeSaved(page, '가나');
    const files = await untitledFiles(request);
    expect(files.map((f) => f.fileName)).toEqual([expect.stringMatching(fileNameRe(1, 'hwpx'))]);
    expect(files[0].file.paragraphs).toEqual(['가나']);
  });

  for (const fmt of FORMATS) {
    test(`right button on the paper does not open the browser menu and typing goes on (${fmt})`, async ({ page, request, theme }) => {
      await home(page, theme);
      await page.getByRole('button', { name: '새 문서', exact: true }).click();
      await expectNewTab(page, '새 문서 1');
      if (fmt === 'hwp') {
        await barCmd(page, '/새문서 hwp');
        await expectNewTab(page, '새 문서 2');
      }
      await typeSaved(page, '가나');
      // 브라우저 메뉴는 화면 밖 창이라 볼 수 없다. 사건의 기본 동작이 막혔는지로 본다.
      await page.evaluate(() => {
        const w = window as unknown as { menus: boolean[] };
        w.menus = [];
        window.addEventListener('contextmenu', (e) => setTimeout(() => w.menus.push(e.defaultPrevented)));
      });
      // 글자 위, 빈 종이, 종이 밖 바탕.
      for (const at of [{ x: 118, y: 140 }, { x: 400, y: 500 }, { x: -20, y: 300 }]) {
        const p = await pagePoint(page, at);
        await page.mouse.click(p.x, p.y, { button: 'right' });
        await expect(editBox(page)).toBeFocused();
      }
      await expect.poll(() => page.evaluate(() => (window as unknown as { menus: boolean[] }).menus)).toEqual([true, true, true]);
      await typeSaved(page, '다라');
      const files = await untitledFiles(request);
      expect(files.map((f) => f.file.paragraphs)).toEqual([['가나다라']]);
    });
  }

  test('Ctrl+N and Alt+N each make one more new document', async ({ page, theme }) => {
    await home(page, theme);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expectNewTab(page, '새 문서 1');
    await page.keyboard.press('Control+n');
    await expectNewTab(page, '새 문서 2');
    await expect(tabs(page)).toHaveCount(2);
    await page.keyboard.press('Alt+n');
    await expectNewTab(page, '새 문서 3');
    await expect(tabs(page)).toHaveCount(3);
  });

  test('/새문서 hwp makes a hwp new document', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-cmd');
    await expect(bar(page)).toBeVisible();
    await barCmd(page, '/새문서 hwp');
    await expectNewTab(page, '새 문서 1');
    const id = await docIdByName(request, '새 문서 1');
    const s = await cmd<{ format: string | null }>(request, 'doc_status', { docId: id });
    expect(s.format).toBe('hwp');
    await typeSaved(page, '한');
    expect((await untitledFiles(request)).map((f) => f.fileName)).toEqual([expect.stringMatching(fileNameRe(1, 'hwp'))]);
  });

  for (const f of FORMATS) {
    test(`${f}: text and a paragraph split survive save and reopen`, async ({ page, request, theme }) => {
      await newDocCmd(request, f);
      await home(page, theme);
      await expect(currentTab(page)).toContainText('새 문서 1');
      await focusPaper(page);
      await page.keyboard.type('가나다');
      await page.keyboard.press('Enter');
      await typeSaved(page, '라마');
      const files = await untitledFiles(request);
      expect(files.map((x) => x.fileName)).toEqual([expect.stringMatching(fileNameRe(1, f))]);
      expect(files[0].file.paragraphs).toEqual(['가나다', '라마']);
      // 이름을 정한 파일을 다시 열어도 같다.
      const path = await devName(request, await docIdByName(request, '새 문서 1'), `nd-reopen-${f}`, f);
      expect((await inspectFile(request, path)).paragraphs).toEqual(['가나다', '라마']);
      expect(await untitledFiles(request)).toEqual([]);
    });

    test(`${f}: a table in a new document is saved`, async ({ page, request, theme }) => {
      await newDocCmd(request, f);
      await home(page, theme);
      await focusPaper(page);
      await typeSaved(page, '표 위');
      await barCmd(page, '/표 2x3');
      await expect(notice(page)).toHaveText('표 넣음');
      const id = await docIdByName(request, '새 문서 1');
      await expect.poll(async () => (await docTablesAll(request, id)).tables.length).toBe(1);
      await expect(pillState(page)).toHaveText(SAVED);
      const path = await devName(request, id, `nd-table-${f}`, f);
      const tables = await reopenTables(request, path);
      expect(tables.map((t) => [t.rows, t.cols])).toEqual([[2, 3]]);
      expect((await inspectFile(request, path)).paragraphs[0]).toBe('표 위');
    });
  }

  test('closing an untouched new document asks nothing and leaves no file', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-close-blank');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 1');
    await closeBtn(page, '새 문서 1').click({ force: true });
    await expect(tabs(page)).toHaveCount(1);
    await expect(closeCard(page)).toHaveCount(0);
    expect(await untitledFiles(request)).toEqual([]);
  });

  test('closing an edited new document: 취소 keeps the tab', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-close-cancel');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 1');
    await typeSaved(page, '가');
    await closeBtn(page, '새 문서 1').click({ force: true });
    await expect(closeCard(page)).toBeVisible();
    await expect(cardBtn(page, '이름 정하기')).toBeVisible();
    await cardBtn(page, '취소').click();
    await expect(closeCard(page)).toHaveCount(0);
    await expect(tabs(page)).toHaveCount(2);
    await expect(currentTab(page)).toContainText('새 문서 1');
    expect(await untitledFiles(request)).toHaveLength(1);
  });

  test('closing an edited new document: 버리기 removes the tab and the file', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-close-discard');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 1');
    await typeSaved(page, '가');
    expect(await untitledFiles(request)).toHaveLength(1);
    await closeBtn(page, '새 문서 1').click({ force: true });
    await cardBtn(page, '버리기').click();
    await expect(closeCard(page)).toHaveCount(0);
    await expect(tabs(page)).toHaveCount(1);
    await expect.poll(async () => (await untitledFiles(request)).length).toBe(0);
  });

  for (const f of FORMATS) {
    test(`${f}: closing an edited new document: 이름 정하기 then close`, async ({ page, request, theme }) => {
      await newDocCmd(request, f);
      await home(page, theme);
      await focusPaper(page);
      await typeSaved(page, '이름 정할 글');
      await closeBtn(page, '새 문서 1').click({ force: true });
      await cardBtn(page, '이름 정하기').click();
      // 브라우저에는 저장 창이 없다: 알리고 카드는 그대로.
      await expect(notice(page)).toHaveText(NO_DIALOG);
      await expect(closeCard(page)).toBeVisible();
      const path = await devName(request, await docIdByName(request, '새 문서 1'), `nd-close-name-${f}`, f);
      await cardBtn(page, '취소').click();
      // 이름을 정한 저장된 문서는 묻지 않고 닫힌다.
      await closeBtn(page, '새 문서 1').click({ force: true });
      await expect(tabs(page)).toHaveCount(0);
      await expect(closeCard(page)).toHaveCount(0);
      expect(await untitledFiles(request)).toEqual([]);
      expect((await inspectFile(request, path)).paragraphs).toEqual(['이름 정할 글']);
    });
  }

  test('naming from the pill card renames the tab and shows no revert row', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-name-pill');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 1');
    await typeSaved(page, '가');
    await pillState(page).click();
    await expect(saveCard(page)).toBeVisible();
    await expect(saveCard(page).getByRole('button', { name: '받은 원본으로 되돌리기' })).toHaveCount(0);
    await saveCard(page).getByRole('button', { name: '이름 정하기', exact: true }).click();
    await expect(notice(page)).toHaveText(NO_DIALOG);
    const path = await devName(request, await docIdByName(request, '새 문서 1'), 'nd-name-pill-doc', 'hwpx');
    // 지금 저장(Ctrl+S)이 핵심부에 물어 탭이 새 이름·상태를 받는다.
    await editBox(page).focus();
    await page.keyboard.press('Control+s');
    await expect(currentTab(page)).toContainText('nd-name-pill-doc.hwpx');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await pillState(page).click();
    await expect(saveCard(page)).toBeVisible();
    await expect(saveCard(page).getByRole('button', { name: '받은 원본으로 되돌리기' })).toHaveCount(0);
    expect(await untitledFiles(request)).toEqual([]);
    expect((await inspectFile(request, path)).paragraphs).toEqual(['가']);
  });

  test('restart brings back edited new documents with the same names and text', async ({ page, request, theme }) => {
    await home(page, theme);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expectNewTab(page, '새 문서 1');
    await typeSaved(page, '첫째');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 2');
    await typeSaved(page, '둘째');
    const back = await restart(request);
    expect(back.map((s) => s.name)).toEqual(['새 문서 1', '새 문서 2']);
    await page.reload();
    await expect(tabs(page)).toHaveCount(2);
    await expect(tabs(page).nth(0)).toContainText('새 문서 1');
    await expect(tabs(page).nth(1)).toContainText('새 문서 2');
    await expect(notice(page)).toHaveText(restored(2));
    const files = await untitledFiles(request);
    expect(files.map((x) => x.file.paragraphs)).toEqual([['첫째'], ['둘째']]);
    // 되살린 글은 화면에도 같다.
    await expect(currentTab(page)).toContainText('새 문서 1');
    await ready(page);
    await expect.poll(async () => paperSvg(page).evaluate((s) => [...s.querySelectorAll('text')].map((t) => t.textContent).join(''))).toBe('첫째');
  });

  test('an untouched new document leaves no trace after restart', async ({ page, request, theme }) => {
    await home(page, theme);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expectNewTab(page, '새 문서 1');
    expect(await restart(request)).toEqual([]);
    await page.reload();
    await expect(page.locator('.screen')).toHaveAttribute('data-state', 'empty');
    await expect(tabs(page)).toHaveCount(0);
    expect(await untitledFiles(request)).toEqual([]);
  });

  test('a restored document saves into the same file', async ({ page, request, theme }) => {
    await home(page, theme);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expectNewTab(page, '새 문서 1');
    await typeSaved(page, '가');
    const before = await untitledFiles(request);
    expect(before).toHaveLength(1);
    await restart(request);
    await page.reload();
    await expect(currentTab(page)).toContainText('새 문서 1');
    await focusPaper(page);
    await page.keyboard.press('Control+End');
    await typeSaved(page, '나');
    const after = await untitledFiles(request);
    expect(after.map((x) => x.fileName)).toEqual([before[0].fileName]);
    expect(after[0].file.sha256).not.toBe(before[0].file.sha256);
    expect(after[0].file.paragraphs).toEqual(['가나']);
  });

  test('/새마크다운: typing autosaves and comes back after restart', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-md');
    await barCmd(page, '/새마크다운');
    await expectNewTab(page, '새 문서 1');
    const s = await cmd<{ format: string | null }>(request, 'doc_status', { docId: await docIdByName(request, '새 문서 1') });
    expect(s.format).toBe('md');
    await typeSaved(page, '마크');
    expect((await untitledFiles(request)).map((f) => f.file.paragraphs)).toEqual([['마크']]);
    const back = await restart(request);
    expect(back.map((x) => x.name)).toEqual(['새 문서 1']);
    // 새로 고침은 주소의 `?open=`이 받은 문서를 다시 열어 앞으로 가져온다: 첫 화면 주소로 들어온다.
    await home(page, theme);
    await expect(currentTab(page)).toContainText('새 문서 1');
    await ready(page);
    await expect.poll(async () => paperSvg(page).evaluate((el) => [...el.querySelectorAll('text')].map((t) => t.textContent).join(''))).toBe('마크');
  });

  test('/새odt: paragraphs autosave, come back after restart and take a name', async ({ page, request, theme }) => {
    await withReceived(page, request, theme, 'nd-odt');
    await barCmd(page, '/새odt');
    await expectNewTab(page, '새 문서 1');
    const s = await cmd<{ format: string | null }>(request, 'doc_status', { docId: await docIdByName(request, '새 문서 1') });
    expect(s.format).toBe('odt');
    await typeSaved(page, '가나');
    await page.keyboard.press('Enter');
    await typeSaved(page, '다라');
    const files = await untitledFiles(request);
    expect(files.map((f) => f.fileName)).toEqual([expect.stringMatching(/^\d+-1\.odt$/)]);
    expect(files[0].file.paragraphs).toEqual(['가나', '다라']);
    const back = await restart(request);
    expect(back.map((x) => x.name)).toEqual(['새 문서 1']);
    await home(page, theme);
    await expect(currentTab(page)).toContainText('새 문서 1');
    // 되살린 문서도 문단을 합치고 이어 쓴다.
    await focusPaper(page);
    await page.keyboard.press('Control+End');
    await page.keyboard.press('Home');
    await page.keyboard.press('Backspace');
    await expect.poll(async () => (await untitledFiles(request))[0].file.paragraphs).toEqual(['가나다라']);
    // 이름을 정하면 이름 없는 파일은 없어지고 고른 `.odt`에 이어 저장한다.
    const id = await docIdByName(request, '새 문서 1');
    const named = `work/nd-odt-${theme}.odt`;
    await cmd(request, 'dev_save_as', { docId: id, path: named });
    expect(await untitledFiles(request)).toEqual([]);
    expect((await inspectFile(request, named)).paragraphs).toEqual(['가나다라']);
  });

  test('numbers: after discarding 새 문서 1 the next one is 1 again, then 3', async ({ page, request, theme }) => {
    await home(page, theme);
    await page.getByRole('button', { name: '새 문서', exact: true }).click();
    await expectNewTab(page, '새 문서 1');
    await typeSaved(page, '하나');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 2');
    await typeSaved(page, '둘');
    await closeBtn(page, '새 문서 1').click({ force: true });
    await cardBtn(page, '버리기').click();
    await expect(tabs(page)).toHaveCount(1);
    await expect.poll(async () => (await untitledFiles(request)).map((x) => x.fileName)).toEqual([expect.stringMatching(fileNameRe(2, 'hwpx'))]);
    // 열린 번호(2)와 폴더의 파일 번호(2)를 피한 가장 작은 수.
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 1');
    await plusPill(page).click();
    await expectNewTab(page, '새 문서 3');
    await expect(tabs(page)).toHaveCount(3);
  });
});

// 새 문서를 끝까지 지운 뒤에도 이어서 칠 수 있다(사용자가 알린 문제). 글이 다 없어진 뒤 남은 지우기, 오른쪽 누르기, 모두 고르기를 섞는다.
for (const fmt of FORMATS) {
  test(`${fmt}: 끝까지 지운 뒤 다시 친다`, async ({ page, request, theme }) => {
    await newDocCmd(request, fmt);
    await home(page, theme);
    await focusPaper(page);
    const s = await page.context().newCDPSession(page);
    const syllable = async (c: CDPSession, steps: string[]) => {
      for (const text of steps) await c.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
    };
    const erase = async (n: number) => {
      for (let i = 0; i < n; i++) await page.keyboard.press('Backspace');
    };
    const saved = (want: string[]) => expect.poll(async () => (await untitledFiles(request)).map((f) => f.file.paragraphs)).toEqual([want]);

    await page.keyboard.type('가나다');
    const p = await pagePoint(page, { x: 300, y: 300 });
    await page.mouse.click(p.x, p.y, { button: 'right' });
    await erase(8);
    await expect.poll(() => paperText(page)).toBe('');
    await syllable(s, ['ㄹ', '라']);
    await s.send('Input.insertText', { text: '라' });
    await expect.poll(() => paperText(page)).toBe('라');
    await saved(['라']);

    // 조합하던 글자를 지워 없앤 뒤 더 지운다.
    await syllable(s, ['ㅁ', '마', 'ㅁ', '']);
    await erase(3);
    await expect.poll(() => paperText(page)).toBe('');
    await page.keyboard.type('바사');
    await page.keyboard.press('Enter');
    await page.keyboard.type('아');
    await saved(['바사', '아']);

    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.press('Backspace');
    await expect.poll(() => paperText(page)).toBe('');
    await page.keyboard.type('자차');
    await saved(['자차']);
  });
}
