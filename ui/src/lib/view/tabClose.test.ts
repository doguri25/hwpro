// 답이 늦은 문서를 닫거나 앱을 끝낼 때 친 글을 잃지 않고, 다른 문서에서 하던 일을 끊지 않는다(App의 닫기 물음, DocViews의 마무리).
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import { NEW_DOC_TEXT } from '../chrome/newDocText';
import { CLOSE_TEXT } from '../chrome/saveText';
import { UPDATE_TEXT } from '../update/updateText';
import { updateSession } from '../update/updateSession.svelte';
import { clip, commit, compose, key, sleep, tabApps, type, type TestApp } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 30_000 });
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: async () => undefined }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onDragDropEvent: async () => () => {} }) }));
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
let exitSteps: () => (() => Promise<void>)[] = () => [];
let exitOwing: () => string[] = () => [];
/** Rust가 끝내기를 카드로 물었다. */
let exitBlocked: (p: { docs: { docId: string; name: string }[]; busy?: boolean }) => void = () => {};
vi.mock('../native', async (original) => ({
  ...((await original()) as Record<string, unknown>),
  onExitSettle: (f: typeof exitSteps) => ((exitSteps = f), () => {}),
  onExitWaiting: (f: typeof exitOwing) => ((exitOwing = f), () => {}),
  onExitBlocked: (f: typeof exitBlocked) => ((exitBlocked = f), () => {}),
}));

const { os, setup } = tabApps();
const buttons = () => [...document.querySelectorAll<HTMLElement>('button')];
const press = (label: string) => {
  const b = buttons().find((x) => (x.getAttribute('aria-label') ?? x.textContent?.trim()) === label);
  if (!b) throw new Error(`단추 없음: ${label}`);
  window.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
  b.click();
  flushSync();
};
const card = () => document.querySelector('.closecard')?.textContent ?? null;
const tabs = () => [...document.querySelectorAll('[role="tab"] .name')].map((t) => t.textContent);
const now = () => document.querySelector('[role="tab"][aria-selected="true"] .name')?.textContent;
/** 가짜 시계로 `ms`를 보낸다. 화면이 따라오게 잘게 나눈다. */
const pass = async (ms: number, step = 500) => {
  for (let t = 0; t < ms; t += step) await vi.advanceTimersByTimeAsync(Math.min(step, ms - t));
};
const clock = () => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
/** 붙들어 둔 문서를 풀고 밀린 일을 다 하게 한다: 내려간 편집 세션은 다음 시험의 같은 번호 문서에 이어진다. */
let unjam = () => {};
const calm = async () => {
  unjam();
  if (vi.isFakeTimers()) await pass(120_000, 2_000);
  vi.useRealTimers();
};
/** 쳤을 때처럼: 글쇠를 누르고 글을 넣는다. */
const keyed = (s: TestApp, t: string) => {
  key(s.ta(), t);
  type(s.ta(), t);
};

/** 닫을 때의 글과, 닫힌 뒤에 간 고침의 수를 적는다. */
function watchClose(s: TestApp) {
  const seen = { text: new Map<string, string[]>(), late: 0 };
  const { docClose, docEdit } = s.fake;
  s.fake.docClose = async (id) => {
    seen.text.set(id, s.fake.textOf(id));
    return docClose.call(s.fake, id);
  };
  s.fake.docEdit = async (id, cmds) => {
    if (seen.text.has(id)) seen.late++;
    return docEdit.call(s.fake, id, cmds);
  };
  return seen;
}

beforeEach(() => {
  updateSession.status = null;
  updateSession.dismissed = false;
});
afterEach(calm);

/** 가.hwp(와 `both`면 나.hwp도)가 `ms` 동안 바쁘고, 고침이 줄에 있다. 지금 탭은 나.hwp. */
const busy = async (ms: number, both = false) => {
  const s = await setup({ edit: 5, ask: 1 });
  s.go('나.hwp');
  s.pressBody(0);
  await s.calm();
  s.go('가.hwp');
  s.pressBody(0);
  await s.calm();
  clock();
  s.jam(s.a, sleep(ms));
  type(s.ta(), '글');
  if (both) {
    s.jam(s.b, sleep(ms));
    s.go('나.hwp');
    type(s.ta(), '글');
  }
  return s;
};

