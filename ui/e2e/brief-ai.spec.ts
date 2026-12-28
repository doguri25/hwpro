// 받은 공문의 할 일을 AI로 정리하기: `/공문`의 맨 아래 줄이나 녹음이 없는 문서의 `/요약` → 보낼 글을 카드로 모두 보이기 → Enter → 할 일.
// 카드에 보여 준 글만 나가고, 문서는 고치지 않는다. 개발 서버의 가짜 AI로, 두 테마로 본다. `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { cmd, editBox, expect, foreignRequests, inspectFile, openDocs, openForEdit, tabs, test, workCopy } from './fixtures';

test.use({ deviceScaleFactor: 2 });
// 끈 것은 파일의 내용으로 알아보므로, 끈 채로 멈춘 장면이 있으면 같은 표본을 쓰는 뒤 장면까지 막힌다.
test.beforeEach(async ({ request }) => void (await cmd(request, 'ai_off_clear', {})));

const bar = (page: Page) => page.getByRole('textbox', { name: '입력 막대' });
const card = (page: Page) => page.getByTestId('brief-card');
const row = (page: Page, text: string) => card(page).getByRole('option').filter({ hasText: text });
const aiRow = (page: Page) => card(page).locator('li.ai');
const sendCard = (page: Page) => page.getByTestId('send-card');
const part = (page: Page) => page.getByTestId('send-part');
/** 가운데 아래 알림(카드의 안내 줄도 `p.note`다). */
const notice = (page: Page) => page.locator('p.note.card');
const rest = (page: Page) => page.getByTestId('send-rest');
/** 막 뜬 카드에 친 Enter는 듣지 않는다. 사람이 읽는 만큼 기다린다. */
const read = (page: Page) => page.waitForTimeout(700);
/** 가짜 AI가 받은 글 가운데 이 말이 든 것. */
const got = (request: APIRequestContext, has: string) => cmd<string[]>(request, 'test_ai_sent', { has });
const PHONE = '010-1234-5678';

async function command(page: Page, text: string): Promise<void> {
  await bar(page).fill(text);
  await page.keyboard.press('Enter');
}
/** 보낼 글을 끝까지 넘겨 보고 보낸다. */
async function readAndSend(page: Page): Promise<number> {
  let pages = 1;
  await expect(sendCard(page)).toBeVisible();
  for (; pages < 60; pages++) {
    await read(page);
    const more = await rest(page).count();
    await page.keyboard.press('Enter');
    if (more === 0) break;
  }
  await expect(sendCard(page)).toHaveCount(0);
  return pages;
}
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (!dir) return;
  await page.waitForTimeout(400);
  await page.screenshot({ path: `${dir}/${name}.png` });
}
/** 두 상자가 겹치지 않는다. */
async function apart(page: Page, a: string, b: string): Promise<void> {
  const [p, q] = await Promise.all([a, b].map((s) => page.locator(s).first().boundingBox()));
  expect([!!p, !!q]).toEqual([true, true]);
  const clear = p!.x + p!.width <= q!.x || q!.x + q!.width <= p!.x || p!.y + p!.height <= q!.y || q!.y + q!.height <= p!.y;
  expect([a, b, clear]).toEqual([a, b, true]);
}
/** 답을 잡아 둔다. 돌려주는 함수를 부르면 놓는다. */
async function holdAnswer(page: Page): Promise<() => void> {
  let go = () => {};
  const free = new Promise<void>((ok) => (go = ok));
  await page.route('**/cmd/ai_brief', async (route) => {
    const response = await route.fetch();
    await free;
    await route.fulfill({ response }).catch(() => {});
  });
  return go;
}

