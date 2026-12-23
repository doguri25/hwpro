// 녹음 패널(첫 바퀴 E3a) 연기 한 장면: 문서 → `/녹음` → 패널이 뜨고 지난 시간이 늘어남 → 멈추기 → "녹음을 저장했습니다".
// 요약(E3b) 두 장면: 멈추기 → 요약하기 → 카드 → 문서에 넣기 → 되돌리기 한 번, 그리고 녹음한 탭을 닫아도 패널이 남아 멈추고
// 다른 탭(마크다운)에 넣을 수 있음. AI는 개발 서버의 가짜 제공자(`BITGEUL_AI_FAKE=1`)가 늘 같은 요약을 준다.
// 개발 서버는 사인파 원천에 가짜 전사기(`BITGEUL_STT_FAKE=1`)라 마이크와 모델 없이 된다. 첫 줄은 5초 조각이 찬 뒤에 온다.
// `BITGEUL_SHOT_DIR`가 있으면 패널이 뜬 화면을 남긴다.
import type { Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { FIXTURE_DIR } from './env';
import { clickGlyph, cmd, editBox, expect, inspectFile, openDocs, openForEdit, paperSvg, paperText, tabs, test, workCopy } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const recPanel = (page: Page) => page.getByRole('region', { name: '녹음', exact: true });
const sumCard = (page: Page) => page.getByTestId('summary-card');
const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};

// 실패한 장면이 녹음을 켠 채 끝나면 뒤의 녹음 장면이 모두 막힌다.
test.afterEach(async ({ request }) => {
  await cmd(request, 'rec_stop', {}).catch(() => {});
});

