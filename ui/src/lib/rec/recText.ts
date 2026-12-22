// 녹음 화면(첫 바퀴 E3a)의 화면 글. 사용자 말로: 무엇이 잘못됐고 어떻게 하면 되는지.
import type { ErrorCode } from '../protocol';

export const REC_TEXT = {
  panelLabel: '녹음',
  /** 처음 녹음할 때 한 번만. */
  consent: '녹음은 이 컴퓨터에만 저장됩니다. 소리는 밖으로 보내지 않습니다.',
  recording: '녹음 중',
  stop: '멈추기',
  starting: '녹음을 시작하는 중…',
  stopping: '녹음을 저장하는 중…',
  /** 멈췄지만 남은 소리를 아직 글로 옮기는 중(늦은 줄이 이어서 온다). */
  finishing: '받아 적기를 마무리하는 중…',
  /** 녹음 5초 뒤에도 받아 적은 글이 없을 때. 뒤의 `/음성모델`은 명령 이름. */
  noLines: '받아 적은 글이 아직 없습니다. 음성 모델을 받으면 녹음하면서 글로 받아 적습니다.',
  noLinesCommand: '/음성모델',
  saved: (clock: string) => `녹음을 저장했습니다 (${clock}).`,
  copy: '글 복사',
  copied: '받아 적은 글을 복사했습니다.',
  copyFailed: '글을 복사하지 못했습니다.',
  close: '닫기',
  closeKey: 'Esc',
  stillRecording: '녹음 중입니다. 멈추려면 멈추기를 누르세요.',
  linesLabel: '받아 적은 글',
  noDoc: '먼저 문서를 여세요.',
  barRecording: '녹음 중',
  startFailed: '녹음을 시작하지 못했습니다.',
  stopFailed: '녹음을 멈추지 못했습니다. 다시 눌러 주세요.',
  /** 받아 적은 줄·근거 시각을 눌러 듣기(두 번째 바퀴 H1). */
  playFailed: '소리를 틀지 못했습니다.',
  playHint: '이 줄부터 듣기. 다시 누르거나 Esc를 누르면 멈춥니다.',
  playBlocked: '녹음 중에는 들을 수 없습니다. 멈춘 뒤에 눌러 주세요.',
  playSource: (clock: string) => `${clock}부터 듣기`,
} as const;

export const REC_ERROR_TEXT: Partial<Record<ErrorCode, string>> = {
  NO_MIC: '마이크를 쓸 수 없습니다. 마이크가 연결돼 있는지, 빛글에 마이크 권한이 있는지 확인해 주세요.',
  REC_BUSY: '이미 녹음 중입니다.',
};

/** 녹음을 시작하다 난 오류를 사용자 말 한 줄로. */
export function recStartErrorText(code: ErrorCode | undefined): string {
  return (code && REC_ERROR_TEXT[code]) || REC_TEXT.startFailed;
}

/** 밀리초를 `mm:ss`로(1시간이 넘으면 `h:mm:ss`). */
export function fmtClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const s = total % 60;
  const m = Math.floor(total / 60) % 60;
  const h = Math.floor(total / 3600);
  const two = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${two(m)}:${two(s)}`;
}
