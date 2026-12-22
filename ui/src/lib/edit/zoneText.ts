// 머리말·꼬리말에 들어가 고치기(N5 ⑥)의 화면 글귀와, 그 자리를 표 칸과 가르는 함수 하나.
import type { Caret, MarginKind, ZoneInfo } from '../protocol';

/** 커서가 표 칸 안인가. 머리말·꼬리말 자리도 `cell`이 한 걸음 있어 `cell`만으로는 표 칸과 가를 수 없다. */
export const inTableCell = (c: Caret | null | undefined): boolean => !!c && !c.zone && c.pos.cell.length > 0;

export const MARGIN_NAMES: Readonly<Record<MarginKind, string>> = { header: '머리말', footer: '꼬리말' };

export const ZONE_TEXT = {
  /** 명령 목록의 안내. */
  commandHint: '지금 보는 쪽의 것 고치기',
  none: (w: MarginKind) => `이 쪽에는 ${MARGIN_NAMES[w]}이 없습니다. 새로 만들기는 준비 중입니다.`,
  inTable: (w: MarginKind) => `표 안에 놓인 ${MARGIN_NAMES[w]}은 아직 고칠 수 없습니다.`,
  failed: (w: MarginKind) => `${MARGIN_NAMES[w]}에 들어가지 못했습니다. 다시 한번 해 보세요.`,
  // ---- 띠 ----
  apply: { both: '모든 쪽에 똑같이 바뀝니다', odd: '홀수 쪽에 똑같이 바뀝니다', even: '짝수 쪽에 똑같이 바뀝니다' },
  inherited: '앞 구역과 함께 바뀝니다',
  hidden: '이 쪽에서는 감춰져 있습니다',
  locked: (w: MarginKind) => `원본 서식을 지키려고 이 ${MARGIN_NAMES[w]}은 고칠 수 없습니다`,
  later: (w: MarginKind) => `이 구역에는 ${MARGIN_NAMES[w]}이 여럿이라 아직 맨 앞의 것만 고칠 수 있습니다`,
  // ---- 그 안에서 아직 안 되는 일 ----
  table: '머리말·꼬리말에서는 아직 표를 넣거나 고칠 수 없습니다. Esc로 본문에 나온 뒤 하세요.',
  picture: '머리말·꼬리말에는 아직 그림을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  format: '머리말·꼬리말의 글자와 문단 모양은 아직 바꿀 수 없습니다.',
  pageBreak: '머리말·꼬리말에서는 쪽을 나눌 수 없습니다. Esc로 본문에 나온 뒤 나누세요.',
  pageNumber: '머리말·꼬리말에서는 쪽 번호를 바꿀 수 없습니다. Esc로 본문에 나온 뒤 바꾸세요.',
  pageSetup: '머리말·꼬리말에서는 용지를 바꿀 수 없습니다. Esc로 본문에 나온 뒤 바꾸세요.',
  ai: '머리말·꼬리말의 글은 아직 AI로 고칠 수 없습니다.',
  summary: '머리말·꼬리말에는 녹음 글을 넣을 수 없습니다. Esc로 본문에 나온 뒤 넣으세요.',
  // ---- 막는 문서 ----
  grid: '모두 보기에서는 머리말·꼬리말을 고칠 수 없습니다. 쪽을 눌러 돌아간 뒤 고치세요.',
  noDoc: '머리말·꼬리말을 고칠 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
} as const;

/** 띠 한 줄: 무엇에 들어와 있고, 고치면 어디까지 바뀌는가. 고칠 수 없음 > 감춤 > 이어받음 > 적용 쪽 가운데 하나만 말한다. */
export function zoneBandText(z: Pick<ZoneInfo, 'which' | 'apply' | 'inherited' | 'hidden' | 'locked' | 'later'>): string {
  const what = z.later ? ZONE_TEXT.later(z.which) : z.locked ? ZONE_TEXT.locked(z.which) : z.hidden ? ZONE_TEXT.hidden : z.inherited ? ZONE_TEXT.inherited : ZONE_TEXT.apply[z.apply ?? 'both'];
  return `${MARGIN_NAMES[z.which]} · ${what}`;
}
