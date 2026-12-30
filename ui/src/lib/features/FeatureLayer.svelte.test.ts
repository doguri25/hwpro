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
import { REC_TEXT } from '../rec/recText';
import { SummarySession } from '../rec/summarySession.svelte';
import { Recent } from '../recent/recent.svelte';
import { runFeature, type FeatureCtx, type FeatureLayerApi } from './barCommands';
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
  const editor = { revision: 0, composing: '', owes: false, tryBatch: async () => ({ result: null, error: null }) };
  await ai.send('고쳐', { docId, range: () => ({ from: at(0), to: at(3) }), editor });
  const paper = document.createElement('textarea');
  document.body.append(paper);
  const props = $state({ ai, activeDocId: docId, ahead: false, onpaper: () => paper.focus(), attext: () => document.activeElement === paper });
  const layer: Record<string, any> = mount(FeatureLayer, { target: document.body, props });
  cleanup = () => void unmount(layer);
  /** 카드가 떠 있고 글쇠를 듣는가. */
  const shown = async () => {
    flushSync();
    for (let i = 0; i < 8; i++) await tick();
    await new Promise((r) => requestAnimationFrame(r));
    const card = document.querySelector<HTMLElement>('[data-testid="ai-card"]');
    expect(layer.isAiShown()).toBe(!!card);
    if (card) expect([card.dataset.listening, document.activeElement]).toEqual(['', paper]);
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
  const memo1 = { author: '갑', text: '메모', quote: '시행', start: at(0), end: at(2), page: 0, number: 1 };
  backend.docMemos = async () => ({ docId, revision: 0, total: 1, memos: [memo1] });
  const linkAt = { address: 'https://a.example', url: 'https://a.example/', host: 'a.example', odd: false };
  const said: string[] = [];
  const say = (text: string) => void said.push(text);
  const consent = { seen: () => false, markSeen() {} };
  const editor = { revision: 0, composing: '', owes: false, tryBatch: async () => ({ result: null, error: null }), applyBatch: async () => null, dispatch() {} };
  const settle = async () => {};
  const ai = new AiSession(backend, say);
  const check = new CheckSession(backend, { say, editor: () => editor, settle, reveal() {} });
  const memo = new MemoSession(backend, { say, hint() {}, settle, reveal() {}, caretAt() {}, add: async () => 'added', change: async () => 'changed', undo() {}, target: async () => null, viewing: () => true, missed: () => {} });
  const link = new LinkSession({ docLinkAt: async () => linkAt }, async () => {}, say, () => layer.hasRoom() && (layer.makeRoom('link'), true));
  const rec = new RecSession(backend, say, { pollMs: 1_000_000, consent });
  const summary = new SummarySession(backend, say, { consent });
  const recordings = new Recordings(backend, say);
  const recent = new Recent(backend, say);
  // 글을 치던 곳.
  const text = document.createElement('input');
  document.body.append(text);
  const props = $state({ ai, check, memo, link, rec, summary, recordings, recent, activeDocId: docId, ahead: false, say, attext: () => document.activeElement === text, onpaper: () => text.focus(), onfocusreturn: () => text.focus() });
  const layer: Record<string, any> = mount(FeatureLayer, { target: document.body, props });
  cleanup = () => (rec.dispose(), void unmount(layer));
  const calm = async () => {
    for (let i = 0; i < 12; i++) await tick();
    flushSync();
    await new Promise((r) => requestAnimationFrame(r));
    for (let i = 0; i < 4; i++) await tick();
  };
  const suggest = async () => {
    await ai.send('고쳐', { docId, range: () => ({ from: at(0), to: at(12) }), editor });
    await calm();
    said.length = 0;
  };
  const run = (kind: 'check' | 'memo' | 'summary' | 'recordings') =>
    runFeature({ kind, arg: '' }, {
      tab: { docId, name: 'a.hwp', status: { state: 'ready' } } as unknown as FeatureCtx['tab'],
      backend, layer: layer as unknown as FeatureLayerApi, inApp: false, isMac: false, say, missed: (_, m) => say(m), unmoved: () => true, focusDoc() {}, check, memo, summary, view: undefined,
      rec: { state: 'done', info: { recId: 'r1', hasTranscript: true }, finishing: false } as unknown as FeatureCtx['rec'],
    });
  return { backend, docId, ai, check, memo, link, summary, layer, props, text, calm, suggest, run, said };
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

/** 새로 불러 뜨는 카드: 이름과 부르는 길. */
const CALLS: [string, (s: Yielding) => unknown][] = [
  ['check-card', (s) => s.run('check')],
  ['memo-card', (s) => s.run('memo')],
  ['summary-card', (s) => s.run('summary')],
  ['rec-list', (s) => s.run('recordings')],
  ['link-card', (s) => s.link.ask(s.docId, 0, 0, 0)],
];
/** 앞서 떠 있던 것: 이름과 여는 길. */
const AHEAD: [string, (s: Yielding) => unknown][] = [
  ['recent-card', (s) => s.layer.openRecent()],
  ['settings-island', (s) => s.layer.openSettings()],
  ['pdf-card', (s) => s.layer.openPdf({ backend: s.backend, docId: s.docId, name: 'a.hwp', inApp: false, say() {} })],
  ['print-card', (s) => s.layer.openPrint({ backend: s.backend, docId: s.docId, name: 'a.hwp', inApp: false, say() {} }, [])],
  ...CALLS,
];

test.each(CALLS)('%s: 새로 부른 카드가 이긴다. 앞에 떠 있던 것은 닫히고 초점은 새 카드가 받는다', async (id, call) => {
  for (const [old, open] of AHEAD) {
    if (old === id) continue;
    const s = await yielding();
    await open(s);
    await s.calm();
    expect(!!find(`[data-testid="${old}"]`), old).toBe(true);
    s.text.focus();
    await call(s);
    await s.calm();
    expect([!!find(`[data-testid="${old}"]`), !!find(`[data-testid="${id}"]`)?.contains(document.activeElement)], old).toEqual([false, true]);
    expect(s.said).toEqual([]);
    cleanup();
    document.body.innerHTML = '';
  }
  cleanup = () => {};
});

test('찾은 것이 없으면 앞에 떠 있던 것을 그대로 둔다', async () => {
  const s = await yielding();
  s.backend.docMemos = async () => ({ docId: s.docId, revision: 0, total: 0, memos: [] });
  s.backend.docCheck = async () => ({ ...(await new FakeBackend().docCheck(s.docId).catch(() => null)), docId: s.docId, revision: 0, findings: [] }) as never;
  s.layer.openRecent();
  for (const kind of ['memo', 'check'] as const) {
    await s.run(kind);
    await s.calm();
    expect(!!find('[data-testid="recent-card"]'), kind).toBe(true);
  }
});

test.each(CALLS)('%s: 이 문서의 제안이 자리를 쓰고 있으면 까닭을 말하고 아무것도 하지 않는다', async (id, call) => {
  const s = await yielding();
  await s.suggest();
  s.text.focus();
  const before = s.backend.calls.length;
  // 앞의 것 때문에 기다리는 제안도 자리를 쓴다.
  for (const hold of [false, true]) {
    s.props.ahead = hold;
    await s.calm();
    const r = await call(s);
    await s.calm();
    expect([r ?? false, find(`[data-testid="${id}"]`), document.activeElement]).toEqual([false, null, s.text]);
    expect(s.said.splice(0)).toEqual([REC_TEXT.listBlocked]);
  }
  expect(s.backend.calls.slice(before).filter((c) => /memo|check|summar/i.test(c.name))).toEqual([]);
  // 제안을 치운 뒤에 까닭 없이 뜨지 않는다.
  s.props.ahead = false;
  s.ai.dismiss();
  await s.calm();
  expect([find(`[data-testid="${id}"]`), s.link.shown, s.check.shown, s.memo.shown, s.summary.open]).toEqual([null, null, null, null, false]);
  await call(s);
  await s.calm();
  expect(find(`[data-testid="${id}"]`)).not.toBeNull();
});

test.each(YIELDS)('%s: 설정이나 최근 문서를 닫고 돌아올 때도 초점을 가져가지 않는다', async (id, open) => {
  const s = await yielding();
  await open(s);
  await s.calm();
  for (const [on, off] of [
    [() => s.layer.openSettings(), () => s.layer.closeSettings()],
    [() => s.layer.openPdf({ backend: s.backend, docId: s.docId, name: 'a.hwp', inApp: false, say() {} }), () => s.layer.closeExport()],
  ]) {
    on();
    await s.calm();
    expect(find(`[data-testid="${id}"]`)).toBeNull();
    off();
    await s.calm();
    expect([!!find(`[data-testid="${id}"]`), document.activeElement]).toEqual([true, s.text]);
  }
});

test('제안이 사라지면 갈 곳을 잃은 초점만 종이로 돌린다', async () => {
  const s = await yielding();
  const other = document.createElement('button');
  document.body.append(other);
  for (const [at, want] of [['단추', s.text], ['다른 단추', other]] as const) {
    await s.suggest();
    s.layer.enterAi();
    expect(find('[data-testid="ai-card"]')!.contains(document.activeElement)).toBe(true);
    if (at === '다른 단추') other.focus();
    s.ai.docChanged(s.docId, 99);
    await s.calm();
    expect([find('[data-testid="ai-card"]'), document.activeElement], at).toEqual([null, want]);
  }
});
