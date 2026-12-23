import { expect, test } from 'vitest';
import { Jobs } from './jobs';

test('화면을 맞추는 일은 하는 중이지만 사용자가 시킨 일은 아니다', async () => {
  const j = new Jobs();
  let endView!: () => void;
  let endWork!: () => void;
  void j.track(new Promise<void>((r) => (endView = r)), true);
  expect([j.quiet, j.owes]).toEqual([false, false]);
  void j.track(new Promise<void>((r) => (endWork = r)));
  expect([j.quiet, j.owes]).toEqual([false, true]);
  endWork();
  await Promise.resolve();
  expect([j.quiet, j.owes]).toEqual([false, false]);
  endView();
  await j.idle();
  expect([j.quiet, j.owes]).toEqual([true, false]);
});
