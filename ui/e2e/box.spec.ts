// 본문에 붙은 글상자의 글 고치기: 상자의 글을 한 번 눌러 치고, Esc로 도형이 달린 본문 자리에 돌아와 이어 치고, 저장본을 다시 열어
// 본다. 묶음 안의 상자, 상자 안 표의 칸, 찾기와 모두 바꾸기, 넘친 줄의 알림, 되돌리면 받은 파일과 같은지도 본다.
// 시험 문서는 testkit::box_fixture다(boxes.hwp는 단위가 통째로, boxes.hwpx는 상자의 문단만 열린다).
import type { Page } from '@playwright/test';
import { WEB_URL } from './env';
import { clickGlyph, editBox, expect, glyphBox, inspectFile, notice, openForEdit, paperCells, paperSel, paperText, pillState, savedFormat, settled, test, workCopy, SAVED_PILL } from './fixtures';
import type { FmtPos } from './fixtures';

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const flat = (page: Page) => paperText(page).then((t) => t.replace(/\s/g, ''));

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 상자의 글을 한 번 누르고 치면 상자에, Esc로 나와 치면 본문에 들어가고, 저장본에도 있다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `boxes.${ext}`, `box-${ext}`);
    await openForEdit(page, theme, path);
    const body = (await inspectFile(request, path)).paragraphs;
    const at = await glyphBox(page, '줄');
    // "줄 안 상자"는 이 문서에 하나뿐인 "줄"이 든 상자다.
    await clickGlyph(page, '줄');
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('곁');
    await expect.poll(() => flat(page)).toContain('줄곁안상자');
    expect((await glyphBox(page, '곁')).x).toBeGreaterThan(at.x);
    await settled(page);
    expect((await inspectFile(request, path)).paragraphs).toEqual(body);
    await shot(page, `box-${ext}-${theme}`);

    await page.keyboard.press('Escape');
    await page.keyboard.type('Q');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[3]).toMatch(/Q/);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const seen = await flat(page);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toBe(seen);
    expect(seen).toContain('줄곁안상자');
  });

  test(`${ext}: 묶음 안 상자에서 조합·Enter·모양을 하고 모두 되돌리면 받은 파일과 같다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `boxes.${ext}`, `box-undo-${ext}`);
    await openForEdit(page, theme, path);
    const [before, first] = [(await inspectFile(request, path)).sha256, await flat(page)];
    await clickGlyph(page, '하');
    const cdp = await page.context().newCDPSession(page);
    for (const t of ['ㅎ', '하', '한']) await cdp.send('Input.imeSetComposition', { text: t, selectionStart: t.length, selectionEnd: t.length });
    await cdp.send('Input.insertText', { text: '한' });
    await expect.poll(() => flat(page)).toContain('묶음하한나');
    await page.keyboard.press('Enter');
    await page.keyboard.type('새줄');
    await expect.poll(() => flat(page)).toContain('새줄나');
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Control+b');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const start: FmtPos = { section: 0, para: 1, offset: 0, cell: [{ control: 0, cell: 0, para: 0 }] };
    await expect.poll(async () => (await savedFormat(request, path, start, { ...start, offset: 2 })).chars.bold).toBe(true);
    for (let i = 0; i < 8 && (await flat(page)) !== first; i++) {
      await page.keyboard.press('Control+z');
      await settled(page);
    }
    await expect.poll(() => flat(page)).toBe(first);
    await expect.poll(async () => (await inspectFile(request, path)).sha256).toBe(before);
  });

  test(`${ext}: 찾기가 상자의 글까지 세고 모두 바꾸기가 고친다`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `boxes.${ext}`, `box-find-${ext}`);
    await openForEdit(page, theme, path);
    await bar(page).fill('"상자');
    await expect(page.getByTestId('find-count')).toHaveText('1 / 6 · 글상자');
    // 칸 안에 든 상자의 글과 상자의 캡션은 잠긴 곳이다. 글 자리가 아니라 표시는 없다.
    await expect(page.getByTestId('find-where')).toHaveText('글상자 5곳 · 캡션 1곳 · 잠긴 2곳');
    await expect(page.getByTestId('find-mark')).toHaveCount(4);
    await bar(page).fill('"상자" "네모"');
    await expect(page.getByTestId('find-count')).toHaveText('1 / 6 · 글상자');
    await bar(page).press('Enter');
    await expect(notice(page)).toHaveText('4곳을 바꿨습니다(글상자 4곳). 잠긴 2곳은 그대로입니다.');
    await expect.poll(() => flat(page)).toContain('네모첫째');
    await expect.poll(() => flat(page)).toContain('줄안네모');
    // 칸 안에 든 상자는 아직 고치지 않는다.
    expect(await flat(page)).toContain('칸안상자');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await openForEdit(page, theme, path);
    await expect.poll(() => flat(page)).toContain('네모셋째');
  });
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 상자 안 표의 칸: 표를 붙이면 글로 들어가고, 쪽으로 가도 커서가 남고, 서식을 복사해 입히고, Esc는 본문으로 나온다`, async ({ page, request, context, theme }) => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
    const path = await workCopy(request, `boxes.${ext}`, `box-cell-${ext}`);
    await openForEdit(page, theme, path);
    const [first, cells] = [await flat(page), await paperCells(page)];
    await clickGlyph(page, '왼');
    await expect(editBox(page)).toBeFocused();
    // 표 도구도 칸 고르기(F5)도 없다: 표의 칸이 아니라 글상자의 글이다.
    await expect(page.getByRole('toolbar', { name: '표 도구' })).toHaveCount(0);
    await page.keyboard.press('F5');
    await expect(page.getByTestId('table-cell-sel')).toHaveCount(0);
    await page.evaluate(() => {
      const of = (type: string, v: string) => [type, new Blob([v], { type })] as const;
      const html = '<table><tr><td>ㄱ</td><td>ㄴ</td></tr></table>';
      return navigator.clipboard.write([new ClipboardItem(Object.fromEntries([of('text/plain', 'ㄱ\tㄴ\r\n'), of('text/html', html)]))]);
    });
    await page.keyboard.press('Control+v');
    await expect.poll(() => flat(page)).toContain('ㄱㄴ');
    expect(await paperCells(page)).toBe(cells);
    await page.keyboard.press('Control+z');
    await expect.poll(() => flat(page)).toBe(first);

    // 쪽으로 가도 글상자 안의 커서는 그대로다.
    await clickGlyph(page, '왼');
    // 명령을 치면 입력 막대가 고르기 상자(combobox)가 된다.
    await page.getByLabel('입력 막대').fill('/쪽 1');
    await page.getByLabel('입력 막대').press('Enter');
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('곁');
    await expect.poll(() => flat(page)).toContain('왼곁칸');

    // 이 칸의 굵은 글자 모양을 기억해 다른 글상자에 입힌다.
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Control+b');
    await page.keyboard.press('Home');
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('Alt+c');
    await expect(notice(page)).toContainText('서식을 기억했습니다');
    await clickGlyph(page, '줄');
    await page.keyboard.press('Control+a');
    await page.keyboard.press('Alt+c');
    await expect(notice(page)).toContainText('서식을 입혔습니다');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const inline: FmtPos = { section: 0, para: 3, offset: 0, cell: [{ control: 0, cell: 0, para: 0 }] };
    await expect.poll(async () => (await savedFormat(request, path, inline, { ...inline, offset: 6 })).chars.bold).toBe(true);

    // 칸에서 Esc를 누르면 글상자가 달린 본문 문단이다.
    await clickGlyph(page, '왼');
    await page.keyboard.press('Escape');
    await page.keyboard.type('Q');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs[2]).toMatch(/Q/);
  });
}

