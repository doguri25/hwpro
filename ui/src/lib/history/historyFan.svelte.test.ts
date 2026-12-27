import { afterEach, describe, expect, it, vi } from 'vitest';
import { BackendError } from '../backend';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, TextPos } from '../protocol';
import { HistoryFan, type FanNotice } from './historyFan.svelte';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const ins = (para: number, offset: number, text: string): EditCmd => ({ kind: 'InsertText', at: pos(para, offset), text });

/** 받은 문서 하나를 열고 `saves`번 고쳐 저장한다(모습 수 = saves + 1). */
async function setup(saves: number, paras = ['가', '나'], page = 0) {
  const fake = new FakeBackend({ clock: () => 0 });
  const id = fake.addEditable('a.hwp', paras).docId;
  for (let i = 0; i < saves; i++) {
    fake.setHistoryClock(1000 * (i + 1));
    await fake.docEdit(id, [ins(0, 0, String(i % 10))]);
    await fake.docFlush(id);
  }
  const notices: FanNotice[] = [];
  let curPage = page;
  const fan = new HistoryFan(fake, id, { page: () => curPage, onNotice: (n) => notices.push(n) });
  return { fake, id, fan, notices, setPage: (p: number) => (curPage = p) };
}

const calls = (fake: FakeBackend, name: string) => fake.calls.filter((c) => c.name === name);
const thumbCalls = (fake: FakeBackend) =>
  calls(fake, 'history_page_svg').map((c) => (c.args as { version: number; page: number }));

/** 축소 그림 줄이 다 돌 때까지 기다린다(진짜 시계). */
async function idle(fan: HistoryFan) {
  for (let i = 0; i < 200 && fan.thumbsBusy; i++) await new Promise((r) => setTimeout(r, 0));
}

afterEach(() => vi.useRealTimers());

