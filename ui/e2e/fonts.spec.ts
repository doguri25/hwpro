// 문서 글꼴: 쪽 SVG 글자가 쓰는 글꼴 목록에 실은 글꼴(Pretendard·Batang·Gulim·GulimChe·Dotum)이 있고,
// 그 가운데 하나가 loaded 상태가 되며, 글꼴 요청은 화면과 같은 origin으로만 나간다.
import type { Page } from '@playwright/test';
import { clickGlyph, editBox, expect, foreignRequests, notice, openDocs, openForEdit, savedFormat, screenState, test, workCopy } from './fixtures';
import { WEB_URL } from './env';

const SHIPPED = ['Pretendard', 'Batang', 'Gulim', 'GulimChe', 'Dotum'];

test('page text uses a shipped font that loads from the same origin', async ({ page, theme, guard }) => {
  const fontUrls: string[] = [];
  page.on('request', (r) => {
    if (r.resourceType() === 'font') fontUrls.push(r.url());
  });

  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  const text = page.locator('.scroller .slot[data-page="0"] svg text').first();
  await expect(text).toBeAttached();

  // 쪽 SVG 글자들의 font-family 목록(첫 이름들)과 그 안에 든 실은 글꼴.
  const info = await page.evaluate((shipped) => {
    const stacks = new Set<string>();
    for (const t of document.querySelectorAll('.scroller .slot[data-page="0"] svg text')) {
      stacks.add(getComputedStyle(t).fontFamily);
    }
    const names = (s: string) => s.split(',').map((x) => x.trim().replace(/^["']|["']$/g, ''));
    const all = [...stacks].map(names);
    return { stacks: [...stacks], used: shipped.filter((f) => all.some((n) => n.includes(f))), all };
  }, SHIPPED);
  expect(info.stacks.length).toBeGreaterThan(0);
  expect(info.used.length, `글꼴 목록에 실은 글꼴이 하나도 없다: ${info.stacks.join(' | ')}`).toBeGreaterThan(0);

  // 실은 글꼴보다 앞서는 이름 가운데 이 기계에 실제로 있는 시스템 글꼴이 있으면, 브라우저가 그것을 쓰고
  // 실은 글꼴은 읽히지 않는다. 그런 기계에서는 이 장면의 loaded 확인이 뜻이 없어 건너뛴다.
  const shadowed = await page.evaluate(({ all, shipped }) => {
    const probe = '가나다라마바사 ABC 123';
    const width = (family: string) => {
      const s = document.createElement('span');
      s.textContent = probe;
      s.style.cssText = `position:absolute;visibility:hidden;white-space:nowrap;font-size:40px;font-family:${family}`;
      document.body.append(s);
      const w = s.getBoundingClientRect().width;
      s.remove();
      return w;
    };
    const baseSerif = width('serif');
    const baseMono = width('monospace');
    const local = (name: string) => width(`"${name}", serif`) !== baseSerif || width(`"${name}", monospace`) !== baseMono;
    const out: string[] = [];
    for (const names of all) {
      for (const n of names) {
        if (shipped.includes(n)) break;
        if (!['serif', 'sans-serif', 'monospace'].includes(n) && local(n)) out.push(n);
      }
    }
    return out;
  }, { all: info.all, shipped: SHIPPED });
  test.skip(shadowed.length > 0, `시스템 글꼴이 앞선다: ${[...new Set(shadowed)].join(', ')}`);

  // 처음 쓰일 때 읽힌다: 첫 쪽이 붙은 뒤 얼마 안 있어 loaded.
  await expect
    .poll(
      () =>
        page.evaluate((shipped) => [...document.fonts].filter((f) => shipped.includes(f.family.replace(/^["']|["']$/g, '')) && f.status === 'loaded').map((f) => f.family), SHIPPED),
      { message: '실은 글꼴 가운데 loaded가 하나는 있어야 한다', timeout: 15_000 },
    )
    .not.toHaveLength(0);
  const loaded = await page.evaluate((shipped) => [...document.fonts].filter((f) => f.status === 'loaded').map((f) => f.family.replace(/^["']|["']$/g, '')).filter((f) => shipped.includes(f)), SHIPPED);
  // 실은 글꼴 가운데 목록에 있던 것만 읽힌다(안 쓰는 글꼴은 읽지 않는다).
  for (const f of loaded) expect(info.used, `${f}가 쓰이지 않는데 읽혔다`).toContain(f);
  expect(fontUrls.some((u) => /docfonts|Pretendard/.test(u)), `실은 문서 글꼴 파일 요청이 없다: ${fontUrls.join(' ')}`).toBe(true);
  for (const u of fontUrls) expect(u.startsWith(WEB_URL + '/'), `글꼴 요청이 다른 origin으로: ${u}`).toBe(true);
  expect(foreignRequests(guard.requests())).toEqual([]);
});

const bar = (page: Page) => page.locator('input[aria-label="입력 막대"]');
const rows = (page: Page) => page.getByTestId('command-list').getByRole('option');

test('글꼴 목록은 이름마다 제 글꼴로 보이고, 고르면 종이의 글이 그 글꼴로 바뀐다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'format.hwp', `fonts-pick-${theme}`);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '첫', { side: 'before' });
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+End');
  await expect(page.locator('.overlay .sel').first()).toBeAttached();
  // 글을 고르면 뜨는 글자 도구의 '글꼴'이 목록을 부른다.
  await page.getByRole('toolbar', { name: '글자 도구' }).locator('[data-id="font"]').click();
  await expect(bar(page)).toHaveValue('/글꼴 ');
  const row = (name: string) => rows(page).filter({ has: page.getByText(name, { exact: true }) });
  for (const name of ['궁서', '나눔고딕', '나눔명조', '고운바탕', '고운돋움']) {
    await expect(row(name)).toHaveCount(1);
    await expect(row(name)).not.toContainText('이 컴퓨터에 없어');
    expect(await row(name).getByText(name, { exact: true }).evaluate((el) => getComputedStyle(el).fontFamily)).toMatch(new RegExp(`^["']?${name}`));
  }
  if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/fonts-list-${theme}.png` });
  await row('나눔명조').click();
  await expect(notice(page)).toHaveText('글꼴 나눔명조');
  const P0 = { start: { para: 0, offset: 0 }, end: { para: 0, offset: 6 } };
  await expect.poll(async () => (await savedFormat(request, path, P0.start, P0.end)).chars?.font).toBe('나눔명조');
  await expect
    .poll(() => page.evaluate(() => [...document.fonts].filter((f) => f.status === 'loaded').map((f) => f.family.replace(/^["']|["']$/g, ''))))
    .toContain('나눔명조');
  const drawn = await page.evaluate(() => [...document.querySelectorAll('.scroller .slot[data-page="0"] svg text')].map((t) => getComputedStyle(t).fontFamily));
  expect(drawn.some((f) => /^["']?나눔명조/.test(f)), drawn.slice(0, 3).join(' | ')).toBe(true);
  if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: `${process.env.BITGEUL_SHOT_DIR}/fonts-paper-${theme}.png` });
});
