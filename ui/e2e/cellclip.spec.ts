// 표 칸 복사·잘라내기·붙여넣기: 고른 칸을 글(탭·줄바꿈)과 표(HTML)로 복사하고, 엑셀이 준 것 같은 글을 칸마다 나눠 넣는다.
// 본문에 붙이면 새 표, 글자만 붙이기(Ctrl+Shift+V)는 글이다. 진짜 클립보드(크로미움)를 거친다. 시험 문서는 table.spec과 같다.
// 확인은 핵심부의 칸 글(doc_tables·doc_text)과 저장된 파일을 다시 연 글(dev_inspect_file)로 한다.
// `BITGEUL_SHOT_DIR`가 있으면 붙인 화면을 남긴다.
import type { APIRequestContext, BrowserContext, Page } from '@playwright/test';
import { join } from 'node:path';
import { WEB_URL } from './env';
import { cmd, docIdByName, docPictures, docTablesAll, editBox, expect, inspectFile, newDocCmd, notice, openDocs, openForEdit, pagePoint, paperSvg, paperText, pasteFiles, pillState, pngBytes, slowEdits, test, workCopy, type TableCellEntry, type TableEntry, type Theme, SAVED_PILL } from './fixtures';

type Cell = TableCellEntry & { start: unknown; end: unknown };
interface Scene {
  page: Page;
  request: APIRequestContext;
  path: string;
  docId: string;
}

async function setup(page: Page, request: APIRequestContext, context: BrowserContext, theme: Theme, file: string, scene: string): Promise<Scene> {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  const path = await workCopy(request, file, scene);
  await openForEdit(page, theme, path);
  await expect(page.locator('.overlay .caret')).toBeAttached({ timeout: 30_000 });
  return { page, request, path, docId: await docIdByName(request, path.slice(path.lastIndexOf('/') + 1)) };
}

const bodyTables = async (s: Scene) => (await docTablesAll(s.request, s.docId)).tables.filter((t) => t.depth === 0);
async function tableAt(s: Scene, para: number): Promise<TableEntry> {
  const t = (await bodyTables(s)).find((x) => x.at.para === para);
  if (!t) throw new Error(`문단 ${para}에 표가 없다`);
  return t;
}
/** 표의 칸 글(줄마다, 합친 칸의 나머지 자리는 빠진다). 묻는 사이에 문서가 달라졌으면(낡은 자리) 다시 묻는다. */
async function texts(s: Scene, para: number): Promise<string[][]> {
  for (;;) {
    const { revision, tables } = await docTablesAll(s.request, s.docId);
    const t = tables.find((x) => x.depth === 0 && x.at.para === para);
    if (!t) throw new Error(`문단 ${para}에 표가 없다`);
    const out: string[][] = Array.from({ length: t.rows }, () => []);
    let failed: unknown = null;
    for (const c of t.cells as Cell[]) {
      const text = await cmd<string>(s.request, 'doc_text', { docId: s.docId, from: c.start, to: c.end }).catch((e: unknown) => void (failed = e));
      if (failed) break;
      out[c.row].push(text as string);
    }
    if ((await docTablesAll(s.request, s.docId)).revision !== revision) continue;
    if (failed) throw failed;
    return out;
  }
}
async function point(s: Scene, para: number, row: number, col: number): Promise<{ x: number; y: number }> {
  const t = await tableAt(s, para);
  const c = t.cells.find((x) => x.row <= row && row < x.row + x.rowSpan && x.col <= col && col < x.col + x.colSpan)!;
  return pagePoint(s.page, { x: c.x + c.w / 2, y: c.y + c.h / 2 }, t.page);
}
const tool = (s: Scene) => s.page.getByRole('toolbar', { name: '표 도구' });
/** F5로 커서 칸을 고른다. 골라지기 전에 누른 화살표는 커서를 옮기므로 기다린다. */
async function pick(s: Scene): Promise<void> {
  await s.page.keyboard.press('F5');
  await expect(s.page.getByTestId('table-cell-sel')).toHaveCount(1);
}
async function click(s: Scene, para: number, row: number, col: number): Promise<void> {
  await expect(async () => {
    const p = await point(s, para, row, col);
    await s.page.mouse.click(p.x, p.y);
    await expect(tool(s)).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 10_000 });
}
async function drag(s: Scene, para: number, from: [number, number], to: [number, number]): Promise<void> {
  const [a, b] = [await point(s, para, ...from), await point(s, para, ...to)];
  await s.page.mouse.move(a.x, a.y);
  await s.page.mouse.down();
  await s.page.mouse.move((a.x + b.x) / 2, (a.y + b.y) / 2, { steps: 4 });
  await s.page.mouse.move(b.x, b.y, { steps: 4 });
  await s.page.mouse.up();
  await expect(s.page.getByTestId('table-cell-sel').first()).toBeVisible();
}
const clipText = (s: Scene) => s.page.evaluate(() => navigator.clipboard.readText());
/** 엑셀처럼 글과 표를 함께 클립보드에 넣는다. */
const putClip = (s: Scene, text: string, html = '') =>
  s.page.evaluate(
    ([t, h]) => {
      const of = (type: string, v: string) => [type, new Blob([v], { type })] as const;
      return navigator.clipboard.write([new ClipboardItem(Object.fromEntries(h ? [of('text/plain', t), of('text/html', h)] : [of('text/plain', t)]))]);
    },
    [text, html] as const,
  );
