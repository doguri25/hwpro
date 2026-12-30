// 사본으로 저장과 최근 문서(진짜 핵심부). 브라우저에는 저장 대화 상자가 없어 사본은 개발 명령 `dev_save_copy`로 만든다.
// `BITGEUL_SHOT_DIR`가 있으면 두 테마의 저장 카드·첫 화면·최근 카드를 남긴다.
import type { Page } from '@playwright/test';
import { cmd, docIdByName, editBox, expect, inspectFile, notice, openDocs, openForEdit, restart, tabs, test, workCopy, type Theme } from './fixtures';

const shot = async (page: Page, name: string) => {
  const dir = process.env.BITGEUL_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
};
const bar = (page: Page) => page.getByLabel('입력 막대');
const home = (page: Page, theme: Theme) => page.goto(`/?theme=${theme}&effects=plain`);

test('사본은 원본과 바이트까지 같고 원본 탭은 그대로다', async ({ page, request, theme }) => {
  test.slow(); // 문서를 여러 번 열고 다시 읽는다.
  for (const src of ['four-pages.hwpx', 'four-pages.hwp']) {
    const file = await workCopy(request, src, `copy-${theme}`);
    const name = file.slice(file.lastIndexOf('/') + 1);
    await openForEdit(page, theme, file);
    const id = await docIdByName(request, name);
    const before = await inspectFile(request, file);
    const to = `work/copy-made-${theme}-${name}`;
    await cmd(request, 'dev_alter_file', { path: to, op: 'remove' }).catch(() => {});
    await cmd(request, 'dev_save_copy', { docId: id, path: to });
    expect(await inspectFile(request, to)).toEqual(before);
    expect(await inspectFile(request, file)).toEqual(before);
    await expect(tabs(page)).toHaveCount(1);
    if (src.endsWith('.hwpx')) await cmd(request, 'doc_close', { docId: id });
  }
  await page.keyboard.press('ControlOrMeta+Shift+KeyS');
  await expect(page.getByText('사본은 앱에서만 저장할 수 있습니다.')).toBeVisible();
});

test('다른 형식으로 저장: 달라지는 것을 보이고, 바꾼 파일은 글이 같은 새 문서다', async ({ page, request, theme }) => {
  test.slow(); // 문서를 여러 번 열고 다시 읽는다.
  for (const [src, to] of [['four-pages.hwp', 'hwpx'], ['four-pages.hwpx', 'hwp']]) {
    const file = await workCopy(request, src, `convert-${theme}-${to}`);
    const name = file.slice(file.lastIndexOf('/') + 1);
    await openForEdit(page, theme, file);
    const id = await docIdByName(request, name);
    const before = await inspectFile(request, file);
    await bar(page).fill('/다른형식');
    await bar(page).press('Enter');
    const card = page.getByTestId('convert-card');
    await expect(card.getByTestId('convert-found')).toContainText('글, 표, 그림, 쪽 나눔이 모두 그대로입니다.');
    await expect(card.getByTestId('convert-name')).toHaveText(name.replace(/\.hwpx?$/, `.${to}`));
    await shot(page, `convert-${to}-${theme}`);
    await page.keyboard.press('Escape');
    await expect(card).toBeHidden();
    // 저장 대화 상자는 앱에만 있어 개발 명령으로 쓴다.
    const made = `work/convert-made-${theme}.${to}`;
    await cmd(request, 'dev_alter_file', { path: made, op: 'remove' }).catch(() => {});
    const { ticket } = await cmd<{ ticket: number }>(request, 'doc_convert', { docId: id });
    await cmd(request, 'dev_save_convert', { docId: id, ticket, path: made });
    const after = await inspectFile(request, made);
    expect([after.pageCount, after.paragraphs]).toEqual([before.pageCount, before.paragraphs]);
    expect(await inspectFile(request, file)).toEqual(before);
    await cmd(request, 'doc_close', { docId: id });
  }
});

