import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { CLIP_WAIT_MS, textOf } from './clipboard';
import { copyInFlight, copyText, lastCopy, LateCopy, noteCopy, ownCopy } from './copies';

/** 클립보드가 바뀐 횟수를 묻는 명령. 셀 수 없는 곳이면 null을 답한다. */
let changes: () => Promise<number | null> = async () => null;
vi.mock('../native', async (original) => ({ ...((await original()) as Record<string, unknown>), clipMark: () => changes(), clipRead: async () => board }));

let board = '';
const put = async (t: string): Promise<void> => void (board = t);
/** 밖에서 푸는 약속. */
function gate<T>() {
  let open: (v: T) => void = () => {};
  const p = new Promise<T>((r) => (open = r));
  return { p, open };
}
beforeEach(() => {
  board = '';
  changes = async () => null;
  noteCopy('', false);
});
afterEach(() => void vi.useRealTimers());

/** 늦은 복사 하나를 시작한다. `open(글)`이 부르면 읽은 글을 쓴다(null이면 고른 것이 없었다). */
function late(write = put) {
  const c = new LateCopy(write);
  const { p, open } = gate<string | null>();
  const done = c.follow(p, p.then(async (t) => (t === null ? false : (await c.write(t), true))));
  return { open, done };
}
const waiting = async () => textOf((await copyInFlight(() => {}, '')?.()) ?? null);

describe('클립보드에 묶음 빈칸이 보통 빈칸으로 적혔을 때(우분투)', () => {
  const [hard, soft] = [{ text: '가\u00a0나', cells: false }, { text: '가 나', cells: false }];

  test('그대로 같은 복사가 먼저이고, 없을 때만 접어 견준다', () => {
    noteCopy(soft.text, false);
    expect(ownCopy(null, '가 나', hard)).toBe(lastCopy());
    expect(ownCopy(null, '가\u00a0나', hard)).toBe(hard);
    noteCopy('다른 글', false);
    expect(ownCopy(null, '가 나', hard)).toBe(hard);
    expect(ownCopy(null, '가  나', hard)).toBeNull();
    // 읽은 글에 묶음 빈칸이 있으면 이 앱이 보통 빈칸으로 쓴 글이 아니다.
    expect(ownCopy(null, '가\u00a0나', soft)).toBeNull();
  });

  test('창만 떠났다 왔으면 앞서 복사한 그 글을 밖에서 새로 복사한 글로 짐작하지 않는다', async () => {
    noteCopy(hard.text, false);
    const a = late();
    window.dispatchEvent(new Event('blur'));
    const got = copyInFlight(() => {}, soft.text)!();
    a.open('뒤 복사');
    expect(textOf(await got)).toBe('뒤 복사');
    await a.done;
  });
});

describe('복사의 차례', () => {
  test('늦게 시작한 것이 이미 썼으면 쓰지 않는다. 시작만 하고 쓸 글이 없었으면 앞 것이 남는다', async () => {
    const [a, b, c] = [late(), late(), late()];
    c.open(null);
    b.open('둘');
    await b.done;
    a.open('하나');
    expect(await a.done).toBe(true);
    expect([board, lastCopy()?.text]).toEqual(['둘', '둘']);
    const d = late();
    noteCopy('사건', true);
    d.open('늦은 글');
    await d.done;
    expect([board, lastCopy()]).toEqual(['둘', { text: '사건', cells: true }]);
  });

  test('편집 줄 밖의 복사(받아 적은 글, 요약)도 같은 차례를 따른다', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: put } });
    const a = late();
    await copyText('요약');
    expect(copyInFlight(() => {}, '')).toBeNull();
    a.open('늦은 글');
    await a.done;
    expect([board, lastCopy()]).toEqual(['요약', { text: '요약', cells: false }]);
    vi.unstubAllGlobals();
  });

  test('운영체제가 앞 복사를 늦게 써 뒤 복사를 덮으면 뒤 복사를 다시 쓴다', async () => {
    vi.useFakeTimers();
    const slow = late((t) => new Promise((r) => setTimeout(() => r(void (board = t)), CLIP_WAIT_MS + 5_000)));
    slow.open('늦게 써지는 글');
    const end = expect(slow.done).rejects.toThrow();
    await vi.advanceTimersByTimeAsync(CLIP_WAIT_MS);
    await end;
    const b = late();
    b.open('새 글');
    await b.done;
    expect(board).toBe('새 글');
    // 이 복사의 쓰기도 늦게 써지는 쪽을 쓰지만(한도 20초), 끝에는 새 글이 남는다.
    await vi.advanceTimersByTimeAsync(5_000);
    expect(board).toBe('늦게 써지는 글');
    await vi.advanceTimersByTimeAsync(CLIP_WAIT_MS + 5_000);
    expect(board).toBe('새 글');
  });
});

