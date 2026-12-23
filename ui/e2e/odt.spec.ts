// ODT(첫 바퀴 F3): 열면 안내 한 줄, 문단 안 글 고치기는 자동 저장되고 고친 조각 밖과 다른 zip 항목은 바이트 그대로,
// 문단 나누기(Enter)·합치기(Backspace)도 저장되며, 원본 서식을 잃을 고침은 알림만 뜨고 파일은 그대로다. 시험 문서 `odt-sample.odt`(testkit `odt_sample`)의 사본(work/…)을 연다.
// 저장된 파일은 시험 문서 폴더에서 바로 읽어 zip 항목을 견준다(`dev_inspect_file`은 한컴 문서만 다시 연다).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { inflateRawSync } from 'node:zlib';
import { FIXTURE_DIR } from './env';
import { clickGlyph, editBox, expect, notice, openForEdit, paperText, pillState, settled, test, workCopy, type Theme } from './fixtures';

const OPEN_NOTICE = '화면 배치가 원래 프로그램과 다를 수 있습니다. 저장하는 내용은 원본 그대로입니다.';
const EDIT_REFUSED = 'ODT의 원래 서식을 지킬 수 없어 고치지 않았습니다.';

interface Entry {
  name: string;
  method: number;
  raw: Buffer;
}

/** zip 항목마다 (이름, 압축 방식, 압축된 바이트). 중앙 목록 차례대로. */
function zipEntries(buf: Buffer): Entry[] {
  let end = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65_557); i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      end = i;
      break;
    }
  }
  if (end < 0) throw new Error('zip 끝 기록이 없다');
  const count = buf.readUInt16LE(end + 10);
  let p = buf.readUInt32LE(end + 16);
  const out: Entry[] = [];
  for (let k = 0; k < count; k++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error('zip 중앙 목록이 깨졌다');
    const method = buf.readUInt16LE(p + 10);
    const size = buf.readUInt32LE(p + 20);
    const [nameLen, extraLen, noteLen] = [buf.readUInt16LE(p + 28), buf.readUInt16LE(p + 30), buf.readUInt16LE(p + 32)];
    const local = buf.readUInt32LE(p + 42);
    const name = buf.toString('utf8', p + 46, p + 46 + nameLen);
    const start = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
    out.push({ name, method, raw: buf.subarray(start, start + size) });
    p += 46 + nameLen + extraLen + noteLen;
  }
  return out;
}

function contentXml(buf: Buffer): string {
  const e = zipEntries(buf).find((x) => x.name === 'content.xml');
  if (!e) throw new Error('content.xml이 없다');
  return (e.method === 8 ? inflateRawSync(e.raw) : e.raw).toString('utf8');
}

/** `content.xml` 밖의 항목은 이름·차례·압축 방식·압축된 바이트가 같고, `mimetype`이 첫 항목·무압축이다. */
function expectOtherEntriesSame(orig: Buffer, saved: Buffer): void {
  const [a, b] = [zipEntries(orig), zipEntries(saved)];
  expect(b.map((x) => x.name)).toEqual(a.map((x) => x.name));
  expect(b[0].name).toBe('mimetype');
  expect(b[0].method).toBe(0);
  for (let i = 0; i < a.length; i++) {
    if (a[i].name === 'content.xml') continue;
    expect(b[i].method, a[i].name).toBe(a[i].method);
    expect(b[i].raw.equals(a[i].raw), `${a[i].name}: 압축된 바이트 그대로`).toBe(true);
  }
}

for (const look of ['aurora', 'holo'] as Theme[]) {
  test.describe(look, () => {
    test.use({ theme: look });

    test('odt_open_notice_type_save', async ({ page, request, theme }) => {
      const path = await workCopy(request, 'odt-sample.odt', `odt-${theme}`);
      const file = join(FIXTURE_DIR, path);
      const orig = readFileSync(file);

      await openForEdit(page, theme, path);
      await expect(notice(page)).toHaveText(OPEN_NOTICE);
      await expect(pillState(page)).toHaveText('저장됨');

      // 한 문단 안에 글을 넣으면 자동 저장된다.
      await clickGlyph(page, '첫');
      await expect(editBox(page)).toBeFocused();
      await page.keyboard.type('번째');
      await expect.poll(() => paperText(page)).toContain('첫번째문단입니다.');
      await expect(pillState(page)).toHaveText('저장됨');
      await expect.poll(() => contentXml(readFileSync(file)).includes('첫번째 문단입니다.'), { message: '저장된 글' }).toBe(true);
      const saved = readFileSync(file);
      expectOtherEntriesSame(orig, saved);
      // content.xml도 그 문단의 글 말고는 바이트 그대로(여는 태그·span·표·다른 문단).
      expect(contentXml(saved)).toBe(contentXml(orig).replace('첫 문단입니다.', '첫번째 문단입니다.'));

      // 문단 나누기(Enter): 같은 스타일의 새 문단이 생기고 그 밖은 바이트 그대로다.
      const body = contentXml(saved);
      const open = body.slice(body.lastIndexOf('<text:p', body.indexOf('첫번째 문단')), body.indexOf('첫번째 문단'));
      await page.keyboard.press('Enter');
      const split = body.replace('첫번째 문단입니다.', `첫번째</text:p>${open}<text:s/>문단입니다.`);
      await expect.poll(() => contentXml(readFileSync(file)), { message: 'Enter 뒤 저장된 글' }).toBe(split);
      expectOtherEntriesSame(orig, readFileSync(file));
      // 새 문단 맨 앞 Backspace: 도로 합쳐져 나누기 전 파일과 같다.
      await page.keyboard.press('Backspace');
      await expect.poll(() => readFileSync(file).equals(saved), { message: 'Backspace 뒤 파일' }).toBe(true);
      await expect(pillState(page)).toHaveText('저장됨');

      // 서식이 섞인 문단의 두 토막을 한꺼번에 바꾸면 알림만 뜨고 문서·파일은 그대로다.
      await clickGlyph(page, '굵');
      await page.keyboard.press('Shift+ArrowRight');
      await page.keyboard.press('Shift+ArrowRight');
      await page.keyboard.press('Shift+ArrowRight');
      await page.keyboard.press('Shift+ArrowRight');
      await page.keyboard.press('Shift+ArrowRight');
      const before = await paperText(page);
      await page.keyboard.press('Delete');
      await expect(notice(page)).toHaveText(EDIT_REFUSED);
      await settled(page);
      expect(await paperText(page)).toBe(before);
      await expect(pillState(page)).toHaveText('저장됨');
      expect(readFileSync(file).equals(saved), '거절 뒤 파일 그대로').toBe(true);
    });
  });
}
