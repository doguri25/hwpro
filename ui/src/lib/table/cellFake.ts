// 시험용 백엔드(FakeBackend)의 표 칸 글: 칸 글은 글 하나이고 줄바꿈이 문단을 나눈다. 칸 안 글 명령과 글 읽기만 흉내 낸다.
import type { EditCmd, TextPos } from '../protocol';

type CellCmd = Extract<EditCmd, { kind: 'InsertText' | 'SplitParagraph' | 'DeleteRange' }>;

/** 표 칸 안의 글 명령이면 그 처음 자리. 아니면 null. */
export function cellCmdAt(c: EditCmd): TextPos | null {
  const at = c.kind === 'InsertText' || c.kind === 'SplitParagraph' ? c.at : c.kind === 'DeleteRange' ? c.from : null;
  return at && at.cell.length > 0 ? at : null;
}

/** 칸 글 안의 자리(글자 번호). 자리가 틀리면 -1. */
function indexOf(text: string, p: TextPos): number {
  const paras = text.split('\n').map((s) => Array.from(s));
  const para = p.cell[p.cell.length - 1]?.para ?? 0;
  if (!paras[para] || p.offset < 0 || p.offset > paras[para].length) return -1;
  return paras.slice(0, para).reduce((n, s) => n + s.length + 1, 0) + p.offset;
}

/** 칸 글의 `from`부터 `to`까지. 자리가 틀리면 null. */
export function cellSlice(text: string, from: TextPos, to: TextPos): string | null {
  const [a, b] = [indexOf(text, from), indexOf(text, to)];
  return a < 0 || b < a ? null : Array.from(text).slice(a, b).join('');
}

/** 칸 글에 명령 하나. 자리나 글이 틀리면(제어 글자) null. */
export function editCell(text: string, c: CellCmd): { text: string; caret: TextPos } | null {
  const at = c.kind === 'DeleteRange' ? c.from : c.at;
  const a = indexOf(text, at);
  const b = c.kind === 'DeleteRange' ? indexOf(text, c.to) : a;
  if (a < 0 || b < a || (c.kind === 'InsertText' && /[\u0000-\u0008\u000a-\u001f\u007f-\u009f]/.test(c.text))) return null;
  const put = c.kind === 'InsertText' ? c.text : c.kind === 'SplitParagraph' ? '\n' : '';
  const ch = Array.from(text);
  const last = at.cell[at.cell.length - 1];
  const caret: TextPos =
    c.kind === 'SplitParagraph'
      ? { ...at, offset: 0, cell: [...at.cell.slice(0, -1), { ...last, para: last.para + 1 }] }
      : { ...at, offset: at.offset + Array.from(put).length };
  return { text: ch.slice(0, a).join('') + put + ch.slice(b).join(''), caret };
}
