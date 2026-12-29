// 받은 문서의 메모(`/메모`)와 링크 열기(Ctrl을 누른 채 누르기).
// `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { clickGlyph, cmd, editBox, expect, glyphBox, glyphCount, inspectFile, notice, openForEdit, resizeThenGlyphBox, settled, test, workCopy } from './fixtures';
import type { APIRequestContext, Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { FIXTURE_DIR } from './env';

const bar = (page: Page) => page.getByLabel('입력 막대');
const caret = (page: Page) => page.locator('.overlay .caret');
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

// 사진을 남길 때는 2배로 찍는다.
if (process.env.BITGEUL_SHOT_DIR) test.use({ deviceScaleFactor: 2 });

const linkCard = (page: Page) => page.getByTestId('link-card').getByRole('region');
const sha = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).sha256;

/** 여는 일은 브라우저 대신 기록만 한다. 돌려주는 함수가 지금까지 연 주소를 읽는다. */
async function recordOpens(page: Page): Promise<() => Promise<string[]>> {
  await page.evaluate(() => {
    const w = window as unknown as { opened: string[]; open: (url: string) => null };
    w.opened = [];
    w.open = (url) => (w.opened.push(url), null);
  });
  return () => page.evaluate(() => (window as unknown as { opened: string[] }).opened);
}

test('메모: 열 때 알리고 /메모로 보며 그 자리로 간다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'memo-link.hwpx', `memo-${theme}`);
  const before = (await inspectFile(request, path)).paragraphs;
  expect(before.filter((t) => t === '칸2')).toHaveLength(1);
  await openForEdit(page, theme, path);
  await expect(notice(page)).toContainText('메모 2개가 있습니다');
  await bar(page).fill('/메모');
  await page.keyboard.press('Enter');
  const card = page.getByRole('region', { name: '메모 2개' });
  await expect(card).toBeVisible();
  await expect(card).toContainText('홍길동');
  await expect(card).toContainText('첫 메모');
  await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
  await shot(page, `memo-${theme}`);
  await page.keyboard.press('ArrowDown');
  await expect(card.getByRole('option', { selected: true })).toContainText('칸 메모');
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  // 커서가 그 칸에 있다: 표 도구가 뜬다(치는 동안에는 숨으므로 치기 전에 본다).
  await expect(page.getByRole('toolbar', { name: '표 도구' })).toBeVisible();
  // 친 글은 그 칸에만 들어간다: 저장된 파일에서 달라진 문단은 '칸2' 하나다.
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('새');
  const after = before.map((t) => (t === '칸2' ? '새칸2' : t));
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs, { timeout: 15_000 }).toEqual(after);
});

/** 열어 둔 문서를 닫고 저장된 파일을 다시 연다. */
async function reopen(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', path: string): Promise<void> {
  for (const d of await cmd<{ docId: string }[]>(request, 'doc_list')) await cmd(request, 'doc_close', { docId: d.docId });
  await openForEdit(page, theme, path);
}

/** 저장본이 `was`와 달라질 때까지 기다려 새 해시를 돌려준다. */
async function savedOver(request: APIRequestContext, path: string, was: string): Promise<string> {
  await expect.poll(() => sha(request, path), { timeout: 15_000 }).not.toBe(was);
  return sha(request, path);
}

/** 막대에 치고 Enter. 고른 글은 그대로 남는다. */
async function typeBar(page: Page, text: string): Promise<void> {
  await bar(page).fill(text);
  await page.keyboard.press('Enter');
}

/** `/메모`로 목록을 띄우고 마지막 줄을 고른다(초점이 온 뒤에). */
async function lastMemo(page: Page): Promise<ReturnType<Page['getByRole']>> {
  await typeBar(page, '/메모');
  await expect(page.getByRole('listbox')).toBeFocused();
  await page.keyboard.press('End');
  return page.getByRole('option', { selected: true });
}

/** "마지막 문단"의 첫 낱말 "마지막"을 고른다. */
async function pickLast(page: Page): Promise<void> {
  await clickGlyph(page, '막', { side: 'after' });
  await page.keyboard.press('Home');
  for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
}