test('record_start_panel_stop', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `rec-${theme}`);
  await openForEdit(page, theme, path);

  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  await expect(panel).toBeVisible();
  await expect(panel.getByTestId('rec-consent')).toHaveText(
    '녹음은 이 컴퓨터에만 저장됩니다. 소리는 밖으로 보내지 않습니다. 참석자에게 녹음 사실을 알리세요. 내가 참여하지 않은 다른 사람들의 대화를 몰래 녹음하면 처벌받을 수 있습니다.',
  );
  await expect(page.getByTestId('rec-chip')).toContainText('녹음 중');
  // 지난 시간이 늘어난다(1초마다 받는다).
  await expect(panel.getByTestId('rec-clock')).not.toHaveText('00:00');
  // 빛 무대를 켜면 녹음 중에만 목소리 크기를 묻는다(사인파 0.3 → 약 0.92).
  const asked = page.waitForResponse('**/cmd/rec_level');
  await page.evaluate(() => (document.documentElement.dataset.effects = 'full'));
  expect((await (await asked).json()).level).toBeGreaterThan(0.8);
  await page.evaluate(() => (document.documentElement.dataset.effects = 'plain'));
  // 받아 적은 첫 줄(5초 조각 하나가 찬 뒤).
  await expect(panel.locator('.line').first()).toBeVisible({ timeout: 20_000 });
  await expect(panel.locator('.line').first()).toContainText('회의를 시작하겠습니다.');
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/rec-panel-${theme}.png` });

  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toContainText('녹음을 저장했습니다');
  await expect(page.getByTestId('rec-chip')).toHaveCount(0);
  await panel.getByRole('button', { name: /닫기/ }).click();
  await expect(panel).toBeHidden();
});

/** 가짜 제공자의 요약이 문서에 들어가는 꼴(근거 없는 할 일 "회의실 다시 알아보기"는 빠진다). */
const INSERTED = [
  '요약',
  '다음 주 발표를 어떻게 준비할지 이야기했습니다.',
  '결정 사항',
  '- 발표 자료는 한 사람이 모아서 정리한다',
  '할 일',
  '- 발표 자료 초안 만들기 (담당: 총무, 기한: 금요일)',
];

test('record_transcribe_summarize_insert', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `sum-${theme}`);
  const before = (await inspectFile(request, path)).paragraphs;
  expect(before[0].startsWith('빛글')).toBe(true);
  await openForEdit(page, theme, path);
  // 문단 가운데에 커서를 둔다: 요약은 그 문단을 가르지 않고 뒤에 들어가야 한다.
  await clickGlyph(page, '빛');
  await expect(editBox(page)).toBeFocused();

  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  await expect(panel.locator('.line').nth(1)).toBeVisible({ timeout: 30_000 }); // 두 줄(5초 조각 둘)
  // 녹음 중에는 요약할 수 없다.
  await expect(panel.getByRole('button', { name: '요약하기' })).toHaveCount(0);

  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();
  await expect(panel.getByTestId('summary-notice')).toContainText('받아 적은 글만 AI로 보냅니다.');
  await expect(panel.getByRole('button', { name: '요약하기' })).toBeFocused();
  await shot(page, `summary-before-${theme}`);
  await page.keyboard.press('Enter');

  const card = sumCard(page);
  await expect(card).toHaveAttribute('data-phase', 'shown');
  await expect(card).toContainText('담당: 총무, 기한: 금요일');
  await expect(card.locator('li').last()).toContainText('근거를 찾지 못함');
  await expect(card.getByTestId('summary-skip')).toHaveText('근거를 찾지 못한 항목 1개는 넣지 않습니다.');
  await expect(card.getByRole('button', { name: '문서에 넣기' })).toBeFocused();
  // 카드와 패널은 함께 떠도 겹치지 않는다.
  const [c, p] = [(await card.boundingBox())!, (await panel.boundingBox())!];
  expect(c.y + c.height).toBeLessThanOrEqual(p.y);
  await shot(page, `summary-card-${theme}`);
  // 근거 시각을 누르면 패널의 그 줄이 밝아진다.
  await card.locator('button.src').first().click();
  await expect(panel.locator('.line.lit')).toHaveCount(1);

  await card.getByRole('button', { name: '문서에 넣기' }).click();
  await expect(card).toBeHidden();
  const squash = (t: string) => t.replace(/\s+/g, '');
  await expect.poll(async () => squash(await paperText(page))).toContain(squash(INSERTED.join('')));
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual([before[0], ...INSERTED, ...before.slice(1)]);
  await shot(page, `summary-inserted-${theme}`);

  // 되돌리기 한 번에 모두 사라진다.
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Control+z');
  await expect.poll(async () => (await inspectFile(request, path)).paragraphs).toEqual(before);
  expect(squash(await paperText(page))).not.toContain('결정사항');
});

test('record_survives_tab_close_then_summary_into_markdown', async ({ page, request, theme }) => {
  const rec = await workCopy(request, 'four-pages.hwpx', `sumtab-${theme}`);
  const md = await workCopy(request, 'md-sample.md', `sumtab-md-${theme}`);
  const bytes = () => readFileSync(join(FIXTURE_DIR, md)).toString('utf8');
  const before = bytes();
  await openDocs(page, theme, [md, rec], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  const name = (p: string) => p.split('/').at(-1)!;
  await page.getByRole('tab', { name: new RegExp(name(rec).replaceAll('.', '\\.')) }).click();
  await expect(editBox(page)).toBeAttached();
  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  await expect(panel.locator('.line').first()).toBeVisible({ timeout: 20_000 });

  // 녹음한 문서의 탭을 닫아도 녹음은 이어지고 패널에서 멈출 수 있다.
  await page.getByRole('button', { name: `${name(rec)} 닫기` }).click();
  await expect(tabs(page)).toHaveCount(1);
  await expect(panel.locator('.line').nth(1)).toBeVisible({ timeout: 20_000 });
  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();

  await panel.getByRole('button', { name: '요약하기' }).click();
  const card = sumCard(page);
  await expect(card).toHaveAttribute('data-phase', 'shown');
  // 마크다운에서는 커서가 있던 문단 뒤에 갈래 이름은 제목 2, 항목은 글머리 목록으로 들어가고 나머지 바이트는 그대로다.
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await clickGlyph(page, '권');
  await card.getByRole('button', { name: '문서에 넣기' }).click();
  await expect(card).toBeHidden();
  const list = await cmd<{ docId: string }[]>(request, 'doc_list');
  expect(list).toHaveLength(1);
  await cmd(request, 'doc_flush', { docId: list[0].docId });
  const [head, tail] = before.split('책 한 권입니다.');
  const [title, text, decisions, decision, todos, todo] = INSERTED;
  const added = [`## ${title}`, text, `## ${decisions}`, decision, `## ${todos}`, todo].join('\n\n');
  // 바로 뒤가 글머리 목록이라 넣은 마지막 항목과 한 목록이 된다(빈 줄 하나가 줄바꿈 하나로).
  await expect.poll(bytes).toBe(`${head}책 한 권입니다.\n\n${added}${tail.replace(/^\n\n- /, '\n- ')}`);
  await page.keyboard.press('Control+z');
  await cmd(request, 'doc_flush', { docId: list[0].docId });
  await expect.poll(bytes).toBe(before);
});

