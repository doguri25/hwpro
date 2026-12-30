// 지난 모습(M3g)의 화면 글귀와 시각 글. 계획서 "규약 · 글귀"의 글자 그대로다.

export const HISTORY_TEXT = {
  fanName: '지난 모습',
  originalSheet: '받은 그대로',
  empty: '아직 지난 모습이 없습니다.',
  diffCount: (n: number) => `다른 곳 ${n}`,
  /** 견주는 것은 글뿐이라 같다고만 말하지 않는다. */
  same: '본문 글은 지금과 같습니다. 모양·그림·머리말·각주는 견주지 않습니다.',
  tooMany: '다른 곳이 많습니다.',
  restore: '이 모습으로 돌아가기',
  close: '닫기',
  restored: (label: string) => `${label} 모습으로 돌아갔습니다.`,
  undo: '되돌리기',
  editedSince: '돌아간 뒤 고친 것이 있어 되돌리지 않았습니다. /기록에서 고를 수 있습니다.',
  unreadable: '이 모습은 읽을 수 없습니다.',
  /** 함께 열리는 저장 카드에 남는 까닭. */
  blocked: '파일이 밖에서 바뀌었거나 저장할 수 없는 상태라 돌아가지 않았습니다.',
  saveFailed: '지난 모습을 남기지 못했습니다. 문서는 저장됐습니다.',
  commandName: '기록',
  commandHint: '지난 모습 펼치기',
  source: { typed: '직접 고침', replace: '찾아 바꾸기', restore: '돌아감', revert: '받은 그대로 되돌림', ai: '제안', check: '검사' },
} as const;

const pad2 = (n: number): string => String(n).padStart(2, '0');

/**
 * 시각 글. `atMs`·`nowMs`는 ms, 지역 시간으로 읽는다.
 * 1분 안 '방금'(미래도) · 1시간 안 'N분 전' · 같은 날 '오늘 HH:MM' · 어제 '어제 HH:MM' · 같은 해 'M월 D일' · 다른 해 'YYYY년 M월 D일'.
 * 0번(받은 원본)의 종이 이름은 시각이 아니라 `HISTORY_TEXT.originalSheet`다(부른 쪽이 고른다).
 */
export function timeLabel(atMs: number, nowMs: number): string {
  const diff = nowMs - atMs;
  if (diff < 60_000) return '방금';
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)}분 전`;
  const at = new Date(atMs);
  const now = new Date(nowMs);
  const hhmm = `${pad2(at.getHours())}:${pad2(at.getMinutes())}`;
  const dayOf = (d: Date): number => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((dayOf(now) - dayOf(at)) / 86_400_000);
  if (days === 0) return `오늘 ${hhmm}`;
  if (days === 1) return `어제 ${hhmm}`;
  if (at.getFullYear() === now.getFullYear()) return `${at.getMonth() + 1}월 ${at.getDate()}일`;
  return `${at.getFullYear()}년 ${at.getMonth() + 1}월 ${at.getDate()}일`;
}
