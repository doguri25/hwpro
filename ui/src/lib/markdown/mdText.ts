// 마크다운 문서에서 고침이 거절됐을 때 사용자에게 보이는 한 줄.
import type { ErrorCode } from '../protocol';

export const MD_TEXT = {
  locked: '이 부분은 보기만 할 수 있습니다(표·코드 등).',
  unsupported: '마크다운으로 적을 수 없는 서식입니다.',
} as const;

/** 마크다운 문서의 거절 코드에 맞는 글. 이 문서에서 특별히 말할 것이 없는 코드면 null(핵심부 문구를 그대로 쓴다). */
export function mdRejectText(code: ErrorCode): string | null {
  if (code === 'PART_LOCKED') return MD_TEXT.locked;
  if (code === 'MD_EDIT_UNSUPPORTED') return MD_TEXT.unsupported;
  return null;
}
