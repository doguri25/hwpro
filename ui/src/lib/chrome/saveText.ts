// 알약의 저장 상태 글과 작은 카드의 줄을 만드는 순수 함수들.
import { NOT_EDITABLE_TEXT, SAVE_REASON_TEXT, SAVE_STATE_LABEL, type DocStatus, type HistoryCount, type NewDocInfo, type SaveState } from '../protocol';
import { NEW_DOC_TEXT } from './newDocText';

export interface CardLines {
  title: string;
  detail: string | null;
  canRevert: boolean;
  canSaveAs: boolean;
  /** 이름 없는 새 문서일 때만: 저장 단추 글(`이름 정하기`). 받은 문서는 없다. */
  saveLabel?: string;
}

/** 저장된 파일이 받은 원본과 얼마나 다른가(`history_count`의 답에서 화면이 쓰는 것). */
export type SavedChanges = Pick<HistoryCount, 'same' | 'count'>;

/**
 * 준비된 문서의 알약 글: 저장 상태, 고칠 수 없으면 "보기만". 아직 열리지 않았거나 열지 못한 문서는 undefined.
 * 이름 없는 새 문서(`newDoc.untitled`)가 저장된 상태면 `새 문서 · 자동 저장됨`(다른 상태 글은 그대로).
 * `changes`(핵심부 `history_count`의 답)는 저장된 상태에서만 쓴다: 파일이 받은 원본과 같으면 `원본 그대로`,
 * 글이 바뀌었으면 `저장됨 · 글 바뀐 곳 N`, 그 밖(모양만 바뀜·셀 수 없음)은 `저장됨`.
 */
export function pillStatus(s: DocStatus, newDoc?: NewDocInfo | null, changes?: SavedChanges | null): string | undefined {
  if (s.state !== 'ready') return undefined;
  if (!s.editable.editable) return '보기만';
  if (newDoc?.untitled && s.save.state === 'saved') return NEW_DOC_TEXT.pillSaved;
  if (s.save.state === 'saved' && changes) {
    if (changes.same) return '원본 그대로';
    if (changes.count) return `${SAVE_STATE_LABEL.saved} · 글 바뀐 곳 ${changes.count}`;
  }
  return SAVE_STATE_LABEL[s.save.state];
}

const reasonOf = (save: SaveState): string | null =>
  save.state === 'needsLocation' || save.state === 'problem' ? SAVE_REASON_TEXT[save.reason] : null;

/**
 * 알약 아래 카드: 제목(상태 글), 이유 문구, 되돌리기·다른 곳 저장을 보일지.
 * `newDoc`을 주면 새 문서 규칙: 되돌리기 줄 없음(받은 원본이 없다), 이름 없는 문서는 저장 단추가 `이름 정하기`.
 */