describe('HistoryFan', () => {
  it('펼치면 목록을 받고 가장 최근 모습에 초점', async () => {
    const { fake, fan } = await setup(2);
    expect(fan.open).toBe(false);
    await fan.openFan();
    expect(fan.open).toBe(true);
    expect(fan.loading).toBe(false);
    expect(fan.entries.map((e) => e.version)).toEqual([2, 1, 0]);
    expect(fan.focus).toBe(2);
    expect(fan.focusIndex).toBe(0);
    expect(fan.selected).toBeNull();
    expect(fan.diff).toBeNull();
    expect(fan.diffState).toBe('idle');
    expect(fan.empty).toBe(false);
    expect(calls(fake, 'history_list')).toHaveLength(1);
    await idle(fan);
    expect([...fan.thumbs.keys()].sort()).toEqual([0, 1, 2]);
    for (const v of fan.thumbs.values()) {
      expect(v).not.toBe('unreadable');
      expect(v).toContain('<svg');
    }
  });

  it('빈 목록이면 empty 상태', async () => {
    const { fake, fan } = await setup(0);
    await fan.openFan();
    expect(fan.open).toBe(true);
    expect(fan.entries).toEqual([]);
    expect(fan.empty).toBe(true);
    expect(fan.focus).toBeNull();
    await idle(fan);
    expect(calls(fake, 'history_page_svg')).toHaveLength(0);
    // 새 문서도 빈 목록이다.
    const n = await fake.docNew();
    const nf = new HistoryFan(fake, n.docId, { page: () => 0, onNotice: () => {} });
    await nf.openFan();
    expect(nf.empty).toBe(true);
  });

  it('축소 그림은 보이는 창 안의 것만, 가까운 것부터 하나씩', async () => {
    vi.useFakeTimers();
    const { fake, fan } = await setup(11); // 모습 12개: 11..0
    fan.visible = 5;
    fake.slowThumbs(100);
    await fan.openFan();
    // 동시에 하나: 첫 응답 전에는 요청이 하나뿐이다.
    expect(thumbCalls(fake)).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(50);
    expect(thumbCalls(fake)).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(100 * 10);
    expect(thumbCalls(fake).map((c) => c.version)).toEqual([11, 10, 9, 8, 7]);
    expect(fan.thumbs.size).toBe(5);
    // 초점을 끝으로 옮기면 창이 끝으로 가고, 끝에 가까운 것부터 묻는다.
    fan.move('End');
    expect(fan.focus).toBe(0);
    await vi.advanceTimersByTimeAsync(100 * 10);
    expect(thumbCalls(fake).map((c) => c.version).slice(5)).toEqual([0, 1, 2, 3, 4]);
    // 이미 받은 것은 다시 묻지 않는다.
    fan.move('Home');
    await vi.advanceTimersByTimeAsync(100 * 10);
    expect(thumbCalls(fake)).toHaveLength(10);
  });

  it('닫으면 축소 그림 줄이 멈추고 늦게 온 답은 버린다', async () => {
    vi.useFakeTimers();
    const { fake, fan } = await setup(4);
    fake.slowThumbs(100);
    await fan.openFan();
    await vi.advanceTimersByTimeAsync(150);
    const before = thumbCalls(fake).length;
    await fan.close();
    await vi.advanceTimersByTimeAsync(1000);
    expect(thumbCalls(fake).length).toBeLessThanOrEqual(before);
    expect(fan.thumbs.size).toBe(0);
    expect(fan.thumbsBusy).toBe(false);
  });

  it('지금 쪽이 그 모습 쪽 수보다 크면 마지막 쪽을 그린다', async () => {
    // 지금 문서 25문단(2쪽) — 모습은 모두 한 쪽(문단 3개)이 아니라, 받은 원본만 2쪽이 되게 만든다.
    const paras = Array.from({ length: 25 }, (_, i) => `문단${i}`);
    const { fake, fan } = await setup(1, paras, 1);
    // 지금 쪽 1: 두 모습 모두 2쪽이라 1쪽을 그대로 그린다.
    await fan.openFan();
    await idle(fan);
    expect(thumbCalls(fake).every((c) => c.page === 1)).toBe(true);
    await fan.close();
    // 지금 쪽 5: 넘친다 → 마지막 쪽(1)을 그린다.
    const s2 = await setup(1, paras, 5);
    await s2.fan.openFan();
    await idle(s2.fan);
    expect(s2.fan.thumbs.size).toBe(2);
    for (const v of s2.fan.thumbs.values()) expect(v).toContain('<svg');
    const last = new Map<number, number>();
    for (const c of thumbCalls(s2.fake)) last.set(c.version, c.page);
    expect([...last.values()]).toEqual([1, 1]);
    expect(s2.fan.thumbPage.get(0)).toBe(1);
  });

  it('고르면 견주기를 묻고, 다른 것을 고르면 앞 답은 버린다', async () => {
    vi.useFakeTimers();
    const { fake, fan } = await setup(2);
    await fan.openFan();
    fake.setLatency(100);
    const first = fan.select(0);
    expect(fan.selected).toBe(0);
    expect(fan.focus).toBe(0);
    expect(fan.diffState).toBe('busy');
    expect(fan.diff).toBeNull();
    await vi.advanceTimersByTimeAsync(50);
    fake.setLatency(10);
    const second = fan.select(1);
    expect(fan.selected).toBe(1);
    await vi.advanceTimersByTimeAsync(20);
    await second;
    expect(fan.diffState).toBe('idle');
    expect(fan.diff?.version).toBe(1);
    // 늦게 온 앞 답(0번)이 diff를 덮지 않는다.
    await vi.advanceTimersByTimeAsync(200);
    await first;
    expect(fan.diff?.version).toBe(1);
    expect(calls(fake, 'history_diff').map((c) => (c.args as { version: number }).version)).toEqual([0, 1]);
  });

  it('읽을 수 없는 모습을 고르면 unreadable', async () => {
    const { fake, id, fan } = await setup(2);
    fake.markUnreadable(id, 1);
    await fan.openFan();
    await idle(fan);
    expect(fan.thumbs.get(1)).toBe('unreadable');
    await fan.select(1);
    expect(fan.diffState).toBe('unreadable');
    expect(fan.diff).toBeNull();
    // 목록 뒤에 읽을 수 없게 된 모습도 백엔드 답으로 unreadable이 된다.
    fake.markUnreadable(id, 0);
    await fan.select(0);
    expect(fan.diffState).toBe('unreadable');
    // 읽을 수 있는 것을 고르면 다시 견준다.
    await fan.select(2);
    expect(fan.diffState).toBe('idle');
    expect(fan.diff?.version).toBe(2);
  });

  it('move는 화살표·Home·End로 초점을 옮기고 끝에서 멈춘다', async () => {
    const { fan } = await setup(3);
    await fan.openFan();
    expect(fan.focus).toBe(3);
    fan.move('ArrowLeft');
    expect(fan.focus).toBe(3);
    fan.move('ArrowRight');
    expect(fan.focus).toBe(2);
    fan.move('ArrowDown');
    expect(fan.focus).toBe(1);
    fan.move('ArrowUp');
    expect(fan.focus).toBe(2);
    fan.move('End');
    expect(fan.focus).toBe(0);
    fan.move('ArrowRight');
    expect(fan.focus).toBe(0);
    fan.move('Home');
    expect(fan.focus).toBe(3);
    // 옮기기만으로는 고르지 않는다.
    expect(fan.selected).toBeNull();
  });

  it('돌아가면 접히고 lastRestore가 생기고, undoRestore는 before로 간다', async () => {
    const { fake, id, fan, notices } = await setup(2);
    await fan.openFan();
    await fan.select(1);
    const r = await fan.restoreSelected();
    expect(r).not.toBeNull();
    expect(r!.before).toBe(2);
    expect(fan.open).toBe(false);
    expect(fan.selected).toBeNull();
    expect(fan.lastRestore).toEqual({ before: 2, atMs: 1000 });
    expect(calls(fake, 'history_close')).toHaveLength(1);
    expect(fake.textOf(id)).toEqual(['0가', '나']);
    expect(notices).toHaveLength(1);
    expect(notices[0]).toMatchObject({ kind: 'restored', undo: true });
    expect(notices[0].text).toMatch(/ 모습으로 돌아갔습니다\.$/);

    const u = await fan.undoRestore();
    expect(u).not.toBeNull();
    expect(calls(fake, 'history_restore').map((c) => (c.args as { version: number }).version)).toEqual([1, 2]);
    expect(fake.textOf(id)).toEqual(['10가', '나']);
    expect(fan.lastRestore).toBeNull();
    expect(notices[1]).toMatchObject({ kind: 'text' });
    // 되돌릴 것이 없으면 null이고 아무것도 부르지 않는다.
    expect(await fan.undoRestore()).toBeNull();
    expect(calls(fake, 'history_restore')).toHaveLength(2);
  });

  it('받은 그대로로 돌아가면 알림 이름이 받은 그대로', async () => {
    const { fan, notices } = await setup(1);
    await fan.openFan();
    fan.move('End');
    await fan.select(fan.focus!);
    await fan.restoreSelected();
    expect(notices[0].text).toBe('받은 그대로 모습으로 돌아갔습니다.');
  });

  it('고른 것이 없거나 지금과 같은 모습이면 돌아가지 않는다', async () => {
    const { fake, fan } = await setup(1);
    await fan.openFan();
    expect(await fan.restoreSelected()).toBeNull();
    await fan.select(1); // 맨 위 = current
    expect(fan.entries[0].current).toBe(true);
    expect(await fan.restoreSelected()).toBeNull();
    expect(calls(fake, 'history_restore')).toHaveLength(0);
    expect(fan.open).toBe(true);
  });

  it('돌아가기 실패는 던지고 부채는 열린 채', async () => {
    const { fake, id, fan } = await setup(2);
    await fan.openFan();
    await fan.select(1);
    fake.setSaveState(id, { state: 'needsLocation', reason: 'READ_ONLY' });
    await expect(fan.restoreSelected()).rejects.toMatchObject({ code: 'RESTORE_BLOCKED' });
    expect(fan.open).toBe(true);
    expect(fan.selected).toBe(1);
    expect(fan.lastRestore).toBeNull();
  });

  it('편집이 생기면 lastRestore가 사라진다', async () => {
    const { fan } = await setup(2);
    await fan.openFan();
    await fan.select(1);
    await fan.restoreSelected();
    expect(fan.lastRestore).not.toBeNull();
    fan.edited();
    expect(fan.lastRestore).toBeNull();
    expect(await fan.undoRestore()).toBeNull();
  });

  it('닫으면 history_close를 한 번 부른다', async () => {
    const { fake, fan } = await setup(2);
    await fan.openFan();
    await fan.select(1);
    await idle(fan);
    await fan.close();
    expect(calls(fake, 'history_close')).toHaveLength(1);
    expect(fan.open).toBe(false);
    expect(fan.entries).toEqual([]);
    expect(fan.selected).toBeNull();
    expect(fan.focus).toBeNull();
    expect(fan.diff).toBeNull();
    expect(fan.diffState).toBe('idle');
    expect(fan.thumbs.size).toBe(0);
    // 이미 닫혔으면 부르지 않는다.
    await fan.close();
    expect(calls(fake, 'history_close')).toHaveLength(1);
  });

  it('펼치는 사이에 닫으면 늦게 온 목록은 버린다', async () => {
    vi.useFakeTimers();
    const { fake, fan } = await setup(2);
    fake.setLatency(100);
    const p = fan.openFan();
    expect(fan.loading).toBe(true);
    await fan.close();
    await vi.advanceTimersByTimeAsync(200);
    await p;
    expect(fan.open).toBe(false);
    expect(fan.entries).toEqual([]);
  });

  it('목록을 못 받으면 접고 알린다', async () => {
    const { fake, fan, notices } = await setup(1);
    await fake.docClose(fan.docId);
    await fan.openFan();
    expect(fan.open).toBe(false);
    expect(notices).toHaveLength(1);
    expect(notices[0].kind).toBe('text');
  });

  it.each([1, 2])('축소 그림이 NOT_READY면 그 자리에서 한 번만 더 묻는다(%i번 실패)', async (fails) => {
    const { fake, fan } = await setup(0 + 1);
    const real = fake.historyPageSvg.bind(fake);
    const asked: number[] = [];
    let left = fails;
    fake.historyPageSvg = async (id, v, page) => {
      asked.push(v);
      if (v === 1 && left-- > 0) throw new BackendError({ code: 'NOT_READY', message: '아직' });
      return real(id, v, page);
    };
    await fan.openFan();
    await idle(fan);
    expect(asked.filter((v) => v === 1)).toHaveLength(2);
    expect(asked[1]).toBe(1);
    expect(fan.thumbs.has(1)).toBe(fails === 1);
    expect(fan.thumbs.has(0)).toBe(true);
  });
});
