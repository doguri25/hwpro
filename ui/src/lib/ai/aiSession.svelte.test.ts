import { describe, expect, test } from 'vitest';
import { BackendError, type AiChange, type AiEdit, type AiSuggestion } from '../backend';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import { AiSession, type AiBackend, type AiEditor } from './aiSession.svelte';
import { AI_TEXT, AI_ERROR_TEXT } from './aiText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

const edit = (start: TextPos, expect: string, text: string): AiEdit => ({ start, end: { ...start, offset: start.offset + [...expect].length }, text, expect });
const change = (start: TextPos, find: string, replace: string, edits: AiEdit[]): AiChange => ({ start, end: { ...start, offset: start.offset + [...find].length }, find, replace, reason: '', edits });

/** 편집 세션 대신: 묶음을 `docEdit` 한 번으로 보내고 수정 번호를 따라간다. */
class Editor implements AiEditor {
  revision = 0;
  sent: EditCmd[][] = [];
  constructor(
    private backend: FakeBackend,
    private docId: string,
  ) {}
  async applyBatch(cmds: EditCmd[]): Promise<EditResult | null> {
    this.sent.push(cmds);
    const r = await this.backend.docEdit(this.docId, cmds);
    this.revision = r.revision;
    return r;
  }
}

function setup(paragraphs = ['가나다라마', '바사아']) {
  const backend = new FakeBackend();
  const doc = backend.addEditable('a.hwp', paragraphs);
  const said: string[] = [];
  const ai = new AiSession(backend, (t) => void said.push(t));
  const editor = new Editor(backend, doc.docId);
  const names = () => backend.calls.map((c) => c.name);
  return { backend, docId: doc.docId, said, ai, editor, names };
}

