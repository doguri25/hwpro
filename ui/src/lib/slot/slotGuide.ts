import type { Caret } from '../protocol';

/** 커서가 선 채울 곳의 안내문이 글과 겹쳐 종이에서 빠졌으면 그 안내문, 아니면 빈 글. 핵심부(`engine/slot_mark.rs`)가 쪽 그림에 적어 둔다. */
export function guideAt(svg: Element | undefined, caret: Caret | null): string {
  if (!svg || !caret || (caret.zone && caret.zone !== 'textBox')) return '';
  const { section, para, offset, cell } = caret.pos;
  const at = [section, para, offset, ...cell.map((c) => `${c.control}.${c.cell}.${c.para}`)].join('/');
  return svg.querySelector(`[data-rhwp-slot="${at}"] > title`)?.textContent ?? '';
}
