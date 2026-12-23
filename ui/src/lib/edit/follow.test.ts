import { describe, expect, it } from 'vitest';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { follow, followAll, followTable, shiftRef } from './follow';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const inCell = (host: number, cell: number, para: number, offset: number): TextPos => ({ section: 0, para: host, offset, cell: [{ control: 0, cell, para }] });
const run = (pos: TextPos, cmd: EditCmd, result: Partial<EditResult> | null = null) => follow(pos, cmd, result as EditResult | null);

describe('자리 지킴이의 셈', () => {
  it('지킨 자리에 딱 넣은 글은 뒤에 서고, 앞에 넣은 글만큼 밀린다', () => {
    expect(run(at(2, 3), { kind: 'InsertText', at: at(2, 3), text: '가나' })).toEqual(at(2, 3));
    expect(run(at(2, 3), { kind: 'InsertText', at: at(2, 1), text: '𠮷나' })).toEqual(at(2, 5));
    expect(run(at(2, 3), { kind: 'SplitParagraph', at: at(2, 3) })).toEqual(at(2, 3));
    expect(run(at(2, 3), { kind: 'SplitParagraph', at: at(2, 1) })).toEqual(at(3, 2));
  });

  it('지운 범위 안이면 그 앞 끝, 합치면 앞 문단의 길이만큼', () => {
    expect(run(at(3, 2), { kind: 'DeleteRange', from: at(1, 4), to: at(3, 5) })).toEqual(at(1, 4));
    expect(run(at(3, 7), { kind: 'DeleteRange', from: at(1, 4), to: at(3, 5) })).toEqual(at(1, 6));
    expect(run(at(3, 2), { kind: 'JoinWithPrevious', at: at(3, 0) }, { caret: { pos: at(2, 4), rect: null } })).toEqual(at(2, 6));
    expect(run(at(3, 2), { kind: 'JoinWithPrevious', at: at(3, 0) })).toBeNull();
    expect(run(at(3, 2), { kind: 'ReplaceRange', start: at(3, 0), end: at(3, 1), text: '셋', expect: '' })).toEqual(at(3, 2));
    expect(run(at(3, 0), { kind: 'PageBreak', at: at(3, 0), on: true }, { skipped: 0 })).toEqual(at(3, 0));
    expect(run(at(3, 0), { kind: 'PageBreak', at: at(3, 0), on: true }, { skipped: 1, caret: { pos: at(3, 0), rect: null } })).toEqual(at(4, 0));
  });

  it('표의 자리도 앞 문단이 늘면 밀리고, 그 표가 지워지면 잃는다', () => {
    const table = { section: 0, para: 4, cell: [], control: 0 };
    const none = {} as EditResult;
    expect(followTable(table, [{ kind: 'SplitParagraph', at: at(1, 0) }, { kind: 'SplitParagraph', at: at(1, 0) }], none)).toEqual({ ...table, para: 6 });
    expect(followTable(table, [{ kind: 'InsertText', at: inCell(4, 1, 0, 0), text: '가' }], none)).toEqual(table);
    expect(followTable(table, [{ kind: 'DeleteRange', from: at(3, 0), to: at(5, 0) }], none)).toBeNull();
  });

  it('칸 안의 자리와 본문의 자리를 가려 센다', () => {
    const pos = inCell(4, 1, 2, 3);
    // 본문을 고치면 바깥 문단 번호만 밀린다.
    expect(run(pos, { kind: 'SplitParagraph', at: at(1, 0) })).toEqual(inCell(5, 1, 2, 3));
    expect(run(pos, { kind: 'InsertText', at: at(4, 0), text: '가' })).toEqual(pos);
    expect(run(pos, { kind: 'SplitParagraph', at: at(4, 0) })).toBeNull();
    // 같은 칸을 고치면 칸 안 번호가, 다른 칸이면 그대로.
    expect(run(pos, { kind: 'SplitParagraph', at: inCell(4, 1, 0, 0) })).toEqual(inCell(4, 1, 3, 3));
    expect(run(pos, { kind: 'InsertText', at: inCell(4, 1, 2, 0), text: '가' })).toEqual(inCell(4, 1, 2, 4));
    expect(run(pos, { kind: 'SplitParagraph', at: inCell(4, 0, 0, 0) })).toEqual(pos);
    expect(run(at(5, 1), { kind: 'SplitParagraph', at: inCell(4, 1, 0, 0) })).toEqual(at(5, 1));
  });

  it('표를 만들거나 여러 곳을 바꾸면 뒤의 자리는 모른다고 한다', () => {
    expect(run(at(1, 0), { kind: 'TableCreate', at: at(2, 0), rows: 1, cols: 1 })).toEqual(at(1, 0));
    expect(run(at(3, 0), { kind: 'TableCreate', at: at(2, 0), rows: 1, cols: 1 })).toBeNull();
    const replace: EditCmd = { kind: 'ReplaceRange', start: at(0, 0), end: at(0, 1), text: '', expect: 'x' };
    expect(followAll(at(1, 0), [replace, replace], {} as EditResult)).toBeNull();
  });

  /** 씨앗을 정한 난수(mulberry32). */
  function random(seed: number): (n: number) => number {
    let a = seed;
    return (n) => {
      a = (a + 0x6d2b79f5) | 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return Math.floor((((t ^ (t >>> 14)) >>> 0) / 4294967296) * n);
    };
  }

  it('무작위 고침을 가짜 문서에 돌려도 표시 글자 바로 뒤를 따라간다', async () => {
    const MARK = '★';
    let checked = 0;
    const seen = new Set<string>();
    for (let seed = 1; seed <= 60; seed++) {
      const pick = random(seed);
      const fake = new FakeBackend({ clock: () => 0 });
      const { docId } = fake.addEditable('a.hwp', ['가나다라', `마바${MARK}사아`, '', '자차카타파', '하']);
      let pos: TextPos | null = at(1, 3);
      for (let step = 0; step < 40; step++) {
        const paras = fake.textOf(docId).map((p) => [...p]);
        const p = pick(paras.length);
        const len = paras[p].length;
        const o = pick(len + 1);
        const q = p + pick(paras.length - p);
        const r = q === p ? o + pick(len - o + 1) : pick(paras[q].length + 1);
        const cmds: EditCmd[] = [
          { kind: 'InsertText', at: at(p, o), text: '글'.repeat(1 + pick(3)) },
          { kind: 'SplitParagraph', at: at(p, o) },
          { kind: 'DeleteRange', from: at(p, o), to: at(q, r) },
          { kind: 'PageBreak', at: at(p, o), on: pick(2) === 0 },
          ...(p > 0 ? [{ kind: 'JoinWithPrevious', at: at(p, 0) } as EditCmd] : []),
          ...(o < len ? [{ kind: 'ReplaceRange', start: at(p, o), end: at(p, o + 1), text: '바꿈', expect: paras[p][o] } as EditCmd] : []),
          { kind: 'FormatChars', start: at(p, 0), end: at(p, len), props: { bold: true } },
        ];
        const cmd = cmds[pick(cmds.length)];
        const result = await fake.docEdit(docId, [cmd]);
        seen.add(cmd.kind);
        pos = pos && followAll(pos, [cmd], result);
        const now = fake.textOf(docId);
        const para = now.findIndex((x) => x.includes(MARK));
        // 표시 글자가 지워지면 이 씨앗은 끝(지운 범위의 앞 끝은 위의 셈 시험이 본다).
        if (para < 0) break;
        expect(pos, `씨앗 ${seed} 걸음 ${step} ${JSON.stringify(cmd)}`).toEqual(at(para, [...now[para]].indexOf(MARK) + 1));
        checked++;
      }
    }
    expect(checked).toBeGreaterThan(500);
    expect(seen.size).toBe(7);
  });
});