test('최근 문서: 첫 화면과 /최근에서 열고 뺀다', async ({ page, request, theme }) => {
  test.slow(); // 문서를 여러 번 열고 다시 읽는다.
  await cmd(request, 'recent_set_enabled', { enabled: true });
  await cmd(request, 'recent_clear');
  const a = await workCopy(request, 'four-pages.hwpx', `recent-a-${theme}`);
  const b = await workCopy(request, 'four-pages.hwp', `recent-b-${theme}`);
  const nameOf = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  for (const f of [a, b]) {
    await openForEdit(page, theme, f);
    await cmd(request, 'doc_close', { docId: await docIdByName(request, nameOf(f)) });
  }
  // 화면이 받는 것은 이름·번호·때뿐이다.
  const list = await cmd<{ items: Record<string, unknown>[] }>(request, 'recent_list');
  expect(list.items.map((i) => Object.keys(i).sort().join())).toEqual(['id,name,openedAt', 'id,name,openedAt']);

  await home(page, theme);
  const rows = page.getByTestId('recent-list').locator('.name');
  await expect(rows).toHaveText([nameOf(b), nameOf(a)]);
  await shot(page, `recent-welcome-${theme}`);
  // '최근 문서'의 왼쪽은 위 글머리와 같고, ×는 놓는 자리 테두리에서 떨어져 있다.
  const left = async (css: string) => (await page.locator(css).first().boundingBox())!;
  const bullets = await left('.hero > ul');
  const heading = await left('.hero .recent h2');
  expect(Math.abs(heading.x - bullets.x)).toBeLessThanOrEqual(1);
  const del = await left('.hero .recent button.del');
  const drop = await left('.drop');
  expect(drop.x - (del.x + del.width)).toBeGreaterThanOrEqual(20);
  // 좁은 창에서는 왼쪽 줄 대신 단추로 카드를 연다.
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect(rows.first()).toBeHidden();
  await page.getByRole('button', { name: '최근 문서', exact: true }).click();
  await expect(page.getByTestId('recent-card').locator('.name')).toHaveText([nameOf(b), nameOf(a)]);
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.getByRole('button', { name: '최근 문서', exact: true })).toBeHidden();
  await page.getByTestId('recent-list').getByRole('button', { name: nameOf(a) }).first().click();
  await expect(tabs(page)).toHaveCount(1);
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');

  await bar(page).fill('/최근');
  await bar(page).press('Enter');
  const card = page.getByTestId('recent-card');
  await expect(card.locator('.name')).toHaveText([nameOf(a), nameOf(b)]);
  await shot(page, `recent-card-${theme}`);
  await card.getByRole('button', { name: `${nameOf(b)} 목록에서 빼기` }).click();
  await expect(card.locator('.name')).toHaveText([nameOf(a)]);
  // 지운 파일은 뒤에서 확인해 뺀다.
  await cmd(request, 'dev_alter_file', { path: a, op: 'remove' });
  await page.keyboard.press('Escape');
  await bar(page).fill('/최근');
  await bar(page).press('Enter');
  await expect(card.getByText('적어 둔 문서 1개를 지금 찾을 수 없습니다.')).toBeVisible();
  await card.getByRole('button', { name: '끄기' }).click();
  await expect(card.getByText('최근 문서를 적지 않습니다.')).toBeVisible();
  await card.getByRole('button', { name: '켜기' }).click();
  await page.keyboard.press('Escape');
  await expect(card).toHaveCount(0);

  await page.locator('.pill.current .state').click();
  await expect(page.getByRole('button', { name: '사본으로 저장' })).toHaveCount(0); // 브라우저에는 대화 상자가 없다
  await shot(page, `save-card-${theme}`);
});

