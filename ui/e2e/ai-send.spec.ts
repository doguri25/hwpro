// 고르지 않고 말로 고치기: 막대에 적으면 AI로 나갈 문단이 종이에 옅게 칠해지고 막대에 딱지가 뜬다. 처음에는 보내는 내용 카드로 보이고,
// 다음부터는 칠한 것을 본 뒤의 Enter 한 번으로 보낸다. 화면에 보여 주지 않은 글은 나가지 않는다. 개발 서버의 가짜 AI로, 두 테마로 본다.
// `BITGEUL_SHOT_DIR`가 있으면 칠과 카드를 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { cdpKey, clickGlyph, cmd, expect, glyphBox, glyphCount, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';

// 남기는 그림은 두 배로 찍는다.
if (process.env.BITGEUL_SHOT_DIR) test.use({ deviceScaleFactor: 2 });

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const chip = (page: Page) => page.getByTestId('send-chip');
const paint = (page: Page) => page.getByTestId('ai-paint');
const sendCard = (page: Page) => page.getByTestId('send-card');
const part = (page: Page) => page.getByTestId('send-part');
const answer = (page: Page) => page.getByRole('region', { name: 'AI 제안' });
/** 막 뜬 것에 친 Enter는 듣지 않는다. 사람이 읽는 만큼 기다린다. */
const read = (page: Page) => page.waitForTimeout(700);
const TITLE = '제목  독서 행사 안내';
const EVENT = '2. 다음과 같이 독서 행사를 엽니다.';
const WHO = '  나. 대상: 5학년 23명';

