// 시험 전용: 씨앗을 정한 난수로 글쇠·누르기·복사·붙이기·조합의 차례를 만들고, 앱에 그대로 해 보고, 보이는 모든 것을 적는다.
import { clip, commit, compose, key, type, type FakeClipboard, type TestApp } from './tabFixture';

/** 더 오래 돌려 보려면 `VITE_TAB_SEEDS=1-200`처럼 준다. */
const [FROM, TO] = ((import.meta.env.VITE_TAB_SEEDS as string | undefined) ?? '1-8').split('-').map(Number);
export const SEEDS = Array.from({ length: TO - FROM + 1 }, (_, i) => FROM + i);
export const STEPS = 22;

/** mulberry32: 씨앗이 같으면 늘 같은 차례. */
export function dice(seed: number) {
  let a = seed;
  const next = () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return { chance: (p: number) => next() < p, pick: <T>(list: readonly T[]): T => list[Math.floor(next() * list.length)] };
}
export type Dice = ReturnType<typeof dice>;

export type Op =
  | { do: 'cell'; r: number; c: number }
  | { do: 'body'; para: number }
  | { do: 'type'; text: string }
  | { do: 'key'; key: string }
  /** 다른 앱에서 복사해 온 글을 붙인다. `plain`은 글자만 붙이기(클립보드를 뒤늦게 읽는다). */
  | { do: 'paste'; text: string; plain: boolean }
  /** 막 복사한 것을 곧바로 붙인다. */
  | { do: 'again' }
  /** 다른 문서(나.hwp)에 가서 복사해 온 글을 붙인다. 다녀오는 쪽은 그 복사가 끝나기를 기다리지 않고 붙인다. */
  | { do: 'bring'; text: string }
  | { do: 'copy'; cut: boolean; wide: boolean }
  | { do: 'compose'; text: string }
  | { do: 'commit'; text: string }
  | { do: 'wait'; ms: number };

export const CELLS = [[0, 2], [1, 0], [1, 1], [1, 2], [2, 0], [2, 1], [2, 2]] as const;

/** 다음 할 일. 조합 중이면 확정하거나 잇거나 그대로 둔다. */
export function draw(d: Dice, composing: string): Op {
  if (composing !== '') return d.chance(0.6) ? { do: 'commit', text: composing } : { do: 'wait', ms: d.pick([0, 8, 30]) };
  const kind = d.pick(['cell', 'cell', 'body', 'type', 'type', 'type', 'key', 'key', 'paste', 'paste', 'paste', 'copy', 'copy', 'again', 'compose', 'compose', 'wait'] as const);
  switch (kind) {
    case 'cell': {
      const [r, c] = d.pick(CELLS);
      return { do: 'cell', r, c };
    }
    case 'body':
      return { do: 'body', para: 0 };
    case 'type':
      return { do: 'type', text: d.pick(['가', '나다', 'a', '1']) };
    case 'key':
      return { do: 'key', key: d.pick(['Tab', 'Tab', 'ArrowRight', 'ArrowLeft', 'Backspace', 'Enter']) };
    case 'paste':
      return { do: 'paste', text: d.pick(['ㄱ\tㄴ', 'ㄷ\tㄹ\nㅁ\tㅂ', '글', '두 줄\n글']), plain: d.chance(0.2) };
    case 'again':
      return { do: 'again' };
    case 'copy':
      return { do: 'copy', cut: d.chance(0.3), wide: d.chance(0.5) };
    case 'compose':
      return { do: 'compose', text: d.pick(['한', '글']) };
    case 'wait':
      return { do: 'wait', ms: d.pick([0, 8, 30, 90]) };
  }
}

const cellSel = (s: TestApp) => [...s.view().querySelectorAll<HTMLElement>('.table-cell-sel')].map((e) => e.style.cssText);

/** 복사(잘라내기)한 뒤 아직 기다린 적이 없다. */
export const waits = { copied: false, cut: false };

