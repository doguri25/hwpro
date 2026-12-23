// 다른 탭을 보는 동안 숨어서 하던 일을 마치는 문서 보기의 규칙(DocViews·DocView의 `hidden`).
import { describe, expect, test, vi } from 'vitest';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { TABLE_TEXT } from '../table/tableText';
import { STUCK_TEXT } from './docViews.svelte';
import { clip, commit, compose, key, sleep, tabApps, type, type TestApp } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 20_000 });

vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
/** 앱 끝내기 마무리의 단계(Rust가 물으면 부르는 것). */
let exitSteps: () => (() => Promise<void>)[] = () => [];
vi.mock('../native', async (original) => ({
  ...((await original()) as Record<string, unknown>),
  onExitSettle: (f: typeof exitSteps) => ((exitSteps = f), () => {}),
}));

const { os, setup } = tabApps();
const press = (label: string) => [...document.querySelectorAll<HTMLElement>('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === label)!.click();
const names = (s: TestApp, from: number, docId = s.a) => s.fake.calls.slice(from).filter((c) => (c.args as { docId?: string })?.docId === docId).map((c) => c.name);

describe('숨기고 내리는 때', () => {
  test('할 일이 없으면 곧바로 내리고, 있으면 다 한 뒤에 내린다', async () => {
    const s = await setup();
    s.pressCell(1, 0);
    await s.calm();
    s.go('나.hwp');
    expect(s.views()).toHaveLength(1);
    s.go('가.hwp');
    await s.calm();
    type(s.ta(), '가');
    const was = s.view();
    s.go('나.hwp');
    expect(s.views()).toHaveLength(2);
    expect(was.inert).toBe(true);
    expect(was.classList.contains('hidden')).toBe(true);
    // 종이 위 도구와 커서는 그리지 않고, 새 쪽 그림도 부르지 않는다.
    expect(was.querySelector('.caret')).toBeNull();
    const n = s.fake.calls.length;
    await s.calm();
    expect(names(s, n)).toContain('doc_edit');
    expect(names(s, n)).not.toContain('page_svg');
    expect(s.views()).toHaveLength(1);
    expect(was.isConnected).toBe(false);
  });

  test('여러 번 빠르게 오가도 같은 보기를 다시 보이고, 어느 문서의 글도 섞이지 않는다', async () => {
    const s = await setup({ edit: 25, ask: 2 });
    s.pressBody(0);
    await s.calm();
    const was = s.view();
    let want = '';
    for (let i = 0; i < 6; i++) {
      type(s.ta(), String(i));
      want += i;
      s.go('나.hwp');
      type(s.ta(), '나');
      await sleep(i % 3 === 0 ? 0 : 7);
      s.go('가.hwp');
      expect(s.view()).toBe(was);
      expect(s.views().length).toBeLessThanOrEqual(2);
    }
    await s.calm(12);
    expect(s.fake.textOf(s.a)[0]).toBe(`${want}표 앞 문단입니다.`);
    expect(s.fake.textOf(s.b)[0]).toBe('나나나나나나둘째 문서');
    expect(s.views()).toHaveLength(1);
  });

  test('다녀온 뒤에도 커서와 고른 칸이 그대로다(남은 일이 있었으면)', async () => {
    const s = await setup();
    s.pressCell(1, 1);
    await s.calm();
    type(s.ta(), '가');
    s.go('나.hwp');
    s.go('가.hwp');
    type(s.ta(), '나');
    await s.calm(12);
    expect(s.texts()[1]).toEqual(['D', 'E가나', 'F']);
    expect(s.view().querySelector('.caret')).not.toBeNull();
  });

  test('머리말을 만들고 비워 둔 채 떠나면 치우고 내린다', async () => {
    const s = await setup();
    s.pressTwice(300, 40);
    await s.calm(12);
    const zone = () => document.querySelector('.zone-band')?.textContent ?? '';
    expect(zone()).toContain('머리말');
    type(s.ta(), '머');
    key(s.ta(), 'Backspace');
    const from = s.fake.calls.length;
    s.go('나.hwp');
    await s.calm(12);
    const cmds = s.fake.calls.slice(from).filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: { kind: string }[] }).cmds.map((x) => x.kind));
    expect(cmds).toEqual(['MakeZone', 'InsertText', 'DeleteRange', 'DropZone']);
    expect(s.views()).toHaveLength(1);
    expect((await s.fake.docZone(s.a, 0, 'header')).exists).toBe(false);
  });

  test('숨은 동안 쪽 수가 달라져도 돌아오면 지금 쪽 수로 보인다', async () => {
    const s = await setup({ edit: 0, ask: 0 });
    const height = () => parseFloat(s.view().querySelector<HTMLElement>('.canvas')!.style.height);
    const one = height();
    s.pressBody(0);
    await s.calm();
    for (let i = 0; i < 60; i++) key(s.ta(), 'Enter');
    s.go('나.hwp');
    await s.calm(12);
    expect(s.views()).toHaveLength(1);
    expect((await s.fake.docPages(s.a)).pageCount).toBeGreaterThan(1);
    s.go('가.hwp');
    await s.calm();
    expect(height()).toBeGreaterThan(one * 1.5);
  });
});