describe('그림이 미는 컨트롤 순번', () => {
  const host = (control: number): TextPos => ({ section: 0, para: 4, offset: 1, cell: [{ control, cell: 0, para: 0 }] });
  const insert: EditCmd = { kind: 'InsertPicture', at: at(4, 0), name: 'n', width: null, height: null, placement: 'inline' };
  const added = (control: number) => ({ picture: { section: 0, para: 4, cell: [], control } }) as unknown as EditResult;

  it('같은 문단에 그림이 끼거나 빠지면 그 뒤 표·각주 안의 자리가 따라간다', () => {
    expect(follow(host(0), insert, added(0))).toEqual(host(1));
    expect(follow(host(0), insert, added(1))).toEqual(host(0));
    const drop: EditCmd = { kind: 'DeletePicture', target: { section: 0, para: 4, cell: [], control: 0 } };
    expect(follow(host(1), drop, null)).toEqual(host(0));
    expect(follow(at(4, 1), insert, added(0))).toEqual(at(4, 1));
    expect(follow({ ...host(0), para: 5 }, insert, added(0))).toEqual({ ...host(0), para: 5 });
    // 답이 없으면(묶음) 모른다.
    expect(follow(host(0), insert, null)).toBeNull();
  });

  it('고른 그림·표의 순번도 같은 셈이고, 지운 것은 없어진다', () => {
    const ref = { section: 0, para: 4, cell: [], control: 1 };
    const pic = { section: 0, para: 4, cell: [], control: 1 };
    expect(shiftRef(ref, { pic, delta: 1 })).toEqual({ ...ref, control: 2 });
    expect(shiftRef(ref, { pic, delta: -1 })).toBeNull();
    // 표 칸 안의 그림은 그 칸 문단의 것만 민다.
    const inner = { section: 0, para: 4, cell: [{ control: 0, cell: 0, para: 0 }], control: 0 };
    expect(shiftRef(ref, { pic: inner, delta: 1 })).toEqual(ref);
    expect(shiftRef(inner, { pic: { ...pic, control: 0 }, delta: 1 })).toEqual({ ...inner, cell: [{ control: 1, cell: 0, para: 0 }] });
  });

  it('커서가 든 각주의 순번이 밀려 이어 친 글이 같은 각주로 간다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가', '나다라']);
    const note: TextPos = { section: 0, para: 1, offset: 0, cell: [{ control: 1, cell: 0, para: 0 }] };
    const answer = { docId, revision: 9, pageCount: 1, skipped: 0, cells: null };
    const sent: EditCmd[] = [];
    fake.docCaret = async () => null;
    fake.docCompose = async () => ({ ...answer, caret: { pos: note, rect: null }, picture: null });
    fake.docEdit = async (_id, cmds) => {
      sent.push(...cmds);
      const picture = cmds[0].kind === 'InsertPicture' ? { section: 0, para: 1, cell: [], control: 0 } : null;
      return { ...answer, caret: { pos: picture ? cmds[0].kind === 'InsertPicture' ? cmds[0].at : note : note, rect: null }, picture };
    };
    const ed = new EditorSession(fake, docId, () => {});
    ed.caretAt(note);
    await ed.idle();
    await ed.insertLate(() => [{ kind: 'InsertPicture', at: at(1, 0), name: 'n', width: null, height: null, placement: 'inline' }], () => true);
    ed.dispatch({ kind: 'type', text: '글' });
    await ed.idle();
    expect(sent.at(-1)).toMatchObject({ kind: 'InsertText', at: { cell: [{ control: 2 }] } });
  });
});