/** 나간 부탁의 인자들. */
function sends(page: Page): Record<string, unknown>[] {
  const out: Record<string, unknown>[] = [];
  page.on('request', (r) => void (r.url().endsWith('/cmd/ai_suggest') && out.push(r.postDataJSON() as Record<string, unknown>)));
  return out;
}
/** 가짜 AI가 받은 글 가운데 이 부탁이 든 것. 서버 하나를 여러 장면이 나눠 쓰니 부탁마다 다른 말을 넣는다. */
const got = (request: APIRequestContext, has: string) => cmd<string[]>(request, 'test_ai_sent', { has });
/** 고르지 않고 보낸 적이 있는 컴퓨터. */
const known = (page: Page) => page.addInitScript(() => localStorage.setItem('bitgeul.ai.sendSeen', '1'));
const lines = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).paragraphs;
/** 글쇠 하나하나로 적는다. */
async function say(page: Page, text: string): Promise<void> {
  await bar(page).click();
  await bar(page).fill('');
  await page.keyboard.type(text, { delay: 30 });
}
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (!dir) return;
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${dir}/${name}.png` });
}

test('적으면 보낼 문단이 칠해지고, 처음에는 카드로 보인 뒤 Enter로 보낸다. Ctrl+Z 한 번에 돌아온다', async ({ page, request, theme }) => {
  test.slow(); // 두 번 보내고, 저장된 파일을 두 번 기다린다.
  const path = await workCopy(request, 'letter.hwpx', `send-${theme}`);
  const was = await lines(request, path);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '초');
  const sent = sends(page);
  await say(page, '독서 행사를 더 짧게 고쳐 줘');
  await expect(chip(page)).toHaveText('2문단 보냄');
  await expect(paint(page)).toHaveCount(2);
  await shot(page, `send-paint-${theme}`);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toContainText('고르지 않고 보내는 것은 처음이라');
  await expect(part(page)).toHaveText([TITLE, EVENT], { useInnerText: false });
  await expect(sendCard(page)).toContainText('이 글만 Claude로 보냅니다. 가리지 못한 개인정보가 있을 수 있습니다.');
  await expect(bar(page)).toBeFocused();
  await shot(page, `send-card-${theme}`);
  expect(sent).toEqual([]);
  // Esc는 적은 글을 두고 돌아간다.
  await page.keyboard.press('Escape');
  await expect(sendCard(page)).toHaveCount(0);
  await expect(bar(page)).toHaveValue('독서 행사를 더 짧게 고쳐 줘');
  await expect(chip(page)).toHaveText('2문단 보냄');
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toBeVisible();
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('AI 제안 1 / 2');
  // 화면은 짜 둔 번호만 보낸다: 문서 글도 적은 말도 다시 싣지 않는다.
  expect(sent.map((s) => Object.keys(s).sort())).toEqual([['docId', 'prepId']]);
  await expect(chip(page)).toHaveCount(0);
  await expect(paint(page)).toHaveCount(0);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('2 / 2');
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toBeHidden();
  const fixed = was.map((t) => (t === TITLE || t === EVENT ? `${t} (고침)` : t));
  await expect.poll(() => lines(request, path)).toEqual(fixed);
  await page.keyboard.press('Control+z');
  await expect.poll(() => lines(request, path)).toEqual(was);

  // 다음부터는 칠한 것을 본 뒤의 Enter 한 번이다. 뒤를 더 쳐도 묶음이 그대로면 그렇다.
  await say(page, '대상을');
  await expect(chip(page)).toHaveText('1문단 보냄');
  await read(page);
  await page.keyboard.type(' 6학년으로 바꿔 줘');
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
  await expect(sendCard(page)).toHaveCount(0);
  expect(sent).toHaveLength(2);
});

test('보기 전에 친 Enter는 보내지 않고 카드를 연다: 곧장 친 것, 묶음이 바뀐 것, 화면이 멈춘 동안 친 것', async ({ page, request, theme }) => {
  await known(page);
  const path = await workCopy(request, 'letter.hwpx', `send-fast-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '초');
  const sent = sends(page);
  await bar(page).fill('대상을 6학년으로 바꿔 줘');
  await page.keyboard.press('Enter');
  await expect(part(page)).toHaveText([WHO]);
  await page.keyboard.press('Escape');

  await expect(chip(page)).toHaveText('1문단 보냄');
  await read(page);
  await bar(page).fill('독서 행사를 더 짧게 고쳐 줘');
  await page.keyboard.press('Enter');
  await expect(part(page)).toHaveText([TITLE, EVENT]);
  await page.keyboard.press('Escape');

  // 칠이 그려지자마자 화면이 멈추고, 그동안 Enter를 친다.
  await bar(page).fill('');
  await expect(paint(page)).toHaveCount(0);
  await page.evaluate(() => {
    const watch = new MutationObserver(() => {
      if (!document.querySelector('[data-testid="ai-paint"]')) return;
      watch.disconnect();
      requestAnimationFrame(() => {
        console.log('멈춤');
        for (const from = performance.now(); performance.now() - from < 1500; );
      });
    });
    watch.observe(document.body, { childList: true, subtree: true });
  });
  const stalled = page.waitForEvent('console', (m) => m.text() === '멈춤');
  await bar(page).fill('대상을 6학년으로 바꿔 줘');
  await stalled;
  await page.keyboard.press('Enter');
  await expect(part(page)).toHaveText([WHO]);
  expect(sent).toEqual([]);
  // 카드에서 누르고 있는 Enter는 듣지 않는다.
  await read(page);
  await page.locator('body').dispatchEvent('keydown', { key: 'Enter', repeat: true });
  await bar(page).dispatchEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
  await page.waitForTimeout(200);
  expect(sent).toEqual([]);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
  expect(sent).toHaveLength(1);
});

