// 차례(막대 `/차례`): 넣기와 새로 고치기. 제목을 모으고 쪽 번호를 세는 일은 핵심부가 한다. 마크다운의 차례는 제목으로 가는 링크 목록이고
// 쪽 번호가 없다.

import type { DocFormat, ErrorCode } from '../protocol';

export const TOC_TEXT = {
  name: '차례',
  hint: '제목으로 만들기·새로',
  put: '차례를 넣었습니다. 제목이나 쪽이 달라지면 /차례 새로',
  renewed: '차례를 새로 고쳤습니다.',
  same: '차례가 이미 지금 문서와 같습니다.',
  unreadable: '차례에 담을 수준을 1에서 7까지 적거나, 고치려면 /차례 새로',
  outside: '차례는 본문에만 넣을 수 있습니다. 표나 글상자, 머리말 밖을 누르고 다시 하세요.',
  grid: '모두 보기에서는 차례를 넣을 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  mdPut: '차례를 넣었습니다. 제목이 달라지면 /차례 새로',
  mdDeepest: '마크다운의 차례에는 세 수준까지만 담습니다.',
  mdOutside: '차례는 본문에만 넣을 수 있습니다. 표와 목록 안, 글머리표 목록 바로 옆을 피해 누르고 다시 하세요.',
  mdNoHeadings: '차례에 담을 제목이 없습니다. 줄 처음에 "## "을 치거나 /제목으로 제목을 먼저 만들어 주세요.',
  noDoc: '차례를 넣을 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
} as const;

const RENEW = new Set(['새로', '새로 고침', '새로고침', '새로 고치기', '고치기', '갱신', '업데이트']);

/** `/차례` 뒤의 글. 비었으면 세 수준까지 만들고, 숫자면 그 수준까지, `새로`면 있는 차례를 고친다. 읽을 수 없으면 null. */
export function parseToc(arg: string): { depth?: number; refresh: boolean } | null {
  const t = arg.replace(/\s+/g, ' ').trim();
  if (t === '') return { refresh: false };
  if (RENEW.has(t)) return { refresh: true };
  const m = /^([1-7])\s*(?:수준|단계)?(?:까지)?$/.exec(t);
  return m ? { depth: Number(m[1]), refresh: false } : null;
}

/** 차례를 넣거나 고친 뒤에 할 말. `same`이면 바뀐 것이 없었다. 마크다운에서 셋보다 깊이 물었으면 셋째 수준까지만 담았음을 알린다. */
export function tocSaid(format: DocFormat | null, want: { depth?: number; refresh: boolean }, same: boolean): string {
  const md = format === 'md';
  if (md && (want.depth ?? 0) > 3) return TOC_TEXT.mdDeepest;
  return same ? TOC_TEXT.same : want.refresh ? TOC_TEXT.renewed : md ? TOC_TEXT.mdPut : TOC_TEXT.put;
}

/** 핵심부가 마크다운 문서의 차례를 거절한 까닭 가운데 화면이 바꾸어 말할 것. 그 밖은 null(받은 말을 그대로 알린다). */
export function mdRefusal(code: ErrorCode): string | null {
  return code === 'NOT_EDITABLE' ? TOC_TEXT.mdOutside : code === 'NO_HEADINGS' ? TOC_TEXT.mdNoHeadings : null;
}
