// 말로 고치기(첫 바퀴 D3)의 화면 글. 사용자 말로: 무엇이 잘못됐고 어떻게 하면 되는지.
import type { ErrorCode } from '../protocol';

export const AI_TEXT = {
  /** 처리 중 한 줄 알림. */
  asking: 'AI가 고칠 곳을 찾고 있습니다…',
  /** 선택 없이 적었다(보내지 않는다). */
  noSelection: '고칠 곳을 선택하고 다시 적어 주세요.',
  /** 요청 중 Esc. */
  cancelled: '그만두었습니다',
  /** 요청 중(또는 카드를 띄운 뒤) 문서가 바뀌었다. */
  stale: '문서가 바뀌어 제안을 버렸습니다',
  /** 바꿀 곳이 없는 답. */
  nothing: 'AI가 바꿀 곳을 찾지 못했습니다. 요청을 조금 바꿔 다시 적어 주세요.',
  /** 반영한 뒤. */
  applied: (n: number) => (n === 1 ? 'AI 제안을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.' : `AI 제안 ${n}곳을 반영했습니다. Ctrl+Z로 되돌릴 수 있습니다.`),
  /** 제안 카드. */
  cardLabel: 'AI 제안',
  cardTitle: (n: number) => (n === 1 ? '이렇게 고칠까요?' : `${n}곳을 이렇게 고칠까요?`),
  before: '고치기 전',
  after: '고친 뒤',
} as const;

/** AI 오류 코드의 한 줄. 여기 없는 코드는 핵심부 문구를 그대로 쓴다. */
export const AI_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  AI_NO_KEY: '/설정에서 API 키를 넣으면 AI가 도와줍니다.',
  AI_KEY_INVALID: 'API 키가 맞지 않습니다. /설정에서 키를 다시 넣어 주세요.',
  AI_OFFLINE: 'AI에 연결하지 못했습니다. 인터넷 연결을 확인하거나 잠시 뒤 다시 적어 주세요. 문서는 그대로입니다.',
  AI_LIMIT: 'AI 사용 한도에 닿았습니다. 잠시 뒤 다시 적어 주세요. 계속되면 Claude 콘솔에서 한도와 잔액을 확인해 주세요. 문서는 그대로입니다.',
  AI_TIMEOUT: 'AI 답이 너무 늦어 그만두었습니다. 잠시 뒤 다시 적어 주세요. 문서는 그대로입니다.',
  AI_REFUSED: 'AI가 이 요청을 처리하지 못했습니다. 요청을 바꿔 다시 적어 주세요. 문서는 그대로입니다.',
  AI_NOT_FOUND: 'AI 제안을 문서에서 찾지 못했습니다. 고칠 곳을 다시 선택하고 적어 주세요.',
  // 보내기 전에 핵심부가 거른 것: 고른 글이 모두 잠겼다.
  PART_LOCKED: '고른 곳은 원본 서식을 지키려고 잠겨 있어 고칠 수 없습니다. 다른 곳을 선택해 주세요.',
  AI_STALE: AI_TEXT.stale,
  AI_CANCELLED: AI_TEXT.cancelled,
};

/** 오류를 알림 글로. */
export function aiErrorText(code: ErrorCode, message: string): string {
  return AI_ERROR_TEXT[code] ?? message;
}