test('조합하는 동안에는 추리지 않고, 조합을 끝내는 Enter는 보내지 않는다', async ({ page, request, theme }) => {
  await known(page);
  const path = await workCopy(request, 'letter.hwpx', `send-ime-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '초');
  const sent = sends(page);
  let asked = 0;
  page.on('request', (r) => void (asked += r.url().endsWith('/cmd/ai_prepare') ? 1 : 0));
  await bar(page).click();
  const cdp = await page.context().newCDPSession(page);
  const compose = (text: string) => cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
  for (const text of ['ㄷ', '대']) await compose(text);
  await cdp.send('Input.insertText', { text: '대' });
  for (const text of ['ㅅ', '사', '상']) await compose(text);
  asked = 0;
  await page.waitForTimeout(900);
  expect(asked).toBe(0);
  await expect(bar(page)).toHaveValue('대상');
  await cdp.send('Input.insertText', { text: '상' });
  await page.keyboard.type('을 6학년으로 고쳐 ');
  await expect(chip(page)).toHaveText('1문단 보냄');
  await read(page);
  // 마지막 글자를 조합하다 Enter: 입력기가 받은 글쇠다(229).
  for (const text of ['ㅈ', '주', '줘']) await compose(text);
  await cdp.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Process', code: 'Enter', windowsVirtualKeyCode: 229 });
  await cdp.send('Input.insertText', { text: '줘' });
  await page.waitForTimeout(300);
  expect(sent).toEqual([]);
  await expect(sendCard(page)).toHaveCount(0);
  await expect(bar(page)).toHaveValue('대상을 6학년으로 고쳐 줘');
  // 이어서 친 Enter가 보내기다. 묶음은 그대로라 한 번이면 된다.
  await cdpKey(page, { key: 'Enter', code: 'Enter', keyCode: 13 });
  await expect(answer(page)).toContainText('(고침)');
  expect(sent).toHaveLength(1);
});

test('고른 글도 Shift+Enter나 딱지로 나갈 글을 볼 수 있고, 좁은 창에서도 카드가 화면 안에 있다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'letter.hwpx', `send-sel-${theme}`);
  await page.setViewportSize({ width: 960, height: 640 });
  await openForEdit(page, theme, path);
  await clickGlyph(page, '관', { side: 'before' });
  for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  const sent = sends(page);
  await say(page, '더 공손하게');
  await expect(chip(page)).toContainText('문단 보냄');
  await expect(page.locator('[data-testid="ai-paint"][data-role="around"]').first()).toBeAttached();
  await page.keyboard.press('Shift+Enter');
  await expect(page.getByTestId('send-chosen')).toHaveText('관련');
  await expect(sendCard(page)).toContainText('앞뒤 글');
  const fits = async () => {
    const box = (await sendCard(page).boundingBox())!;
    expect([box.x >= 0, box.y >= 0, box.x + box.width <= 960, box.y + box.height <= 640 - 90]).toEqual([true, true, true, true]);
  };
  await fits();
  await shot(page, `send-small-${theme}`);
  await page.keyboard.press('Escape');
  await chip(page).click();
  await expect(sendCard(page)).toBeVisible();
  await expect(bar(page)).toBeFocused();
  expect(sent).toEqual([]);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('관련 (고침)');
  expect(sent).toHaveLength(1);
});

test('개인정보로 보이는 값은 자리표로 바꿔 보이고, 보인 그대로 나간다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'letter.hwpx', `send-mask-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '초');
  await say(page, '문의를 010-1234-5678로 바꿔 줘');
  // 그 문단에 원래 있던 번호 하나와 적은 말의 번호 하나.
  await expect(chip(page)).toHaveText('1문단 보냄 · 가림 2곳');
  await page.keyboard.press('Shift+Enter');
  await expect(page.getByTestId('send-request')).toHaveText('문의를 〔전화2〕로 바꿔 줘');
  await expect(page.getByTestId('send-part')).toContainText('〔전화1〕');
  await expect(page.getByTestId('send-size')).toContainText('가림 2곳');
  await expect(sendCard(page)).not.toContainText('5678');
  await shot(page, `send-mask-${theme}`);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
});

test('찾지 못하면 까닭과 할 일을 알리고 아무것도 보내지 않는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'letter.hwpx', `send-miss-${theme}`);
  await openForEdit(page, theme, path);
  const sent = sends(page);
  await say(page, '제출 기한을 다음 주로 바꿔 줘');
  await page.keyboard.press('Enter');
  await expect(page.locator('p.note.glass')).toHaveText("'제출 기한'을 문서에서 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요.");
  await expect(chip(page)).toHaveCount(0);
  await expect(bar(page)).toHaveValue('제출 기한을 다음 주로 바꿔 줘');
  expect(sent).toEqual([]);
});

