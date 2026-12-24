import { afterEach, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { AiSession } from '../ai/aiSession.svelte';
import { FakeBackend } from '../backend.fake';
import type { TextPos } from '../protocol';
import FeatureLayer from './FeatureLayer.svelte';

let cleanup = () => {};
afterEach(() => {
  cleanup();
  document.body.innerHTML = '';
});

const at = (offset: number): TextPos => ({ section: 0, para: 0, offset, cell: [] });

test('제안 카드는 그 문서에서, 앞에 연 카드와 닫기·끝내기 물음이 없을 때만 뜬다', async () => {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', ['가나다']);
  const ai = new AiSession(backend, () => {});
  const editor = { revision: 0, composing: '', tryBatch: async () => ({ result: null, error: null }) };
  await ai.send('고쳐', { docId, range: () => ({ from: at(0), to: at(2) }), editor });
  const props = $state({ ai, activeDocId: docId, ahead: false });
  const layer: Record<string, any> = mount(FeatureLayer, { target: document.body, props });
  cleanup = () => void unmount(layer);
  /** 카드가 떠 있고 초점이 거기 있는가. */
  const shown = async () => {
    flushSync();
    for (let i = 0; i < 8; i++) await tick();
    await new Promise((r) => requestAnimationFrame(r));
    const card = document.querySelector('[data-testid="ai-card"]');
    expect(layer.isAiShown()).toBe(!!card);
    if (card) expect(document.activeElement?.className).toContain('ok');
    return !!card;
  };
  expect(await shown()).toBe(true);
  props.ahead = true;
  expect(await shown()).toBe(false);
  expect(layer.holdsAi()).toBe(true);
  props.ahead = false;
  expect(await shown()).toBe(true);
  props.activeDocId = 'b';
  expect(await shown()).toBe(false);
  expect(layer.holdsAi(), '다른 문서에 있을 뿐이다').toBe(false);
  props.activeDocId = docId;
  layer.openSettings();
  expect(await shown()).toBe(false);
  expect(layer.openRecordings(), '제안이 기다리면 녹음 목록에 내줄 자리가 없다').toBe(false);
  layer.closeSettings();
  expect(await shown()).toBe(true);
  expect(ai.shown).not.toBeNull();
});