test('메모 달기: 골라 /메모 내용 → 저장 → 다시 열어 글과 자리 → 되돌리기', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'memo-link.hwpx', `add-${theme}`);
  const original = await sha(request, path);
  const texts = (await inspectFile(request, path)).paragraphs;
  await openForEdit(page, theme, path);

  // 달고 곧바로 되돌리면 받은 파일이다.
  await pickLast(page);
  await typeBar(page, '/메모 근거 확인 부탁');
  await expect(notice(page)).toHaveText('메모를 달았습니다. Ctrl+Z로 되돌립니다.');
  await expect(bar(page)).toHaveValue('');
  await expect(editBox(page)).toBeFocused();
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  const added = await savedOver(request, path, original);
  await page.keyboard.press('Control+z');
  await expect.poll(() => sha(request, path), { timeout: 15_000 }).toBe(original);

  // 다시 하면 같은 저장본이고, 다시 연 문서에 글과 자리가 있다.
  await page.keyboard.press('Control+y');
  await expect.poll(() => sha(request, path), { timeout: 15_000 }).toBe(added);
  expect((await inspectFile(request, path)).paragraphs).toEqual(texts);
  await reopen(page, request, theme, path);
  await expect(notice(page)).toContainText('메모 3개가 있습니다');
  const last = await lastMemo(page);
  await expect(last).toContainText('근거 확인 부탁');
  await expect(last).toContainText('마지막');
  await page.keyboard.press('Escape');

  // 고르지 않으면 커서가 닿은 낱말에 단다. 되돌리면 앞의 저장본이다.
  await clickGlyph(page, '단', { side: 'after' });
  await typeBar(page, '/메모 낱말 메모');
  await expect(notice(page)).toContainText('메모를 달았습니다');
  await savedOver(request, path, added);
  await page.keyboard.press('Control+z');
  await expect.poll(() => sha(request, path), { timeout: 15_000 }).toBe(added);

  // 이미 메모가 있는 글은 까닭을 말하고 막대의 글을 둔다.
  await pickLast(page);
  await typeBar(page, '/메모 또');
  await expect(notice(page)).toHaveText('이미 메모가 달린 글입니다. /메모로 확인하세요.');
  await expect(bar(page)).toHaveValue('/메모 또');
  expect(await sha(request, path)).toBe(added);
});

test('메모 달기: 고른 채 /메모면 빈 글 칸의 카드가 열린다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'memo-link.hwpx', `card-${theme}`);
  const original = await sha(request, path);
  await openForEdit(page, theme, path);
  await pickLast(page);
  await typeBar(page, '/메모');
  const card = page.getByRole('region', { name: '메모 달기' });
  const field = card.getByRole('textbox', { name: '메모 글' });
  await expect(field).toBeFocused();
  await expect(card).toContainText('마지막');
  await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
  await page.keyboard.insertText('출처를 확인해 주세요.');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.insertText('둘째 줄');
  await shot(page, `memo-add-${theme}`);
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  await expect(notice(page)).toContainText('메모를 달았습니다');
  await expect(editBox(page)).toBeFocused();
  await savedOver(request, path, original);
  await reopen(page, request, theme, path);
  const last = await lastMemo(page);
  await expect(last).toContainText('출처를 확인해 주세요.');
  await expect(last).toContainText('둘째 줄');
  await shot(page, `memo-list-${theme}`);
});