test('줄이 접힌 상자를 끌다 옆으로 벗어나면 그 줄의 끝(처음)까지만 고른다', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  await openForEdit(page, theme, await workCopy(request, 'boxes.hwpx', 'box-aside'));
  // 이 문서의 다른 곳에 없는 글자만 쓴다(글자로 자리를 찾는다).
  const text = '거너더러머버서어고노도로모보소오구누두루무부수우그느드르므브스으';
  await clickGlyph(page, '하');
  await page.keyboard.press('Control+a');
  await page.keyboard.type(text);
  await expect.poll(() => flat(page)).toContain(text);
  await settled(page);
  // 줄마다의 글: 친 글자를 높이로 묶는다.
  const at = await Promise.all([...text].map((ch) => glyphBox(page, ch)));
  const rows = [...new Set(at.map((b) => Math.round(b.y)))].map((y) => at.flatMap((b, i) => (Math.round(b.y) === y ? [i] : [])));
  expect(rows.length).toBeGreaterThanOrEqual(3);
  const [first, second] = [rows[0], rows[1]];
  const y = at[second[0]].y + at[second[0]].h / 2;
  const paper = (await page.locator(paperSel()).first().boundingBox())!;
  const drag = async (from: number, x: number) => {
    const a = at[from];
    // 고른 것을 풀어 글자 도구가 누를 곳을 가리지 않게 한다.
    await page.keyboard.press('ArrowLeft');
    await expect(page.getByRole('toolbar', { name: '글자 도구' })).toHaveCount(0);
    await page.mouse.move(a.x + 1, a.y + a.h / 2);
    await page.mouse.down();
    await page.mouse.move(at[second[1]].x + 1, y, { steps: 4 });
    await page.mouse.move(x, y, { steps: 4 });
    // 밖에서 손이 조금 더 움직여도 같다.
    await page.mouse.move(x + 2, y, { steps: 2 });
    await page.mouse.up();
  };
  const copied = async () => {
    await page.keyboard.press('Control+c');
    return page.evaluate(() => navigator.clipboard.readText());
  };
  // 줄의 처음에서 끌어도(접히는 곳의 커서는 앞줄 끝에 선다) 둘째 줄의 끝까지다. 오른쪽에는 다른 상자가 있다.
  for (const from of [first[0], first[3]]) {
    for (const x of [at[second.at(-1)!].x + 60, paper.x + paper.width - 5]) {
      await drag(from, x);
      await expect.poll(copied).toBe(text.slice(from, second.at(-1)! + 1));
    }
    await drag(from, paper.x + 5);
    await expect.poll(copied).toBe(text.slice(from, second[0]));
  }
});

test('넘친 줄로 내려가면 한 줄로 알리고, 안 되는 일은 까닭을 말한다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'boxes.hwp', 'box-cut');
  await openForEdit(page, theme, path);
  await clickGlyph(page, '하');
  for (let i = 0; i < 6; i++) await page.keyboard.press('Enter');
  await expect(notice(page)).toContainText('글상자보다 글이 길어');
  await page.keyboard.press('Control+Enter');
  await expect(notice(page)).toContainText('글상자에서는 쪽을 나눌 수 없습니다');
  await expect(page.locator(paperSel(0)).first()).toBeVisible();
});
