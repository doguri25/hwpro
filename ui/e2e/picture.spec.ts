// 그림 넣기·맞추기(M3c): 끌어다 놓기·붙여 넣기·/그림, 손잡이로 크기, 끌어 옮기기, 배치(글자처럼·둘러싸기·글 위에), 지우기·되돌리기,
// 쪽이 늘고 줄어듦, 잠긴 단위의 그림, 형식이 안 되는 그림 거절, 글쇠만으로 도구 쓰기. hwp·hwpx 둘 다.
// 시험 문서 pictures.*(testkit): 1쪽 맨 아래까지 찬 문서. 문단 1의 본문 그림(80×60, 약 (600,200)), 문단 2의 잠긴 그림(약 (600,400)),
// 문단 3 표 칸 1의 칸 그림. 그림 바이트(PNG·WebP 머리)는 장면이 실행 때 만든다.
// 확인은 화면 모양과 핵심부의 그림 목록(doc_pictures), 저장된 파일을 다시 연 목록으로 한다.
import type { APIRequestContext, Locator, Page } from '@playwright/test';
import {
  clickGlyph,
  docIdByName,
  docPageCount,
  docPictures,
  dropFiles,
  editBox,
  expect,
  glyphBox,
  glyphCount,
  inspectFile,
  notice,
  openForEdit,
  pasteFiles,
  picCenter,
  pagePoint,
  pillState,
  pngBytes,
  reopenPictures,
  test,
  webpBytes,
  workCopy,
  type PicEntry,
  type PicFile,
  SAVED_PILL,
} from './fixtures';

/** 화면을 그림으로 남긴다(`BITGEUL_SHOT_DIR`가 있을 때만). */
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

const LOCKED_TEXT = '잠긴 그림입니다. 고칠 수 없습니다.';
const UNKNOWN_TEXT = '아직 없는 명령입니다: /없는명령';

const png = (w: number, h: number, name = 'a.png'): PicFile => ({ name, mimeType: 'image/png', buffer: pngBytes(w, h) });

const frame = (page: Page) => page.getByTestId('pic-frame');
/** 쪽 `i`의 자리(쪽 그림을 받는 칸). */
const slot = (page: Page, i: number) => page.locator(`.scroller .slot[data-page="${i}"]`);
const handles = (page: Page) => page.locator('.pic-handle');
const tool = (page: Page) => page.getByRole('toolbar', { name: '그림 도구' });
const toolBtn = (page: Page, name: string) => tool(page).getByRole('button', { name });
/** 입력 막대(명령 방식에서는 역할이 combobox로 바뀌므로 이름표로 찾는다). */
const bar = (page: Page) => page.getByLabel('입력 막대');

interface Scene {
  path: string;
  docId: string;
  name: string;
}

async function setup(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', ext: string, scene: string): Promise<Scene> {
  const path = await workCopy(request, `pictures.${ext}`, `${scene}-${ext}`);
  await openForEdit(page, theme, path);
  const name = path.slice(path.lastIndexOf('/') + 1);
  return { path, docId: await docIdByName(request, name), name };
}

const list = (request: APIRequestContext, s: Scene) => docPictures(request, s.docId);
/** 문단 `para`의 본문 그림(처음 문서에 있던 것). */
const bodyPic = (all: PicEntry[], para: number) => {
  const p = all.find((x) => x.at.para === para && x.at.cell.length === 0);
  if (!p) throw new Error(`문단 ${para}에 본문 그림이 없다`);
  return p;
};
const cellPic = (all: PicEntry[]) => {
  const p = all.find((x) => x.at.cell.length > 0);
  if (!p) throw new Error('칸 그림이 없다');
  return p;
};

/** 그림을 눌러 고른다(목록이 아직 안 왔으면 올 때까지 다시 누른다). */
async function selectPic(page: Page, p: PicEntry): Promise<void> {
  const c = await picCenter(page, p);
  await expect(async () => {
    await page.mouse.click(c.x, c.y);
    await expect(frame(page)).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 10_000 });
}

/** 쪽 px 하나가 화면 몇 px인가. */
async function scaleOf(page: Page): Promise<number> {
  const a = await pagePoint(page, { x: 0, y: 0 });
  const b = await pagePoint(page, { x: 100, y: 0 });
  return (b.x - a.x) / 100;
}

