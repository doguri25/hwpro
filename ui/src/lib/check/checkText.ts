// 공문 표기 검사(두 번째 바퀴 K1)의 화면 글. 까닭(`message`)은 핵심부 규칙이 준다.
import type { CheckFinding, CheckRule } from '../protocol';

const num = (n: number) => n.toLocaleString('en-US');

/** 규칙 이름(카드 제목). */
export const RULE_NAME: Record<CheckRule, string> = {
  date: '날짜 표기',
  weekday: '요일',
  time: '시각 표기',
  item: '항목 번호',
  attach: '붙임 표시',
  end: '끝 표시',
};

export const CHECK_TEXT = {
  /** 틀린 곳이 없다. */
  nothing: '고칠 표기를 찾지 못했습니다.',
  noDoc: '먼저 문서를 열어 주세요.',
  /** 카드 위 작은 글: 몇 번째 / 모두 몇 곳. */
  label: (at: number, total: number) => `표기 검사 ${num(at + 1)} / ${num(total)}`,
  before: '고치기 전',
  after: '고친 뒤',
  /** 고친 글이 없는 곳(알리기만). */
  found: '찾은 곳',
  fix: '고치기',
  next: '다음',
  close: '닫기',
  all: '모두 고치기',
  allLabel: (n: number) => `확실한 ${num(n)}곳 모두 고치기`,
  /** 확실하지 않은 곳: "모두 고치기"에 들지 않는다. */
  unsure: '확실하지 않으니 살펴보고 고쳐 주세요.',
  locked: '잠긴 문단이라 고칠 수 없습니다.',
  viewOnly: '보기만 되는 문서라 고칠 수 없습니다.',
  /** 검사한 뒤 문서가 바뀌었다. */
  stale: '문서가 바뀌어 다시 검사했습니다. 확인하고 Enter를 다시 눌러 주세요.',
  /** 마지막 한 곳까지 고쳤다. */
  done: '찾은 곳을 모두 고쳤습니다.',
  /** 문서를 손으로 고쳐 남은 곳이 없어졌다. */
  clean: '고칠 표기가 더 없습니다.',
  fixedAll: (n: number, locked: number, left: number) =>
    `${num(n)}곳을 고쳤습니다. Ctrl+Z로 한 번에 되돌릴 수 있습니다.` +
    (locked > 0 ? ` 잠긴 ${num(locked)}곳은 그대로입니다.` : '') +
    (left > 0 ? ` 남은 ${num(left)}곳은 하나씩 살펴보세요.` : ''),
} as const;

/** 카드의 까닭 줄: 규칙이 준 까닭 + 고칠 수 없거나 확실하지 않은 까닭. */
export function findingNote(f: CheckFinding, editable: boolean): string {
  if (!editable) return `${f.message} ${CHECK_TEXT.viewOnly}`;
  if (f.locked) return `${f.message} ${CHECK_TEXT.locked}`;
  return f.fix !== null && !f.sure ? `${f.message} ${CHECK_TEXT.unsure}` : f.message;
}