test('다시 켜면 열어 둔 탭과 보던 쪽이 돌아온다', async ({ page, request, theme }) => {
  test.slow();
  await cmd(request, 'dev_restart', {});
  // 앞 장면이 적어 둔 탭은 비우고 시작한다(앞 장면이 떨어져도 이 장면은 제 탭만 본다).
  await cmd(request, 'session_remember', { tabs: [], active: null, settled: true });
  const a = await workCopy(request, 'four-pages.hwpx', `tabs-a-${theme}`);
  const b = await workCopy(request, 'four-pages.hwp', `tabs-b-${theme}`);
  const nameOf = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  await page.getByRole('tab', { name: nameOf(a) }).click();
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await bar(page).fill('/쪽 3');
  await bar(page).press('Enter');
  await page.waitForTimeout(1500); // 적기(0.3초 모아서)를 기다린다.
  // 화면이 사라진 뒤 핵심부를 다시 켠 것처럼 만든다(파일 하나는 그 사이 지운다).
  await page.goto('about:blank');
  await restart(request);
  await home(page, theme);
  await expect(tabs(page)).toHaveCount(2);
  await expect(page.getByRole('tab', { name: nameOf(a) })).toHaveAttribute('aria-selected', 'true');
  await expect.poll(() => page.locator('.scroller:not(.hidden)').evaluate((e) => e.scrollTop)).toBeGreaterThan(1000);
  await shot(page, `tabs-restored-${theme}`);

  await page.goto('about:blank');
  await restart(request);
  await cmd(request, 'dev_alter_file', { path: a, op: 'remove' });
  await home(page, theme);
  await expect(tabs(page)).toHaveCount(1);
  await expect(page.getByRole('tab', { name: nameOf(b) })).toBeVisible();
});

test('바깥에서 바뀐 파일: 창이 앞으로 오면 알리고 다시 불러온다', async ({ page, request, theme }) => {
  test.slow();
  const file = await workCopy(request, 'four-pages.hwp', `outside-${theme}`);
  await openForEdit(page, theme, file);
  const note = page.getByTestId('action-note');
  await expect(note).toHaveCount(0);
  await cmd(request, 'dev_alter_file', { path: file, op: 'appendByte' });
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(note).toContainText('이 파일이 밖에서 바뀌었습니다.');
  await shot(page, `outside-${theme}`);
  // 막대에 명령 목록이 떠도 서로 가리지 않는다: 알림의 단추를 누를 수 있다.
  await bar(page).fill('/');
  const list = page.getByTestId('command-list');
  await expect(list).toBeVisible();
  await expect.poll(async () => { const [n, l] = [await note.boundingBox(), await list.boundingBox()]; return !!n && !!l && n.y > 0 && n.y + n.height <= l.y; }).toBe(true);
  await shot(page, `outside-list-${theme}`);
  await note.getByRole('button', { name: '바뀐 것 불러오기' }).click();
  await expect(note).toHaveCount(0);
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await expect(tabs(page)).toHaveCount(1);
  const id = await docIdByName(request, file.slice(file.lastIndexOf('/') + 1));
  // 다시 여는 동안에는 NOT_READY다.
  await expect.poll(() => cmd<{ change: string }>(request, 'doc_outside', { docId: id }).then((r) => r.change, () => 'opening')).toBe('same');
});

