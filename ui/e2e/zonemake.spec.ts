// 없는 머리말을 치는 대로 만들고 띠에서 정리하기(N5): 새 문서의 위 여백을 두 번 눌러 한글을 치면 만들어지고, 홀짝을 나눠 짝수 쪽만
// 고치고, 첫 쪽에서 감추고, 쪽 번호를 넣는다. 저장본을 다시 열어 보고, 끝까지 되돌리면 처음 받은 파일과 같다.
import type { Page } from '@playwright/test';
import { cmd, editBox, expect, notice, openForEdit, pagePoint, paperSvg, paperText, pillState, test, untitledFiles, workCopy } from './fixtures';

const bar = (page: Page) => page.getByLabel('입력 막대');
const band = (page: Page) => page.getByTestId('zone-band');
const tool = (page: Page, name: string) => page.getByRole('group', { name: '머리말 정리' }).getByRole('button', { name, exact: true });
const flat = (page: Page, index: number) => paperText(page, index).then((t) => t.replace(/\s/g, ''));
const caret = async (page: Page) => (await page.locator('.overlay .caret').boundingBox())!;

/** 사진 폴더(`BITGEUL_SHOT_DIR`)가 있으면 화면을 남긴다. */
async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

/** `index`쪽의 위 여백을 두 번 누른다. */
async function enterHeader(page: Page, index: number): Promise<void> {
  const slot = page.locator(`.scroller .slot[data-page="${index}"]`);
  await slot.evaluate((el) => {
    const s = el.closest('.scroller')!;
    s.scrollTop += el.getBoundingClientRect().top - s.getBoundingClientRect().top - 60;
  });
  await expect(paperSvg(page, index)).toBeAttached();
  const p = await pagePoint(page, { x: 400, y: 85 }, index);
  await page.mouse.dblclick(p.x, p.y);
}

