// 무엇을 지우고 갈음할지는 누른 때가 아니라 편집 줄의 제 차례에 정한다: 앞선 일이 남긴 고르기를 보고, 뒤에 누른 것은 보지 않는다.
// 하나씩 끝나기를 기다린 것과 쉬지 않고 이어 한 것을 견준다.
import { describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { FAKE_MODEL } from '../backend.fake';
import type { DocTables, EditCmd, TextPos } from '../protocol';
import { FORMAT_DEBOUNCE_MS } from '../format/formatSession.svelte';
import { FORMAT_TEXT } from '../format/formatText';
import { noteCopy } from '../edit/copies';
import { TABLE_TEXT } from '../table/tableText';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { clip, commit, compose, key, sleep, tabApps, type, type TestApp } from './tabFixture';
import { dice, draw, finish, look, play, SEEDS, START, STEPS, waits, type Op } from './tabPlay';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
const photo = vi.hoisted(() => ({ gate: null as Promise<void> | null }));
vi.mock('../picture/convert', async (original) => ({
  ...(await original<typeof import('../picture/convert')>()),
  // 바꿀 것이 없다: 파일을 그대로 올린다.
  preparePicture: async () => (await photo.gate, { blob: null }),
}));

const { os, setup } = tabApps();

const GRID = 'ㄷ\tㄹ\nㅁ\tㅂ';
const paste = (text: string) => (s: TestApp) => void clip(s.ta(), 'paste', { 'text/plain': text });
const press = (k: string, init: KeyboardEventInit = {}) => (s: TestApp) => void key(s.ta(), k, init);
const chars = (t: string) => (s: TestApp) => {
  key(s.ta(), t[0]);
  type(s.ta(), t);
};
/** 브라우저처럼: 막지 않은 글쇠만 글자를 넣는다. */
const letter = (k: string, code: string) => (s: TestApp) => {
  if (!key(s.ta(), k, { code }).defaultPrevented) type(s.ta(), k);
};
/** 한글 한 글자를 조합하다가(`ms` 동안) 확정한다. */
const hangul = (t: string, ms = 0) => async (s: TestApp) => {
  key(s.ta(), 'Process', { keyCode: 229 });
  compose(s.ta(), '하');
  if (ms > 0) await s.flush(ms);
  compose(s.ta(), t, false);
  commit(s.ta(), t);
};
const undo = press('z', { ctrlKey: true });
const cell = (r: number, c: number) => (s: TestApp) => s.pressCell(r, c);
/** 그 칸 글의 맨 앞을 누른다. */
const front = (r: number, c: number) => async (s: TestApp) => {
  const b = await s.box(r, c);
  s.press(b.x + b.w * 0.25, b.y + b.h / 2);
};
const copy = (how: 'copy' | 'cut') => (s: TestApp) => {
  const { store } = clip(s.ta(), how);
  if (store['text/plain'] !== undefined) os().board = store['text/plain'];
};
/** 칸 `from`에서 `to`까지 끌어 고른다. */
const drag = (from: [number, number], to: [number, number]) => (s: TestApp) => {
  const init = (r: number, c: number) => ({ ...s.pointOf(r, c), button: 0, buttons: 1, bubbles: true, cancelable: true });
  s.view().dispatchEvent(new PointerEvent('pointerdown', init(...from)));
  window.dispatchEvent(new PointerEvent('pointermove', init(...from)));
  window.dispatchEvent(new PointerEvent('pointermove', init(...to)));
  window.dispatchEvent(new PointerEvent('pointerup', { ...init(...to), buttons: 0 }));
  flushSync();
};

const DELAYS = [[0, 0], [12, 2], [40, 5], [3, 30]] as const;
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!.value;

const CASES: [string, ((s: TestApp) => unknown)[]][] = [
  ['칸 묶음을 붙이고 글을 붙이면 붙인 칸마다 들어간다', [paste(GRID), paste('두 줄\n글')]],
  ['칸 묶음을 거듭 붙인다', [paste(GRID), paste('1\t2'), paste('ㄱ')]],
  ['붙인 칸을 지운다', [paste(GRID), press('Delete')]],
  ['붙인 칸을 백스페이스로 지운다', [paste(GRID), press('Backspace')]],
  ['붙인 칸을 낱말 지우기로 지운다', [paste(GRID), press('Backspace', { ctrlKey: true })]],
  ['붙인 뒤 치면 고르기가 풀리고 커서 칸에 들어간다', [paste(GRID), chars('가'), chars('나')]],
  ['붙인 뒤 화살표는 고른 칸을 옮긴다', [paste(GRID), press('ArrowRight'), press('Delete')]],
  ['붙인 뒤 고르기를 옮겨 지우고 친다', [paste(GRID), press('ArrowRight'), press('Delete'), chars('가')]],
  ['고르기를 옆 칸으로 옮겨 지우고 친다', [chars('나다'), press('F5'), press('ArrowRight'), press('Delete'), chars('가')]],
  ['빈 칸을 골라 지우고 친다', [press('F5'), press('ArrowRight'), press('Delete'), press('Delete'), chars('가')]],
  ['붙인 뒤 고르기를 넓혀 지운다', [paste('ㄷ'), press('F5'), press('ArrowRight', { shiftKey: true }), press('Delete')]],
  ['붙인 뒤 Esc를 누르고 친다', [paste(GRID), press('Escape'), chars('가')]],
  ['붙인 뒤 Tab을 누르고 친다', [paste(GRID), press('Tab'), chars('가')]],
  ['붙인 뒤 F5를 누르고 지운다', [paste(GRID), press('F5'), press('Delete')]],
  ['붙인 칸을 복사한다', [paste(GRID), copy('copy')]],
  ['붙인 칸을 잘라낸다', [paste(GRID), copy('cut')]],
  ['붙인 칸을 합친다', [paste(GRID), letter('m', 'KeyM')]],
  ['붙인 칸을 나눈다', [paste(GRID), letter('s', 'KeyS')]],
  ['칸을 고르지 않았으면 s와 m은 글자다', [chars('가'), letter('s', 'KeyS'), press('F5'), press('Escape'), letter('m', 'KeyM')]],
  ['붙이고 다른 칸을 누르면 누른 칸이 이긴다', [paste(GRID), cell(2, 2), paste('글')]],
  ['붙이고 다른 칸을 누르고 친다', [paste(GRID), cell(2, 2), chars('가')]],
  ['붙이고 다른 칸들을 끌어 고르고 붙인다', [paste(GRID), drag([1, 2], [2, 2]), paste('글')]],
  ['붙이고 다른 칸들을 끌어 고르고 지운다', [paste(GRID), drag([1, 2], [2, 2]), press('Delete')]],
  ['지우자마자 다른 칸을 눌러도 고른 칸이 지워진다', [drag([1, 0], [1, 1]), press('Delete'), cell(2, 2), chars('가')]],
  ['지우자마자 고르기를 옮겨도 고른 칸이 지워진다', [drag([1, 0], [1, 1]), press('Delete'), press('ArrowDown'), chars('가')]],
  ['치자마자 고른 칸을 지우면 친 글까지 지운다', [chars('가나다'), press('F5'), press('Delete')]],
  ['치자마자 끌어 고른 칸을 지우면 친 글까지 지운다', [chars('가나다'), drag([1, 0], [1, 1]), press('Delete')]],
  ['줄을 넣자마자 칸을 골라 지운다', [press('Enter', { ctrlKey: true }), press('F5'), press('ArrowUp'), press('Delete')]],
  ['합치자마자 지운다', [drag([1, 0], [2, 1]), letter('m', 'KeyM'), press('Delete')]],
  ['칸을 끌어 고르자마자 친 글은 누른 칸에 들어간다', [drag([1, 0], [1, 1]), chars('가')]],
  ['F5를 누르자마자 넓혀 붙인다', [press('F5'), press('ArrowRight', { shiftKey: true }), paste('글')]],
  ['고른 칸에 붙이고 Esc를 누르고 지운다', [drag([1, 0], [1, 1]), paste(GRID), press('Escape'), press('Delete')]],
  ['고른 칸에 붙이고 Esc를 누르고 글을 붙인다', [drag([1, 0], [1, 1]), paste(GRID), press('Escape'), paste('글')]],
  ['글을 고르자마자 조합하면 고른 글을 갈음한다', [(s) => s.pressBody(0), press('ArrowRight', { shiftKey: true }), hangul('한', 90)]],
  ['글을 고르고 지우자마자 조합하면 그 자리에 들어간다', [(s) => s.pressBody(0), press('ArrowRight', { shiftKey: true }), press('Delete'), hangul('한', 90), hangul('글')]],
];

describe('쉬지 않고 이어 해도 하나씩 기다린 것과 같다', () => {
  for (const [what, steps] of CASES)
    test(what, async () => {
      const run = async (edit: number, ask: number, wait: boolean) => {
        os().board = '';
        // 앱을 새로 켠 셈이다: 앞서 복사한 것을 잊는다.
        noteCopy('', false);
        const s = await setup({ edit, ask });
        s.pressCell(1, 0);
        await s.calm();
        for (const f of steps) {
          const typing = f(s);
          if (typing) await typing;
          if (wait) await s.calm(8);
        }
        await s.calm(12);
        const seen = { ...look(s, os), bar: bar(), notice: s.notice() };
        await s.close();
        document.body.innerHTML = '';
        return seen;
      };
      const want = await run(0, 0, true);
      for (const [edit, ask] of DELAYS) expect(await run(edit, ask, false), `고침 ${edit}ms, 물음 ${ask}ms`).toEqual(want);
    });
});

test('서식 붙이기도 제 차례에 고른 칸들에 하고, 되돌려 고르기가 사라졌으면 하지 않고 알린다', async () => {
  const painter = press('c', { code: 'KeyC', altKey: true });
  for (const [edit, ask] of DELAYS) {
    const s = await setup({ edit, ask });
    const sent = () =>
      s.fake.calls
        .filter((c) => c.name === 'doc_edit')
        .flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds)
        .flatMap((c) => (c.kind === 'PasteFormat' ? [c.start.cell[0]?.cell] : []));
    s.pressCell(1, 0);
    await s.calm(8);
    painter(s);
    await s.calm(8);
    paste(GRID)(s);
    painter(s);
    cell(0, 2)(s);
    await s.calm(12);
    // 합친 칸 하나와 옆 칸 하나가 있는 표의 둘째·셋째 줄: 붙인 칸 넷이다.
    expect([edit, sent()]).toEqual([edit, [2, 3, 5, 6]]);
    drag([1, 0], [1, 1])(s);
    await s.calm(8);
    key(s.ta(), 'z', { ctrlKey: true });
    painter(s);
    await s.calm(12);
    expect([edit, sent().length, s.notice()]).toEqual([edit, 4, TABLE_TEXT.lost]);
    await s.close();
    document.body.innerHTML = '';
  }
});

