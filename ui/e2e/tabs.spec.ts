// 문서 알약(탭): 둘 열기, Ctrl+Tab, Ctrl+W, 같은 파일 다시 열기.
import { cmd, expect, openDocs, pageGlyph, screenState, tabs, test, workCopy } from './fixtures';

/** 알약 이름과 선택 여부를 앞에서부터. */
async function pills(page: import('@playwright/test').Page) {
  return page.getByRole('tab').evaluateAll((els) =>
    els.map((e) => ({ text: (e.textContent ?? '').replace(/\s+/g, ' ').trim(), selected: e.getAttribute('aria-selected') === 'true' })),
  );
}

test('two docs, ctrl+tab, ctrl+w, reopen same file', async ({ page, request, theme }) => {
  // 첫 문서를 연 다음 새로 고침하며 둘째를 연다: 서버 목록(doc_list)이 먼저 오고 둘째가 뒤에 붙어 순서가 정해진다.
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await openDocs(page, theme, ['long-120.hwpx'], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(pageGlyph(page)).toHaveText('1/120');

  // 알약 둘, 둘째가 활성.
  let p = await pills(page);
  expect(p[0].text).toContain('four-pages.hwpx');
  expect(p[1].text).toContain('long-120.hwpx');
  expect(p.map((x) => x.selected)).toEqual([false, true]);

  // Ctrl+Tab → 첫째. 쪽 보기가 바뀌고 큰 글자는 1/4.
  await page.keyboard.press('Control+Tab');
  await expect(tabs(page).first()).toHaveAttribute('aria-selected', 'true');
  await expect(pageGlyph(page)).toHaveText('1/4');
  await expect(page.locator('.scroller .slot[data-page="0"] svg text').first()).toBeAttached();
  // 한 번 더 누르면 한 바퀴 돌아 둘째.
  await page.keyboard.press('Control+Tab');
  await expect(tabs(page).nth(1)).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Control+Shift+Tab');
  await expect(tabs(page).first()).toHaveAttribute('aria-selected', 'true');

  // Ctrl+W → 활성(첫째)이 닫히고 하나 남는다. 서버에서도 닫힌다.
  await page.keyboard.press('Control+w');
  await expect(tabs(page)).toHaveCount(1);
  await expect(tabs(page).first()).toContainText('long-120.hwpx');
  await expect(tabs(page).first()).toHaveAttribute('aria-selected', 'true');
  await expect(pageGlyph(page)).toHaveText('1/120');
  // 화면은 알약을 먼저 치우고 핵심부에 닫기를 보낸다: 서버 목록은 그 답이 온 뒤에 줄어든다.
  await expect
    .poll(async () => (await cmd<{ name: string }[]>(request, 'doc_list')).map((d) => d.name))
    .toEqual(['long-120.hwpx']);

  // 같은 파일 다시 열기 → 알약 수 그대로(경로를 달리 써도 같은 파일).
  for (const path of ['long-120.hwpx', './long-120.hwpx']) {
    await openDocs(page, theme, [path], { effects: 'plain' });
    await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
    await expect(pageGlyph(page)).toHaveText('1/120');
    await expect(tabs(page)).toHaveCount(1);
    p = await pills(page);
    expect(p[0].text).toContain('long-120.hwpx');
  }
  expect(await cmd<unknown[]>(request, 'doc_list')).toHaveLength(1);
});

test('ctrl+1 and ctrl+2 pick tabs by number, plus button is present', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await openDocs(page, theme, ['한글 이름 문서.hwpx'], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  await expect(tabs(page).nth(1)).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Control+1');
  await expect(tabs(page).first()).toHaveAttribute('aria-selected', 'true');
  await expect(pageGlyph(page)).toHaveText('1/4');
  await page.keyboard.press('Control+2');
  await expect(tabs(page).nth(1)).toHaveAttribute('aria-selected', 'true');
  await expect(pageGlyph(page)).toHaveText('1/1');
  // '+' 알약은 새 문서(M3f), 그 옆이 열기다.
  await expect(page.getByRole('button', { name: '새 문서', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: '문서 열기', exact: true })).toBeVisible();
});

test('closing with the pill x button removes the tab', async ({ page, theme }) => {
  await openDocs(page, theme, ['four-pages.hwpx'], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await openDocs(page, theme, ['한글 이름 문서.hwpx'], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  await page.getByRole('button', { name: '한글 이름 문서.hwpx 닫기' }).click();
  await expect(tabs(page)).toHaveCount(1);
  await expect(tabs(page).first()).toContainText('four-pages.hwpx');
  await expect(pageGlyph(page)).toHaveText('1/4');
});

test('many long names stay inside the window', async ({ page, request, theme }) => {
  await page.setViewportSize({ width: 1200, height: 760 });
  const files: string[] = [];
  for (let i = 0; i < 9; i++) files.push(await workCopy(request, 'edit-table.hwpx', `현장 체험학습 안전 점검표 작성 요령과 서식-${i}`));
  await openDocs(page, theme, files, { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(9);
  // 고른 탭이 바뀌어도(이름이 다 보이는 탭이 옮겨 가도) 탭과 +와 열기는 모두 창 안에 있고 누를 수 있다.
  for (const n of [1, 9]) {
    await page.keyboard.press(`Control+${n}`);
    await expect(tabs(page).nth(n - 1)).toHaveAttribute('aria-selected', 'true');
    for (const el of [...(await tabs(page).all()), page.getByRole('button', { name: '새 문서', exact: true }), page.getByRole('button', { name: '문서 열기', exact: true })]) await expect(el).toBeInViewport({ ratio: 1 });
  }
  await tabs(page).nth(4).click();
  await expect(tabs(page).nth(4)).toHaveAttribute('aria-selected', 'true');
});
