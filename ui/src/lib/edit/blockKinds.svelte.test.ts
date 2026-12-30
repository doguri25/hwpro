// 마크다운에서 제목·목록 만들기(W2): 줄머리 기호, 되돌리기 묶음, Backspace. 문단 종류의 판단은 핵심부가 하고 여기서는 보내는 요청을 본다.
import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { BackendError } from '../backend';
import type { BlockKind, EditCmd, TextPos } from '../protocol';
import { docCaps } from '../format/docCaps';
import { checkCmds } from '../markdown/blockKinds';
import { EditorSession } from './editor.svelte';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const H = (value: number): BlockKind => ({ kind: 'heading', value });

function setup(paras: string[], opts: { name?: string; latency?: number } = {}) {
  const fake = new FakeBackend({ clock: () => 0 });
  const name = opts.name ?? 'a.md';
  const id = fake.addEditable(name, paras).docId;
  fake.setLatency(opts.latency ?? 0);
  const rejected: BackendError[] = [];
  const s = new EditorSession(fake, id, () => {}, () => 0, (e) => void rejected.push(e));
  ({ blocks: s.blocks, lists: s.lists } = docCaps(name.slice(name.lastIndexOf('.') + 1)));
  const type = async (...texts: string[]) => {
    for (const text of texts) {
      s.dispatch({ kind: 'type', text });
      await s.idle();
    }
  };
  const press = async (...kinds: ('enter' | 'backspace' | 'undo' | 'redo')[]) => {
    for (const kind of kinds) {
      s.dispatch({ kind });
      await s.idle();
    }
  };
  const kindAt = async (para: number) => (await fake.docFormat(id, pos(para, 0), pos(para, 0))).block;
  const sent = () => fake.calls.filter((c) => c.name === 'doc_edit').map((c) => (c.args as { cmds: EditCmd[] }).cmds);
  const count = (n: string) => fake.calls.filter((c) => c.name === n).length;
  return { fake, id, s, rejected, type, press, kindAt, sent, count };
}