for (const ext of ['hwp', 'hwpx']) {
  test(`메모(${ext}): 달고, 목록에서 고치고 지우고 되돌리면 저장본도 따라간다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `memo-link.${ext}`, `edit-${ext}-${theme}`);
    const original = await sha(request, path);
    const texts = (await inspectFile(request, path)).paragraphs;
    await openForEdit(page, theme, path);
    await pickLast(page);
    await typeBar(page, '/메모 근거 확인 부탁');
    await expect(notice(page)).toHaveText('메모를 달았습니다. Ctrl+Z로 되돌립니다.');
    const added = await savedOver(request, path, original);
    await reopen(page, request, theme, path);
    await expect(notice(page)).toContainText('메모 3개가 있습니다');

    const last = await lastMemo(page);
    await expect(last).toContainText('근거 확인 부탁');
    await page.keyboard.press('F2');
    // 카드에도 안내 줄(`p.note`)이 있어 알림만 가려 본다.
    const said = page.locator('p.note[role="status"]');
    const field = page.getByRole('region', { name: '메모 고치기' }).getByRole('textbox', { name: '메모 글' });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue('근거 확인 부탁');
    await page.keyboard.press('Control+a');
    await page.keyboard.insertText('출처를 확인했습니다.');
    await shot(page, `memo-edit-${ext}-${theme}`);
    await page.keyboard.press('Enter');
    await expect(said).toHaveText('메모를 고쳤습니다. Ctrl+Z로 되돌립니다.');
    await expect(page.getByRole('listbox')).toBeFocused();
    await expect(last).toContainText('출처를 확인했습니다.');
    const edited = await savedOver(request, path, added);
    await shot(page, `memo-edited-${ext}-${theme}`);

    await page.keyboard.press('Delete');
    await expect(said).toHaveText('메모를 지웠습니다. Ctrl+Z로 되돌립니다.');
    await expect(page.getByRole('region', { name: '메모 2개' })).toBeVisible();
    await savedOver(request, path, edited);
    // 카드에서 되돌리면 메모가 차례로 돌아온다.
    for (const [was, text] of [[edited, '출처를 확인했습니다.'], [added, '근거 확인 부탁']]) {
      await page.keyboard.press('Control+z');
      await expect.poll(() => sha(request, path), { timeout: 15_000 }).toBe(was);
      await expect(page.getByRole('region', { name: '메모 3개' })).toContainText(text);
    }

    // 받은 메모도 단추로 고치고 지운다. 글은 그대로다.
    await page.keyboard.press('Home');
    const card = page.getByTestId('memo-card');
    await expect(card.getByRole('option', { selected: true })).toContainText('첫 메모');
    await card.getByRole('button', { name: '고치기' }).click();
    await field.fill('받은 메모를 고침');
    await field.press('Enter');
    await expect(card.getByRole('option', { selected: true })).toContainText('받은 메모를 고침');
    const received = await savedOver(request, path, added);
    await page.keyboard.press('ArrowDown');
    await expect(card.getByRole('option', { selected: true })).toContainText('칸 메모');
    await card.getByRole('button', { name: '지우기' }).click();
    await expect(page.getByRole('region', { name: '메모 2개' })).toBeVisible();
    await savedOver(request, path, received);
    expect((await inspectFile(request, path)).paragraphs).toEqual(texts);
    await reopen(page, request, theme, path);
    await expect(notice(page)).toContainText('메모 2개가 있습니다');
    await typeBar(page, '/메모');
    await expect(page.getByRole('option')).toHaveCount(2);
    await expect(page.getByRole('option').first()).toContainText('받은 메모를 고침');
    await expect(page.getByRole('option').first()).toContainText('홍길동');
    await expect(page.getByRole('option').last()).toContainText('근거 확인 부탁');
  });
}

test('메모 달기: 각주 번호 앞에서 시작하는 글을 뒤에서부터 골라도 단다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'memo-link.hwpx', `note-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '막', { side: 'after' });
  await typeBar(page, '/각주');
  const band = page.getByTestId('note-band');
  await expect(band).toHaveCount(1);
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('출처');
  await page.keyboard.press('Escape');
  await expect(band).toHaveCount(0);
  const noted = await savedOver(request, path, await sha(request, path));
  // 번호 뒤에 선 커서에서 끝으로 간 뒤 번호 앞까지 뒤에서부터 고른다.
  await page.keyboard.press('End');
  for (let i = 0; i < 4; i++) await page.keyboard.press('Shift+ArrowLeft');
  await typeBar(page, '/메모 번호 앞');
  await expect(notice(page)).toContainText('메모를 달았습니다');
  await savedOver(request, path, noted);
  await reopen(page, request, theme, path);
  const last = await lastMemo(page);
  await expect(last).toContainText('번호 앞');
  await expect(last).toContainText('문단');
});

