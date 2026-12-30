// 마크다운(첫 바퀴 C4): .md를 열어 한 문단에 글을 넣으면 그 조각만 바뀌고 나머지 바이트는 그대로이고,
// 표 줄에 글을 치면 알림이 뜨고 파일은 그대로다. 줄 안 서식(W3)이 든 문단은 그 모양으로 보이고, 고쳐도 기호와 주소가 남는다. 파일 바이트는 브라우저 밖(시험 코드)이 시험 문서 폴더에서 직접 읽는다.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { APIRequestContext } from '@playwright/test';
import { FIXTURE_DIR } from './env';
import { clickGlyph, cmd, editBox, expect, notice, openForEdit, paperText, pillState, SAVED_PILL, settled, test, untilPending, workCopy } from './fixtures';

interface Summary {
  docId: string;
  name: string;
}

const bytesOf = (rel: string): Buffer => readFileSync(join(FIXTURE_DIR, rel));

async function onlyDocId(request: APIRequestContext): Promise<string> {
  const list = await cmd<Summary[]>(request, 'doc_list');
  expect(list).toHaveLength(1);
  return list[0].docId;
}

test('md_open_type_save_bytes_local', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', 'md');
  const before = bytesOf(path).toString('utf8');
  await openForEdit(page, theme, path);
  await expect(pillState(page)).toHaveText(SAVED_PILL);

  // 한 문단("…준비물은 읽은 책 한 권입니다.")의 '권' 뒤에 글을 넣는다.
  await clickGlyph(page, '권');
  await expect(editBox(page)).toBeFocused();
  await untilPending(page, () => page.keyboard.type('추가')); // 고침이 핵심부에 닿은 뒤에 저장을 재촉한다
  await cmd(request, 'doc_flush', { docId: await onlyDocId(request) });
  await expect(pillState(page)).toHaveText(SAVED_PILL);

  // 고친 조각 밖의 바이트는 한 바이트도 바뀌지 않았다: 파일 전체가 그 한 자리만 바뀐 글과 같다.
  const after = bytesOf(path).toString('utf8');
  expect(before).toContain('책 한 권입니다.');
  expect(after).toBe(before.replace('책 한 권입니다.', '책 한 권추가입니다.'));

  // 표는 진짜 표로 보이고, 칸에 친 글은 그 칸에만 들어간다.
  await clickGlyph(page, '간');
  await expect(editBox(page)).toBeFocused();
  await untilPending(page, () => page.keyboard.type('단한'));
  await cmd(request, 'doc_flush', { docId: await onlyDocId(request) });
  expect(bytesOf(path).toString('utf8')).toBe(after.replace('| 간식 |', '| 간단한식 |'));

  // 코드에 글을 치면 알림이 뜨고 파일은 그대로다.
  const saved = bytesOf(path);
  await clickGlyph(page, '시');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('x');
  await expect(notice(page)).toHaveText('이 부분은 보기만 할 수 있습니다(표·코드 등).');
  await expect(notice(page)).toHaveClass(/\bon\b/);
  await cmd(request, 'doc_flush', { docId: await onlyDocId(request) });
  expect(bytesOf(path).equals(saved)).toBe(true);
});

test('inline marks show as looks, keys and typed marks write them, and one undo brings the typed characters back', async ({ page, request, theme }) => {
  const path = await workCopy(request, 'md-sample.md', 'md-marks');
  const src = '# 글자 서식\n\n앞에 __굵은__ 글과 *기운* 글, ~~지운~~ 글.\n이어진 줄의 `a*b` 코드와 [안내](<https://example.invalid/가 나> "제목").\n\n- 항목 **하나**\n- 둘\n\n끝 문단\n';
  writeFileSync(join(FIXTURE_DIR, path), src);
  await openForEdit(page, theme, path);
  const id = await onlyDocId(request);
  const saved = async () => {
    await settled(page);
    await cmd(request, 'doc_flush', { docId: id });
    return bytesOf(path).toString('utf8');
  };
  // 기호와 주소는 보이지 않는다.
  const shown = await paperText(page);
  expect(shown).toContain('굵은');
  expect(shown).not.toMatch(/__|~~|\*기|`|example/);

  // 굵은 글 안에서 친 글은 굵게, 링크 글 안에서 친 글은 링크로 들어가고 다른 바이트는 그대로다.
  await clickGlyph(page, '굵');
  await page.keyboard.type('직');
  await expect.poll(() => paperText(page)).toContain('굵직은');
  await settled(page); // 같은 문단의 뒤 글자가 밀린 그림에서 누른다
  await clickGlyph(page, '안');
  await page.keyboard.type('전');
  await expect.poll(() => paperText(page)).toContain('안전내'); // 커서가 놓이기 전에는 미리 보이는 글도 없어 `settled`가 먼저 지나간다
  let want = src.replace('__굵은__', '__굵직은__').replace('[안내]', '[안전내]');
  expect(await saved()).toBe(want);

  // 글을 고르면 글자 도구에는 셋만 있다. 글쇠와 막대 명령으로 켠다.
  await clickGlyph(page, '끝');
  await page.keyboard.press('Home');
  await page.keyboard.press('Shift+ArrowRight');
  const tool = page.getByRole('toolbar', { name: '글자 도구' });
  await expect(tool.getByRole('button')).toHaveText(['굵게', '기울임', '취소선']);
  await page.keyboard.press('ControlOrMeta+b');
  want = want.replace('끝 문단', '**끝** 문단');
  await expect(tool.getByRole('button', { name: '굵게' })).toHaveAttribute('aria-pressed', 'true');
  expect(await saved()).toBe(want);
  await page.keyboard.press('ControlOrMeta+Shift+x');
  await expect(tool.getByRole('button', { name: '취소선' })).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('ControlOrMeta+Shift+x');
  await expect(tool.getByRole('button', { name: '취소선' })).toHaveAttribute('aria-pressed', 'false');
  const bar = page.getByLabel('입력 막대');
  await bar.fill('/크기 12');
  await bar.press('Enter');
  await expect(notice(page)).toHaveText('마크다운으로 적을 수 없는 서식입니다.');
  await bar.fill('/기울임');
  await bar.press('Enter');
  await expect(notice(page)).toHaveText('기울임 켬');
  want = want.replace('**끝** 문단', '***끝*** 문단');
  expect(await saved()).toBe(want);

  // 치는 대로 바꾸기: 닫으면 굵게, 바로 뒤의 조사는 굵지 않다.
  await clickGlyph(page, '단');
  await page.keyboard.type(' **말**은');
  await expect.poll(() => paperText(page)).toContain('말은');
  want = want.replace(' 문단', ' 문단 **말**은');
  expect(await saved()).toBe(want);
  // 되돌리기 한 번이면 친 글자가 그대로다. 글로 남은 기호는 서식이 되지 않게 적힌다.
  await page.keyboard.type(' `가`');
  await settled(page);
  await page.keyboard.press('ControlOrMeta+z');
  await expect.poll(() => paperText(page)).toContain('`가`');
  expect(await saved()).toBe(want.replace('**말**은', '**말**은 \\`가\\`'));
});