describe('AiSession', () => {
  test('ai_session_accept_sends_one_edit', async () => {
    const s = setup();
    const o = await s.ai.send('더 공손하게', { docId: s.docId, range: { from: at(0, 1), to: at(0, 3) }, editor: s.editor });
    expect(o).toBe('shown');
    expect(s.ai.shown?.resp.changes).toHaveLength(1);
    expect(s.ai.shown?.rects).toHaveLength(1);
    expect(s.said).toContain(AI_TEXT.asking);
    // 보낸 것은 문서 번호·범위뿐: 문서 글은 화면이 모아 보내지 않는다.
    expect(s.backend.calls.find((c) => c.name === 'ai_suggest')?.args).toEqual({ docId: s.docId, from: at(0, 1), to: at(0, 3) });
    const before = s.names().filter((n) => n === 'doc_edit').length;
    expect(await s.ai.accept()).toBe('applied');
    expect(s.names().filter((n) => n === 'doc_edit').length - before).toBe(1);
    // 바뀐 글자만: 뒤에 붙인 글은 끝 글자를 닻으로 넣는다.
    expect(s.editor.sent).toEqual([[{ kind: 'ReplaceRange', start: at(0, 2), end: at(0, 3), text: '다 (고침)', expect: '다' }]]);
    expect(await s.backend.docText(s.docId, at(0, 0), at(0, 10))).toBe('가나다 (고침)라마');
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
      changes: [
        // 한 제안이 두 곳을 고칠 수 있다. 가운데 "나"는 보내지 않는다.
        change(at(0, 0), '가나다', '가가나다다', [edit(at(0, 0), '가', '가가'), edit(at(0, 2), '다', '다다')]),
        change(at(1, 0), '바', '바바', [edit(at(1, 0), '바', '바바')]),
      ],
    };
    const backend: AiBackend = {
      aiSuggest: async () => resp,
      aiCancel: async () => {},
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const said: string[] = [];
    const ai = new AiSession(backend, (t) => void said.push(t));
    expect(await ai.send('고쳐', { docId: s.docId, range: { from: at(0, 0), to: at(1, 3) }, editor: s.editor })).toBe('shown');
    expect(await ai.accept()).toBe('applied');
    expect(s.editor.sent).toHaveLength(1);
    expect(s.editor.sent[0].map((c) => (c.kind === 'ReplaceRange' ? c.expect : ''))).toEqual(['바', '다', '가']);
    // 말하는 수는 명령 수가 아니라 제안 수다.
    expect(said.at(-1)).toBe(AI_TEXT.applied(2));
    expect(await s.backend.docText(s.docId, at(0, 0), at(1, 4))).toBe('가가나다다라마\n바바사아');
  });

  test('esc_leaves_doc_unchanged', async () => {
    const s = setup();
    await s.ai.send('더 공손하게', { docId: s.docId, range: { from: at(0, 0), to: at(0, 2) }, editor: s.editor });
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
      aiSuggest: async (d, f, t, p) => {
        await held;
        return s.backend.aiSuggest(d, f, t, p);
      },
      aiCancel: async () => {},
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const said: string[] = [];
    const ai = new AiSession(backend, (t) => void said.push(t));
    const p = ai.send('고쳐', { docId: s.docId, range: { from: at(0, 0), to: at(0, 2) }, editor: s.editor });
    await s.editor.applyBatch([{ kind: 'InsertText', at: at(1, 0), text: '새' }]);
    release();
    expect(await p).toBe('stale');
    expect(ai.shown).toBeNull();
    expect(said.at(-1)).toBe(AI_TEXT.stale);

    // 핵심부가 먼저 알아챈 경우(AI_STALE)도 같은 문구.
    s.backend.aiRejects.push('AI_STALE');
    expect(await s.ai.send('고쳐', { docId: s.docId, range: { from: at(0, 0), to: at(0, 2) }, editor: s.editor })).toBe('stale');
    expect(s.said.at(-1)).toBe(AI_TEXT.stale);

    // 카드를 띄운 뒤 문서가 바뀌면 Enter는 보내지 않고 버린다.
    expect(await s.ai.send('고쳐', { docId: s.docId, range: { from: at(0, 0), to: at(0, 2) }, editor: s.editor })).toBe('shown');
    await s.editor.applyBatch([{ kind: 'InsertText', at: at(1, 0), text: '또' }]);
    const edits = s.names().filter((n) => n === 'doc_edit').length;
    expect(await s.ai.accept()).toBe('stale');
    expect(s.names().filter((n) => n === 'doc_edit').length).toBe(edits);
  });

  test('no_selection_does_not_send', async () => {
    const s = setup();
    expect(await s.ai.send('더 공손하게', { docId: s.docId, range: null, editor: s.editor })).toBe('noSelection');
    expect(s.names()).not.toContain('ai_suggest');
    expect(s.said).toEqual([AI_TEXT.noSelection]);
    expect(s.ai.asking).toBe(false);
  });

  test('키가 없으면 설정 안내 한 줄, 요청 중 Esc는 그만두기', async () => {
    const s = setup();
    s.backend.aiRejects.push('AI_NO_KEY');
    expect(await s.ai.send('고쳐', { docId: s.docId, range: { from: at(0, 0), to: at(0, 1) }, editor: s.editor })).toBe('failed');
    expect(s.said.at(-1)).toBe(AI_ERROR_TEXT.AI_NO_KEY);
    expect(s.said.at(-1)).toBe('/설정에서 API 키를 넣으면 AI가 도와줍니다.');

    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    let cancelled = 0;
    const backend: AiBackend = {
      aiSuggest: async (d, f, t, p) => {
        await held;
        return s.backend.aiSuggest(d, f, t, p);
      },
      aiCancel: async () => void cancelled++,
      docFindRects: (d, r) => s.backend.docFindRects(d, r),
    };
    const said: string[] = [];
    const ai = new AiSession(backend, (t) => void said.push(t));
    const p = ai.send('고쳐', { docId: s.docId, range: { from: at(0, 0), to: at(0, 1) }, editor: s.editor });
    await Promise.resolve();
    expect(ai.asking).toBe(true);
    expect(ai.cancel()).toBe(true);
    expect(ai.asking).toBe(false);
    release();
    expect(await p).toBe('cancelled');
    expect(ai.shown).toBeNull();
    expect(cancelled).toBe(1);
    expect(said.at(-1)).toBe(AI_TEXT.cancelled);
    expect(ai.cancel()).toBe(false);
  });

  test('밀린 고침을 기다리는 동안 그만두면 문서 글을 보내지 않는다', async () => {
    const s = setup();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const range = { from: at(0, 0), to: at(0, 1) };
    const p = s.ai.send('고쳐', { docId: s.docId, range, editor: s.editor, settle: () => held });
    expect(s.ai.cancel()).toBe(true);
    // 그만둔 뒤 다시 시킨 것은 나간다.
    const again = s.ai.send('다시', { docId: s.docId, range, editor: s.editor });
    release();
    expect(await p).toBe('cancelled');
    expect(await again).toBe('shown');
    expect(s.names().filter((n) => n === 'ai_suggest')).toHaveLength(1);
    expect(s.said).not.toContain(AI_TEXT.stale);
  });

  test('오류 코드마다 사용자 말 한 줄', () => {
    for (const c of ['AI_NO_KEY', 'AI_KEY_INVALID', 'AI_OFFLINE', 'AI_TIMEOUT', 'AI_REFUSED', 'AI_NOT_FOUND', 'AI_LIMIT', 'PART_LOCKED'] as const) {
      expect(AI_ERROR_TEXT[c], c).toMatch(/[가-힣]/);
    }
    expect(new BackendError({ code: 'AI_OFFLINE', message: 'x' }).code).toBe('AI_OFFLINE');
  });
});
