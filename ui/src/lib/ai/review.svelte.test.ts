// 맞춤법과 문장 검토: 보낼 글은 늘 카드로 먼저 보이고, 제안은 하나씩 받아들이거나 넘긴다. 긴 문서는 나눠 보고 이어 본다.
import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { AiReady, EditCmd, TextPos } from '../protocol';
import AiCard from './AiCard.svelte';
import { AiPreview } from './aiPreview.svelte';
import { AiSession, READ_MS, type AiEditor } from './aiSession.svelte';
import { AI_TEXT } from './aiText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

const ROUGH = ['안내문', '몇일 뒤에 다시 오면 되요.', '2026. 12. 1.', '와 주시기 바램니다.'];

function setup(paras = ROUGH) {
  let clock = 0;
  const backend = new FakeBackend();
  const docId = backend.addEditable('a.hwp', paras).docId;
  const said: string[] = [];
  const editor = {
    revision: 0,
    composing: '',
    owes: false,
    async tryBatch(cmds: EditCmd[]) {
      const result = await backend.docEdit(docId, cmds);
      editor.revision = result.revision;
      return { result, error: null };
    },
  } satisfies AiEditor;
  const ai = new AiSession(backend, (t) => void said.push(t), { now: () => clock });
  const held: AiReady[] = [];
  /** 짜서 보이고(`hold`), 보인 것을 그대로 보낸다. */
  const review = async (more = '', range: { from?: TextPos; to?: TextPos } = {}) => {
    const t = { docId, editor, review: true, range: () => ({ purpose: 'review' as const, ...range }) };
    const first = await ai.send(more, { ...t, may: () => 'hold', hold: (r) => void held.push(r) });
    if (first !== 'held') return first;
    return ai.send(more, { ...t, made: held.at(-1)!, may: () => 'go' });
  };
  const look = () => {
    ai.drawn();
    clock += READ_MS;
  };
  const text = async (para: number) => backend.docText(docId, at(para, 0), at(para, [...paras[para]].length));
  return { backend, docId, said, editor, ai, held, review, look, text, clock: () => clock, pass: (ms: number) => void (clock += ms) };
}