describe('줄머리 기호', () => {
  test('`## `을 치면 기호가 사라지고 제목이 된다. 되돌리기 한 번이면 친 글자가 돌아온다', async () => {
    const t = setup(['']);
    await t.type('#', '#', ' ');
    expect(t.fake.textOf(t.id)).toEqual(['']);
    expect(await t.kindAt(0)).toEqual(H(2));
    expect(t.s.caret?.pos).toEqual(pos(0, 0));
    expect(t.sent().at(-1)).toEqual([
      { kind: 'SetBlockKind', start: pos(0, 3), end: pos(0, 3), block: H(2) },
      { kind: 'DeleteRange', from: pos(0, 0), to: pos(0, 3) },
    ]);
    await t.press('undo');
    expect(t.fake.textOf(t.id)).toEqual(['## ']);
    expect(await t.kindAt(0)).toEqual({ kind: 'body' });
    expect(t.s.caret?.pos).toEqual(pos(0, 3));
    // 되돌린 뒤 이어 친 글은 다시 바뀌지 않는다.
    await t.type('가', ' ');
    expect(t.fake.textOf(t.id)).toEqual(['## 가 ']);
    expect(await t.kindAt(0)).toEqual({ kind: 'body' });
  });

  test('있는 글 앞에 쳐도 되고, 고쳐 쓴 기호도 알아본다', async () => {
    const t = setup(['제목']);
    await t.s.caretAt(pos(0, 0));
    await t.type('#', '-');
    await t.press('backspace');
    await t.type('#', ' ');
    expect(t.fake.textOf(t.id)).toEqual(['제목']);
    expect(await t.kindAt(0)).toEqual(H(2));
  });

  test('빨리 친 글이 한 요청으로 합쳐져도 글을 잃지 않는다', async () => {
    const t = setup([''], { latency: 20 });
    for (const text of '- 하나') t.s.dispatch({ kind: 'type', text });
    await t.s.idle();
    expect(t.fake.textOf(t.id)).toEqual(['하나']);
    expect(await t.kindAt(0)).toEqual({ kind: 'bullet' });
    expect(t.s.caret?.pos).toEqual(pos(0, 2));
  });

  test('한 글자에 요청은 하나: 기호가 완성된 때만 더 묻는다', async () => {
    const t = setup(['']);
    await t.type('가', ' ', '-', ' ', '#', '나');
    expect(t.sent()).toHaveLength(6);
    expect(t.count('doc_format')).toBe(0);
    expect(t.fake.textOf(t.id)).toEqual(['가 - #나']);
  });

  test('한글 조합을 지나도 기호 자리를 잃지 않고, 조합한 글은 기호가 아니다', async () => {
    const t = setup(['']);
    await t.type('#');
    t.s.dispatch({ kind: 'compose', text: 'ㅎ' });
    await t.s.idle();
    t.s.dispatch({ kind: 'compose', text: '' });
    await t.s.idle();
    await t.type(' ');
    expect(t.fake.textOf(t.id)).toEqual(['']);
    expect(await t.kindAt(0)).toEqual(H(1));
    // 제목 안에서 조합 글을 확정하고 빈칸을 친다.
    t.s.dispatch({ kind: 'compose', text: '한' });
    await t.s.idle();
    await t.type('한', ' ', '글');
    expect(t.fake.textOf(t.id)).toEqual(['한 글']);
    expect(await t.kindAt(0)).toEqual(H(1));
  });

  test('목록에서는 글로 두고, 제목에서 친 `#`은 수준을 바꾼다', async () => {
    const t = setup(['']);
    await t.type('- ', '- ');
    expect(t.fake.textOf(t.id)).toEqual(['- ']);
    expect(await t.kindAt(0)).toEqual({ kind: 'bullet' });
    const u = setup(['']);
    await u.type('# ', '### ');
    expect(u.fake.textOf(u.id)).toEqual(['']);
    expect(await u.kindAt(0)).toEqual(H(3));
  });

  test('바꾸기가 거절되면 친 글과 뒤 글이 그대로 남고 알리지 않는다', async () => {
    const t = setup(['']);
    const real = t.fake.docEdit.bind(t.fake);
    t.fake.docEdit = async (id, cmds) => {
      if (cmds.some((c) => c.kind === 'SetBlockKind')) throw new BackendError({ code: 'MD_BLOCK_KIND', message: '' });
      return real(id, cmds);
    };
    await t.type('- 하나', '둘');
    expect(t.fake.textOf(t.id)).toEqual(['- 하나둘']);
    expect(t.rejected).toEqual([]);
    expect(t.s.error).toBeNull();
  });

  test('다른 형식에서는 글로 남는다', async () => {
    for (const name of ['a.hwp', 'a.odt']) {
      const t = setup([''], { name });
      await t.type('#', ' ');
      expect(t.fake.textOf(t.id)).toEqual(['# ']);
      expect(t.count('doc_format')).toBe(0);
    }
  });
});

describe('Enter와 Backspace', () => {
  test('Enter는 나누기 하나만 보낸다(다음 문단의 종류는 핵심부가 정한다)', async () => {
    const t = setup(['']);
    await t.type('# ', '제목');
    await t.press('enter');
    expect(t.sent().at(-1)).toEqual([{ kind: 'SplitParagraph', at: pos(0, 2) }]);
    expect(await t.kindAt(1)).toEqual({ kind: 'body' });
  });

  test('제목·목록 맨 앞 Backspace는 먼저 본문으로, 한 번 더 누르면 앞과 합친다', async () => {
    const t = setup(['앞', '']);
    await t.s.caretAt(pos(1, 0));
    await t.type('- ');
    await t.press('backspace');
    expect(t.fake.textOf(t.id)).toEqual(['앞', '']);
    expect(await t.kindAt(1)).toEqual({ kind: 'body' });
    await t.press('backspace');
    expect(t.fake.textOf(t.id)).toEqual(['앞']);
    // 첫 문단도 본문이 된다.
    const u = setup(['']);
    await u.type('# ');
    await u.press('backspace');
    expect(await u.kindAt(0)).toEqual({ kind: 'body' });
  });

  test('odt의 항목도 먼저 목록에서 나오고, 제목은 바로 앞과 합친다', async () => {
    const t = setup(['앞', '항목'], { name: 'a.odt' });
    const kind = async (para: number, block: BlockKind) => t.fake.docEdit(t.id, [{ kind: 'SetBlockKind', start: pos(para, 0), end: pos(para, 0), block }]);
    for (const para of [0, 1]) {
      await kind(para, { kind: 'number' });
      await t.s.caretAt(pos(para, 0));
      await t.press('backspace');
      expect(t.sent().at(-1)).toEqual([{ kind: 'SetBlockKind', start: pos(para, 0), end: pos(para, 0), block: { kind: 'body' } }]);
      expect(await t.kindAt(para)).toEqual({ kind: 'body' });
    }
    await t.press('backspace');
    expect(t.fake.textOf(t.id)).toEqual(['앞항목']);
    // 받은 제목은 본문으로 바꿀 수 없으므로 묻지 않고 합친다.
    const u = setup(['앞', '제목'], { name: 'a.odt' });
    const real = u.fake.docFormat.bind(u.fake);
    u.fake.docFormat = async (...a) => ({ ...(await real(...a)), block: H(1) });
    await u.s.caretAt(pos(1, 0));
    await u.press('backspace');
    expect(u.sent()).toEqual([[{ kind: 'JoinWithPrevious', at: pos(1, 0) }]]);
  });

  test('odt에서 제목으로 바꾸는 것은 거절된다', async () => {
    const t = setup(['글'], { name: 'a.odt' });
    const block = (b: BlockKind) => t.fake.docEdit(t.id, [{ kind: 'SetBlockKind', start: pos(0, 0), end: pos(0, 0), block: b }]);
    await expect(block(H(1))).rejects.toMatchObject({ code: 'ODT_EDIT_UNSUPPORTED' });
    await block({ kind: 'bullet' });
    expect(await t.kindAt(0)).toEqual({ kind: 'bullet' });
  });
});