test('서식 붙이기는 글에 할 때도 누른 차례를 지킨다: 뒤에 누른 자리의 서식을 대신 기억하지 않는다', async () => {
  const painter = press('c', { code: 'KeyC', altKey: true });
  const steps = [chars('X'), paste('ABC'), press('Home', { shiftKey: true }), painter];
  for (const last of [(s: TestApp) => s.pressBody(6), chars('가')]) {
    const run = async (edit: number, ask: number, wait: boolean) => {
      const s = await setup({ edit, ask });
      s.pressBody(0);
      await s.calm(8);
      painter(s);
      await s.calm(8);
      for (const f of [...steps, last]) {
        f(s);
        if (wait) await s.calm(8);
      }
      await s.calm(12);
      const cmds = s.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds);
      const seen = {
        put: cmds.flatMap((c) => (c.kind === 'PasteFormat' ? [[c.start.para, c.start.offset, c.end.offset]] : [])),
        kept: s.fake.calls.filter((c) => c.name === 'doc_copy_format').length,
        body: s.fake.textOf(s.a),
      };
      await s.close();
      document.body.innerHTML = '';
      return seen;
    };
    const want = await run(0, 0, true);
    expect([want.put, want.kept]).toEqual([[[0, 0, 4]], 1]);
    for (const [edit, ask] of DELAYS) expect(await run(edit, ask, false), `고침 ${edit}ms, 물음 ${ask}ms`).toEqual(want);
  }
});

test('서식을 기억하자마자 칸을 골라 붙이면 고른 칸마다 입힌다', async () => {
  const painter = press('c', { code: 'KeyC', altKey: true });
  const run = async (edit: number, ask: number, wait: boolean) => {
    const s = await setup({ edit, ask });
    s.pressBody(0);
    await s.calm(8);
    for (const f of [painter, drag([1, 0], [1, 1]), painter]) {
      f(s);
      if (wait) await s.calm(8);
    }
    await s.calm(12);
    const cmds = s.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: EditCmd[] }).cmds);
    const put = cmds.flatMap((c) => (c.kind === 'PasteFormat' ? [c.start.cell[0]?.cell] : []));
    const kept = s.fake.calls.filter((c) => c.name === 'doc_copy_format').length;
    await s.close();
    document.body.innerHTML = '';
    return { put, kept };
  };
  const want = await run(0, 0, true);
  expect([want.put.length, want.kept]).toEqual([2, 1]);
  for (const [edit, ask] of DELAYS) expect(await run(edit, ask, false), `고침 ${edit}ms, 물음 ${ask}ms`).toEqual(want);
});

/** 막대에 명령을 쳐서 보낸다. */
const order = (text: string) => (s: TestApp) => {
  const el = document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  el.focus();
  el.value = text;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  key(el, 'Enter');
  void s;
};
const edits = (s: TestApp) => s.fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);