test('/바뀐 것 불러오기는 그 자리에서 확인해 답하고, 바깥 변경 알림은 그 문서를 볼 때만 뜬다', async ({ page, request, theme }) => {
  test.slow();
  const a = await workCopy(request, 'four-pages.hwp', `ask-a-${theme}`);
  const b = await workCopy(request, 'four-pages.hwpx', `ask-b-${theme}`);
  const nameOf = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  const go = async (p: string) => {
    await page.getByRole('tab', { name: nameOf(p) }).click();
    await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  };
  const ask = async () => {
    await bar(page).fill('/바뀐 것 불러오기');
    await bar(page).press('Enter');
  };
  const note = page.getByTestId('action-note');
  const id = await docIdByName(request, nameOf(a));
  const change = () => cmd<{ change: string }>(request, 'doc_outside', { docId: id }).then((r) => r.change, () => 'opening');
  await go(a);

  // 창도 탭도 그대로인데 파일만 바뀌었다.
  await cmd(request, 'dev_alter_file', { path: a, op: 'appendByte' });
  expect(await change()).toBe('changed');
  await ask();
  await expect.poll(change).toBe('same');
  await expect(note).toHaveCount(0);
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await ask();
  await expect(notice(page)).toHaveText('밖에서 바뀐 것이 없습니다.');

  await cmd(request, 'dev_alter_file', { path: a, op: 'appendByte' });
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(note).toContainText('이 파일이 밖에서 바뀌었습니다.');
  await go(b);
  await expect(note).toHaveCount(0);
  await go(a);
  await expect(note).toContainText('이 파일이 밖에서 바뀌었습니다.');

  // 고침이 함께 있으면 까닭과 사본 저장을 보인다.
  await editBox(page).focus();
  await page.keyboard.type('a');
  await expect.poll(change).toBe('edited');
  await ask();
  await expect(note).toContainText('덮어쓰지 않습니다.');
  await expect(note.getByRole('button', { name: '사본으로 저장' })).toBeVisible();
  await shot(page, `outside-edited-${theme}`);
});

test('바깥 파일을 읽지 못하면 까닭과 다시 해 볼 단추를 보이고, 확인하는 동안에는 글을 받지 않는다', async ({ page, request, theme }) => {
  test.slow();
  const a = await workCopy(request, 'four-pages.hwp', `gone-a-${theme}`);
  const b = await workCopy(request, 'four-pages.hwpx', `gone-b-${theme}`);
  const nameOf = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  await openDocs(page, theme, [a, b], { effects: 'plain' });
  await expect(tabs(page)).toHaveCount(2);
  const go = async (p: string) => {
    await page.getByRole('tab', { name: nameOf(p) }).click();
    await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  };
  const ask = async () => {
    await bar(page).fill('/바뀐 것 불러오기');
    await bar(page).press('Enter');
  };
  const win = (type: 'focus' | 'blur') => page.evaluate((t) => window.dispatchEvent(new Event(t)), type);
  const remove = () => cmd(request, 'dev_alter_file', { path: a, op: 'remove' });
  const put = () => cmd(request, 'dev_copy_fixture', { src: 'four-pages.hwp', dst: a });
  const note = page.getByTestId('action-note');
  const again = note.getByRole('button', { name: '다시 불러오기' });
  const id = await docIdByName(request, nameOf(a));
  const change = () => cmd<{ change: string }>(request, 'doc_outside', { docId: id }).then((r) => r.change, () => 'opening');
  await go(a);

  // 지운 파일: 없다고 하지 않고, 창과 탭을 오가도 남는다. 그대로 돌아왔으면 그때 없다고 한다.
  await remove();
  expect(await change()).toBe('unread');
  await ask();
  await expect(note).toContainText('불러오지 않았습니다. 파일을 찾을 수 없습니다.');
  await shot(page, `outside-gone-${theme}`);
  await win('blur');
  await win('focus');
  await go(b);
  await expect(note).toHaveCount(0);
  await go(a);
  await expect(again).toBeVisible();
  await put();
  await again.click();
  await expect(notice(page)).toHaveText('밖에서 바뀐 것이 없습니다.');
  // 창이 뒤에 있는 동안은 시간을 세지 않는다(이 글은 4초짜리다).
  await win('blur');
  await page.waitForTimeout(5_000);
  await expect(notice(page)).toHaveText('밖에서 바뀐 것이 없습니다.');
  await win('focus');
  await expect(notice(page)).not.toHaveText('밖에서 바뀐 것이 없습니다.');

  // 바뀐 뒤 지워졌다가 바뀐 채 돌아온 파일.
  await cmd(request, 'dev_alter_file', { path: a, op: 'appendByte' });
  await win('focus');
  await expect(note).toContainText('이 파일이 밖에서 바뀌었습니다.');
  await remove();
  await note.getByRole('button', { name: '바뀐 것 불러오기' }).click();
  await expect(again).toBeVisible();
  await win('focus');
  await expect(again).toBeVisible();
  await put();
  await cmd(request, 'dev_alter_file', { path: a, op: 'appendByte' });
  await again.click();
  await expect(note).toHaveCount(0);
  await expect.poll(change).toBe('same');
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');

  // 느린 드라이브: 확인하는 동안 친 글은 들어가지 않고, 바뀐 것을 그대로 불러온다.
  await cmd(request, 'dev_alter_file', { path: a, op: 'appendByte' });
  await page.route('**/doc_outside', async (route) => {
    await new Promise((r) => setTimeout(r, 1_500));
    await route.continue();
  });
  await ask();
  await expect(notice(page)).toHaveText('확인하는 중…');
  await shot(page, `outside-asking-${theme}`);
  await page.keyboard.type('abc');
  await expect.poll(change).toBe('same');
  await expect(page.locator('.screen')).toHaveAttribute('data-state', 'ready');
  await page.unroute('**/doc_outside');
  await expect(note).toHaveCount(0);
  // 풀린 뒤에는 고칠 수 있다.
  await editBox(page).focus();
  await page.keyboard.type('a');
  await cmd(request, 'dev_alter_file', { path: a, op: 'remove' });
  await expect.poll(change).toBe('unread');

  // 뒤쪽 탭의 바깥 변경은 앞 탭의 답이 떠 있어도 곧바로 보인다.
  await cmd(request, 'dev_alter_file', { path: b, op: 'appendByte' });
  await bar(page).fill('/없는명령');
  await bar(page).press('Enter');
  await expect(notice(page)).toContainText('없는명령');
  await go(b);
  await expect(note).toContainText('이 파일이 밖에서 바뀌었습니다.', { timeout: 2_000 });
});

