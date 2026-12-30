// ODT(첫 바퀴 F3): 열면 안내 한 줄, 문단 안 글 고치기는 자동 저장되고 고친 조각 밖과 다른 zip 항목은 바이트 그대로,
// 문단 나누기(Enter)·합치기(Backspace)와 모양이 섞인 글 지우기도 저장되며, 되돌리면 파일도 되돌아간다. 잠긴 칸은 알림만 뜨고 파일은 그대로다.
// 표 칸은 Tab으로 옮겨 다니며 고치고, 고친 문단 밖은 여기서도 바이트 그대로다(`odt-table.odt`, testkit `odt_table_sample`).
// 시험 문서 `odt-sample.odt`(testkit `odt_sample`)의 사본(work/…)을 연다.
// 저장된 파일은 시험 문서 폴더에서 바로 읽어 zip 항목을 견준다(`dev_inspect_file`은 한컴 문서만 다시 연다).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { inflateRawSync } from 'node:zlib';
import { FIXTURE_DIR } from './env';
import { SAVED_PILL, clickGlyph, editBox, expect, notice, openForEdit, paperCells, paperText, pillState, test, workCopy, type Theme } from './fixtures';

const OPEN_NOTICE = '화면 배치가 원래 프로그램과 다를 수 있습니다. 저장하는 내용은 원본 그대로입니다.';
const LOCKED = '이 부분은 고치면 원본 서식이 달라질 수 있어 잠겨 있습니다. 다른 부분은 고칠 수 있습니다.';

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
      await expect(pillState(page)).toHaveText(SAVED_PILL);

      // 한 문단 안에 글을 넣으면 자동 저장된다.
      await clickGlyph(page, '첫');
      await expect(editBox(page)).toBeFocused();
      await page.keyboard.type('번째');
      await expect.poll(() => paperText(page)).toContain('첫번째문단입니다.');
      await expect(pillState(page)).toHaveText(SAVED_PILL);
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
      await expect(pillState(page)).toHaveText(SAVED_PILL);

      // 서식이 섞인 문단의 두 토막을 한꺼번에 지운다: 지운 글자만 빠지고 남은 글의 모양과 그 밖은 바이트 그대로다.
      await clickGlyph(page, '굵');
      for (let i = 0; i < 5; i++) await page.keyboard.press('Shift+ArrowRight');
      await page.keyboard.press('Delete');
      const cut = body.replace('굵은 글</text:span> 뒤 글', '굵</text:span> 글');
      expect(cut).not.toBe(body);
      await expect.poll(() => contentXml(readFileSync(file)), { message: '두 토막을 지운 글' }).toBe(cut);
      expectOtherEntriesSame(orig, readFileSync(file));
      await page.keyboard.press('Control+z');
      await expect.poll(() => readFileSync(file).equals(saved), { message: '되돌린 파일' }).toBe(true);
      await expect(pillState(page)).toHaveText(SAVED_PILL);
    });

    test('odt_lists_make_leave_undo', async ({ page, request, theme }) => {
      const path = await workCopy(request, 'odt-sample.odt', `odt-list-${theme}`);
      const file = join(FIXTURE_DIR, path);
      const orig = readFileSync(file);
      const xml = () => contentXml(readFileSync(file));
      const bar = page.getByLabel('입력 막대');
      const run = async (text: string) => {
        await bar.fill(text);
        await bar.press('Enter');
      };

      await openForEdit(page, theme, path);
      await expect(pillState(page)).toHaveText(SAVED_PILL);
      // 명령 목록에는 목록과 본문만 있고, 제목과 할 일은 까닭을 말한다.
      await clickGlyph(page, '첫');
      await bar.fill('/');
      const names = page.getByRole('option');
      for (const [name, n] of [['글머리표', 1], ['번호', 1], ['본문', 1], ['제목 1', 0], ['할일', 0]] as const) await expect(names.filter({ hasText: name }), name).toHaveCount(n);
      await run('/제목 2');
      await expect(notice(page)).toHaveText('ODT에서는 아직 할 수 없습니다. 글자 모양과 목록은 바꿀 수 있습니다.');
      expect(readFileSync(file).equals(orig)).toBe(true);

      // 번호를 붙이고 Enter로 다음 항목을 만든다. 목록의 태그와 그 스타일만 늘고 뒤의 글은 그대로다.
      await run('/번호');
      await expect.poll(xml, { message: '번호를 붙인 글' }).toMatch(/<text:list text:style-name="[^"]+"><text:list-item><text:p [^>]*>첫 문단입니다\.<\/text:p><\/text:list-item><\/text:list>/);
      await clickGlyph(page, '첫');
      await page.keyboard.press('End');
      await page.keyboard.press('Enter');
      await page.keyboard.type('둘째');
      await expect.poll(xml, { message: '둘째 항목' }).toMatch(/첫 문단입니다\.<\/text:p><\/text:list-item><text:list-item><text:p [^>]*>둘째<\/text:p><\/text:list-item><\/text:list>/);
      // 화면에도 번호가 보인다.
      await expect.poll(() => paperText(page)).toMatch(/1\.첫문단입니다\..*2\.둘째/s);
      const tail = (x: string) => x.slice(x.indexOf('앞 글 <text:span'));
      expect(tail(xml())).toBe(tail(contentXml(orig)));

      // 항목 맨 앞의 Backspace는 먼저 목록에서 나온다.
      await clickGlyph(page, '둘');
      await page.keyboard.press('Home');
      await page.keyboard.press('Backspace');
      await expect.poll(xml, { message: '목록에서 나온 문단' }).toMatch(/첫 문단입니다\.<\/text:p><\/text:list-item><\/text:list><text:p [^>]*>둘째<\/text:p>/);

      await expect(async () => {
        await page.keyboard.press('Control+z');
        await expect.poll(() => readFileSync(file).equals(orig), { timeout: 1500 }).toBe(true);
      }).toPass({ timeout: 20_000 });
      await expect(pillState(page)).toHaveText(SAVED_PILL);
    });

    test('odt_table_cells_type_tab_save', async ({ page, request, theme }) => {
      const path = await workCopy(request, 'odt-table.odt', `odt-table-${theme}`);
      const file = join(FIXTURE_DIR, path);
      const orig = readFileSync(file);
      const xml = () => contentXml(readFileSync(file));

      await openForEdit(page, theme, path);
      await expect(pillState(page)).toHaveText(SAVED_PILL);
      // 진짜 표로 보인다(칸 일곱: 합친 제목 칸 하나와 두 칸짜리 줄 셋).
      expect(await paperCells(page)).toBe(7);

      // 이름 칸에서 Tab으로 빈 칸에 가서 값을 적는다. 문단이 없던 칸에 문단 하나가 생긴다.
      await clickGlyph(page, '름');
      await expect(editBox(page)).toBeFocused();
      await page.keyboard.press('Tab');
      await page.keyboard.type('가람');
      await expect.poll(() => paperText(page)).toContain('이름가람금액');
      const typed = contentXml(orig).replace(
        '>이름</text:p></table:table-cell><table:table-cell/>',
        '>이름</text:p></table:table-cell><table:table-cell><text:p text:style-name="Standard">가람</text:p></table:table-cell>',
      );
      expect(typed).not.toBe(contentXml(orig));
      await expect.poll(xml, { message: '칸에 친 뒤 저장된 글' }).toBe(typed);
      expectOtherEntriesSame(orig, readFileSync(file));

      // 다음 칸들(금액, 1,000). 값을 지닌 칸은 잠겨 있다고 알리고 파일은 그대로다.
      await page.keyboard.press('Tab');
      await page.keyboard.press('Tab');
      await page.keyboard.type('5');
      await expect(notice(page)).toHaveText(LOCKED);
      // Shift+Tab으로 금액 칸에 돌아와 끝에서 Enter: 칸 안에 새 문단.
      await page.keyboard.press('Shift+Tab');
      await page.keyboard.press('End');
      await page.keyboard.press('Enter');
      await page.keyboard.type('(원)');
      const split = typed.replace('>금액</text:p>', '>금액</text:p><text:p text:style-name="Standard">(원)</text:p>');
      await expect.poll(xml, { message: '칸 안에서 나눈 뒤 저장된 글' }).toBe(split);

      // 마지막 칸의 Tab은 줄을 넣는다. 넣은 줄 말고는 그대로다.
      await clickGlyph(page, '음');
      await page.keyboard.press('Tab');
      await expect.poll(() => paperCells(page)).toBe(9);
      await expect.poll(() => (xml().match(/<table:table-row>/g) ?? []).length, { message: '넣은 줄' }).toBe(5);
      const at = split.indexOf('</table:table>');
      expect(xml().startsWith(split.slice(0, split.lastIndexOf('</table:table-row>', at)))).toBe(true);
      expect(xml().endsWith(split.slice(at))).toBe(true);

      // 모두 되돌리면 받은 파일과 바이트가 같다.
      await expect(async () => {
        await page.keyboard.press('Control+z');
        await expect.poll(() => readFileSync(file).equals(orig), { timeout: 1500 }).toBe(true);
      }).toPass({ timeout: 20_000 });
      await expect(pillState(page)).toHaveText(SAVED_PILL);
    });
  });
}
