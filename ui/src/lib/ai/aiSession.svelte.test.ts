import { describe, expect, test, vi } from 'vitest';
import { BackendError, type AiChange, type AiEdit, type AiSuggestion } from '../backend';
import { FakeBackend } from '../backend.fake';
import { forgotText } from '../find/findText';
import { AI_PROMPT_MAX_CHARS, type AiMiss, type AiReady, type EditCmd, type EditResult, type SelRect, type TextPos } from '../protocol';
import { AiSession, pickedOnly, READ_MS, type AiBackend, type AiEditor } from './aiSession.svelte';
import { AI_TEXT, AI_ERROR_TEXT } from './aiText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

const edit = (start: TextPos, expect: string, text: string): AiEdit => ({ start, end: { ...start, offset: start.offset + [...expect].length }, text, expect });
const change = (start: TextPos, find: string, replace: string, edits: AiEdit[]): AiChange => ({ start, end: { ...start, offset: start.offset + [...find].length }, find, replace, reason: '', edits });

/** 편집 세션 대신: 묶음을 `docEdit` 한 번으로 보내고 수정 번호를 따라간다. */
class Editor implements AiEditor {
  revision = 0;
  composing = '';
  owes = false;
  sent: EditCmd[][] = [];
  constructor(
    private backend: FakeBackend,
    private docId: string,
  ) {}
  async tryBatch(cmds: EditCmd[]): Promise<{ result: EditResult | null; error: BackendError | null }> {
    this.sent.push(cmds);
    try {
      const result = await this.backend.docEdit(this.docId, cmds);
      this.revision = result.revision;
      return { result, error: null };
    } catch (error) {
      return { result: null, error: error as BackendError };
    }
  }
}

/** 시험의 시계. */
let clock = 0;
const now = () => clock;
/** 카드가 지금 곳을 그리고 사람이 읽었다. */
function look(ai: AiSession): void {
  ai.drawn();
  clock += READ_MS;
}

function setup(paragraphs = ['가나다라마', '바사아']) {
  const backend = new FakeBackend();
  const doc = backend.addEditable('a.hwp', paragraphs);
  const said: string[] = [];
  const ai = new AiSession(backend, (t) => void said.push(t), { now });
  const editor = new Editor(backend, doc.docId);
  const names = () => backend.calls.map((c) => c.name);
  return { backend, docId: doc.docId, said, ai, editor, names };
}

