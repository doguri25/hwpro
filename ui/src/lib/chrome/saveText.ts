// 알약의 저장 상태 글과 작은 카드의 줄을 만드는 순수 함수들.
import { NOT_EDITABLE_TEXT, SAVE_REASON_TEXT, SAVE_STATE_LABEL, type DocStatus, type SaveState } from '../protocol';

export interface CardLines {
  title: string;
  detail: string | null;
  canRevert: boolean;
  canSaveAs: boolean;
}

/** 준비된 문서의 알약 글: 저장 상태, 고칠 수 없으면 "보기만". 아직 열리지 않았거나 열지 못한 문서는 undefined. */
export function pillStatus(s: DocStatus): string | undefined {
  if (s.state !== 'ready') return undefined;
  if (!s.editable.editable) return '보기만';
  return SAVE_STATE_LABEL[s.save.state];
}

const reasonOf = (save: SaveState): string | null =>
  save.state === 'needsLocation' || save.state === 'problem' ? SAVE_REASON_TEXT[save.reason] : null;

/** 알약 아래 카드: 제목(상태 글), 이유 문구, 되돌리기·다른 곳 저장을 보일지. */
export function cardLines(s: DocStatus): CardLines {
  const none: CardLines = { title: '', detail: null, canRevert: false, canSaveAs: false };
  if (s.state !== 'ready') return none;
  if (!s.editable.editable) {
    return { title: '보기만', detail: s.editable.reason ? NOT_EDITABLE_TEXT[s.editable.reason] : null, canRevert: false, canSaveAs: false };
  }
  return {
    title: SAVE_STATE_LABEL[s.save.state],
    detail: reasonOf(s.save),
    canRevert: s.originalKept,
    // 쓰기 실패(디스크 가득 참 등)는 자리를 옮기면 풀릴 수 있다. 병합·검증·보관 실패는 어디에 저장해도 같다.
    canSaveAs: s.save.state === 'needsLocation' || (s.save.state === 'problem' && s.save.reason === 'WRITE_FAILED'),
  };
}

/** 알약의 강조(점·테두리)가 필요한 상태. */
export function needsAttention(s: DocStatus): boolean {
  return s.state === 'ready' && s.editable.editable && (s.save.state === 'needsLocation' || s.save.state === 'problem');
}

/** 저장 상태가 문제·저장할 곳 필요로 "바뀐" 때 한 번 읽어 줄 문구. 아니면 null. */
export function attentionNotice(prev: DocStatus | undefined, next: DocStatus, name: string): string | null {
  if (!needsAttention(next) || next.state !== 'ready') return null;
  const key = (s: DocStatus | undefined) => (s && needsAttention(s) && s.state === 'ready' ? `${s.save.state}:${'reason' in s.save ? s.save.reason : ''}` : '');
  if (key(prev) === key(next)) return null;
  return `${name}: ${SAVE_STATE_LABEL[next.save.state]}. ${reasonOf(next.save) ?? ''}`.trim();
}