describe('쪽 나누기의 셈', () => {
  const br = (para: number, offset = 0): EditCmd => ({ kind: 'PageBreak', at: at(para, offset), on: true });

  it('구역 첫 문단은 맨 앞에서도 나눈다', async () => {
    expect(run(at(5, 3), br(0), { skipped: 0 })).toEqual(at(6, 3));
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가', '나']);
    await fake.docEdit(docId, [br(0)]);
    expect(fake.textOf(docId)).toEqual(['', '가', '나']);
  });

  it.each([
    [['처음', '', '잠금', '뒤'], 3],
    [['처음', '앞', '잠금', '뒤'], 4],
  ])('잠긴 문단 앞에서는 정말 나눴을 때만 민다(%j)', async (paras, expected) => {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', paras);
    fake.lockParagraph(docId, 2);
    const cmd = br(2);
    const result = await fake.docEdit(docId, [cmd]);
    expect(result.skipped).toBe(1);
    expect(followAll(at(3, 1), [cmd], result)).toEqual(at(expected, 1));
    expect(fake.textOf(docId)[expected]).toBe('뒤');
  });
});

describe('편집 세션의 지킴이', () => {
  it('고침을 따라 옮기고, 되돌리면 잃었다고 한다', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['가나다']);
    const ed = new EditorSession(fake, docId, () => {});
    const f = ed.follow(at(0, 2));
    ed.dispatch({ kind: 'type', text: '글' });
    await ed.idle();
    expect(f.at()).toEqual(at(0, 3));
    ed.dispatch({ kind: 'undo' });
    await ed.idle();
    expect(f.at()).toBeNull();
  });
});
