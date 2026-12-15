// 무대 뒤에 깔리는 큰 글자: 왼쪽 위에 문서 이름 앞 5글자(세로), 오른쪽 아래에 "쪽/전체".
import type { Glyph } from './Stage.svelte';

const NAME_CHARS = 5;

/** 이름에서 확장자(마지막 `.영숫자 1~5자`)와 공백을 빼고 앞 5글자. 남는 글자가 없으면 ''. */
function nameGlyphText(name: string): string {
  const stem = name.replace(/\.[A-Za-z0-9]{1,5}$/, '').replace(/\s+/g, '');
  return [...stem].slice(0, NAME_CHARS).join('');
}

// 전체 쪽 수의 자릿수로 크기를 정한다(쪽을 넘겨도 글자 크기가 흔들리지 않게). 시안의 "1/3"이 246.
function pageSize(total: number): number {
  const digits = String(Math.max(1, Math.trunc(total))).length;
  if (digits <= 1) return 246;
  if (digits === 2) return 200;
  if (digits === 3) return 150;
  return 116;
}

/** `page`는 화면에 보이는 쪽 번호(1부터). */
export function stageGlyphs(docName: string | null, page: number, total: number): Glyph[] {
  const out: Glyph[] = [];
  const text = docName ? nameGlyphText(docName) : '';
  if (text) out.push({ text, size: 205, left: -105, top: -110, vertical: true, lineHeight: 172 });
  out.push({ text: `${page}/${total}`, size: pageSize(total), right: 36, bottom: -2 });
  return out;
}
