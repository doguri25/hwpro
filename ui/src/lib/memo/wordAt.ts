// 커서가 닿은 낱말의 범위(`/메모 내용`을 고르지 않고 칠 때). 낱말의 경계는 핵심부의 낱말 옮기기(Ctrl+←·→)를 그대로 쓴다.
import type { DocId, Motion, Moved, TextPos } from '../protocol';

export interface WordBackend {
  docMove(docId: DocId, pos: TextPos, motion: Motion, preferredX: number | null, side?: number): Promise<Moved>;
  docText(docId: DocId, from: TextPos, to: TextPos): Promise<string>;
}

export interface TextRange { start: TextPos; end: TextPos }

const samePara = (a: TextPos, b: TextPos) => JSON.stringify({ ...a, offset: 0 }) === JSON.stringify({ ...b, offset: 0 });

/**
 * `pos`가 안이거나 끝에 선 낱말, 아니면 거기서 시작하는 낱말, 아니면 부호 바로 앞의 낱말("문단.|"). 글자나 숫자가 든 것만 낱말이다.
 * 없으면 null. 문단을 넘지 않는다. `side`: 커서가 각주 번호의 뒤면 그 번호(`Caret.after`). 그때는 번호 뒤에서 시작하는 낱말이 먼저다.
 */
export async function wordAt(backend: WordBackend, docId: DocId, pos: TextPos, side?: number): Promise<TextRange | null> {
  const move = async (from: TextPos, motion: Motion, side?: number) => {
    const to = (await backend.docMove(docId, from, motion, null, ...(side === undefined ? [] : [side]))).pos;
    return samePara(to, pos) ? to : null;
  };
  /** `start`에서 시작하는 묶음(뒤 빈칸은 뺀다). */
  const from = async (start: TextPos, number?: number) => {
    const next = await move(start, 'wordRight', number);
    if (!next || next.offset <= start.offset) return null;
    const text = (await backend.docText(docId, start, next)).trimEnd();
    if (text === '' || /^\s/.test(text)) return null;
    return { start, end: { ...start, offset: start.offset + [...text].length }, word: /[\p{L}\p{N}]/u.test(text) };
  };
  const range = (w: { start: TextPos; end: TextPos }) => ({ start: w.start, end: w.end });

  if (side !== undefined) {
    const w = await from(pos, side);
    if (w?.word) return range(w);
  }
  const left = pos.offset > 0 ? await move(pos, 'wordLeft') : null;
  const before = left && (await from(left));
  if (before?.word && before.end.offset >= pos.offset) return range(before);
  const after = await from(pos);
  if (after?.word) return range(after);
  if (!left || !before || before.word || before.end.offset < pos.offset || left.offset === 0) return null;
  const further = await move(left, 'wordLeft');
  const w = further && (await from(further));
  return w?.word && w.end.offset >= left.offset ? range(w) : null;
}
