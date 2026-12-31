// 표 고치기(M3e): 표 도구로 줄·칸 넣기·지우기, 칸 끌어 고르기와 합치기(M)·나누기(S, /나누기 2x1), 세로 금 끌기와 되돌리기, 가로 금 끌기와 같게 나누기,
// 배경·테두리, 칸 맞춤·여백·제목 줄·선 종류, /표 3x4(본문·칸 안), /표지우기와 되돌리기, 한컴 글쇠, 칸 안 표, 잠긴 표, 되돌리기·다시 하기 뒤 저장. hwp·hwpx 둘 다.
// 시험 문서 tables.*(testkit `table_fixture2`): 문단 0 = 구역 첫 문단 2×2 표("첫rc"), 문단 1 "표 앞 문단",
// 문단 2 = 4×4 큰 표("칸rc", 세로 합친 칸 (1,0)–(2,0), 가로 합친 칸 (0,2)–(0,3), 칸 (3,3) 안에 2×2 표 "안rc"), 문단 3 "표 뒤 문단",
// 문단 4 = 2×2 끝 표("끝rc"). tables-locked.*(`locked_table_fixture`): 문단 3 = 잠긴 2×2 표("잠rc"), 문단 5 = 열린 2×2 표("열rc").
// 확인은 핵심부의 표 목록(doc_tables)과 화면(도구·덧그림·알림), 저장된 파일을 다시 연 표 목록으로 한다.
import type { APIRequestContext, Page } from '@playwright/test';
import {
  clickGlyph,
  docIdByName,
  docTablesAll,
  editBox,
  expect,
  inspectFile,
  notice,
  openForEdit,
  pagePoint,
  paperHas,
  paperText,
  pillState,
  reopenTables,
  test,
  workCopy,
  type TableCellEntry,
  type TableEntry,
  SAVED_PILL,
} from './fixtures';

const LOCKED_LINE = '이 표는 원본 서식을 지키려고 잠겨 있습니다.';
const LOCKED_EDIT = '이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.';

const tool = (page: Page) => page.getByRole('toolbar', { name: '표 도구' });
const toolBtn = (page: Page, name: string) => tool(page).getByRole('button', { name, exact: true });
const bar = (page: Page) => page.getByLabel('입력 막대');
const live = (page: Page) => page.getByTestId('table-live');
const cellSel = (page: Page) => page.getByTestId('table-cell-sel');

interface Scene {
  path: string;
  docId: string;
}

async function setup(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', file: string, scene: string): Promise<Scene> {
  const path = await workCopy(request, file, scene);
  await openForEdit(page, theme, path);
  // 처음 커서(문서 처음)가 올 때까지: 새로 띄운 개발 서버의 첫 문서는 첫 커서 옮기기가 오래 걸릴 수 있고, 그동안의 누르기는 줄에서 기다린다.
  await expect(page.locator('.overlay .caret')).toBeAttached({ timeout: 30_000 });
  const name = path.slice(path.lastIndexOf('/') + 1);
  return { path, docId: await docIdByName(request, name) };
}

const all = async (request: APIRequestContext, s: Scene) => (await docTablesAll(request, s.docId)).tables;
const revision = async (request: APIRequestContext, s: Scene) => (await docTablesAll(request, s.docId)).revision;

/** 본문 문단 `para`의 표(쪽 넘는 표면 첫 조각). */
function bodyTable(list: TableEntry[], para: number): TableEntry {
  const t = list.find((x) => x.at.para === para && x.at.cell.length === 0);
  if (!t) throw new Error(`문단 ${para}에 본문 표가 없다`);
  return t;
}
/** 칸 안 표(첫 것). */
function innerTable(list: TableEntry[]): TableEntry {
  const t = list.find((x) => x.depth > 0);
  if (!t) throw new Error('칸 안 표가 없다');
  return t;
}
function cellOf(t: TableEntry, row: number, col: number): TableCellEntry {
  const c = t.cells.find((x) => x.row <= row && row < x.row + x.rowSpan && x.col <= col && col < x.col + x.colSpan);
  if (!c) throw new Error(`칸 (${row},${col})이 없다`);
  return c;
}
/** 표 모양(줄·칸 수와 칸 격자). 다시 연 문서와 견준다. */
const shape = (t: TableEntry) => ({
  rows: t.rows,
  cols: t.cols,
  cells: t.cells.map((c) => [c.row, c.col, c.rowSpan, c.colSpan, Math.round(c.w)]),
});

/** 칸 (row, col) 가운데의 화면 점. */
async function cellPoint(page: Page, t: TableEntry, row: number, col: number): Promise<{ x: number; y: number }> {
  const c = cellOf(t, row, col);
  return pagePoint(page, { x: c.x + c.w / 2, y: c.y + c.h / 2 }, t.page);
}

/** 칸을 눌러 커서를 둔다. 표 도구가 뜰 때까지(표 목록이 아직 안 왔으면 다시 누른다. 누를 점도 그때마다 다시 잰다). */
async function clickCell(page: Page, t: TableEntry, row: number, col: number): Promise<void> {
  await expect(async () => {
    const p = await cellPoint(page, t, row, col);
    await page.mouse.click(p.x, p.y);
    await expect(tool(page)).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 10_000 });
}

