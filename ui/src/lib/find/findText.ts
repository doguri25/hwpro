// 찾기·바꾸기 화면 글귀. 계획서 "글귀" 표의 글자 그대로.

const num = (n: number) => n.toLocaleString('en-US');

/** 막대 오른쪽 차례 글: '3 / 12', '없음', '…', ''. `current`는 0부터(없으면 -1). */
export function countText(current: number, total: number, state: 'idle' | 'searching' | 'ready'): string {
  if (state === 'idle') return '';
  if (state === 'searching') return '…';
  if (total <= 0 || current < 0) return '없음';
  return `${num(current + 1)} / ${num(total)}`;
}

/** 화면 읽기(aria-live)용 글. `stepped`면 차례를 옮긴 것. */
export function liveText(current: number, total: number, stepped: boolean): string {
  if (total <= 0) return '찾은 곳이 없습니다.';
  if (stepped && current >= 0) return `${num(current + 1)}번째, 모두 ${num(total)}곳`;
  return `${num(total)}곳을 찾았습니다.`;
}

const LOCKED_KEPT = (k: number) => ` 잠긴 ${num(k)}곳은 그대로입니다.`;

export function replacedNotice(replaced: number, locked: number, more: boolean): string {
  return `${num(replaced)}곳을 바꿨습니다.` + (locked > 0 ? LOCKED_KEPT(locked) : '') + (more ? ' 남은 곳은 다시 찾았습니다.' : '');
}

export function nothingToReplaceNotice(locked: number): string {
  return '바꿀 수 있는 곳이 없습니다.' + (locked > 0 ? LOCKED_KEPT(locked) : '');
}

export const STALE_NOTICE = '문서가 바뀌어 다시 찾았습니다. 확인하고 Enter를 다시 눌러 주세요.';

export const FIND_GUIDE = '따옴표 안의 말을 찾습니다. Enter 다음, Shift+Enter 앞, Esc 닫기.';
export const REPLACE_GUIDE = '둘째 따옴표의 말로 바꿉니다. 찾은 곳을 누르면 빼거나 넣습니다. Enter로 바꿉니다.';
export const REPLACE_LABEL = '바꾸기';