test('새 문서: 여백을 두 번 눌러 한글을 치면 만들어지고, 띠에서 정리하고, 끝까지 되돌리면 받은 것과 같다', async ({ page, request, theme }) => {
  await page.goto(`/?theme=${theme}&effects=plain`);
  await page.getByRole('button', { name: '새 문서', exact: true }).click();
  await expect(paperSvg(page)).toBeAttached();
  await expect(editBox(page)).toBeFocused();
  // 저장이 끝난 뒤에만 이름 없는 폴더를 읽는다: `dev_untitled_files`는 쓰는 중인 임시 파일도 남은 것으로 보고 지워 그 저장을 실패하게 한다.
  const file = async () => {
    await expect
      .poll(async () => (await cmd<{ status: { save?: { state: string } } }[]>(request, 'doc_list')).every((d) => d.status.save?.state === 'saved'))
      .toBe(true);
    return (await untitledFiles(request))[0];
  };
  // 고치지 않은 새 문서는 파일로 남지 않는다: 한 글자를 쳤다 되돌린 빈 문서를 처음 받은 것으로 삼는다.
  await page.keyboard.type('x');
  await expect.poll(() => flat(page, 0)).toBe('x');
  expect((await file()).file.paragraphs).toEqual(['x']);
  await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page, 0)).toBe('');
  expect((await file()).file.paragraphs).toEqual(['']);
  const received = (await file()).file.sha256;
  await page.keyboard.type('첫째');
  await page.keyboard.press('Control+Enter');
  await page.keyboard.type('둘째');
  await expect.poll(() => flat(page, 1)).toBe('둘째');
  expect((await file()).file.pageCount).toBe(2);
  await expect(pillState(page)).toHaveText('새 문서 · 자동 저장됨');
  const before = (await file()).file.sha256;

  // 만들기 전: 커서와 띠가 서지만 문서는 그대로다.
  await enterHeader(page, 0);
  await expect(band(page)).toContainText('머리말 · 글을 치면 만들어집니다');
  await expect(editBox(page)).toBeFocused();
  await expect(tool(page, '지우기')).toHaveAttribute('aria-disabled', 'true');
  const drafted = await caret(page);
  await shot(page, `zonemake-${theme}-1-before`);
  for (const k of ['ArrowRight', 'End', 'Backspace', 'Delete']) await page.keyboard.press(k);
  await page.waitForTimeout(600); // 저장이 있었다면 그사이에 끝난다
  expect((await file()).file.sha256).toBe(before);

  // 첫 조합에서 만들고, 둘째 쪽에도 보인다.
  const cdp = await page.context().newCDPSession(page);
  for (const text of ['ㅎ', '하', '한']) await cdp.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await cdp.send('Input.insertText', { text: '한' });
  await page.keyboard.type('글');
  await expect.poll(() => flat(page, 0)).toBe('한글첫째');
  await expect.poll(() => flat(page, 1)).toBe('한글둘째');
  await expect(band(page)).toContainText('머리말 · 모든 쪽에 똑같이 바뀝니다');
  await page.keyboard.press('Home');
  // 만들기 전의 커서는 만든 뒤의 첫 자리와 같은 곳이다.
  await expect.poll(async () => Math.abs((await caret(page)).x - drafted.x)).toBeLessThan(2);
  expect(Math.abs((await caret(page)).y - drafted.y)).toBeLessThan(6);
  await page.keyboard.press('End');
  await shot(page, `zonemake-${theme}-2-made`);

  // 홀짝을 나누면 보던 쪽의 것에 그대로 있고, 짝수 쪽만 따로 고친다. 단추를 눌러도 초점이 남는다.
  await tool(page, '홀짝 따로').click();
  await expect(band(page)).toContainText('홀수 쪽에 똑같이 바뀝니다');
  await expect(tool(page, '홀짝 따로')).toHaveAttribute('aria-pressed', 'true');
  await expect(editBox(page)).toBeFocused();
  await shot(page, `zonemake-${theme}-3-split`);
  await enterHeader(page, 1);
  await expect(band(page)).toContainText('짝수 쪽에 똑같이 바뀝니다');
  await page.keyboard.press('End');
  await page.keyboard.type('짝');
  await expect.poll(() => flat(page, 1)).toBe('한글짝둘째');
  await expect.poll(() => flat(page, 0)).toBe('한글첫째');

  // 쪽 번호와 전체 쪽수는 커서 자리에, 첫 쪽 감추기는 첫 쪽만. 막대의 같은 이름 명령도 된다.
  await tool(page, '쪽 번호').click();
  await page.keyboard.type('/');
  await bar(page).fill('/전체쪽수');
  await bar(page).press('Enter');
  await expect(bar(page)).toHaveValue('');
  await expect.poll(() => flat(page, 1)).toBe('한글짝2/2둘째');
  await tool(page, '첫 쪽 감추기').click();
  await expect(tool(page, '첫 쪽 감추기')).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(() => flat(page, 0)).toBe('첫째');
  expect(await flat(page, 1)).toBe('한글짝2/2둘째');
  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  await expect(pillState(page)).toHaveText('새 문서 · 자동 저장됨');
  expect((await file()).file.sha256).not.toBe(before);

  // 저장본의 사본을 다시 연다.
  const saved = await workCopy(request, `data/untitled/${(await file()).fileName}`, 'zonemake');
  const other = await page.context().newPage();
  await openForEdit(other, theme, saved);
  await expect.poll(() => flat(other, 0)).toBe('첫째');
  await enterHeader(other, 1);
  await expect(band(other)).toContainText('짝수 쪽에 똑같이 바뀝니다');
  await expect(tool(other, '첫 쪽 감추기')).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(() => flat(other, 1)).toBe('한글짝2/2둘째');
  await other.close();

  // 끝까지 되돌리면 받은 파일과 같다.
  await page.bringToFront();
  await editBox(page).focus();
  for (let i = 0; i < 24; i++) await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page, 0)).toBe('');
  expect((await file()).file.sha256).toBe(received);
});

test('되돌리기 한 번이면 만든 것과 친 글이 함께 사라지고, 비운 채 나오면 저장본에 남지 않으며, 지우기는 되돌릴 수 있다', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'edit-long.hwp', 'zonemake-undo');
  await openForEdit(page, theme, path);
  const start = await flat(page, 0);
  await bar(page).fill('/머리말');
  await bar(page).press('Enter');
  await expect(band(page)).toContainText('글을 치면 만들어집니다');
  await page.keyboard.type('가나');
  await expect.poll(() => flat(page, 0)).toBe(`가나${start}`);
  await page.keyboard.press('Control+z');
  await expect(band(page)).toHaveCount(0);
  await expect.poll(() => flat(page, 0)).toBe(start);

  await enterHeader(page, 0);
  await page.keyboard.type('다');
  await expect.poll(() => flat(page, 0)).toBe(`다${start}`);
  await page.keyboard.press('Backspace');
  await page.keyboard.press('Escape');
  await expect(band(page)).toHaveCount(0);
  await expect.poll(() => flat(page, 0)).toBe(start);
  await enterHeader(page, 0);
  await expect(band(page)).toContainText('글을 치면 만들어집니다');

  await page.keyboard.type('라');
  await expect.poll(() => flat(page, 0)).toBe(`라${start}`);
  await tool(page, '지우기').click();
  await expect(notice(page)).toHaveText('머리말을 지웠습니다. Ctrl+Z로 되돌립니다.');
  await expect(band(page)).toHaveCount(0);
  await expect.poll(() => flat(page, 0)).toBe(start);
  await page.keyboard.press('Control+z');
  await expect.poll(() => flat(page, 0)).toBe(`라${start}`);
  await expect(band(page)).toContainText('모든 쪽에 똑같이 바뀝니다');
});
