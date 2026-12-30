// 양식 채우기(`/채우기`)의 화면 글.
import { AI_TEXT, aiErrorText } from '../ai/aiText';
import type { ErrorCode } from '../protocol';

const num = (n: number) => n.toLocaleString('en-US');
const some = (names: readonly string[]) => names.slice(0, 5).map((n) => `'${n}'`).join(', ') + (names.length > 5 ? ` 등 ${num(names.length)}가지` : '');

export const FORM_TEXT = {
  commandName: '채우기',
  commandAlias: '양식',
  commandHint: '양식의 빈칸을 적어 둔 자료로 채우기',
  noDoc: '채울 양식을 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
  none: '이 문서에서 이름이 있는 빈칸을 찾지 못했습니다.',
  noneLocked: '이 문서의 빈칸은 모두 잠겨 있어 채울 수 없습니다.',
  failed: '빈칸을 찾지 못했습니다. 다시 한번 해 보세요.',
  title: '양식 채우기',
  /** 카드 머리의 수: 넣을 곳과 모든 빈칸. */
  count: (on: number, all: number) => `빈칸 ${num(all)}곳 가운데 ${num(on)}곳`,
  source: '채울 내용',
  sourceHint: '적거나 붙여 넣으세요.\n성명: 홍길동\n연락처: 010-0000-0000',
  list: '빈칸',
  pick: (name: string) => `${name} 넣기`,
  /** AI가 찾은 값의 딱지. */
  ai: 'AI',
  check: 'AI, 확인 필요',
  /** 직접 적은 값이 자료의 값과 다르다. */
  theirs: (value: string) => `자료에는 ${[...value].length > 24 ? `${[...value].slice(0, 24).join('')}…` : value}`,
  unclear: (names: readonly string[]) => `같은 이름의 빈칸이 여럿이라 비워 두었습니다: ${some(names)}. 아래에서 직접 적어 주세요.`,
  spare: (names: readonly string[]) => `문서에 없는 이름: ${some(names)}`,
  over: (n: number) => `목록의 줄이 모자라 넣지 못한 값이 ${num(n)}개 있습니다. 표에 줄을 더 넣으면 채울 수 있습니다.`,
  locked: (n: number) => `잠긴 빈칸 ${num(n)}곳은 뺐습니다.`,
  capped: (n: number) => `앞에서부터 ${num(n)}곳까지만 보입니다.`,
  put: (n: number) => (n > 0 ? `${num(n)}곳 넣기` : '넣기'),
  ask: 'AI로 나머지 찾기',
  again: 'AI로 다시 찾기',
  help: 'Enter 다음 빈칸 · Esc 닫기',
  /** 넣은 뒤의 알림. */
  done: (n: number) => `${num(n)}곳을 채웠습니다. Ctrl+Z로 되돌릴 수 있습니다.`,
  stale: '문서가 바뀌어 빈칸을 다시 찾았습니다. 살펴보고 다시 넣어 주세요.',
  tooLong: '채울 내용이 너무 깁니다(20,000자까지).',
  // ---- AI로 나머지 찾기 ----
  waiting: 'AI가 값을 찾고 있습니다. Esc로 그만둘 수 있습니다.',
  busy: '다른 문서의 빈칸을 찾고 있습니다. 끝난 뒤에 다시 해 주세요.',
  cancelled: AI_TEXT.cancelled,
  blank: '남은 빈칸이 없습니다.',
  notDone: '값을 찾지 못했습니다. 다시 해 주세요.',
  /** 카드를 보고 있지 않을 때 답이 왔다. */
  arrived: 'AI가 값을 찾았습니다. /채우기를 치면 볼 수 있습니다.',
  /** 답을 기다리는 사이 채울 내용이 바뀌었다. */
  changed: '채울 내용이 바뀌어 AI의 답을 쓰지 않았습니다. 다시 찾아 주세요.',
  /** AI가 찾은 값의 수와, 그 가운데 자료에 적힌 그대로가 아니라 골라 두지 않은 수, 자료와 맞지 않아(자료에 없는 숫자 따위) 버린 수. */
  found: (n: number, unsure: number, dropped: number) =>
    n === 0
      ? dropped > 0
        ? `AI가 찾은 값 ${num(dropped)}개는 자료와 맞지 않아 뺐습니다.`
        : 'AI가 자료에서 더 찾은 값이 없습니다.'
      : [
          `AI가 ${num(n)}곳의 값을 찾았습니다.`,
          unsure > 0 ? `자료와 글자가 다르거나 낱말의 일부만 옮긴 ${num(unsure)}곳은 골라 두지 않았습니다. 맞으면 골라 주세요.` : '',
          dropped > 0 ? `자료와 맞지 않는 값 ${num(dropped)}개는 뺐습니다.` : '',
        ]
          .filter(Boolean)
          .join(' '),
  sendSize: (blanks: number, chars: number, masked: number) => [`빈칸 ${num(blanks)}곳`, `${num(chars)}자`, masked ? `가림 ${num(masked)}곳` : ''].filter(Boolean).join(' · '),
  /** 보내는 내용 카드. */
  sendWhy: '빈칸의 이름과 채울 내용만 보냅니다. 문서의 다른 글은 보내지 않습니다.',
  sendAsk: '채울 내용',
} as const;

const FORM_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  AI_TOO_LONG: FORM_TEXT.tooLong,
  AI_BUSY: '앞서 보낸 것이 아직 끝나지 않았습니다. 잠시 뒤 다시 해 주세요.',
  AI_OFFLINE: 'AI에 연결하지 못했습니다. 인터넷 연결을 확인하거나 잠시 뒤 다시 해 주세요. 문서는 그대로입니다.',
  AI_TIMEOUT: 'AI 답이 너무 늦어 그만두었습니다. 잠시 뒤 다시 해 주세요. 문서는 그대로입니다.',
  AI_REFUSED: 'AI가 값을 찾지 못했습니다. 잠시 뒤 다시 해 주세요. 계속되면 Claude 콘솔에서 사용 한도와 키 설정을 확인해 주세요. 문서는 그대로입니다.',
  AI_STALE: '문서가 바뀌어 보내지 않았습니다. 다시 해 주세요.',
};

export const formErrorText = (code: ErrorCode, message: string): string => FORM_ERROR_TEXT[code] ?? aiErrorText(code, message);
