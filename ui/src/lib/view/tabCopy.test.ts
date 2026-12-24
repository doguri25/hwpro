// 문서(탭)를 오가며 복사하고 붙인다: 클립보드는 하나뿐이라 문서가 달라도 복사한 차례가 지켜져야 한다(edit/copies.ts).
import { describe, expect, test, vi } from 'vitest';
import { COPIES_TEXT } from '../edit/copies';
import { PAPER_MENU_TEXT } from '../edit/paperMenuText';
import { clip, key, sleep, tabApps, type, type TestApp } from './tabFixture';

// 앱을 통째로 띄운다: 붐비는 기계에서는 첫 시험이 5초를 넘긴다.
vi.setConfig({ testTimeout: 20_000 });
vi.mock('../backend', async (original) => (await import('./tabFixture')).fakeModule(original));
vi.mock('../native', async (original) => ({ ...((await original()) as Record<string, unknown>), clipMark: () => os().mark() }));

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
  for (let i = 0; i < 200 && !item(); i++) await s.flush(10); // 바쁜 문서면 줄의 제 차례에 뜬다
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

  describe('무엇을 복사했는지도 함께 온다', () => {
    /** 나.hwp의 '이름⇥둘째 문서'를 늦게 복사하고 가.hwp의 칸 D에 커서를 둔다. */
    const words = async () => {
      const s = await setup(SLOW);
      s.go('나.hwp');
      s.pressBody(0);
      await s.calm();
      type(s.ta(), '이름');
      key(s.ta(), 'Tab');
      key(s.ta(), 'Home');
      key(s.ta(), 'End', { shiftKey: true });
      expect(copy(s)).toBe(false);
      s.go('가.hwp');
      s.pressCell(1, 0);
      await s.flush(80);
      return s;
    };
    /** 가.hwp의 칸 D·G를 늦게 복사한다. */
    const column = async () => {
      const s = await setup(SLOW);
      s.pressCell(1, 0);
      await s.calm();
      type(s.ta(), '가');
      key(s.ta(), 'F5');
      key(s.ta(), 'ArrowDown', { shiftKey: true });
      expect(copy(s)).toBe(false);
      return s;
    };
    for (const [name, how] of [['Ctrl+V', paste], ['메뉴', menu]] as const) {
      test(`${name}: 탭이 든 글은 글로 붙는다`, async () => {
        const s = await words();
        await how(s);
        await rest(s);
        expect([s.texts()[1], s.texts()[2]]).toEqual([['D이름\t둘째 문서', 'E', 'F'], ['G', 'H', 'I']]);
      });

      test(`${name}: 칸은 칸으로 붙는다`, async () => {
        const s = await column();
        s.pressCell(1, 2);
        await how(s);
        await rest(s);
        expect([s.texts()[1], s.texts()[2]]).toEqual([['D가', 'E', 'D가'], ['G', 'H', 'G']]);
      });

      test(`${name}: 칸을 다른 문서의 본문에 붙이면 표가 생긴다`, async () => {
        const s = await column();
        s.go('나.hwp');
        s.pressBody(0);
        await how(s);
        await rest(s);
        expect([s.fake.tableRefs(s.b).length, s.fake.textOf(s.b).includes('둘째 문서')]).toEqual([1, true]);
      });
    }
  });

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

/** 가짜 시계로 `ms`를 보낸다. */
const pass = async (ms: number) => {
  for (let t = 0; t < ms; t += 250) await vi.advanceTimersByTimeAsync(250);
};
const clock = () => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
/** 가.hwp가 `ms` 동안 바쁜 채 본문 글을 늦게 복사하고 나.hwp의 맨 앞으로 간다. */
const busyCopy = async (ms: number) => {
  const s = await setup({ edit: 5, ask: 1 });
  s.go('나.hwp');
  s.pressBody(0);
  await s.calm();
  s.go('가.hwp');
  s.pressBody(0);
  await s.calm();
  clock();
  s.jam(s.a, sleep(ms));
  key(s.ta(), 'End', { shiftKey: true });
  expect(copy(s)).toBe(false);
  s.go('나.hwp');
  s.pressBody(0);
  await pass(250);
  return s;
};