for (const width of [1440, 960]) {
  test(`/공문의 AI 줄: 보낼 글을 모두 보인 뒤 Enter로 보내고, 할 일이 기한에 붙는다(폭 ${width})`, async ({ page, request, theme }) => {
    test.slow();
    await page.setViewportSize({ width, height: width === 960 ? 700 : 900 });
    const urls: string[] = [];
    page.on('request', (r) => urls.push(r.url()));
    const sent: Record<string, unknown>[] = [];
    page.on('request', (r) => void (r.url().endsWith('/cmd/ai_brief') && sent.push(r.postDataJSON() as Record<string, unknown>)));
    const path = await workCopy(request, 'brief-asks.hwpx', `brief-ai-${width}-${theme}`);
    const before = await inspectFile(request, path);
    await openForEdit(page, theme, path);
    await command(page, '/공문');
    await expect(card(page).getByRole('heading')).toHaveText(/^기한 \d곳$/);
    await expect(aiRow(page)).toHaveText('AI로 할 일 정리하기');
    await shot(page, `card-rules-${width}-${theme}`);

    const free = await holdAnswer(page);
    const was = (await got(request, '빛글교육지원청')).length;
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await expect(sendCard(page)).toBeVisible();
    await expect(card(page)).toHaveCount(0);
    await expect(sendCard(page)).toContainText('이 글만 Claude로 보냅니다. 가리지 못한 개인정보가 있을 수 있습니다.');
    await expect(page.getByTestId('send-size')).toContainText('가림 1곳');
    await expect(bar(page)).toBeFocused();
    await apart(page, '[data-testid="send-card"]', '.bar');
    await shot(page, `send-${width}-${theme}`);
    const shown = await part(page).allTextContents();
    expect(shown.join('\n')).not.toContain(PHONE);
    expect(sent).toEqual([]);
    await readAndSend(page);

    // 기다리는 동안: 공문 카드에 그렇게 적힌다.
    await expect(aiRow(page)).toHaveText('할 일을 정리하고 있습니다. Esc로 그만둘 수 있습니다.');
    await shot(page, `waiting-${width}-${theme}`);
    expect(sent.map((s) => Object.keys(s).sort())).toEqual([['docId', 'prepId']]);
    // 나간 글에는 보인 글이 모두 들었고, 가린 번호는 없다.
    await expect.poll(async () => (await got(request, '빛글교육지원청')).length).toBe(was + 1);
    const now = await got(request, '빛글교육지원청');
    for (const line of shown) expect(now.at(-1)).toContain(line);
    expect(now.at(-1)).not.toContain(PHONE);
    free();

    await expect(card(page).getByRole('heading')).toHaveText(/^기한 \d곳 \/ 할 일 5가지$/);
    expect((await got(request, '빛글교육지원청')).length).toBe(was + 1);
    await expect(row(page, '12. 5.(토) 18:00')).toContainText('할 일 붙임 자료 제출하기');
    await expect(row(page, '12. 5.(토) 18:00')).toContainText('담당 교무부 홍길동');
    await expect(row(page, '12. 5.(토) 18:00')).toContainText('낼 곳 공문으로');
    // 규칙이 찾지 못한 기한은 그렇게 적고, 문서에 적힌 글 그대로다.
    await expect(row(page, '참가 명단 내기').locator('strong')).toHaveText('12월 넷째 주 수요일');
    await expect(row(page, '참가 명단 내기')).toContainText('AI가 고른 기한');
    // 가짜 AI가 지어낸 기한(12. 30.)은 어디에도 없다.
    await expect(row(page, '학급에 안내하기').locator('strong')).toHaveText('학급에 안내하기');
    await expect(card(page)).not.toContainText('12. 30.');
    await expect(row(page, '결과 보고서 내기')).toContainText('문서에서 근거를 찾지 못했습니다. 직접 확인하세요.');
    await expect(row(page, '12. 18.(금)')).toContainText('문서에 있는 다른 기한');
    // 요약은 바로 위의 보낸 곳·제목(문서에서 자른 글)과 달리 AI가 적은 글이라고 적는다.
    await expect(card(page).locator('.gist')).toHaveText(/^AI 요약 ./);
    await expect(card(page)).toContainText('요약과 할 일은 AI가 적었습니다. 맞는지 문서에서 확인하세요.');
    await expect(aiRow(page)).toHaveText('AI로 다시 정리하기');
    await apart(page, '[data-testid="brief-card"]', '.bar');
    await shot(page, `result-${width}-${theme}`);
    await page.keyboard.press('End');
    await shot(page, `result-end-${width}-${theme}`);
    // 문서는 고치지 않았다.
    expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
    expect(foreignRequests(urls)).toEqual([]);

    // 할 일의 자리로 간다.
    await page.keyboard.press('Home');
    for (let i = 0; i < 9 && !((await card(page).getByRole('option', { selected: true }).textContent()) ?? '').includes('학급에 안내하기'); i++) await page.keyboard.press('ArrowDown');
    await expect(page.locator('.canvas .ai-mark').first()).toBeAttached();
    await page.keyboard.press('Enter');
    await expect(card(page)).toHaveCount(0);
    await expect(editBox(page)).toBeFocused();
    await page.keyboard.type('새');
    await expect.poll(async () => (await inspectFile(request, path)).paragraphs.some((t) => /새.*안내해 주시기 바랍니다/.test(t)), { timeout: 15_000 }).toBe(true);
    // 다시 열면 보내지 않고 그대로 보인다. 문서가 바뀐 것은 말한다.
    await command(page, '/공문');
    await expect(card(page)).toContainText('요약한 뒤 문서가 바뀌었습니다.');
    await expect(row(page, '붙임 자료 제출하기')).toBeVisible();
    expect(sent).toHaveLength(1);
  });
}

