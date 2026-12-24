// 알림 자리 하나의 규칙: 답은 늘 뜨고, 안내는 자리가 빌 때까지 기다리며, 말한 것만 말한 것으로 적는다.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { Notes, SEEN_MS, type Hint } from './notes.svelte';

let at: string | null;
let docs: string[];
let busy: boolean;
let notes: Notes;
let asked: string[];

beforeEach(() => {
  vi.useFakeTimers();
  [at, docs, busy, asked, now] = ['a', ['a', 'b'], false, [], null];
  notes = new Notes({ active: () => at, open: (d) => docs.includes(d), busy: () => busy });
});
afterEach(() => {
  notes.dispose();
  vi.useRealTimers();
});

const pass = (ms: number) => vi.advanceTimersByTime(ms);
/** 떠 있는 것: 글, 단추 달린 것이면 `글 [단추]`. */
const seen = () => (notes.action ? `${notes.action.text} [${notes.action.action}]` : notes.text);
const memo = (text = '메모 2개', docId = 'a'): Hint => ({ docId, kind: 'memo', text, ms: 6000 });
const pages = (text: string, docId = 'a'): Hint => ({ docId, kind: 'pages', text, ms: 5000 });
/** 바깥 변경 알림. 차례가 오면 다시 묻는다(그때의 답은 `now`. 'same'은 그대로임을 보았다, null은 보지 못했다). */
let now: string | null = null;
const outside = (key: string, docId = 'a'): Hint => ({
  docId, kind: 'outside', key, text: key.startsWith('edited') ? '고침이 있음' : '바뀜', button: { text: key.startsWith('edited') ? '사본' : '불러오기', run: () => asked.push(`run ${key}`) }, ms: 30_000,
  again: async () => {
    asked.push(`again ${docId}`);
    const answer = now;
    await Promise.resolve();
    if (answer === 'same') notes.forget(docId, 'outside');
    else if (answer) notes.hint(outside(answer, docId));
  },
});
const undo = (docId = 'a') => ({ docId, kind: 'undo' as const, stays: true, text: '돌아갔습니다', button: { text: '되돌리기', run: () => asked.push('undo') } });
const go = (d: string | null) => {
  at = d;
  notes.look();
};
const close = () => notes.done(notes.action!.id);
/** 다시 물은 답이 오게 한다. */
const answered = () => vi.advanceTimersByTimeAsync(0);

test('답은 늘 곧바로 뜨고, 새 답이 앞의 답을 밀어낸다', () => {
  notes.say('하나', 5000);
  notes.answer(undo());
  expect(seen()).toBe('돌아갔습니다 [되돌리기]');
  notes.say('둘', 1000);
  expect(seen()).toBe('둘');
  pass(999);
  expect(seen()).toBe('둘');
  pass(1);
  expect(seen()).toBe('');
});

test('안내는 답도 단추 달린 알림도 밀어내지 않고 자리가 빌 때까지 기다린다', () => {
  notes.say('답', 3000);
  notes.hint(memo());
  expect(seen()).toBe('답');
  pass(3000);
  expect(seen()).toBe('메모 2개');
  pass(6000);
  notes.answer(undo());
  notes.hint(pages('3쪽'));
  expect(seen()).toBe('돌아갔습니다 [되돌리기]');
  close();
  expect(seen()).toBe('3쪽');
});

test('기다리는 것은 문서마다 종류마다 하나: 새것으로 바뀐다', () => {
  notes.say('답', 1000);
  notes.hint(pages('3쪽'));
  notes.hint(memo());
  notes.hint(pages('4쪽'));
  notes.hint(pages('9쪽', 'b'));
  pass(1000);
  expect(seen()).toBe('메모 2개');
  pass(6000);
  expect(seen()).toBe('4쪽');
  pass(5000);
  expect(seen()).toBe('');
  go('b');
  expect(seen()).toBe('9쪽');
});