/** 칸에서 칸으로 끌어 칸 선택을 만든다. */
async function dragCells(page: Page, t: TableEntry, from: [number, number], to: [number, number]): Promise<void> {
  const a = await cellPoint(page, t, from[0], from[1]);
  const b = await cellPoint(page, t, to[0], to[1]);
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move((a.x + b.x) / 2, (a.y + b.y) / 2, { steps: 4 });
  await page.mouse.move(b.x, b.y, { steps: 4 });
  await page.mouse.up();
}

/** 입력 막대 명령 하나. */
async function barCmd(page: Page, text: string): Promise<void> {
  await bar(page).fill(text);
  await bar(page).press('Enter');
}

/** `act`를 하고 문서 수정 번호가 오를 때까지 기다린다(같은 알림 글이 이어질 때 앞 것과 가르려고). */
async function changes(request: APIRequestContext, s: Scene, act: () => Promise<void>): Promise<void> {
  const before = await revision(request, s);
  await act();
  await expect.poll(() => revision(request, s)).toBeGreaterThan(before);
}

/** 쪽 그림에 이 색(#rrggbb)이 쓰였는가(칸 배경). */
const paintsColor = (page: Page, hex: string) => paperHas(page, hex);

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: context tool: insert/delete rows and cols`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-tool-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    expect([(await main()).rows, (await main()).cols]).toEqual([4, 4]);
    // 칸 (0,1)에 커서를 두면 커서 도구가 뜬다.
    await clickCell(page, await main(), 0, 1);
    await expect(toolBtn(page, '줄 넣기')).toBeVisible();
    await expect(toolBtn(page, '합치기')).toHaveCount(0);
    await toolBtn(page, '줄 넣기').click();
    await expect.poll(async () => (await main()).rows).toBe(5);
    await expect(notice(page)).toHaveText('줄 넣음');
    // 초점은 편집면에 남는다(도구는 초점을 가져가지 않는다).
    await expect(editBox(page)).toBeFocused();
    await clickCell(page, await main(), 0, 1);
    await toolBtn(page, '칸 넣기').click();
    await expect.poll(async () => (await main()).cols).toBe(5);
    await expect(notice(page)).toHaveText('칸 넣음');
    // 칸 넣기로 놓일 자리보다 넓어지면 모든 칸을 줄여 자리 안에 둔다.
    const wide = await main();
    expect(wide.w).toBeLessThanOrEqual(wide.placeW + 1);
    await clickCell(page, await main(), 0, 1);
    await toolBtn(page, '줄 지우기').click();
    await expect.poll(async () => (await main()).rows).toBe(4);
    await expect(notice(page)).toHaveText('줄 지움');
    await clickCell(page, await main(), 0, 1);
    await toolBtn(page, '칸 지우기').click();
    await expect.poll(async () => (await main()).cols).toBe(4);
    await expect(notice(page)).toHaveText('칸 지움');
    // 저장되고 다시 열어도 같은 표다.
    const now = shape(await main());
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(shape(bodyTable(await reopenTables(request, s.path), 2))).toEqual(now);
  });

  test(`${ext}: drag cells, merge (M) and split (S, /나누기 2x1)`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-merge-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    await clickCell(page, await main(), 1, 1);
    await dragCells(page, await main(), [1, 1], [2, 2]);
    await expect(live(page)).toHaveText('칸 2줄 2칸 고름');
    // 덧그림은 고른 칸마다 네모 하나.
    await expect(cellSel(page)).toHaveCount(4);
    // 칸 선택 도구: 합치기가 켜져 있다.
    await expect(toolBtn(page, '합치기')).toBeVisible();
    await expect(toolBtn(page, '합치기')).not.toHaveAttribute('aria-disabled', 'true');
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.press('m');
    await expect.poll(async () => {
      const c = cellOf(await main(), 1, 1);
      return [c.row, c.col, c.rowSpan, c.colSpan];
    }).toEqual([1, 1, 2, 2]);
    await expect(notice(page)).toHaveText('칸 4개 합침');
    // 합친 칸 글은 왼쪽 위 칸 끝에 줄 우선으로 모인다.
    await expect.poll(() => paperText(page)).toContain('칸11칸12칸21칸22');
    // 결과 칸 선택은 합친 칸 하나다. S는 합침을 푼다.
    await expect(live(page)).toHaveText('칸 2줄 2칸 고름');
    await page.keyboard.press('s');
    await expect.poll(async () => cellOf(await main(), 1, 1).rowSpan).toBe(1);
    await expect(notice(page)).toHaveText('칸 나눔');
    expect((await main()).cells.filter((c) => c.row >= 1 && c.row <= 2 && c.col >= 1 && c.col <= 2)).toHaveLength(4);
    // 합치지 않은 칸 하나를 고르고 S면 입력 막대에 `/나누기 `가 열린다.
    await page.keyboard.press('Escape');
    await expect(cellSel(page)).toHaveCount(0);
    await clickCell(page, await main(), 0, 1);
    await page.keyboard.press('F5');
    await expect(cellSel(page)).toHaveCount(1);
    await page.keyboard.press('s');
    await expect(bar(page)).toBeFocused();
    await expect(bar(page)).toHaveValue('/나누기 ');
    await bar(page).fill('/나누기 2x1');
    await bar(page).press('Enter');
    await expect.poll(async () => (await main()).rows).toBe(5);
    await expect(notice(page)).toHaveText('칸 나눔');
    const now = shape(await main());
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(shape(bodyTable(await reopenTables(request, s.path), 2))).toEqual(now);
  });

  test(`${ext}: drag column line, undo once`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-line-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    const before = await main();
    const c00 = cellOf(before, 0, 0);
    const c01 = cellOf(before, 0, 1);
    // 금 1(칸 0과 칸 1 사이)의 화면 점.
    const at = await pagePoint(page, { x: c00.x + c00.w, y: c00.y + c00.h / 2 }, before.page);
    const k = (await pagePoint(page, { x: 100, y: 0 })).x - (await pagePoint(page, { x: 0, y: 0 })).x;
    await expect(page.getByTestId('table-line-handle').first()).toBeAttached();
    await page.mouse.move(at.x, at.y);
    await page.mouse.down();
    await page.mouse.move(at.x + 15, at.y, { steps: 3 });
    await page.mouse.move(at.x + 30, at.y, { steps: 3 });
    // 끄는 동안 미리 보기 선과 새 너비 딱지(mm).
    await expect(page.getByTestId('table-line-preview').first()).toBeVisible();
    await expect(page.getByTestId('table-line-label')).toContainText('mm');
    await page.mouse.up();
    await expect(notice(page)).toHaveText('칸 너비 바꿈');
    const dx = 30 / (k / 100);
    await expect.poll(async () => Math.round(cellOf(await main(), 0, 0).w)).toBe(Math.round(c00.w + dx));
    const after = await main();
    // 이웃 칸만 줄고 표 너비와 다른 칸은 그대로다.
    expect(cellOf(after, 0, 1).w).toBeCloseTo(c01.w - dx, 0);
    expect(after.w).toBeCloseTo(before.w, 0);
    expect(cellOf(after, 3, 3).w).toBeCloseTo(cellOf(before, 3, 3).w, 1);
    // 되돌리기 한 번이면 처음 너비.
    await editBox(page).focus();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => Math.round(cellOf(await main(), 0, 0).w)).toBe(Math.round(c00.w));
    expect(shape(await main())).toEqual(shape(before));
  });

  test(`${ext}: a dropped line stays under the pointer, and Esc lets it go`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-stay-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    const before = await main();
    // 커서는 끄는 금보다 아래 칸에 있다.
    await clickCell(page, before, 3, 1);
    const paper = page.locator('.scroller');
    const top = () => paper.evaluate((el) => el.scrollTop);
    const start = await top();
    await paper.evaluate((el) => (el.scrollTop += 60));
    await expect.poll(top).toBe(start + 60);
    const c = cellOf(before, 0, 1);
    const at = await pagePoint(page, { x: c.x + c.w / 2, y: c.y + c.h }, before.page);
    const pull = async () => {
      await page.mouse.move(at.x, at.y);
      await page.mouse.down();
      await page.mouse.move(at.x, at.y + 40, { steps: 4 });
      await expect(page.getByTestId('table-row-preview').first()).toBeVisible();
    };
    const rev = await revision(request, s);
    await pull();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('table-row-preview')).toHaveCount(0);
    await page.mouse.up();
    await pull();
    await changes(request, s, () => page.mouse.up());
    expect(await revision(request, s)).toBe(rev + 1);
    // 새 금이 놓은 자리에 있고 화면은 넘어가지 않는다.
    const lines = page.locator('[data-testid="table-row-handle"][data-row="0"]');
    const off = () => lines.evaluateAll((els, y) => Math.min(...els.map((el) => el.getBoundingClientRect()).map((r) => Math.abs(r.top + r.height / 2 - y))), at.y + 40);
    await expect.poll(off).toBeLessThan(2);
    expect(await top()).toBe(start + 60);
    // 되돌려도 커서는 그 칸에 있어, 이어 친 글이 거기에 들어간다.
    await editBox(page).focus();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => Math.round(cellOf(await main(), 0, 1).h)).toBe(Math.round(c.h));
    const end = (t: TableEntry) => cellOf(t, 3, 1).end.offset;
    await changes(request, s, () => page.keyboard.type('가'));
    await expect.poll(async () => end(await main())).toBe(end(before) + 1);
  });

  test(`${ext}: drag a row line, then make rows and columns equal`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-row-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    const before = await main();
    const h = (t: TableEntry, row: number) => Math.round(cellOf(t, row, 1).h);
    await clickCell(page, before, 0, 1);
    const c = cellOf(before, 0, 1);
    const at = await pagePoint(page, { x: c.x + c.w / 2, y: c.y + c.h }, before.page);
    const scale = ((await pagePoint(page, { x: 0, y: 100 })).y - (await pagePoint(page, { x: 0, y: 0 })).y) / 100;
    await page.mouse.move(at.x, at.y);
    await page.mouse.down();
    await page.mouse.move(at.x, at.y + 20, { steps: 3 });
    await page.mouse.move(at.x, at.y + 40, { steps: 3 });
    await expect(page.getByTestId('table-row-preview')).toBeVisible();
    await expect(page.getByTestId('table-line-label')).toContainText('mm');
    if (process.env.TABLE_SHOT) await page.screenshot({ path: `${process.env.TABLE_SHOT}-row-${ext}.png` });
    await page.mouse.up();
    await expect(notice(page)).toHaveText('줄 높이 바꿈');
    // 끈 줄만 높아지고 아래는 밀린다. 커서는 있던 칸에 남는다.
    await expect.poll(async () => Math.abs(cellOf(await main(), 0, 1).h - c.h - 40 / scale)).toBeLessThan(1);
    const tall = await main();
    expect([h(tall, 1), h(tall, 2), h(tall, 3)]).toEqual([h(before, 1), h(before, 2), h(before, 3)]);
    expect(cellOf(tall, 3, 1).y - cellOf(before, 3, 1).y).toBeCloseTo(cellOf(tall, 0, 1).h - c.h, 1);
    await expect(toolBtn(page, '줄 넣기')).toBeVisible();
    // 글보다 낮추면 글 높이에서 멈춘다.
    await changes(request, s, () => barCmd(page, '/줄 높이 1'));
    await expect(notice(page)).toHaveText('줄 높이 바꿈. 글보다 낮아지지는 않습니다.');
    expect(h(await main(), 0)).toBe(h(before, 0));
    // 고른 두 줄을 같게: 합은 그대로다.
    await changes(request, s, () => barCmd(page, '/줄 높이 12'));
    const uneven = await main();
    await dragCells(page, uneven, [0, 0], [1, 1]);
    await toolBtn(page, '칸 모양').click();
    await changes(request, s, () => toolBtn(page, '높이 같게').click());
    await expect(notice(page)).toHaveText('줄 높이를 같게 함');
    // 세로로 합친 칸 때문에 고른 범위가 셋째 줄까지 넓어진다.
    const even = await main();
    expect(new Set([h(even, 0), h(even, 1), h(even, 2)]).size).toBe(1);
    expect(even.h).toBeCloseTo(uneven.h, 0);
    // 너비: 고른 칸이 없으면 표 전체다.
    await clickCell(page, even, 0, 0);
    const side = cellOf(even, 0, 0);
    const edge = await pagePoint(page, { x: side.x + side.w, y: side.y + side.h / 2 }, even.page);
    await page.mouse.move(edge.x, edge.y);
    await page.mouse.down();
    await page.mouse.move(edge.x + 30, edge.y, { steps: 4 });
    await changes(request, s, () => page.mouse.up());
    await changes(request, s, () => barCmd(page, '/칸 너비 같게'));
    await expect(notice(page)).toHaveText('칸 너비를 같게 함');
    const wide = await main();
    expect(Math.max(...[0, 1, 2, 3].map((k) => cellOf(wide, 3, k).w)) - Math.min(...[0, 1, 2, 3].map((k) => cellOf(wide, 3, k).w))).toBeLessThan(0.1);
    expect(wide.w).toBeCloseTo(before.w, 0);
    const looks = (t: TableEntry) => ({ ...shape(t), heights: t.cells.map((x) => Math.round(x.h)) });
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(looks(bodyTable(await reopenTables(request, s.path), 2))).toEqual(looks(wide));
  });

  test(`${ext}: background swatch and border all/outside/none`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-paint-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    expect(await paintsColor(page, '#fff2cc')).toBe(false);
    await clickCell(page, await main(), 1, 1);
    await toolBtn(page, '배경').click();
    await expect(toolBtn(page, '노랑')).toBeVisible();
    await expect(toolBtn(page, '돌아가기')).toBeVisible();
    await changes(request, s, () => toolBtn(page, '노랑').click());
    await expect(notice(page)).toHaveText('배경 바꿈');
    await expect.poll(() => paintsColor(page, '#fff2cc')).toBe(true);
    // 배경 없애기.
    await clickCell(page, await main(), 1, 1);
    await toolBtn(page, '배경').click();
    await changes(request, s, () => toolBtn(page, '없음').click());
    await expect.poll(() => paintsColor(page, '#fff2cc')).toBe(false);
    // 칸 선택에 테두리 셋.
    await dragCells(page, await main(), [1, 1], [2, 2]);
    await expect(live(page)).toHaveText('칸 2줄 2칸 고름');
    // 시험 문서 칸은 모두 실선이라 '모든 선'부터면 바뀌는 것이 없다(할 일 없음은 기록되지 않는다). 없앤 뒤 바깥, 모두 차례로.
    for (const name of ['선 없음', '바깥 선', '모든 선']) {
      await toolBtn(page, '테두리').click();
      await changes(request, s, () => toolBtn(page, name).click());
      await expect(notice(page)).toHaveText('테두리 바꿈');
    }
    // 표 모양(줄·칸·너비)은 그대로이고, 저장해 다시 열어도 같다.
    const now = shape(await main());
    expect([now.rows, now.cols]).toEqual([4, 4]);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(shape(bodyTable(await reopenTables(request, s.path), 2))).toEqual(now);
  });

  test(`${ext}: cell alignment, padding, title row and line style from the tool and the bar`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-look-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    const before = await main();
    // 칸 모양 줄: 지금 자리가 눌려 있고, 누르면 그 칸만 바뀐다.
    await clickCell(page, before, 1, 0);
    await toolBtn(page, '칸 모양').click();
    await expect(toolBtn(page, '아래')).toHaveAttribute('aria-pressed', 'false');
    await changes(request, s, () => toolBtn(page, '아래').click());
    await expect(notice(page)).toHaveText('칸 아래로 맞춤');
    // 배경·테두리처럼 명령 뒤에는 첫 줄로 돌아온다. 다시 열면 새 자리가 눌려 있다.
    await toolBtn(page, '칸 모양').click();
    await expect(toolBtn(page, '아래')).toHaveAttribute('aria-pressed', 'true');
    // 여백은 막대로 이어진다. 값을 이어 적으면 칸이 커진다.
    await toolBtn(page, '여백').click();
    await expect(bar(page)).toBeFocused();
    await expect(bar(page)).toHaveValue('/칸 여백 ');
    await page.keyboard.type('5');
    await changes(request, s, () => page.keyboard.press('Enter'));
    await expect(notice(page)).toHaveText('칸 여백 바꿈');
    await expect.poll(async () => cellOf(await main(), 1, 0).h).toBeGreaterThan(cellOf(before, 1, 0).h);
    // 제목 줄을 정해도 커서는 있던 칸에 남아 이어 쓸 수 있다.
    await clickCell(page, await main(), 1, 1);
    await page.keyboard.press('End');
    await changes(request, s, () => barCmd(page, '/제목 줄'));
    await expect(notice(page)).toHaveText(/^제목 줄 정함/);
    await editBox(page).focus();
    await changes(request, s, () => page.keyboard.type('끝'));
    await expect.poll(() => paperText(page)).toContain('칸11끝');
    // 선 종류·굵기·색: 도구의 테두리 줄에서 막대로.
    expect(await paintsColor(page, '#ff0000')).toBe(false);
    await dragCells(page, await main(), [1, 1], [2, 2]);
    await toolBtn(page, '테두리').click();
    await toolBtn(page, '종류·굵기·색').click();
    await expect(bar(page)).toHaveValue('/테두리 ');
    await page.keyboard.type('점선 0.5 빨강');
    await changes(request, s, () => page.keyboard.press('Enter'));
    await expect(notice(page)).toHaveText('테두리 바꿈');
    await expect.poll(() => paintsColor(page, '#ff0000')).toBe(true);
    if (process.env.TABLE_SHOT) await page.screenshot({ path: `${process.env.TABLE_SHOT}-${ext}.png` });
    // 모르는 굵기는 까닭을 말하고 문서는 그대로다.
    const rev = await revision(request, s);
    await barCmd(page, '/테두리 0.35');
    await expect(notice(page)).toHaveText(/^테두리 굵기는 0\.1·/);
    expect(await revision(request, s)).toBe(rev);
    // 모두 되돌리면 처음 표고, 다시 하면 고친 표다. 저장해 다시 열어도 같다.
    const looks = (t: TableEntry) => ({ ...shape(t), heights: t.cells.map((c) => Math.round(c.h)) });
    const now = looks(await main());
    await editBox(page).focus();
    for (let i = 0; i < 5; i++) await changes(request, s, () => page.keyboard.press('Control+z'));
    await expect.poll(() => paintsColor(page, '#ff0000')).toBe(false);
    expect(looks(await main())).toEqual(looks(before));
    for (let i = 0; i < 5; i++) await changes(request, s, () => page.keyboard.press('Control+y'));
    await expect.poll(() => paintsColor(page, '#ff0000')).toBe(true);
    expect(looks(await main())).toEqual(now);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(looks(bodyTable(await reopenTables(request, s.path), 2))).toEqual(now);
  });

  test(`${ext}: /표 3x4 in body and in cell`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-create-${ext}`);
    const before = await all(request, s);
    const tops = (l: TableEntry[]) => l.filter((t) => t.depth === 0);
    // 본문: "표 앞 문단"(문단 1) 끝에 커서.
    await clickGlyph(page, '앞');
    await page.keyboard.press('End');
    await barCmd(page, '/표 3x4');
    await expect(notice(page)).toHaveText('표 넣음');
    await expect.poll(async () => tops(await all(request, s)).length).toBe(tops(before).length + 1);
    const made = tops(await all(request, s)).find((t) => t.rows === 3 && t.cols === 4);
    expect(made, '새 3×4 표').toBeTruthy();
    // 새 표는 놓일 자리에서 566HU(약 7.5px)를 뺀 너비다.
    expect(made!.w).toBeLessThan(made!.placeW);
    expect(made!.w).toBeGreaterThan(made!.placeW - 20);
    // 칸 안: 큰 표 칸 (0,0)에 커서를 두고 /표 2x3.
    const big = (await all(request, s)).find((t) => t.depth === 0 && t.rows === 4 && t.cols === 4 && t.cells.some((c) => c.rowSpan === 2))!;
    await clickCell(page, big, 0, 0);
    await barCmd(page, '/표 2x3');
    await expect(notice(page)).toHaveText('표 넣음');
    await expect.poll(async () => (await all(request, s)).filter((t) => t.depth === 1 && t.rows === 2 && t.cols === 3).length).toBe(1);
    const inner = (await all(request, s)).find((t) => t.depth === 1 && t.rows === 2 && t.cols === 3)!;
    expect(inner.at.cell.length).toBe(1);
    // 표 크기 밖은 글귀로 알리고 문서는 그대로.
    const rev = await revision(request, s);
    await barCmd(page, '/표 0x4');
    await expect(notice(page)).toHaveText(/표/);
    await page.waitForTimeout(300);
    expect(await revision(request, s)).toBe(rev);
    const shapes = (await all(request, s)).map(shape);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect((await reopenTables(request, s.path)).map(shape)).toEqual(shapes);
  });

  test(`${ext}: /표지우기 and undo`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-delete-${ext}`);
    const before = await all(request, s);
    await clickCell(page, bodyTable(before, 4), 0, 0);
    await barCmd(page, '/표지우기');
    await expect(notice(page)).toHaveText('표 지움');
    await expect.poll(async () => (await all(request, s)).length).toBe(before.length - 1);
    expect((await all(request, s)).some((t) => t.at.para === 4 && t.depth === 0)).toBe(false);
    // 쪽 그림은 표 목록과 따로 온다(핵심부 목록이 먼저 바뀌어도 화면은 그 수정 번호의 그림이 올 때 바뀐다).
    await expect.poll(() => paperText(page)).not.toContain('끝00');
    // 지운 문서도 저장된다.
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await editBox(page).focus();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await all(request, s)).length).toBe(before.length);
    expect(shape(bodyTable(await all(request, s), 4))).toEqual(shape(bodyTable(before, 4)));
    await expect.poll(() => paperText(page)).toContain('끝00');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect((await reopenTables(request, s.path)).map(shape)).toEqual(before.map(shape));
  });

  test(`${ext}: hancom keys: tab, shift+tab, ctrl+enter, f5 + shift+arrow, delete, alt+insert`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-keys-${ext}`);
    const last = () => all(request, s).then((l) => bodyTable(l, 4));
    await clickCell(page, await last(), 0, 0);
    // Tab: 다음 칸 첫 자리. Shift+Tab: 앞 칸.
    await page.keyboard.press('Tab');
    await page.keyboard.type('A');
    await expect.poll(() => paperText(page)).toContain('A끝01');
    await page.keyboard.press('Shift+Tab');
    await page.keyboard.type('B');
    await expect.poll(() => paperText(page)).toContain('B끝00');
    // 칸 안 Tab은 탭 글자를 넣지 않는다.
    expect(await paperText(page)).not.toContain('\t');
    // F5: 지금 칸 고르기. Shift+→: 넓히기. Delete: 고른 칸 글 지우기(선택은 그대로).
    await page.keyboard.press('F5');
    await expect(live(page)).toHaveText('칸 1줄 1칸 고름');
    await page.keyboard.press('Shift+ArrowRight');
    await expect(live(page)).toHaveText('칸 1줄 2칸 고름');
    await page.keyboard.press('Delete');
    await expect.poll(() => paperText(page)).not.toContain('끝01');
    expect(await paperText(page)).not.toContain('끝00');
    expect(await paperText(page)).toContain('끝10');
    await expect(cellSel(page)).toHaveCount(2);
    // Esc: 선택을 풀고 커서는 닻 칸.
    await page.keyboard.press('Escape');
    await expect(live(page)).toHaveText('칸 고르기 풀림');
    await expect(cellSel(page)).toHaveCount(0);
    // 닻 칸 (0,0)에서 Tab 셋이면 마지막 칸, 한 번 더면 아래에 줄을 넣는다.
    for (let i = 0; i < 3; i++) await page.keyboard.press('Tab');
    await page.keyboard.type('C');
    await expect.poll(() => paperText(page)).toContain('C끝11');
    await page.keyboard.press('Tab');
    await expect.poll(async () => (await last()).rows).toBe(3);
    // Ctrl+Enter: 아래에 줄 넣기.
    await page.keyboard.press('Control+Enter');
    await expect.poll(async () => (await last()).rows).toBe(4);
    // Alt+Insert: 넣기 목록만 든 명령 막대.
    await page.keyboard.press('Alt+Insert');
    const listBox = page.getByTestId('command-list');
    await expect(listBox).toBeVisible();
    await expect(listBox.getByRole('option')).toHaveCount(4);
    await expect(listBox.getByRole('option').first()).toContainText('줄위');
    await page.keyboard.press('Escape');
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(shape(bodyTable(await reopenTables(request, s.path), 4))).toMatchObject({ rows: 4, cols: 2 });
  });

  test(`${ext}: 표를 옮겨도 커서는 있던 칸에 있어, 이어 친 글과 Backspace가 그 칸에만 든다`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-move-${ext}`);
    const main = async () => (await all(request, s)).find((t) => t.at.cell.length === 0 && t.rows === 4)!;
    const paras = async () => (await inspectFile(request, s.path)).paragraphs;
    const before = await paras();
    await clickCell(page, await main(), 1, 1);
    await page.keyboard.press('End');
    const grip = (await page.getByTestId('table-grip-move').boundingBox())!;
    const [x, y] = [grip.x + grip.width / 2, grip.y + grip.height / 2];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y + 250, { steps: 10 });
    await page.mouse.up();
    await expect(notice(page)).toHaveText('표 옮김');
    const moved = (await main()).at.para;
    expect(moved).toBeGreaterThan(2);
    await expect(cellSel(page)).toHaveCount(0);
    await page.keyboard.press('Backspace');
    await page.keyboard.type('memo');
    await changes(request, s, () => barCmd(page, '/표 위로'));
    await expect.poll(async () => (await main()).at.para).toBeLessThan(moved);
    await expect(cellSel(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
    await expect(page.locator('.overlay .caret')).toBeInViewport();
    await page.keyboard.type('Z');
    const want = before.map((t) => (t === '칸11' ? '칸1memoZ' : t)).sort();
    await expect.poll(async () => (await paras()).sort()).toEqual(want);
  });

  test(`${ext}: nested table ops`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-nested-${ext}`);
    const before = await all(request, s);
    const inner = () => all(request, s).then(innerTable);
    const outer = () => all(request, s).then((l) => bodyTable(l, 2));
    expect([(await inner()).rows, (await inner()).cols, (await inner()).depth]).toEqual([2, 2, 1]);
    await clickCell(page, await inner(), 0, 0);
    await toolBtn(page, '줄 넣기').click();
    await expect.poll(async () => (await inner()).rows).toBe(3);
    // 안쪽 표 줄 넣기는 바깥 표 격자를 바꾸지 않는다.
    expect((await outer()).cells.map((c) => [c.row, c.col, c.rowSpan, c.colSpan])).toEqual(
      bodyTable(before, 2).cells.map((c) => [c.row, c.col, c.rowSpan, c.colSpan]),
    );
    await clickCell(page, await inner(), 0, 0);
    await toolBtn(page, '칸 넣기').click();
    await expect.poll(async () => (await inner()).cols).toBe(3);
    // 안쪽 표는 바깥 칸 자리 안에 머문다.
    expect((await inner()).w).toBeLessThanOrEqual((await inner()).placeW + 1);
    // 안쪽 표 칸 끌어 고르고 합치기.
    await dragCells(page, await inner(), [0, 0], [1, 1]);
    await expect(live(page)).toHaveText('칸 2줄 2칸 고름');
    await page.keyboard.press('m');
    await expect.poll(async () => cellOf(await inner(), 0, 0).rowSpan).toBe(2);
    // 바깥 표 줄 넣기는 안쪽 표 자리(칸 번호)를 밀어낸다. 화면은 새 목록으로 안쪽 표를 다시 찾는다.
    await page.keyboard.press('Escape');
    await clickCell(page, await outer(), 0, 1);
    await toolBtn(page, '줄 넣기').click();
    await expect.poll(async () => (await outer()).rows).toBe(5);
    expect((await inner()).at.cell[0].cell).not.toBe(innerTable(before).at.cell[0].cell);
    // 되돌리기 넷이면 처음 표들.
    await editBox(page).focus();
    for (let i = 0; i < 4; i++) await page.keyboard.press('Control+z');
    await expect.poll(async () => (await all(request, s)).map(shape)).toEqual(before.map(shape));
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect((await reopenTables(request, s.path)).map(shape)).toEqual(before.map(shape));
  });

  test(`${ext}: 칸을 넣은 답이 늦어도 그사이 끈 칸들이 골라진다`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-late-${ext}`);
    const inner = () => all(request, s).then(innerTable);
    // 핵심부는 이미 고쳤지만 그 답은 풀어 줄 때 화면에 닿는다.
    let openUp: (() => void) | null = null;
    await page.route(/\/cmd\/doc_edit$/, async (route) => {
      const response = await route.fetch();
      await new Promise<void>((go) => (openUp = go));
      await route.fulfill({ response });
    });
    const tables = () => page.waitForResponse(/\/cmd\/doc_tables$/);
    // 답이 놓은 뒤에 오면 옛 표에서 고른 칸이라 푼다.
    for (const when of ['누르고 끄는 사이', '끄는 중']) {
      const cols = (await inner()).cols;
      await clickCell(page, await inner(), 0, 0);
      await toolBtn(page, '칸 넣기').click();
      await expect.poll(async () => (await inner()).cols).toBe(cols + 1);
      await expect.poll(() => openUp !== null).toBe(true);
      const answer = async () => {
        const list = tables();
        openUp!();
        openUp = null;
        await list;
      };
      const t = await inner();
      const [a, b] = [await cellPoint(page, t, 0, 0), await cellPoint(page, t, 1, 1)];
      await page.mouse.move(a.x, a.y);
      await page.mouse.down();
      if (when === '누르고 끄는 사이') await answer();
      await page.mouse.move((a.x + b.x) / 2, (a.y + b.y) / 2, { steps: 4 });
      if (when === '끄는 중') await answer();
      await page.mouse.move(b.x, b.y, { steps: 4 });
      await page.mouse.up();
      await expect(live(page), when).toHaveText('칸 2줄 2칸 고름');
      await page.keyboard.press('Escape');
      await expect(cellSel(page)).toHaveCount(0);
      // 안쪽 표는 좁아 칸을 자꾸 넣지 못한다.
      await page.keyboard.press('Control+z');
      await expect.poll(async () => (await inner()).cols).toBe(cols);
    }
  });

  test(`${ext}: locked table shows lock line and refuses`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables-locked.${ext}`, `tbl-locked-${ext}`);
    const locked = () => all(request, s).then((l) => bodyTable(l, 3));
    const open = () => all(request, s).then((l) => bodyTable(l, 5));
    expect((await locked()).locked).toBe(true);
    expect((await open()).locked).toBe(false);
    // 잠긴 표: 도구는 자물쇠 한 줄뿐, 금 손잡이도 없다.
    await clickCell(page, await locked(), 0, 0);
    await expect(toolBtn(page, LOCKED_LINE)).toBeVisible();
    await expect(toolBtn(page, '줄 넣기')).toHaveCount(0);
    const lt = await locked();
    const lineAt = await pagePoint(page, { x: cellOf(lt, 0, 0).x + cellOf(lt, 0, 0).w, y: cellOf(lt, 0, 0).y + 2 }, lt.page);
    const handleHit = await page.evaluate(
      (p) => document.elementsFromPoint(p.x, p.y).some((e) => e.getAttribute('data-testid') === 'table-line-handle'),
      lineAt,
    );
    expect(handleHit).toBe(false);
    // 막대 명령은 잠김 알림으로 거절되고 표는 그대로.
    const rev = await revision(request, s);
    await barCmd(page, '/줄아래');
    await expect(notice(page)).toHaveText(LOCKED_EDIT);
    expect((await locked()).rows).toBe(2);
    expect(await revision(request, s)).toBe(rev);
    // 열린 표는 고쳐진다.
    await clickCell(page, await open(), 0, 0);
    await toolBtn(page, '줄 넣기').click();
    await expect.poll(async () => (await open()).rows).toBe(3);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect(bodyTable(await reopenTables(request, s.path), 5).rows).toBe(3);
  });

  test(`${ext}: undo/redo chain then save and reopen shows same table`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, `tables.${ext}`, `tbl-chain-${ext}`);
    const main = () => all(request, s).then((l) => bodyTable(l, 2));
    const start = await all(request, s);
    // 줄 넣기(조각) → 새 칸에 글 → 배경(사본) → 글.
    await clickCell(page, await main(), 0, 1);
    await toolBtn(page, '줄 넣기').click();
    await expect.poll(async () => (await main()).rows).toBe(5);
    await page.keyboard.type('Q');
    await expect.poll(() => paperText(page)).toContain('Q');
    await changes(request, s, () => barCmd(page, '/배경 노랑'));
    await expect.poll(() => paintsColor(page, '#fff2cc')).toBe(true);
    // 배경 뒤 커서는 범위 왼쪽 위 칸 첫 자리다(결과 커서 규약). 줄 끝으로 가서 친다.
    await editBox(page).focus();
    await page.keyboard.press('End');
    await page.keyboard.type('R');
    await expect.poll(() => paperText(page)).toContain('QR');
    const done = await all(request, s);
    // 되돌리기 넷 → 처음. 다시 하기 넷 → 다 한 모양. 되돌리기 넷 → 처음.
    for (let i = 0; i < 4; i++) await page.keyboard.press('Control+z');
    await expect.poll(async () => (await all(request, s)).map(shape)).toEqual(start.map(shape));
    await expect.poll(() => paperText(page)).not.toContain('Q');
    expect(await paintsColor(page, '#fff2cc')).toBe(false);
    for (let i = 0; i < 4; i++) await page.keyboard.press('Control+Shift+z');
    await expect.poll(async () => (await all(request, s)).map(shape)).toEqual(done.map(shape));
    await expect.poll(() => paperText(page)).toContain('QR');
    await expect.poll(() => paintsColor(page, '#fff2cc')).toBe(true);
    // 다시 한 모양을 저장해 다시 열면 같은 표.
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    expect((await reopenTables(request, s.path)).map(shape)).toEqual(done.map(shape));
  });
}

// 줄을 넣은 직후(새 줄의 표 정보를 다시 읽는 중) 기다림 없이 연달아 누른 표 글쇠도 빠지지 않고 차례대로 돈다.
test('hwpx: table keys pressed right after a row insert without waiting all land in order', async ({ page, request, theme }) => {
  const s = await setup(page, request, theme, 'tables.hwpx', 'tbl-keys-rush-hwpx');
  const last = () => all(request, s).then((l) => bodyTable(l, 4));
  const t0 = await last();
  await clickCell(page, t0, t0.rows - 1, t0.cols - 1);
  // 마지막 칸 Tab(줄 넣기) → 곧바로 Ctrl+Enter(그 아래 줄) → Tab(새 줄 둘째 칸) → 글.
  await page.keyboard.press('Tab');
  await page.keyboard.press('Control+Enter');
  await page.keyboard.press('Tab');
  await page.keyboard.type('Q');
  await expect.poll(async () => (await last()).rows).toBe(t0.rows + 2);
  await expect.poll(() => paperText(page)).toContain('Q');
  expect(await paperText(page)).not.toContain('\t');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  expect(shape(bodyTable(await reopenTables(request, s.path), 4))).toMatchObject({ rows: t0.rows + 2, cols: t0.cols });
});
