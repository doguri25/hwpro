// 편집: 누르고 치기, 나누기·합치기, 선택 바꾸기, 끌어 선택, 복사·붙여넣기, 되돌리기, 이동 글쇠, 빠르게 치기,
// 낱말 글쇠, 표 칸, 전에는 잠겼던 표 칸, 머리말, 한글 상태 단축키, 표를 지키는 지우기, 고침 거절 알림, 잠긴 부분 알림.
// 장면마다 시험 문서의 사본(work/…)을 열고, 저장된 파일을 다시 열어(dev_inspect_file) 문단 글로 확인한다.
// 모두 선택(Ctrl+A)과 끌어 선택 중 자동 스크롤은 M2에 없다(장면 없음).
import type { APIRequestContext, Page } from '@playwright/test';
import { WEB_URL } from './env';
import {
  cdpKey,
  clickGlyph,
  cmd,
  editBox,
  expect,
  glyphBox,
  inspectFile,
  notice,
  openDocs,
  openForEdit,
  pageGlyph,
  paperCells,
  paperSvg,
  paperText,
  pillState,
  settled,
  slowEdits,
  test,
  workCopy,
  SAVED_PILL,
} from './fixtures';

/** four-pages.hwp: 쪽마다 10문단 "빛글 시험 {쪽}-{줄}". */
const P = (page: number, line: number) => `빛글 시험 ${page}-${line}`;

/** 저장된 파일의 문단 글이 기대와 같아질 때까지(자동 저장을 기다린다). */
async function fileParas(request: APIRequestContext, path: string): Promise<string[]> {
  return (await inspectFile(request, path)).paragraphs;
}

async function expectPara(request: APIRequestContext, path: string, index: number, want: string): Promise<void> {
  await expect.poll(async () => (await fileParas(request, path))[index], { message: `문단 ${index}` }).toBe(want);
}

/** 편집할 사본을 열고 첫 문단 "빛글 시험" 뒤(글자 5)를 누른다. */
async function openFour(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', scene: string): Promise<string> {
  const path = await workCopy(request, 'four-pages.hwp', scene);
  await openForEdit(page, theme, path);
  return path;
}

test('click and type abc goes into the paragraph and the saved file', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'type');
  await clickGlyph(page, '험');
  await page.keyboard.type('abc');
  await expect.poll(() => paperText(page)).toContain('시험abc1-1');
  await expectPara(request, path, 0, '빛글 시험abc 1-1');
  await expect(pillState(page)).toHaveText(SAVED_PILL);
});

test('enter splits, backspace joins, delete joins the next paragraph', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'split');
  await clickGlyph(page, '험');
  await page.keyboard.press('Enter');
  await expectPara(request, path, 0, '빛글 시험');
  expect((await fileParas(request, path))[1]).toBe(' 1-1');
  await page.keyboard.press('Backspace');
  await expectPara(request, path, 0, P(1, 1));
  expect((await fileParas(request, path))[1]).toBe(P(1, 2));
  await page.keyboard.press('End');
  await page.keyboard.press('Delete');
  await expectPara(request, path, 0, P(1, 1) + P(1, 2));
  expect((await fileParas(request, path))[1]).toBe(P(1, 3));
});

test('shift+right three times then X replaces the selection', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'shift');
  await clickGlyph(page, '빛', { side: 'before' });
  for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.keyboard.type('X');
  await expectPara(request, path, 0, 'X시험 1-1');
});

test('drag selects and typing replaces it', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'drag');
  // 글자 네모는 매번 지금 붙어 있는 쪽 그림에서 읽는다(glyphBox: 옛 svg가 떨어졌어도 다시 찾는다).
  const box = async (ch: string) => {
    const r = await glyphBox(page, ch);
    return { x: r.x, y: r.y + r.h / 2, w: r.w };
  };
  const a = await box('빛');
  const b = await box('험');
  await page.mouse.move(a.x + 1, a.y);
  await page.mouse.down();
  await page.mouse.move((a.x + b.x) / 2, a.y, { steps: 3 });
  await page.mouse.move(b.x + b.w - 1, b.y, { steps: 3 });
  await page.mouse.up();
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.keyboard.type('Y');
  await expectPara(request, path, 0, 'Y 1-1');
});