test('딸려 일어난 일의 알림은 읽기 전에 그 일의 답에 밀려나면 답 뒤에 이어 보인다', () => {
  // [거둔 알림이 떠 있던 시간, 뒤에 온 답, 그 답의 갈래, 보이는 글]
  for (const [read, text, tail, want] of [
    [0, '굵게 켬', undefined, '굵게 켬. 부탁을 거뒀습니다.'],
    [SEEN_MS - 1, '3곳을 바꿨습니다.', undefined, '3곳을 바꿨습니다. 부탁을 거뒀습니다.'],
    // 다 읽었으면 답만.
    [SEEN_MS, '굵게 켬', undefined, '굵게 켬'],
    // 새 부탁처럼 거둔 것을 갈음하는 말은 이어 보이지 않는다.
    [0, '찾고 있습니다…', false, '찾고 있습니다…'],
    [0, '', undefined, ''],
  ] as const) {
    notes.say('부탁을 거뒀습니다.', 6000, true);
    pass(read);
    notes.say(text, 1000, tail);
    expect(seen(), `${read} ${text}`).toBe(want);
    notes.say('');
  }
  // 이어 보인 것은 읽을 만큼 보이고, 답이 거푸 와도 남는다.
  notes.say('부탁을 거뒀습니다.', 6000, true);
  notes.say('굵게 켬', 1000);
  notes.say('굵게 끔', 1000);
  expect(seen()).toBe('굵게 끔. 부탁을 거뒀습니다.');
  pass(7999);
  expect(seen()).toBe('굵게 끔. 부탁을 거뒀습니다.');
  pass(1);
  expect(seen()).toBe('');
});

test('다 읽을 새 없이 밀려난 글 안내는 다시 뜨고, 충분히 보인 것은 다시 뜨지 않는다', () => {
  notes.hint(memo());
  pass(SEEN_MS - 1);
  notes.say('답', 1000);
  pass(1000);
  expect(seen()).toBe('메모 2개');
  pass(SEEN_MS);
  notes.say('답', 1000);
  pass(1000);
  expect(seen()).toBe('');
  notes.hint(memo());
  expect(seen()).toBe('');
  notes.hint(memo('메모 3개'));
  expect(seen()).toBe('메모 3개');
});

test('밀려난 바깥 변경 알림은 자리가 비면 다시 묻고 그때의 사실로 뜬다', async () => {
  notes.hint(outside('changed:1'));
  now = 'edited:1';
  notes.say('답', 1000);
  expect(asked).toEqual([]);
  pass(1000);
  await answered();
  expect(asked).toEqual(['again a']);
  expect(seen()).toBe('고침이 있음 [사본]');
  now = 'same';
  notes.say('답', 1000);
  pass(1000);
  await answered();
  expect(asked).toEqual(['again a', 'again a']);
  expect(seen()).toBe('');
  pass(60_000);
  await answered();
  expect(asked).toHaveLength(2);
});

test('차례가 와서 물었는데 보지 못했으면 하려던 말을 그대로 한다', async () => {
  notes.hint(outside('changed:1'));
  notes.say('답', 1000);
  pass(1000);
  await answered();
  expect(seen()).toBe('바뀜 [불러오기]');
  go('b');
  expect(seen()).toBe('');
  go('a');
  await answered();
  expect(seen()).toBe('바뀜 [불러오기]');
  expect(asked).toEqual(['again a', 'again a']);
  // 묻는 사이 다른 탭으로 갔으면 거기서 뜨지 않고, 돌아오면 다시 묻는다.
  go('b');
  go('a');
  go('b');
  await answered();
  expect(seen()).toBe('');
  go('a');
  await answered();
  expect(seen()).toBe('바뀜 [불러오기]');
});

test('바깥 변경은 글 안내를 밀어내고, 기다리던 것 가운데서도 먼저다', async () => {
  notes.hint(memo());
  notes.hint(outside('changed:1'));
  expect(seen()).toBe('바뀜 [불러오기]');
  close();
  expect(seen()).toBe('메모 2개');
  // 답이 떠 있는 동안에는 답이 먼저다.
  notes.say('답', 1000);
  notes.hint(pages('3쪽'));
  notes.hint(outside('changed:2'));
  expect(seen()).toBe('답');
  now = 'changed:2';
  pass(1000);
  await answered();
  expect(seen()).toBe('바뀜 [불러오기]');
  close();
  expect(['3쪽', '메모 2개']).toContain(seen());
});