test('칸을 고르고 낸 모양 명령은 고른 칸마다 한 묶음으로 입히고, 다시 내면 끈다', async () => {
  for (const [edit, ask] of DELAYS) {
    const s = await setup({ edit, ask });
    s.pressCell(1, 0);
    await s.calm(8);
    chars('가')(s);
    drag([1, 0], [1, 1])(s);
    await s.calm(12);
    const from = edits(s).length;
    const steps: [(s: TestApp) => unknown, string, object][] = [
      [press('b', { ctrlKey: true, code: 'KeyB' }), '굵게 켬', { bold: true }],
      [press('b', { ctrlKey: true, code: 'KeyB' }), '굵게 끔', { bold: false }],
      [order('/형광펜 노랑'), '형광펜 노랑', { shade: '#ffff00' }],
      [order('/형광펜 없음'), '형광펜을 지웠습니다.', { shade: 'none' }],
      [order('/가운데'), '가운데 정렬', { align: 'center' }],
    ];
    const seen = [];
    for (const [f, , ] of steps) {
      f(s);
      await s.calm(12);
      seen.push(s.notice());
    }
    expect(seen).toEqual(steps.map(([, says]) => says));
    // 묶음 하나가 명령 하나다. 합친 칸 하나와 옆 칸 하나가 있는 표의 둘째 줄: 고른 칸은 둘이다.
    expect(edits(s).slice(from).map((cmds) => cmds.map((c) => [(c as { start: TextPos }).start.cell[0].cell, (c as { props: object }).props]))).toEqual(
      steps.map(([, , props]) => [[2, props], [3, props]]),
    );
    // 다음에 칠 글의 모양으로 쌓이지 않았다.
    press('Escape')(s);
    chars('나')(s);
    await s.calm(12);
    expect(edits(s).at(-1)!.map((c) => c.kind)).toEqual(['InsertText']);
    await s.close();
    document.body.innerHTML = '';
  }
});

/** 막대에 `text`를 쳐 둔 채, 목록에서 이름이 `name`인 줄. */
const listed = async (s: TestApp, name: string, text = '/') => {
  const el = document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  el.focus();
  el.value = text;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
  await s.flush(FORMAT_DEBOUNCE_MS + 20);
  await s.calm(8);
  const row = [...document.querySelectorAll<HTMLElement>('[data-testid="command-list"] [role="option"]')].find((r) => r.querySelector('.name')!.textContent === `/${name}`)!;
  return { row, value: row.querySelector('.value')?.textContent ?? '', shut: row.getAttribute('aria-disabled') === 'true' };
};
const bold = press('b', { ctrlKey: true, code: 'KeyB' });

test('칸을 고르면 명령 목록의 지금 값은 고른 칸들의 것이다: 보이는 켬·끔과 그 줄이 할 일이 같다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  s.pressCell(1, 0);
  for (const f of [press('F5'), bold]) (f(s), await s.calm(8));
  // 첫 칸만 굵다.
  expect(await listed(s, '굵게')).toMatchObject({ value: '켬', shut: false });
  press('ArrowRight', { shiftKey: true })(s);
  const both = await listed(s, '굵게');
  expect(both.value).toBe('여러 값');
  both.row.click();
  await s.calm(12);
  expect(s.notice()).toBe('굵게 켬');
  const now = await listed(s, '굵게');
  expect(now.value).toBe('켬');
  now.row.click();
  await s.calm(12);
  expect([s.notice(), (await listed(s, '굵게')).value]).toEqual(['굵게 끔', '끔']);
  await s.close();
});

test('고르기를 다른 칸으로 옮기면 목록도 그 칸의 값이고, 다음에 칠 글의 모양은 얹지 않는다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  s.pressCell(1, 0);
  await s.calm(8);
  bold(s); // 커서에서: 다음에 칠 글의 모양으로 쌓인다.
  await s.calm(8);
  expect((await listed(s, '굵게')).value).toBe('켬');
  for (const f of [press('F5'), order('/크기 20'), press('ArrowRight')]) (f(s), await s.calm(8));
  expect([(await listed(s, '굵게')).value, (await listed(s, '크기')).value]).toEqual(['끔', '10pt']);
  press('ArrowLeft')(s);
  expect((await listed(s, '크기')).value).toBe('20pt');
  await s.close();
});

test('커서 칸이 잠겼어도 고칠 수 있는 칸을 함께 골랐으면 목록의 모양 줄이 켜져 있다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  s.fake.lockParagraph(s.a, 1);
  s.fake.openCells.add(3);
  s.pressCell(1, 0);
  await s.calm(8);
  expect((await listed(s, '굵게')).shut).toBe(true);
  for (const f of [press('F5'), press('ArrowRight', { shiftKey: true })]) (f(s), await s.calm(8));
  const { row, shut } = await listed(s, '굵게');
  expect(shut).toBe(false);
  row.click();
  await s.calm(12);
  expect(s.notice()).toContain('굵게 켬');
  // 잠긴 칸만 고르면 꺼진다.
  for (const f of [press('Escape'), press('F5')]) (f(s), await s.calm(8));
  expect((await listed(s, '굵게')).shut).toBe(true);
  await s.close();
});

test('글만 고칠 수 있는 표의 칸이면 목록의 스타일 줄만 꺼져 있다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  const rows = async () => [(await listed(s, '굵게')).shut, (await listed(s, '스타일')).shut];
  s.pressCell(1, 0);
  await s.calm(8);
  expect(await rows()).toEqual([false, false]);
  await s.close();
  const t = await setup({ edit: 0, ask: 0 });
  const shut = async () => [(await listed(t, '굵게')).shut, (await listed(t, '스타일')).shut];
  t.fake.lockParagraph(t.a, 1);
  for (const c of [2, 3]) t.fake.openCells.add(c);
  t.pressCell(1, 0);
  await t.calm(8);
  expect(await shut()).toEqual([false, true]);
  for (const f of [press('F5'), press('ArrowRight', { shiftKey: true })]) (f(t), await t.calm(8));
  expect(await shut()).toEqual([false, true]);
  // 본문으로 나오면 다시 켜진다.
  t.pressBody(0);
  await t.calm(8);
  expect(await shut()).toEqual([false, false]);
  await t.close();
});

test('고른 칸에 모양을 입혀도 커서와 보던 자리, 고른 칸이 그대로다: 이어 친 글은 커서 칸에 들어간다', async () => {
  const picked = () => document.querySelectorAll('[data-testid="table-cell-sel"]').length;
  const painter = press('c', { code: 'KeyC', altKey: true });
  for (const [what, act] of [['굵게', bold], ['서식 붙이기', painter]] as const)
    for (const [edit, ask] of DELAYS) {
      const s = await setup({ edit, ask });
      if (act === painter) {
        s.pressBody(0);
        await s.calm(8);
        painter(s);
        await s.calm(8);
      }
      s.pressCell(1, 0);
      await s.calm(8);
      for (const f of [press('F5'), press('ArrowRight', { shiftKey: true }), press('ArrowDown', { shiftKey: true })]) (f(s), await s.calm(8));
      expect([what, picked()]).toEqual([what, 4]);
      // 커서가 화면 위로 지나간 자리를 본다.
      s.view().scrollTop = 700;
      s.view().dispatchEvent(new Event('scroll'));
      await s.calm(8);
      const n = edits(s).length;
      act(s);
      await s.calm(12);
      expect([what, edit, edits(s).slice(n).map((c) => c.length), picked(), s.view().scrollTop]).toEqual([what, edit, [4], 4, 700]);
      act(s);
      chars('가')(s);
      await s.calm(12);
      expect([what, edit, edits(s).length - n, s.texts()[1][0].endsWith('가'), s.texts()[2][1].endsWith('가'), picked()]).toEqual([what, edit, 3, true, false, 0]);
      await s.close();
      document.body.innerHTML = '';
    }
});

