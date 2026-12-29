// 클립보드 글 다루기. 붙인 줄바꿈은 모두 \n으로 맞춘다(문단 나누기는 textCmds가 한다).
import type { CellsCopy, RichCopy, Selection, TextPos } from '../protocol';
import type { Intent } from './intentQueue';

export function normalizeNewlines(text: string): string {
  return text.replace(/\r\n?/g, '\n');
}

/** 운영체제 클립보드의 답을 기다리는 한도. */
export const CLIP_WAIT_MS = 15_000;

/**
 * 클립보드의 답(`p`)을 한도까지만 기다린다. 넘으면 던진다. 붙여넣기는 줄을 붙든 채 글을 기다리므로, 답이 영영 오지 않으면 뒤에
 * 친 글도 저장도 닫기도 멈춘다.
 */
export function inTime<T>(p: Promise<T>, ms = CLIP_WAIT_MS): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('클립보드가 답하지 않습니다.')), ms);
    p.then(resolve, reject).finally(() => clearTimeout(timer));
  });
}

/** 이 앱이 복사한 글과, 그것이 표의 칸이었는지. */
export interface Copied {
  text: string;
  cells: boolean;
  /** 핵심부가 이 글의 모양까지 기억한 것(기억하지 못했으면 null). 편집 화면의 글을 복사한 때만 있다. */
  rich?: Promise<RichCopy | null>;
  /** 핵심부가 이 칸들을 모양째 기억한 것(기억하지 못했으면 null). 표의 칸을 복사한 때만 있다. */
  looks?: Promise<CellsCopy | null>;
}
/** 우분투의 웹뷰(WebKitGTK)가 클립보드에 쓴 글: 묶음 빈칸(U+00A0)을 보통 빈칸으로 바꾼다. */
export const folded = (s: string): string => s.replace(/\u00a0/g, ' ');
/** 클립보드에서 읽은 `text`가 이 앱의 복사 가운데 어느 것인가. 그대로 같은 것이 먼저고, 없을 때만 묶음 빈칸이 바뀐 것으로 견준다. */
export function copyOf(text: string, copies: readonly (Copied | null)[]): Copied | null {
  return copies.find((c) => c?.text === text) ?? copies.find((c) => c && folded(c.text) === text) ?? null;
}
/** 늦게 온 붙일 글: 클립보드에서 읽은 글이거나 이 앱의 앞선 복사(무엇을 복사했는지도 안다). */
export type Late = string | Copied | null;
export const textOf = (t: Late): string | null => (t === null || typeof t === 'string' ? t : t.text);
/** 제 차례에 얻을 붙일 글. 함수면 그 차례에 부른다. */
export type Later = Promise<Late> | (() => Promise<Late>);
export const due = (later: Later): Promise<Late> => (typeof later === 'function' ? later() : later);

/** paste 사건의 일반 글. clipboardData가 없으면 빈 글. */
export function clipboardText(e: ClipboardEvent): string {
  return normalizeNewlines(e.clipboardData?.getData('text/plain') ?? '');
}

function before(a: TextPos, b: TextPos): boolean {
  if (a.para !== b.para) return a.para < b.para;
  const n = Math.min(a.cell.length, b.cell.length);
  for (let i = 0; i < n; i++) {
    const x = a.cell[i];
    const y = b.cell[i];
    if (x.control !== y.control) return x.control < y.control;
    if (x.cell !== y.cell) return x.cell < y.cell;
    if (x.para !== y.para) return x.para < y.para;
  }
  if (a.cell.length !== b.cell.length) return a.cell.length < b.cell.length;
  return a.offset <= b.offset;
}

/** 같은 컨테이너 안 두 위치를 앞뒤 순서로. */
export function orderedRange(a: TextPos, b: TextPos): { from: TextPos; to: TextPos } {
  return before(a, b) ? { from: a, to: b } : { from: b, to: a };
}

/** paste 사건의 그림 파일들. 글(text/plain)이 비지 않으면 글이 먼저이므로 빈 배열. */
export function clipboardPictures(e: ClipboardEvent): File[] {
  const cd = e.clipboardData;
  if (!cd) return [];
  if ((cd.getData('text/plain') ?? '') !== '') return [];
  const out: File[] = [];
  const items = cd.items;
  if (items) {
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (it.kind === 'file' && it.type.toLowerCase().startsWith('image/')) {
        const f = it.getAsFile();
        if (f) out.push(f);
      }
    }
  }
  if (out.length === 0 && cd.files) {
    for (let i = 0; i < cd.files.length; i++) {
      const f = cd.files[i];
      if (f.type.toLowerCase().startsWith('image/')) out.push(f);
    }
  }
  return out;
}

/**
 * 선택 글(`text`, 편집 세션의 `copyText()`)을 `write`로 클립보드에 쓴다. 잘라내기는 쓰기가 끝난 뒤, 그동안 선택이 바뀌지
 * 않았을 때만 지운다. 쓸 글이 없었으면 false. 쓰지 못하면 던지고 지우지 않는다.
 */
export async function writeSelection(
  editor: { readonly selection: Selection | null; dispatch(i: Intent): void },
  text: Promise<string | null>,
  write: (t: string) => Promise<void>,
  cut: boolean,
): Promise<boolean> {
  const t = await text;
  if (t === null) return false;
  const sel = editor.selection;
  await write(t);
  if (cut && sel !== null && editor.selection === sel) editor.dispatch({ kind: 'cut' });
  return true;
}