describe('늦은 복사가 도는 동안 밖에서 더 새로 복사했다', () => {
  const places = { '바뀐 횟수를 아는 곳': [0, false], '글의 지문만 아는 곳(웨이랜드)': [null, true], '아무것도 모르는 곳(창이 초점을 잃었는지로 짐작한다)': [null, false] } as const;
  for (const [where, [changes, marks]] of Object.entries(places)) {
    const at = () => Object.assign(os(), { changes, marks });
    // 짐작한 것이면 앞선 복사를 버리지 않는다.
    const guess = changes === null && !marks;
    describe(where, () => {
      for (const [name, how] of [['Ctrl+V', paste], ['글자만 붙이기', plain], ['메뉴', menu]] as const) {
        test(`${name}: 그 글을 곧바로 붙이고, 앞선 복사는 그것을 덮지 않는다`, async () => {
          at();
          os().board = '옛글';
          const s = await lateCell();
          os().outside('밖의 새 글');
          s.go('나.hwp');
          s.pressBody(0);
          await how(s);
          await rest(s);
          expect(s.fake.textOf(s.b)).toEqual(['밖의 새 글둘째 문서']);
          expect(os().board).toBe(guess ? 'D가' : '밖의 새 글');
          expect(s.texts()[1]).toEqual(['D가', 'E', 'F']);
        });
      }

      test('긴 일을 하는 문서의 복사도 기다리지 않는다', async () => {
        at();
        os().board = '옛글';
        const s = await busyCopy(62_000);
        os().outside('밖의 새 글');
        paste(s);
        await pass(1_000);
        expect(s.fake.textOf(s.b)).toEqual(['밖의 새 글둘째 문서']);
        await pass(63_000);
        expect(os().board).toBe(guess ? '표 앞 문단입니다.' : '밖의 새 글');
      });

      if (!guess)
        test('붙이지 않아도 앞선 복사가 밖에서 복사한 글을 덮지 않는다. 잘라내기면 글은 차례대로 지운다', async () => {
          at();
          os().board = '옛글';
          const s = await lateCell('cut');
          os().outside('밖의 새 글');
          await rest(s);
          expect(os().board).toBe('밖의 새 글');
          expect(s.texts()[1]).toEqual(['', 'E', 'F']);
        });

      test('창만 떠났다 왔으면 전에 밖에서 복사해 둔 글이 새것이 아니다: 늦은 복사와 잘라낸 글이 클립보드에 남는다', async () => {
        for (const how of ['copy', 'cut'] as const) {
          at();
          os().board = '어제 복사한 글';
          const s = await lateCell(how);
          window.dispatchEvent(new Event('blur'));
          window.dispatchEvent(new Event('focus'));
          s.go('나.hwp');
          s.pressBody(0);
          paste(s);
          await rest(s);
          if (!guess) expect([how, s.fake.textOf(s.b)]).toEqual([how, ['D가둘째 문서']]);
          expect([how, os().board, s.texts()[1][0]]).toEqual([how, 'D가', how === 'cut' ? '' : 'D가']);
          await s.close();
          document.body.innerHTML = '';
        }
      });

      test('클립보드에 글이 없어도 앞선 복사를 붙이면 붙일 글이 없다고 하지 않는다', async () => {
        for (const how of [menu, plain]) {
          at();
          os().board = '';
          const s = await lateCell();
          window.dispatchEvent(new Event('blur'));
          window.dispatchEvent(new Event('focus'));
          s.go('나.hwp');
          s.pressBody(0);
          await how(s);
          await rest(s);
          expect([s.fake.textOf(s.b), s.notice()]).toEqual([['D가둘째 문서'], '']);
          // 기다릴 복사가 없고 정말 비었으면 알린다.
          os().board = '';
          await how(s);
          await s.calm(8);
          expect([s.fake.textOf(s.b), s.notice()]).toEqual([['D가둘째 문서'], PAPER_MENU_TEXT.noText]);
          await s.close();
          document.body.innerHTML = '';
        }
      });
    });
  }

  test('창만 떠났다 돌아왔으면 방금 복사한 글을 붙인다', async () => {
    for (const count of [true, false]) {
      os().changes = count ? 0 : null;
      os().board = '옛글';
      const s = await setup(SLOW);
      s.go('나.hwp');
      s.pressBody(0);
      await s.calm();
      paste(s); // 이 글은 앞에서 이미 보았다
      await rest(s);
      s.go('가.hwp');
      s.pressCell(1, 0);
      await s.calm();
      type(s.ta(), '가');
      key(s.ta(), 'F5');
      expect(copy(s)).toBe(false);
      window.dispatchEvent(new Event('blur'));
      window.dispatchEvent(new Event('focus'));
      s.go('나.hwp');
      s.pressBody(0);
      paste(s);
      await rest(s);
      expect(s.fake.textOf(s.b)).toEqual(['D가옛글둘째 문서']);
      expect(os().board).toBe('D가');
      await s.close();
      document.body.innerHTML = '';
    }
  });

  test('앱 안 입력칸에서 복사한 것도 차례에 든다', async () => {
    const s = await lateCell();
    const bar = document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
    bar.value = '찾을 말';
    bar.select();
    bar.dispatchEvent(new Event('copy', { bubbles: true, cancelable: true }));
    os().board = '찾을 말';
    s.go('나.hwp');
    s.pressBody(0);
    paste(s);
    await rest(s);
    expect(s.fake.textOf(s.b)).toEqual(['찾을 말둘째 문서']);
    expect(os().board).toBe('찾을 말');
  });
});

describe('쓰지 못한 복사', () => {
  for (const how of ['cut', 'copy'] as const) {
    for (const ms of [0, 1_500]) {
      test(`나중에 시작한 복사를 운영체제가 ${ms}ms 뒤에 거절하면 앞선 ${how === 'cut' ? '잘라내기' : '복사'}가 클립보드에 남는다`, async () => {
        os().board = '옛글';
        const s = await lateCell(how);
        os().write = async (t) => {
          if (t !== '둘째 문서') return void (os().board = t);
          await sleep(ms);
          throw new Error('거절');
        };
        s.go('나.hwp');
        s.pressBody(0);
        key(s.ta(), 'End', { shiftKey: true });
        expect(copy(s)).toBe(false);
        await rest(s);
        expect(os().board).toBe('D가');
        expect(s.texts()[1]).toEqual([how === 'cut' ? '' : 'D가', 'E', 'F']);
        expect(s.notice()).toBe(PAPER_MENU_TEXT.copyFailed);
      });
    }
  }
});

test('늦은 복사를 여러 번 붙여도 한도만큼만 기다린다. 끝난 뒤 다시 붙이면 복사한 글이다', async () => {
  const s = await busyCopy(62_000);
  for (let i = 0; i < 4; i++) {
    paste(s);
    await pass(1_000);
  }
  type(s.ta(), '뒤');
  await pass(12_500);
  expect(s.fake.textOf(s.b)).toEqual(['뒤둘째 문서']);
  expect(s.notice()).toBe(COPIES_TEXT.notReady);
  await pass(50_000);
  paste(s);
  await pass(1_000);
  expect(s.fake.textOf(s.b)).toEqual(['뒤표 앞 문단입니다.둘째 문서']);
});