test('ctrl+c then ctrl+v elsewhere pastes the copied text', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'copy');
  await clickGlyph(page, '빛', { side: 'before' });
  // 선택 넓히기가 아직 줄에 있거나 날고 있으면 화면은 줄이 빈 뒤의 선택 글을 비동기 길(navigator.clipboard)로 쓰므로
  // 그 권한을 준다. 기다리지 않고 곧바로 복사한다(옛 선택 '빛'이 나가면 안 된다).
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Control+c');
  await clickGlyph(page, '험', { nth: 1 });
  await page.keyboard.press('Control+v');
  await expectPara(request, path, 1, '빛글 시험빛글 1-2');
  expect((await fileParas(request, path))[0]).toBe(P(1, 1));
});

test('switching tabs right after fast typing keeps all 40 characters in the first document', async ({ page, request, theme }) => {
  const a = await workCopy(request, 'four-pages.hwp', 'fastswitch');
  const b = await workCopy(request, 'edit-long.hwp', 'fastswitch');
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(page.getByRole('tab')).toHaveCount(2);
  const nameA = a.slice(a.lastIndexOf('/') + 1);
  const nameB = b.slice(b.lastIndexOf('/') + 1);
  await page.getByRole('tab', { name: nameA }).click();
  await expect(page.getByRole('tab', { name: nameA })).toHaveAttribute('aria-selected', 'true');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await expect(editBox(page)).toBeAttached();
  const text = 'abcdefghijklmnopqrstuvwxyz0123456789ABCD';
  await clickGlyph(page, '빛', { side: 'before' });
  await expect(editBox(page)).toBeFocused();
  // 고침 요청을 늦춰 탭을 바꿀 때 글이 아직 줄에 남아 있게 한다.
  await slowEdits(page, 150);
  await page.keyboard.type(text, { delay: 0 });
  await page.getByRole('tab', { name: nameB }).click();
  await expectPara(request, a, 0, text + P(1, 1));
});

test('pasting two lines adds one paragraph', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'paste2');
  const before = (await fileParas(request, path)).length;
  await clickGlyph(page, '험');
  await editBox(page).evaluate((ta) => {
    const dt = new DataTransfer();
    dt.setData('text/plain', '첫줄\n둘째줄');
    ta.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await expectPara(request, path, 0, '빛글 시험첫줄');
  const after = await fileParas(request, path);
  expect(after[1]).toBe('둘째줄 1-1');
  expect(after.length).toBe(before + 1);
});

test('ctrl+z undoes and ctrl+shift+z redoes', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'undo');
  await clickGlyph(page, '험');
  await page.keyboard.type('ab');
  await expectPara(request, path, 0, '빛글 시험ab 1-1');
  await page.keyboard.press('Control+z');
  await expectPara(request, path, 0, P(1, 1));
  await page.keyboard.press('Control+Shift+z');
  await expectPara(request, path, 0, '빛글 시험ab 1-1');
});

test('home, end and ctrl+end move the caret', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'home');
  await clickGlyph(page, '험');
  await page.keyboard.press('Home');
  await page.keyboard.type('H');
  await page.keyboard.press('End');
  await page.keyboard.type('E');
  await expectPara(request, path, 0, `H${P(1, 1)}E`);
  await page.keyboard.press('Control+End');
  await page.keyboard.type('Z');
  await expectPara(request, path, 39, `${P(4, 10)}Z`);
});

test('fast typing keeps all 40 characters in order', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'fast');
  const text = 'abcdefghijklmnopqrstuvwxyz0123456789ABCD';
  expect(text).toHaveLength(40);
  await clickGlyph(page, '빛', { side: 'before' });
  await page.keyboard.type(text, { delay: 0 });
  await expectPara(request, path, 0, text + P(1, 1));
  await settled(page);
});

test('click in a table cell and type', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-table.hwp', 'cell');
  await openForEdit(page, theme, path);
  await clickGlyph(page, '2');
  await page.keyboard.type('가');
  await expect.poll(async () => (await fileParas(request, path)).includes('칸2가'), { message: '칸 글' }).toBe(true);
  const paras = await fileParas(request, path);
  expect(paras[0]).toBe('표 앞 문단');
  expect(paras).toContain('칸1');
});

