// 마크다운의 차례(`/차례`, `/차례 새로`): 제목으로 가는 링크 목록을 넣고, 제목이 바뀌면 그 줄만 고치고, 저장된 바이트가 기대한
// 마크다운과 같다. `BITGEUL_SHOT_DIR`가 있으면 화면을 남긴다.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Page } from '@playwright/test';
import { FIXTURE_DIR } from './env';
import { clickGlyph, cmd, docIdByName, editBox, expect, notice, paperSvg, paperText, settled, tabs, test } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');

async function run(page: Page, line: string): Promise<void> {
  await bar(page).fill(line);
  await bar(page).press('Enter');
}

async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: join(dir, `mdtoc-${name}.png`) });
}

test('a markdown table of contents is put, renewed and saved as links', async ({ page, request, theme }) => {
  await page.goto(`/?theme=${theme}&effects=plain`);
  await page.getByRole('button', { name: '새 문서', exact: true }).click();
  await run(page, '/새마크다운');
  await expect(tabs(page)).toHaveCount(2);
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page)).toBeAttached();
  await expect(editBox(page)).toBeFocused();
  for (const line of ['# 계획서', '머리글', '## 추진 배경', '### 필요성']) {
    await page.keyboard.type(line);
    await page.keyboard.press('Enter');
  }
  await page.keyboard.type('끝');
  await expect.poll(() => paperText(page)).toContain('끝');
  await settled(page);

  await bar(page).fill('/');
  await expect(page.getByRole('option').filter({ hasText: '차례' })).toHaveCount(1);
  await bar(page).fill('');
  await clickGlyph(page, '머');
  await run(page, '/차례');
  await expect(notice(page)).toHaveText('차례를 넣었습니다. 제목이 달라지면 /차례 새로');
  await expect.poll(async () => (await paperText(page)).split('필요성').length).toBe(3);
  await settled(page);
  await shot(page, 'put');

  // 제목을 고치고 새로 고친다.
  await clickGlyph(page, '성', { nth: 1 });
  await page.keyboard.type('함');
  await expect.poll(() => paperText(page)).toContain('필요성함');
  await settled(page);
  await run(page, '/차례 새로');
  await expect(notice(page)).toHaveText('차례를 새로 고쳤습니다.');
  await expect.poll(async () => (await paperText(page)).split('필요성함').length).toBe(3);
  await settled(page);
  await shot(page, 'renewed');
  await run(page, '/차례 새로');
  await expect(notice(page)).toHaveText('차례가 이미 지금 문서와 같습니다.');

  // 목록 안에서는 새 차례를 넣지 않는다(있는 차례 안이면 새로 고치므로 따로 만든 목록에서).
  await clickGlyph(page, '끝');
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await page.keyboard.type('- 항목');
  await expect.poll(() => paperText(page)).toContain('항목');
  await settled(page);
  await run(page, '/차례');
  await expect(notice(page)).toContainText('차례는 본문에만 넣을 수 있습니다.');
  await shot(page, 'refused');

  const path = 'work/mdtoc.md';
  await cmd(request, 'dev_alter_file', { path, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_save_as', { docId: await docIdByName(request, '새 문서 2'), path });
  expect(readFileSync(join(FIXTURE_DIR, path)).toString('utf8')).toBe(
    '# 계획서\n\n머리글\n\n- [추진 배경](#추진-배경)\n  - [필요성함](#필요성함)\n\n## 추진 배경\n\n### 필요성함\n\n끝\n\n- 항목',
  );
});
