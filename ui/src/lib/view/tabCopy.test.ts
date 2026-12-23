// 문서(탭)를 오가며 복사하고 붙인다: 클립보드는 하나뿐이라 문서가 달라도 복사한 차례가 지켜져야 한다(edit/copies.ts).
import { afterEach, describe, expect, test, vi } from 'vitest';
import { COPIES_TEXT } from '../edit/copies';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { clip, key, sleep, tabApps, type, type TestApp } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 20_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));

const { os, setup } = tabApps();
/** 고침이 느리고 묻기는 빠른 문서. */
const SLOW = { edit: 900, ask: 5 };

/** 복사하거나 잘라낸다. 사건 안에서 곧바로 썼으면 운영체제 클립보드에 옮기고 true. */
function copy(s: TestApp, how: 'copy' | 'cut' = 'copy'): boolean {
  const { store } = clip(s.ta(), how);
  if (store['text/plain'] === undefined) return false;
  os().board = store['text/plain'];
  return true;
}
/** Ctrl+V. 사건에는 그때 클립보드에 있는 글이 실린다. */
const paste = (s: TestApp) => clip(s.ta(), 'paste', { 'text/plain': os().board });
const plain = (s: TestApp) => key(s.ta(), 'v', { ctrlKey: true, shiftKey: true });
/** 오른쪽 단추 메뉴의 붙여넣기. */
async function menu(s: TestApp) {
  const e = new KeyboardEvent('keydown', { key: 'F10', shiftKey: true, bubbles: true, cancelable: true });
  s.ta().dispatchEvent(e);
  for (let i = 0; i < 20 && !item(); i++) await s.flush(10);
  item()!.click();
}
const item = () => [...document.querySelectorAll<HTMLElement>('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim())?.startsWith(PAPER_MENU_TEXT.paste));

/** 가.hwp의 칸 D에 글을 치고 곧바로 그 칸을 복사한다: 줄이 밀려 있어 복사가 늦다. */
async function lateCell(how: 'copy' | 'cut' = 'copy') {
  const s = await setup(SLOW);
  s.pressCell(1, 0);
  await s.calm();
  type(s.ta(), '가');
  key(s.ta(), 'F5');
  expect(copy(s, how)).toBe(false);
  return s;
}
/** 나.hwp의 글을 모두 골라 놓는다. */
async function pickSecond(s: TestApp) {
  s.go('나.hwp');
  s.pressBody(0);
  key(s.ta(), 'End', { shiftKey: true });
  await s.calm();
}
/** 밀린 일이 모두 끝날 때까지. */
const rest = async (s: TestApp) => {
  await s.flush(3_000);
  await s.calm(12);
};
afterEach(() => void vi.useRealTimers());

describe('늦게 끝난 앞 복사는 뒤 복사를 덮지 않는다', () => {
  test('숨은 문서의 늦은 복사가 끝나도 나중에 복사한 글이 클립보드에 남는다', async () => {
    const s = await lateCell();
    await pickSecond(s);
    expect(copy(s)).toBe(true);
    await rest(s);
    expect(s.fake.textOf(s.a)[0]).toBe('표 앞 문단입니다.');
    expect(s.texts()[1]).toEqual(['D가', 'E', 'F']);
    expect(os().board).toBe('둘째 문서');
  });

  test('나중에 잘라낸 글도 남아 다시 붙일 수 있다', async () => {
    const s = await lateCell();
    await pickSecond(s);
    expect(copy(s, 'cut')).toBe(true);
    await rest(s);
    expect(s.fake.textOf(s.b)).toEqual(['']);
    paste(s);
    await rest(s);
    expect(s.fake.textOf(s.b)).toEqual(['둘째 문서']);
  });

  test('늦은 것이 잘라내기면 그 글은 차례대로 지운다', async () => {
    const s = await lateCell('cut');
    await pickSecond(s);
    copy(s);
    await rest(s);
    expect(s.texts()[1]).toEqual(['', 'E', 'F']);
    expect(os().board).toBe('둘째 문서');
  });

  test('거꾸로도 같다: 나.hwp의 늦은 복사가 가.hwp에서 나중에 고른 칸의 복사를 덮지 않는다', async () => {
    const s = await setup(SLOW);
    s.go('나.hwp');
    await s.calm();
    type(s.ta(), '가');
    key(s.ta(), 'End', { shiftKey: true });
    expect(copy(s)).toBe(false);
    s.go('가.hwp');
    s.pressCell(1, 1);
    await s.calm();
    key(s.ta(), 'F5');
    // 고른 칸의 글을 미리 읽어 두면(고르고 80ms 뒤) 복사 사건 안에서 쓴다.
    for (let i = 0; i < 40 && !s.view().querySelector('.table-cell-sel'); i++) await s.flush(10);
    await s.flush(100);
    await s.calm();
    expect(copy(s)).toBe(true);
    expect(os().board).toBe('E');
    await rest(s);
    expect(os().board).toBe('E');
  });

  test('둘 다 늦어도 나중에 시작한 것이 남는다', async () => {
    const s = await lateCell();
    s.go('나.hwp');
    s.pressBody(0);
    type(s.ta(), '나');
    key(s.ta(), 'End', { shiftKey: true });
    expect(copy(s)).toBe(false);
    s.jam(s.a, sleep(1_500));
    await rest(s);
    expect(os().board).toBe('둘째 문서');
  });
});

describe('쓰는 중인 복사를 다른 문서에서 붙인다', () => {
  /** 나.hwp의 글을 늦게 복사하고 곧바로 가.hwp의 칸 D에 간다. */
  const bring = async (setting = SLOW) => {
    os().board = '옛글';
    const s = await setup(setting);
    s.go('나.hwp');
    await s.calm();
    type(s.ta(), '가');
    key(s.ta(), 'End', { shiftKey: true });
    expect(copy(s)).toBe(false);
    await s.flush(30);
    s.go('가.hwp');
    s.pressCell(1, 0);
    await s.flush(80);
    return s;
  };

  for (const [name, how] of [['Ctrl+V', paste], ['글자만 붙이기', plain], ['메뉴', menu]] as const) {
    test(`${name}: 끝나기를 기다려 방금 복사한 글을 붙이고, 뒤에 친 글은 그 뒤에 들어간다`, async () => {
      const s = await bring();
      await how(s);
      type(s.ta(), '뒤');
      await rest(s);
      expect(s.texts()[1]).toEqual(['D둘째 문서뒤', 'E', 'F']);
    });
  }

  test('늦은 복사가 도는 동안 지금 문서에서 곧바로 복사했으면 그것을 붙인다', async () => {
    const s = await lateCell();
    await pickSecond(s);
    expect(copy(s)).toBe(true);
    key(s.ta(), 'End');
    paste(s);
    await rest(s);
    expect(s.fake.textOf(s.b)).toEqual(['둘째 문서둘째 문서']);
  });

  test('다른 문서의 복사가 한도까지 끝나지 않으면 붙이지 않고 알린다. 옛 글을 붙이지 않고, 뒤에 친 글은 들어간다', async () => {
    os().board = '옛글';
    const s = await setup({ edit: 5, ask: 1 });
    s.go('나.hwp');
    await s.calm();
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const pass = async (ms: number) => {
      for (let t = 0; t < ms; t += 250) await vi.advanceTimersByTimeAsync(250);
    };
    s.jam(s.b, sleep(62_000));
    key(s.ta(), 'End', { shiftKey: true });
    expect(copy(s)).toBe(false);
    s.go('가.hwp');
    await pass(500);
    s.pressCell(1, 0);
    await pass(500);
    paste(s);
    type(s.ta(), '뒤');
    await pass(14_000);
    expect(s.texts()[1][0]).toBe('D');
    await pass(2_000);
    expect(s.texts()[1][0]).toBe('D뒤');
    expect(s.notice()).toBe(COPIES_TEXT.notReady);
    // 복사는 제 차례에 끝나고, 붙이지 않은 것이 뒤늦게 들어가지 않는다.
    await pass(50_000);
    expect(os().board).toBe('둘째 문서');
    expect(s.texts()[1][0]).toBe('D뒤');
    paste(s);
    await pass(1_000);
    expect(s.texts()[1][0]).toBe('D뒤둘째 문서');
  });

  test('답이 없는 문서에서 복사하고 그 문서를 닫았으면 기다리지 않는다', async () => {
    for (const cells of [false, true]) {
      os().board = '옛글';
      const s = await setup({ edit: 5, ask: 1 });
      if (cells) s.pressCell(1, 1);
      else s.pressBody(0);
      await s.calm();
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      const pass = async (ms: number) => {
        for (let t = 0; t < ms; t += 250) await vi.advanceTimersByTimeAsync(250);
      };
      let free = () => {};
      s.jam(s.a, new Promise<void>((r) => (free = r)));
      type(s.ta(), '가');
      key(s.ta(), ...((cells ? ['F5'] : ['End', { shiftKey: true }]) as [string, KeyboardEventInit?]));
      expect(copy(s)).toBe(false);
      const press = (label: string) => [...document.querySelectorAll<HTMLElement>('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === label)!.click();
      press('가.hwp 닫기');
      await pass(31_000);
      press('저장하지 않고 닫기');
      await pass(500);
      s.pressBody(0);
      await pass(500);
      paste(s);
      await pass(500);
      expect(s.fake.textOf(s.b)[0]).toBe('옛글둘째 문서');
      free();
      await pass(1_000);
      vi.useRealTimers();
      await s.close();
      document.body.innerHTML = '';
    }
  });
});