describe('맞춤법과 문장 검토', () => {
  test('글자가 있는 문단을 모두 보이고, 보인 그대로 보낸다', async () => {
    const s = setup();
    expect(await s.review('이름은 두세요.')).toBe('shown');
    expect(s.held[0].parts.map((p) => p.text)).toEqual([ROUGH[0], ROUGH[1], ROUGH[3]]);
    expect(s.held[0].request).toBe('맞춤법, 띄어쓰기, 어색한 문장을 찾아 고쳐 주세요. 이름은 두세요.');
    expect(s.backend.aiSent.map((r) => r.prepId)).toEqual([s.held[0].prepId]);
    expect(s.said).toContain(AI_TEXT.reviewing);
    expect(s.ai.shown?.resp.changes.map((c) => [c.find, c.replace])).toEqual([['몇일', '며칠'], ['되요', '돼요'], ['바램니다', '바랍니다']]);
  });

  test('띠를 다 보았어도 곧장 보내지 않고 늘 카드로 묻는다', async () => {
    const s = setup();
    await s.review();
    const p = new AiPreview(s.backend);
    expect(p.may(s.docId, s.held[0], null, false)).toBe('hold');
    expect(p.asks(s.held[0])).toBeNull();
    p.open(s.docId, '', s.held[0]);
    expect([p.card?.why, p.painted]).toEqual([null, null]);
  });

  test('받아들인 것만 넣고 넘긴 것은 그대로 둔다', async () => {
    const s = setup();
    await s.review();
    s.look();
    expect(await s.ai.accept()).toBe('next');
    s.look();
    s.ai.skip(); // '되요'는 넘긴다: 다음 곳으로 간다.
    expect(s.ai.at).toBe(2);
    s.look();
    expect(await s.ai.accept()).toBe('applied');
    expect([await s.text(1), await s.text(3)]).toEqual(['며칠 뒤에 다시 오면 되요.', '와 주시기 바랍니다.']);
    expect(s.said.at(-1)).toBe(AI_TEXT.reviewed(2, 3));
  });

  test("'여기까지 반영'은 본 곳만 넣는다", async () => {
    const s = setup();
    await s.review();
    s.look();
    expect(await s.ai.accept()).toBe('next');
    s.look();
    expect(await s.ai.accept(true, true)).toBe('applied');
    expect([await s.text(1), await s.text(3)]).toEqual(['며칠 뒤에 다시 오면 돼요.', '와 주시기 바램니다.']);
    // 모두 넘기고 부르면 넣을 것이 없다고 말하고 카드를 둔다.
    const b = setup();
    await b.review();
    b.look();
    b.ai.toggle();
    b.look();
    expect(await b.ai.accept(true, true)).toBe('none');
    expect([b.said.at(-1), b.ai.shown === null]).toEqual([AI_TEXT.reviewEmpty, false]);
  });

  test('긴 문서는 남은 곳을 알리고 거기서부터 이어 본다', async () => {
    const s = setup();
    s.backend.reviewMost = 2;
    await s.review('쉽게');
    expect(s.held[0].rest).toEqual({ count: 1, at: at(3, 0) });
    expect(s.ai.reviewRest[s.docId]).toEqual({ count: 1, at: at(3, 0), more: '쉽게' });
    s.ai.dismiss();
    expect(s.said.at(-1)).toBe(AI_TEXT.reviewLeft(1));
    await s.review('쉽게', { from: s.ai.reviewRest[s.docId].at });
    expect(s.held[1].parts.map((p) => p.text)).toEqual([ROUGH[3]]);
    expect(s.ai.reviewRest[s.docId]).toBeUndefined();
    s.ai.dismiss();
    expect(s.said.at(-1)).toBe(''); // 카드가 뜰 때 기다림 알림을 지운 것뿐이다.
  });

  test('나눠 보던 사이 고른 글만 따로 검토해도 이어서 볼 곳이 그대로 남고, 남은 곳을 다시 말하지 않는다', async () => {
    const s = setup();
    s.backend.reviewMost = 2;
    await s.review('쉽게');
    s.ai.dismiss();
    const rest = { count: 1, at: at(3, 0), more: '쉽게' };
    const len = [...ROUGH[1]].length;
    expect(await s.review('', { from: at(1, 0), to: at(1, len) })).toBe('shown');
    expect(s.ai.reviewRest[s.docId]).toEqual(rest);
    s.ai.dismiss();
    expect(s.said.at(-1)).toBe('');
    expect(await s.review('', { from: at(0, 0), to: at(0, 1) })).toBe('nothing');
    expect([s.said.at(-1), s.ai.reviewRest[s.docId]]).toEqual([AI_TEXT.reviewNothing, rest]);
    s.ai.forget(s.docId);
    expect(s.ai.reviewRest[s.docId]).toBeUndefined();
  });

  test('고칠 곳이 없거나 볼 글이 없으면 그렇게 말한다', async () => {
    const s = setup(['감사합니다.']);
    expect(await s.review()).toBe('nothing');
    expect(s.said.at(-1)).toBe(AI_TEXT.reviewNothing);
    const b = setup(['2026. 12. 1.']);
    expect(await b.review()).toBe('missed');
    expect(b.said.at(-1)).toBe('맞춤법을 볼 글이 없습니다.');
  });

  test('카드의 단추와 Delete: 받아들이기, 넘기기, 여기까지 반영', async () => {
    const s = setup();
    await s.review();
    const [target, bar] = [document.createElement('div'), document.createElement('input')];
    document.body.append(bar, target);
    bar.focus();
    const comp: { hear(e: KeyboardEvent): boolean } = mount(AiCard, {
      target,
      props: { session: s.ai, cause: 'came', attext: () => document.activeElement === bar, onpaper: () => {}, onaccept: (p?: boolean) => void s.ai.accept(p) },
    });
    cleanup.push(() => void unmount(comp));
    const settle = async () => {
      for (let i = 0; i < 6; i++) await tick();
      flushSync();
      await new Promise((r) => requestAnimationFrame(r));
      await new Promise((r) => setTimeout(r));
      s.pass(READ_MS);
    };
    await settle();
    const buttons = () => [...target.querySelectorAll('button')].map((b) => b.querySelector('span')!.textContent);
    expect(buttons()).toEqual(['받아들이기', '넘기기', '여기까지 반영', '취소']);
    expect(target.textContent).toContain('맞춤법·문장 검토 1 / 3');
    expect(target.textContent).toContain("맞춤법: '며칠'이 맞습니다.");
    expect(comp.hear(new KeyboardEvent('keydown', { key: 'Delete' }))).toBe(true);
    await settle();
    expect(target.textContent).toContain('맞춤법·문장 검토 2 / 3');
    comp.hear(new KeyboardEvent('keydown', { key: 'Enter' }));
    await settle();
    expect(buttons()).toEqual(['2곳 반영', '넘기기', '취소']);
    comp.hear(new KeyboardEvent('keydown', { key: 'Enter' }));
    await settle();
    expect(await s.text(1)).toBe('몇일 뒤에 다시 오면 돼요.');
  });
});