test('창이 뒤에 있는 동안은 시간을 세지 않는다: 단추 달린 것도 글도 돌아온 뒤에 처음부터 센다', () => {
  notes.hint(outside('changed:1'));
  const first = notes.action!;
  notes.front(false);
  expect(notes.action!.since).toBeNull();
  pass(60_000);
  notes.front(true);
  expect(notes.action!.id).toBe(first.id);
  expect(notes.action!.since).toBe(Date.now());
  close();
  notes.say('답', 3000);
  pass(2000);
  notes.front(false);
  pass(60_000);
  expect(seen()).toBe('답');
  notes.front(true);
  pass(2999);
  expect(seen()).toBe('답');
  pass(1);
  expect(seen()).toBe('');
});

test('창이 뒤에 있을 때 뜬 것도 돌아온 뒤에 센다. 뒤에 있던 시간은 읽은 시간이 아니다', () => {
  notes.front(false);
  notes.hint(memo());
  pass(60_000);
  expect(seen()).toBe('메모 2개');
  notes.front(true);
  pass(SEEN_MS - 1);
  notes.say('답', 1000);
  pass(1000);
  expect(seen()).toBe('메모 2개');
  // 앞에서 보인 시간은 창을 오가도 더한다.
  pass(SEEN_MS - 500);
  notes.front(false);
  pass(60_000);
  notes.front(true);
  pass(500);
  notes.say('답', 1000);
  pass(1000);
  expect(seen()).toBe('');
});

test('단추 달린 알림은 어느 문서의 것인지 함께 준다', () => {
  notes.answer(undo());
  expect(notes.action!.docId).toBe('a');
  notes.answer({ kind: 'copy', stays: true, text: '사본', button: { text: '열기', run: () => {} } });
  expect(notes.action!.docId).toBeUndefined();
});

test('단추·Esc·제 시간으로 끝난 것만 말한 것이다: 같은 열쇠는 다시 뜨지 않고 다른 열쇠는 뜬다', () => {
  notes.hint(outside('changed:1'));
  notes.press(notes.action!.id);
  expect(asked).toEqual(['run changed:1']);
  notes.hint(outside('changed:1'));
  expect(seen()).toBe('');
  notes.hint(outside('changed:2'));
  expect(seen()).toBe('바뀜 [불러오기]');
  close();
  notes.hint(outside('changed:2'));
  expect(seen()).toBe('');
  notes.forget('a', 'outside');
  notes.hint(outside('changed:2'));
  expect(seen()).toBe('바뀜 [불러오기]');
});

test('떠 있는 것과 열쇠가 같으면 그대로 두고, 글이 같으면 새로 그리지 않고 시간만 다시, 다르면 새로 그린다', () => {
  notes.hint(outside('changed:1'));
  const first = notes.action!;
  pass(10);
  notes.hint(outside('changed:1'));
  expect(notes.action).toBe(first);
  notes.hint(outside('changed:2'));
  expect(notes.action!.id).toBe(first.id);
  expect(notes.action!.since).toBeGreaterThan(first.since!);
  notes.hint(outside('edited:2'));
  expect(notes.action!.id).not.toBe(first.id);
  notes.press(notes.action!.id);
  expect(asked).toEqual(['run edited:2']);
});

test('문서의 안내는 그 문서를 볼 때만, 끝난 일의 알림은 탭을 옮겨도 보인다', async () => {
  now = 'changed:1';
  notes.hint(outside('changed:1'));
  go('b');
  expect(seen()).toBe('');
  go('a');
  await answered();
  expect(seen()).toBe('바뀜 [불러오기]');
  notes.answer(undo());
  go('b');
  expect(seen()).toBe('돌아갔습니다 [되돌리기]');
  notes.hint(memo('메모 1개', 'b'));
  close();
  expect(seen()).toBe('메모 1개');
});

test('닫은 문서의 것은 떠 있든 기다리든 거둔다. 늦게 온 안내와 답도 버린다', () => {
  notes.answer(undo());
  notes.hint(memo());
  docs = ['b'];
  go('b');
  expect(seen()).toBe('');
  docs = ['a', 'b'];
  go('a');
  expect(seen()).toBe('');
  docs = ['b'];
  go('b');
  notes.hint(memo());
  notes.answer(undo());
  expect(seen()).toBe('');
});

