// 받은 공문의 기한과 할 일(`/공문`)의 화면 글.
import { AI_TEXT, aiErrorText } from '../ai/aiText';
import type { ErrorCode } from '../protocol';

const num = (n: number) => n.toLocaleString('en-US');
const WROTE = 'AI가 적었습니다. 맞는지 문서에서 확인하세요.';
const UNSEEN = '본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등)은 살피지 않았습니다.';

export const BRIEF_TEXT = {
  commandName: '공문',
  commandHint: '받은 문서에서 기한과 할 일 찾기',
  noDoc: '기한을 찾을 문서를 먼저 여세요.',
  none: '이 문서에서 기한을 찾지 못했습니다.',
  unseen: UNSEEN,
  /** `asks`: AI가 정리한 할 일의 수. 아직 정리하지 않았으면 없다. */
  title: (n: number, asks = 0) =>
    [n > 0 ? `기한 ${num(n)}곳` : '', asks > 0 ? `할 일 ${num(asks)}가지` : ''].filter(Boolean).join(' / ') || '기한은 찾지 못했습니다',
  look: '기한인지 살펴볼 날짜',
  capped: (n: number) => `기한을 먼저 담아 모두 ${num(n)}곳까지만 보입니다. 빠진 날짜가 있습니다.`,
  help: '↑↓ 옮기기 · Enter 그 자리로 · Esc 닫기',
  failed: '기한을 찾지 못했습니다. 다시 한번 해 보세요.',
  // ---- AI로 할 일 정리하기 ----
  ask: 'AI로 할 일 정리하기',
  again: 'AI로 다시 정리하기',
  waiting: '할 일을 정리하고 있습니다. Esc로 그만둘 수 있습니다.',
  /** 앞의 문서가 답을 기다리는데 다른 문서에서 또 눌렀다. */
  busy: '다른 문서의 할 일을 정리하고 있습니다. 끝난 뒤에 다시 해 주세요.',
  cancelled: AI_TEXT.cancelled,
  /** 카드를 보고 있지 않을 때 답이 왔다. */
  arrived: '할 일을 정리했습니다. /공문을 치면 볼 수 있습니다.',
  done: (n: number) => (n > 0 ? `할 일 ${num(n)}가지를 정리했습니다.` : BRIEF_TEXT.nothing),
  nothing: '이 문서에서 할 일을 찾지 못했습니다.',
  blank: '정리할 글이 없습니다.',
  notDone: '할 일을 정리하지 못했습니다. 다시 해 주세요.',
  what: '할 일',
  who: '담당',
  where: '낼 곳',
  /** 규칙이 찾지 못한 날짜라 AI의 말만 믿을 수 없다. 글은 문서에 있는 그대로다. */
  picked: 'AI가 고른 기한',
  other: '문서에 있는 다른 기한',
  /** 문서를 고친 뒤 규칙의 기한에서 떨어진 할 일. 적힌 날짜와 글은 답을 받을 때의 것이다. */
  before: '문서가 바뀌기 전의 기한',
  ungrounded: '문서에서 근거를 찾지 못했습니다. 직접 확인하세요.',
  /** 요지의 딱지. 바로 위의 보낸 곳과 제목은 문서에서 잘라 낸 글이라 딱지가 없다. */
  gist: 'AI 요약',
  /** 무엇이 AI가 적은 글인가. 할 일이 없으면 `nothing` 뒤에 온다. */
  written: (asks: number, gist: boolean) => (asks === 0 ? `${BRIEF_TEXT.nothing}${gist ? ` 요약은 ${WROTE}` : ''}` : `${gist ? '요약과 할 일은' : '할 일은'} ${WROTE}`),
  more: (n: number) => `할 일이 많아 앞의 것만 담았습니다. ${num(n)}가지가 더 있습니다.`,
  changed: '요약한 뒤 문서가 바뀌었습니다.',
  lost: '이 글은 고쳤거나 지워져 찾을 수 없습니다.',
} as const;

/** AI 오류의 한 줄. 여기 없는 코드(키, 끈 문서 따위)는 말로 고치기와 같은 글을 쓴다. */
const BRIEF_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  AI_TOO_LONG: '문서가 길어 한 번에 요약할 수 없습니다(60,000자까지).',
  AI_OFFLINE: 'AI에 연결하지 못했습니다. 인터넷 연결을 확인하거나 잠시 뒤 다시 정리해 주세요. 문서는 그대로입니다.',
  AI_LIMIT: 'AI 사용 한도에 닿았습니다. 잠시 뒤 다시 정리해 주세요. 계속되면 Claude 콘솔에서 한도와 잔액을 확인해 주세요. 문서는 그대로입니다.',
  AI_TIMEOUT: 'AI 답이 너무 늦어 그만두었습니다. 잠시 뒤 다시 정리해 주세요. 문서는 그대로입니다.',
  AI_REFUSED: 'AI가 이 문서를 정리하지 못했습니다. 잠시 뒤 다시 정리해 주세요. 계속되면 Claude 콘솔에서 사용 한도와 키 설정을 확인해 주세요. 문서는 그대로입니다.',
  AI_STALE: '문서가 바뀌어 보내지 않았습니다. 다시 정리해 주세요.',
};

export const briefErrorText = (code: ErrorCode, message: string): string => BRIEF_ERROR_TEXT[code] ?? aiErrorText(code, message);