test('고른 칸을 비우거나 잘라내도 커서는 그 칸에, 보던 자리는 그대로 남는다: 이어 친 글은 커서 칸에 들어간다', async () => {
  const picked = () => document.querySelectorAll('[data-testid="table-cell-sel"]').length;
  for (const [what, act] of [['지우기', press('Delete')], ['잘라내기', copy('cut')]] as const)
    for (const [edit, ask] of DELAYS) {
      const s = await setup({ edit, ask });
      // 글 한가운데다: 지운 뒤에는 없는 자리.
      for (const f of [front(1, 0), chars('나다'), press('F5'), press('ArrowRight', { shiftKey: true }), press('ArrowDown', { shiftKey: true })]) (await f(s), await s.calm(8));
      s.view().scrollTop = 700;
      s.view().dispatchEvent(new Event('scroll'));
      await s.calm(8);
      act(s);
      await s.calm(12);
      const cells = () => [1, 2].map((r) => s.texts()[r].slice(0, 2));
      expect([what, edit, cells(), picked(), s.view().scrollTop]).toEqual([what, edit, [['', ''], ['', '']], 4, 700]);
      chars('가')(s);
      await s.calm(12);
      expect([what, edit, cells(), picked(), s.notice()]).toEqual([what, edit, [['가', ''], ['', '']], 0, '']);
      await s.close();
      document.body.innerHTML = '';
    }
});

test('고른 칸을 비우고 치자마자 탭을 떠나도 친 글은 커서 칸에 들어간다', async () => {
  for (const [edit, ask] of DELAYS) {
    const s = await setup({ edit, ask });
    s.pressCell(1, 0);
    await s.calm(8);
    drag([1, 0], [2, 1])(s);
    await s.calm(8);
    press('Delete')(s);
    chars('가')(s);
    s.go('나.hwp');
    await s.calm(12);
    expect([edit, [1, 2].map((r) => s.texts()[r].slice(0, 2))]).toEqual([edit, [['가', ''], ['', '']]]);
    await s.close();
    document.body.innerHTML = '';
  }
});