export async function play(s: TestApp, op: Op, os: () => FakeClipboard): Promise<void> {
  // 잘라낸 글을 클립보드에 쓰는 사이 문서가 달라지면 지우지 않는다(탭과 상관없는 약속). 그 틈은 여기서 보지 않는다.
  if (waits.cut && op.do !== 'wait') {
    await s.calm(8);
    waits.cut = false;
  }
  switch (op.do) {
    case 'cell': return s.pressCell(op.r, op.c);
    case 'body': return s.pressBody(op.para);
    case 'type': {
      // 브라우저는 글자마다 글쇠 사건을 먼저 보낸다(입력기의 글자는 229).
      key(s.ta(), op.text[0]);
      return type(s.ta(), op.text);
    }
    case 'key': return void key(s.ta(), op.key);
    case 'paste': {
      // 다른 앱에 다녀오는 사이 앞선 복사는 이미 끝나 있다.
      if (waits.copied) await s.calm(8);
      waits.copied = false;
      os().board = op.text;
      if (op.plain) return void key(s.ta(), 'v', { ctrlKey: true, shiftKey: true });
      return void clip(s.ta(), 'paste', { 'text/plain': op.text });
    }
    case 'bring': {
      // 이 앱에서 글로 복사한 것이다(다녀오는 쪽은 그 복사가 끝나기를 기다리지 않는다).
      if (waits.copied) await s.calm(8);
      waits.copied = true;
      os().board = op.text;
      return void clip(s.ta(), 'paste', { 'text/plain': op.text });
    }
    case 'again': return void clip(s.ta(), 'paste', { 'text/plain': os().board });
    case 'copy': {
      // 사람처럼 고르기가 뜬 것을 보고 넓힌다. 앞선 일이 다 끝난 뒤라 이 자리에는 다녀오지 않는다.
      await s.calm(8);
      key(s.ta(), 'Escape');
      key(s.ta(), 'F5');
      await s.calm(8);
      if (op.wide) key(s.ta(), 'ArrowRight', { shiftKey: true });
      const { store } = clip(s.ta(), op.cut ? 'cut' : 'copy');
      // 글을 미리 읽어 두었으면 사건 안에서 쓴다.
      if (store['text/plain'] !== undefined) os().board = store['text/plain'];
      waits.copied = true;
      waits.cut = op.cut;
      return;
    }
    case 'compose': {
      key(s.ta(), 'Process', { keyCode: 229 });
      compose(s.ta(), '하');
      return compose(s.ta(), op.text, false);
    }
    case 'commit': return commit(s.ta(), op.text);
    case 'wait': return s.flush(op.ms);
  }
}

/** 문서와 화면에서 보이는 모든 것. */
export const look = (s: TestApp, os: () => FakeClipboard) => ({
  body: s.fake.textOf(s.a),
  tables: s.fake.tableRefs(s.a).map((_, n) => s.texts(n)),
  paper: s.paper(),
  caret: [...s.view().querySelectorAll<HTMLElement>('.caret')].map((e) => [e.style.left, e.style.top, e.style.height]),
  sel: [...s.view().querySelectorAll<HTMLElement>('.overlay .sel')].map((e) => e.style.cssText),
  cells: cellSel(s),
  board: os().board,
});

/** 끝까지 기다려 보고, 이어서 치고, 처음까지 되돌린 모습들. */
export async function finish(s: TestApp, os: () => FakeClipboard, stop: () => void) {
  await s.calm(12);
  const seen = [look(s, os)];
  type(s.ta(), '끝');
  await s.calm(12);
  seen.push(look(s, os));
  stop();
  for (let i = 0; i < 90; i++) key(s.ta(), 'z', { ctrlKey: true });
  await s.calm(8);
  const { body, tables } = look(s, os);
  return { seen, first: { body, tables } };
}

/** 처음 문서: 끝까지 되돌리면 이것이다. */
export const START = { body: ['표 앞 문단입니다.', '', '', '', '', '', '표 뒤 문단입니다.'], tables: [[['합침', 'C'], ['D', 'E', 'F'], ['G', 'H', 'I']]] };