async function center(l: Locator): Promise<{ x: number; y: number }> {
  const b = await l.boundingBox();
  if (!b) throw new Error('보이지 않는 요소');
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
}

async function dragBy(page: Page, from: { x: number; y: number }, dx: number, dy: number): Promise<void> {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + dx / 2, from.y + dy / 2, { steps: 4 });
  await page.mouse.move(from.x + dx, from.y + dy, { steps: 4 });
  await page.mouse.up();
}

/** 저장이 끝나고(저장됨) 저장된 파일을 다시 열었을 때의 그림 수·쪽 수. */
async function savedState(page: Page, request: APIRequestContext, s: Scene): Promise<{ pictures: PicEntry[]; pageCount: number }> {
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  return reopenPictures(request, s.path);
}

/** 첫 문단 글자 '첫'의 가운데에 그림을 끌어다 놓고, 새로 생긴 그림(글자처럼 놓인 것)을 돌려준다. */
async function dropNew(page: Page, request: APIRequestContext, s: Scene, file: PicFile): Promise<PicEntry> {
  const before = (await list(request, s)).length;
  const g = await glyphBox(page, '첫');
  await dropFiles(page, [file], { x: g.x + g.w / 2, y: g.y + g.h / 2 });
  await expect.poll(async () => (await list(request, s)).length).toBe(before + 1);
  const made = (await list(request, s)).find((p) => p.placement === 'inline');
  if (!made) throw new Error('글자처럼 놓인 새 그림이 없다');
  return made;
}

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: drop png on paper inserts inline at drop point and selects it`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-drop');
    expect(await list(request, s)).toHaveLength(3);
    const made = await dropNew(page, request, s, png(120, 90));
    // 놓은 점의 글 자리(첫 문단)에 글자처럼 놓인다.
    expect(made.anchor.para).toBe(0);
    expect(made.anchor.cell).toEqual([]);
    expect(made.width / made.height).toBeCloseTo(120 / 90, 1);
    // 새 그림이 골라져 테와 손잡이 여덟이 보인다.
    await expect(frame(page)).toBeVisible();
    await expect(frame(page)).toHaveAttribute('data-placement', 'inline');
    await expect(handles(page)).toHaveCount(8);
    // 저장되고, 다시 열면 그림이 하나 늘어 있다.
    const saved = await savedState(page, request, s);
    expect(saved.pictures).toHaveLength(4);
  });

  test(`${ext}: paste picture from clipboard`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-paste');
    await clickGlyph(page, '첫');
    await expect(editBox(page)).toBeFocused();
    await pasteFiles(page, [png(100, 100, 'clip.png')]);
    await expect.poll(async () => (await list(request, s)).length).toBe(4);
    const made = (await list(request, s)).find((p) => p.placement === 'inline');
    expect(made?.anchor.para).toBe(0);
    await expect(frame(page)).toBeVisible();
    await expect(handles(page)).toHaveCount(8);
    expect((await savedState(page, request, s)).pictures).toHaveLength(4);
  });

  test(`${ext}: /그림 opens file chooser`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-slash');
    // 모르는 명령은 알리고 막대를 그대로 둔다.
    await bar(page).fill('/없는명령');
    await bar(page).press('Enter');
    await expect(notice(page)).toHaveText(UNKNOWN_TEXT);
    // /그림은 파일 선택 창을 연다(브라우저는 숨긴 파일 칸).
    await bar(page).fill('/그림');
    const chooser = page.waitForEvent('filechooser');
    await bar(page).press('Enter');
    const fc = await chooser;
    expect(fc.isMultiple()).toBe(true);
    const f = png(60, 40, 'picked.png');
    await fc.setFiles({ name: f.name, mimeType: f.mimeType, buffer: f.buffer });
    await expect.poll(async () => (await list(request, s)).length).toBe(4);
    await expect(frame(page)).toBeVisible();
    expect((await savedState(page, request, s)).pictures).toHaveLength(4);
  });

  test(`${ext}: corner handle resizes keeping ratio, 원래 크기 restores`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-resize');
    const made = await dropNew(page, request, s, png(120, 90));
    await expect(handles(page)).toHaveCount(8);
    const k = await scaleOf(page);
    await dragBy(page, await center(page.locator('.pic-handle[data-handle="se"]')), 60, 20);
    // 많이 끈 가로를 따르고 비율은 그대로.
    await expect
      .poll(async () => {
        const p = (await list(request, s)).find((x) => x.placement === 'inline')!;
        return Math.round(p.width);
      })
      .toBeGreaterThan(Math.round(made.width + 40 / k));
    const grown = (await list(request, s)).find((x) => x.placement === 'inline')!;
    expect(grown.width / grown.height).toBeCloseTo(made.width / made.height, 1);
    expect(grown.width).toBeCloseTo(made.width + 60 / k, 0);
    // 원래 크기로.
    await toolBtn(page, '원래 크기').click();
    await expect
      .poll(async () => {
        const p = (await list(request, s)).find((x) => x.placement === 'inline')!;
        return [Math.round(p.width), Math.round(p.height)];
      })
      .toEqual([120, 90]);
    expect((await savedState(page, request, s)).pictures).toHaveLength(4);
  });

  test(`${ext}: 손잡이를 종이 밖까지 끌어도 그림은 쪽 끝에서 멈춘다`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-edge');
    const was = bodyPic(await list(request, s), 1);
    await selectPic(page, was);
    const right = (await pagePoint(page, { x: 794, y: 0 })).x;
    const at = await center(page.locator('.pic-handle[data-handle="se"]'));
    await dragBy(page, at, right - at.x + 80, 120);
    await expect.poll(async () => Math.round((await list(request, s)).find((x) => x.at.para === 1 && x.at.cell.length === 0)!.width)).toBeGreaterThan(Math.round(was.width));
    const now = bodyPic(await list(request, s), 1);
    expect(now.x + now.width).toBeLessThanOrEqual(795);
    expect(now.x + now.width).toBeGreaterThan(780);
    expect(now.width / now.height).toBeCloseTo(was.width / was.height, 1);
    await shot(page, `picture-edge-${ext}-${theme}`);
  });

  test(`${ext}: 칸 안의 그림은 왼쪽이나 위의 손잡이로 키워도 끄는 동안 보인 그대로 된다`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-cell-edge');
    const now = async () => cellPic(await list(request, s));
    const k = await scaleOf(page);
    for (const [handle, dx, dy] of [['w', -60, 0], ['nw', -30, -20], ['w', 40, 0], ['w', -20, 0], ['w', -900, 0]] as const) {
      const was = await now();
      await selectPic(page, was);
      const from = await center(page.locator(`.pic-handle[data-handle="${handle}"]`));
      await page.mouse.move(from.x, from.y);
      await page.mouse.down();
      await page.mouse.move(from.x + (dx * k) / 2, from.y + (dy * k) / 2, { steps: 4 });
      await page.mouse.move(from.x + dx * k, from.y + dy * k, { steps: 4 });
      const shown = (await frame(page).boundingBox())!;
      const paper = (await pagePoint(page, { x: 0, y: 0 })).x;
      await page.mouse.up();
      const what = `${handle} ${dx},${dy}`;
      await expect.poll(async () => Math.round((await now()).width), { message: what }).not.toBe(Math.round(was.width));
      const done = await now();
      expect(Math.abs(done.x - (shown.x - paper) / k), `${what} 왼쪽 끝`).toBeLessThan(3);
      expect(Math.abs(done.x + done.width - (shown.x + shown.width - paper) / k), `${what} 오른쪽 끝`).toBeLessThan(3);
      expect(done.x + done.width).toBeLessThanOrEqual(795);
      await shot(page, `picture-cell-${ext}-${handle}${dx}`);
      await page.keyboard.press('Escape');
    }
  });

  test(`${ext}: 자르고 돌린 그림은 저장한 뒤에도 그대로다`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-shape');
    const was = bodyPic(await list(request, s), 1);
    const now = async () => bodyPic(await list(request, s), 1);
    await selectPic(page, was);
    await toolBtn(page, '자르기').click();
    await expect(frame(page)).toHaveAttribute('data-cropping', 'true');
    const k = await scaleOf(page);
    // 80×60px 그림의 왼쪽 20px과 아래 30px을 자른다. 남은 부분은 있던 자리에 있다.
    await dragBy(page, await center(page.locator('.pic-handle[data-handle="w"]')), 20 * k, 0);
    await expect.poll(async () => Math.round((await now()).width)).toBe(60);
    await dragBy(page, await center(page.locator('.pic-handle[data-handle="s"]')), 0, -30 * k);
    await expect.poll(async () => Math.round((await now()).height)).toBe(30);
    const cut = await now();
    expect([Math.round(cut.x - was.x), Math.round(cut.y - was.y)]).toEqual([20, 0]);
    expect(Math.abs(cut.shape!.crop!.left - 2_500) + Math.abs(cut.shape!.crop!.bottom - 5_000)).toBeLessThan(300);
    await shot(page, `picture-crop-${ext}-${theme}`);
    await page.keyboard.press('Escape');
    await expect(frame(page)).not.toHaveAttribute('data-cropping', 'true');
    // 오른쪽으로 90도: 가운데는 그대로고 가로와 세로가 바뀐다.
    await toolBtn(page, '돌리기·뒤집기').click();
    await toolBtn(page, '오른쪽으로 90도').click();
    await expect.poll(async () => (await now()).shape!.angle).toBe(90);
    const turned = await now();
    expect([Math.round(turned.width), Math.round(turned.height)]).toEqual([30, 60]);
    expect(Math.abs(turned.x + turned.width / 2 - cut.x - cut.width / 2)).toBeLessThan(1);
    await shot(page, `picture-turn-${ext}-${theme}`);
    // 눕힌 그림을 좌우로 뒤집으면 제 위아래가 바뀐다. 자리와 크기는 그대로다.
    await toolBtn(page, '좌우로 뒤집기').click();
    await expect.poll(async () => (await now()).shape!.flip).toEqual({ horz: false, vert: true });
    expect(Math.abs((await now()).x - turned.x) + Math.abs((await now()).width - turned.width)).toBeLessThan(1);
    // 막대로 기울인다. 그림이 골라져 있어 명령 목록에도 나온다.
    await bar(page).fill('/그림 돌리기 -15');
    await bar(page).press('Enter');
    await expect.poll(async () => (await now()).shape!.angle).toBe(345);
    const last = await now();
    const saved = bodyPic((await savedState(page, request, s)).pictures, 1);
    expect(saved.shape).toEqual(last.shape);
    expect([saved.width, saved.height].map(Math.round)).toEqual([last.width, last.height].map(Math.round));
  });

  test(`${ext}: drag moves a floating picture`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-move');
    const before = bodyPic(await list(request, s), 1);
    await selectPic(page, before);
    const k = await scaleOf(page);
    await dragBy(page, await center(frame(page)), -80, 60);
    await expect
      .poll(async () => Math.round(bodyPic(await list(request, s), 1).x))
      .toBeLessThan(Math.round(before.x - 60 / k));
    const after = bodyPic(await list(request, s), 1);
    expect(after.x).toBeCloseTo(before.x - 80 / k, 0);
    expect(after.y).toBeCloseTo(before.y + 60 / k, 0);
    expect(after.width).toBeCloseTo(before.width, 1);
    expect(after.height).toBeCloseTo(before.height, 1);
    expect((await savedState(page, request, s)).pictures).toHaveLength(3);
  });

  test(`${ext}: placement tool switches 글자처럼·둘러싸기·글 위에`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-place');
    const made = await dropNew(page, request, s, png(120, 90));
    await expect(tool(page)).toBeVisible();
    await expect(toolBtn(page, '글자처럼')).toHaveAttribute('aria-pressed', 'true');
    const placed = async () => (await list(request, s)).find((p) => p.anchor.para === made.anchor.para && p.at.cell.length === 0 && p.width === made.width)!.placement;
    await toolBtn(page, '글 위에').click();
    await expect.poll(placed).toBe('front');
    await expect(frame(page)).toHaveAttribute('data-placement', 'front');
    await expect(toolBtn(page, '글 위에')).toHaveAttribute('aria-pressed', 'true');
    await toolBtn(page, '둘러싸기').click();
    await expect.poll(placed).toBe('wrap');
    await expect(frame(page)).toHaveAttribute('data-placement', 'wrap');
    await toolBtn(page, '글자처럼').click();
    await expect.poll(placed).toBe('inline');
    await expect(frame(page)).toHaveAttribute('data-placement', 'inline');
    expect((await savedState(page, request, s)).pictures).toHaveLength(4);
  });

  // 지운 뒤 자동 저장도 통과해야 한다: hwpx에서 방금 넣은 그림을 지우면 자동 저장이 `VERIFY_FAILED`(쪽 수 preserved 2, r1 1)로
  // 거절되던 결함(M3c)은 고쳤다 — rhwp 그림 지우기가 뒤 문단의 줄 세로 자리를 되밀지 않던 것을 엔진이 민다
  // (핵심부 시험 `picture_edit::insert_then_delete_new_picture_saves_like_original`).
  test(`${ext}: delete removes a new picture and undo brings it back`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-delete');
    const made = await dropNew(page, request, s, png(120, 90));
    await expect(frame(page)).toBeVisible();
    await page.keyboard.press('Delete');
    await expect.poll(async () => (await list(request, s)).length).toBe(3);
    await expect(frame(page)).toHaveCount(0);
    // 지운 문서(받은 파일과 같은 내용)도 자동 저장이 통과한다(알약이 "문제"에 머물지 않는다).
    // 다시 열어 보기는 장면 끝에서 한다(`savedState`가 문서를 다시 열면 이 장면의 문서가 닫힌다).
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    await editBox(page).focus();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await list(request, s)).length).toBe(4);
    const back = (await list(request, s)).find((p) => p.placement === 'inline')!;
    expect(back.anchor.para).toBe(made.anchor.para);
    expect(back.width).toBeCloseTo(made.width, 1);
    // 지웠다 되돌린 문서도 저장돼 다시 열린다.
    expect((await savedState(page, request, s)).pictures).toHaveLength(4);
  });

  // hwp에서 rhwp는 그림을 지우면 뒤 그림의 번호를 한 칸씩 당긴다. 뒤 번호를 쓰는 그림이 잠긴 문단에 있어도(문단 2) 저장은 받은 번호를 지키므로
  // 지울 수 있고, 다시 연 저장본에 남은 그림들이 제자리에 있다(그림의 바이트는 핵심부 시험 `deleted_picture`가 본다).
  test(`${ext}: deleting an older picture works while a later one is locked`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-delete-old');
    const locked = bodyPic(await list(request, s), 2);
    expect(locked.locked).toBe(true);
    await selectPic(page, bodyPic(await list(request, s), 1));
    await page.keyboard.press('Delete');
    await expect.poll(async () => (await list(request, s)).length).toBe(2);
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await list(request, s)).length).toBe(3);
    await page.keyboard.press('Control+Shift+z');
    await expect.poll(async () => (await list(request, s)).length).toBe(2);
    const left = await list(request, s);
    const saved = (await savedState(page, request, s)).pictures;
    const look = (v: PicEntry[]) => v.map((p) => [p.anchor.para, p.at.cell.length, Math.round(p.x), Math.round(p.y), Math.round(p.width), Math.round(p.height)]);
    expect(look(saved)).toEqual(look(left));
    expect(saved.some((p) => p.anchor.para === 2 && p.width === locked.width)).toBe(true);
  });

  test(`${ext}: cell picture is selectable and the tool deletes it`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-cell');
    const cell = cellPic(await list(request, s));
    await selectPic(page, cell);
    await expect(handles(page)).toHaveCount(8);
    await toolBtn(page, '지우기').click();
    await expect.poll(async () => (await list(request, s)).length).toBe(2);
    expect((await list(request, s)).some((p) => p.at.cell.length > 0)).toBe(false);
    // 지운 뒤 초점은 편집면으로 돌아와 되돌리기가 바로 된다.
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await list(request, s)).length).toBe(3);
    expect(cellPic(await list(request, s)).at.cell).toEqual(cell.at.cell);
    expect((await savedState(page, request, s)).pictures).toHaveLength(3);
  });

  test(`${ext}: page grows and shrinks with undo`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-pages');
    expect(await docPageCount(request, s.docId)).toBe(1);
    // 마지막 줄("채움 n")의 글자 '채'에 키 큰 그림을 놓는다. 쪽이 가득 찬 문서라 쪽이 는다.
    const n = await glyphCount(page, '채');
    const g = await glyphBox(page, '채', { nth: n - 1 });
    await dropFiles(page, [png(100, 300, 'tall.png')], { x: g.x + g.w / 2, y: g.y + g.h / 2 });
    await expect.poll(async () => docPageCount(request, s.docId)).toBe(2);
    // 화면도 새 쪽을 받는다(쪽 자리 둘).
    await expect(slot(page, 1)).toHaveCount(1);
    await editBox(page).focus();
    await page.keyboard.press('Control+z');
    await expect.poll(async () => docPageCount(request, s.docId)).toBe(1);
    await expect(slot(page, 1)).toHaveCount(0);
    expect(await list(request, s)).toHaveLength(3);
  });

  test(`${ext}: locked picture shows lock, no handles, notice`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-locked');
    const locked = bodyPic(await list(request, s), 2);
    expect(locked.locked).toBe(true);
    await selectPic(page, locked);
    await expect(frame(page)).toHaveAttribute('data-locked', 'true');
    await expect(frame(page).getByRole('img', { name: LOCKED_TEXT })).toBeAttached();
    await expect(handles(page)).toHaveCount(0);
    await expect(tool(page)).toHaveCount(0);
    await expect(notice(page)).toHaveText(LOCKED_TEXT);
    await expect(notice(page)).toHaveClass(/\bon\b/);
    // 지우기 글쇠도 아무 일을 하지 않는다.
    await page.keyboard.press('Delete');
    await page.waitForTimeout(300);
    expect(await list(request, s)).toHaveLength(3);
    expect(bodyPic(await list(request, s), 2).locked).toBe(true);
  });

  test(`${ext}: unopenable webp is refused with notice and document unchanged`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-webp');
    const before = await inspectFile(request, s.path);
    const g = await glyphBox(page, '첫');
    await dropFiles(page, [{ name: 'a.webp', mimeType: 'image/webp', buffer: webpBytes() }], { x: g.x + g.w / 2, y: g.y + g.h / 2 });
    await expect(notice(page)).toHaveText('이 컴퓨터에서 열 수 없는 형식입니다. PNG나 JPG로 바꿔 주세요.');
    await expect(notice(page)).toHaveClass(/\bon\b/);
    expect(await list(request, s)).toHaveLength(3);
    await expect(frame(page)).toHaveCount(0);
    await page.waitForTimeout(500);
    await expect(pillState(page)).not.toHaveText('고치는 중');
    expect((await inspectFile(request, s.path)).sha256).toBe(before.sha256);
  });

  test(`${ext}: keyboard only — Tab to tool, arrows, Enter, Esc`, async ({ page, request, theme }) => {
    const s = await setup(page, request, theme, ext, 'pic-keys');
    const body = bodyPic(await list(request, s), 1);
    await selectPic(page, body);
    await expect(page.getByTestId('picture-live')).toContainText('그림을 골랐습니다');
    await expect(editBox(page)).toBeFocused();
    // Tab: 도구의 첫 항목으로. 화살표로 옮기고 Enter로 고른다.
    await page.keyboard.press('Tab');
    await expect(toolBtn(page, '글자처럼')).toBeFocused();
    await page.keyboard.press('ArrowRight');
    await expect(toolBtn(page, '둘러싸기')).toBeFocused();
    await page.keyboard.press('ArrowRight');
    await expect(toolBtn(page, '글 위에')).toBeFocused();
    await page.keyboard.press('Enter');
    await expect.poll(async () => bodyPic(await list(request, s), 1).placement).toBe('front');
    // Home·End는 처음·끝 항목.
    await page.keyboard.press('End');
    await expect(toolBtn(page, '지우기')).toBeFocused();
    await page.keyboard.press('Home');
    await expect(toolBtn(page, '글자처럼')).toBeFocused();
    // Esc: 도구에서 나와 편집면으로(그림은 그대로 골라져 있다). 한 번 더 Esc: 고르기를 푼다.
    await page.keyboard.press('Escape');
    await expect(editBox(page)).toBeFocused();
    await expect(frame(page)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(frame(page)).toHaveCount(0);
    expect(await list(request, s)).toHaveLength(3);
  });
}

// 글쇠로 크기를 바꾸거나 옮기는 길은 아직 없다(M3c 범위 밖: 계획 "넣지 않는 것"의 화살표 글쇠로 옮기기). 생기면 이 장면을 채운다.
test.fixme('arrow keys resize or move the selected picture — not implemented yet', async () => {});