describe('커서가 없는 칸들을 골라 비우면 이어 친 글은 고르기를 시작한 칸에 들어간다', () => {
  const [right, down, wide] = [press('ArrowRight'), press('ArrowDown'), { shiftKey: true }];
  /** 고르기까지의 차례와, 비우고 '가'를 친 뒤의 둘째·셋째 줄. */
  const PICKS: [string, ((s: TestApp) => unknown)[], string[][]][] = [
    ['커서를 글 가운데에 두고 옆 칸', [front(1, 0), chars('나다'), press('F5'), right], [['나다D', '가', 'F'], ['G', 'H', 'I']]],
    ['옆 칸부터 넓힌 네 칸', [press('F5'), right, press('ArrowRight', wide), press('ArrowDown', wide)], [['D', '가', ''], ['G', '', '']]],
    ['끝 칸에서 거꾸로 넓힌 네 칸', [press('F5'), right, right, down, press('ArrowLeft', wide), press('ArrowUp', wide)], [['D', '', ''], ['G', '', '가']]],
    ['칸 묶음을 붙인 뒤 옆 칸', [paste(GRID), right], [['ㄷ', '가', 'F'], ['ㅁ', 'ㅂ', 'I']]],
    ['이미 빈 옆 칸', [cell(1, 1), press('F5'), press('Delete'), cell(1, 0), press('F5'), right], [['D', '가', 'F'], ['G', 'H', 'I']]],
  ];
  const rows = (s: TestApp) => s.texts().slice(1);
  const SOON = { edit: 12, ask: 2 };
  const ready = async (steps: ((s: TestApp) => unknown)[], delay: { edit: number; ask: number }) => {
    const s = await setup(delay);
    s.pressCell(1, 0);
    await s.calm(8);
    for (const f of steps) (await f(s), await s.calm(8));
    return s;
  };
  for (const [what, act] of [['지우기', press('Delete')], ['잘라내기', copy('cut')]] as const)
    for (const [which, steps, want] of PICKS)
      test(`${what}: ${which}`, async () => {
        const s = await ready(steps, SOON);
        // 보던 자리는 그대로다.
        s.view().scrollTop = 700;
        s.view().dispatchEvent(new Event('scroll'));
        await s.calm(8);
        const picked = look(s, os).cells;
        act(s);
        await s.calm(12);
        expect([s.view().scrollTop, look(s, os).cells]).toEqual([700, picked]);
        chars('가')(s);
        await s.calm(12);
        expect([rows(s), look(s, os).cells, s.notice()]).toEqual([want, [], '']);
      });

  test('안쪽 표의 칸을 눌러 바깥 칸들을 끌어 고른 때도 누른 바깥 칸에 들어간다', async () => {
    // 안에 표가 든 칸은 잘라내도 글이 남는다.
    for (const [what, act, want, said] of [['지우기', press('Delete'), ['가', ''], ''], ['잘라내기', copy('cut'), ['가다', ''], TABLE_TEXT.cutKept(1)]] as const) {
      const s = await setup(SOON, undefined, (f) => f.addNestedTableSample('가.hwp', 0));
      const [from, to] = [await s.box(1, 1, 1), await s.box(1, 1)].map((b) => ({ ...s.point(b.x + b.w / 2, b.y + b.h / 2), button: 0, buttons: 1, bubbles: true, cancelable: true }));
      s.view().dispatchEvent(new PointerEvent('pointerdown', from));
      await s.calm(8);
      for (const at of [from, to]) window.dispatchEvent(new PointerEvent('pointermove', at));
      window.dispatchEvent(new PointerEvent('pointerup', { ...to, buttons: 0 }));
      await s.calm(8);
      const picked = look(s, os).cells;
      expect([what, picked.length, rows(s)[0]]).toEqual([what, 2, ['다', '라']]);
      s.view().scrollTop = 700;
      s.view().dispatchEvent(new Event('scroll'));
      await s.calm(8);
      act(s);
      await s.calm(12);
      expect([what, s.view().scrollTop, look(s, os).cells, s.notice()]).toEqual([what, 700, picked, said]);
      chars('가')(s);
      await s.calm(12);
      expect([what, rows(s)[0]]).toEqual([what, want]);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('치자마자 탭을 떠나도 그렇다', async () => {
    for (const [which, steps, want] of [PICKS[0], PICKS[PICKS.length - 1]])
      for (const [edit, ask] of DELAYS) {
        const s = await ready(steps, { edit, ask });
        press('Delete')(s);
        chars('가')(s);
        s.go('나.hwp');
        await s.calm(12);
        expect([which, edit, rows(s)]).toEqual([which, edit, want]);
        await s.close();
        document.body.innerHTML = '';
      }
  });
});

test('고른 칸에서 여러 쪽 떨어진 곳을 보며 모양을 거듭 주어도 고른 칸에 들어간다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  s.pressBody(7);
  await s.calm(8);
  paste('줄\n'.repeat(120))(s);
  await s.calm(8);
  // 붙인 글의 끝을 따라간 화면을 표로 되돌린다.
  expect(s.view().scrollTop).toBeGreaterThan(1000);
  s.view().scrollTop = 0;
  s.view().dispatchEvent(new Event('scroll'));
  await s.calm(8);
  s.pressCell(1, 0);
  await s.calm(8);
  for (const f of [press('F5'), press('ArrowRight', { shiftKey: true }), press('ArrowDown', { shiftKey: true })]) (f(s), await s.calm(8));
  s.view().scrollTop = 6000;
  s.view().dispatchEvent(new Event('scroll'));
  await s.calm(8);
  const n = edits(s).length;
  for (const want of ['굵게 켬', '굵게 끔', '굵게 켬']) {
    bold(s);
    await s.calm(12);
    expect([want, s.notice(), s.view().scrollTop]).toEqual([want, want, 6000]);
  }
  expect(edits(s).slice(n).map((c) => c.length)).toEqual([4, 4, 4]);
});

test('고른 칸에 글자가 없으면 했다고 하지 않고, 고르기가 사라졌으면 그렇게 알린다', async () => {
  const s = await setup({ edit: 0, ask: 0 });
  s.pressCell(1, 0);
  await s.calm(8);
  drag([1, 0], [1, 1])(s);
  await s.calm(8);
  press('Delete')(s);
  await s.calm(8);
  press('b', { ctrlKey: true, code: 'KeyB' })(s);
  await s.calm(8);
  expect(s.notice()).toBe(FORMAT_TEXT.noLetters);
  chars('가')(s);
  await s.calm(8);
  drag([1, 0], [1, 1])(s);
  await s.calm(8);
  const n = edits(s).length;
  undo(s);
  press('b', { ctrlKey: true, code: 'KeyB' })(s);
  await s.calm(12);
  expect([edits(s).length, s.notice()]).toEqual([n, TABLE_TEXT.lost]);
  await s.close();
  document.body.innerHTML = '';
});

test('칸을 고른 채 되돌리고 곧바로 붙이면 다른 곳에 넣지 않고 알린다', async () => {
  for (const text of ['글', GRID])
    for (const [edit, ask] of DELAYS) {
      const s = await setup({ edit, ask });
      s.pressBody(6);
      chars('가')(s);
      await s.calm(8);
      drag([1, 0], [1, 1])(s);
      await s.calm(8);
      undo(s);
      paste(text)(s);
      await s.calm(12);
      const { body, tables } = look(s, os);
      expect([edit, { body, tables }, s.notice()]).toEqual([edit, START, TABLE_TEXT.lost]);
      // 고르기가 풀린 것을 보고 붙이면 커서 자리에 들어간다.
      paste('글')(s);
      await s.calm(12);
      expect([edit, look(s, os).body.join('|')]).toEqual([edit, START.body.join('|').replace('표 뒤', '글표 뒤')]);
      await s.close();
      document.body.innerHTML = '';
    }
});

describe('미뤄 둔 S가 돌기 전에 이어 한 것', () => {
  const S = letter('s', 'KeyS');
  const run = async (steps: ((s: TestApp) => void)[]) => {
    const delay = { edit: 0, ask: 0 };
    const s = await setup(delay);
    s.pressCell(1, 0);
    await s.calm();
    [delay.edit, delay.ask] = [40, 5];
    for (const f of [press('Enter', { ctrlKey: true }), press('F5'), S, ...steps]) f(s);
    await s.calm(12);
    return { s, bar: bar(), here: document.activeElement === s.ta() };
  };

  test('아무것도 하지 않았으면 막대가 열린다', async () => {
    expect(await run([])).toMatchObject({ bar: '/나누기 ', here: false });
  });

  for (const [what, steps] of [
    ['글을 쳤으면', [chars('2'), chars('x'), chars('1')]],
    ['한글을 쳤으면', [(s: TestApp) => void hangul('한')(s)]],
    ['다른 칸을 누르고 쳤으면', [cell(2, 2), chars('가')]],
    ['다른 칸을 눌렀으면', [cell(2, 2)]],
  ] as [string, ((s: TestApp) => void)[]][])
    test(`${what} 막대를 열지 않고 알린다: 초점은 종이에 있다`, async () => {
      const seen = await run(steps);
      expect([seen.bar, seen.here, seen.s.notice()]).toEqual(['', true, TABLE_TEXT.splitPassed]);
    });
});

describe('표를 고친 답은 왔고 새 목록은 아직일 때', () => {
  /** (1,0)~(1,1)을 합치고 목록만 붙든 뒤 `keys`를 누른다. `ms` 뒤에 목록을 놓아준다. */
  const merged = async (ms: number, keys: ((s: TestApp) => void)[]) => {
    const s = await setup({ edit: 0, ask: 0 });
    drag([1, 0], [1, 1])(s);
    await s.calm(8);
    const real = s.fake.tables.bind(s.fake);
    let open = () => {};
    const gate = new Promise<void>((r) => (open = r));
    s.fake.tables = async (...a) => (await gate, real(...a));
    letter('m', 'KeyM')(s);
    for (let i = 0; i < 400 && s.texts()[1].length === 3; i++) await sleep(5);
    await s.flush(30);
    for (const f of keys) f(s);
    await s.flush(ms);
    const said = s.notice();
    const floating = [...document.querySelectorAll('.overlay .preview')].map((el) => el.textContent);
    open();
    await s.calm(12);
    return { s, said, floating };
  };
  const right = press('ArrowRight');

  test('화살표와 Tab, Esc는 새 목록이 온 뒤 새 짜임으로 듣는다', async () => {
    const cases: [string, ((s: TestApp) => void)[]][] = [
      ['오른쪽 칸을 지운다', [right, press('Delete')]],
      ['오른쪽 칸에 친다', [press('Tab'), chars('가')]],
      ['푼 칸에 친다', [press('Escape'), chars('가')]],
    ];
    for (const [what, keys] of cases) {
      const want = await merged(0, []);
      for (const f of keys) {
        f(want.s);
        await want.s.calm(8);
      }
      const seen = look(want.s, os);
      await want.s.close();
      document.body.innerHTML = '';
      const now = await merged(60, keys);
      expect(look(now.s, os), what).toEqual(seen);
      await now.s.close();
      document.body.innerHTML = '';
    }
  });

  test('미뤄 둔 Tab 뒤에 친 글은 옮길 때까지 옛 칸에 보이지 않는다', async () => {
    const { s, floating } = await merged(60, [press('Tab'), chars('가')]);
    expect(floating).toEqual([]);
    expect(s.texts()[1].join('|')).toContain('가');
  });

  test('끝내 오지 않으면 옛 짜임으로 옮기지 않고 알린다', async () => {
    const { s, said } = await merged(2_300, [right]);
    expect(said).toBe(TABLE_TEXT.late);
    press('Delete')(s);
    await s.calm(12);
    expect(s.texts()[1]).toEqual(['', 'F']);
  });
});

test('미뤄 둔 S는 부른 문서의 입력 막대를 연다: 그사이 간 문서의 막대와 초점은 그대로다', async () => {
  const input = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
  const run = async (edit: number, ask: number, wait: boolean) => {
    const s = await setup({ edit, ask });
    const rest = () => (wait ? s.calm(8) : undefined);
    s.go('나.hwp');
    input().value = '적어 둔 말';
    input().dispatchEvent(new Event('input', { bubbles: true }));
    s.go('가.hwp');
    s.pressCell(1, 0);
    await s.calm(8);
    paste(GRID)(s);
    await rest();
    letter('s', 'KeyS')(s);
    await rest();
    s.go('나.hwp');
    s.ta().focus();
    await s.calm(12);
    const there = [bar(), document.activeElement === s.ta()];
    s.go('가.hwp');
    await s.calm(8);
    const back = bar();
    await s.close();
    document.body.innerHTML = '';
    return { there, back };
  };
  const want = await run(0, 0, true);
  expect(want).toEqual({ there: ['적어 둔 말', true], back: '/나누기 ' });
  for (const [edit, ask] of [...DELAYS, [60, 5]] as const) expect(await run(edit, ask, false), `고침 ${edit}ms, 물음 ${ask}ms`).toEqual(want);
});

for (const seed of SEEDS) {
  test(`씨앗 ${seed}: 답이 아무 때나 와도 하나씩 기다린 것과 같다`, async () => {
    const d = dice(1000 + seed);
    const ops: Op[] = [];
    let composing = '';
    for (let i = 0; i < STEPS; i++) {
      const op = draw(d, composing);
      ops.push(op);
      composing = op.do === 'compose' ? op.text : op.do === 'commit' ? '' : composing;
    }
    if (composing !== '') ops.push({ do: 'commit', text: composing });
    const run = async (random: boolean) => {
      os().board = '';
      waits.copied = waits.cut = false;
      const late = dice(5000 + seed);
      let on = random;
      const s = await setup({
        get edit() { return on ? late.pick([0, 0, 4, 15, 45]) : 0; },
        get ask() { return on ? late.pick([0, 0, 1, 6, 25]) : 0; },
      });
      s.pressCell(1, 0);
      for (const op of ops) {
        await play(s, op, os);
        if (!random) await s.calm(5, 4);
      }
      const out = await finish(s, os, () => (on = false));
      await s.close();
      document.body.innerHTML = '';
      return out;
    };
    const want = await run(false);
    expect(await run(true), ops.map((o) => JSON.stringify(o)).join('\n')).toEqual(want);
    expect(want.first).toEqual(START);
  });
}

/** 칸을 고르고 고르기로 고치는 글쇠를 고루 섞은 것. 끌기는 누른 때 보이는 표에서 칸을 정하므로 앞선 일이 끝난 뒤에 한다. */
const POOL: [string, (s: TestApp) => unknown][] = [
  ['붙이기 2×2', paste(GRID)],
  ['붙이기 1×2', paste('1\t2')],
  ['붙이기 한 칸', paste('글')],
  ['붙이기 두 줄', paste('두 줄\n글')],
  ['Delete', press('Delete')],
  ['Backspace', press('Backspace')],
  ['Ctrl+Backspace', press('Backspace', { ctrlKey: true })],
  ['F5', press('F5')],
  ['F5', press('F5')],
  ['Esc', press('Escape')],
  ['Tab', press('Tab')],
  ['Shift+Tab', press('Tab', { shiftKey: true })],
  ['→', press('ArrowRight')],
  ['↓', press('ArrowDown')],
  ['Shift+→', press('ArrowRight', { shiftKey: true })],
  ['Shift+↓', press('ArrowDown', { shiftKey: true })],
  ['Shift+↑', press('ArrowUp', { shiftKey: true })],
  ['가', chars('가')],
  ['나다', chars('나다')],
  ['m', letter('m', 'KeyM')],
  ['Enter', press('Enter')],
  ['Ctrl+Enter', press('Enter', { ctrlKey: true })],
  ['칸 (1,1)', cell(1, 1)],
  ['칸 (0,2)', cell(0, 2)],
  ['끌기', async (s) => (await s.calm(8), drag([1, 0], [1, 1])(s))],
  ['끌기', async (s) => (await s.calm(8), drag([1, 1], [2, 2])(s))],
];

for (const seed of SEEDS) {
  test(`씨앗 ${seed}: 칸 글쇠를 아무렇게나 이어 눌러도 하나씩 기다린 것과 같다`, async () => {
    const d = dice(3000 + seed);
    const steps = Array.from({ length: STEPS }, () => d.pick(POOL));
    const run = async (random: boolean) => {
      os().board = '';
      const late = dice(7000 + seed);
      const s = await setup({
        get edit() { return random ? late.pick([0, 0, 4, 15, 45]) : 0; },
        get ask() { return random ? late.pick([0, 0, 1, 6, 25]) : 0; },
      });
      s.pressCell(1, 0);
      await s.calm();
      const seen: unknown[] = [];
      for (const [what, f] of steps) {
        await f(s);
        if (random) continue;
        await s.calm(6);
        seen.push([what, s.texts(), look(s, os).cells.length]);
      }
      await s.calm(12);
      const end = look(s, os);
      await s.close();
      document.body.innerHTML = '';
      return { end, seen };
    };
    const want = await run(false);
    expect((await run(true)).end, want.seen.map((x) => JSON.stringify(x)).join('\n')).toEqual(want.end);
  });
}

// ---- 한 문단에 표가 둘이고 그 앞에 사진이 끼는 문서 ----

/** 둘째 표가 놓이는 곳까지의 거리(쪽 px). */
const BELOW = 200;

/**
 * `가.hwp`의 문단 1에 표를 하나 더 두고(글은 `ㄱ`부터), 핵심부처럼 그 문단의 그림도 컨트롤 순번을 차지하게 한다: 앞에 그림이 들어오면
 * 표의 순번이 하나씩 밀린다.
 */
async function twoTables(delay: { edit: number; ask: number }) {
  const s = await setup(delay);
  s.go('나.hwp');
  await s.calm();
  type Table = { para: number; cells: { text: string }[] };
  type Inner = { model(id: string): { tables: Table[]; pics: { para: number }[] }; placeTables(t: Table[]): { ref: { control: number }; y: number; boxes: { y: number }[] }[] };
  const inner = s.fake as unknown as Inner;
  const m = inner.model(s.a);
  const twin = structuredClone(m.tables[0]);
  twin.cells.forEach((c, i) => (c.text = '가나다라마바사아'[i].repeat(2)));
  m.tables.push(twin);
  const place = inner.placeTables.bind(s.fake);
  inner.placeTables = (t) =>
    place(t).map((p) => (p.ref.control === 0 ? p : { ...p, y: p.y + BELOW, boxes: p.boxes.map((b) => ({ ...b, y: b.y + BELOW })) }));
  const moved = (v: unknown, by: number): unknown => {
    if (Array.isArray(v)) return v.map((x) => moved(x, by));
    if (!v || typeof v !== 'object') return v;
    const o = Object.fromEntries(Object.entries(v).map(([k, x]) => [k, k === 'picture' ? x : moved(x, by)])) as Record<string, unknown>;
    if (o.para !== 1 || !Array.isArray(o.cell)) return o;
    if (o.cell.length > 0) o.cell = (o.cell as { control: number }[]).map((c, i) => (i === 0 ? { ...c, control: c.control + by } : c));
    else if (typeof o.control === 'number') o.control += by;
    return o;
  };
  const f = s.fake as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>;
  for (const name of ['docEdit', 'docUndo', 'docRedo', 'docCompose', 'docHit', 'docCaret', 'docSelect', 'docMove', 'docText', 'tables', 'docFormat']) {
    const real = f[name].bind(s.fake);
    const pics = () => inner.model(s.a).pics.filter((p) => p.para === 1).length;
    f[name] = async (...a) => {
      if (a[0] !== s.a) return real(...a);
      const before = pics();
      const r = await real(...a.map((x) => moved(x, -before)));
      return moved(r, pics());
    };
  }
  s.go('가.hwp');
  await s.calm();
  /** 표 `n`(위부터)의 칸들을 끌 준비를 한다. 돌려준 함수가 끈다. */
  const aim = async (from: [number, number], to: [number, number], n = 1) => {
    const init = async ([r, c]: [number, number]) => {
      const b = await s.box(r, c, n);
      return { ...s.point(b.x + b.w / 2, b.y + b.h / 2), button: 0, buttons: 1, bubbles: true, cancelable: true };
    };
    return drawn(await init(from), await init(to));
  };
  /** 쪽 px의 두 점을 끌 준비를 한다. */
  const pull = ([x1, y1]: [number, number], [x2, y2]: [number, number]) => {
    const init = (x: number, y: number) => ({ ...s.point(x, y), button: 0, buttons: 1, bubbles: true, cancelable: true });
    return drawn(init(x1, y1), init(x2, y2));
  };
  const drawn = (a: PointerEventInit, b: PointerEventInit) => {
    return () => {
      s.view().dispatchEvent(new PointerEvent('pointerdown', a));
      window.dispatchEvent(new PointerEvent('pointermove', a));
      window.dispatchEvent(new PointerEvent('pointermove', b));
      window.dispatchEvent(new PointerEvent('pointerup', { ...b, buttons: 0 }));
      flushSync();
    };
  };
  /** 아래 표의 칸을 끌어 고른다. */
  const pick = async (from: [number, number], to: [number, number]) => (await aim(from, to))();
  /** 그 문단 맨 앞에 사진을 붙인다. 돌려준 함수를 부를 때까지 바꾸는 중이다. */
  const picture = async () => {
    s.press(FAKE_MODEL.originX + 1, FAKE_MODEL.originY + 1.5 * FAKE_MODEL.lineHeight);
    await s.calm();
    let open = () => {};
    photo.gate = new Promise<void>((r) => (open = r));
    const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 50, 0, 0, 0, 50, 8, 6, 0, 0, 0]);
    const file = new File([bytes as BlobPart], 'a.png', { type: 'image/png' });
    const e = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(e, 'clipboardData', { value: { getData: () => '', items: [{ kind: 'file', type: file.type, getAsFile: () => file }], files: [file] } });
    s.ta().dispatchEvent(e);
    await s.calm();
    return open;
  };
  return { ...s, aim, pull, pick, picture, pics: () => inner.model(s.a).pics.length };
}