test('/ai 끄기를 친 문서는 딱지도 칠도 없이 껐다고 알리고, 새로 열어도 꺼져 있다. /ai 켜기로 돌아온다', async ({ page, request, theme }) => {
  test.slow(); // 문서를 두 번 연다.
  await known(page);
  const path = await workCopy(request, 'letter.hwpx', `send-off-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '초');
  const sent = sends(page);
  const off = page.getByTestId('find-where');
  await say(page, '/ai 끄기');
  await page.keyboard.press('Enter');
  await expect(page.getByText('이 문서에서 AI를 껐습니다. 글과 녹음을 AI로 보내지 않습니다. 켜려면 /ai 켜기')).toBeVisible();
  const quiet = async () => {
    await say(page, '대상을 6학년으로 바꿔 줘');
    await expect(off).toHaveText('이 문서에서는 AI를 껐습니다. 켜려면 /ai 켜기');
    await read(page);
    await page.keyboard.press('Enter');
    await page.keyboard.press('Shift+Enter');
    await read(page);
    await expect(chip(page)).toHaveCount(0);
    await expect(paint(page)).toHaveCount(0);
    await expect(sendCard(page)).toHaveCount(0);
    await expect(bar(page)).toHaveValue('대상을 6학년으로 바꿔 줘');
  };
  await quiet();
  await shot(page, `send-off-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '초');
  await quiet();
  expect(sent).toEqual([]);
  await say(page, '/ai 켜기');
  await page.keyboard.press('Enter');
  await say(page, '대상을 6학년으로 바꿔 줘');
  await expect(chip(page)).toHaveText('1문단 보냄');
  await expect(off).toHaveCount(0);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
  expect(sent).toHaveLength(1);
});

/**
 * 칠이 떠 있고 볼 만큼 지난 뒤의 Enter가 보내지 않고 카드를 연다. 가짜 AI도 받은 것이 없다. 이어서 카드에서 보내면 카드에 보인 글만 나간다.
 */
async function held(page: Page, request: APIRequestContext, tag: string): Promise<void> {
  await expect(paint(page).first()).toBeVisible();
  await read(page);
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toBeVisible();
  await page.waitForTimeout(200);
  expect(await got(request, tag)).toEqual([]);
}
const boxOf = async (l: ReturnType<Page['locator']>) => (await l.first().boundingBox())!;
type Area = Awaited<ReturnType<typeof boxOf>>;
const meet = (a: Area, b: Area) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

test('종이를 가린 것이 있으면 Enter 한 번으로 나가지 않는다: 좁은 창의 메모 카드', async ({ page, request, theme }) => {
  await known(page);
  await page.setViewportSize({ width: 1000, height: 800 });
  await openForEdit(page, theme, await workCopy(request, 'memo-link.hwpx', `send-memo-${theme}`));
  await clickGlyph(page, '모', { side: 'before' });
  await page.keyboard.type('준비물은 연필과 지우개와 색종이와 풀과 가위와 물통과 편한 옷이고 비가 오면 우산도 챙깁니다. ');
  const tag = `메모${theme}`;
  await say(page, '/메모');
  await page.keyboard.press('Enter');
  const memo = page.getByTestId('memo-card');
  await expect(memo).toBeVisible();
  await say(page, `준비물을 ${tag} 말로 고쳐 줘`);
  await expect(memo).toBeVisible();
  await expect(paint(page)).toHaveCount(1);
  expect(meet(await boxOf(paint(page)), await boxOf(memo))).toBe(true);
  await shot(page, `send-covered-${theme}`);
  await held(page, request, tag);
  await expect(part(page)).toContainText('우산도 챙깁니다');
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
  expect(await got(request, tag)).toHaveLength(1);
});