test('메모 달기: 각주 번호 바로 뒤에서 고르지 않고 달면 번호 뒤의 낱말이다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'memo-link.hwpx', `after-note-${theme}`);
  await openForEdit(page, theme, path);
  // "마지막 " 뒤("문" 앞)에 각주를 넣고 Esc로 나오면 커서는 번호 바로 뒤다.
  await clickGlyph(page, '문', { side: 'before' });
  await typeBar(page, '/각주');
  const band = page.getByTestId('note-band');
  await expect(band).toHaveCount(1);
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('출처');
  await page.keyboard.press('Escape');
  await expect(band).toHaveCount(0);
  await typeBar(page, '/메모 번호 뒤');
  await expect(notice(page)).toContainText('메모를 달았습니다');
  const last = await lastMemo(page);
  await expect(last).toContainText('번호 뒤');
  await expect(last).toContainText('문단');
  await expect(last).not.toContainText('마지막');
});

test('링크: Ctrl을 누른 채 누르면 주소를 보이고 묻는다. 파일 주소는 열지 않는다', async ({ page, request, theme }) => {
  await openForEdit(page, theme, await workCopy(request, 'memo-link.hwpx', `link-${theme}`));
  const opened = await recordOpens(page);
  const card = linkCard(page);
  const press = async (ch: string, key?: 'Control') => {
    const b = await glyphBox(page, ch);
    if (key) await page.keyboard.down(key);
    await page.mouse.click(b.x + b.w / 2, b.y + b.h / 2);
    if (key) await page.keyboard.up(key);
  };
  await press('웹');
  await expect(caret(page)).toBeAttached();
  await expect(card).toHaveCount(0);
  await press('웹', 'Control');
  await expect(card.locator('dd')).toHaveText(['example.com', 'https://example.com/길?a=1']);
  await expect(card).toContainText('브라우저로 열까요?');
  await shot(page, `link-${theme}`);
  expect(await opened()).toEqual([]);
  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  expect(await opened()).toEqual(['https://example.com/%EA%B8%B8?a=1']);
  await press('파', 'Control');
  await expect(card).toContainText('file:///home/a.hwp');
  await expect(card.getByRole('button', { name: /열기/ })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(card).toHaveCount(0);
  await press('마', 'Control');
  await expect(card).toHaveCount(0);
  // Ctrl을 누른 채 링크 위에서 끌면 글을 고르는 것이다.
  const [a, z] = [await glyphBox(page, '웹'), await glyphBox(page, '소')];
  await page.keyboard.down('Control');
  await page.mouse.move(z.x + z.w - 1, z.y + z.h / 2);
  await page.mouse.down();
  await page.mouse.move(a.x + 1, a.y + a.h / 2, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up('Control');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.waitForTimeout(500);
  await expect(card).toHaveCount(0);
  // 골라 둔 글을 다시 눌러도 첫 누름에 묻는다.
  await press('주', 'Control');
  await expect(card).toContainText('https://example.com/');
  expect(await opened()).toHaveLength(1);
});

// 머리말·꼬리말을 누르는 다른 일(쪽 번호 판, 두 번 눌러 들어가기)이 링크 카드의 초점을 빼앗으면 Enter가 문서를 고친다.
for (const ext of ['hwp', 'hwpx']) {
  test(`링크(${ext}): 머리말·꼬리말의 링크도 Enter로 열고 문서는 그대로다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `zone-link.${ext}`, `zone-link-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    const original = await sha(request, path);
    const opened = await recordOpens(page);
    const card = linkCard(page);
    /** 머리말·꼬리말 줄은 `first`로 시작하고, 그 줄 끝의 "글"에 링크가 걸려 있다(각주 줄이 바로 곁에 있다). */
    const letter = async (first: string) => {
      const row = (await glyphBox(page, first)).y;
      for (let nth = 0; nth < (await glyphCount(page, '글')); nth++) {
        const b = await glyphBox(page, '글', { nth });
        if (Math.abs(b.y - row) < 1) return { x: b.x + b.w / 2, y: b.y + b.h / 2 };
      }
      throw new Error(`'${first}' 줄에 '글'이 없다`);
    };
    const press = async (first: string, clicks = 1) => {
      // 그 줄이 화면 가운데에 오게 굴린다(꼬리말은 창 아래에 있다).
      const { y } = await letter(first);
      await page.locator('.scroller').evaluate((el, top) => el.scrollBy(0, top - innerHeight / 2), y);
      await settled(page);
      const at = await letter(first);
      await page.keyboard.down('Control');
      await page.mouse.click(at.x, at.y, { clickCount: clicks, delay: 20 });
      await page.keyboard.up('Control');
    };
    const footerTool = page.getByRole('toolbar', { name: '쪽 번호' });
    // 본문의 글을 골라 두어도 카드는 뜬다(머리말·꼬리말을 누르면 고른 글이 그대로 남는다).
    await clickGlyph(page, '앞');
    await page.keyboard.press('Shift+End');
    await expect(page.locator('.overlay .sel').first()).toBeAttached();
    for (const [i, first] of [[0, '머'], [1, '꼬']] as const) {
      for (const clicks of [1, 2]) {
        await press(first, clicks);
        await expect(card).toContainText(`https://example.com/${i}`);
        // 늦게 뜨는 판이 초점을 가져갈 시간을 준다.
        await page.waitForTimeout(600);
        await expect(footerTool).toHaveCount(0);
        await expect(card.getByRole('button', { name: /열기/ })).toBeFocused();
        if (clicks === 2) await shot(page, `zone-link-${i}-${ext}-${theme}`);
        await page.keyboard.press('Enter');
        await expect(card).toHaveCount(0);
      }
    }
    expect(await opened()).toEqual([0, 0, 1, 1].map((i) => `https://example.com/${i}`));
    await expect(editBox(page)).toBeFocused();
    expect(await sha(request, path)).toBe(original);
  });
}

// 받은 문서가 긴 주소로 진짜 가는 곳을 창 밖으로 밀어내지 못한다.
test('링크: 주소가 아주 길어도 가는 곳과 단추가 늘 창 안에 보인다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', `link-long-${theme}`);
  const host = `${'www.example.go.kr.'.repeat(4)}evil.example.com`;
  writeFileSync(join(FIXTURE_DIR, path), `[웹](https://${host}/${'a'.repeat(3000)}https://www.example.go.kr/) 글\n`);
  await openForEdit(page, theme, path);
  const card = linkCard(page);
  for (const size of [{ width: 960, height: 640 }, { width: 1100, height: 700 }, { width: 1440, height: 900 }, { width: 1240, height: 640 }]) {
    const b = await resizeThenGlyphBox(page, size, '웹');
    await page.keyboard.down('Control');
    await page.mouse.click(b.x + b.w / 2, b.y + b.h / 2);
    await page.keyboard.up('Control');
    await expect(card).toBeVisible();
    for (const part of [card, card.locator('dd').first(), card.locator('dd').last(), card.getByRole('button', { name: /열기/ }), card.getByRole('button', { name: /닫기/ })]) {
      const r = (await part.boundingBox())!;
      expect(r.y, JSON.stringify(size)).toBeGreaterThanOrEqual(0);
      expect(r.y + r.height, JSON.stringify(size)).toBeLessThanOrEqual(size.height);
    }
    await expect(card.locator('dd').first()).toHaveText(host);
    // 가는 곳은 잘리지 않고, 주소 칸은 처음부터 보인다.
    const [cut, top, more] = await card.evaluate((el) => {
      const [h, a] = [...el.querySelectorAll('dd')];
      return [h.scrollHeight - h.clientHeight, a.scrollTop, a.scrollHeight - a.clientHeight];
    });
    expect([cut <= 1, top, more > 0]).toEqual([true, 0, true]);
    await shot(page, `link-long-${size.width}-${theme}`);
    await page.keyboard.press('Escape');
    await expect(card).toHaveCount(0);
  }
});