// H1: 받아 적은 줄을 누르면 그 줄 시작에서 조금 앞부터 소리가 나고 줄이 밝아지며, Esc로 멈춘다(패널은 남는다).
test('record_line_press_plays_then_esc_stops', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `play-${theme}`);
  await openForEdit(page, theme, path);
  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  await expect(panel.locator('.line').first()).toBeVisible({ timeout: 20_000 });
  // 녹음 중에는 줄을 누를 수 없다.
  await expect(panel.locator('button.line').first()).toBeDisabled();
  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();
  await expect(panel.getByTestId('rec-finishing')).toHaveCount(0, { timeout: 30_000 });

  const line = panel.locator('button.line').first();
  await expect(line).toBeEnabled();
  const asked = page.waitForResponse('**/cmd/rec_audio');
  await line.click();
  const chunk = await (await asked).json();
  expect(chunk.ms).toBeGreaterThan(0);
  expect(chunk.fromMs).toBe(0); // 첫 줄은 맨 앞에서 시작한다(0.3초 앞은 0으로 자른다)
  await expect(line).toHaveAttribute('aria-current', 'true');
  await expect(page.getByText('소리를 틀지 못했습니다.')).toHaveCount(0);
  await page.evaluate(() => (document.documentElement.dataset.effects = 'full'));
  await shot(page, `rec-play-${theme}`);

  await page.keyboard.press('Escape');
  await expect(line).not.toHaveAttribute('aria-current', 'true');
  await expect(panel).toBeVisible();
  await page.evaluate(() => (document.documentElement.dataset.effects = 'plain'));
});