const EXCEL = (rows: string[][]) =>
  `<html><head><style>td{mso-ignore:padding}</style></head><body><table>${rows.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join('')}</tr>`).join('')}</table></body></html>`;
async function shot(s: Scene, name: string): Promise<void> {
  if (process.env.BITGEUL_SHOT_DIR) await s.page.screenshot({ path: join(process.env.BITGEUL_SHOT_DIR, `${name}.png`) });
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 고른 칸을 복사해 다른 표에 붙이고 저장한다. 되돌리기 한 번에 돌아온다`, async ({ page, request, context, theme }) => {
    const s = await setup(page, request, context, theme, `tables.${ext}`, `clip-copy-${ext}`);
    const before = await texts(s, 4);
    // 세로 합친 칸 (1,0)-(2,0)이 든 범위: 왼쪽 위에만 글이 있다.
    await drag(s, 2, [1, 0], [2, 1]);
    await page.waitForTimeout(400);
    await page.keyboard.press('Control+c');
    await expect.poll(() => clipText(s)).toBe('칸10\t칸11\n\t칸21');
    const html = await page.evaluate(async () => (await (await navigator.clipboard.read())[0].getType('text/html')).text());
    expect(html).toContain('rowspan="2"');

    await click(s, 4, 0, 0);
    await page.keyboard.press('Control+v');
    await expect.poll(() => texts(s, 4)).toEqual([['칸10', '칸11'], ['', '칸21']]);
    await expect(page.getByTestId('table-cell-sel')).toHaveCount(4);
    await shot(s, `clip-paste-${ext}`);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    // 저장된 파일을 다시 연 글: 큰 표의 것과 붙인 것, 둘이다.
    const saved = (await inspectFile(request, s.path)).paragraphs;
    for (const t of ['칸10', '칸11', '칸21']) expect(saved.filter((p) => p === t)).toHaveLength(2);
    for (const t of before.flat()) expect(saved).not.toContain(t);

    await page.keyboard.press('Control+z');
    await expect.poll(() => texts(s, 4)).toEqual(before);
  });

  test(`${ext}: 엑셀에서 온 글을 칸마다 나누고, 표 밖은 알린다. 본문에서는 새 표가 된다`, async ({ page, request, context, theme }) => {
    const s = await setup(page, request, context, theme, `tables.${ext}`, `clip-excel-${ext}`);
    const rows = [['품목', '수량', '값'], ['사과', '3<br>상자', '1,000']];
    await putClip(s, '품목\t수량\t값\r\n사과\t"3\n상자"\t1,000\r\n', EXCEL(rows));
    await click(s, 4, 0, 0);
    await page.keyboard.press('Control+v');
    await expect.poll(() => texts(s, 4)).toEqual([['품목', '수량'], ['사과', '3\n상자']]);
    await expect(notice(page)).toHaveText('표 밖의 2칸은 넣지 않았습니다.');
    await shot(s, `clip-outside-${ext}`);

    // 본문 문단 끝: 새 표. 곧바로 친 글은 첫 칸에 붙인 글 뒤에 들어간다.
    const n = (await bodyTables(s)).length;
    const t = await tableAt(s, 2);
    const p = await pagePoint(page, { x: t.x + 300, y: t.y - 12 }, t.page);
    await page.mouse.click(p.x, p.y);
    await expect(tool(s)).toBeHidden();
    await page.keyboard.press('Control+v');
    await page.keyboard.type('들');
    await expect.poll(async () => (await bodyTables(s)).length).toBe(n + 1);
    const made = (await bodyTables(s)).find((x) => x.rows === 2 && x.cols === 3)!;
    await expect.poll(() => texts(s, made.at.para)).toEqual([['품목들', '수량', '값'], ['사과', '3\n상자', '1,000']]);
    await expect(page.getByTestId('table-cell-sel')).toHaveCount(0);
    await shot(s, `clip-newtable-${ext}`);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    const saved = (await inspectFile(request, s.path)).paragraphs;
    expect(saved).toContain('품목들');
    expect(saved).toContain('1,000');
    // 글 치기, 채우기, 표 만들기를 차례로 되돌린다.
    for (let i = 0; i < 3; i++) await page.keyboard.press('Control+z');
    await expect.poll(async () => (await bodyTables(s)).length).toBe(n);
  });
}

