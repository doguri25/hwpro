// 지난 녹음(둘째 판 커밋 2): 목록, 열기, 두 걸음 지우기, 글쇠, 녹음 중.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import FeatureLayer from '../features/FeatureLayer.svelte';
import { ModelState } from '../settings/modelState.svelte';
import { RecPlayer } from './player.svelte';
import { RecSession } from './recSession.svelte';
import { Recordings, recWhen } from './recordings.svelte';
import { SummarySession } from './summarySession.svelte';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

const DAY = 86_400_000;
const NOON = new Date(2026, 11, 20, 12, 0).getTime();

async function setup(records: { doc?: 'mine' | 'other'; text?: string; at?: number }[] = []) {
  const backend = new FakeBackend();
  backend.voiceModel = { ...backend.voiceModel, present: true };
  const mine = backend.addEditable('회의.hwp', ['가나다']).docId;
  const other = backend.addEditable('다른.hwp', ['가나다']).docId;
  let now = NOON;
  backend.recClock = () => now;
  const ids: string[] = [];
  for (const r of records) {
    now = r.at ?? now + 1000;
    const { recId } = await backend.recStart(r.doc === 'other' ? other : mine);
    ids.push(recId);
    if (r.text) backend.pushRecLine({ startMs: 0, endMs: 1000, text: r.text });
    now += 65_000;
    await backend.recStop();
  }
  now = NOON + DAY;
  const said: string[] = [];
  const say = (m: string) => void said.push(m);
  const consent = { seen: () => true, markSeen() {} };
  const model = new ModelState(backend, 1_000_000);
  const rec = new RecSession(backend, say, { pollMs: 1_000_000, consent, model });
  const summary = new SummarySession(backend, say, { consent });
  const recordings = new Recordings(backend, say, () => now);
  const player = new RecPlayer(backend, say, { blocked: () => rec.recording });
  cleanup.push(() => rec.dispose(), () => model.dispose());
  const target = document.createElement('div');
  document.body.append(target);
  let returned = 0;
  const props = $state({ rec, summary, recordings, player, activeDocId: mine as string | null, onfocusreturn: () => void returned++ });
  const comp = mount(FeatureLayer, { target, props }) as ReturnType<typeof FeatureLayer>;
  cleanup.push(() => void unmount(comp));
  await settle();
  const card = () => target.querySelector<HTMLElement>('[data-testid="rec-list"]');
  const panel = () => target.querySelector<HTMLElement>('[data-testid="rec-panel"]');
  const items = () => [...target.querySelectorAll<HTMLButtonElement>('button.item')];
  const button = (name: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim().startsWith(name) || b.getAttribute('aria-label') === name);
  const key = (k: string) => (document.activeElement ?? card()!).dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  const open = async () => {
    expect(comp.openRecordings()).toBe(true);
    await settle();
  };
  return { backend, mine, other, ids, said, rec, summary, recordings, target, props, card, panel, items, button, key, open, returned: () => returned };
}