describe('알림과 초점', () => {
  test('못 한 일은 어느 문서의 일인지와 함께 알린다', async () => {
    const s = await setup();
    s.pressBody(6);
    await s.calm();
    s.fake.rejectNextEdit('ODT_EDIT_UNSUPPORTED');
    clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
    s.go('나.hwp');
    await s.calm(12);
    expect(s.fake.textOf(s.a)[6]).toBe('1\t2표 뒤 문단입니다.');
    expect(s.notice()).toBe(`가.hwp: ${TABLE_TEXT.pasteAsText}`);
  });

  test('거절된 고침도 문서 이름과 함께 알린다. 보고 있는 문서면 이름을 적지 않는다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    s.fake.rejectNextEdit('PART_LOCKED');
    type(s.ta(), '가');
    s.go('나.hwp');
    await s.calm(12);
    expect(s.notice()).toMatch(/^가\.hwp: ./);
    const said = s.notice().slice('가.hwp: '.length);
    s.go('가.hwp');
    s.pressBody(0);
    await s.calm();
    s.fake.rejectNextEdit('PART_LOCKED');
    type(s.ta(), '가');
    await s.calm(12);
    expect(s.notice()).toBe(said);
  });

  test('다 한 일은 말하지 않는다(보고 있을 때만 읽어 준다)', async () => {
    for (const leave of [false, true]) {
      const s = await setup();
      s.pressCell(1, 0);
      await s.calm();
      key(s.ta(), 'Enter', { ctrlKey: true });
      if (leave) s.go('나.hwp');
      await s.calm(12);
      expect(s.texts()).toHaveLength(4);
      expect(s.notice()).toBe(leave ? '' : '줄 넣음');
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('숨은 보기는 끝날 때까지 초점을 빼앗지 않고, 친 글은 보는 문서에만 들어간다', async () => {
    const s = await setup();
    s.pressBody(6);
    await s.calm();
    clip(s.ta(), 'paste', { 'text/plain': '1\t2\n3\t4' });
    type(s.ta(), '뒤');
    s.go('나.hwp');
    await s.flush();
    const mine = s.ta();
    let stolen = 0;
    document.addEventListener('focusin', (e) => {
      if (e.target !== mine && e.target !== s.view()) stolen++;
    });
    for (let i = 0; i < 12; i++) {
      type(s.ta(), '나');
      await s.flush(15);
      expect(document.activeElement).toBe(mine);
    }
    await s.calm(12);
    expect(stolen).toBe(0);
    expect(s.texts(1)).toEqual([['1뒤', '2'], ['3', '4']]);
    expect(s.fake.textOf(s.b)[0]).toBe('나'.repeat(12) + '둘째 문서');
  });

  test('조합 중이던 글은 떠나는 문서에 한 번만 확정해 넣는다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    type(s.ta(), '가');
    compose(s.ta(), '하');
    compose(s.ta(), '한', false);
    const old = s.ta();
    s.go('나.hwp');
    // 입력기가 뒤늦게 보내는 확정은 받지 않는다.
    commit(old, '한');
    await s.calm(12);
    expect(s.fake.committedTextOf(s.a)[0]).toBe('가한표 앞 문단입니다.');
    expect(s.fake.composingOf(s.a)).toBeNull();
    expect(s.fake.textOf(s.b)[0]).toBe('둘째 문서');
  });
});

describe('닫기·끝내기·저장·되돌리기', () => {
  /** 글을 치고 표를 붙이고 곧바로 탭을 바꾼다. */
  const leaveBusy = async () => {
    const s = await setup();
    s.pressCell(1, 0);
    await s.calm();
    type(s.ta(), '가');
    key(s.ta(), 'Tab');
    clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
    const from = s.fake.calls.length;
    s.go('나.hwp');
    return { s, from };
  };
  /** `last` 뒤에는 고침이 없다. */
  const editsBefore = (calls: string[], last: string) => {
    expect(calls).toContain(last);
    expect(calls.lastIndexOf('doc_edit')).toBeGreaterThan(-1);
    expect(calls.lastIndexOf('doc_edit')).toBeLessThan(calls.indexOf(last));
  };

  test('숨은 문서를 닫으면 하던 일을 다 하고 저장한 뒤 닫는다', async () => {
    const { s, from } = await leaveBusy();
    press('가.hwp 닫기');
    await s.calm(15);
    const calls = names(s, from);
    editsBefore(calls, 'doc_flush');
    expect(calls.filter((c) => c === 'doc_edit').length).toBeGreaterThanOrEqual(2);
    expect(calls).toContain('doc_close');
    expect(s.views()).toHaveLength(1);
    expect(document.querySelectorAll('[role="tab"]')).toHaveLength(1);
  });

  test('앱을 끝낼 때 숨은 문서의 일까지 기다린다', async () => {
    const { s } = await leaveBusy();
    for (const step of exitSteps()) await step();
    expect(s.texts()[1]).toEqual(['D가', '1', '2']);
  });

  test('다녀와서 곧바로 저장해도 앞선 일이 다 들어간 뒤에 저장한다', async () => {
    const { s, from } = await leaveBusy();
    s.go('가.hwp');
    key(s.ta(), 's', { ctrlKey: true });
    await s.calm(15);
    editsBefore(names(s, from), 'doc_flush');
    expect(s.texts()[1]).toEqual(['D가', '1', '2']);
  });

  test('받은 원본으로 되돌리면 앞선 일이 되돌린 문서에 들어가지 않고, 보기는 새로 뜬다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    type(s.ta(), '처음');
    await s.calm();
    // 첫 저장 때 받은 원본을 보관한다.
    key(s.ta(), 's', { ctrlKey: true });
    await s.calm(12);
    const from = s.fake.calls.length;
    type(s.ta(), '가');
    key(s.ta(), 'Enter');
    type(s.ta(), '나');
    s.go('나.hwp');
    s.go('가.hwp');
    document.querySelector<HTMLElement>('button.state')!.click();
    await s.flush();
    press('받은 원본으로 되돌리기');
    await s.flush();
    const was = s.view();
    press('되돌리기');
    await s.calm(15);
    editsBefore(names(s, from), 'doc_revert_original');
    expect(s.fake.textOf(s.a)[0]).toBe('표 앞 문단입니다.');
    expect(s.view()).not.toBe(was);
    expect(s.views()).toHaveLength(1);
  });
});