test('AI 줄을 두 번 눌러도 보내는 내용 카드가 남고, 초점은 막대에 있다(폭 1440)', async ({ page, request, theme }) => {
  test.slow();
  await page.setViewportSize({ width: 1440, height: 900 });
  const path = await workCopy(request, 'brief-asks.hwpx', `brief-ai-twice-${theme}`);
  const before = await inspectFile(request, path);
  await openForEdit(page, theme, path);
  const sent: string[] = [];
  page.on('request', (r) => void (r.url().endsWith('/cmd/ai_brief') && sent.push(r.url())));
  const stays = async () => {
    await page.waitForTimeout(700);
    await expect(sendCard(page)).toBeVisible();
    await expect(card(page)).toHaveCount(0);
    await expect(bar(page)).toBeFocused();
    expect(sent).toEqual([]);
  };
  // 카드가 뜬 뒤에 온 둘째 누름은 공문 카드가 있던 자리, 이제는 종이에 떨어진다.
  await command(page, '/공문');
  const b = (await aiRow(page).boundingBox())!;
  const [x, y] = [b.x + b.width / 2, b.y + b.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.up();
  const under = await page.waitForFunction(([px, py]) => {
    const up = document.querySelector('[data-testid="send-card"]');
    return up && { paper: !!document.elementFromPoint(px, py)?.closest('.scroller') };
  }, [x, y]);
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  expect(await under.jsonValue()).toEqual({ paper: true });
  await stays();
  await page.keyboard.press('Escape');
  await expect(sendCard(page)).toHaveCount(0);
  // 카드가 뜨기 전에 둘 다 누른 것도 같다.
  await aiRow(page).dblclick();
  await expect(sendCard(page)).toBeVisible();
  await stays();
  // 한참 뒤에 종이를 누르는 것은 그만두기다.
  await page.mouse.click(x, y);
  await expect(sendCard(page)).toHaveCount(0);
  await expect(card(page)).toBeVisible();
  await aiRow(page).click();
  await readAndSend(page);
  await expect(card(page).getByRole('heading')).toContainText('할 일 5가지');
  expect(sent).toHaveLength(1);
  expect((await inspectFile(request, path)).sha256).toBe(before.sha256);
});

test('녹음이 없는 문서의 /요약: 곧바로 보낼 글이 뜨고, 돌아가기를 고르면 나가지 않는다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'brief-asks.hwpx', `brief-ai-sum-${theme}`);
  await openForEdit(page, theme, path);
  const was = (await got(request, '빛글교육지원청')).length;
  await command(page, '/요약');
  await expect(sendCard(page)).toBeVisible();
  await expect(bar(page)).toHaveValue('');
  // 카드를 부른 Enter에 이어 곧장 친 Enter로는 나가지 않는다.
  await page.keyboard.press('Enter');
  await read(page);
  await expect(sendCard(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(sendCard(page)).toHaveCount(0);
  await expect(card(page).getByRole('listbox')).toBeFocused();
  expect((await got(request, '빛글교육지원청')).length).toBe(was);
  await page.keyboard.press('Escape');
  await command(page, '/요약');
  await readAndSend(page);
  await expect(card(page).getByRole('heading')).toContainText('할 일 5가지');
  expect((await got(request, '빛글교육지원청')).length).toBe(was + 1);
});

test('기다리는 동안 문서를 고치고 다른 문서에 다녀올 수 있다. Esc는 그만두기다', async ({ page, request, theme }) => {
  test.slow();
  const path = await workCopy(request, 'brief-asks.hwpx', `brief-ai-wait-${theme}`);
  await openDocs(page, theme, [path, await workCopy(request, 'letter.hwpx', `brief-ai-wait-${theme}`)]);
  await expect(tabs(page)).toHaveCount(2);
  await tabs(page).first().click();
  await expect(editBox(page)).toBeAttached();
  let free = await holdAnswer(page);
  await command(page, '/요약');
  await readAndSend(page);
  await expect(aiRow(page)).toContainText('할 일을 정리하고 있습니다');
  await page.keyboard.press('Escape');
  await expect(notice(page)).toContainText('그만두었습니다');
  await expect(aiRow(page)).toHaveText('AI로 할 일 정리하기');
  free();
  await page.waitForTimeout(500);
  await expect(card(page).getByRole('heading')).not.toContainText('할 일');
  await page.unrouteAll({ behavior: 'ignoreErrors' });

  free = await holdAnswer(page);
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await readAndSend(page);
  await expect(aiRow(page)).toContainText('할 일을 정리하고 있습니다');
  await page.keyboard.press('Home');
  await page.keyboard.press('Enter');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('새');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs.join('\n'), { timeout: 15_000 }).toContain('새12. 5.(토)');
  await tabs(page).nth(1).click();
  free();
  await expect(notice(page)).toContainText('할 일을 정리했습니다. /공문을 치면 볼 수 있습니다.');
  await tabs(page).first().click();
  await command(page, '/공문');
  await expect(card(page).getByRole('heading')).toContainText('할 일 5가지');
  await expect(card(page)).toContainText('요약한 뒤 문서가 바뀌었습니다.');
});

test('긴 문서: 끝까지 넘겨 본 뒤에만 나가고, 끌어서 건너뛰면 나가지 않는다', async ({ page, request, theme }) => {
  test.slow();
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwpx', `brief-ai-long-${theme}`));
  const sent: string[] = [];
  page.on('request', (r) => void (r.url().endsWith('/cmd/ai_brief') && sent.push(r.url())));
  // `/요약`으로 들어가지 않는다: 녹음 시험이 같은 표본에 녹음을 남기면 그때는 녹음 요약이 열린다.
  await command(page, '/공문');
  await aiRow(page).click();
  await expect(sendCard(page)).toBeVisible();
  await expect(rest(page)).toContainText('문단 더');
  await shot(page, `send-long-${theme}`);
  // 막대를 끝까지 끈다.
  await sendCard(page).locator('.body').evaluate((e) => (e.scrollTop = e.scrollHeight));
  await expect(rest(page)).toHaveText('위에 보지 않은 글이 있습니다');
  await read(page);
  await page.keyboard.press('Enter');
  await read(page);
  expect(sent).toEqual([]);
  expect(await readAndSend(page)).toBeGreaterThan(1);
  await expect.poll(() => sent.length).toBe(1);
  await expect(card(page)).toBeVisible();
});