test('우분투의 낱말 글쇠: Ctrl+화살표로 옮기고 넓히고, Ctrl+Backspace·Delete로 지우고, 한 번에 되돌린다. 조합 글도 함께 지운다', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'word');
  await clickGlyph(page, '험');
  await page.keyboard.press('Control+ArrowLeft');
  await page.keyboard.type('Q');
  await expectPara(request, path, 0, '빛글 Q시험 1-1');
  // 조합 중에 온 글쇠: 조합 글을 넣은 뒤 그 낱말("Q한")을 지운다.
  const cdp = await page.context().newCDPSession(page);
  for (const text of ['ㅎ', '하', '한']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await page.keyboard.press('Control+Backspace');
  await expectPara(request, path, 0, P(1, 1));
  await page.keyboard.press('Control+Delete');
  await expectPara(request, path, 0, '빛글 1-1');
  // 고른 글이 있으면 그것만 지운다.
  await page.keyboard.press('Control+ArrowRight');
  await page.keyboard.press('Control+Shift+ArrowRight');
  await page.keyboard.press('Control+Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.keyboard.press('Control+Backspace');
  await expectPara(request, path, 0, '빛글 1');
  // 문단 끝에서는 다음 문단과 합친다.
  await page.keyboard.press('Control+Delete');
  await expectPara(request, path, 0, `빛글 1${P(1, 2)}`);
  for (const want of ['빛글 1', '빛글 1-1', P(1, 1)]) {
    await page.keyboard.press('Control+z');
    await expectPara(request, path, 0, want);
  }

  // 표 칸: 칸 밖으로 나가지 않는다.
  const cell = await workCopy(request, 'edit-table.hwp', 'word-cell');
  await openForEdit(page, theme, cell);
  await clickGlyph(page, '2');
  await page.keyboard.press('Control+Backspace');
  await expect.poll(async () => (await fileParas(request, cell)).includes('칸2'), { message: '칸 글' }).toBe(false);
  await page.keyboard.press('Control+Backspace');
  await page.keyboard.press('Control+ArrowLeft');
  await page.keyboard.type('새');
  await expect.poll(async () => (await fileParas(request, cell)).includes('새'), { message: '칸 글' }).toBe(true);
  expect(await fileParas(request, cell)).toContain('칸1');
  expect(await paperCells(page)).toBeGreaterThanOrEqual(4);
});

test('clicking the header gives no caret there and typing does not go into it', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-header.hwp', 'header');
  await openForEdit(page, theme, path);
  const head = await glyphBox(page, '머').then((r) => ({ top: r.y, bottom: r.y + r.h }));
  await clickGlyph(page, '머');
  await page.keyboard.type('Q');
  await expectPara(request, path, 0, 'Q본문 첫 문단');
  // 커서는 머리말 줄에 있지 않다.
  const caret = await page.locator('.overlay .caret').boundingBox();
  if (caret) expect(caret.y >= head.bottom || caret.y + caret.height <= head.top).toBe(true);
  // 종이에 그려진 Q는 본문 줄(머리말 줄 아래)에 있다.
  const qTop = () => glyphBox(page, 'Q').then((r) => r.y, () => null);
  await expect.poll(qTop).not.toBeNull();
  await expect.poll(async () => (await qTop()) ?? -1).toBeGreaterThanOrEqual(head.bottom);
  expect(await paperText(page)).toContain('머리말글');
});

test('hangul-state shortcuts: ctrl+ㅋ undoes, ctrl+ㅈ closes', async ({ page, request, theme }) => {
  const path = await openFour(page, request, theme, 'hangulkeys');
  await clickGlyph(page, '험');
  await page.keyboard.type('ab');
  await expectPara(request, path, 0, '빛글 시험ab 1-1');
  // 한글 입력 상태의 Ctrl+Z: key는 자모, code는 KeyZ, keyCode 229.
  await cdpKey(page, { key: 'ㅋ', code: 'KeyZ', modifiers: 2 });
  await expectPara(request, path, 0, P(1, 1));
  await cdpKey(page, { key: 'ㅈ', code: 'KeyW', modifiers: 2 });
  await expect(page.getByRole('tab')).toHaveCount(0);
  // 알약은 먼저 치워지고 핵심부의 닫기 답은 뒤에 온다.
  await expect.poll(() => cmd<unknown[]>(request, 'doc_list')).toEqual([]);
});

// ---- 표를 지키는 지우기(edit-objects.hwp: testkit object_fixture(Table)) ----
// 문단 0 "첫 문단", 1 "가나다라"+표(끝), 2 표+"마바사아", 3 "자차"+표+"카타", 4 표만, 5 "파하". 표 넷, 칸 넷.

async function openObjects(page: Page, request: APIRequestContext, theme: 'aurora' | 'holo', scene: string) {
  const path = await workCopy(request, 'edit-objects.hwp', scene);
  await openForEdit(page, theme, path);
  expect(await paperCells(page)).toBe(4);
  const paras = await fileParas(request, path);
  return { path, count: paras.length };
}