describe('멈춰 버린 일', () => {
  test('문서가 답하지 않으면 한도 뒤에 남은 일을 그만두고 문서 이름과 함께 알린다', async () => {
    const s = await setup();
    s.pressCell(1, 0);
    await s.calm();
    s.fake.docEdit = () => new Promise(() => {});
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    type(s.ta(), '가');
    clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
    s.go('나.hwp');
    await vi.advanceTimersByTimeAsync(29_000);
    expect(s.views()).toHaveLength(2);
    // 떠난 뒤에 받은 답이 있으면 한도를 한 번 더 기다린다.
    for (let i = 0; i < 35 && s.views().length === 2; i++) await vi.advanceTimersByTimeAsync(1_000);
    expect(s.notice()).toBe(`가.hwp: ${STUCK_TEXT}`);
    expect(s.views()).toHaveLength(1);
    expect(s.view().classList.contains('hidden')).toBe(false);
  });

  test('느려도 나아가고 있으면 기다린다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    const edit = s.fake.docEdit.bind(s.fake);
    s.fake.docEdit = async (...a) => (await sleep(20_000), edit(...a));
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    for (const t of ['가', '\n', '나', '\n', '다']) t === '\n' ? key(s.ta(), 'Enter') : type(s.ta(), t);
    s.go('나.hwp');
    await vi.advanceTimersByTimeAsync(150_000);
    expect(s.notice()).toBe('');
    expect(s.fake.textOf(s.a).slice(0, 3)).toEqual(['가', '나', '다표 앞 문단입니다.']);
    expect(s.views()).toHaveLength(1);
  });

  test('클립보드가 답하지 않으면 붙이기만 그만두고 뒤의 글은 들어간다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    os().read = () => new Promise(() => {});
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    // 서식 없이 붙이기는 클립보드를 직접 읽는다.
    key(s.ta(), 'v', { ctrlKey: true, shiftKey: true });
    type(s.ta(), '뒤');
    s.go('나.hwp');
    await vi.advanceTimersByTimeAsync(20_000);
    expect(s.fake.textOf(s.a)[0]).toBe('뒤표 앞 문단입니다.');
    expect(s.views()).toHaveLength(1);
    expect(s.notice()).not.toContain(STUCK_TEXT);
  });

  test('클립보드에 쓰지 못하면 잘라낸 칸의 글을 지우지 않고 문서 이름과 함께 알린다', async () => {
    const s = await setup();
    s.pressCell(1, 0);
    await s.calm();
    os().write = () => new Promise(() => {});
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    key(s.ta(), 'F5');
    clip(s.ta(), 'cut');
    s.go('나.hwp');
    await vi.advanceTimersByTimeAsync(16_000);
    expect(s.notice()).toBe(`가.hwp: ${PAPER_MENU_TEXT.copyFailed}`);
    expect(s.texts()[1]).toEqual(['D', 'E', 'F']);
    expect(s.views()).toHaveLength(1);
  });
});