// 둘째 판: 입력 막대의 단추 한 번으로 시작하고 멈춘다. 글을 치는 도중(한글 조합 중)에 눌러도 이어 써진다.
test('record_button_while_typing', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `recbtn-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '빛');
  await expect(editBox(page)).toBeFocused();
  const cdp = await page.context().newCDPSession(page);
  const compose = (text: string) => cdp.send('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length });
  await page.keyboard.type('123');
  await compose('회');

  await page.getByRole('button', { name: '녹음 시작' }).click();
  await expect(page.getByTestId('rec-chip')).toContainText('녹음 중');
  await expect(recPanel(page)).toBeVisible();
  await expect(editBox(page)).toBeFocused();
  await cdp.send('Input.insertText', { text: '회' });
  await page.keyboard.type('456');
  await expect.poll(async () => (await paperText(page)).replace(/\s+/g, '')).toContain('123회456');
  await expect(page.getByTestId('voice-ring')).toBeAttached();

  await page.getByRole('button', { name: '녹음 멈추기' }).click();
  await expect(recPanel(page).getByTestId('rec-saved')).toBeVisible();
  await expect(page.getByTestId('rec-chip')).toHaveCount(0);
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('789');
  await expect.poll(async () => (await paperText(page)).replace(/\s+/g, '')).toContain('123회456789');
});

test('record_from_welcome_then_insert_transcript', async ({ page, request, theme }) => {
  await page.goto(`/?theme=${theme}&effects=plain`);
  await page.getByRole('button', { name: '녹음하며 회의록 쓰기' }).click();
  await expect(tabs(page)).toHaveCount(1);
  const panel = recPanel(page);
  await expect(page.getByTestId('rec-chip')).toContainText('녹음 중');
  // 새 문서의 종이에 초점이 가 바로 쓸 수 있다.
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('회의록');
  await expect(panel.locator('.line').first()).toBeVisible({ timeout: 20_000 });
  await page.getByRole('button', { name: '녹음 멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();
  await expect(panel.getByTestId('rec-finishing')).toHaveCount(0, { timeout: 30_000 });
  const lines = await panel.locator('.line .x').allTextContents();
  await panel.getByRole('button', { name: '글 넣기' }).click();
  await expect(page.locator('p.note.glass')).toContainText('받아 적은 글을 문서에 넣었습니다.');
  const squash = (t: string) => t.replace(/\s+/g, '');
  await expect.poll(async () => squash(await paperText(page))).toBe(squash(['회의록', ...lines].join('')));
  await page.keyboard.press('Control+z');
  await expect.poll(async () => squash(await paperText(page))).toBe('회의록');
});

/** 여러 녹음이 있는 목록의 화면 길(글쇠·초점·자리). 답은 지어 준다. 진짜 핵심부로는 아래 장면이 본다. */
test('past_recordings_open_read_and_delete', async ({ page, request, theme }) => {
  const answer = (name: string, reply: (args: { recId?: string; docId?: string }) => unknown) =>
    page.route(`**/cmd/${name}`, async (route) => {
      await route.fulfill({ status: 200, contentType: 'application/json', headers: { 'access-control-allow-origin': '*' }, body: JSON.stringify(reply(JSON.parse(route.request().postData() || '{}') ?? {})) });
    });
  const item = (recId: string, daysAgo: number, firstText: string) => ({
    recId, startedAtMs: Date.now() - daysAgo * 86_400_000, ms: 95_000, hasTranscript: firstText !== '', hasSummary: false, firstText, mine: false,
  });
  let mine = [item('m1', 1, '지난 회의의 첫 줄입니다.'), item('m2', 2, '')];
  const others = [item('o1', 9, '다른 문서의 회의입니다.')];
  const lines = Array.from({ length: 40 }, (_, i) => ({ startMs: i * 2000, endMs: i * 2000 + 1900, text: i === 0 ? '지난 회의의 첫 줄입니다.' : `${i + 1}번째로 말한 줄입니다.` }));
  await answer('rec_list', (a) => (a.docId ? mine.map((r) => ({ ...r, mine: true })) : [...mine, ...others]));
  await answer('rec_open', (a) => ({ item: [...mine, ...others].find((r) => r.recId === a.recId), lines }));
  const deleted: unknown[] = [];
  await answer('rec_delete', (a) => {
    deleted.push(a.recId);
    mine = mine.filter((r) => r.recId !== a.recId);
    return {};
  });
  const path = await workCopy(request, 'four-pages.hwpx', `recpast-${theme}`);
  await openForEdit(page, theme, path);

  await bar(page).fill('/녹음목록');
  await bar(page).press('Enter');
  const list = page.getByTestId('rec-list');
  await expect(list.getByRole('heading', { level: 3 })).toHaveText(['이 문서의 녹음', '다른 녹음']);
  const items = list.locator('button.item');
  await expect(items).toHaveCount(3);
  await expect(items.first()).toBeFocused();

  // Enter로 연다. 긴 글이어도 처음부터 보이고, 첫 줄에 초점이 있다.
  await page.keyboard.press('Enter');
  await expect(list).toBeHidden();
  const panel = recPanel(page);
  const first = panel.locator('button.line').first();
  await expect(first).toBeFocused();
  await expect(first).toBeInViewport({ ratio: 1 });
  await expect(panel.getByRole('button', { name: '요약하기' })).toBeVisible();
  await expect(panel.getByRole('button', { name: '글 넣기' })).toBeVisible();
  await shot(page, `rec-past-${theme}`);

  // 목록으로 돌아가 지운다: Delete는 묻기만 하고, 한 번 더 눌러야 지운다.
  await panel.getByRole('button', { name: '지난 녹음' }).click();
  await expect(items.first()).toBeFocused();
  await page.keyboard.press('Delete');
  await expect(list.getByRole('button', { name: '정말 지우기' })).toBeFocused();
  expect(deleted).toEqual([]);
  await page.keyboard.press('Enter');
  await expect(items).toHaveCount(2);
  expect(deleted).toEqual(['m1']);
  await expect(items.first()).toBeFocused();

  // Esc로 닫으면 종이로 돌아가고, 지운 녹음의 패널은 다시 뜨지 않는다.
  await page.keyboard.press('Escape');
  await expect(list).toBeHidden();
  await expect(panel).toBeHidden();
  await expect(editBox(page)).toBeFocused();
});

// 지난 녹음을 지어낸 답 없이 끝까지: 진짜 녹음 → 목록에서 열기 → 지우기 → 핵심부에도 남지 않는다.
test('past_recording_from_the_real_store', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'four-pages.hwpx', `recreal-${theme}`);
  await openForEdit(page, theme, path);
  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  await expect(panel.locator('.line').first()).toBeVisible({ timeout: 20_000 });
  await page.getByRole('button', { name: '녹음 멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();
  await expect(panel.getByTestId('rec-finishing')).toHaveCount(0, { timeout: 30_000 });
  const said = await panel.locator('.line .x').allTextContents();
  await panel.getByRole('button', { name: /닫기/ }).click();

  const [{ docId }] = await cmd<{ docId: string }[]>(request, 'doc_list');
  const [mine] = await cmd<{ recId: string }[]>(request, 'rec_list', { docId });
  await bar(page).fill('/녹음목록');
  await bar(page).press('Enter');
  const list = page.getByTestId('rec-list');
  await expect(list.locator('button.item').first()).toBeFocused();
  await expect(list.locator('button.item').first()).toContainText(said[0].slice(0, 10));
  await page.keyboard.press('Enter');
  await expect(list).toBeHidden();
  await expect(panel.locator('.line .x')).toHaveText(said);

  await panel.getByRole('button', { name: '지난 녹음' }).click();
  await expect(list.locator('button.item').first()).toBeFocused();
  await page.keyboard.press('Delete');
  await page.keyboard.press('Enter');
  // 같은 견본을 쓰는 다른 장면의 녹음은 남아 있을 수 있다(녹음은 받은 원본의 내용으로 문서에 이어진다).
  for (const ask of [{}, { docId }]) {
    await expect.poll(async () => (await cmd<{ recId: string }[]>(request, 'rec_list', ask)).map((r) => r.recId)).not.toContain(mine.recId);
  }
});

// 문서 없이도: 첫 화면의 "지난 녹음"에서 열어 글을 넣으면 새 문서가 생기고 거기에 들어간다.
test('past_recording_from_welcome_into_a_new_document', async ({ page, request, theme }) => {
  const doc = await cmd<{ docId: string }>(request, 'doc_new', {});
  await expect.poll(async () => (await cmd<{ status: { state: string } }[]>(request, 'doc_list'))[0]?.status.state).toBe('ready');
  await cmd(request, 'rec_start', { docId: doc.docId });
  await expect.poll(async () => (await cmd<{ lines: unknown[] }>(request, 'rec_status', {})).lines.length, { timeout: 20_000 }).toBeGreaterThan(0);
  const { recId } = await cmd<{ recId: string }>(request, 'rec_stop');
  await expect.poll(async () => (await cmd<{ transcribing: boolean }>(request, 'rec_status', {})).transcribing).toBe(false);
  await cmd(request, 'doc_discard', { docId: doc.docId });

  await page.goto(`/?theme=${theme}&effects=plain`);
  const past = page.getByRole('button', { name: /^지난 녹음 \d+개$/ });
  await expect(past).toBeInViewport({ ratio: 1 });
  await shot(page, `welcome-past-${theme}`);
  await past.click();
  const first = page.getByTestId('rec-list').locator('button.item').first();
  await expect(first).toBeFocused();
  // Esc로 닫으면 초점이 단추로 돌아온다.
  await page.keyboard.press('Escape');
  await expect(past).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(first).toHaveAttribute('data-rec', recId);
  await expect(first).toBeFocused();
  await page.keyboard.press('Enter');
  const panel = recPanel(page);
  await expect(panel.locator('.line').first()).toBeVisible();
  const lines = await panel.locator('.line .x').allTextContents();
  await panel.getByRole('button', { name: '글 넣기' }).click();
  await expect(tabs(page)).toHaveCount(1);
  const squash = (t: string) => t.replace(/\s+/g, '');
  await expect.poll(async () => squash(await paperText(page))).toBe(squash(lines.join('')));
});

// 음성 모델 이어 받기(R3a). 개발 서버의 가짜 전사기는 모델 없이도 되므로, 모델 상태만 여기서 지어 화면 길을 본다
// (받기·이어 받기 자체는 핵심부 `tests/stt.rs`와 개발 서버 시험이 본다).
test('record_model_download_stops_and_resumes', async ({ page, request, theme }) => {
  const bytes = 574_041_195;
  const model = { present: false, bytes, received: 0, kept: 0, downloading: false, available: true, error: null as string | null };
  const answer = (change: Partial<typeof model> = {}) => Object.assign(model, change);
  await page.route('**/cmd/model_status', (r) => r.fulfill({ json: model }));
  await page.route('**/cmd/model_download', (r) => r.fulfill({ json: answer({ downloading: true, received: model.kept, kept: 0, error: null }) }));
  await page.route('**/cmd/model_cancel', (r) => r.fulfill({ json: answer({ downloading: false, kept: model.received, received: 0 }) }));
  await page.route('**/cmd/rec_status', async (r) => {
    const real = await r.fetch();
    const body = await real.json();
    await r.fulfill({ response: real, json: model.present ? body : { ...body, stage: 'off', lines: [] } });
  });

  const path = await workCopy(request, 'four-pages.hwpx', `model-${theme}`);
  await openForEdit(page, theme, path);
  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  const card = panel.getByTestId('rec-model');
  await card.getByRole('button', { name: '받기', exact: true }).click();
  // 누른 요청이 답을 받은 뒤에 바꾼다. 먼저 바꾸면 늦게 온 요청의 답이 0으로 덮는다.
  const stop = card.getByRole('button', { name: '받기 멈추기' });
  await expect(stop).toBeVisible();
  answer({ received: Math.round(bytes * 0.6) });
  await expect(card.getByRole('progressbar')).toHaveAttribute('aria-valuenow', /^(59|60)$/);
  await shot(page, `model-downloading-${theme}`);

  await stop.click();
  const resume = card.getByRole('button', { name: '이어 받기 · 219MB 남음' });
  await expect(resume).toBeVisible();
  await shot(page, `model-stopped-${theme}`);

  // 끊겨서 실패해도 같은 단추다.
  await resume.click();
  await expect(stop).toBeVisible();
  answer({ downloading: false, received: 0, kept: Math.round(bytes * 0.6), error: 'MODEL_DOWNLOAD_FAILED' });
  await expect(card.getByRole('status')).toContainText('음성 모델을 받지 못했습니다.');
  await expect(resume).toBeVisible();
  await shot(page, `model-failed-${theme}`);

  await resume.click();
  await expect(card.getByRole('progressbar')).toHaveAttribute('aria-valuenow', /^(59|60)$/);
  answer({ present: true, downloading: false, received: 0 });
  await expect(card).toHaveCount(0);
  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();

  // 설정의 모델 줄도 같은 글이다.
  answer({ present: false, kept: Math.round(bytes * 0.6) });
  await bar(page).fill('/음성모델');
  await bar(page).press('Enter');
  const section = page.getByTestId('model-section');
  await expect(section.getByRole('button', { name: /이어 받기 · 219MB 남음/ })).toBeVisible();
  await shot(page, `model-settings-${theme}`);
});

// R3b: 지난 녹음의 줄을 두 번 눌러 고치면 다른 줄의 같은 낱말도 바뀌고, 되돌리면 방금 고친 곳만 남는다. 낱말 목록은 누를 때만 는다.
test('record_line_edit_spreads_undoes_and_keeps_word', async ({ page, request, theme }) => {
  await cmd(request, 'rec_words_set', { words: ['늘봄학교'] });
  const path = await workCopy(request, 'four-pages.hwpx', `recedit-${theme}`);
  await openForEdit(page, theme, path);
  await bar(page).fill('/녹음');
  await bar(page).press('Enter');
  const panel = recPanel(page);
  await expect(panel.locator('.line').nth(1)).toBeVisible({ timeout: 20_000 });
  // 받아 적는 중에는 고칠 수 없다(핵심부도 거절한다).
  await expect(panel.locator('button.line').first()).toBeDisabled();
  await panel.getByRole('button', { name: '멈추기' }).click();
  await expect(panel.getByTestId('rec-saved')).toBeVisible();
  await expect(panel.getByTestId('rec-finishing')).toHaveCount(0, { timeout: 30_000 });
  await panel.getByRole('button', { name: /닫기/ }).click();

  // 가짜 전사기는 늘 같은 글을 내므로 잘못 받아 적은 낱말을 심어 둔다.
  const [{ docId }] = await cmd<{ docId: string }[]>(request, 'doc_list');
  const [{ recId }] = await cmd<{ recId: string }[]>(request, 'rec_list', { docId });
  type Lines = { lines: { text: string }[] };
  const heard = (await cmd<Lines>(request, 'rec_open', { recId })).lines.map((l) => l.text);
  const wrong = heard.map((t, i) => (i === 0 ? `행전실에서 ${t}` : i === 1 ? `${t.slice(0, 3)} 행전실과 정한 ${t.slice(4)}` : t));
  await cmd(request, 'rec_edit', { recId, edits: wrong.map((text, line) => ({ line, was: heard[line], text })), spread: false });
  const right = wrong.map((t) => t.replace('행전실', '행정실'));
  const stored = async () => (await cmd<Lines>(request, 'rec_open', { recId })).lines.map((l) => l.text);

  await bar(page).fill('/녹음목록');
  await bar(page).press('Enter');
  await expect(page.getByTestId('rec-list').locator('button.item').first()).toBeFocused();
  await page.keyboard.press('Enter');
  const texts = panel.locator('.line .x');
  await expect(texts).toHaveText(wrong);

  // 한 번 누르면 듣기, 두 번 누르면 소리 없이 고치기. 누른 글자 자리에 커서가 선다.
  let played = 0;
  page.on('request', (r) => void (r.url().endsWith('/cmd/rec_audio') && played++));
  const x = (await texts.first().boundingBox())!;
  await page.mouse.dblclick(x.x + 27, x.y + 10);
  const field = panel.getByRole('textbox', { name: /줄 고치기/ });
  await expect(field).toBeFocused();
  expect(await field.evaluate((t: HTMLTextAreaElement) => t.selectionStart)).toBe(2);
  await page.keyboard.press('Backspace');
  await page.keyboard.type('정');
  await shot(page, `r3b-edit-${theme}`);
  await field.press('Enter');
  await expect(texts).toHaveText(right);
  const note = panel.getByTestId('rec-fix');
  await expect(note.getByRole('status')).toHaveText("'행전실' 2곳을 '행정실'로 고쳤습니다");
  await expect(panel.locator('button.line').first()).toBeFocused();
  await expect(note.getByRole('button', { name: '낱말 목록에 넣기' })).toBeVisible();
  await shot(page, `r3b-fix-${theme}`);
  expect(played, '두 번 누르기는 소리를 켜지 않는다').toBe(0);
  expect(await stored()).toEqual(right);

  await note.getByRole('button', { name: '낱말 목록에 넣기' }).click();
  await expect(note.getByRole('status')).toContainText('낱말 목록에 넣었습니다');
  await note.getByRole('button', { name: '되돌리기' }).click();
  await expect(texts).toHaveText([right[0], ...wrong.slice(1)]);
  await expect(note).toHaveCount(0);
  await expect.poll(stored).toEqual([right[0], ...wrong.slice(1)]);

  // `/낱말`: 적으면 단추 없이 저장된다.
  await bar(page).fill('/낱말');
  await bar(page).press('Enter');
  const words = page.getByRole('textbox', { name: '자주 나오는 낱말' });
  await expect(words).toBeFocused();
  await expect(words).toHaveValue('늘봄학교\n행정실');
  await words.press('Control+End');
  await page.keyboard.type('\n김가온');
  await expect.poll(async () => (await cmd<{ words: string[] }>(request, 'rec_words')).words).toEqual(['늘봄학교', '행정실', '김가온']);
  await shot(page, `r3b-words-${theme}`);
  await cmd(request, 'rec_words_set', { words: [] });
});