describe('닫기', () => {
  test("늦어서 뜬 카드에서 '이름 정하기'를 골라도 줄에 남은 글을 다 저장하고 닫는다", async () => {
    const s = await setup({ edit: 60, ask: 1 });
    key(document.body, 'n', { code: 'KeyN', ctrlKey: true });
    await s.calm(12);
    const id = (await s.fake.docList()).find((d) => d.newDoc)!.docId;
    s.pressBody(0);
    await s.calm();
    const seen = watchClose(s);
    // 저장 창에서 3초 만에 고른다. 글은 핵심부의 줄에서 뜨고, 검증하고 쓰는 동안(0.5초)에는 줄이 비어 있다.
    s.fake.saveAsDialog = async (docId) => {
      s.fake.calls.push({ name: 'save_as_dialog', args: { docId } });
      await sleep(3_000);
      await s.fake.docCaret(docId, { section: 0, para: 0, offset: 0, cell: [] });
      await sleep(500);
      const e = (s.fake as unknown as { find(id: string): { newDoc: unknown; doc: { name: string } } }).find(docId);
      e.newDoc = null;
      return s.fake.docStatus(docId);
    };
    clock();
    s.jam(id, sleep(62_000));
    for (let i = 0; i < 30; i++) {
      if (i > 0) key(s.ta(), 'Enter');
      type(s.ta(), `줄${i}`);
      await pass(250, 250);
    }
    press(`${NEW_DOC_TEXT.pillAria} 1 닫기`);
    await pass(31_000);
    expect(card()).toContain(NEW_DOC_TEXT.closeTitle);
    press(NEW_DOC_TEXT.name);
    await pass(60_000);
    expect(tabs()).toEqual(['가.hwp', '나.hwp']);
    expect(seen.text.get(id)).toEqual(Array.from({ length: 30 }, (_, i) => `줄${i}`));
    expect(seen.late).toBe(0);
  });

  test('닫기를 누른 뒤 그 문서에 이어 치면 다 저장하되 닫지 않고 묻는다. 카드에서 닫으면 마저 저장하고 닫는다', async () => {
    for (const leave of [true, false]) {
      const s = await setup({ edit: 2_100, ask: 5 });
      s.pressBody(0);
      await s.calm();
      const seen = watchClose(s);
      const flush = s.fake.docFlush.bind(s.fake);
      s.fake.docFlush = async (id) => (await sleep(4_000), flush(id));
      clock();
      type(s.ta(), '처음');
      if (leave) s.go('나.hwp');
      press('가.hwp 닫기');
      await pass(4_500);
      if (leave) s.go('가.hwp');
      type(s.ta(), '가');
      key(s.ta(), 'Enter');
      type(s.ta(), '나');
      await pass(40_000);
      expect(tabs()).toEqual(['가.hwp', '나.hwp']);
      expect(card()).toContain(CLOSE_TEXT.stayBody);
      // 떠났다 돌아오면 커서는 문서 맨 앞이다.
      const text = leave ? ['가', '나처음표 앞 문단입니다.'] : ['처음가', '나표 앞 문단입니다.'];
      expect(s.fake.textOf(s.a).slice(0, 2)).toEqual(text);
      type(s.ta(), '끝');
      press(CLOSE_TEXT.stayClose);
      await pass(20_000);
      expect(tabs()).toEqual(['나.hwp']);
      expect(seen.text.get(s.a)!.slice(0, 2)).toEqual([text[0], text[1].replace('나', '나끝')]);
      expect(seen.late).toBe(0);
      await calm();
      await s.close();
      document.body.innerHTML = '';
    }
  });

  /** 보지 않고 치는 손: 그때 초점이 있는 곳에 숫자 `n`개를 0.4초마다 하나씩, 열 개마다 2.5초 쉬며 친다. */
  const hammer = async (n: number) => {
    let typed = '';
    for (let i = 0; i < n; i++) {
      const d = String((i + 1) % 10);
      key(document.activeElement as HTMLElement, d);
      type(document.activeElement as HTMLElement, d);
      typed += d;
      await pass(i % 10 === 9 ? 2_900 : 400, 100);
    }
    return typed;
  };

  test.each(['카드가 뜬 뒤 종이를 누르고', '카드를 그대로 두고', '다른 탭에 다녀와서'])('늦은 닫기를 기다리다 %s 이어 치면 닫지 않는다. 글은 다 그 문서에 들어간다', async (how) => {
    const s = await busy(45_000);
    press('가.hwp 닫기');
    await pass(32_000);
    expect(card()).toContain(CLOSE_TEXT.lateBody);
    if (how.startsWith('다른')) {
      s.go('나.hwp');
      await pass(1_000);
      s.go('가.hwp');
      await pass(500);
    }
    if (how.startsWith('카드가')) s.pressBody(0);
    const typed = await hammer(60);
    expect(s.fake.textOf(s.b)).toEqual(['둘째 문서']);
    expect(s.fake.textOf(s.a)[0].replace('글', '')).toBe(`${typed}표 앞 문단입니다.`);
    expect(tabs()).toEqual(['가.hwp', '나.hwp']);
    expect(card()).toContain(CLOSE_TEXT.stayBody);
    // 카드는 치고 있는 손을 붙들지 않는다.
    expect(document.activeElement).toBe(s.ta());
    press(CLOSE_TEXT.stayClose);
    await pass(5_000);
    expect(tabs()).toEqual(['나.hwp']);
  });

  test.each([200, 2_000])('카드 없는 닫기도 같다: 저장하는 %i ms 동안 이어 친 글이 다른 문서로 가지 않는다', async (ms) => {
    const s = await busy(1);
    const flush = s.fake.docFlush.bind(s.fake);
    s.fake.docFlush = async (id) => (await sleep(ms), flush(id));
    press('가.hwp 닫기');
    const typed = await hammer(30);
    expect(s.fake.textOf(s.b)).toEqual(['둘째 문서']);
    expect(s.fake.textOf(s.a)[0]).toBe(`글${typed}표 앞 문단입니다.`);
    expect(tabs()).toEqual(['가.hwp', '나.hwp']);
    expect(card()).toContain(CLOSE_TEXT.stayBody);
  });

  test('닫기를 누르고 더 친 뒤 다른 문서로 가면 저장만 해 두고 이름과 함께 알린다', async () => {
    const s = await busy(1);
    const flush = s.fake.docFlush.bind(s.fake);
    s.fake.docFlush = async (id) => (await sleep(2_000), flush(id));
    press('가.hwp 닫기');
    const typed = await hammer(2);
    s.go('나.hwp');
    s.pressBody(0);
    const other = await hammer(5);
    expect(s.notice()).toBe(`가.hwp: ${CLOSE_TEXT.stay}`);
    expect(document.querySelector('[role="tab"]')?.textContent).toContain(CLOSE_TEXT.pill);
    expect([s.fake.textOf(s.a)[0], s.fake.textOf(s.b)[0]]).toEqual([`글${typed}표 앞 문단입니다.`, `${other}둘째 문서`]);
    s.go('가.hwp');
    await pass(500);
    expect(card()).toContain(CLOSE_TEXT.stayBody);
  });

  test('늦은 닫기를 기다리다 그 문서에 치면 저절로 닫는다는 말을 거둔다', async () => {
    const s = await busy(60_000);
    press('가.hwp 닫기');
    await pass(32_000);
    expect(card()).toContain(CLOSE_TEXT.lateBody);
    s.pressBody(0);
    keyed(s, '가');
    expect(card()).toContain(CLOSE_TEXT.lateStayBody);
    expect(card()).not.toContain('다 되면');
    press('취소');
    await pass(60_000);
    expect([tabs(), card()]).toEqual([['가.hwp', '나.hwp'], null]);
  });

  test('끝내기를 물었다 거둬도 늦은 닫기는 이어진다. 묻는 동안 두 카드가 겹치지 않는다', async () => {
    const s = await busy(60_000);
    press('가.hwp 닫기');
    await pass(32_000);
    expect(card()).toContain(CLOSE_TEXT.lateBody);
    exitBlocked({ docs: [{ docId: s.a, name: '가.hwp' }], busy: true });
    flushSync();
    expect(card()).toBeNull();
    document.querySelector<HTMLElement>('[role="alertdialog"] .ok')!.click();
    flushSync();
    expect(card()).toContain(CLOSE_TEXT.lateBody);
    s.go('나.hwp');
    expect(document.querySelector('[role="tab"]')?.textContent).toContain(CLOSE_TEXT.pill);
    await pass(60_000);
    expect([tabs(), card()]).toEqual([['나.hwp'], null]);
  });

  test('늦은 닫기를 그만두고 곧바로 다시 닫으면 닫는다', async () => {
    const s = await busy(40_000);
    const flush = s.fake.docFlush.bind(s.fake);
    s.fake.docFlush = async (id) => (await sleep(4_000), flush(id));
    press('가.hwp 닫기');
    await pass(42_000);
    press('취소');
    await pass(300, 100);
    press('가.hwp 닫기');
    await pass(20_000);
    expect([tabs(), card()]).toEqual([['나.hwp'], null]);
  });

  test('저장을 기다린 뒤 닫힌 자리에서는 다음 문서가 글쇠를 받지 않는다. 종이를 누르면 받는다', async () => {
    const s = await busy(1);
    const flush = s.fake.docFlush.bind(s.fake);
    s.fake.docFlush = async (id) => (await sleep(2_000), flush(id));
    press('가.hwp 닫기');
    await pass(2_500);
    expect(tabs()).toEqual(['나.hwp']);
    await hammer(3);
    expect(s.fake.textOf(s.b)).toEqual(['둘째 문서']);
    expect(s.notice()).toBe(CLOSE_TEXT.parked);
    s.pressBody(0);
    const typed = await hammer(3);
    expect(s.fake.textOf(s.b)).toEqual([`${typed}둘째 문서`]);
  });

  test('곧바로 닫히면 다음 문서에 바로 칠 수 있다', async () => {
    const s = await setup({ edit: 5, ask: 1 });
    s.pressBody(0);
    await s.calm();
    clock();
    press('가.hwp 닫기');
    await pass(400, 50);
    expect(tabs()).toEqual(['나.hwp']);
    const typed = await hammer(3);
    expect(s.fake.textOf(s.b)).toEqual([`${typed}둘째 문서`]);
  });

  test('닫기를 누른 뒤 조합하고 있는 글자를 끊지 않는다', async () => {
    const s = await busy(1);
    const flush = s.fake.docFlush.bind(s.fake);
    s.fake.docFlush = async (id) => (await sleep(1_000), flush(id));
    press('가.hwp 닫기');
    await pass(500);
    key(s.ta(), 'Process', { keyCode: 229 });
    compose(s.ta(), '하');
    await pass(3_000);
    compose(s.ta(), '한', false);
    commit(s.ta(), '한');
    await pass(3_000);
    expect(s.fake.textOf(s.a)[0]).toBe('글한표 앞 문단입니다.');
    expect(tabs()).toEqual(['가.hwp', '나.hwp']);
  });

  test('클립보드에 쓰는 중인 잘라내기도 다 지우고 닫는다', async () => {
    const s = await setup({ edit: 300, ask: 5 });
    s.pressBody(0);
    await s.calm();
    const seen = watchClose(s);
    os().write = async (t) => (await sleep(1_500), void (os().board = t));
    type(s.ta(), '글');
    key(s.ta(), 'End', { shiftKey: true });
    clip(s.ta(), 'cut');
    await s.flush(800); // 글은 읽었고 클립보드에 쓰는 중이다. 줄은 비었다.
    press('가.hwp 닫기');
    await vi.waitFor(() => expect(tabs()).toEqual(['나.hwp']), { timeout: 15_000 });
    expect(os().board).toBe('표 앞 문단입니다.');
    expect(seen.text.get(s.a)![0]).toBe('글');
    expect(seen.late).toBe(0);
  });

  test('다른 문서에서 치고 있으면 탭을 빼앗지 않는다. 이름과 함께 알리고, 그 문서로 가면 묻는다', async () => {
    const s = await busy(90_000);
    press('가.hwp 닫기');
    s.go('나.hwp');
    s.pressBody(0);
    for (let i = 0; i < 40; i++) {
      keyed(s, String(i % 10));
      await pass(1_000);
      if (i === 31) expect(s.notice()).toBe(`가.hwp: ${CLOSE_TEXT.late}`);
    }
    expect(now()).toBe('나.hwp');
    expect(card()).toBeNull();
    expect(s.fake.textOf(s.b)[0]).toBe('0123456789'.repeat(4) + '둘째 문서');
    expect(document.querySelector('[role="tab"]')?.textContent).toContain(CLOSE_TEXT.pill);
    s.go('가.hwp');
    await pass(500);
    expect(card()).toContain('저장이 아직 끝나지 않았습니다');
    press('취소');
    await pass(60_000);
    expect(tabs()).toEqual(['가.hwp', '나.hwp']);
    expect(s.fake.textOf(s.a)[0]).toBe('글표 앞 문단입니다.');
    expect(document.querySelector('[role="tab"]')?.textContent).not.toContain(CLOSE_TEXT.pill);
  });

  test('누른 뒤 아무것도 하지 않고 기다렸으면 그 문서로 가서 묻는다', async () => {
    const s = await busy(90_000);
    s.go('나.hwp');
    press('가.hwp 닫기');
    await pass(32_000);
    expect(now()).toBe('가.hwp');
    expect(card()).toContain('저장이 아직 끝나지 않았습니다');
  });

  test('잇달아 닫은 두 문서를 저마다 묻는다', async () => {
    const s = await busy(90_000, true);
    press('가.hwp 닫기');
    await pass(1_000);
    press('나.hwp 닫기');
    await pass(32_000);
    expect([now(), card() !== null]).toEqual(['나.hwp', true]);
    s.go('가.hwp');
    await pass(500);
    expect(card()).not.toBeNull();
    press('취소');
    await pass(500);
    expect(card()).toBeNull();
    s.go('나.hwp');
    await pass(500);
    expect(card()).not.toBeNull();
  });

  test('카드가 떠 있는 동안 하던 일이 끝나면 저장하고 닫는다. 그만두면 닫지 않는다', async () => {
    for (const cancel of [false, true]) {
      const s = await busy(40_000);
      const seen = watchClose(s);
      const flush = s.fake.docFlush.bind(s.fake);
      s.fake.docFlush = async (id) => (await sleep(2_000), flush(id));
      press('가.hwp 닫기');
      await pass(32_000);
      expect(card()).toContain(CLOSE_TEXT.lateBody);
      // 40초에 풀려 저장하는 중에 그만둔다.
      await pass(8_600);
      if (cancel) press('취소');
      await pass(10_000);
      expect(tabs()).toEqual(cancel ? ['가.hwp', '나.hwp'] : ['나.hwp']);
      expect(card()).toBeNull();
      expect(s.fake.calls.filter((c) => c.name === 'doc_edit').length).toBeGreaterThan(0);
      if (!cancel) expect(seen.text.get(s.a)![0]).toBe('글표 앞 문단입니다.');
      await calm();
      await s.close();
      document.body.innerHTML = '';
    }
  });
});

