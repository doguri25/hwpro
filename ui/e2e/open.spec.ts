// 문서 열기: 성공, 오류 카드(규약 문구), 빈 상태, 느린 문서 취소, CSP.
import { copyFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { REPO_ROOT, FIXTURE_DIR } from './env';
import { cmd, expect, foreignRequests, openDocs, pageGlyph, screenState, tabs, test } from './fixtures';

// 규약의 오류 문구(계획서 "명령 규약" 절의 표 그대로).
const MSG = {
  ENCRYPTED: '암호가 걸린 문서입니다. 암호를 넣어 여는 기능은 다음 판에 들어갑니다.',
  UNSUPPORTED_FORMAT: '빛글이 아직 열 수 없는 형식입니다. 지금은 hwp, hwpx, odt, 마크다운 문서를 엽니다.',
  EMPTY_FILE: '빈 파일입니다. 내용이 없어 열 수 없습니다.',
};

// 이 장면만 전체 효과로 연다: 움직이는 빛 무대가 두 테마에서 실제로 켜지는지 함께 본다. 나머지는 정지로 열어 빛의 몫을 빼고 돈다.
test('opens four-pages.hwpx and shows page 1', async ({ page, theme, guard }) => {
  await openDocs(page, theme, ['four-pages.hwpx']);
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  // 캔버스가 켜졌다(느린 기계에서는 스스로 낮춰 calm·still이 된다. css면 셰이더가 만들어지지 않은 것이다).
  await expect(page.locator('.stage')).toHaveAttribute('data-light', /^(full|calm|still)$/);
  await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
  // 첫 쪽 종이에 글자가 있다(SVG <text>).
  const paper = page.locator('.scroller .slot[data-page="0"]');
  await expect(paper.locator('svg text').first()).toBeAttached();
  expect(await paper.locator('svg text').count()).toBeGreaterThanOrEqual(1);
  await expect(page.getByRole('group', { name: '1쪽' })).toBeVisible();
  // 무대의 큰 글자와 알약.
  await expect(pageGlyph(page)).toHaveText('1/4');
  await expect(tabs(page)).toHaveCount(1);
  await expect(tabs(page).first()).toHaveAttribute('aria-selected', 'true');
  await expect(tabs(page).first()).toContainText('four-pages.hwpx');
  // 지금 문서의 알약에는 저장 상태 글이 따로 달린다(고칠 수 없는 형식이면 "보기만").
  await expect(page.getByRole('tablist').locator('button.state')).toHaveText(/저장됨|원본 그대로|보기만/);
  await expect(page.getByTestId('version')).toContainText('빛글');
  // 요청은 화면 서버와 개발 서버로만 나갔다.
  expect(foreignRequests(guard.requests())).toEqual([]);
});

test('opens the hwp variant too', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwp'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(pageGlyph(page)).toHaveText('1/4');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
});