test('곧바로 이은 잘라내기·붙여넣기와 글자만 붙이기', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-fast');
  await drag(s, 2, [0, 0], [0, 1]);
  // 칸을 고르자마자: 아직 읽어 두지 못했어도 그 칸들이 옮겨 간다.
  await page.keyboard.press('Control+x');
  await expect.poll(async () => (await texts(s, 2))[0].slice(0, 2)).toEqual(['', '']);
  expect(await clipText(s)).toBe('칸00\t칸01');
  await click(s, 2, 1, 1);
  await page.keyboard.press('F5');
  await page.keyboard.press('Control+v');
  await page.keyboard.type('x');
  await expect.poll(async () => (await texts(s, 2))[1].slice(1, 3)).toEqual(['칸00x', '칸01']);
  // 글자만: 탭이 든 글 그대로 커서 칸에.
  await click(s, 4, 1, 1);
  await page.keyboard.press('End');
  await page.keyboard.press('Control+Shift+v');
  await expect.poll(async () => (await texts(s, 4))[1][1]).toBe('끝11칸00\t칸01');
});

test('되돌린 뒤 표 목록이 끝내 오지 않으면 칸을 끌고 누른 Delete가 글을 지우지 않는다. 한 칸 안의 글은 고른다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-late-list');
  await click(s, 2, 1, 1);
  const before = await texts(s, 2);
  const one = (await tableAt(s, 2)).cells.find((c) => c.row === 1 && c.col === 1)!;
  // 칸의 끝은 금 손잡이다: 조금 안쪽에서 끈다.
  const [start, end] = [await pagePoint(page, { x: one.x + 8, y: one.y + one.h / 2 }, 0), await pagePoint(page, { x: one.x + one.w - 8, y: one.y + one.h / 2 }, 0)];
  const next = await point(s, 2, 1, 2);
  /** 글을 쳤다 되돌린 뒤 화면이 묻는 표 목록만 붙들고, 두 점을 끌고 곧바로 Delete를 누른다. */
  const undoAndDrag = async (from: { x: number; y: number }, to: { x: number; y: number }) => {
    await page.keyboard.type('x');
    await expect.poll(async () => (await texts(s, 2))[1][1]).toContain('x');
    await page.waitForTimeout(500);
    let open = () => {};
    const gate = new Promise<void>((r) => (open = r));
    await page.route(/\/cmd\/doc_tables$/, async (route) => {
      await gate;
      await route.continue().catch(() => {});
    });
    await page.keyboard.press('Control+z');
    await expect.poll(() => texts(s, 2)).toEqual(before);
    await page.waitForTimeout(100);
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps: 5 });
    await page.mouse.up();
    await page.keyboard.press('Delete');
    await page.waitForTimeout(2_600);
    return async () => {
      open();
      await page.unroute(/\/cmd\/doc_tables$/);
      await page.waitForTimeout(300);
    };
  };
  const cells = await undoAndDrag(start, next);
  await expect(notice(page)).toContainText('칸을 다시 골라 주세요');
  await cells();
  expect(await texts(s, 2)).toEqual(before);
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(0);

  await click(s, 2, 1, 1);
  const words = await undoAndDrag(start, end);
  await words();
  await expect.poll(async () => (await texts(s, 2))[1][1]).toBe('');
  await page.keyboard.press('Control+z');
  await expect.poll(() => texts(s, 2)).toEqual(before);
});

