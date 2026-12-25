import { describe, expect, it, vi } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { FindSession } from '../find/findSession.svelte';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import { drained, EditorSession } from './editor.svelte';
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

  it('모양만 바꾸는 명령은 자리를 옮기지 않고, 줄 나눔은 글자 하나다', () => {
    const table = { section: 0, para: 4, cell: [], control: 0 };
    const range = { top: 0, left: 0, bottom: 1, right: 1 };
    const stays: EditCmd[] = [
      { kind: 'PasteFormat', start: at(0, 0), end: at(5, 1) },
      { kind: 'TableAlign', table, range, align: 'middle' },
      { kind: 'TablePad', table, range, pad: { left: 1, right: null, top: null, bottom: null } },
      { kind: 'TableTitle', table, rows: 1 },
      { kind: 'TableRowHeight', table, top: 0, bottom: 0, height: 3000 },
      { kind: 'TableEqualize', table, range, axis: 'width' },
    ];
    for (const cmd of stays) for (const pos of [at(3, 2), inCell(4, 1, 2, 3)]) expect(run(pos, cmd), cmd.kind).toEqual(pos);
    expect(run(at(2, 3), { kind: 'InsertText', at: at(2, 1), text: '\n' })).toEqual(at(2, 4));
  });

  it('표를 만들거나 여러 곳을 바꾸면 뒤의 자리는 모른다고 한다', () => {
    expect(run(at(1, 0), { kind: 'TableCreate', at: at(2, 0), rows: 1, cols: 1 })).toEqual(at(1, 0));
    expect(run(at(3, 0), { kind: 'TableCreate', at: at(2, 0), rows: 1, cols: 1 })).toBeNull();
    const replace: EditCmd = { kind: 'ReplaceRange', start: at(0, 0), end: at(0, 1), text: '', expect: 'x' };
    expect(followAll(at(1, 0), [replace, replace], {} as EditResult)).toBeNull();
  });

  it('서식까지 붙인 글은 답의 커서로 센다(고른 글을 지우고 붙인 묶음도)', () => {
    const paste: EditCmd = { kind: 'PasteRich', at: at(2, 1), clip: 1 };
    const to = (para: number, offset: number) => ({ caret: { pos: at(para, offset), rect: null } }) as unknown as EditResult;
    // 한 문단 안에 넣었다.
    expect(run(at(2, 3), paste, to(2, 5))).toEqual(at(2, 7));
    expect(run(at(2, 1), paste, to(2, 5))).toEqual(at(2, 1));
    // 두 문단을 더 넣었다: 넣은 자리의 뒤는 마지막 문단으로 간다.
    expect(run(at(2, 3), paste, to(4, 2))).toEqual(at(4, 4));
    expect(run(at(3, 3), paste, to(4, 2))).toEqual(at(5, 3));
    expect(run(at(1, 3), paste, to(4, 2))).toEqual(at(1, 3));
    expect(run(inCell(3, 1, 2, 3), paste, to(4, 2))).toEqual(inCell(5, 1, 2, 3));
    // 넣은 문단에 달린 것이 앞뒤 어느 쪽으로 갔는지, 답 없이 얼마나 넣었는지는 모른다.
    expect(run(inCell(2, 1, 2, 3), paste, to(4, 2))).toBeNull();
    expect(run(at(2, 3), paste)).toBeNull();
    const erase: EditCmd = { kind: 'DeleteRange', from: at(2, 1), to: at(3, 2) };
    expect(followAll(at(3, 4), [erase, paste], to(3, 6))).toEqual(at(3, 8));
    expect(followTable({ section: 0, para: 5, cell: [], control: 0 }, [erase, paste], to(3, 6))).toEqual({ section: 0, para: 5, cell: [], control: 0 });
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
    expect(shiftRef(ref, { at: pic, delta: 1 })).toEqual({ ...ref, control: 2 });
    expect(shiftRef(ref, { at: pic, delta: -1 })).toBeNull();
    // 표 칸 안의 그림은 그 칸 문단의 것만 민다.
    const inner = { section: 0, para: 4, cell: [{ control: 0, cell: 0, para: 0 }], control: 0 };
    expect(shiftRef(ref, { at: inner, delta: 1 })).toEqual(ref);
    expect(shiftRef(inner, { at: { ...pic, control: 0 }, delta: 1 })).toEqual({ ...inner, cell: [{ control: 1, cell: 0, para: 0 }] });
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

describe('쪽 번호·머리말·감추기가 미는 컨트롤 순번', () => {
  const inside = (control: number, para = 0): TextPos => ({ section: 0, para, offset: 1, cell: [{ control, cell: 2, para: 0 }] });
  const put = (control: number, delta: 1 | -1) => ({ at: { section: 0, para: 0, cell: [], control }, delta });
  const answer = (...shifts: ReturnType<typeof put>[]) => ({ picture: null, ...(shifts.length > 0 ? { shifts } : {}) }) as unknown as EditResult;
  const cmds: EditCmd[] = [
    { kind: 'SetPageNumber', section: 0, pos: 5, style: 0, dash: false },
    { kind: 'MakeZone', page: 0, which: 'header' },
    { kind: 'DropZone', at: inside(1) },
    { kind: 'SplitOddEven', at: inside(1), on: true },
    { kind: 'HideOnFirst', section: 0, which: 'header', on: true },
  ];

  it('답에 실린 차례대로 밀고, 다른 문단과 본문 글은 그대로다', () => {
    for (const c of cmds) {
      expect(follow(inside(2), c, answer(put(1, 1)))).toEqual(inside(3));
      expect(follow(inside(2), c, answer(put(0, -1), put(0, 1), put(0, 1)))).toEqual(inside(3));
      expect(follow(inside(2), c, answer(put(2, -1)))).toBeNull();
      expect(follow(inside(2, 1), c, answer(put(1, 1)))).toEqual(inside(2, 1));
      expect(follow(at(0, 1), c, answer(put(1, 1)))).toEqual(at(0, 1));
      // 민 것이 없으면 답에 키가 없다.
      expect(follow(inside(2), c, answer())).toEqual(inside(2));
    }
  });

  it('답을 모르면(묶음) 표 안의 자리는 모른다', () => {
    for (const c of cmds) {
      expect(follow(inside(2), c, null)).toBeNull();
      expect(follow(at(0, 1), c, null)).toEqual(at(0, 1));
    }
  });

  it('메모가 걸린 글을 빈 글로 바꾼 답도 뒤에 달린 것의 순번을 당긴다', () => {
    const erase = (start: TextPos): EditCmd => ({ kind: 'ReplaceRange', start, end: { ...start, offset: 2 }, text: '', expect: '낱말' });
    expect(follow(inside(2), erase(at(0, 0)), answer(put(0, -1)))).toEqual(inside(1));
    expect(follow(inside(2, 1), erase(at(0, 0)), answer(put(0, -1)))).toEqual(inside(2, 1));
    expect(follow(at(0, 4), erase(at(0, 0)), answer(put(0, -1)))).toEqual(at(0, 2));
    // 메모가 없었으면 답에 키가 없고, 칸 안의 글은 그대로다.
    expect(follow(inside(2), erase(at(0, 0)), answer())).toEqual(inside(2));
  });

  it('지킨 커서의 답은 이미 맞춘 자리라 두 번 옮기지 않는다', async () => {
    const { fake, ed } = await below();
    const shifts = [put(0, -1)];
    const caret = { ...ed.caret!, pos: { ...ed.caret!.pos, cell: [{ control: 1, cell: 3, para: 0 }] } };
    const told: number[] = [];
    ed.onShift = (s) => told.push(s.delta);
    const { docEdit } = fake;
    fake.docEdit = async (...a) => ({ ...(await docEdit.apply(fake, a)), caret, heldCaret: true, shifts });
    const cmd: EditCmd = { kind: 'ReplaceRange', start: at(10, 0), end: at(10, 1), text: '', expect: '표' };
    await ed.applyBatch([cmd], 'everywhere');
    expect([ed.caret?.pos, told]).toEqual([caret.pos, [-1]]);
    ed.dispose();
  });

  /** 첫 문단에 달린 두 표 가운데 아래 표의 첫 칸에 커서를 둔 세션. */
  async function below() {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addFrontTablesSample('a.hwp');
    const ed = new EditorSession(fake, docId, () => {});
    await ed.caretAt({ section: 0, para: 0, offset: 1, cell: [{ control: 1, cell: 0, para: 0 }] });
    const texts = () => fake.tableRefs(docId).map((t) => fake.tableState(docId, t).cells.map((c) => c.text).join(''));
    return { fake, docId, ed, texts };
  }

  it('넣기·되돌리기·다시 하기가 민 것을 고른 그림과 칸을 쥔 쪽에 알리고, 지킨 자리도 옮긴다', async () => {
    const { ed } = await below();
    const told: number[] = [];
    const sent: string[] = [];
    ed.onShift = (s) => told.push(s.delta);
    ed.onSent = (c) => sent.push(c[0].kind);
    const kept = ed.follow(ed.caret!.pos);
    await ed.applyBatch([cmds[0]]);
    expect([ed.caret?.pos.cell[0].control, kept.at()?.cell[0].control]).toEqual([2, 2]);
    const once = told.length;
    expect(once).toBeGreaterThan(0);
    // 표에 한 일은 순번을 민 것뿐이다: 두 번 밀지 않게 하나로만 알린다.
    expect(sent).toEqual([]);
    ed.dispatch({ kind: 'undo' });
    await ed.idle();
    expect([ed.caret?.pos.cell[0].control, told.length]).toEqual([1, once * 2]);
    ed.dispatch({ kind: 'redo' });
    await ed.idle();
    expect([ed.caret?.pos.cell[0].control, told.length]).toEqual([2, once * 3]);
    ed.dispose();
  });

  it('쪽 번호를 넣고 탭을 떠나도 뒤에 친 글은 커서가 있던 칸에 들어간다', async () => {
    const { docId, ed, texts } = await below();
    void ed.applyBatch([cmds[0]]);
    ed.dispatch({ kind: 'type', text: 'a' });
    ed.dispose();
    await drained(docId);
    expect(texts()).toEqual(['가나다라', '1a234']);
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

  // 핵심부는 누름틀 안에 붙인 줄을 나누지 않고 잇는다(값은 한 문단이다). 답의 `ran`이 정말 한 명령이다.
  it.each([
    ['가\n나\n다', ['가', ' ', '나', ' ', '다'], 2],
    ['값\n', ['값', ''], undefined],
  ])('누름틀에 붙인 여러 줄(%j)은 아래쪽 자리를 밀지 않는다', async (text, pieces, joined) => {
    const fake = new FakeBackend({ clock: () => 0 });
    const { docId } = fake.addEditable('a.hwp', ['성명: ', '시험 하나', '시험 둘', '시험 셋']);
    const ed = new EditorSession(fake, docId, () => {});
    const real = fake.docEdit.bind(fake);
    let offset = 4;
    const ran = pieces.map((t): EditCmd => ({ kind: 'InsertText', at: at(0, (offset += t.length) - t.length), text: t }));
    vi.spyOn(fake, 'docEdit').mockImplementationOnce(async (id) => ({ ...(await real(id, ran)), ...(joined ? { joined } : {}), ran }));
    // 늦게 들어올 그림의 자리, 바꾸기에서 뺀 곳, 고른 표.
    const kept = ed.follow(at(2, 1));
    const find = new FindSession(fake, docId, () => null, undefined, (pos) => ed.follow(pos));
    find.setInput('"시험" "검사');
    await vi.waitFor(() => expect(find.result?.total).toBe(3));
    find.toggle(1);
    const table = { section: 0, para: 3, cell: [], control: 0 };
    let moved: unknown;
    ed.onSent = (cmds, r) => (moved = followTable(table, cmds, r));
    await ed.caretAt(at(0, 4));
    ed.dispatch({ kind: 'paste', text });
    await ed.idle();
    expect(fake.textOf(docId)).toEqual([`성명: ${pieces.join('')}`, '시험 하나', '시험 둘', '시험 셋']);
    expect([kept.at(), moved]).toEqual([at(2, 1), table]);
    const { revision } = await fake.docFind(docId, '시험');
    find.docChanged(revision);
    await vi.waitFor(() => expect(find.result?.revision).toBe(revision));
    expect([[...find.excluded], find.freed]).toEqual([[1], 0]);
    find.dispose();
    ed.dispose();
  });
});
