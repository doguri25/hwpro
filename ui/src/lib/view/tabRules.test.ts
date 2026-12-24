// 다른 탭을 보는 동안 숨어서 하던 일을 마치는 문서 보기의 규칙(DocViews·DocView의 `hidden`).
import { describe, expect, test, vi } from 'vitest';
import { EXIT_TEXT } from '../chrome/saveText';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { PAINTER_TEXT } from '../format/painter';
import { TABLE_TEXT } from '../table/tableText';
import { LATE_TEXT, STUCK_TEXT } from './docViews.svelte';
import { clip, commit, compose, key, sleep, tabApps, type, type TestApp } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 20_000 });

vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
/** 앱 끝내기 마무리의 단계(Rust가 물으면 부르는 것). */
let exitSteps: () => (() => Promise<void>)[] = () => [];
/** 마무리하는 동안 Rust가 물으면 답하는 것: 아직 일이 남은 문서. */
let exitOwing: () => string[] = () => [];
/** Rust가 끝내기를 카드로 물었다. */
let exitBlocked: (p: { docs: { docId: string; name: string }[]; busy?: boolean }) => void = () => {};
const exitCalls: string[] = [];
vi.mock('../native', async (original) => ({
  ...((await original()) as Record<string, unknown>),
  onExitSettle: (f: typeof exitSteps) => ((exitSteps = f), () => {}),
  onExitWaiting: (f: typeof exitOwing) => ((exitOwing = f), () => {}),
  onExitBlocked: (f: typeof exitBlocked) => ((exitBlocked = f), () => {}),
  confirmExit: async (ids: string[]) => void exitCalls.push(`confirm ${ids.join()}`),
  cancelExit: async () => void exitCalls.push('cancel'),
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

  test('모양 명령과 서식 복사도 같다: 한 일은 보고 있을 때만, 못 한 일은 문서 이름과 함께 알린다', async () => {
    const bold = (s: TestApp) => key(s.ta(), 'b', { code: 'KeyB', ctrlKey: true });
    const painter = (s: TestApp) => key(s.ta(), 'c', { code: 'KeyC', altKey: true });
    for (const leave of [false, true]) {
      const s = await setup({ edit: 100, ask: 5 });
      const run = async (cmd: (s: TestApp) => void) => {
        s.go('나.hwp');
        s.pressBody(0);
        key(s.ta(), 'a', { code: 'KeyA', ctrlKey: true });
        await s.calm();
        cmd(s);
        if (leave) s.go('가.hwp');
        await s.flush(300);
        await s.calm(12);
        return s.notice();
      };
      const n = s.fake.calls.length;
      expect(await run(bold)).toBe(leave ? '' : '굵게 켬');
      expect(s.fake.calls.slice(n).filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: { kind: string }[] }).cmds[0].kind)).toEqual(['FormatChars']);
      // 아무것도 고르지 않고 Alt+C: 서식을 기억한다.
      expect(await run((x) => (key(x.ta(), 'End'), painter(x)))).toBe(leave ? '' : PAINTER_TEXT.copied(false));
      s.go('나.hwp');
      s.pressBody(0);
      type(s.ta(), '가');
      key(s.ta(), 'Enter');
      await s.flush(300);
      await s.calm(12);
      s.fake.lockParagraph(s.b, 1);
      const some = '잠긴 문단 1개는 그대로 두었습니다.';
      expect(await run(bold)).toBe(leave ? `나.hwp: ${some}` : `굵게 끔. ${some}`);
      expect(await run(painter)).toBe(leave ? `나.hwp: ${some}` : `${PAINTER_TEXT.pasted}. ${some}`);
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('모두 바꾸기도 같다', async () => {
    const enter = async (s: TestApp, text: string) => {
      const bar = document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
      bar.focus();
      bar.value = text;
      bar.dispatchEvent(new Event('input', { bubbles: true }));
      await s.flush(250); // 찾기가 끝난다
      key(bar, 'Enter');
    };
    for (const leave of [false, true]) {
      const s = await setup({ edit: 300, ask: 5 });
      s.go('나.hwp');
      s.pressBody(0);
      await s.calm();
      await enter(s, '"둘째" "셋째"');
      if (leave) s.go('가.hwp');
      await s.flush(600);
      await s.calm(12);
      expect(s.fake.textOf(s.b)[0]).toBe('셋째 문서');
      expect(s.notice()).toBe(leave ? '' : '1곳을 바꿨습니다.');
      // 다시 띄운 보기도 수정 번호를 이어 센다: 종이를 누르지 않아도 바꾼다.
      s.go('나.hwp');
      await s.calm(12);
      await enter(s, '"문서" "글"');
      await s.flush(600);
      await s.calm(12);
      expect(s.notice()).toBe('1곳을 바꿨습니다.');
      s.fake.lockParagraph(s.b, 0);
      await enter(s, '"셋째" "넷째"');
      if (leave) s.go('가.hwp');
      await s.flush(600);
      await s.calm(12);
      expect(s.notice()).toBe(`${leave ? '나.hwp: ' : ''}바꿀 수 있는 곳이 없습니다. 잠긴 1곳은 그대로입니다.`);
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

  test('끝내기가 물으면 아직 일이 남은 문서를 답한다: 보이는 것, 숨은 것. 커서 놓기만 밀린 것은 아니다', async () => {
    const { s } = await leaveBusy();
    expect(exitOwing()).toEqual([s.a]);
    const end = exitSteps()[0]();
    await s.calm(15);
    await end;
    expect(exitOwing()).toEqual([]);
    s.jam(s.b, sleep(150));
    s.pressBody(0);
    await sleep(20);
    expect(exitOwing()).toEqual([]);
    type(s.ta(), '나');
    expect(exitOwing()).toEqual([s.b]);
    await s.calm(15);
    expect(exitOwing()).toEqual([]);
  });

  test('일이 남아 묻는 끝내기 카드: 문서를 옮기지 않고, 그만두면 거두고, 기다리지 않으면 끝낸다', async () => {
    const s = await setup();
    const card = () => document.querySelector('[role="alertdialog"]');
    exitCalls.length = 0;
    exitBlocked({ docs: [{ docId: s.b, name: '나.hwp' }], busy: true });
    await s.flush();
    expect(card()?.textContent).toContain('나.hwp');
    expect(card()?.textContent).toContain(EXIT_TEXT.busyBody);
    expect(document.querySelector('[role="tab"][aria-selected="true"]')?.textContent).toContain('가.hwp');
    press(EXIT_TEXT.hurry);
    await s.flush();
    expect(exitCalls).toEqual(['confirm ']);
    [...card()!.querySelectorAll('button')].at(-1)!.click();
    await s.flush();
    expect(exitCalls).toEqual(['confirm ', 'cancel']);
    expect(card()).toBeNull();
    // 저장할 곳이 없어 멈춘 카드: 그 문서로 간다. 버리면 카드에 적힌 문서만 버린다. 그사이 다시 끝내는 중일 수 있어 취소도 늘 알린다.
    exitBlocked({ docs: [{ docId: s.b, name: '나.hwp' }] });
    await s.flush();
    expect(card()?.textContent).toContain(EXIT_TEXT.riskyBody);
    expect(document.querySelector('[role="tab"][aria-selected="true"]')?.textContent).toContain('나.hwp');
    press(EXIT_TEXT.discard);
    await s.flush();
    expect(exitCalls.slice(2)).toEqual([`confirm ${s.b}`]);
    [...card()!.querySelectorAll('button')].at(-1)!.click();
    await s.flush();
    expect(exitCalls.slice(3)).toEqual(['cancel']);
    expect(card()).toBeNull();
    // 남은 문서가 바뀌면 이름을 고쳐 적고, 거둔 뒤에 늦게 뜬 카드는 Rust가 치운다.
    for (const name of ['가.hwp', '나.hwp']) {
      exitBlocked({ docs: [{ docId: name === '가.hwp' ? s.a : s.b, name }], busy: true });
      await s.flush();
      expect(card()?.querySelector('.names')?.textContent).toBe(name);
    }
    exitBlocked({ docs: [], busy: false });
    await s.flush();
    expect(card()).toBeNull();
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

describe('답이 늦은 문서', () => {
  /** 가짜 시계로 `ms`를 보낸다. 화면이 따라오게 잘게 나눈다. */
  const pass = async (ms: number) => {
    for (let t = 0; t < ms; t += 500) await vi.advanceTimersByTimeAsync(500);
  };
  const clock = () => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  /** 가.hwp의 본문 맨 앞에 커서를 두고, 핵심부가 그 문서의 다른 일(PDF 만들기)을 `ms` 동안 하게 한다. */
  const busy = async (ms: number) => {
    const s = await setup({ edit: 5, ask: 1 });
    s.pressBody(0);
    await s.calm();
    clock();
    s.jam(s.a, sleep(ms));
    return s;
  };
  const card = () => (document.body.textContent ?? '').includes('저장이 아직 끝나지 않았습니다');
  const tabs = () => document.querySelectorAll('[role="tab"]').length;

  test('핵심부가 한 가지 일을 62초 하는 동안 치고 떠난 글이 모두 들어간다. 늦는다고 한 번만 알린다', async () => {
    const s = await busy(62_000);
    compose(s.ta(), 'ㅎ');
    compose(s.ta(), '하', false);
    compose(s.ta(), '한', false);
    commit(s.ta(), '한');
    type(s.ta(), '글');
    key(s.ta(), 'Enter');
    type(s.ta(), '둘');
    s.go('나.hwp');
    await pass(29_000);
    expect(s.notice()).toBe('');
    await pass(3_000);
    expect(s.notice()).toBe(`가.hwp: ${STUCK_TEXT}`);
    expect(s.views()).toHaveLength(2);
    await pass(12_000);
    expect(s.notice()).toBe('');
    await pass(28_000);
    expect(s.fake.committedTextOf(s.a).slice(0, 2)).toEqual(['한글', '둘표 앞 문단입니다.']);
    expect(s.fake.composingOf(s.a)).toBeNull();
    expect(s.notice()).toBe('');
    expect(s.views()).toHaveLength(1);
  });

  test('머리말 만들기가 37초 걸려도 그 안에 친 글이 들어간다', async () => {
    const s = await setup({ edit: 5, ask: 1 });
    clock();
    const edit = s.fake.docEdit.bind(s.fake);
    s.fake.docEdit = async (...a) => {
      if (a[1].some((c) => c.kind === 'MakeZone')) await sleep(37_000);
      return edit(...a);
    };
    s.pressTwice(300, 40);
    await pass(1_000);
    type(s.ta(), '머리말 글');
    await pass(500);
    s.go('나.hwp');
    await pass(60_000);
    const cmds = s.fake.calls.filter((c) => c.name === 'doc_edit').flatMap((c) => (c.args as { cmds: { kind: string; text?: string }[] }).cmds.map((x) => x.text ?? x.kind));
    expect(cmds).toEqual(['MakeZone', '머리말 글']);
    expect(s.views()).toHaveLength(1);
  });

  test('한도 뒤에 들어간 고침으로 쪽이 늘어도 돌아온 종이에 보인다', async () => {
    for (const back of [35_000, 45_000]) {
      const s = await busy(40_000);
      const height = () => parseFloat(s.view().querySelector<HTMLElement>('.canvas')!.style.height);
      const one = height();
      clip(s.ta(), 'paste', { 'text/plain': Array.from({ length: 60 }, (_, i) => `줄${i}`).join('\n') });
      s.go('나.hwp');
      await pass(back);
      s.go('가.hwp');
      await pass(20_000);
      expect(s.fake.textOf(s.a)[0]).toBe('줄0');
      expect(height()).toBeGreaterThan(one * 1.5);
      vi.useRealTimers();
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('들렀다 떠나기만 했으면 알리지 않는다', async () => {
    for (const typed of [false, true]) {
      const s = await setup({ edit: 5, ask: 1 });
      s.go('나.hwp');
      await s.calm();
      clock();
      s.jam(s.a, sleep(62_000));
      s.go('가.hwp');
      await pass(1_000);
      if (typed) type(s.ta(), '가');
      s.go('나.hwp');
      await pass(32_000);
      expect(s.notice()).toBe(typed ? `가.hwp: ${STUCK_TEXT}` : '');
      await pass(35_000);
      expect(s.views()).toHaveLength(1);
      expect(s.fake.textOf(s.a)[0]).toBe(typed ? '가표 앞 문단입니다.' : '표 앞 문단입니다.');
      vi.useRealTimers();
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('숨은 문서든 보고 있는 문서든 한도까지 끝나지 않으면 묻는다. 남은 일이 이어져 끝나면 저장하고 닫는다', async () => {
    for (const leave of [true, false]) {
      const s = await busy(62_000);
      let last: string[] = [];
      const { docClose } = s.fake;
      s.fake.docClose = async (id) => ((last = s.fake.textOf(id)), docClose.call(s.fake, id));
      type(s.ta(), '글');
      key(s.ta(), 'Enter');
      type(s.ta(), '둘');
      if (leave) s.go('나.hwp');
      await pass(1_000);
      press('가.hwp 닫기');
      await pass(28_000);
      expect([tabs(), card()]).toEqual([2, false]);
      await pass(6_000);
      expect([tabs(), card()]).toEqual([2, true]);
      expect(names(s, 0)).not.toContain('doc_close');
      await pass(40_000);
      expect(last.slice(0, 2)).toEqual(['글', '둘표 앞 문단입니다.']);
      expect(tabs()).toBe(1);
      vi.useRealTimers();
      await s.close();
      document.body.innerHTML = '';
    }
  });

  for (const leave of [false, true]) test(`한도까지 끝나지 않으면 원본으로 되돌리지 않고 까닭을 알린다${leave ? '(다른 문서를 보고 있으면 이름과 함께)' : ''}`, async () => {
    const s = await setup({ edit: 5, ask: 1 });
    s.pressBody(0);
    await s.calm();
    type(s.ta(), '처음');
    await s.calm();
    key(s.ta(), 's', { ctrlKey: true });
    await s.calm(12);
    clock();
    s.jam(s.a, sleep(62_000));
    type(s.ta(), '가');
    document.querySelector<HTMLElement>('button.state')!.click();
    await pass(500);
    press('받은 원본으로 되돌리기');
    await pass(500);
    press('되돌리기');
    if (leave) {
      await pass(2_000);
      s.go('나.hwp');
    }
    await pass(leave ? 28_500 : 32_000);
    expect(LATE_TEXT).toContain('되돌리지 않았습니다');
    expect(s.notice()).toBe(leave ? `가.hwp: ${LATE_TEXT}` : LATE_TEXT);
    // 이어서 한다는 말이 덮지 않는다.
    await pass(4_000);
    expect(s.notice()).not.toContain(STUCK_TEXT);
    await pass(36_000);
    expect(names(s, 0)).not.toContain('doc_revert_original');
    expect(s.fake.textOf(s.a)[0]).toBe('처음가표 앞 문단입니다.');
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

  test('느려도 나아가고 있으면 닫을 때도 묻지 않고 다 하고 닫는다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    const edit = s.fake.docEdit.bind(s.fake);
    s.fake.docEdit = async (...a) => (await sleep(20_000), edit(...a));
    clock();
    for (const t of ['가', '\n', '나']) t === '\n' ? key(s.ta(), 'Enter') : type(s.ta(), t);
    s.go('나.hwp');
    press('가.hwp 닫기');
    await pass(50_000);
    expect([tabs(), card()]).toEqual([2, false]);
    await pass(20_000);
    expect([tabs(), card()]).toEqual([1, false]);
    expect(names(s, 0).filter((c) => c === 'doc_edit')).toHaveLength(3);
  });

  test('영영 답하지 않아도 다른 문서는 그대로 쓰고, 그 문서는 물어보고 닫을 수 있다', async () => {
    const s = await setup();
    s.pressCell(1, 0);
    await s.calm();
    clock();
    let free = () => {};
    s.jam(s.a, new Promise<void>((r) => (free = r)));
    type(s.ta(), '가');
    clip(s.ta(), 'paste', { 'text/plain': '1\t2' });
    s.go('나.hwp');
    type(s.ta(), '나');
    await pass(70_000);
    expect(s.fake.textOf(s.b)[0]).toBe('나둘째 문서');
    expect(s.views()).toHaveLength(2);
    press('가.hwp 닫기');
    await pass(31_000);
    expect(card()).toBe(true);
    press('저장하지 않고 닫기');
    await pass(1_000);
    expect(tabs()).toBe(1);
    expect(s.views()).toHaveLength(1);
    // 뒤의 시험이 이 문서를 기다리지 않게 푼다.
    free();
    await pass(1_000);
  });
});

describe('클립보드가 답하지 않을 때', () => {
  test('붙이기만 그만두고 뒤의 글은 들어간다. 늦게 온 답은 붙이지 않는다', async () => {
    const s = await setup();
    s.pressBody(0);
    await s.calm();
    os().read = async () => (await sleep(20_000), '늦은 글');
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    // 서식 없이 붙이기는 클립보드를 직접 읽는다.
    key(s.ta(), 'v', { ctrlKey: true, shiftKey: true });
    type(s.ta(), '뒤');
    s.go('나.hwp');
    await vi.advanceTimersByTimeAsync(16_000);
    expect(s.fake.textOf(s.a)[0]).toBe('뒤표 앞 문단입니다.');
    expect(s.views()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(s.fake.textOf(s.a)[0]).toBe('뒤표 앞 문단입니다.');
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