test('오른쪽 단추 메뉴로 칸을 복사하고 여러 칸에 같은 글을 붙인다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-menu');
  const menu = page.getByRole('toolbar', { name: '편집 메뉴' });
  const item = (name: string) => menu.getByRole('button', { name, exact: true });
  const right = async (para: number, row: number, col: number) => {
    const p = await point(s, para, row, col);
    await page.mouse.click(p.x, p.y, { button: 'right' });
    await expect(menu).toBeVisible();
  };
  await drag(s, 2, [2, 1], [2, 2]);
  await right(2, 2, 2);
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(2);
  await expect(item('잘라내기')).not.toHaveAttribute('aria-disabled', 'true');
  await shot(s, 'clip-menu');
  await item('복사').click();
  await expect.poll(() => clipText(s)).toBe('칸21\t칸22');
  // 메뉴는 글만 싣지만, 이 앱에서 복사한 칸이라 칸으로 붙는다. 두 줄을 고르면 줄마다 되풀이한다.
  await drag(s, 4, [0, 0], [1, 1]);
  await right(4, 0, 0);
  await item('붙여넣기').click();
  await expect.poll(() => texts(s, 4)).toEqual([['칸21', '칸22'], ['칸21', '칸22']]);
  await putClip(s, '같은 글');
  await page.keyboard.press('Control+v');
  await expect.poll(() => texts(s, 4)).toEqual([['같은 글', '같은 글'], ['같은 글', '같은 글']]);
});

test('원본 서식을 지키려고 잠긴 표: 잠긴 칸은 두고 까닭을 말한다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables-locked.hwpx', 'clip-locked');
  const before = await texts(s, 3);
  await putClip(s, '1\t2\n3\t"가\n나"');
  const p = await point(s, 3, 0, 0);
  await page.mouse.click(p.x, p.y);
  await page.keyboard.press('F5');
  await page.keyboard.press('Control+v');
  await expect(notice(page)).toContainText('넣지 않았습니다');
  await shot(s, 'clip-locked');
  const after = await texts(s, 3);
  // 넣은 칸과 알린 칸을 더하면 모두다.
  const kept = after.flat().filter((t, i) => t === before.flat()[i]).length;
  const told = (await notice(page).textContent())!;
  expect(told).toBe(kept === 4 ? '잠긴 4칸은 넣지 않았습니다.' : `잠긴 ${kept}칸은 넣지 않았습니다.`);
  // 열린 표에는 그대로 들어간다.
  await click(s, 5, 0, 0);
  await page.keyboard.press('Control+v');
  await expect.poll(() => texts(s, 5)).toEqual([['1', '2'], ['3', '가\n나']]);
});