test('지난 모습으로 돌아가지 못한 까닭은 탭 줄에 가리지 않고, 함께 열리는 저장 카드에도 남는다', async ({ page, request, theme }) => {
  test.slow();
  await page.setViewportSize({ width: 1024, height: 640 });
  const files: string[] = [];
  for (const n of ['2026학년도 운영계획', '가정통신문 초안', '회의록']) files.push(await workCopy(request, 'letter.hwpx', `${n}-${theme}`));
  await openDocs(page, theme, files, { effects: 'full' });
  await expect(page.locator('.overlay .caret').first()).toBeAttached({ timeout: 30_000 });
  await editBox(page).first().focus();
  await page.keyboard.insertText('하나');
  await expect.poll(async () => (await inspectFile(request, files[2])).paragraphs.join('')).toContain('하나');
  await bar(page).fill('/기록');
  await page.keyboard.press('Enter');
  const back = page.getByRole('button', { name: /이 모습으로 돌아가기/ }).first();
  await page.waitForTimeout(700);
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Enter');
  await expect(back).toBeVisible();
  // 다른 프로그램이 저장했다.
  await cmd(request, 'dev_alter_file', { path: files[2], op: 'appendByte' });
  await back.click();
  const note = page.locator('p.note[role="status"]');
  await expect(note).toContainText('돌아가지 않았습니다');
  await page.waitForTimeout(400);
  await shot(page, `fan-blocked-${theme}`);
  // 알림의 어느 곳을 보아도 그 위에 다른 것이 없다.
  const hidden = await note.evaluate((el) => {
    const r = el.getBoundingClientRect();
    (el as HTMLElement).style.pointerEvents = 'auto';
    const out: string[] = [];
    for (let x = r.left + 12; x < r.right - 12; x += 16) for (const y of [r.top + 10, (r.top + r.bottom) / 2, r.bottom - 10]) {
      const top = document.elementFromPoint(x, y);
      if (top !== el) out.push(`${Math.round(x)},${Math.round(y)} ${top?.className}`);
    }
    (el as HTMLElement).style.pointerEvents = '';
    return out;
  });
  expect(hidden).toEqual([]);
  await expect(page.locator('.savecard')).toContainText('돌아가지 않았습니다');
});
