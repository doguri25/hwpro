// 마크다운에서 제목과 목록 만들기(W2): 줄머리 기호를 치면 종류가 되고, Enter·Backspace·되돌리기·막대 명령이 그 종류를 따르며,
// 저장된 바이트가 기대한 마크다운과 같다. 파일 바이트는 브라우저 밖(시험 코드)이 시험 문서 폴더에서 직접 읽는다.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { APIRequestContext, Page } from '@playwright/test';
import { FIXTURE_DIR } from './env';
import { clickGlyph, cmd, docIdByName, editBox, expect, notice, openForEdit, paperSvg, paperText, pillState, SAVED_PILL, settled, tabs, test, untilPending, workCopy, type Theme } from './fixtures';

const bytesOf = (rel: string): string => readFileSync(join(FIXTURE_DIR, rel)).toString('utf8');
const bar = (page: Page) => page.getByLabel('입력 막대');

/** 빈 새 마크다운 문서를 열어 종이에 초점을 둔다. 첫 화면에는 입력 막대가 없어 새 문서를 하나 만든 뒤 명령을 친다. */
async function newMarkdown(page: Page, theme: Theme): Promise<void> {
  await page.goto(`/?theme=${theme}&effects=plain`);
  await page.getByRole('button', { name: '새 문서', exact: true }).click();
  await bar(page).fill('/새마크다운');
  await bar(page).press('Enter');
  await expect(tabs(page)).toHaveCount(2);
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page)).toBeAttached();
  await expect(editBox(page)).toBeFocused();
}

/** 새 문서를 `work/<scene>.md`로 저장하고 그 바이트를 준다. */
async function savedAs(request: APIRequestContext, scene: string): Promise<string> {
  const path = `work/${scene}.md`;
  await cmd(request, 'dev_alter_file', { path, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_save_as', { docId: await docIdByName(request, '새 문서 2'), path });
  return bytesOf(path);
}

/** `act`의 고침이 핵심부에 닿은 뒤 저장한 바이트. 알약이 `저장됨`으로 돌아올 때까지 기다려 다음 고침의 `고치는 중`과 섞이지 않게 한다. */
async function flushed(page: Page, request: APIRequestContext, path: string, act: () => Promise<void>): Promise<string> {
  await untilPending(page, act);
  await cmd(request, 'doc_flush', { docId: await docIdByName(request, path.slice(path.lastIndexOf('/') + 1)) });
  await expect(pillState(page)).toHaveText(SAVED_PILL);
  return bytesOf(path);
}

test('typing marks makes a heading and a list, byte for byte', async ({ page, request, theme }) => {
  await newMarkdown(page, theme);
  for (const line of ['# 제목', '- 하나', '둘']) {
    await page.keyboard.type(line);
    await page.keyboard.press('Enter');
  }
  await page.keyboard.press('Enter'); // 빈 항목에서 Enter: 목록이 끝난다
  await page.keyboard.type('본문');
  await expect.poll(() => paperText(page)).toContain('본문');
  await settled(page);
  expect(await savedAs(request, 'mdb-type')).toBe('# 제목\n\n- 하나\n- 둘\n\n본문');
});

test('one undo right after the mark brings the typed characters back', async ({ page, request, theme }) => {
  await newMarkdown(page, theme);
  await page.keyboard.type('# ');
  await settled(page);
  await page.keyboard.press('ControlOrMeta+z');
  await settled(page);
  await page.keyboard.type('글');
  await expect.poll(() => paperText(page)).toContain('#글'); // 쪽 그림에는 빈칸 글자가 없다
  // 글자로 남은 `#`은 저장할 때 제목이 되지 않게 적힌다.
  expect(await savedAs(request, 'mdb-undo')).toBe('\\# 글');
});

test('hangul composed right after a mark keeps every letter', async ({ page, request, theme }) => {
  await newMarkdown(page, theme);
  const s = await page.context().newCDPSession(page);
  await page.keyboard.type('1. ');
  for (const text of ['ㅎ', '하', '한']) await s.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await s.send('Input.insertText', { text: '한' });
  await page.keyboard.type(' ');
  for (const text of ['ㄱ', '그', '글']) await s.send('Input.imeSetComposition', { text, selectionStart: 1, selectionEnd: 1 });
  await s.send('Input.insertText', { text: '글' });
  await expect.poll(() => paperText(page)).toContain('글');
  await settled(page);
  expect(await savedAs(request, 'mdb-ime')).toBe('1. 한 글');
});

test('bar commands and Backspace change only the lines they touch', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', 'mdb-bar');
  const before = bytesOf(path);
  await openForEdit(page, theme, path);
  await clickGlyph(page, '권'); // "…준비물은 읽은 책 한 권입니다."
  await bar(page).fill('/제목 7');
  await bar(page).press('Enter');
  await expect(notice(page)).toHaveText('제목은 1에서 6까지입니다.');
  await bar(page).fill('/제목 2');
  const line = before.split('\n').find((l) => l.includes('책 한 권입니다.'))!;
  expect(await flushed(page, request, path, () => bar(page).press('Enter'))).toBe(before.replace(line, `## ${line}`));

  // 맨 앞 Backspace는 앞 문단과 붙이지 않고 본문으로 되돌린다: 파일이 처음과 같다.
  await clickGlyph(page, '참'); // 문단 첫 글자(제목은 두 줄로 접혀 Home만으로는 문단 처음이 아닐 수 있다)
  await page.keyboard.press('Home');
  expect(await flushed(page, request, path, () => page.keyboard.press('Backspace'))).toBe(before);
});

test('the command list shows the kinds only for markdown', async ({ page, request, theme }) => {
  const list = page.getByRole('option');
  await openForEdit(page, theme, await workCopy(request, 'md-sample.md', 'mdb-list'));
  await bar(page).fill('/');
  await expect(list.filter({ hasText: '제목 1' })).toHaveCount(1);
  await expect(list.filter({ hasText: '글머리표' })).toHaveCount(1);
  await openForEdit(page, theme, await workCopy(request, 'four-pages.hwp', 'mdb-list'));
  await bar(page).fill('/');
  await expect(list.filter({ hasText: '글머리표' })).toHaveCount(1);
  await expect(list.filter({ hasText: '제목 1' })).toHaveCount(0);
});