describe('앱 끝내기와 새 버전', () => {
  /** 영영 답하지 않는 가.hwp에 글을 치고 나.hwp로 온다. */
  const stuck = async () => {
    const s = await setup({ edit: 5, ask: 1 });
    s.pressBody(0);
    await s.calm();
    clock();
    s.jam(s.a, new Promise<void>((r) => (unjam = r)));
    type(s.ta(), '글');
    s.go('나.hwp');
    return { s, free: async () => (unjam(), await pass(1_000)) };
  };
  const ready = () => {
    updateSession.apply({ ...updateSession.status!, phase: 'ready' });
    flushSync();
  };
  const pill = () => document.querySelector<HTMLElement>('[data-testid="update-pill"] .main')!;
  const installs = (s: TestApp) => s.fake.calls.filter((c) => c.name === 'update_install').length;

  test("'저장하지 않고 닫기'로 닫은 문서는 끝내기도 새 버전도 기다리지 않는다", async () => {
    const { s } = await stuck();
    press('가.hwp 닫기');
    await pass(32_000);
    press('저장하지 않고 닫기');
    await pass(1_000);
    expect(tabs()).toEqual(['나.hwp']);
    expect(exitOwing()).toEqual([]);
    let done = false;
    void exitSteps()[0]().then(() => (done = true));
    await pass(1_000);
    expect(done).toBe(true);
    ready();
    pill().click();
    await pass(2_000);
    expect(installs(s)).toBe(1);
  });

  test('하던 일이 남아 있으면 새 버전을 깔지 않고 까닭을 말한다. 기다리는 동안은 까는 중이라고 하지 않는다', async () => {
    const { s, free } = await stuck();
    ready();
    pill().click();
    await pass(1_000);
    expect(pill().textContent).toContain(UPDATE_TEXT.settling);
    await pass(5_000);
    expect(updateSession.installing).toBe(false);
    expect(pill().textContent).toContain(UPDATE_TEXT.ready);
    expect(s.notice()).toBe(UPDATE_TEXT.unfinished);
    expect(installs(s)).toBe(0);
    await free();
    pill().click();
    await pass(2_000);
    expect(installs(s)).toBe(1);
    expect(s.fake.textOf(s.a)[0]).toBe('글표 앞 문단입니다.');
  });

  test('응용 프로그램으로 옮기기도 같다', async () => {
    const { s } = await stuck();
    updateSession.apply({ ...updateSession.status!, misplaced: true });
    flushSync();
    pill().click();
    await pass(1_000);
    expect(pill().textContent).toContain(UPDATE_TEXT.settling);
    await pass(5_000);
    expect(updateSession.moving).toBe(false);
    expect(s.notice()).toBe(UPDATE_TEXT.unfinished);
    expect(s.fake.calls.some((c) => c.name === 'update_relocate')).toBe(false);
  });

  test('다른 문서의 복사를 기다리는 붙이기 뒤에 친 글은 끝내기를 시작하고 5초 안에 들어간다', async () => {
    const s = await setup({ edit: 5, ask: 1 });
    s.go('나.hwp');
    s.pressBody(0);
    await s.calm();
    s.go('가.hwp');
    s.pressBody(0);
    await s.calm();
    clock();
    s.jam(s.a, sleep(62_000));
    key(s.ta(), 'End', { shiftKey: true });
    clip(s.ta(), 'copy');
    s.go('나.hwp');
    clip(s.ta(), 'paste', { 'text/plain': os().board });
    type(s.ta(), '새로 친 글');
    await pass(2_000);
    expect(exitOwing()).toContain(s.b);
    void exitSteps()[0]();
    await pass(5_000);
    expect(s.fake.textOf(s.b)).toEqual(['새로 친 글둘째 문서']);
    expect(exitOwing()).not.toContain(s.b);
  });

  test('마무리한 뒤 이어 친 글은 한 번 더 시킨 마무리가 넣는다', async () => {
    const s = await setup({ edit: 5, ask: 1 });
    s.pressBody(0);
    await s.calm();
    keyed(s, '가');
    await exitSteps()[0]();
    expect(s.fake.textOf(s.a)[0]).toBe('가표 앞 문단입니다.');
    s.jam(s.a, sleep(600));
    keyed(s, '나');
    const again = exitSteps()[0]();
    expect(exitOwing()).toEqual([s.a]);
    await again;
    expect(exitOwing()).toEqual([]);
    expect(s.fake.textOf(s.a)[0]).toBe('가나표 앞 문단입니다.');
  });
});