test('opens a file with a Korean name', async ({ page, theme }) => {
  await openDocs(page, theme, ['한글 이름 문서.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(tabs(page).first()).toContainText('한글 이름 문서.hwpx');
  await expect(pageGlyph(page)).toHaveText('1/1');
});

test('the open button stays beside the tabs and asks for a file', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  // 브라우저에는 파일 창이 없어 그렇다고 알린다: 단추, 글쇠, 명령이 모두 같은 길로 간다.
  const told = page.getByText('파일 선택 창은 앱에서만 열립니다.');
  const open = page.getByRole('button', { name: '문서 열기', exact: true });
  await expect(open).toHaveText('열기');
  await open.click();
  await expect(told).toBeVisible();
  await expect(tabs(page)).toHaveCount(1);
  // 고르지 않고 닫으면 종이로 돌아온다: 바로 이어 칠 수 있다.
  await expect(page.getByRole('textbox', { name: '문서 편집' })).toBeFocused();
});

test('no document shows the welcome screen', async ({ page, theme }) => {
  await page.goto(`/?theme=${theme}&effects=plain`);
  await expect(screenState(page)).toHaveAttribute('data-state', 'empty');
  await expect(page.getByText('열린 문서가 없습니다')).toBeVisible();
  await expect(page.getByTestId('version')).toBeVisible();
  await expect(page.locator('.scroller')).toHaveCount(0);
});

test('encrypted shows error card with message', async ({ page, theme }) => {
  await openDocs(page, theme, ['encrypted.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'failed');
  const card = page.getByRole('alert');
  await expect(card).toContainText(MSG.ENCRYPTED);
  await expect(card.getByRole('heading')).toContainText('encrypted.hwpx');
  await expect(card.getByRole('heading')).toContainText('열지 못했습니다');
  await expect(card.getByRole('button', { name: /다른 문서 열기/ })).toBeVisible();
  await expect(tabs(page).first()).toContainText('열지 못함');
  // 쪽 보기와 입력 막대는 없다.
  await expect(page.locator('.scroller')).toHaveCount(0);
  // Esc는 닫기: 알약도 사라지고 처음 화면으로.
  await page.keyboard.press('Escape');
  await expect(screenState(page)).toHaveAttribute('data-state', 'empty');
  await expect(tabs(page)).toHaveCount(0);
});

test('garbage shows unsupported', async ({ page, theme }) => {
  await openDocs(page, theme, ['garbage.hwp'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'failed');
  await expect(page.getByRole('alert')).toContainText(MSG.UNSUPPORTED_FORMAT);
});

test('empty shows empty', async ({ page, theme }) => {
  await openDocs(page, theme, ['empty.hwp'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'failed');
  await expect(page.getByRole('alert')).toContainText(MSG.EMPTY_FILE);
});

test('a failed tab does not hurt the other tab', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await openDocs(page, theme, ['garbage.hwp'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'failed');
  await expect(tabs(page)).toHaveCount(2);
  await tabs(page).first().click();
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(pageGlyph(page)).toHaveText('1/4');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
});

test('cancel slow open', async ({ page, request, theme }) => {
  // 취소해도 개발 서버의 지연 훅은 SLOW_OPEN_MS가 다 갈 때까지 열기 자리(동시 2개) 하나를 쥐고 잔다(rhwp에 열기 중 취소가 없다).
  // 홀로 프로젝트가 이어서 돌면 앞 프로젝트가 남긴 자는 자리와 겹쳐 빠른 문서가 막히므로, 이 장면은 한 번(오로라)만 돈다.
  test.skip(theme !== 'aurora', '지연 훅이 자리를 쥔 채 자므로 한 번만 돈다(테마와 무관한 동작)');
  // 개발 서버(디버그 빌드)는 이름이 slow-로 시작하는 문서를 BITGEUL_TEST_OPEN_DELAY_MS만큼 늦게 연다.
  copyFileSync(join(FIXTURE_DIR, 'four-pages.hwpx'), join(FIXTURE_DIR, 'slow-four-pages.hwpx'));
  await openDocs(page, theme, ['slow-four-pages.hwpx', 'four-pages.hwpx'], { effects: 'plain' });
  // 빠른 문서는 느린 문서 때문에 막히지 않고 열린다.
  const slow = tabs(page).filter({ hasText: 'slow-four-pages.hwpx' });
  const fast = tabs(page).filter({ hasText: /^(?!.*slow-).*four-pages\.hwpx/ });
  await expect(tabs(page)).toHaveCount(2);
  await expect
    .poll(async () => (await cmd<{ name: string; status: { state: string } }[]>(request, 'doc_list')).find((d) => d.name === 'four-pages.hwpx')?.status.state)
    .toBe('ready');
  await expect(fast).not.toContainText('여는 중');
  await expect(slow).toContainText('여는 중');
  // 느린 문서 쪽으로 가면 2초 뒤에 여는 중 카드가 뜬다(그 전에는 아무것도 없다).
  await slow.click();
  await expect(screenState(page)).toHaveAttribute('data-state', 'opening');
  const card = page.locator('section[aria-label="문서 여는 중"]');
  await expect(card).toBeVisible({ timeout: 10_000 });
  await expect(card).toContainText('큰 문서를 여는 중입니다');
  await expect(card.getByRole('button', { name: /취소/ })).toBeVisible();
  // 취소(Esc): 알약이 바로 사라지고, 다른 문서는 그대로 열려 그려진다.
  await page.keyboard.press('Escape');
  await expect(tabs(page)).toHaveCount(1);
  await expect(card).toHaveCount(0);
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  await expect(pageGlyph(page)).toHaveText('1/4');
  // 서버에도 남지 않는다.
  const docs = await cmd<{ name: string }[]>(request, 'doc_list');
  expect(docs.map((d) => d.name)).toEqual(['four-pages.hwpx']);
});

test('CSP header matches the app CSP and blocks inline script', async ({ page, theme, guard }) => {
  const res = await page.goto(`/?theme=${theme}&effects=plain`);
  const header = res!.headers()['content-security-policy'];
  expect(header, '브라우저 길에도 CSP 머리가 붙어야 한다').toBeTruthy();

  // 앱(Tauri)의 CSP와 connect-src 말고는 같아야 한다. connect-src는 앱 것을 모두 포함해야 한다.
  const conf = JSON.parse(readFileSync(join(REPO_ROOT, 'src-tauri/tauri.conf.json'), 'utf8'));
  const parse = (s: string) => new Map(s.split(';').map((d) => d.trim()).filter(Boolean).map((d) => { const [k, ...v] = d.split(/\s+/); return [k, v] as const; }));
  const web = parse(header);
  const app = parse(conf.app.security.csp);
  expect([...web.keys()].sort()).toEqual([...app.keys()].sort());
  for (const [k, v] of app) {
    if (k === 'connect-src') expect(web.get(k)).toEqual(expect.arrayContaining(v));
    else expect(web.get(k), k).toEqual(v);
  }

  // 시험이 헛돌지 않게: 인라인 스크립트는 정말 막히고, 위반이 잡힌다.
  await page.evaluate(() => {
    const s = document.createElement('script');
    s.textContent = 'window.__ran = true';
    document.body.append(s);
  });
  expect(await page.evaluate(() => (window as unknown as { __ran?: boolean }).__ran)).toBeUndefined();
  await expect.poll(async () => (await guard.drainCsp()).length).toBeGreaterThan(0);
});
