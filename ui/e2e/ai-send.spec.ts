// 고르지 않고 말로 고치기: 막대에 적으면 AI로 나갈 글이 막대 위의 띠에 글자 그대로 뜨고 종이에 옅게 칠해진다. 처음에는 카드로 한 번 더 묻고,
// 다음부터는 띠를 본 뒤의 Enter 한 번으로 보낸다. 화면에 보여 주지 않은 글은 나가지 않는다. 개발 서버의 가짜 AI로, 두 테마로 본다.
// `BITGEUL_SHOT_DIR`가 있으면 띠와 카드를 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { cdpKey, clickGlyph, cmd, expect, glyphBox, glyphCount, inspectFile, notice, openForEdit, test, workCopy } from './fixtures';

// 남기는 그림은 두 배로 찍는다.
if (process.env.BITGEUL_SHOT_DIR) test.use({ deviceScaleFactor: 2 });

// 끈 것은 파일의 내용으로 알아보므로, 끈 채로 멈춘 장면이 있으면 같은 표본을 쓰는 뒤 장면까지 막힌다.
test.beforeEach(async ({ request }) => void (await cmd(request, 'ai_off_clear', {})));

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const chip = (page: Page) => page.getByTestId('send-chip');
const paint = (page: Page) => page.getByTestId('ai-paint');
const sendCard = (page: Page) => page.getByTestId('send-card');
const strip = (page: Page) => page.getByTestId('send-strip');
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
  await expect(part(page)).toHaveText([TITLE, EVENT], { useInnerText: false });
  await expect(strip(page)).toContainText('보낼 글');
  await expect(page.getByTestId('find-live')).toHaveText('보낼 글 2문단');
  await expect(bar(page)).toBeFocused();
  await shot(page, `strip-first-${theme}`);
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
  await expect(strip(page)).toHaveCount(0);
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

  // 다음부터는 띠를 본 뒤의 Enter 한 번이다. 뒤를 더 쳐도 묶음이 그대로면 그렇다.
  await say(page, '대상을');
  await expect(chip(page)).toHaveText('1문단 보냄');
  await expect(part(page)).toHaveText([WHO], { useInnerText: false });
  await shot(page, `strip-one-${theme}`);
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

  // 띠가 그려지자마자 화면이 멈추고, 그동안 Enter를 친다.
  await bar(page).fill('');
  await expect(paint(page)).toHaveCount(0);
  await page.evaluate(() => {
    const watch = new MutationObserver(() => {
      if (!document.querySelector('[data-testid="send-strip"]')) return;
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
  await shot(page, `strip-small-${theme}`);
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
  await expect(page.getByText('이 문서에서 AI를 껐습니다. 글도, 이 문서의 녹음 목록에 있는 녹음도 AI로 보내지 않습니다. 켜려면 /ai 켜기')).toBeVisible();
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

const boxOf = async (l: ReturnType<Page['locator']>) => (await l.first().boundingBox())!;

/**
 * 띠나 카드에 지금 사람 눈에 보이는 문단 글(고른 글도): 줄마다 그릇 안에 있고, 아래를 흐린 데가 아니며, 그 위를 덮은 것이 없다. 코드가 본 것으로
 * 친 것을 믿지 않고 그려진 화면을 훑는다.
 */
const visible = (page: Page) =>
  page.evaluate(() => {
    const box = document.querySelector('[data-testid="send-strip"], [data-testid="send-card"]');
    const body = box?.querySelector('.body');
    if (!box || !body) return [];
    const b = body.getBoundingClientRect();
    const bottom = Math.min(b.bottom - (body.classList.contains('more') ? 20 : 0), innerHeight);
    const seen = (r: DOMRect) =>
      r.top >= Math.max(b.top, 0) - 1 && r.bottom <= bottom + 1 && r.left >= b.left - 1 && r.right <= b.right + 1 &&
      [0.02, 0.25, 0.5, 0.75, 0.98].every((x) => box.contains(document.elementFromPoint(r.left + r.width * x, (r.top + r.bottom) / 2)));
    // 낱말마다 본다: 줄이 바뀌는 자리의 띄어쓰기는 그릇 밖으로 몇 px 걸칠 수 있다. 네모가 하나도 없는 것은 그려지지 않은 것이다.
    const shown = (el: Element) => {
      const rects: DOMRect[] = [];
      const texts = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let n = texts.nextNode() as Text | null; n; n = texts.nextNode() as Text | null) {
        for (const word of n.data.matchAll(/\S+/g)) {
          const at = document.createRange();
          at.setStart(n, word.index);
          at.setEnd(n, word.index + word[0].length);
          const own = [...at.getClientRects()];
          if (own.length === 0) return false;
          rects.push(...own);
        }
      }
      return rects.length > 0 && rects.every(seen);
    };
    return [...box.querySelectorAll('[data-testid="send-part"], [data-testid="send-chosen"]')].filter(shown).map((el) => el.textContent ?? '');
  });

/** 나갈 때까지 읽고 Enter를 누른다. 누르기 전마다 눈에 보인 글을 모아 돌려준다. */
async function readAndSend(page: Page): Promise<{ seen: Set<string>; presses: number }> {
  const seen = new Set<string>();
  for (let presses = 1; presses < 20; presses++) {
    await read(page);
    for (const t of await visible(page)) seen.add(t);
    await page.keyboard.press('Enter');
    await page.waitForTimeout(250);
    if ((await strip(page).count()) + (await sendCard(page).count()) === 0) return { seen, presses };
  }
  throw new Error('보내지지 않는다');
}

/** 나간 글(가짜 AI가 받은 것)의 문서 글이 모두 눈에 보인 글인가. 나간 문단들을 돌려준다. */
async function sentIsSeen(request: APIRequestContext, tag: string, seen: Set<string>): Promise<string[]> {
  await expect.poll(async () => (await got(request, tag)).length).toBe(1);
  const got1 = await got(request, tag);
  const plain = (t: string) => t.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
  const paras = [...got1[0].matchAll(/<p [^>]*>([^<]*)<\/p>/g)].map((m) => plain(m[1])).filter((t) => t.trim());
  const chosen = plain(/<selection>([^<]*)<\/selection>/.exec(got1[0])?.[1] ?? '').trim();
  expect(paras.length).toBeGreaterThan(0);
  expect(paras.filter((t) => !seen.has(t))).toEqual([]);
  // 따로 적은 고른 글은 나간 문단의 토막이다.
  if (chosen && !seen.has(chosen)) expect(chosen.split('\n').filter((t) => !paras.some((p) => p.includes(t.trim())))).toEqual([]);
  return paras;
}

/** `many.hwpx`의 문단 `n`. */
const act = (n: number) => `활동 ${n}. 마을 도서관에서 책을 닦고 꽂으며, 어린이에게 그림책을 읽어 줍니다. 모이는 곳은 ${n}층 큰 방이고 끝나면 함께 자리를 치웁니다.`;
/** 문단 3의 첫머리부터 글쇠로 `lines`줄에 걸쳐 고른다. 글쇠는 차례로 처리되므로 다 고를 때까지 기다린다. */
const pickFrom3 = (key: string, times: number, lines: number) => async (page: Page) => {
  await clickGlyph(page, '활', { nth: 3, side: 'before' });
  for (let i = 0; i < times; i++) await page.keyboard.press(key);
  await expect(page.locator('.overlay .sel')).toHaveCount(lines);
};

/**
 * 종이에서 가려졌거나 잘렸거나 화면 밖이거나 색이 옅은 글, 고른 글에 앱이 덧붙인 글이 나가는 장면들. 띠나 카드에는 모두 보인 뒤에 나간다.
 * `picked`: 종이에서 통째로 고른 문단들. 그것만은 종이에 보인 것으로 친다. `hasty`: 치자마자 Enter를 누른다. `held`: 그 Enter는 카드로 편다.
 * `only`: 나간 문단은 이것뿐이다.
 * `says`: 띠의 Enter가 하는 일, 막대의 딱지, 띠 머리의 수.
 */
const SCENES: {
  name: string; file: string; at: string; size?: [number, number]; set?: (page: Page) => Promise<void>; ask: (tag: string) => string; has: string[]; presses: number;
  picked?: string[]; hasty?: true; held?: true; only?: string[]; says?: [string, string, RegExp];
}[] = [
  { name: '글상자가 덮은 글', file: 'unseen.hwpx', at: '둠', ask: (t) => `가린 말을 ${t} 말로 고쳐 줘`, has: ['가린 말: 도형 뒤에 숨은 메모'], presses: 1 },
  { name: '흰 글', file: 'faint.hwpx', at: '모', ask: (t) => `장소를 ${t} 말로 고쳐 줘`, has: ['장소: 도서관 흰 메모'], presses: 1 },
  { name: '상대 크기로 작은 글', file: 'faint.hwpx', at: '모', ask: (t) => `자리를 ${t} 말로 고쳐 줘`, has: ['자리: 2층 작은 쪽지'], presses: 1 },
  {
    name: '좁은 창에서 메모 카드가 덮은 글', file: 'memo-link.hwpx', at: '모', size: [1000, 700],
    set: async (page) => {
      await page.keyboard.type('준비물은 연필과 지우개와 색종이와 풀과 가위와 물통과 편한 옷이고 비가 오면 우산도 챙깁니다. ');
      await say(page, '/메모');
      await page.keyboard.press('Enter');
      await expect(page.getByTestId('memo-card')).toBeVisible();
    },
    ask: (t) => `준비물을 ${t} 말로 고쳐 줘`, has: [], presses: 1,
  },
  {
    name: '알림이 떠 있는 동안', file: 'many.hwpx', at: '봉', size: [1280, 800],
    set: async (page) => {
      await bar(page).fill('없는말을 고쳐 줘');
      await page.keyboard.press('Enter');
      await expect(notice(page)).toContainText("'없는말'을 문서에서 찾지 못했습니다");
    },
    ask: (t) => `${t} 말로 '활동 16.'을 고쳐 줘`, has: [], presses: 1,
  },
  {
    name: '다음 쪽까지 이어진 합친 칸', file: 'unseen.hwpx', at: '둠', size: [1280, 800],
    set: async (page) => {
      // 합친 `가 모둠` 칸에서 바로 옆 칸으로 끈다. 고른 범위는 표의 끝(다음 쪽)까지 넓어진다.
      const to = await glyphBox(page, '아', { nth: 1 });
      await page.waitForTimeout(600);
      await page.mouse.move(to.x - 60, to.y + 6);
      await page.mouse.down();
      await page.mouse.move(to.x + 4, to.y + 6, { steps: 8 });
      await page.mouse.up();
      await expect(page.getByTestId('table-cell-sel').first()).toBeVisible();
    },
    ask: (t) => `${t} 말로 더 짧게 고쳐 줘`, has: ['가 모둠', '아이 1', '아이 40'], presses: 0,
  },
  {
    name: '통째로 고른 글, 치자마자 누른 Enter', file: 'many.hwpx', at: '봉', set: pickFrom3('Shift+ArrowDown', 2, 2),
    ask: (t) => `${t} 말로 더 짧게`, has: [], presses: 1, picked: [act(3)], hasty: true, only: [act(3)],
  },
  {
    // 고르지 않은 나머지는 종이에서 고른 글이 아니다: 카드로 다 보인 뒤에 나간다.
    name: '두 글자만 고른 글, 치자마자 누른 Enter', file: 'many.hwpx', at: '봉', set: pickFrom3('Shift+ArrowRight', 2, 1),
    ask: (t) => `${t} 말로 더 짧게`, has: [], presses: 1, hasty: true, held: true, only: [act(2), act(3), act(4)],
  },
  {
    name: '두 글자만 고른 글, 앞뒤 글까지 띠에 다 보인 뒤', file: 'many.hwpx', at: '봉', set: pickFrom3('Shift+ArrowRight', 2, 1),
    ask: (t) => `${t} 말로 더 짧게`, has: [], presses: 1, only: [act(2), act(3), act(4)],
    says: ['보내기', '3문단 보냄', /^3문단 · \d+자$/],
  },
  {
    // 문단마다 두 줄이라 다섯 문단을 고르고 여섯째의 첫머리에서 끝난다. 그 문단은 고른 것이 아니다.
    name: '고른 글이 띠에 넘칠 때', file: 'many.hwpx', at: '봉', size: [1000, 600], set: pickFrom3('Shift+ArrowDown', 10, 10),
    ask: (t) => `${t} 말로 더 짧게`, has: [], presses: 1, picked: [3, 4, 5, 6, 7].map(act), only: [3, 4, 5, 6, 7].map(act),
    says: ['앞뒤 글 빼고 보내기', '고른 5문단 보냄', /^고른 5문단$/],
  },
  {
    // 한 줄 덜 골라 다섯째 문단이 반만 들었다.
    name: '일부만 고른 문단이 든 글이 띠에 넘칠 때', file: 'many.hwpx', at: '봉', size: [1000, 600], set: pickFrom3('Shift+ArrowDown', 9, 9),
    ask: (t) => `${t} 말로 더 짧게`, has: [], presses: 0, only: [2, 3, 4, 5, 6, 7, 8].map(act),
    says: ['모두 보기', '7문단 보냄', /^7문단 · \d+자$/],
  },
];
for (const scene of SCENES) {
  test(`보낸 문서 글은 통째로 고른 문단 말고는 모두 Enter 전에 띠나 카드에 글자 그대로 보였다: ${scene.name}`, async ({ page, request, theme }) => {
    test.slow();
    await known(page);
    if (scene.size) await page.setViewportSize({ width: scene.size[0], height: scene.size[1] });
    await openForEdit(page, theme, await workCopy(request, scene.file, `send-seen-${SCENES.indexOf(scene)}-${theme}`));
    await clickGlyph(page, scene.at, { side: 'before' });
    await scene.set?.(page);
    const tag = `장면${SCENES.indexOf(scene)}${theme}${test.info().retry}`;
    let seen = new Set<string>();
    if (scene.hasty) {
      await bar(page).fill(scene.ask(tag));
      await page.keyboard.press('Enter');
      if (scene.held) {
        await expect(sendCard(page)).toBeVisible();
        const read = await readAndSend(page);
        seen = read.seen;
        expect(read.presses).toBe(scene.presses);
      }
    } else {
      await say(page, scene.ask(tag));
      await expect(strip(page)).toBeVisible();
      await expect(bar(page)).toBeFocused();
      if (scene.says) {
        const [go, tag, size] = scene.says;
        await expect(page.getByTestId('send-go')).toHaveText(`Enter${go}`);
        await expect(chip(page)).toHaveText(tag);
        await expect(page.getByTestId('send-size')).toHaveText(size);
      }
      await shot(page, `seen-${SCENES.indexOf(scene)}-${theme}`);
      const read = await readAndSend(page);
      seen = read.seen;
      if (scene.presses) expect(read.presses).toBe(scene.presses);
    }
    await expect(answer(page)).toContainText('(고침)');
    for (const t of scene.picked ?? []) seen.add(t);
    const paras = await sentIsSeen(request, tag, seen);
    expect(scene.has.filter((t) => !paras.includes(t))).toEqual([]);
    if (scene.only) expect(paras).toEqual(scene.only);
  });
}

test('숨은 글자가 든 문단은 통째로 골라 바로 보내도 숨은 글자의 수를 카드로 먼저 보인다', async ({ page, request, theme }) => {
  await known(page);
  const path = await workCopy(request, 'format.hwpx', `send-hidden-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '첫', { side: 'before' });
  await page.keyboard.press('Home');
  const hidden = [...'SECRET'].map((c) => String.fromCodePoint(0xe0000 + c.charCodeAt(0))).join('');
  await page.keyboard.insertText(`받은 글${hidden}입니다. `);
  await expect.poll(async () => (await lines(request, path))[0]).toContain(hidden);
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await expect(page.locator('.overlay .sel')).toHaveCount(1);
  const sent = sends(page);
  const tag = `숨은글자${theme}${test.info().retry}`;
  await bar(page).fill(`${tag} 짧게 고쳐 줘`);
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toContainText('숨은 글자가 6개 있습니다');
  await expect(part(page).filter({ hasText: '받은 글' })).toContainText('숨은 글자 6개');
  expect(sent).toEqual([]);
  await shot(page, `hidden-card-${theme}`);
  await readAndSend(page);
  await expect.poll(async () => (await got(request, tag)).length).toBe(1);
});

test('긴 문단의 두 글자만 골랐으면 그 문단이 카드에 끝까지 보인 뒤에만 나간다', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  const path = await workCopy(request, 'format.hwpx', `send-long-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '첫', { side: 'before' });
  await page.keyboard.press('Home');
  await page.keyboard.insertText(`${Array.from({ length: 90 }, (_, i) => `${i + 1}째 줄에는 상담에서 나온 이야기를 그대로 적었습니다.`).join(' ')} 맨끝말입니다. `);
  await expect.poll(async () => (await lines(request, path))[0]).toContain('맨끝말입니다');
  await page.keyboard.press('Control+Home');
  for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.overlay .sel')).toHaveCount(1);
  const sent = sends(page);
  const tag = `긴문단${theme}${test.info().retry}`;
  await say(page, `${tag} 짧게 고쳐 줘`);
  await expect(page.getByTestId('send-go')).toHaveText('Enter모두 보기');
  await expect(chip(page)).toHaveText('2문단 보냄');
  await read(page);
  await shot(page, `long-strip-${theme}`);
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toContainText('고른 글이 든 문단은 통째로 보냅니다');
  await shot(page, `long-card-${theme}`);
  /** 카드의 글에서 맨 끝 말이 지금 눈에 보이는가. */
  const end = () =>
    page.getByTestId('send-part').first().evaluate((el) => {
      const node = [...el.childNodes].findLast((n) => n.nodeType === 3 && n.textContent!.includes('맨끝말'))!;
      const range = document.createRange();
      const at = node.textContent!.indexOf('맨끝말');
      range.setStart(node, at);
      range.setEnd(node, at + 3);
      const [r, view] = [range.getBoundingClientRect(), el.closest('.body')!.getBoundingClientRect()];
      return r.top >= view.top && r.bottom <= view.bottom;
    });
  let seen = false;
  for (let k = 0; k < 20 && (await sendCard(page).count()); k++) {
    await read(page);
    expect(sent).toEqual([]);
    seen ||= await end();
    await page.keyboard.press('Enter');
    await page.waitForTimeout(250);
  }
  expect([seen, sent.length]).toEqual([true, 1]);
  expect((await got(request, tag))[0]).toContain('맨끝말입니다');
});

test('150%에서 녹음 패널이 종이를 덮어도 띠는 그 위에 다 보인다', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await openForEdit(page, theme, await workCopy(request, 'many.hwpx', `send-rec-${theme}`));
  try {
    await say(page, '/녹음');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('region', { name: '녹음', exact: true })).toBeVisible();
    await clickGlyph(page, '봉');
    for (let i = 0; i < 5; i++) await page.keyboard.press('Control+=');
    const tag = `녹음${theme}`;
    await say(page, `${tag} 말로 '활동 3.'을 고쳐 줘`);
    await expect(strip(page)).toBeVisible();
    const { seen, presses } = await readAndSend(page);
    expect(presses).toBe(1);
    await sentIsSeen(request, tag, seen);
  } finally {
    await cmd(request, 'rec_stop', {}).catch(() => {});
  }
});

test('여섯 문단은 띠 하나에 들고, 표의 값은 이름표를 붙여 한 줄로 적는다. 고칠 곳이 띠에 가리면 종이가 올라간다', async ({ page, request, theme }) => {
  test.slow();
  await known(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await openForEdit(page, theme, await workCopy(request, 'many.hwpx', `send-lift-${theme}`));
  await clickGlyph(page, '봉');
  // 띠가 뜰 자리에 있는 문단(첫 '활'은 제목에 있다).
  let low = 1;
  while ((await glyphBox(page, '활', { nth: low })).y < 600) low++;
  await say(page, `쉬운 말로 '활동 ${low}.'을 고쳐 줘`);
  await expect(paint(page)).toHaveCount(1);
  await expect.poll(async () => { const p = await boxOf(paint(page)); return p.y + p.height; }).toBeLessThanOrEqual((await boxOf(strip(page))).y);
  // 이어서 쳐도 띠는 그 자리에 그대로 있다.
  await strip(page).evaluate((el) => void ((window as unknown as { first: Element }).first = el));
  const was = await boxOf(strip(page));
  await page.keyboard.type(' 더 짧게', { delay: 60 });
  await page.waitForTimeout(600);
  expect(await strip(page).evaluate((el) => (window as unknown as { first: Element }).first === el)).toBe(true);
  expect(await boxOf(strip(page))).toEqual(was);
  await say(page, '바다 학년을 고쳐 줘');
  await expect(page.getByTestId('send-row')).toHaveText(['바다 · 학년: 4학년']);
  await expect(paint(page)).toHaveCount(3);
  await page.waitForTimeout(300);
  await shot(page, `strip-label-${theme}`);

  await openForEdit(page, theme, await workCopy(request, 'faint.hwpx', `send-six-${theme}`));
  // 네 문단을 고르면 앞뒤까지 여섯이다.
  await clickGlyph(page, '일', { side: 'before' });
  for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowDown');
  await page.keyboard.press('Shift+End');
  await say(page, '더 공손하게');
  await expect(chip(page)).toHaveText('6문단 보냄');
  await expect(page.getByTestId('send-rest')).toHaveCount(0);
  const box = await boxOf(strip(page));
  expect(box.height).toBeLessThanOrEqual(800 * 0.4 + 1);
  expect(box.y + box.height).toBeLessThanOrEqual((await boxOf(page.locator('.bar'))).y);
  expect(await visible(page)).toHaveLength(6);
  await shot(page, `strip-six-${theme}`);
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
  await expect(page.getByTestId('send-rest')).toHaveText(/^아래로 \d+문단 더$/);
  await expect(page.getByTestId('send-go')).toContainText('모두 보기');
  await shot(page, `strip-over-${theme}`);
  await read(page);
  await page.keyboard.press('Enter');
  await expect(sendCard(page)).toBeVisible();
  await page.waitForTimeout(200);
  expect(await got(request, tag)).toEqual([]);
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
  // 띠에 다 보인 뒤에는 Enter 한 번이다. 이름도, 다른 줄도, 앞뒤 문단도 나가지 않는다.
  await read(page);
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
  // 고른 칸은 그대로라, 이어 하는 부탁도 그 칸들의 것이다.
  await expect(page.getByTestId('table-cell-sel')).toHaveCount(4);
  await say(page, '더 짧게 고쳐 줘');
  await expect(chip(page)).toHaveText('4문단 보냄');
  await expect(page.getByTestId('send-part')).toHaveText(cells.map((t) => `${t} (고침)`));
});