export function cardLines(s: DocStatus, newDoc?: NewDocInfo | null): CardLines {
  const none: CardLines = { title: '', detail: null, canRevert: false, canSaveAs: false };
  if (s.state !== 'ready') return none;
  if (!s.editable.editable) {
    return { title: '보기만', detail: s.editable.reason ? NOT_EDITABLE_TEXT[s.editable.reason] : null, canRevert: false, canSaveAs: false };
  }
  if (newDoc) {
    return {
      title: pillStatus(s, newDoc) ?? SAVE_STATE_LABEL[s.save.state],
      detail: reasonOf(s.save),
      canRevert: false,
      canSaveAs: newDoc.untitled || s.save.state === 'needsLocation' || (s.save.state === 'problem' && s.save.reason === 'WRITE_FAILED'),
      ...(newDoc.untitled ? { saveLabel: NEW_DOC_TEXT.name } : {}),
    };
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

export interface CloseLines {
  title: string;
  detail: string;
  canSaveAs: boolean;
}

/** 이름 없는 새 문서를 닫을 때의 확인 카드 글. `failed`면 되살리다 열지 못한 문서(이름 정하기 없음), `late`면 하던 일이 남았다. */
export interface UntitledCloseOpts {
  untitled: true;
  failed?: boolean;
  late?: boolean;
}

/** 닫지 못한 까닭과 표시. `late`는 하던 일이 남아 다 되면 저장하고 닫는다. */
export const CLOSE_TEXT = {
  /** 물을 것이 있어 닫지 않은 탭의 알약 글. */
  pill: '닫지 않음',
  late: '하던 일이 아직 끝나지 않아 닫지 않았습니다. 다 되면 저장하고 닫습니다.',
  lateBody: '저장이 아직 끝나지 않았습니다. 다 되면 저장하고 닫습니다. 지금 닫으면 고친 내용이 사라질 수 있습니다.',
  lateUntitled: '하던 일이 아직 끝나지 않았습니다.',
  /** 닫기를 누른 뒤에도 그 문서에서 일하고 있다: 저절로 닫지 않는다. */
  lateStay: '하던 일이 아직 끝나지 않아 닫지 않았습니다.',
  lateStayBody: '저장이 아직 끝나지 않았습니다. 닫기를 누른 뒤에도 이 문서를 쓰고 있어 저절로 닫지 않습니다. 지금 닫으면 고친 내용이 사라질 수 있습니다.',
  stay: '닫기를 누른 뒤에도 쓰고 있어 닫지 않았습니다.',
  stayTitle: '닫지 않았습니다',
  stayBody: '닫기를 누른 뒤에도 이 문서를 쓰고 있어 그대로 두었습니다.',
  stayClose: '저장하고 닫기',
  /** 기다린 뒤 닫힌 자리에서 글쇠를 눌렀다. */
  parked: '앞 문서를 닫았습니다. 이 문서에 치려면 종이를 눌러 주세요.',
  untitled: '이름을 정하지 않은 문서라 닫지 않았습니다. 그 문서로 가서 정해 주세요.',
  unsaved: '저장하지 못한 고침이 있어 닫지 않았습니다. 그 문서로 가서 정해 주세요.',
} as const;

export interface UntitledCloseLines {
  title: string;
  detail: string;
  /** null이면 저장 단추를 보이지 않는다. */
  saveLabel: string | null;
  discardLabel: string;
}

/**
 * 저장 안 된 고침이 있는 탭을 닫으려 할 때의 확인 카드. `timedOut`이면(또는 아직 고치는 중·저장 중이면)
 * 이유 대신 "저장이 아직 끝나지 않았습니다."와 "사라질 수 있습니다."를 쓴다. `late`면 다 되는 대로 닫는다는 말을, `'stay'`면
 * 그 문서를 아직 쓰고 있어 저절로 닫지 않는다는 말을 더한다.
 * 다른 곳에 저장은 `cardLines`와 같은 조건.
 */
export function closeLines(s: DocStatus, timedOut: boolean, late?: boolean | 'stay'): CloseLines;
export function closeLines(s: DocStatus, opts: UntitledCloseOpts): UntitledCloseLines;
export function closeLines(s: DocStatus, arg: boolean | UntitledCloseOpts, late: boolean | 'stay' = false): CloseLines | UntitledCloseLines {
  if (typeof arg === 'object') {
    const body = arg.late ? `${CLOSE_TEXT.lateUntitled} ${NEW_DOC_TEXT.closeBody}` : NEW_DOC_TEXT.closeBody;
    return arg.failed
      ? { title: NEW_DOC_TEXT.failedTitle, detail: NEW_DOC_TEXT.failedBody, saveLabel: null, discardLabel: NEW_DOC_TEXT.discard }
      : { title: NEW_DOC_TEXT.closeTitle, detail: body, saveLabel: NEW_DOC_TEXT.name, discardLabel: NEW_DOC_TEXT.discard };
  }
  const timedOut = arg;
  const title = '저장되지 않은 고침이 있습니다';
  const reason = s.state === 'ready' ? reasonOf(s.save) : null;
  if (timedOut || reason === null) {
    return { title, detail: late === 'stay' ? CLOSE_TEXT.lateStayBody : late ? CLOSE_TEXT.lateBody : '저장이 아직 끝나지 않았습니다. 닫으면 고친 내용이 사라질 수 있습니다.', canSaveAs: false };
  }
  return { title, detail: `${reason} 닫으면 고친 내용이 사라집니다.`, canSaveAs: cardLines(s).canSaveAs };
}

/** 끝내기 확인 카드의 글. `busy`는 하던 일이 남아 기다리는 중, `risky`는 저장할 곳 필요·문제인 문서가 있어 멈춤. */
export const EXIT_TEXT = {
  riskyTitle: '저장되지 않은 문서가 있습니다',
  riskyBody: '끝내면 고친 내용이 사라집니다.',
  discard: '저장하지 않고 끝내기',
  busyTitle: '하던 일이 아직 끝나지 않았습니다',
  busyBody: '다 되면 저장하고 저절로 끝납니다. 지금 끝내면 아직 저장되지 않은 글은 사라질 수 있습니다.',
  hurry: '기다리지 않고 끝내기',
} as const;

/** 끝내기 확인 카드의 문서 이름 줄: 셋까지, 넘으면 "외 N개". */
export function exitNames(names: string[]): string {
  const shown = names.slice(0, 3).join(', ');
  return names.length > 3 ? `${shown} 외 ${names.length - 3}개` : shown;
}