test('종이를 가린 것이 있으면 Enter 한 번으로 나가지 않는다: 150%에서 녹음 패널', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await openForEdit(page, theme, await workCopy(request, 'many.hwpx', `send-rec-${theme}`));
  try {
    await say(page, '/녹음');
    await page.keyboard.press('Enter');
    const rec = page.getByRole('region', { name: '녹음', exact: true });
    await expect(rec).toBeVisible();
    await clickGlyph(page, '봉');
    for (let i = 0; i < 5; i++) await page.keyboard.press('Control+=');
    const tag = `녹음${theme}`;
    await say(page, `${tag} 말로 '활동 3.'을 고쳐 줘`);
    await page.keyboard.press('Shift+Enter');
    await expect(sendCard(page)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(paint(page).first()).toBeVisible();
    expect(meet(await boxOf(paint(page)), await boxOf(rec))).toBe(true);
    await held(page, request, tag);
  } finally {
    await cmd(request, 'rec_stop', {}).catch(() => {});
  }
});

test('종이를 가린 것이 있으면 Enter 한 번으로 나가지 않는다: 떠 있는 알림. 알림이 사라지면 한 번이다', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await openForEdit(page, theme, await workCopy(request, 'many.hwpx', `send-note-${theme}`));
  await clickGlyph(page, '봉');
  const tag = `알림${theme}`;
  await bar(page).fill('없는말을 고쳐 줘');
  await page.keyboard.press('Enter');
  await expect(notice(page)).toContainText("'없는말'을 문서에서 찾지 못했습니다");
  // 알림보다 아래에 있는 문단이라야 위로 굴려 알림 자리에 둘 수 있다.
  await bar(page).fill(`${tag} 말로 '활동 16.'을 고쳐 줘`);
  await expect(paint(page)).toHaveCount(1);
  // 칠한 문단이 알림이 뜬 자리에 오게 굴린다.
  await page.evaluate(() => {
    const at = document.querySelector('[data-testid="ai-paint"]')!.getBoundingClientRect();
    const note = document.querySelector('p.note.glass')!.getBoundingClientRect();
    document.querySelector<HTMLElement>('.scroller:not(.hidden)')!.scrollTop += Math.round(at.bottom - note.top - 10);
  });
  await expect.poll(async () => meet(await boxOf(paint(page)), await boxOf(notice(page)))).toBe(true);
  await shot(page, `send-note-${theme}`);
  await held(page, request, tag);
  await page.keyboard.press('Escape');
  // 알림이 사라지고 볼 만큼 지나면 여느 때처럼 한 번이다.
  await expect(notice(page)).not.toHaveClass(/\bon\b/, { timeout: 15_000 });
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
  await expect(sendCard(page)).toHaveCount(0);
  expect(await got(request, tag)).toHaveLength(1);
});

test('종이에서 보이지 않는 글이 섞인 문단은 늘 카드로 보인다. 옆 문단은 여느 때처럼 Enter 한 번이다', async ({ page, request, theme }) => {
  await known(page);
  await openForEdit(page, theme, await workCopy(request, 'faint.hwpx', `send-faint-${theme}`));
  await clickGlyph(page, '모');
  const tag = `흰글${theme}`;
  await say(page, `장소를 ${tag} 말로 고쳐 줘`);
  await held(page, request, tag);
  await expect(part(page)).toHaveText(['장소: 도서관 흰 메모']);
  await expect(page.getByTestId('send-faint')).toHaveText('종이에서 잘 보이지 않는 글이 들어 있습니다.');
  await shot(page, `send-faint-${theme}`);
  await page.keyboard.press('Escape');
  const plain = `보통${theme}`;
  await say(page, `일시를 ${plain} 말로 고쳐 줘`);
  await expect(paint(page)).toHaveCount(1);
  await expect(chip(page)).toHaveText('1문단 보냄');
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('(고침)');
  await expect(sendCard(page)).toHaveCount(0);
  const sent = await got(request, plain);
  expect(sent).toHaveLength(1);
  expect(sent[0]).not.toContain('흰 메모');
});

