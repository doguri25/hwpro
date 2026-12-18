// 마크다운(첫 바퀴 C4): .md를 열어 한 문단에 글을 넣으면 그 조각만 바뀌고 나머지 바이트는 그대로이고,
// 표 줄에 글을 치면 알림이 뜨고 파일은 그대로다. 파일 바이트는 브라우저 밖(시험 코드)이 시험 문서 폴더에서 직접 읽는다.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { APIRequestContext } from '@playwright/test';
import { FIXTURE_DIR } from './env';
import { clickGlyph, cmd, editBox, expect, notice, openForEdit, pillState, test, workCopy } from './fixtures';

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
  await expect(pillState(page)).toHaveText('저장됨');

  // 한 문단("…준비물은 읽은 책 한 권입니다.")의 '권' 뒤에 글을 넣는다.
  await clickGlyph(page, '권');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('추가');
  await expect(pillState(page)).toHaveText('고치는 중'); // 고침이 핵심부에 닿은 뒤에 저장을 재촉한다
  await cmd(request, 'doc_flush', { docId: await onlyDocId(request) });
  await expect(pillState(page)).toHaveText('저장됨');

  // 고친 조각 밖의 바이트는 한 바이트도 바뀌지 않았다: 파일 전체가 그 한 자리만 바뀐 글과 같다.
  const after = bytesOf(path).toString('utf8');
  expect(before).toContain('책 한 권입니다.');
  expect(after).toBe(before.replace('책 한 권입니다.', '책 한 권추가입니다.'));

  // 표 줄에 글을 치면 알림이 뜨고 파일은 그대로다.
  const saved = bytesOf(path);
  await clickGlyph(page, '간');
  await expect(editBox(page)).toBeFocused();
  await page.keyboard.type('x');
  await expect(notice(page)).toHaveText('이 부분은 보기만 할 수 있습니다(표·코드 등).');
  await expect(notice(page)).toHaveClass(/\bon\b/);
  await cmd(request, 'doc_flush', { docId: await onlyDocId(request) });
  expect(bytesOf(path).equals(saved)).toBe(true);
});