describe('막대 명령(formatWith)', () => {
  test('고른 범위의 문단 모두에', async () => {
    const t = setup(['가', '나', '다']);
    t.s.dispatch({ kind: 'selectAll' });
    await t.s.idle();
    const out = await t.s.formatWith(async (sel) => ({ cmd: { kind: 'SetBlockKind', start: sel.start, end: sel.end, block: { kind: 'number' } }, say: '' }));
    expect(out?.ok).toBe(true);
    for (const p of [0, 1, 2]) expect(await t.kindAt(p)).toEqual({ kind: 'number' });
    await t.press('undo');
    expect(await t.kindAt(1)).toEqual({ kind: 'body' });
  });
});

describe('할 일의 확인 상자', () => {
  test('항목 맨 앞에서 `[ ] `를 치면 상자가 된다. 되돌리기 한 번이면 친 글자가 돌아온다', async () => {
    const t = setup(['']);
    await t.type('- ', '[', ' ', ']', ' ');
    expect(t.fake.textOf(t.id)).toEqual(['☐ ']);
    expect(t.s.caret?.pos).toEqual(pos(0, 2));
    await t.type('책 사기');
    expect(t.fake.textOf(t.id)).toEqual(['☐ 책 사기']);
    const u = setup(['']);
    await u.type('- ', '[x] ');
    expect(u.fake.textOf(u.id)).toEqual(['☑ ']);
    await u.press('undo');
    expect(u.fake.textOf(u.id)).toEqual(['[x] ']);
  });

  test('본문에서는 글자로 남는다', async () => {
    const t = setup(['']);
    await t.type('[ ] ', '가');
    expect(t.fake.textOf(t.id)).toEqual(['[ ] 가']);
  });
});

describe('checkCmds', () => {
  test('항목이 아니면 할 일로 만들고, 할 일이면 상자만 바꾼다', () => {
    const box = (text: string, expect: string) => [{ kind: 'ReplaceRange', start: pos(1, 0), end: pos(1, 1), text, expect }];
    expect(checkCmds(pos(1, 5), { kind: 'bullet' }, '☐ ')?.cmds).toEqual(box('☑', '☐'));
    expect(checkCmds(pos(1, 5), { kind: 'number' }, '☑ ')?.cmds).toEqual(box('☐', '☑'));
    expect(checkCmds(pos(1, 5), { kind: 'bullet' }, '가나')?.cmds).toEqual([{ kind: 'InsertText', at: pos(1, 0), text: '☐ ' }]);
    expect(checkCmds(pos(1, 5), { kind: 'body' }, '☐ ')?.cmds).toEqual([
      { kind: 'SetBlockKind', start: pos(1, 0), end: pos(1, 0), block: { kind: 'bullet' } },
      { kind: 'InsertText', at: pos(1, 0), text: '☐ ' },
    ]);
    expect(checkCmds(pos(1, 5), null, '')).toBeNull();
  });
});