test('카드에 다 들지 않는 글은 크게 펴고, 끝까지 내려 본 뒤에만 나간다', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await openForEdit(page, theme, await workCopy(request, 'many.hwpx', `send-many-${theme}`));
  await clickGlyph(page, '봉');
  const tag = `스무${theme}`;
  await say(page, `그림책을 모두 ${tag} 말로 고쳐 줘`);
  await expect(chip(page)).toHaveText('20문단 보냄');
  await held(page, request, tag);
  const card = sendCard(page);
  const rest = page.getByTestId('send-rest');
  const ok = card.locator('button.ok');
  await expect(rest).toHaveText(/^아래로 \d+문단 더$/);
  await expect(ok).toContainText('아래 더 보기');
  const box = await boxOf(card);
  expect([box.width > 800, box.height > 560, box.y > 60, box.y + box.height < 800 - 90]).toEqual([true, true, true, true]);
  await shot(page, `send-many-${theme}`);
  // 곧장 친 Enter는 보내지 않는다. 읽고 친 Enter도 아래로 넘길 뿐이다.
  const body = card.locator('.body');
  const top = () => body.evaluate((el) => el.scrollTop);
  let pages = 0;
  while (await rest.count()) {
    const was = await top();
    expect(++pages).toBeLessThan(10);
    await read(page);
    await page.keyboard.press('Enter');
    expect(await top()).toBeGreaterThan(was);
    await page.keyboard.press('Enter');
    expect(await got(request, tag)).toEqual([]);
  }
  expect(pages).toBeGreaterThan(0);
  await expect(ok).toContainText('보내기');
  await shot(page, `send-many-end-${theme}`);
  await expect(card).toBeVisible();
  await read(page);
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('1 / 20');
  expect(await got(request, tag)).toHaveLength(1);
});

test('표의 칸들을 고르고 적으면 그 칸들의 글만 나가고 고쳐진다', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  const path = await workCopy(request, 'many.hwpx', `send-cells-${theme}`);
  const was = await lines(request, path);
  await openForEdit(page, theme, path);
  // 표는 글 끝에 있다. `바다` 줄의 학년부터 `나무` 줄의 맡은 일까지 끌어 고른다.
  await clickGlyph(page, '봉');
  await page.keyboard.press('Control+End');
  const index = (await glyphCount(page, '록')) > 0 ? 0 : 1;
  await expect.poll(async () => (await glyphBox(page, '록', { index })).y).toBeLessThan(700);
  const last = async (ch: string) => glyphBox(page, ch, { index, nth: (await glyphCount(page, ch, index)) - 1 });
  const [from, to] = [await last('4'), await last('록')];
  await page.mouse.move(from.x + 4, from.y + 6);
  await page.mouse.down();
  await page.mouse.move(to.x + 4, to.y + 6, { steps: 8 });
  await page.mouse.up();
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(4);
  const tag = `네칸${theme}`;
  await say(page, `활동을 모두 ${tag} 짧게 고쳐 줘`);
  await expect(chip(page)).toHaveText('4문단 보냄');
  await expect(paint(page)).toHaveCount(4);
  await shot(page, `send-cells-${theme}`);
  // 고른 글처럼 Enter 한 번이다. 이름도, 다른 줄도, 앞뒤 문단도 나가지 않는다.
  await page.keyboard.press('Enter');
  await expect(answer(page)).toContainText('1 / 4');
  const sent = await got(request, tag);
  expect(sent).toHaveLength(1);
  expect([...sent[0].matchAll(/<p [^>]*>([^<]*)<\/p>/g)].map((m) => m[1])).toEqual(['4학년', '정리', '5학년', '기록']);
  expect(['바다', '나무', '하늘', '학년 ', '도서관'].filter((w) => sent[0].includes(w))).toEqual([]);
  for (let i = 0; i < 4; i++) {
    await read(page);
    await page.keyboard.press('Enter');
  }
  await expect(answer(page)).toBeHidden();
  const cells = ['4학년', '정리', '5학년', '기록'];
  await expect.poll(() => lines(request, path)).toEqual(was.map((t) => (cells.includes(t) ? `${t} (고침)` : t)));
});