describe('AiSession', () => {
  test('ai_session_accept_sends_one_edit', async () => {
    const s = setup();
    const o = await s.ai.send('더 공손하게', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor });
    expect(o).toBe('shown');
    expect(s.ai.shown?.resp.changes).toHaveLength(1);
    expect(s.ai.shown?.marks).toHaveLength(1);
    expect(s.said).toContain(AI_TEXT.asking);
    // 보낸 것은 문서 번호·범위뿐: 문서 글은 화면이 모아 보내지 않는다. 뒤 문단이 붙어 있어 빼고 다시 짰다.
    const ask = { docId: s.docId, from: at(0, 0), to: at(0, 5) };
    expect(s.backend.calls.filter((c) => c.name === 'ai_prepare').map((c) => c.args)).toEqual([ask, { ...ask, bare: true }]);
    expect(s.backend.calls.find((c) => c.name === 'ai_suggest')?.args).toEqual({ docId: s.docId, prepId: 'prep-2' });
    const before = s.names().filter((n) => n === 'doc_edit').length;
    look(s.ai);
    expect(await s.ai.accept()).toBe('applied');
    expect(s.names().filter((n) => n === 'doc_edit').length - before).toBe(1);
    // 바뀐 글자만: 뒤에 붙인 글은 끝 글자를 닻으로 넣는다.
    expect(s.editor.sent).toEqual([[{ kind: 'ReplaceRange', start: at(0, 4), end: at(0, 5), text: '마 (고침)', expect: '마' }]]);
    expect(await s.backend.docText(s.docId, at(0, 0), at(0, 10))).toBe('가나다라마 (고침)');
    expect(s.ai.shown).toBeNull();
    // 되돌리기 한 번에 모두 돌아온다.
    await s.backend.docUndo(s.docId);
    expect(await s.backend.docText(s.docId, at(0, 0), at(0, 5))).toBe('가나다라마');
  });

  test('여러 곳이면 문서 뒤쪽부터 넣는다(앞 자리가 밀리지 않게)', async () => {
    const s = setup();
    const resp: AiSuggestion = {
      id: 'ai-1',
      note: '',
      dropped: 0,
      more: 0,
      changes: [
        // 한 제안이 두 곳을 고칠 수 있다. 가운데 "나"는 보내지 않는다.
        change(at(0, 0), '가나다', '가가나다다', [edit(at(0, 0), '가', '가가'), edit(at(0, 2), '다', '다다')]),
        change(at(1, 0), '바', '바바', [edit(at(1, 0), '바', '바바')]),
      ],
    };
    const backend: AiBackend = {
      aiPrepare: (d, p, at) => s.backend.aiPrepare(d, p, at),
      aiSuggest: async () => resp,
      aiCancel: async () => {},
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const said: string[] = [];
    const ai = new AiSession(backend, (t) => void said.push(t), { now });
    expect(await ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(1, 3) }), editor: s.editor })).toBe('shown');
    look(ai);
    ai.next();
    look(ai);
    expect(await ai.accept()).toBe('applied');
    expect(s.editor.sent).toHaveLength(1);
    expect(s.editor.sent[0].map((c) => (c.kind === 'ReplaceRange' ? c.expect : ''))).toEqual(['바', '다', '가']);
    // 말하는 수는 명령 수가 아니라 제안 수다.
    expect(said.at(-1)).toBe(AI_TEXT.applied(2, 2));
    expect(await s.backend.docText(s.docId, at(0, 0), at(1, 4))).toBe('가가나다다라마\n바바사아');
  });

  test('esc_leaves_doc_unchanged', async () => {
    const s = setup();
    await s.ai.send('더 공손하게', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor });
    expect(s.ai.shown).not.toBeNull();
    s.ai.dismiss();
    expect(s.ai.shown).toBeNull();
    expect(await s.ai.accept()).toBe('none');
    expect(s.names()).not.toContain('doc_edit');
    expect(await s.backend.docText(s.docId, at(0, 0), at(0, 5))).toBe('가나다라마');
  });

  test('stale_revision_drops_suggestion', async () => {
    const s = setup();
    // 요청 중 문서가 바뀌었다(편집 세션의 수정 번호가 올라감): 제안을 띄우지 않는다.
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const backend: AiBackend = {
      aiPrepare: (d, p, at) => s.backend.aiPrepare(d, p, at),
      aiSuggest: async (d, id) => {
        await held;
        return s.backend.aiSuggest(d, id);
      },
      aiCancel: async () => {},
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const said: string[] = [];
    const ai = new AiSession(backend, (t) => void said.push(t), { now });
    const p = ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor });
    await vi.waitFor(() => expect(said).toEqual([AI_TEXT.asking]));
    await s.editor.tryBatch([{ kind: 'InsertText', at: at(1, 0), text: '새' }]);
    release();
    expect(await p).toBe('stale');
    expect(ai.shown).toBeNull();
    expect(said.at(-1)).toBe(AI_TEXT.stale);

    // 핵심부가 먼저 알아챈 경우(AI_STALE)도 같은 문구.
    s.backend.aiRejects.push('AI_STALE');
    expect(await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor })).toBe('stale');
    expect(s.said.at(-1)).toBe(AI_TEXT.stale);

    // 카드를 띄운 뒤 문서가 바뀌면 Enter는 보내지 않고 버린다.
    expect(await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor })).toBe('shown');
    await s.editor.tryBatch([{ kind: 'InsertText', at: at(1, 0), text: '또' }]);
    const edits = s.names().filter((n) => n === 'doc_edit').length;
    look(s.ai);
    expect(await s.ai.accept()).toBe('stale');
    expect(s.names().filter((n) => n === 'doc_edit').length).toBe(edits);
  });

  test('고르지 않은 것은 부르는 쪽이 된다고 할 때만 나간다. 아니면 보일 것으로 넘긴다', async () => {
    const s = setup();
    const held: AiReady[] = [];
    const t = { docId: s.docId, range: () => ({ from: at(0, 0) }), editor: s.editor, hold: (r: AiReady) => void held.push(r) };
    // 정해 주지 않으면 보내지 않는다.
    expect(await s.ai.send('나다를 바꿔 줘', t)).toBe('held');
    expect(await s.ai.send('나다를 바꿔 줘', { ...t, may: () => 'hold' })).toBe('held');
    expect(s.names()).not.toContain('ai_suggest');
    expect(held.map((r) => [r.kind, r.parts.map((p) => p.text)])).toEqual([['word', ['가나다라마']], ['word', ['가나다라마']]]);
    expect([s.said.at(-1), s.ai.asking]).toEqual(['', false]);
    // 넘겨받은 것을 그대로 보낸다. 다시 짜지 않는다.
    const prepared = () => s.names().filter((n) => n === 'ai_prepare').length;
    const before = prepared();
    const asked: AiReady[] = [];
    const left: string[] = [];
    const may = (r: AiReady) => (asked.push(r), 'go' as const);
    expect(await s.ai.send('나다를 바꿔 줘', { ...t, made: held[1], may, leaving: () => left.push(s.ai.sentDoc ?? '') })).toBe('shown');
    expect([prepared(), asked, s.backend.aiSent]).toEqual([before, [held[1]], [held[1]]]);
    expect(left).toEqual([s.docId]);
  });

  test('고른 글에 앱이 덧붙인 문단은 부르는 쪽이 보였다고 할 때만 나간다. 아니면 그 문단을 빼고 다시 짜서 보낸다', async () => {
    const s = setup(['앞', '가나다', '뒤']);
    const t = { docId: s.docId, range: () => ({ from: at(1, 0), to: at(1, 3) }), editor: s.editor };
    const texts = () => s.backend.aiSent.map((r) => r.parts.map((p) => p.text));
    expect(await s.ai.send('고쳐', { ...t, may: () => 'go' })).toBe('shown');
    expect(texts()).toEqual([['앞', '가나다', '뒤']]);
    s.ai.dismiss();
    expect(await s.ai.send('고쳐', { ...t, may: pickedOnly })).toBe('shown');
    s.ai.dismiss();
    expect(await s.ai.send('고쳐', t), '정해 주지 않아도 그렇다').toBe('shown');
    expect(texts().slice(1)).toEqual([['가나다'], ['가나다']]);
    s.ai.dismiss();
    // 고른 글에 종이에서 잘 보이지 않는 글이 들었으면 보낸 뒤가 아니라 보내기 전에 보인다. 덧붙인 문단에만 들었으면 빼면 그만이다.
    const held: AiReady[] = [];
    const white = (text: string) => void (s.backend.onPrepared = (r) => (r.state === 'ready' ? { ...r, parts: r.parts.map((p) => ({ ...p, faint: p.text === text })) } : r));
    white('가나다');
    expect(await s.ai.send('고쳐', { ...t, hold: (r) => void held.push(r) })).toBe('held');
    expect(held[0].parts).toHaveLength(3);
    white('앞');
    expect(await s.ai.send('고쳐', { ...t, hold: (r) => void held.push(r) })).toBe('shown');
    expect([texts().slice(3), held.length]).toEqual([[['가나다']], 1]);
  });

  test('통째로 고른 글에 숨은 글자가 들었으면 보내기 전에 보인다. 덧붙인 문단에만 들었으면 빼고 보낸다', async () => {
    const texts = ['앞\u200b', '가나다', '라\u{e0053}마', '바\u200b사', '\u00ad아'];
    const s = setup(texts);
    const held: AiReady[] = [];
    const send = (para: number) => s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(para, 0), to: at(para, [...texts[para]].length) }), editor: s.editor, hold: (r) => void held.push(r) });
    for (const para of [2, 3, 4]) expect([para, await send(para)]).toEqual([para, 'held']);
    expect(held.map((r) => r.parts.find((x) => x.role === 'target')!.text)).toEqual(texts.slice(2));
    expect(s.backend.aiSent).toEqual([]);
    expect(await send(1)).toBe('shown');
    expect(s.backend.aiSent.map((r) => r.parts.map((p) => p.text))).toEqual([['가나다']]);
  });

  test('문단의 일부만 골랐으면 고르지 않은 나머지도 나가는 글이다. 보였다고 할 때만 보내고, 아니면 보일 것으로 넘긴다', async () => {
    const s = setup(['앞', '가나다라 ', '바사아', '뒤']);
    const held: AiReady[] = [];
    const send = (from: TextPos, to: TextPos, may?: () => 'go') => s.ai.send('고쳐', { docId: s.docId, range: () => ({ from, to }), editor: s.editor, may, hold: (r) => void held.push(r) });
    for (const [from, to] of [[at(1, 1), at(1, 3)], [at(1, 0), at(1, 2)], [at(1, 2), at(2, 3)], [at(1, 0), at(2, 1)]]) {
      expect(await send(from, to)).toBe('held');
      // 앞뒤 문단을 붙이는 것은 여느 고른 글과 같다.
      expect(held.at(-1)!.parts.map((x) => x.text)[0]).toBe('앞');
    }
    expect(s.backend.aiSent).toEqual([]);
    expect(await send(at(1, 1), at(1, 3), () => 'go')).toBe('shown');
    s.ai.dismiss();
    // 통째로 고른 것은 한 번에 나간다. 끝의 빈칸만 빠진 것도 통째로 고른 것이다.
    for (const to of [at(1, 5), at(1, 4), at(2, 3), at(2, 0)]) {
      expect(await send(at(1, 0), to)).toBe('shown');
      s.ai.dismiss();
    }
    expect([held.length, s.backend.aiSent.slice(1).map((r) => r.parts.map((x) => x.text))]).toEqual([4, [['가나다라 '], ['가나다라 '], ['가나다라 ', '바사아'], ['가나다라 ']]]);
  });

  test('앞뒤 문단을 빼고 다시 짜는 동안 고른 곳이 바뀌면 보내지 않고 그만둔다. 문서가 바뀌면 처음부터 다시 짠다', async () => {
    const s = setup(['앞', '가나다', '뒤']);
    let range = { from: at(1, 0), to: at(1, 3) };
    let during: (() => unknown) | null = () => void (range = { from: at(2, 0), to: at(2, 1) });
    const prepare = s.backend.aiPrepare.bind(s.backend);
    s.backend.aiPrepare = async (...a) => {
      const p = await prepare(...a);
      if (a[2].bare && during) await during();
      during = a[2].bare ? null : during;
      return p;
    };
    const t = { docId: s.docId, range: () => range, editor: s.editor };
    expect(await s.ai.send('고쳐', t)).toBe('stale');
    expect([s.backend.aiSent, s.said.at(-1), s.ai.asking]).toEqual([[], AI_TEXT.movedAsk, false]);
    // 다시 짜는 동안 앞 문단이 늘었다: 늘어난 글도 고른 글이 아니다.
    range = { from: at(1, 0), to: at(1, 3) };
    during = () => s.editor.tryBatch([{ kind: 'InsertText', at: at(0, 1), text: '라' }]);
    expect(await s.ai.send('고쳐', t)).toBe('shown');
    expect(s.backend.aiSent.map((r) => r.parts.map((p) => p.text))).toEqual([['가나다']]);
    expect(s.backend.calls.filter((c) => c.name === 'ai_prepare').slice(2).map((c) => (c.args as { bare?: boolean }).bare ?? false)).toEqual([false, true, false, true]);
    s.ai.dismiss();
    // 고른 문단이 늘어 고른 글이 그 일부가 됐으면 늘어난 글을 보인다.
    during = () => s.editor.tryBatch([{ kind: 'InsertText', at: at(1, 3), text: '라' }]);
    expect(await s.ai.send('고쳐', t)).toBe('held');
    expect(s.backend.aiSent).toHaveLength(1);
  });

  test('들고 있던 것을 짠 뒤에 문서가 바뀌었으면 새로 짠 것을 다시 묻는다', async () => {
    const s = setup();
    const held: AiReady[] = [];
    const t = { docId: s.docId, range: () => ({ from: at(0, 0) }), editor: s.editor, hold: (r: AiReady) => void held.push(r) };
    await s.ai.send('나다를 바꿔 줘', t);
    await s.editor.tryBatch([{ kind: 'InsertText', at: at(0, 0), text: '새 ' }]);
    expect(await s.ai.send('나다를 바꿔 줘', { ...t, made: held[0], may: (r) => (r === held[0] ? 'go' : 'hold') })).toBe('held');
    expect(held[1].parts.map((p) => p.text)).toEqual(['새 가나다라마']);
    expect(s.names()).not.toContain('ai_suggest');
  });

  test('추리지 못하면 보내지 않고 까닭과 할 일을 알린다', async () => {
    const s = setup();
    const t = { docId: s.docId, range: () => ({ from: at(0, 0) }), editor: s.editor, may: () => 'go' as const };
    const miss = async (m: Omit<AiMiss, 'state'>) => {
      s.backend.onPrepared = () => ({ state: 'miss', ...m });
      expect(await s.ai.send('고쳐', t)).toBe('missed');
      return s.said.at(-1);
    };
    expect(await miss({ why: 'none', word: '제출 기한' })).toBe("'제출 기한'을 문서에서 찾지 못했습니다. 고칠 곳을 선택하고 다시 적어 주세요.");
    expect(await miss({ why: 'none', word: '장소' })).toContain("'장소'를 문서에서");
    expect(await miss({ why: 'zoneOnly', word: '날짜' })).toBe("'날짜'가 머리말, 각주, 글상자에만 있습니다. 그곳은 AI로 고칠 수 없습니다.");
    expect(await miss({ why: 'many', word: '기한', count: 37 })).toBe("'기한'이 37곳 있습니다. 고칠 곳을 고르거나, 모두 고치려면 '모두'를 넣어 다시 적어 주세요.");
    expect(await miss({ why: 'tooMany', count: 1234 })).toBe('1,234문단은 한 번에 보내기에 너무 많습니다. 고칠 곳을 선택하고 다시 적어 주세요.');
    expect(await miss({ why: 'noTarget' })).toBe('어디를 고칠지 알 수 없습니다. 고칠 곳을 선택하고 다시 적어 주세요.');
    expect(await miss({ why: 'locked', word: '제출 기한' })).toBe("'제출 기한'이 있는 곳은 원본 서식을 지키려고 잠겨 있어 고칠 수 없습니다.");
    expect(await miss({ why: 'locked' })).toContain('커서가 있는 문단은');
    expect(await miss({ why: 'masked' })).toBe('가린 개인정보의 일부만 AI로 고칠 수는 없습니다. 그 값을 모두 고르거나 직접 고쳐 주세요.');
    expect(await miss({ why: 'blank', word: '바다 연락처' })).toBe("'바다 연락처' 칸이 비어 있습니다. 빈 칸에는 직접 적어 주세요.");
    expect(await miss({ why: 'blank' })).toBe('고른 칸이 비어 있습니다. 빈 칸에는 직접 적어 주세요.');
    expect(s.names()).not.toContain('ai_suggest');
  });

  test('키가 없으면 설정 안내 한 줄, 요청 중 Esc는 그만두기', async () => {
    const s = setup();
    s.backend.aiRejects.push('AI_NO_KEY');
    expect(await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor })).toBe('failed');
    expect(s.said.at(-1)).toBe(AI_ERROR_TEXT.AI_NO_KEY);
    expect(s.said.at(-1)).toBe('/설정에서 API 키를 넣으면 AI가 도와줍니다.');

    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    let cancelled = 0;
    const backend: AiBackend = {
      aiPrepare: (d, p, at) => s.backend.aiPrepare(d, p, at),
      aiSuggest: async (d, id) => {
        await held;
        return s.backend.aiSuggest(d, id);
      },
      aiCancel: async () => void cancelled++,
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const said: string[] = [];
    const ai = new AiSession(backend, (t) => void said.push(t), { now });
    const p = ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor });
    await Promise.resolve();
    expect(ai.asking).toBe(true);
    expect(ai.cancel('다른 문서'), '다른 문서의 Esc는 이 요청을 끊지 않는다').toBe(false);
    expect(ai.cancel(s.docId)).toBe(true);
    expect(ai.asking).toBe(false);
    release();
    expect(await p).toBe('cancelled');
    expect(ai.shown).toBeNull();
    expect(cancelled).toBe(1);
    expect(said.at(-1)).toBe(AI_TEXT.cancelled);
    expect(ai.cancel(s.docId)).toBe(false);
  });

  test('밀린 고침을 기다리는 동안 그만두면 문서 글을 보내지 않는다', async () => {
    const s = setup();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const range = () => ({ from: at(0, 0), to: at(0, 5) });
    const p = s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor, settle: () => held });
    expect(s.ai.cancel(s.docId)).toBe(true);
    // 그만둔 뒤 다시 시킨 것은 나간다.
    const again = s.ai.send('다시', { docId: s.docId, range, editor: s.editor });
    release();
    expect(await p).toBe('cancelled');
    expect(await again).toBe('shown');
    expect(s.names().filter((n) => n === 'ai_suggest')).toHaveLength(1);
    expect(s.said).not.toContain(AI_TEXT.stale);
  });

  test('짜는 사이에 문서가 바뀌면 보내지 않고 조용히 다시 짜서 보낸다. 자꾸 바뀌면 그만둔다', async () => {
    const s = setup();
    const range = () => ({ from: at(0, 0), to: at(0, 5) });
    let edits = 1;
    const prepare = s.backend.aiPrepare.bind(s.backend);
    s.backend.aiPrepare = async (...a) => {
      const p = await prepare(...a);
      if (edits-- > 0) await s.editor.tryBatch([{ kind: 'InsertText', at: at(1, 0), text: '새' }]);
      return p;
    };
    expect(await s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor })).toBe('shown');
    const sent = () => s.backend.calls.filter((c) => c.name === 'ai_suggest').map((c) => (c.args as { prepId: string }).prepId);
    expect([sent(), s.said.filter((t) => t !== '')]).toEqual([['prep-3'], [AI_TEXT.asking]]);
    s.ai.dismiss();
    edits = 9;
    expect(await s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor })).toBe('stale');
    expect([sent().length, s.said.at(-1), s.ai.asking]).toEqual([1, AI_TEXT.staleAsk, false]);
  });

  test('답을 기다리는 문서가 바뀌면 곧바로 거두고 알린다. 늦게 온 답은 아무것도 하지 않는다', async () => {
    const s = setup();
    let answer!: () => void;
    const held = new Promise<void>((r) => (answer = r));
    const suggest = s.backend.aiSuggest.bind(s.backend);
    s.backend.aiSuggest = async (...a) => (await held, suggest(...a));
    const range = () => ({ from: at(0, 0), to: at(0, 5) });
    let flushed!: () => void;
    const settle = () => new Promise<void>((r) => (flushed = r));
    const p = s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor, settle, may: () => 'go' });
    // 보내기 전에 닿는 고침은 밀려 있던 입력이다.
    s.backend.onPrepared = (p) => (p.state === 'ready' ? { ...p, revision: s.editor.revision } : p);
    s.editor.revision = 3;
    s.ai.docChanged(s.docId, 3);
    expect(s.ai.askingDoc).toBe(s.docId);
    flushed();
    await vi.waitFor(() => expect(s.said).toEqual([AI_TEXT.asking]));
    // 그 고침의 소식이 늦게 한 번 더 오거나 다른 문서가 바뀌어도 그대로다.
    s.ai.docChanged(s.docId, 3);
    s.ai.docChanged('다른 문서', 9);
    expect(s.ai.askingDoc).toBe(s.docId);
    s.ai.docChanged(s.docId, 4);
    expect([s.ai.asking, s.said.at(-1)]).toEqual([false, AI_TEXT.staleAsk]);
    expect(s.names().filter((n) => n === 'ai_cancel')).toHaveLength(1);
    // 새 부탁은 막히지 않는다. 앞의 답이 와도 카드나 알림을 만들지 않는다.
    s.editor.revision = 4;
    const again = s.ai.send('다시', { docId: s.docId, range, editor: s.editor });
    answer();
    expect([await p, await again]).toEqual(['cancelled', 'shown']);
    expect(s.said).not.toContain(AI_TEXT.busy);
    expect(s.said).not.toContain(AI_TEXT.stale);
  });

  test('보이지 못한 제안이 있으면 반영한 뒤에 할 일을 알린다', async () => {
    const s = setup();
    const suggest = s.backend.aiSuggest.bind(s.backend);
    s.backend.aiSuggest = async (...a) => ({ ...(await suggest(...a)), more: 30 });
    await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor });
    look(s.ai);
    expect(await s.ai.accept()).toBe('applied');
    expect(s.said.at(-1)).toBe(`${AI_TEXT.applied(1, 1)} ${AI_TEXT.moreLeft(30)}`);
  });

  test('오류 코드마다 사용자 말 한 줄', () => {
    for (const c of ['AI_NO_KEY', 'AI_KEY_INVALID', 'AI_OFFLINE', 'AI_TIMEOUT', 'AI_REFUSED', 'AI_NOT_FOUND', 'AI_LIMIT', 'AI_TOO_LONG', 'PART_LOCKED'] as const) {
      expect(AI_ERROR_TEXT[c], c).toMatch(/[가-힣]/);
    }
    expect(new BackendError({ code: 'AI_OFFLINE', message: 'x' }).code).toBe('AI_OFFLINE');
  });

  test('부탁 글이 너무 길면 보내지 않고 알린다. 막대의 글은 비우지 않는다', async () => {
    const s = setup();
    let emptied = 0;
    const ask = (n: number) => s.ai.send(` ${'😀'.repeat(n)} `, { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor, arrived: () => void emptied++ });
    expect(await ask(AI_PROMPT_MAX_CHARS + 1)).toBe('long');
    expect(s.said).toEqual([AI_TEXT.promptLong]);
    expect([s.names().includes('ai_suggest'), emptied, s.ai.asking]).toEqual([false, 0, false]);
    expect(await ask(AI_PROMPT_MAX_CHARS)).toBe('shown');
  });

  test('반영하며 되돌리기 기록이 사라졌으면 함께 알린다: 문서마다 한 번', async () => {
    const s = setup();
    const tryBatch = s.editor.tryBatch.bind(s.editor);
    s.editor.tryBatch = async (cmds) => {
      const r = await tryBatch(cmds);
      return r.result ? { ...r, result: { ...r.result, forgot: 1 } } : r;
    };
    const apply = async () => {
      await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(1, 0), to: at(1, [...s.backend.textOf(s.docId)[1]].length) }), editor: s.editor });
      look(s.ai);
      expect(await s.ai.accept()).toBe('applied');
      return s.said.at(-1);
    };
    expect(await apply()).toBe(`${AI_TEXT.applied(1, 1)} ${forgotText(1)}`);
    expect(await apply()).toBe(AI_TEXT.applied(1, 1));
    s.ai.forget(s.docId);
    expect(await apply()).toContain(forgotText(1));
  });

  // ---- 한 곳씩 보고 빼기 ----

  /** 세 문단에 한 곳씩인 제안을 띄운다. */
  async function three(dropped = 0) {
    const s = setup(['가 하나', '나 하나', '다 하나']);
    const range = () => ({ from: at(0, 0), to: at(2, 4) });
    const revealed: SelRect[][] = [];
    const settled: number[] = [];
    const backend: AiBackend = {
      aiPrepare: (d, p, at) => s.backend.aiPrepare(d, p, at),
      aiSuggest: async (d, id) => ({ ...(await s.backend.aiSuggest(d, id)), dropped }),
      aiCancel: async () => {},
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const ai = new AiSession(backend, (t) => void s.said.push(t), { reveal: (r) => void revealed.push(r), now });
    const settle = async () => void settled.push(settled.length);
    expect(await ai.send('고쳐', { docId: s.docId, range, editor: s.editor, settle })).toBe('shown');
    look(ai);
    /** 옆으로 옮겨 가 읽는다. */
    const next = (dir: 1 | -1 = 1) => {
      ai.next(dir);
      look(ai);
    };
    const text = async () => s.backend.textOf(s.docId).join('\n');
    return { ...s, ai, next, revealed, settled, text };
  }

  test('보지 않은 곳은 반영되지 않는다: 다 볼 때까지 Enter는 아직 보지 않은 곳으로 간다', async () => {
    const s = await three();
    expect([s.ai.at, s.ai.left, s.ai.unseen]).toEqual([0, 3, 1]);
    expect(await s.ai.accept()).toBe('next');
    expect(s.ai.at).toBe(1);
    look(s.ai);
    expect(s.names()).not.toContain('doc_edit');
    // ← 로 돌아가 세 번째를 봤으면 남은 것이 없다.
    s.next(-1);
    s.next(-1);
    expect([s.ai.at, s.ai.unseen]).toEqual([2, -1]);
    expect(await s.ai.accept()).toBe('applied');
    expect(await s.text()).toBe('가 하나 (고침)\n나 하나 (고침)\n다 하나 (고침)');
    expect(s.said.at(-1)).toBe(AI_TEXT.applied(3, 3));
  });

  test('뺀 곳은 넣지 않고, 다시 넣을 수 있다. 옮길 때마다 그 자리를 보인다', async () => {
    const s = await three();
    expect(s.revealed).toHaveLength(1);
    s.next();
    s.ai.toggle();
    expect([s.ai.left, s.ai.out.has(1)]).toEqual([2, true]);
    s.ai.toggle();
    expect([s.ai.left, s.ai.out.has(1)]).toEqual([3, false]);
    s.ai.toggle();
    // 종이 위 표시를 누르면 그곳이 카드에 보이고 빠진다. 본 것이 된다.
    s.ai.toggle(2);
    look(s.ai);
    expect([s.ai.at, s.ai.left, s.ai.unseen]).toEqual([2, 1, -1]);
    expect(s.revealed).toHaveLength(3);
    expect(await s.ai.accept()).toBe('applied');
    expect(await s.text()).toBe('가 하나 (고침)\n나 하나\n다 하나');
    expect(s.said.at(-1)).toBe('AI 제안 3곳 가운데 1곳을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.');
  });

  test('뺀 곳은 보지 않았어도 묻지 않는다', async () => {
    const s = await three();
    s.next();
    s.ai.toggle(2);
    look(s.ai);
    s.next();
    expect([s.ai.at, s.ai.unseen]).toEqual([0, -1]);
    expect(await s.ai.accept()).toBe('applied');
    expect(await s.text()).toBe('가 하나 (고침)\n나 하나 (고침)\n다 하나');
  });

  test('모두 빼면 보내지 않고 카드를 둔다', async () => {
    const s = await three();
    for (const i of [0, 1, 2]) s.ai.toggle(i);
    look(s.ai);
    expect(await s.ai.accept()).toBe('none');
    expect(s.said.at(-1)).toBe(AI_TEXT.empty);
    expect(s.ai.shown).not.toBeNull();
    expect(s.names()).not.toContain('doc_edit');
  });

  test('거절되면 문서는 그대로고 제안과 뺀 곳이 남아 다시 할 수 있다', async () => {
    const s = await three();
    s.ai.toggle(1);
    look(s.ai);
    s.next();
    const ok = s.editor.tryBatch.bind(s.editor);
    s.editor.tryBatch = async () => ({ result: null, error: new BackendError({ code: 'PART_LOCKED', message: 'x' }) });
    expect(await s.ai.accept()).toBe('rejected');
    expect(s.said.at(-1)).toBe(AI_TEXT.rejected);
    expect([s.ai.shown?.resp.changes.length, s.ai.left]).toEqual([3, 2]);
    expect(await s.text()).toBe('가 하나\n나 하나\n다 하나');
    s.editor.tryBatch = ok;
    expect(await s.ai.accept()).toBe('applied');
    // 다른 문서에 갔다 온 직후라 편집 세션이 아직 뜨지 않았다: 보낸 것이 없으니 제안을 남긴다.
    const u = await three();
    u.next();
    u.next();
    u.editor.tryBatch = async () => ({ result: null, error: null });
    expect(await u.ai.accept()).toBe('rejected');
    expect(u.ai.shown).not.toBeNull();
    // 거절된 데다 문서가 달라졌으면 자리를 믿을 수 없다.
    const t = await three();
    t.next();
    t.next();
    t.editor.tryBatch = async () => {
      t.editor.revision++;
      return { result: null, error: new BackendError({ code: 'EDIT_FAILED', message: 'x' }) };
    };
    expect(await t.ai.accept()).toBe('stale');
    expect(t.ai.shown).toBeNull();
  });

  test('밀린 글이 없으면 곧바로 줄에 넣고, 있으면 먼저 보내고 견준다. 반영하는 동안 또 누른 Enter는 버린다', async () => {
    for (const owes of [false, true]) {
      const s = await three();
      s.next();
      s.next();
      s.editor.owes = owes;
      const before = s.settled.length;
      const twice = [s.ai.accept(), s.ai.accept()];
      expect(s.ai.applying).toBe(true);
      // 이어 친 글이 제안보다 앞에 서지 않는다.
      expect(s.editor.sent).toHaveLength(owes ? 0 : 1);
      expect(await Promise.all(twice)).toEqual(['applied', 'none']);
      expect(s.settled.length).toBe(before + (owes ? 1 : 0));
      expect([s.editor.sent.length, s.ai.applying]).toEqual([1, false]);
    }
    // 카드를 띄운 뒤 친 글이 아직 가는 중이었다: 반영하지 않고 친 글은 남는다.
    const t = setup();
    let typed = false;
    const settle = async () => {
      if (typed) await t.editor.tryBatch([{ kind: 'InsertText', at: at(0, 0), text: '가' }]);
    };
    await t.ai.send('고쳐', { docId: t.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: t.editor, settle });
    typed = t.editor.owes = true;
    look(t.ai);
    expect(await t.ai.accept()).toBe('stale');
    expect(t.backend.textOf(t.docId)[0]).toBe('가가나다라마');
  });

  test('문서가 바뀌면 낡은 카드와 표시를 거둔다. 제가 한 고침에는 거두지 않는다', async () => {
    const s = await three();
    s.ai.docChanged('다른 문서', 9);
    s.ai.docChanged(s.docId, s.ai.shown!.revision);
    expect(s.ai.shown).not.toBeNull();
    s.ai.docChanged(s.docId, 9);
    expect(s.ai.shown).toBeNull();
    expect(s.said.at(-1)).toBe(AI_TEXT.stale);
  });

  // ---- 언제 본 것인가 ----

  test('막 그린 곳에는 Enter가 듣지 않는다: 두 번 빠르게 눌러도 읽지 못한 제안은 넣지 않는다', async () => {
    const s = setup(['가 하나', '나 하나']);
    const range = () => ({ from: at(0, 0), to: at(1, 4) });
    await s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor });
    // 아직 그리지 않았다(다른 카드 뒤에서 기다린다): 아무리 지나도 본 것이 아니다.
    clock += 60_000;
    expect(await s.ai.accept()).toBe('none');
    s.ai.drawn();
    clock += READ_MS - 1;
    expect(await s.ai.accept()).toBe('none');
    clock += 1;
    expect(await s.ai.accept()).toBe('next');
    // 이어 온 누름은 둘째를 그리기 전에도, 그린 바로 뒤에도 버린다.
    expect(await s.ai.accept()).toBe('none');
    s.ai.drawn();
    expect(await s.ai.accept()).toBe('none');
    expect(s.names()).not.toContain('doc_edit');
    clock += READ_MS;
    expect(await s.ai.accept()).toBe('applied');
  });

  test('카드가 물러났다 다시 뜨면 읽는 시간을 다시 잰다', async () => {
    const s = await three();
    s.next();
    s.next();
    s.ai.undrawn();
    clock += 60_000;
    expect(await s.ai.accept()).toBe('none');
    s.ai.drawn();
    expect(await s.ai.accept()).toBe('none');
    clock += READ_MS;
    expect(await s.ai.accept()).toBe('applied');
  });

  test('창이 뒤에 있는 동안은 읽은 것으로 치지 않고, 앞에 온 때부터 잰다', async () => {
    const s = setup(['가 하나', '나 하나']);
    await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(1, 4) }), editor: s.editor });
    // 다른 창을 보는 사이에 떴다. 돌아와 곧바로 친 Enter는 듣지 않고, 곧바로 넘긴 곳은 본 것이 아니다.
    s.ai.drawn();
    clock += 60_000;
    s.ai.front(true);
    clock += READ_MS - 1;
    expect(await s.ai.accept()).toBe('none');
    s.ai.next();
    look(s.ai);
    expect([await s.ai.accept(), s.ai.at]).toEqual(['next', 0]);
    // 읽고 나서 다른 창을 보고 온 곳은 본 것이다.
    look(s.ai);
    s.ai.front(false);
    clock += 60_000;
    s.ai.front(true);
    s.ai.next();
    look(s.ai);
    expect([s.ai.unseen, await s.ai.accept()]).toEqual([-1, 'applied']);
  });

  test('돌아오며 누른 단추는 보고 누른 것이다: 뒤에 있는 동안 읽은 것도 친다. 막 그린 곳이면 듣지 않는다', async () => {
    const s = setup(['가 하나', '나 하나']);
    await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(1, 4) }), editor: s.editor });
    s.ai.drawn();
    clock += READ_MS;
    s.ai.front(true);
    expect(await s.ai.accept(true)).toBe('next');
    s.ai.drawn();
    expect(await s.ai.accept(true)).toBe('none');
    clock += READ_MS;
    expect(await s.ai.accept(true)).toBe('applied');
  });

  test('돌아오며 누른 것이 멈춘 화면 탓에 늦게 왔다: 글쇠는 앞의 것을 보고 친 것이고, 단추는 보고 누른 것이다', async () => {
    const s = setup(['가 하나', '나 하나']);
    await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(1, 4) }), editor: s.editor });
    s.ai.drawn();
    clock += READ_MS;
    s.ai.front(true);
    const pressed = clock;
    clock += 800;
    s.ai.pressedAt(pressed);
    expect(await s.ai.accept()).toBe('none');
    expect(await s.ai.accept(true)).toBe('next');
  });

  test('늘 묵은 때를 싣는 입력기에서도 다시 친 Enter는 듣는다', async () => {
    const s = setup(['가 하나', '나 하나']);
    await s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(1, 4) }), editor: s.editor });
    const enter = () => (s.ai.pressedAt(clock - 2000), s.ai.accept());
    for (const done of ['next', 'applied']) {
      s.ai.drawn();
      clock += 1000;
      expect(await enter()).toBe('none');
      clock += READ_MS;
      expect(await enter()).toBe(done);
    }
  });

  // ---- 문서에 묶인 부탁과 제안 ----

  test('답을 기다리거나 제안을 두고 또 부탁하면 보내지 않고 어느 문서의 일인지 알린다', async () => {
    const s = setup();
    const said: [string, string][] = [];
    let where: 'away' | 'behind' | null = 'away';
    const ai = new AiSession(s.backend, (t, _, docId) => void said.push([docId, t]), { waits: () => where, now });
    const range = () => ({ from: at(0, 0), to: at(0, 5) });
    const ask = (docId: string) => ai.send('고쳐', { docId, range, editor: s.editor });
    const p = ask(s.docId);
    expect([ai.askingDoc, ai.asking, ai.sentDoc]).toEqual([s.docId, true, null]);
    // 짜는 동안에 또 부탁한 것은 조용히 버린다.
    expect(await ask(s.docId)).toBe('busy');
    expect(said).toEqual([]);
    for (let i = 0; i < 50 && ai.sentDoc === null; i++) await Promise.resolve();
    expect(ai.sentDoc).toBe(s.docId);
    expect(await ask('b')).toBe('busy');
    expect(said.at(-1)).toEqual([s.docId, AI_TEXT.busy]);
    ai.remind();
    expect(said.at(-1)).toEqual([s.docId, AI_TEXT.asking]);
    expect(await p).toBe('shown');
    expect(said.at(-1)).toEqual([s.docId, AI_TEXT.away]);
    ai.remind();
    expect(said.at(-1)?.[1]).toBe(AI_TEXT.away);
    const { shown } = ai;
    for (const docId of ['b', s.docId]) {
      expect(await ask(docId)).toBe('pending');
      expect(said.at(-1)).toEqual([s.docId, AI_TEXT.pending]);
    }
    expect(ai.shown).toBe(shown);
    expect(s.names().filter((n) => n === 'ai_suggest')).toHaveLength(1);
    // 닫은 뒤에는 나간다. 곧바로 뜨면 알리지 않고, 앞에 다른 카드가 있으면 알린다.
    ai.forget('b');
    expect(ai.shown).toBe(shown);
    ai.forget(s.docId);
    expect(ai.shown).toBeNull();
    where = 'behind';
    expect(await ask(s.docId)).toBe('shown');
    expect(said.at(-1)?.[1]).toBe(AI_TEXT.behind);
    ai.dismiss();
    where = null;
    expect(await ask(s.docId)).toBe('shown');
    expect(said.at(-1)?.[1]).toBe('');
  });

  test('부탁한 문서를 닫으면 요청도 그만둔다', async () => {
    const s = setup();
    const p = s.ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 5) }), editor: s.editor });
    s.ai.forget('b');
    expect(s.ai.asking).toBe(true);
    s.ai.forget(s.docId);
    expect(s.ai.asking).toBe(false);
    expect(await p).toBe('cancelled');
    expect(s.ai.shown).toBeNull();
  });

  test('고른 곳은 밀린 글쇠가 닿은 뒤에 읽는다', async () => {
    const s = setup();
    let end = 1;
    const settle = async () => void (end = 5);
    const range = () => ({ from: at(0, 0), to: at(0, end) });
    expect(await s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor, settle })).toBe('shown');
    expect(s.ai.shown?.resp.changes[0].find).toBe('가나다라마');
  });

  test('제안이 뜨기 직전에 부른 쪽이 막대를 비운다', async () => {
    const s = setup();
    const range = () => ({ from: at(0, 0), to: at(0, 5) });
    const seen: unknown[] = [];
    const arrived = () => void seen.push(s.ai.shown);
    await s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor, arrived });
    expect(seen).toEqual([null]);
    s.ai.dismiss();
    s.backend.aiRejects.push('AI_OFFLINE');
    await s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor, arrived });
    expect(seen).toHaveLength(1);
  });

  test('네모는 한 번에 64곳까지만 묻고, 못 받아도 제안은 뜬다', async () => {
    const s = setup(['가'.repeat(200)]);
    const changes = Array.from({ length: 50 }, (_, k) =>
      change(at(0, k * 4), '가가가', '나가나', [edit(at(0, k * 4), '가', '나'), edit(at(0, k * 4 + 2), '가', '나')]),
    );
    const asked: number[] = [];
    const backend: AiBackend = {
      aiPrepare: (d, p, at) => s.backend.aiPrepare(d, p, at),
      aiSuggest: async () => ({ id: 'a', note: '', dropped: 0, more: 0, changes }),
      aiCancel: async () => {},
      docFindRects: (d, r) => (asked.push(r.length), asked.length === 1 ? s.backend.docFindRects(d, r) : Promise.reject(new Error('못 받음'))),
    };
    const ai = new AiSession(backend, () => {});
    expect(await ai.send('고쳐', { docId: s.docId, range: () => ({ from: at(0, 0), to: at(0, 200) }), editor: s.editor })).toBe('shown');
    expect(asked).toEqual([64, 36]);
    expect(ai.shown!.marks.filter((m) => m.rects.length > 0)).toHaveLength(64);
  });
});