test('다시 연 문서의 안내는 거두고 끝난 일의 알림은 남긴다. 말한 메모 수는 같으면 되풀이하지 않는다', () => {
  notes.hint(memo());
  pass(6000);
  notes.hint(outside('changed:1'));
  close();
  notes.answer(undo());
  notes.hint(pages('3쪽'));
  notes.reopened('a');
  expect(seen()).toBe('돌아갔습니다 [되돌리기]');
  notes.hint(memo());
  close();
  expect(seen()).toBe('');
  notes.hint(outside('changed:1'));
  expect(seen()).toBe('바뀜 [불러오기]');
});

test('불러오는 동안 안내는 기다리고 답은 보인다', () => {
  notes.say('앞의 답', 5000);
  notes.loading('a');
  busy = true;
  expect(seen()).toBe('');
  notes.hint(memo());
  expect(seen()).toBe('');
  notes.say('답', 1000);
  expect(seen()).toBe('답');
  pass(1000);
  expect(seen()).toBe('');
  busy = false;
  notes.look();
  expect(seen()).toBe('메모 2개');
});

test('확인이 길어지면 떠 있던 것이 자리를 내주고, 끝나면 안내는 다시 나온다', async () => {
  notes.hint(outside('changed:1'));
  busy = true;
  notes.makeRoom('b', notes.last);
  expect(seen()).toBe('바뀜 [불러오기]');
  notes.makeRoom('a', notes.last);
  expect(seen()).toBe('');
  notes.answer(undo());
  notes.makeRoom('a', notes.last);
  expect(seen()).toBe('');
  busy = false;
  notes.look();
  await answered();
  expect(seen()).toBe('바뀜 [불러오기]');
});

test('길어진 확인은 묻기 전에 뜬 것만 치운다. 읽기 전인 못 한 일의 알림은 확인도 불러오기도 치우지 않는다', () => {
  notes.say('앞의 답', 5000);
  const before = notes.last;
  notes.say('방금 온 답', 5000);
  notes.makeRoom('a', before);
  expect(seen()).toBe('방금 온 답');
  notes.makeRoom('a', notes.last);
  expect(seen()).toBe('');
  notes.say('못 했습니다', 6000, true);
  notes.makeRoom('a', notes.last);
  notes.loading('a');
  expect(seen()).toBe('못 했습니다');
  pass(SEEN_MS);
  notes.makeRoom('a', notes.last);
  expect(seen()).toBe('');
});

test('불러오기를 시작하면 그 문서의 바깥 변경 알림을 거두고, 다른 알림은 남긴다', () => {
  notes.hint(outside('changed:1'));
  notes.loading('a');
  expect(seen()).toBe('');
  notes.answer(undo());
  notes.loading('a');
  expect(seen()).toBe('돌아갔습니다 [되돌리기]');
  notes.say('b의 답', 5000);
  go('b');
  notes.loading('a');
  expect(seen()).toBe('b의 답');
});

test('다른 탭으로 옮긴 뒤에 온 그 문서만의 답은 돌아올 때까지 기다린다', async () => {
  notes.hint(outside('edited:1'));
  close();
  go('b');
  notes.answer(outside('edited:1'));
  expect(seen()).toBe('');
  now = 'edited:1';
  go('a');
  await answered();
  expect(seen()).toBe('고침이 있음 [사본]');
});

test('창으로 돌아온 때의 바깥 변경은 그 전에 뜬 글만 밀어낸다', () => {
  notes.say('앞의 답', 5000);
  const back = notes.last;
  notes.say('방금 온 답', 5000);
  notes.hint(outside('changed:1'), back);
  expect(seen()).toBe('방금 온 답');
  notes.hint(outside('changed:1'), notes.last);
  expect(seen()).toBe('바뀜 [불러오기]');
  // 단추 달린 알림은 그 전의 것이라도 밀어내지 않는다.
  notes.answer(undo());
  notes.hint(outside('changed:1'), notes.last);
  expect(seen()).toBe('돌아갔습니다 [되돌리기]');
});

test('거둔 안내는 말한 것이 아니다', () => {
  notes.say('답', 1000);
  notes.hint(pages('3쪽'));
  notes.forget('a', 'pages');
  pass(1000);
  expect(seen()).toBe('');
  notes.hint(pages('3쪽'));
  expect(seen()).toBe('3쪽');
  notes.drop('a', 'pages');
  notes.hint(pages('3쪽'));
  expect(seen()).toBe('3쪽');
});
