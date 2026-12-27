// 고르지 않고 말로 고치기: 막대에 적으면 AI로 나갈 문단이 종이에 옅게 칠해지고 막대에 딱지가 뜬다. 처음에는 보내는 내용 카드로 보이고,
// 다음부터는 칠한 것을 본 뒤의 Enter 한 번으로 보낸다. 화면에 보여 주지 않은 글은 나가지 않는다. 개발 서버의 가짜 AI로, 두 테마로 본다.
// `BITGEUL_SHOT_DIR`가 있으면 칠과 카드를 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { cdpKey, clickGlyph, expect, inspectFile, openForEdit, test, workCopy } from './fixtures';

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