test('odt: 칸에는 나눠 넣고, 본문에서는 새 표가 된다. 되돌리면 표가 없어진다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'odt-table.odt', 'clip-odt');
  await putClip(s, '가\t나\n다\t라', EXCEL([['가', '나'], ['다', '라']]));
  // odt에는 표 도구가 없다: 누르기만 한다. 값을 지닌 칸("1,000")은 잠겨 있고 핵심부가 어느 칸인지 미리 알려 주지 않아,
  // 그 칸이 섞이면 하나도 넣지 않고 알린다.
  const at = async (row: number, col: number) => {
    const c = await point(s, 1, row, col);
    await page.mouse.click(c.x, c.y);
  };
  const before = await texts(s, 1);
  await at(2, 0);
  await page.keyboard.press('Control+v');
  await expect(notice(page)).toHaveText('잠긴 칸이 있어 넣지 않았습니다. 그 칸을 빼고 다시 붙여 주세요.');
  expect(await texts(s, 1)).toEqual(before);
  await at(3, 0);
  await page.keyboard.press('Control+v');
  await expect.poll(async () => (await texts(s, 1))[3]).toEqual(['가', '나']);
  await expect(notice(page)).toHaveText('표 밖의 2칸은 넣지 않았습니다.');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await shot(s, 'clip-odt');
  const t = await tableAt(s, 1);
  const p = await pagePoint(page, { x: t.x + 4, y: t.y - 14 }, t.page);
  await page.mouse.click(p.x, p.y);
  await page.keyboard.press('Control+v');
  await expect.poll(async () => (await bodyTables(s)).length).toBe(2);
  const made = (await bodyTables(s)).find((x) => x.rows === 2 && x.cols === 2)!;
  await expect.poll(() => texts(s, made.at.para)).toEqual([['가', '나'], ['다', '라']]);
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  await shot(s, 'clip-odt-newtable');
  await page.keyboard.press('Control+z');
  await page.keyboard.press('Control+z');
  await expect.poll(async () => (await bodyTables(s)).length).toBe(1);
});

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 안에 표나 그림이 든 칸은 잘라내거나 덮어써도 남고 알린다. 글이 같은 칸은 그대로다`, async ({ page, request, context, theme }) => {
    const s = await setup(page, request, context, theme, `tables.${ext}`, `clip-inner-${ext}`);
    const count = async () => (await docTablesAll(request, s.docId)).tables.length;
    const [tables, before] = [await count(), await texts(s, 2)];
    // 칸 (3,3)에는 글과 2×2 표가 들었다. 가운데를 누르면 안쪽 표라 옆 칸에서 옮겨 간다.
    await click(s, 2, 3, 2);
    await pick(s);
    await page.keyboard.press('ArrowRight');
    await page.waitForTimeout(400);
    await page.keyboard.press('Control+x');
    await expect(notice(page)).toHaveText('안에 표나 그림이 든 1칸은 지우지 않았습니다.');
    await shot(s, `clip-inner-${ext}`);
    expect(await texts(s, 2)).toEqual(before);
    expect(await count()).toBe(tables);
    // 두 칸을 복사해 제자리에 붙이면 문서가 그대로다.
    const { revision } = await docTablesAll(request, s.docId);
    await page.keyboard.press('Shift+ArrowLeft');
    await page.waitForTimeout(400);
    await page.keyboard.press('Control+c');
    await page.keyboard.press('Control+v');
    await page.waitForTimeout(400);
    expect((await docTablesAll(request, s.docId)).revision).toBe(revision);
    // 다른 값이면 안에 표가 든 칸만 두고 넣는다.
    await putClip(s, '1\t2', EXCEL([['1', '2']]));
    await page.keyboard.press('Control+v');
    await expect(notice(page)).toHaveText('안에 표나 그림이 든 1칸은 넣지 않았습니다.');
    await expect.poll(async () => (await texts(s, 2))[3]).toEqual([...before[3].slice(0, -2), '1', before[3][before[3].length - 1]]);
    expect(await count()).toBe(tables);
  });
}

test('글 가운데의 그림은 칸째 두고, 칸 맨 앞의 그림은 남기고 글만 바꾼다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-picture');
  const png = { name: 'p.png', mimeType: 'image/png', buffer: pngBytes(12, 12) };
  const pictures = async () => (await docPictures(request, s.docId)).length;
  const n = await pictures();
  // (0,0)은 글 가운데, (0,1)은 글 맨 앞에 그림을 넣는다.
  for (const [col, keys] of [[0, ['Home', 'ArrowRight']], [1, ['Home']]] as const) {
    await click(s, 4, 0, col);
    for (const k of keys) await page.keyboard.press(k);
    await pasteFiles(page, [png]);
    await expect.poll(pictures).toBe(n + col + 1);
    await page.keyboard.press('Escape');
  }
  const before = await texts(s, 4);
  await click(s, 4, 1, 0);
  await pick(s);
  await page.keyboard.press('ArrowUp');
  await putClip(s, '1\t2', EXCEL([['1', '2']]));
  await page.keyboard.press('Control+v');
  await expect(notice(page)).toHaveText('안에 표나 그림이 든 1칸은 넣지 않았습니다.');
  await expect.poll(async () => (await texts(s, 4))[0]).toEqual([before[0][0], '2']);
  expect(await pictures()).toBe(n + 2);
  await shot(s, 'clip-picture');
});

test('웹 쪽에서 복사한 표(합친 칸, 빈 첫 칸, 칸 안의 두 줄)도 값이 제 칸에 간다. 합친 칸 하나는 한 칸이다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-web');
  const web = await context.newPage();
  await web.setContent('<table><tr><th></th><th>1월</th></tr><tr><td rowspan="2">매출</td><td>10<br>20</td></tr><tr><td>30</td></tr></table>');
  await web.keyboard.press('Control+a');
  await web.keyboard.press('Control+c');
  await web.close();
  await page.bringToFront();
  const before = await texts(s, 2);
  await click(s, 2, 0, 1);
  await page.keyboard.press('Control+v');
  // 큰 표의 (1,1)~(2,2)에 합친 칸이 없다: 줄마다 두 칸씩만 바뀐다.
  await expect.poll(async () => (await texts(s, 2))[1].slice(1, 3)).toEqual(['매출', '10\n20']);
  const after = await texts(s, 2);
  expect(after[0].slice(0, 3)).toEqual([before[0][0], '', '1월']);
  expect(after[2].slice(-3, -1)).toEqual(['', '30']);
  expect(after[3]).toEqual(before[3]);
  await shot(s, 'clip-web');
  // 붙인 뒤 Tab은 다음 칸이고, 초점은 편집면에 남는다.
  await page.keyboard.press('Tab');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('탭');
  await expect.poll(async () => (await texts(s, 2))[0][2]).toBe('탭1월');
  // 세로로 합친 (1,0)-(2,0) 하나를 복사해 작은 표에 붙이면 그 칸만 바뀐다.
  await click(s, 2, 1, 0);
  await pick(s);
  await page.waitForTimeout(400);
  await page.keyboard.press('Control+c');
  const small = await texts(s, 4);
  await click(s, 4, 0, 0);
  await page.keyboard.press('Control+v');
  await expect.poll(async () => (await texts(s, 4))[0][0]).toContain(after[1][0]);
  expect((await texts(s, 4)).flat().slice(1)).toEqual(small.flat().slice(1));
});

test('웹 쪽의 flex 상자 안의 값은 붙지 않고, 이름 옆의 작은 이름표는 줄을 나누지 않는다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-flex');
  const web = await context.newPage();
  // 모양을 class로 준 표: 크로미움이 복사할 때 style로 옮겨 싣는다.
  await web.setContent(
    '<style>.row{display:flex;gap:4px}.tag{display:inline-flex}</style><table><tr><td><div class="row"><span>12</span><span>34</span></div></td><td>홍길동 <div class="tag">신규</div></td></tr></table>',
  );
  await web.keyboard.press('Control+a');
  await web.keyboard.press('Control+c');
  await web.close();
  await page.bringToFront();
  const was = await texts(s, 4);
  await click(s, 4, 0, 0);
  await page.keyboard.press('Control+v');
  await expect.poll(() => texts(s, 4)).toEqual([['12\n34', '홍길동 신규'], ...was.slice(1)]);
  await shot(s, 'clip-flex');
});

test('엑셀의 한 열을 메뉴로 붙여도 고른 한 열에 나뉜다', async ({ page, request, context, theme }) => {
  const s = await setup(page, request, context, theme, 'tables.hwpx', 'clip-column');
  const before = await texts(s, 4);
  await putClip(s, '10\r\n20\r\n', EXCEL([['10'], ['20']]));
  await drag(s, 4, [0, 1], [1, 1]);
  const p = await point(s, 4, 1, 1);
  await page.mouse.click(p.x, p.y, { button: 'right' });
  await page.getByRole('toolbar', { name: '편집 메뉴' }).getByRole('button', { name: '붙여넣기', exact: true }).click();
  await expect.poll(() => texts(s, 4)).toEqual([[before[0][0], '10'], [before[1][0], '20']]);
});

test('붙이고 곧바로 탭을 바꿔도 새 표와 칸이 끝까지 채워져 저장된다', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  const [a, b] = [await workCopy(request, 'tables.hwpx', 'clip-tab-a'), await workCopy(request, 'four-pages.hwp', 'clip-tab-b')];
  await openDocs(page, theme, [b, a], { effects: 'plain' });
  const tab = (path: string) => page.getByRole('tab', { name: path.slice(path.lastIndexOf('/') + 1) });
  await expect(page.getByRole('tab')).toHaveCount(2);
  await tab(a).click();
  await expect(tab(a)).toHaveAttribute('aria-selected', 'true');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await expect(editBox(page)).toBeAttached();
  const s: Scene = { page, request, path: a, docId: await docIdByName(request, a.slice(a.lastIndexOf('/') + 1)) };
  const n = (await bodyTables(s)).length;
  await putClip(s, '1\t2\n3\t4', EXCEL([['1', '2'], ['3', '4']]));
  const t = await tableAt(s, 2);
  const p = await pagePoint(page, { x: t.x + 300, y: t.y - 12 }, t.page);
  await page.mouse.click(p.x, p.y);
  await expect(editBox(page)).toBeFocused();
  // 고침을 늦춰, 만들기와 채우기가 모두 도는 동안 탭을 바꾸게 한다.
  await slowEdits(page, 300);
  await page.keyboard.type('앞');
  await page.keyboard.press('Control+v');
  await page.keyboard.type('뒤');
  await tab(b).click();
  await expect(tab(b)).toHaveAttribute('aria-selected', 'true');
  await expect.poll(async () => (await bodyTables(s)).length).toBe(n + 1);
  const made = (await bodyTables(s)).find((x) => x.rows === 2 && x.cols === 2 && x.at.para > 0 && x.at.para < t.at.para + 2)!;
  await expect.poll(() => texts(s, made.at.para)).toEqual([['1뒤', '2'], ['3', '4']]);
  await expect.poll(async () => (await inspectFile(request, a)).paragraphs).toContain('1뒤');
});

test('글·Tab·붙이기를 하고 곧바로 다른 탭에 다녀와도 그대로 둔 것과 같다', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  const [a, b] = [await workCopy(request, 'tables.hwpx', 'clip-trip-a'), await workCopy(request, 'tables.hwpx', 'clip-trip-b')];
  await openDocs(page, theme, [b, a], { effects: 'plain' });
  const tab = (path: string) => page.getByRole('tab', { name: path.slice(path.lastIndexOf('/') + 1) });
  await expect(page.getByRole('tab')).toHaveCount(2);
  const scene = async (path: string): Promise<Scene> => ({ page, request, path, docId: await docIdByName(request, path.slice(path.lastIndexOf('/') + 1)) });
  const [s, other] = [await scene(a), await scene(b)];
  await tab(a).click();
  await expect(tab(a)).toHaveAttribute('aria-selected', 'true');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  const was = await texts(s, 2);
  await putClip(s, '1\t2', EXCEL([['1', '2']]));
  await click(s, 2, 1, 0);
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('End');
  await slowEdits(page, 300);
  await page.keyboard.type('가');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Control+v');
  await tab(b).click();
  await expect(tab(b)).toHaveAttribute('aria-selected', 'true');
  // 앞 문서의 보기는 숨어서 하던 일을 마친다: 보이지 않고, 초점은 보는 문서에 있다.
  const hidden = page.locator('.scroller.hidden');
  await expect(hidden).toHaveCount(1);
  await expect(hidden).toBeHidden();
  await expect(hidden).toHaveJSProperty('inert', true);
  await expect(editBox(page)).toHaveCount(1);
  await expect(editBox(page)).toBeFocused();
  await shot(s, `clip-trip-away-${theme}`);
  await page.keyboard.type('나');
  await tab(a).click();
  await expect(hidden).toHaveCount(1);
  const want = was.map((r, i) => (i === 1 ? [`${r[0]}가`, '1', '2', ...r.slice(3)] : r));
  await expect.poll(() => texts(s, 2)).toEqual(want);
  await expect(hidden).toHaveCount(0);
  // 돌아온 화면에도 새 글이 보이고, 이어서 치면 그 칸에 들어간다.
  await expect.poll(() => paperText(page)).toContain(want[1].slice(0, 3).join(''));
  await shot(s, `clip-trip-back-${theme}`);
  // 다른 문서에는 거기서 친 글만 들어갔다.
  expect(await texts(other, 2)).toEqual(was);
  await expect.poll(async () => (await inspectFile(request, b)).paragraphs.some((p) => p.startsWith('나'))).toBe(true);
});

test('다른 탭에서 복사하고 곧바로 이 탭에 붙이면, 복사가 늦어도 방금 복사한 글이 들어간다', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  const [a, b] = [await workCopy(request, 'tables.hwpx', 'clip-carry-a'), await workCopy(request, 'tables.hwpx', 'clip-carry-b')];
  await openDocs(page, theme, [b, a], { effects: 'plain' });
  const tab = (path: string) => page.getByRole('tab', { name: path.slice(path.lastIndexOf('/') + 1) });
  await expect(page.getByRole('tab')).toHaveCount(2);
  const scene = async (path: string): Promise<Scene> => ({ page, request, path, docId: await docIdByName(request, path.slice(path.lastIndexOf('/') + 1)) });
  const [s, other] = [await scene(a), await scene(b)];
  await tab(a).click();
  await expect(tab(a)).toHaveAttribute('aria-selected', 'true');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  const was = await texts(s, 4);
  await tab(b).click();
  await expect(tab(b)).toHaveAttribute('aria-selected', 'true');
  await putClip(other, '옛글');
  await click(other, 4, 1, 1);
  await expect(editBox(page)).toBeFocused();
  // 붙일 때까지 고침을 붙들어, 복사가 그 뒤에 끝나게 한다.
  let go = () => {};
  const held = new Promise<void>((r) => (go = r));
  await page.route(/\/cmd\/doc_(edit|compose)$/, async (route) => {
    await held;
    await route.continue().catch(() => {});
  });
  await page.keyboard.type('새 글');
  await page.keyboard.press('Shift+Home');
  await page.keyboard.press('Control+c');
  await tab(a).click();
  await expect(tab(a)).toHaveAttribute('aria-selected', 'true');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await click(s, 4, 0, 0);
  await pick(s);
  await page.keyboard.press('Control+v');
  await page.waitForTimeout(300);
  expect(await clipText(s)).toBe('옛글');
  expect(await texts(s, 4)).toEqual(was);
  go();
  await expect.poll(async () => (await texts(s, 4))[0][0]).toContain('새 글');
  expect((await texts(s, 4)).flat().slice(1)).toEqual(was.flat().slice(1));
  expect(await clipText(s)).toContain('새 글');
  await shot(s, 'clip-carry');
});

// 새 표는 한컴 새 표처럼 쪽에서 줄 단위로 나뉜다.
test('한 쪽보다 긴 묶음을 본문에 붙이면 새 표의 모든 칸이 종이 안에 놓인다', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  await newDocCmd(request, 'hwpx');
  await page.goto(`/?theme=${theme}&effects=plain`);
  await expect(editBox(page)).toBeAttached();
  const s: Scene = { page, request, path: '', docId: await docIdByName(request, '새 문서 1') };
  const rows = Array.from({ length: 100 }, (_, i) => [`${i + 1}`, '가', '나']);
  await putClip(s, rows.map((r) => r.join('\t')).join('\r\n'), EXCEL(rows));
  await editBox(page).focus();
  await page.keyboard.press('Control+v');
  await expect.poll(async () => (await docTablesAll(request, s.docId)).tables.flatMap((t) => t.cells).length).toBe(300);
  const { pages } = await cmd<{ pages: { height: number }[] }>(request, 'doc_pages', { docId: s.docId });
  const parts = (await docTablesAll(request, s.docId)).tables;
  for (const t of parts) for (const c of t.cells) expect(c.y + c.h).toBeLessThanOrEqual(pages[t.page].height);
  expect(new Set(parts.map((t) => t.page)).size).toBeGreaterThan(1);
});
