// 끝내기 마무리(bitgeul://exit-settle → exit_settled): 앱(Tauri) 길을 흉내 내 본다.
import { beforeEach, describe, expect, test, vi } from 'vitest';

const h = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: unknown) => Promise<unknown>>(async () => undefined),
  handlers: new Map<string, (ev: { payload: unknown }) => void>(),
}));

vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, cb: (ev: { payload: unknown }) => void) => {
    h.handlers.set(name, cb);
    return () => h.handlers.delete(name);
  },
}));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({}) }));

import { answerExitSettle, cancelExit, confirmExit, EXIT_SETTLE, EXIT_WAITING, onExitSettle, onExitWaiting } from './native';

beforeEach(() => {
  h.invoke.mockClear();
  h.handlers.clear();
});

describe('끝내기 마무리', () => {
  test('보이는 보기의 settle과 내려간 세션을 차례로 기다린 뒤 exit_settled를 한 번 부른다', async () => {
    const log: string[] = [];
    let release!: () => void;
    const settle = vi.fn(async () => {
      log.push('settle');
      await new Promise<void>((r) => (release = r));
      log.push('settled');
    });
    const drained = vi.fn(async () => void log.push('drained'));
    const off = onExitSettle(() => [settle, drained]);
    await vi.waitFor(() => expect(h.handlers.has(EXIT_SETTLE)).toBe(true));
    h.handlers.get(EXIT_SETTLE)!({ payload: { token: 7 } });
    await vi.waitFor(() => expect(settle).toHaveBeenCalledTimes(1));
    expect(h.invoke).not.toHaveBeenCalled();
    release();
    await vi.waitFor(() => expect(h.invoke).toHaveBeenCalledTimes(1));
    expect(h.invoke).toHaveBeenCalledWith('exit_settled', { token: 7 });
    expect(log).toEqual(['settle', 'settled', 'drained']);
    off();
    expect(h.handlers.has(EXIT_SETTLE)).toBe(false);
  });

  test('settle이 던져도 내려간 세션을 기다리고 exit_settled를 부른다', async () => {
    const drained = vi.fn(async () => {});
    const reply = vi.fn(async () => {});
    await answerExitSettle(
      3,
      [
        async () => {
          throw new Error('멈춤');
        },
        drained,
      ],
      reply,
    );
    expect(drained).toHaveBeenCalledTimes(1);
    expect(reply).toHaveBeenCalledTimes(1);
    expect(reply).toHaveBeenCalledWith(3);
  });

  test('답 보내기가 실패해도 던지지 않는다', async () => {
    await expect(answerExitSettle(1, [], async () => Promise.reject(new Error('창 없음')))).resolves.toBeUndefined();
  });

  test('기다리는 동안 남은 일을 물으면 그때 남은 문서를 바로 답한다', async () => {
    let left = ['d1', 'd2'];
    const off = onExitWaiting(() => left);
    await vi.waitFor(() => expect(h.handlers.has(EXIT_WAITING)).toBe(true));
    h.handlers.get(EXIT_WAITING)!({ payload: { token: 4 } });
    expect(h.invoke).toHaveBeenLastCalledWith('exit_busy', { token: 4, docs: ['d1', 'd2'] });
    left = [];
    h.handlers.get(EXIT_WAITING)!({ payload: { token: 4 } });
    expect(h.invoke).toHaveBeenLastCalledWith('exit_busy', { token: 4, docs: [] });
    off();
    expect(h.handlers.has(EXIT_WAITING)).toBe(false);
  });

  test('저장하지 않고 끝내기는 버릴 문서를, 기다리지 않고 끝내기는 빈 목록을 보낸다', async () => {
    await confirmExit(['d2']);
    expect(h.invoke).toHaveBeenLastCalledWith('exit_confirmed', { discard: ['d2'] });
    await confirmExit([]);
    expect(h.invoke).toHaveBeenLastCalledWith('exit_confirmed', { discard: [] });
  });

  test('그만두기는 exit_cancelled를 부른다', async () => {
    await cancelExit();
    expect(h.invoke).toHaveBeenCalledWith('exit_cancelled');
  });
});
