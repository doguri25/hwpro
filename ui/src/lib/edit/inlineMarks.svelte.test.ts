// 마크다운에서 굵게·기울임·코드(W3): 치는 대로 바꾸기, 되돌리기 묶음, 이어 치는 글의 모양. 적을 수 있는지는 핵심부가 판단하고
// 여기서는 보내는 요청을 본다.
import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { BackendError } from '../backend';
import type { EditCmd, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

function setup(paras: string[], opts: { name?: string; latency?: number } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const name = opts.name ?? 'a.md';
  const id = fake.addEditable(name, paras).docId;
  fake.setLatency(opts.latency ?? 0);
  const rejected: BackendError[] = [];
  const s = new EditorSession(fake, id, () => {}, () => 0, (e) => void rejected.push(e));
  s.blocks = name.endsWith('.md');
  const type = async (...texts: string[]) => {
    for (const text of texts) {
      s.dispatch({ kind: 'type', text });
      await s.idle();
    }
  };
  /** 글자마다 모양: b 굵게, i 기울임, s 취소선, c 코드, - 없음. */
  const looks = async (para: number) => {
    const n = Array.from(fake.textOf(id)[para]).length;
    let out = '';
    for (let i = 0; i < n; i++) {
      const f = await fake.docFormat(id, pos(para, i), pos(para, i + 1));
      out += f.chars.bold ? 'b' : f.chars.italic ? 'i' : f.strike ? 's' : f.code ? 'c' : '-';
    }
    return out;
  };
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const count = (n: string) => fake.calls.filter((c) => c.name === n).length;
  return { fake, id, s, rejected, type, looks, sent, count };
}

describe('치는 대로 바꾸기', () => {
  test('`**글**`을 닫으면 굵게가 되고 이어 치는 글은 굵지 않다. 되돌리기 한 번이면 친 글자가 돌아온다', async () => {
    const t = setup(['']);
    await t.type(...'가 **굵게**');
    expect(t.fake.textOf(t.id)).toEqual(['가 굵게']);
    expect(await t.looks(0)).toBe('--bb');
    expect(t.s.caret?.pos).toEqual(pos(0, 4));
    expect(t.sent().at(-1)).toEqual([
      { kind: 'FormatChars', start: pos(0, 8), end: pos(0, 8), props: { bold: true } },
      { kind: 'FormatChars', start: pos(0, 4), end: pos(0, 6), props: { bold: true } },
      { kind: 'DeleteRange', from: pos(0, 2), to: pos(0, 4) },
      { kind: 'DeleteRange', from: pos(0, 4), to: pos(0, 6) },
    ]);
    t.s.dispatch({ kind: 'undo' });
    await t.s.idle();
    expect(t.fake.textOf(t.id)).toEqual(['가 **굵게**']);
    expect(t.s.caret?.pos).toEqual(pos(0, 8));
    t.s.dispatch({ kind: 'redo' });
    await t.s.idle();
    expect(t.fake.textOf(t.id)).toEqual(['가 굵게']);
  });

  test('이어 치는 글은 한 번만 모양을 끄고, 그 뒤는 보통 치기다', async () => {
    const t = setup(['']);
    await t.type(...'*글*', '은', ' ', '나');
    expect(t.fake.textOf(t.id)).toEqual(['글은 나']);
    expect(await t.looks(0)).toBe('i---');
    expect(t.sent().slice(-3).map((c) => c.map((x) => x.kind))).toEqual([['InsertText', 'FormatChars'], ['InsertText'], ['InsertText']]);
    expect(t.s.pending).toBeNull();
  });

  test('닫고 바로 Enter를 눌러도 다음 문단은 굵지 않다', async () => {
    const t = setup(['']);
    await t.type(...'**가**');
    t.s.dispatch({ kind: 'enter' });
    await t.type('나', '다');
    expect(t.fake.textOf(t.id)).toEqual(['가', '나다']);
    expect([await t.looks(0), await t.looks(1)]).toEqual(['b', '--']);
    // 켜 둔 모양도 Enter 뒤에 치는 글에 입는다.
    await t.s.addPending({ bold: true });
    t.s.dispatch({ kind: 'enter' });
    await t.type('라');
    expect(await t.looks(2)).toBe('b');
  });

  test('코드가 되고, 코드 안에서 친 별표는 글자다', async () => {
    const t = setup(['']);
    await t.type(...'`가나`');
    expect(await t.looks(0)).toBe('cc');
    await t.s.caretAt(pos(0, 1));
    await t.type(...'*x*');
    expect(t.fake.textOf(t.id)).toEqual(['가*x*나']);
    expect(await t.looks(0)).toBe('ccccc');
  });

  test('있는 글 가운데서 닫아도 되고, 빨리 쳐서 한 요청으로 합쳐져도 글을 잃지 않는다', async () => {
    const t = setup(['앞 **글 뒤']);
    await t.s.caretAt(pos(0, 5));
    await t.type('*', '*');
    expect(t.fake.textOf(t.id)).toEqual(['앞 글 뒤']);
    expect(await t.looks(0)).toBe('--b--');
    const u = setup([''], { latency: 20 });
    for (const text of '- **하나** *둘*은') u.s.dispatch({ kind: 'type', text });
    await u.s.idle();
    expect(u.fake.textOf(u.id)).toEqual(['하나 둘은']);
    expect(await u.looks(0)).toBe('bb-i-');
  });

  test('한글 조합 중에는 바꾸지 않고, 확정 뒤 기호를 닫으면 바꾼다', async () => {
    const t = setup(['']);
    await t.type('*', '*');
    t.s.dispatch({ kind: 'compose', text: '글' });
    await t.s.idle();
    const n = t.sent().length;
    t.s.dispatch({ kind: 'compose', text: '긁' });
    await t.s.idle();
    expect(t.sent()).toHaveLength(n);
    await t.type('글', '*');
    expect(await t.looks(0)).toBe('----');
    await t.type('*');
    expect(t.fake.textOf(t.id)).toEqual(['글']);
    expect(await t.looks(0)).toBe('b');
  });

  test('바꾸기가 거절되면 친 글이 남고 알리지 않는다', async () => {
    const t = setup(['']);
    const real = t.fake.docEdit.bind(t.fake);
    t.fake.docEdit = async (id, cmds) => {
      if (cmds[0].kind === 'FormatChars') throw new BackendError({ code: 'MD_EDIT_UNSUPPORTED', message: '' });
      return real(id, cmds);
    };
    await t.type('**가**', '나');
    expect(t.fake.textOf(t.id)).toEqual(['**가**나']);
    expect(t.rejected).toEqual([]);
    expect(t.s.pending).toBeNull();
  });

  test('기호를 치지 않으면 더 묻지 않고, 다른 형식에서는 글로 남는다', async () => {
    const t = setup(['앞 글']);
    await t.s.caretAt(pos(0, 3));
    await t.type('가', '나');
    expect([t.count('doc_text'), t.count('doc_format')]).toEqual([0, 0]);
    const u = setup([''], { name: 'a.hwp' });
    await u.type(...'**가**');
    expect(u.fake.textOf(u.id)).toEqual(['**가**']);
    expect(u.count('doc_text')).toBe(0);
  });
});