test('delete at the end of the paragraph before a table keeps the table', async ({ page, request, theme }) => {
  const { path, count } = await openObjects(page, request, theme, 'objdel');
  await clickGlyph(page, '타');
  await page.keyboard.press('Delete');
  await expect.poll(async () => (await fileParas(request, path)).length, { message: '문단 수' }).toBe(count - 1);
  await expect.poll(() => paperCells(page)).toBe(4);
  expect((await inspectFile(request, path)).paragraphs).toContain('자차카타');
});

test('backspace at the start of the paragraph after a table keeps the table', async ({ page, request, theme }) => {
  const { path, count } = await openObjects(page, request, theme, 'objback');
  await clickGlyph(page, '파', { side: 'before' });
  await page.keyboard.press('Backspace');
  await expect.poll(async () => (await fileParas(request, path)).length, { message: '문단 수' }).toBe(count - 1);
  await expect.poll(() => paperCells(page)).toBe(4);
  expect((await inspectFile(request, path)).paragraphs).toContain('파하');
});

test('Shift+위아래로 넓힌 선택은 표를 통째로 지나 문서 끝까지 가고, 그 글이 복사된다', async ({ page, context, request, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  await openObjects(page, request, theme, 'objwiden');
  const copied = async () => {
    await page.keyboard.press('Control+c');
    return (await page.evaluate(() => navigator.clipboard.readText())).replaceAll('\r', '');
  };
  // 표가 글과 한 문단에 있기도 하고 홀로 있기도 하다. 줄은 여섯이 넘지 않는다.
  for (const [ch, side, key] of [['첫', 'before', 'Shift+ArrowDown'], ['하', 'after', 'Shift+ArrowUp']] as const) {
    await page.evaluate(() => navigator.clipboard.writeText('-'));
    await clickGlyph(page, ch, { side });
    for (let i = 0; i < 9; i++) await page.keyboard.press(key);
    await expect.poll(copied, { message: key }).toBe('첫 문단\n가나다라\n마바사아\n자차카타\n\n파하');
    await page.keyboard.press('ArrowLeft');
  }
});

test('typing then erasing in the empty paragraph of a table keeps the table', async ({ page, request, theme }) => {
  const { path, count } = await openObjects(page, request, theme, 'objtype');
  await clickGlyph(page, '파', { side: 'before' });
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.type('가');
  await expect.poll(async () => (await fileParas(request, path)).filter((t) => t === '가').length, { message: '넣은 글' }).toBe(1);
  await page.keyboard.press('Backspace');
  await expect.poll(async () => (await fileParas(request, path)).filter((t) => t === '가').length, { message: '지운 글' }).toBe(0);
  await expect.poll(() => paperCells(page)).toBe(4);
  expect((await fileParas(request, path)).length).toBe(count);
});

test('a refused edit shows the notice and the next typing goes in', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-refuse.hwp', 'refuse');
  await openForEdit(page, theme, path);
  const before = await inspectFile(request, path);
  // 문단 1 "가나다라"의 끝(표 앞)에서 문단 3 "자차카타"의 글자 1까지(사이 문단에 각주): EDIT_FAILED. 각주 번호는 앞과 뒤에 한 번씩 멈춘다.
  await clickGlyph(page, '라');
  for (let i = 0; i < 8; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  await page.keyboard.press('Delete');
  await expect(notice(page)).toHaveText('이 고침을 적용하지 못했습니다. 문서는 고치기 전 그대로입니다.');
  await expect(notice(page)).toHaveClass(/\bon\b/);
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
  await page.keyboard.type('Q');
  await expect.poll(async () => (await fileParas(request, path)).includes('자Q차카타'), { message: '이어서 친 글' }).toBe(true);
  expect(await paperCells(page)).toBe(4);
});

test('after a footnote the caret, typed text and Enter land where the letter was clicked', async ({ page, request, theme }) => {
  // 문단 1 "각주가 있는 문단"의 글자 3에 각주. 각주 뒤 글자는 화면 자리와 글 자리가 하나 어긋나기 쉽다.
  const path = await workCopy(request, 'edit-footnote.hwp', 'footnote');
  await openForEdit(page, theme, path);
  const paras = async () => (await fileParas(request, path)).slice(0, 4);
  await clickGlyph(page, '문');
  const letter = await glyphBox(page, '단');
  const caret = page.locator('.overlay .caret');
  await expect
    .poll(async () => Math.abs(((await caret.boundingBox())?.x ?? 0) - letter.x), { message: '커서와 다음 글자의 왼쪽' })
    .toBeLessThan(4);
  await page.keyboard.type('Q');
  await expect.poll(paras, { message: '친 글' }).toEqual(['각주 앞', '각주가 있는 문Q단', '각주 뒤']);
  await page.keyboard.press('Enter');
  await expect.poll(paras, { message: '나눈 문단' }).toEqual(['각주 앞', '각주가 있는 문Q', '단', '각주 뒤']);
  await page.keyboard.press('Backspace');
  await expect.poll(paras, { message: '합친 문단' }).toEqual(['각주 앞', '각주가 있는 문Q단', '각주 뒤']);
});

// ---- 잠긴 부분(edit-locked.*: 1쪽 10문단 가운데 문단 1 "빛글 시험 1-2"만 잠김) ----
const LOCKED = '이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.';

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: typing in a locked paragraph is refused with a notice, other paragraphs still take text`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-locked.${ext}`, `locked-${ext}`);
    await openForEdit(page, theme, path);
    const before = await inspectFile(request, path);
    await clickGlyph(page, '험', { nth: 1 });
    await page.keyboard.type('x');
    await expect(notice(page)).toHaveText(LOCKED);
    await expect(notice(page)).toHaveClass(/\bon\b/);
    await settled(page);
    expect(await paperText(page)).toContain('빛글시험1-2');
    expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
    await expect(pillState(page)).toHaveText(SAVED_PILL);

    await clickGlyph(page, '험');
    await page.keyboard.type('Q');
    await expectPara(request, path, 0, '빛글 시험Q 1-1');
    expect((await fileParas(request, path))[1]).toBe(P(1, 2));
    await expect(pillState(page)).toHaveText(SAVED_PILL);
  });
}

