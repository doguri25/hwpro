import { describe, expect, it } from 'vitest';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, EditResult, TextPos } from '../protocol';
import { EditorSession } from './editor.svelte';
import { follow, followAll } from './follow';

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
    expect(run(at(3, 0), { kind: 'PageBreak', at: at(3, 0), on: true }, { skipped: 1 })).toEqual(at(4, 0));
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
