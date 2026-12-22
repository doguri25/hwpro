// 종이의 오른쪽 단추 메뉴: 새 문서에 치고 → 고르고 → 오른쪽 → 복사 → 끝에서 오른쪽 → 붙여넣기 → 이어서 친다.
// 브라우저(개발 서버) 길이라 클립보드는 `navigator.clipboard`다(앱의 Rust 명령은 여기서 돌지 않는다).
import { editBox, expect, pagePoint, paperSvg, pillState, test, untitledFiles } from './fixtures';
import { WEB_URL } from './env';

test('copy and paste with the right-button menu, then keep typing', async ({ page, request, context, theme }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
  await page.goto(`/?theme=${theme}&effects=plain`);
  await page.getByRole('button', { name: '새 문서', exact: true }).click();
  await expect(paperSvg(page)).toBeAttached();
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('가나다');
  await page.keyboard.press('Shift+Home');
  const mark = page.locator('.overlay .sel').first();
  await expect(mark).toBeVisible();

  const menu = page.getByRole('toolbar', { name: '편집 메뉴' });
  const item = (name: string) => menu.getByRole('button', { name, exact: true });
  const on = (await mark.boundingBox())!;
  await page.mouse.click(on.x + on.width / 2, on.y + on.height / 2, { button: 'right' });
  await expect(menu).toBeVisible();
  await expect(page.getByRole('toolbar')).toHaveCount(1);
  await expect(item('잘라내기')).not.toHaveAttribute('aria-disabled', 'true');
  await expect(editBox(page)).toBeFocused();
  await item('복사').click();
  await expect(menu).toBeHidden();
  await expect(editBox(page)).toBeFocused();

  // 첫 줄의 글 끝보다 오른쪽 빈 자리: 고른 글 밖이므로 커서가 줄 끝으로 간다.
  const end = await pagePoint(page, { x: 400, y: 140 });
  await page.mouse.click(end.x, on.y + on.height / 2, { button: 'right' });
  await expect(menu).toBeVisible();
  await expect(item('복사')).toHaveAttribute('aria-disabled', 'true');
  await item('붙여넣기').click();
  await page.keyboard.type('라');

  await expect(pillState(page)).toHaveText('새 문서 · 자동 저장됨');
  await expect.poll(async () => (await untitledFiles(request)).map((f) => f.file.paragraphs)).toEqual([['가나다가나다라']]);
});
