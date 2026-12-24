import { afterEach, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { AiSession } from '../ai/aiSession.svelte';
import { FakeBackend } from '../backend.fake';
import { CheckSession } from '../check/checkSession.svelte';
import { LinkSession } from '../link/linkSession.svelte';
import { MemoSession } from '../memo/memoSession.svelte';
import type { TextPos } from '../protocol';
import { Recordings } from '../rec/recordings.svelte';
import { RecSession } from '../rec/recSession.svelte';
import { SummarySession } from '../rec/summarySession.svelte';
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

/** 제안이 오면 물러나는 카드: 이름, 여는 길, 닫는 길. */
const YIELDS: [string, (s: Yielding) => unknown, (s: Yielding) => void][] = [
  ['check-card', (s) => s.check.open(s.docId), (s) => s.check.close()],
  ['memo-card', (s) => s.memo.open(s.docId), (s) => s.memo.close()],
  ['link-card', (s) => s.link.ask(s.docId, 0, 0, 0), (s) => s.link.close()],
  ['rec-list', (s) => s.layer.openRecordings(), () => find('[data-testid="rec-list"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))],
  ['summary-card', (s) => s.summary.request('r1'), (s) => s.summary.close()],
];
const find = (css: string) => document.querySelector<HTMLElement>(css);
type Yielding = Awaited<ReturnType<typeof yielding>>;

async function yielding() {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', ['2026.10.1 시행']);
  const memo1 = { author: '갑', text: '메모', quote: '시행', start: at(0), end: at(2), page: 0 };
  backend.docMemos = async () => ({ docId, revision: 0, total: 1, memos: [memo1] });
  const linkAt = { address: 'https://a.example', url: 'https://a.example/', host: 'a.example', odd: false };
  const say = () => {};
  const consent = { seen: () => false, markSeen() {} };
  const editor = { revision: 0, composing: '', tryBatch: async () => ({ result: null, error: null }), applyBatch: async () => null, dispatch() {} };
  const settle = async () => {};
  const ai = new AiSession(backend, say);
  const check = new CheckSession(backend, { say, editor: () => editor, settle, reveal() {} });
  const memo = new MemoSession(backend, { say, hint() {}, settle, reveal() {}, caretAt() {} });
  const link = new LinkSession({ docLinkAt: async () => linkAt }, async () => {}, say);
  const rec = new RecSession(backend, say, { pollMs: 1_000_000, consent });
  const summary = new SummarySession(backend, say, { consent });
  const recordings = new Recordings(backend, say);
  // 글을 치던 곳.
  const text = document.createElement('input');
  document.body.append(text);
  const props = $state({ ai, check, memo, link, rec, summary, recordings, activeDocId: docId, ahead: false, onfocusreturn: () => text.focus() });
  const layer: Record<string, any> = mount(FeatureLayer, { target: document.body, props });
  cleanup = () => (rec.dispose(), void unmount(layer));
  const calm = async () => {
    for (let i = 0; i < 12; i++) await tick();
    flushSync();
    await new Promise((r) => requestAnimationFrame(r));
    for (let i = 0; i < 4; i++) await tick();
  };
  const suggest = async () => {
    await ai.send('고쳐', { docId, range: () => ({ from: at(0), to: at(2) }), editor });
    await calm();
  };
  return { docId, ai, check, memo, link, summary, layer, props, text, calm, suggest };
}

test.each(YIELDS)('%s: 제안이 있는 동안 물러나고, 앞의 것이 열려도 다시 뜨지 않으며, 돌아올 때 초점을 가져가지 않는다', async (id, open, close) => {
  const s = await yielding();
  const up = () => [!!find(`[data-testid="${id}"]`), !!find('[data-testid="ai-card"]')];
  await open(s);
  await s.calm();
  expect(up()).toEqual([true, false]);
  expect(find(`[data-testid="${id}"]`)!.contains(document.activeElement), '연 카드는 초점을 받는다').toBe(true);
  // 이 카드에서 일하는 동안에는 제안이 기다린다. 두고 떠나면 뜨지만 떠난 곳에서 초점을 가져가지 않는다.
  await s.suggest();
  expect(up()).toEqual([true, false]);
  s.text.focus();
  await s.calm();
  expect([up(), document.activeElement]).toEqual([[false, true], s.text]);
  // 앞에 다른 것이 열리면 둘 다 없다.
  for (const [on, off] of [
    [() => (s.props.ahead = true), () => (s.props.ahead = false)],
    [() => s.layer.openSettings(), () => s.layer.closeSettings()],
  ]) {
    on();
    await s.calm();
    expect(up()).toEqual([false, false]);
    off();
    await s.calm();
    expect(up()).toEqual([false, true]);
  }
  // 제안을 거두면 돌아온다. 치던 곳의 초점은 그대로다.
  s.text.focus();
  s.ai.dismiss();
  await s.calm();
  expect([up(), document.activeElement]).toEqual([[true, false], s.text]);
  // 새로 열면 다시 초점을 받는다.
  close(s);
  await s.calm();
  expect(up()).toEqual([false, false]);
  await open(s);
  await s.calm();
  expect(find(`[data-testid="${id}"]`)?.contains(document.activeElement)).toBe(true);
});