test('a document whose paragraphs are all locked turns view-only at the first edit', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-all-locked.hwpx', 'alllocked');
  await openForEdit(page, theme, path);
  const before = await inspectFile(request, path);
  await clickGlyph(page, '험');
  await page.keyboard.type('x');
  await expect(notice(page)).toHaveText('이 문서는 구조상 원본을 지키며 저장할 수 없어 보기만 됩니다.');
  await expect(pillState(page)).toHaveText('보기만');
  await expect(editBox(page)).toHaveCount(0);
  expect(await paperText(page)).toContain('빛글시험1-1');
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
});

// ---- 전에는 잠겼던 표(edit-inner.*: 문단 1 = 2×2 표, 칸 머리만 rhwp가 다르게 씀, 칸4만 참으로 잠김) ----
for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: a cell in a table that used to be locked takes text and saves`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-inner.${ext}`, `inner-${ext}`);
    await openForEdit(page, theme, path);
    await clickGlyph(page, '2'); // "칸2" 끝
    await page.keyboard.type('가');
    await expect.poll(async () => (await fileParas(request, path)).includes('칸2가'), { message: '칸 글' }).toBe(true);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
    // 저장된 파일을 백엔드가 다시 열어 읽은 문단 글에 고친 글이 남아 있고, 이웃 칸과 표 밖 글은 그대로다.
    const paras = await fileParas(request, path);
    expect(paras[0]).toBe('표 앞 문단');
    expect(paras).toContain('칸1');
    expect(paras).toContain('칸4');
  });

  test(`${ext}: a truly locked cell still shows the locked notice`, async ({ page, request, theme }) => {
    const path = await workCopy(request, `edit-inner.${ext}`, `inner-locked-${ext}`);
    await openForEdit(page, theme, path);
    const before = await inspectFile(request, path);
    await clickGlyph(page, '4'); // "칸4" 끝(이 칸 문단만 참으로 잠김)
    await page.keyboard.type('x');
    await expect(notice(page)).toHaveText(LOCKED);
    await expect(notice(page)).toHaveClass(/\bon\b/);
    await settled(page);
    expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
    await expect(pillState(page)).toHaveText(SAVED_PILL);
  });
}

test('줄을 많이 넣어 쪽이 늘면 쪽 수 표시의 N이 따라 늘고, 되돌리면 다시 준다', async ({ page, request, theme }) => {
  await openFour(page, request, theme, 'pagecount');
  await expect(pageGlyph(page)).toHaveText('1/4');
  await clickGlyph(page, '험');
  for (let i = 0; i < 60; i++) await page.keyboard.press('Enter');
  await expect.poll(async () => Number(((await pageGlyph(page).textContent()) ?? '').split('/')[1])).toBeGreaterThan(4);
  // 되돌리기를 거듭해 처음 쪽 수로 돌아온다.
  await expect
    .poll(
      async () => {
        const t = (await pageGlyph(page).textContent()) ?? '';
        if (t !== '1/4') await page.keyboard.press('Control+z');
        return t;
      },
      { timeout: 30_000, intervals: [100] },
    )
    .toBe('1/4');
});
