// 클립보드 글 다루기. 붙인 줄바꿈은 모두 \n으로 맞춘다(문단 나누기는 textCmds가 한다).
import type { TextPos } from '../protocol';

export function normalizeNewlines(text: string): string {
  return text.replace(/\r\n?/g, '\n');
}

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
