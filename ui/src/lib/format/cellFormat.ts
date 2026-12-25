// 고른 칸들의 모양: 칸 고르기는 글 선택이 아니므로 지금 값을 칸마다 물어 하나로 합치고, 명령 하나를 칸마다의 명령으로 편다.
import type { Backend, CharMix, DocId, EditCmd, FormatState, ParaMix, TextPos } from '../protocol';

export type CellSpan = { from: TextPos; to: TextPos };

/** 칸 `cell`의 지금 값과, 그 칸에 글자가 있는가. */
export interface CellLook {
  state: FormatState;
  letters: boolean;
}

const same = <T>(a: T, b: T): boolean => a === b || JSON.stringify(a) === JSON.stringify(b);

function mix<T extends object>(list: readonly T[]): T {
  const out = { ...list[0] } as Record<string, unknown>;
  for (const k of Object.keys(out)) if (!list.every((x) => same(x[k as keyof T], list[0][k as keyof T]))) out[k] = null;
  return out as T;
}

/**
 * 칸마다의 값을 하나로. 글자 값은 글자가 있는 칸만, 모두 고칠 수 있는 칸만 센다: 명령이 건너뛰는 칸의 값이 섞이면 켠 것을 다시 끌 수 없다.
 * 고칠 칸이 하나도 없으면(글자가 하나도 없으면) 있는 대로 센다. 칸이 없으면 null.
 */
export function mergeLooks(cells: readonly CellLook[]): FormatState | null {
  if (cells.length === 0) return null;
  const some = (list: readonly CellLook[], ok: (c: CellLook) => boolean) => (list.some(ok) ? list.filter(ok) : list);
  const open = some(cells, (c) => !c.state.locked);
  const lettered = some(open, (c) => c.letters);
  const { shadeRun: _run, penMark: _mark, noStyle: _shut, ...first } = open[0].state;
  return {
    ...first,
    chars: mix<CharMix>(lettered.map((c) => c.state.chars)),
    charsFirst: lettered[0].state.charsFirst,
    paras: mix<ParaMix>(open.map((c) => c.state.paras)),
    style: open.every((c) => c.state.style === first.style) ? first.style : null,
    // 각주를 넣지 못하는 까닭은 커서가 어느 칸에 있어도 같은 것만 말한다.
    noNote: cells.every((c) => c.state.noNote === first.noNote) ? first.noNote : undefined,
    ...(cells.some((c) => c.state.penMark) ? { penMark: true as const } : {}),
    ...(cells.every((c) => c.state.noStyle) ? { noStyle: true as const } : {}),
  };
}

/** 고른 칸들의 지금 값. 못 물으면 null. */
async function cellsState(ask: Pick<Backend, 'docFormat' | 'docText'>, docId: DocId, cells: readonly CellSpan[]): Promise<FormatState | null> {
  const look = async ({ from, to }: CellSpan): Promise<CellLook> => {
    // 끝 문단이 비었으면 온 칸이 빈 문단뿐일 수 있다.
    const letters = !same(from, to) && (to.offset > 0 || /[^\n]/.test(await ask.docText(docId, from, to)));
    return { state: await ask.docFormat(docId, from, to), letters };
  };
  try {
    return mergeLooks(await Promise.all(cells.map(look)));
  } catch {
    return null;
  }
}

/** 모양을 볼 곳: 글 범위(커서면 처음과 끝이 같다)나 고른 칸들. */
export type LookAt = { start: TextPos; end: TextPos } | readonly CellSpan[];

/** 그곳의 지금 값. 명령 목록이 보이는 값과 명령이 켬·끔을 정하는 값이 모두 이것이다. 못 물으면 null. */
export function looksAt(ask: Pick<Backend, 'docFormat' | 'docText'>, docId: DocId, at: LookAt): Promise<FormatState | null> {
  return 'start' in at ? ask.docFormat(docId, at.start, at.end).catch(() => null) : cellsState(ask, docId, at);
}

/** 명령 하나를 고른 칸마다. */
export const toCells = (cmd: EditCmd, cells: readonly CellSpan[]): EditCmd[] => cells.map(({ from, to }) => ({ ...cmd, start: from, end: to }) as EditCmd);

/** 글자 명령이 바꾼 것이 없는데 지금 값은 그 값이 아닌가: 고른 곳에 글자가 없다(빈 칸·빈 문단). */
export function noLetters(cmd: EditCmd, now: FormatState | null): boolean {
  if (cmd.kind !== 'FormatChars' || now === null) return false;
  // 마크다운의 취소선과 줄 안 코드는 글자 값 밖에 있다.
  const vals = { ...now.chars, code: now.code, ...(now.strike === undefined ? {} : { strike: now.strike }) };
  return Object.entries(cmd.props).some(([k, v]) => vals[k as keyof typeof vals] !== v);
}
