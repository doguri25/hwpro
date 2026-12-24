// `/설정`의 "빛글과 데이터 모두 제거" 구역 글(첫 바퀴 A3). 경로는 어떤 문구에도 넣지 않는다(종류·개수·크기만).
import type { WipeKind } from '../backend';

export const WIPE_TEXT = {
  title: '빛글과 데이터 모두 제거',
  intro: '이 컴퓨터에 남은 빛글의 데이터를 지웁니다.',
  keepDocs: '문서 파일은 지우지 않습니다.',
  loading: '지울 것을 세는 중…',
  loadFailed: '지울 것을 세지 못했습니다.',
  nothing: '지울 데이터가 없습니다.',
  start: '모두 제거',
  confirm: '정말 지울까요? 되돌릴 수 없습니다.',
  confirmDocs: '열린 문서는 저장하고 닫습니다.',
  confirmHint: 'Enter 지우기 · Esc 취소',
  doWipe: '지우기',
  cancel: '취소',
  running: '지우는 중…',
  blockedRecording: '녹음 중입니다. 녹음을 멈춘 뒤 다시 해 주세요.',
  blockedFolder: '앱 데이터 폴더를 빛글 것으로 알아볼 수 없어 지우지 않습니다.',
  blockedNow: '지금은 지울 수 없습니다. 열린 문서를 모두 저장하고 닫은 뒤 다시 해 주세요.',
  failed: '지우지 못했습니다. 다시 해 주세요.',
  leftover: (n: number) => `${n}개 항목을 지우지 못했습니다. 다시 하면 이어서 지웁니다.`,
  keysLeft: '보안 저장소에 닿지 못해 API 키를 지우지 못했습니다.',
  done: '데이터를 지웠습니다. 앱은 운영체제 방식으로 지우세요: 맥은 응용 프로그램 폴더에서 휴지통으로, 우분투는 터미널에서 sudo apt remove bitgeul.',
  quit: '끝내기',
} as const;

/** 이름 없는 문서가 남아 막혔을 때. */
export function blockedUntitled(n: number): string {
  return `이름 없는 문서가 ${n}개 남아 있습니다. 저장하거나 닫은 뒤 다시 해 주세요.`;
}

/** 종류 이름. */
export const WIPE_KIND_LABEL: Record<WipeKind, string> = {
  history: '지난 모습 기록과 받은 원본 보관',
  untitled: '이름 없는 문서 보관',
  recordings: '녹음',
  models: '음성 모델',
  cache: '임시 파일',
  logs: '오류 기록',
  settings: '설정',
  keys: '보안 저장소의 API 키',
};

/** 바이트를 사람이 읽는 크기로(1024 단위, 소수 한 자리). */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** 종류 한 줄의 수량 글: 키는 "있음", 나머지는 "파일 N개 · 크기". */
export function itemAmount(kind: WipeKind, count: number, bytes: number): string {
  if (kind === 'keys') return count > 0 ? '저장됨' : '없음';
  return `파일 ${count}개 · ${formatBytes(bytes)}`;
}