const UPPER = [['합침', 'C'], ['D', 'E', 'F'], ['G', 'H', 'I']];
const LOWER = [['가가', '나나'], ['다다', '라라', '마마'], ['바바', '사사', '아아']];
const cleared = (t: string[][]) => t.map((r, i) => (i === 1 ? ['', '', r[2]] : r));

describe('표의 순번이 밀리는 동안', () => {
  const inserted = async (s: Awaited<ReturnType<typeof twoTables>>) => {
    for (let i = 0; i < 400 && s.pics() === 0; i++) await sleep(5);
  };
  /** 아래 표의 칸 둘을 고른 뒤, 사진이 들어가는 사이의 어느 때 할 일. */
  const during = async (when: '넣는 중' | '목록 전', act: (s: TestApp) => void) => {
    const delay = { edit: 0, ask: 0 };
    const s = await twoTables(delay);
    const go = await s.picture();
    await s.pick([1, 0], [1, 1]);
    await s.calm();
    if (when === '넣는 중') delay.edit = 80;
    else delay.ask = 60;
    go();
    if (when === '넣는 중') await sleep(30);
    else await inserted(s);
    expect(s.pics()).toBe(when === '넣는 중' ? 0 : 1);
    act(s);
    await s.calm(12);
    expect(s.pics()).toBe(1);
    return s;
  };

  for (const when of ['넣는 중', '목록 전'] as const) {
    test(`Delete는 고른 표의 칸을 지운다(${when})`, async () => {
      const s = await during(when, press('Delete'));
      expect([s.texts(0), s.texts(1)]).toEqual([UPPER, cleared(LOWER)]);
    });

    test(`붙이기와 잘라내기, 칸 명령도 고른 표에 한다(${when})`, async () => {
      const p = await during(when, paste('글'));
      expect([p.texts(0), p.texts(1)]).toEqual([UPPER, LOWER.map((r, i) => (i === 1 ? ['글', '글', r[2]] : r))]);
      await p.close();
      document.body.innerHTML = '';
      const c = await during(when, copy('cut'));
      expect([c.texts(0), c.texts(1), os().board]).toEqual([UPPER, cleared(LOWER), '다다\t라라']);
      await c.close();
      document.body.innerHTML = '';
      const m = await during(when, letter('m', 'KeyM'));
      expect([m.texts(0), m.texts(1).map((r) => r.length)]).toEqual([UPPER, [2, 2, 3]]);
    });
  }

  test('되돌리기의 답이 오기 전에 누른 Delete는 아무것도 지우지 않고 알린다', async () => {
    const delay = { edit: 0, ask: 0 };
    const s = await twoTables(delay);
    (await s.picture())();
    await inserted(s);
    await s.calm();
    await s.pick([1, 0], [1, 1]);
    await s.calm();
    delay.edit = 60;
    key(s.ta(), 'z', { ctrlKey: true });
    key(s.ta(), 'Delete');
    await s.calm(12);
    expect([s.pics(), s.texts(0), s.texts(1), s.fake.textOf(s.a)]).toEqual([0, UPPER, LOWER, START.body]);
    expect(s.notice()).toBe(TABLE_TEXT.lost);
  });

  describe('되돌린 답은 왔고 표 목록은 아직일 때 끌어 고르면', () => {
    const then: [string, ((s: TestApp) => void)[], string[][], string[][]][] = [
      ['지우기는 보이는 표의 칸을 지운다', [press('Delete')], cleared(UPPER), LOWER],
      ['붙이기는 보이는 표의 칸에 한다', [paste('글')], UPPER.map((r, i) => (i === 1 ? ['글', '글', r[2]] : r)), LOWER],
      ['친 글은 누른 칸에 들어간다', [chars('가')], UPPER.map((r, i) => (i === 1 ? [r[0] === 'D' ? 'D가' : r[0], r[1], r[2]] : r)), LOWER],
      ['그대로 두면 보이는 표에 칸 고르기가 뜬다', [], UPPER, LOWER],
    ];
    for (const [what, acts, upper, lower] of then)
      test(what, async () => {
        const s = await twoTables({ edit: 0, ask: 0 });
        (await s.picture())();
        await inserted(s);
        await s.calm();
        const drag = await s.aim([1, 0], [1, 1], 0);
        const real = s.fake.tables.bind(s.fake);
        let open = () => {};
        const gate = new Promise<void>((r) => (open = r));
        s.fake.tables = async (...a) => (await gate, real(...a));
        undo(s);
        for (let i = 0; i < 400 && s.pics() === 1; i++) await sleep(5);
        await s.flush(30);
        drag();
        for (const f of acts) f(s);
        await s.flush(30);
        open();
        await s.calm(12);
        expect([s.pics(), s.texts(0), s.texts(1), s.notice()]).toEqual([0, upper, lower, '']);
        if (acts.length > 0) return;
        const tops = [...s.view().querySelectorAll<HTMLElement>('.table-cell-sel')].map((e) => parseFloat(e.style.top));
        const { clientY } = s.point(0, (await s.box(2, 0, 0)).y);
        expect([tops.length, tops.every((y) => y < clientY)]).toEqual([2, true]);
        press('Delete')(s);
        await s.calm(12);
        expect([s.texts(0), s.texts(1)]).toEqual([cleared(UPPER), LOWER]);
      });
  });

  describe('되돌린 뒤 표 목록이 끝내 오지 않을 때 끌면', () => {
    /** 되돌린 뒤 목록을 2.3초 붙들고, 두 점(쪽 px)을 끌고 `acts`를 한다. */
    const late = async (from: (s: TestApp) => Promise<[number, number]>, to: (s: TestApp) => Promise<[number, number]>, acts: ((s: TestApp) => void)[]) => {
      const s = await twoTables({ edit: 0, ask: 0 });
      (await s.picture())();
      await inserted(s);
      await s.calm();
      const drag = s.pull(await from(s), await to(s));
      const real = s.fake.tables.bind(s.fake);
      let open = () => {};
      const gate = new Promise<void>((r) => (open = r));
      s.fake.tables = async (...a) => (await gate, real(...a));
      undo(s);
      for (let i = 0; i < 400 && s.pics() === 1; i++) await sleep(5);
      await s.flush(30);
      drag();
      for (const f of acts) f(s);
      await s.flush(2_400);
      const said = s.notice();
      open();
      await s.calm(12);
      return { s, said };
    };
    const at = (row: number, col: number, x = 0.5) => async (s: TestApp): Promise<[number, number]> => {
      const b = await s.box(row, col, 0);
      return [b.x + b.w * x, b.y + b.h / 2];
    };
    const line = (para: number, col: number) => async (): Promise<[number, number]> => [
      FAKE_MODEL.originX + col * FAKE_MODEL.charWidth + 1,
      FAKE_MODEL.originY + (para + 0.5) * FAKE_MODEL.lineHeight,
    ];

    for (const [what, act] of [['Delete', press('Delete')], ['Backspace', press('Backspace')], ['글 붙이기', paste('글')], ['칸 묶음 붙이기', paste(GRID)], ['잘라내기', copy('cut')], ['M', letter('m', 'KeyM')], ['S', letter('s', 'KeyS')]] as const)
      test(`칸을 넘었으면 ${what}는 아무것도 고치지 않고 알린다`, async () => {
        const { s } = await late(at(1, 0, 0.1), at(1, 1), [act]);
        expect([s.texts(0), s.texts(1), s.fake.textOf(s.a), bar()]).toEqual([UPPER, LOWER, START.body, '']);
        expect([TABLE_TEXT.lost, PAPER_MENU_TEXT.copyFailed]).toContain(s.notice());
      });

    test('칸을 넘었으면 고르지 못했다고 알리고, 친 글은 누른 칸의 글을 지우지 않는다', async () => {
      const { s, said } = await late(at(1, 0, 0.1), at(1, 1), []);
      expect(said).toBe(TABLE_TEXT.late);
      await s.close();
      document.body.innerHTML = '';
      const { s: t } = await late(at(1, 0, 0.1), at(1, 1), [chars('가')]);
      expect([t.texts(0), t.texts(1)]).toEqual([UPPER.map((r, i) => (i === 1 ? ['가D', r[1], r[2]] : r)), LOWER]);
    });

    test('본문이나 한 칸 안의 글을 끈 것은 그대로 글을 고른다', async () => {
      const { s } = await late(line(0, 0), line(0, 2), [press('Delete')]);
      expect([s.fake.textOf(s.a)[0], s.notice()]).toEqual([START.body[0].slice(2), '']);
      await s.close();
      document.body.innerHTML = '';
      // 가짜 핵심부는 칸 안의 글 고르기를 흉내 내지 못한다: 묻는지만 본다.
      const picks = (x: TestApp) => x.fake.calls.filter((c) => c.name === 'doc_select').map((c) => c.args as { anchor: TextPos; focus: TextPos });
      const { s: t, said } = await late(at(1, 0, 0.1), at(1, 0, 0.9), []);
      expect(said).toBe('');
      expect(picks(t).map(({ anchor, focus }) => [anchor.cell[0]?.cell, anchor.offset, focus.cell[0]?.cell, focus.offset])).toEqual([[2, 0, 2, 1]]);
    });
  });

  test('표를 끝내 다시 읽지 못하면 지우지 않고 알린다', async () => {
    const delay = { edit: 0, ask: 0 };
    const s = await twoTables(delay);
    const go = await s.picture();
    await s.pick([1, 0], [1, 1]);
    await s.calm();
    const real = s.fake.tables.bind(s.fake);
    // 핵심부가 다른 표만 말한다(그 표가 없어졌다).
    s.fake.tables = async (...a): Promise<DocTables> => {
      const r = await real(...a);
      return s.pics() === 0 ? r : { ...r, pages: r.pages.map((p) => ({ ...p, tables: p.tables.slice(0, 1) })) };
    };
    delay.edit = 60;
    go();
    await sleep(20);
    key(s.ta(), 'Delete');
    await s.calm(12);
    expect([s.pics(), s.texts(0), s.texts(1)]).toEqual([1, UPPER, LOWER]);
    expect(s.notice()).toBe(TABLE_TEXT.lost);
  });
});