describe('쓰는 중인 복사를 기다려 붙이기', () => {
  test('쓰는 중인 것이 없거나 더 새 복사가 썼으면 기다리지 않는다', async () => {
    expect(copyInFlight(() => {}, '')).toBeNull();
    const a = late();
    expect(copyInFlight(() => {}, '')).not.toBeNull();
    noteCopy('사건', false);
    expect(copyInFlight(() => {}, '')).toBeNull();
    a.open('늦은 글');
    await a.done;
    const b = late();
    b.open('글');
    await b.done;
    expect(copyInFlight(() => {}, '')).toBeNull();
  });

  test('가장 새 것의 글이고, 고른 것이 없던 복사는 앞의 것으로, 모두 그랬으면 주는 글로 넘어간다', async () => {
    const [a, b] = [late(), late()];
    const got = waiting();
    b.open(null);
    a.open('하나');
    expect(await got).toBe('하나');
    const c = late();
    board = '클립보드';
    const none = vi.fn();
    const other = copyInFlight(() => {}, none);
    c.open(null);
    expect(await other!()).toBe('클립보드');
    expect(none).not.toHaveBeenCalled();
  });

  test('잘라낸 글을 이미 썼으면 지우기가 남았어도 클립보드에 있는 것을 붙인다(그 사이 다른 앱에서 복사했을 수 있다)', async () => {
    const c = new LateCopy(put);
    const erased = gate<boolean>();
    void c.follow(Promise.resolve('글'), c.write('글').then(() => erased.p));
    expect(copyInFlight(() => {}, '')).not.toBeNull();
    await new Promise((r) => setTimeout(r));
    expect(board).toBe('글');
    expect(copyInFlight(() => {}, '')).toBeNull();
    erased.open(true);
  });

  test('제 차례부터 한도까지 오지 않으면 알리고 빈 글을 준다', async () => {
    vi.useFakeTimers();
    late();
    const said = vi.fn();
    const take = copyInFlight(said, '')!;
    await vi.advanceTimersByTimeAsync(CLIP_WAIT_MS * 2);
    expect(said).not.toHaveBeenCalled();
    let got: string | null = null;
    void take().then((t) => (got = textOf(t)));
    await vi.advanceTimersByTimeAsync(CLIP_WAIT_MS - 1);
    expect(got).toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(got).toBe('');
    expect(said).toHaveBeenCalledTimes(1);
  });
});

describe('이 앱의 쓰기도 세는 곳(맥)', () => {
  let n = 0;
  const own = async (t: string) => {
    await rest(2);
    board = t;
    n++;
  };
  const outside = (t: string) => {
    board = t;
    n++;
  };
  const rest = (ms: number) => new Promise((r) => setTimeout(r, ms));
  /** 묻는 데 `ms`가 걸린다. 횟수는 물은 때의 것이다. */
  const asks = (ms: number) => {
    changes = () => {
      const was = n;
      return rest(ms).then(() => was);
    };
  };
  beforeEach(() => rest(60)); // 앞의 noteCopy가 닿는다

  test('앞선 복사가 쓰는 동안 붙여도, 이 앱이 쓴 것을 밖에서 복사한 것으로 보지 않는다', async () => {
    for (const ms of [0, 5]) {
      for (const at of [0, 1, 6, 8]) {
        asks(ms);
        board = '옛글';
        const c = late(own);
        await rest(20);
        c.open('늦은 글');
        await rest(at);
        const take = copyInFlight(() => {}, '옛글');
        expect(take ? textOf(await take()) : board, `${ms}/${at}`).toBe('늦은 글');
        await c.done;
      }
    }
  });

  test('이 앱이 잇따라 쓴 것은 차례대로, 밖에서 복사한 것은 덮지 않는다', async () => {
    for (const ms of [0, 5]) {
      asks(ms);
      const [a, b] = [late(own), late(own)];
      await rest(20);
      a.open('하나');
      b.open('둘');
      await Promise.all([a.done, b.done]);
      expect(board).toBe('둘');
      const [c, d] = [late(own), late(own)];
      await rest(20);
      c.open('셋');
      await c.done;
      await rest(20);
      expect(board).toBe('셋');
      outside('밖');
      d.open('넷');
      await d.done;
      expect(board).toBe('밖');
    }
  });

  test('앞선 복사가 쓰는 사이에 시작한 복사도 버리지 않는다', async () => {
    asks(0);
    const slow = async (t: string) => {
      await rest(5);
      board = t;
      n++;
    };
    for (const at of [0, 2, 4, 7]) {
      const a = late(slow);
      await rest(20);
      a.open('하나');
      await rest(at);
      const b = late(slow);
      await a.done;
      b.open('둘');
      await b.done;
      expect([at, board]).toEqual([at, '둘']);
    }
  });

  test('사건 안에서 쓴 글이 늦게 닿아도 바로 뒤의 늦은 복사를 버리지 않는다', async () => {
    asks(0);
    noteCopy('사건', false);
    setTimeout(() => n++, 10);
    const c = late(own);
    c.open('늦은 글');
    await c.done;
    expect(board).toBe('늦은 글');
  });
});
