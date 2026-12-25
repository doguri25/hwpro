// 서식까지 붙이기(Ctrl+Alt+V): 진짜 클립보드(크로미움)와 핵심부로 복사 → 글쇠 → 저장까지. 값은 저장된 파일을 새로 열어 읽는다.
// `BITGEUL_SHOT_DIR`가 있으면 붙인 화면을 남긴다.
import type { APIRequestContext, Page } from '@playwright/test';
import { join } from 'node:path';
import { WEB_URL } from './env';
import { clickGlyph, editBox, expect, inspectFile, notice, openForEdit, savedFormat, test, workCopy } from './fixtures';

/** format.hwp·format.hwpx(testkit `format_fixture`): 문단 1 "하나둘셋넷다섯", 2 "둘째 문단 글". */
const WHOLE = '하나둘셋넷다섯';

async function lineOf(page: Page, ch: string): Promise<void> {
  await clickGlyph(page, ch, { nth: 0, side: 'before' });
  await expect(editBox(page)).toBeFocused();
}
/** 저장된 파일의 문단 `para`의 굵기, 기울임, 정렬. */
async function look(request: APIRequestContext, path: string, para: number, from: number, to: number) {
  const s = await savedFormat(request, path, { para, offset: from }, { para, offset: to });
  return [s.chars.bold, s.chars.italic, s.paras.align];
}
const texts = async (request: APIRequestContext, path: string) => (await inspectFile(request, path)).paragraphs;

for (const ext of ['hwp', 'hwpx']) {
  test(`${ext}: 복사한 문단이 굵기와 정렬까지 따라오고, Ctrl+V는 붙이는 자리의 모양이다`, async ({ page, request, context, theme }) => {
    test.slow(); // 저장된 파일을 여러 번 새로 연다.
    await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: WEB_URL });
    const path = await workCopy(request, `format.${ext}`, `rich-${ext}-${theme}`);
    await openForEdit(page, theme, path);
    const own = await look(request, path, 2, 0, 7);
    expect(own[0]).toBe(false);
    expect(own[2]).not.toBe('center');

    // 문단 1을 굵게, 끝 두 글자는 기울임도, 가운데로.
    await lineOf(page, '하');
    await page.keyboard.press('Home');
    await page.keyboard.press('Shift+End');
    await page.keyboard.press('Control+b');
    await page.keyboard.press('Control+Shift+C');
    await expect(notice(page)).toContainText('가운데 정렬');
    await page.keyboard.press('End');
    await page.keyboard.press('Shift+ArrowLeft');
    await page.keyboard.press('Shift+ArrowLeft');
    await page.keyboard.press('Control+i');
    await expect(notice(page)).toContainText('기울임 켬');
    await page.keyboard.press('Home');
    await page.keyboard.press('Shift+End');
    await page.keyboard.press('Control+c');
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(WHOLE);

    // 문단 2 뒤에 빈 문단을 만들어 붙이고, 기다리지 않고 이어 친다.
    await lineOf(page, '째');
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Control+Alt+v');
    await page.keyboard.type('ab');
    await expect.poll(async () => (await texts(request, path))[3], { message: '붙인 글' }).toBe(`${WHOLE}ab`);
    expect(await look(request, path, 3, 0, 5)).toEqual([true, false, 'center']);
    expect(await look(request, path, 3, 5, 7)).toEqual([true, true, 'center']);
    // 이어 친 글과 옆 문단은 제 모양이다.
    expect((await look(request, path, 3, 7, 9)).slice(0, 2)).toEqual([false, false]);
    expect(await look(request, path, 2, 0, 7)).toEqual(own);
    if (process.env.BITGEUL_SHOT_DIR) await page.screenshot({ path: join(process.env.BITGEUL_SHOT_DIR, `richpaste-${ext}-${theme}.png`) });

    // 되돌리기 두 번(이어 친 글, 붙인 것) 뒤 Ctrl+V는 예전 그대로다.
    await page.keyboard.press('Control+z');
    await page.keyboard.press('Control+z');
    await expect.poll(async () => (await texts(request, path))[3], { message: '되돌린 글' }).toBe('');
    await page.keyboard.press('Control+v');
    await expect.poll(async () => (await texts(request, path))[3], { message: '글만 붙인 글' }).toBe(WHOLE);
    expect(await look(request, path, 3, 0, 7)).toEqual(own);

    // 다른 앱에서 새로 복사했으면 옛 글이 아니라 그 글을 모양 없이 붙이고 알린다.
    await page.evaluate(() => navigator.clipboard.writeText('바깥 글'));
    await page.keyboard.press('Control+Alt+v');
    await expect(notice(page)).toContainText('글만 붙였습니다. 이 앱에서 복사한 글이 아닙니다.');
    await expect.poll(async () => (await texts(request, path))[3], { message: '바깥 글' }).toBe(`${WHOLE}바깥 글`);
  });
}
