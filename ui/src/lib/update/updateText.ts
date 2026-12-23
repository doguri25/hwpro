// 자동 업데이트의 화면 글(알약·설정 구역·`/업데이트`). 파일 이름·주소·경로는 어떤 문구에도 넣지 않는다.
import type { ErrorCode } from '../protocol';

export const UPDATE_TEXT = {
  title: '업데이트',
  commandHint: '새 버전 확인',
  ready: '새 버전 준비됨 · 다시 켜기',
  recording: '새 버전 준비됨 · 녹음이 끝나면 다시 켤 수 있습니다',
  settling: '하던 일을 마치는 중',
  unfinished: '하던 일이 아직 끝나지 않았습니다. 끝난 뒤 다시 눌러 주세요.',
  installing: '새 버전을 까는 중',
  installingAsks: '새 버전을 까는 중 · 암호를 물으면 넣어 주세요',
  dismiss: '새 버전 알림 숨기기',
  relocate: '응용 프로그램으로 옮기고 다시 켜기',
  relocateRecording: '녹음이 끝나면 응용 프로그램으로 옮길 수 있습니다',
  relocating: '응용 프로그램으로 옮기는 중',
  relocateDismiss: '옮기기 알림 숨기기',
  misplaced: '지금 자리에서는 새 버전을 깔 수 없습니다.',
  loading: '확인하는 중…',
  off: '이 판은 자동 업데이트를 받지 않습니다.',
  auto: '자동 업데이트',
  on: '켬',
  offSwitch: '끔',
  check: '지금 확인',
  never: '이번에 켠 뒤로 확인하지 않았습니다',
  latest: '최신 버전입니다.',
  installed: '새 버전을 깔았습니다. 다시 켜면 바뀝니다.',
  arrivedTitle: '이번 판에서 바뀐 것',
  outbound: '켤 때와 그 뒤 세 시간마다 GitHub에서 새 버전 목록을 읽습니다. 문서나 사용자 정보는 보내지 않습니다.',
  statusFailed: '업데이트 상태를 확인하지 못했습니다.',
  autoFailed: '설정을 바꾸지 못했습니다.',
  restartFailed: '다시 켜지 못했습니다. 빛글을 껐다 켜 주세요.',
  relocatedNotRestarted: '옮겼지만 다시 켜지 못했습니다. 빛글을 끄고 응용 프로그램 폴더에서 열어 주세요.',
} as const;

/** 까는 동안의 말. 우분투는 운영체제가 암호를 묻는데, 그 창이 뒤에 뜨면 까닭 없이 멈춘 것처럼 보인다. */
export function installingText(mac = /Mac/.test(navigator.platform)): string {
  return mac ? UPDATE_TEXT.installing : UPDATE_TEXT.installingAsks;
}

export function versionLine(current: string): string {
  return `지금 버전 ${current}`;
}

export function checkedLine(checkedAt: number | null): string {
  if (checkedAt === null) return UPDATE_TEXT.never;
  const when = new Intl.DateTimeFormat('ko-KR', { month: 'long', day: 'numeric', hour: 'numeric', minute: '2-digit' }).format(checkedAt);
  return `마지막 확인 ${when}`;
}

export function downloadingLine(received: number, bytes: number): string {
  const pct = bytes > 0 ? Math.min(100, Math.floor((received / bytes) * 100)) : 0;
  return `받는 중 ${pct}%`;
}

export function readyLine(latest: string | null): string {
  return latest ? `새 버전 ${latest} 받기를 마쳤습니다.` : '새 버전 받기를 마쳤습니다.';
}

export function notesTitle(latest: string): string {
  return `${latest}에서 바뀐 것`;
}

/** 새 판으로 처음 켠 알약. 조사는 버전 끝 숫자를 읽는 대로 고른다: 영·삼·육 뒤에는 "으로", 나머지(받침이 없거나 ㄹ)는 "로". */
export function arrivedText(version: string): string {
  return `${version}${/[036]$/.test(version) ? '으로' : '로'} 바뀌었습니다 · 바뀐 것 보기`;
}

/** 옮기지 못한 까닭. 지금 앱은 그대로 돈다. */
export function relocateErrorText(code: ErrorCode): string {
  if (code === 'UPDATE_BUSY') return updateErrorText(code);
  if (code === 'UPDATE_MOVE_DENIED') return '응용 프로그램 폴더에 넣을 권한이 없습니다. 이 맥의 관리자에게 옮겨 달라고 해 주세요.';
  return '옮기지 못했습니다. Finder에서 빛글을 응용 프로그램 폴더로 끌어다 놓고, 거기서 열어 주세요.';
}

export function updateErrorText(code: ErrorCode): string {
  if (code === 'UPDATE_OFFLINE') return '새 버전을 확인하지 못했습니다. 인터넷 연결을 확인해 주세요.';
  if (code === 'UPDATE_REJECTED') return '받은 파일이 올바르지 않아 쓰지 않았습니다.';
  if (code === 'UPDATE_MOVE_APP') return '빛글을 응용 프로그램 폴더로 옮긴 뒤 다시 해 주세요.';
  if (code === 'UPDATE_BUSY') return '녹음이 끝난 뒤에 다시 해 주세요.';
  return '업데이트하지 못했습니다. 잠시 뒤 다시 해 주세요.';
}