describe('지난 녹음 목록', () => {
  test('이 문서의 녹음이 먼저, 그 아래 다른 녹음. 저마다 새것부터. 언제·길이·첫 글·요약 있음', async () => {
    const s = await setup([{ text: '첫 회의입니다' }, { doc: 'other', text: '다른 문서의 회의' }, {}]);
    await s.backend.aiSummarize(s.ids[0]);
    await s.open();
    expect([...s.target.querySelectorAll('h3')].map((h) => h.textContent)).toEqual(['이 문서의 녹음', '다른 녹음']);
    expect(s.items().map((b) => b.dataset.rec)).toEqual([s.ids[2], s.ids[0], s.ids[1]]);
    expect(s.items().map((b) => b.querySelector('.text')?.textContent)).toEqual(['받아 적은 글 없음', '첫 회의입니다', '다른 문서의 회의']);
    expect(s.items()[1].textContent).toContain('어제 12:00');
    expect(s.items()[1].textContent).toContain('01:05');
    expect(s.items().map((b) => b.querySelector('.tag')?.textContent)).toEqual([undefined, '요약 있음', undefined]);
    expect(document.activeElement).toBe(s.items()[0]);
  });

  test('목록을 읽는 사이에도 Esc가 듣고, 그사이 다른 곳을 눌렀으면 초점을 빼앗지 않는다', async () => {
    const s = await setup([{ text: '회의입니다' }]);
    let answer!: () => void;
    const late = () => {
      const wait = new Promise<void>((r) => (answer = r));
      const real = s.backend.recList.bind(s.backend);
      vi.spyOn(s.backend, 'recList').mockImplementationOnce((id) => wait.then(() => real(id)));
    };
    late();
    await s.open();
    expect(document.activeElement).toBe(s.card());
    s.key('Escape');
    await settle();
    expect(s.card()).toBeNull();
    answer();
    late();
    await s.open();
    const paper = document.body.appendChild(document.createElement('textarea'));
    cleanup.push(() => paper.remove());
    paper.focus();
    answer();
    await settle();
    expect(s.items()).toHaveLength(1);
    expect(document.activeElement).toBe(paper);
  });

  test('다시 읽는 사이에 옮겨 선 줄과 지우기 물음을 지키고, 줄이 다른 묶음으로 가도 따라간다', async () => {
    const s = await setup([{ text: '하나' }, { text: '둘' }, { text: '셋' }]);
    let answer!: () => void;
    const late = () => {
      const wait = new Promise<void>((r) => (answer = r));
      const real = s.backend.recList.bind(s.backend);
      vi.spyOn(s.backend, 'recList').mockImplementationOnce((id) => wait.then(() => real(id)));
    };
    const at = () => (document.activeElement as HTMLElement).dataset.rec;
    // 첫 화면이 읽은 뒤라 모두 "다른 녹음"에 있고, 다시 열면 옛 줄이 바로 보인다.
    await s.recordings.load(null);
    late();
    await s.open();
    s.key('ArrowDown');
    s.key('ArrowDown');
    expect(at()).toBe(s.ids[1]);
    answer();
    await settle();
    expect(s.target.querySelector('h3')?.textContent).toBe('이 문서의 녹음');
    expect(at()).toBe(s.ids[1]);

    s.key('Escape');
    await settle();
    await s.recordings.load(null);
    late();
    await s.open();
    s.key('ArrowDown');
    s.key('ArrowDown');
    s.key('Delete');
    await settle();
    expect(document.activeElement).toBe(s.button('정말 지우기'));
    answer();
    await settle();
    expect(document.activeElement).toBe(s.button('정말 지우기'));
    expect(s.recordings.asking).toBe(s.ids[1]);
  });

  test('언제: 그제부터는 날짜에 시각을 붙인다', () => {
    const at = (ms: number) => ({ recId: 'r', ms: 0, hasTranscript: false, startedAtMs: ms });
    expect(recWhen(at(NOON - 10 * DAY), NOON)).toBe('12월 10일 12:00');
    expect(recWhen(at(NOON - 3_700_000), NOON)).toBe('오늘 10:58');
  });

  test('누르면 패널이 그 녹음을 멈춘 상태로 연다. 다른 문서의 것도, 요약과 듣기도 그대로', async () => {
    const s = await setup([{ doc: 'other', text: '지난 회의입니다' }]);
    await s.open();
    s.items()[0].click();
    await settle();
    expect(s.card()).toBeNull();
    expect(s.panel()?.dataset.state).toBe('done');
    expect(s.target.querySelector('.line .x')?.textContent).toBe('지난 회의입니다');
    expect(s.panel()?.textContent, '방금 저장한 것처럼 말하지 않는다').not.toContain('저장했습니다');
    expect(document.activeElement).toBe(s.target.querySelector('button.line'));
    expect((s.target.querySelector('button.line') as HTMLButtonElement).disabled).toBe(false);
    s.button('요약하기')!.click();
    await settle();
    expect(s.backend.calls.find((c) => c.name === 'ai_summarize')?.args).toEqual({ recId: s.ids[0], again: false });
  });

  test('글이 없는 것은 "글로 받아 적기"', async () => {
    const s = await setup([{}]);
    await s.open();
    s.items()[0].click();
    await settle();
    expect(document.activeElement).toBe(s.button('글로 받아 적기'));
    s.button('글로 받아 적기')!.click();
    await settle();
    expect(s.rec.finishing).toBe(true);
    s.backend.finishRecTranscript([{ startMs: 0, endMs: 9, text: '늦게 적은 글' }]);
    await s.rec.poll();
    await settle();
    expect(s.target.querySelector('.line .x')?.textContent).toBe('늦게 적은 글');
    expect(s.button('요약하기')).toBeDefined();
  });

  test('아직 받아 적고 있는 녹음을 열면 끝까지 이어 본다', async () => {
    const s = await setup([{}, {}]);
    await s.backend.recTranscribe(s.ids[0]);
    expect(await s.rec.openPast(s.ids[0])).toBe(true);
    expect([s.rec.finishing, s.rec.stage]).toEqual([true, 'refine']);
    expect(await s.rec.openPast(s.ids[1])).toBe(true);
    expect(s.rec.finishing).toBe(false);
  });

  test('지우기는 그 줄에서 한 번 더 눌러야 한다. 열려 있던 녹음이면 패널도 닫힌다', async () => {
    const s = await setup([{ text: '남길 것' }, { text: '지울 것' }]);
    await s.rec.openPast(s.ids[1]);
    await settle();
    await s.open();
    expect(s.panel(), '목록이 그 자리를 쓴다').toBeNull();
    const deleted = () => s.backend.calls.filter((c) => c.name === 'rec_delete').map((c) => c.args);
    s.key('Delete');
    await settle();
    expect(document.activeElement?.textContent).toBe('정말 지우기');
    expect(deleted()).toEqual([]);
    // Esc는 물음만 거둔다.
    s.key('Escape');
    await settle();
    expect(s.card()).not.toBeNull();
    expect(document.activeElement).toBe(s.items()[0]);
    (s.target.querySelector('button.del') as HTMLButtonElement).click();
    await settle();
    s.button('정말 지우기')!.click();
    await settle();
    expect(deleted()).toEqual([{ recId: s.ids[1] }]);
    expect(s.items().map((b) => b.dataset.rec)).toEqual([s.ids[0]]);
    expect(document.activeElement).toBe(s.items()[0]);
    expect(s.rec.open).toBe(false);
    expect(s.said.at(-1)).toBe('녹음을 지웠습니다.');
  });

  test('받아 적는 중인 것은 지우지 못하고 까닭을 말한다', async () => {
    const s = await setup([{}]);
    await s.backend.recTranscribe(s.ids[0]);
    await s.open();
    s.key('Delete');
    await settle();
    s.button('정말 지우기')!.click();
    await settle();
    expect(s.items()).toHaveLength(1);
    expect(s.said.at(-1)).toBe('받아 적는 중인 녹음은 지울 수 없습니다. 끝난 뒤에 지워 주세요.');
  });

  test('글쇠: ↑↓로 옮기고, 조합 중이 아닌 Esc로 닫으면 초점을 종이로 돌린다', async () => {
    const s = await setup([{ text: '가' }, { text: '나' }]);
    await s.open();
    s.key('ArrowDown');
    expect(document.activeElement).toBe(s.items()[1]);
    s.key('ArrowDown');
    expect(document.activeElement).toBe(s.items()[1]);
    s.key('ArrowUp');
    expect(document.activeElement).toBe(s.items()[0]);
    s.key('Escape');
    await settle();
    expect(s.card()).toBeNull();
    expect(s.returned()).toBe(1);
  });

  test('녹음 중에는 볼 수 있지만 열 수 없고, 지금 녹음은 보이지 않는다. 끝나면 목록에 든다', async () => {
    const s = await setup([{ text: '지난 것' }]);
    await s.rec.start(s.mine);
    await settle();
    s.button('지난 녹음')!.click();
    await settle();
    expect(s.panel(), '녹음 중에는 패널도 남는다').not.toBeNull();
    expect(s.items().map((b) => [b.dataset.rec, b.getAttribute('aria-disabled')])).toEqual([[s.ids[0], 'true']]);
    expect(s.card()?.textContent).toContain('녹음 중에는 열 수 없습니다. 멈춘 뒤에 눌러 주세요.');
    s.items()[0].click();
    await settle();
    expect(s.backend.calls.some((c) => c.name === 'rec_open')).toBe(false);
    await s.rec.stop();
    await settle();
    expect(s.items()).toHaveLength(2);
    expect(s.items()[0].getAttribute('aria-disabled')).toBe('false');
  });

  test('비었으면 녹음을 권한다', async () => {
    const s = await setup();
    await s.open();
    expect(s.target.querySelector('[data-testid="rec-list-empty"]')?.textContent).toContain('마이크 단추를 누르면 바로 녹음');
    expect(document.activeElement).toBe(s.card());
  });

  test('옛 핵심부: 모든 녹음을 못 읽어도 이 문서의 것은 새것부터 보인다. 둘 다 못 읽으면 알린다', async () => {
    const s = await setup([{ text: '가' }, { text: '나' }]);
    s.backend.recOld = true;
    await s.open();
    expect(s.items().map((b) => b.dataset.rec)).toEqual([s.ids[1], s.ids[0]]);
    vi.spyOn(s.backend, 'recList').mockRejectedValue(new Error('x'));
    await s.recordings.load(s.mine);
    await settle();
    expect(s.card()?.textContent).toContain('지난 녹음을 읽지 못했습니다.');
  });
});
