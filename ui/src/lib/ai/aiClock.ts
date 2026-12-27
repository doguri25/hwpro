// 시험 전용: 읽거나 본 시간을 재는 시계(AiSession, AiPreview)를 손으로만 가게 한다. 실제 시계로 재면 붐비는 기계에서 쉬는 동안(`calm`)
// 읽을 만큼이 지나 버려, 막 뜬 카드에 친 글쇠를 보는 시험이 떨어진다.
import { beforeEach, vi } from 'vitest';
import { AiPreview } from './aiPreview.svelte';
import { AiSession, READ_MS } from './aiSession.svelte';

/** 시험마다 시계를 멈춰 둔다. 돌려주는 함수를 부르면 읽을 만큼 지난다(카드를 그린 뒤에 부른다). */
export function aiClock(): () => void {
  let now = 0;
  beforeEach(() => {
    now = 0;
    vi.spyOn(AiSession.prototype as unknown as { now(): number }, 'now').mockImplementation(() => now);
    vi.spyOn(AiPreview.prototype, 'clock').mockImplementation(() => now);
  });
  return () => void (now += READ_MS);
}
