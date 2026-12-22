// `/설정`의 "음성 모델" 구역 글(첫 바퀴 E2). 경로는 어떤 문구에도 넣지 않는다(있음·크기만).
import type { ErrorCode } from '../protocol';
import { formatBytes } from './wipeText';

export const MODEL_TEXT = {
  title: '음성 모델',
  intro: '녹음을 글자로 바꾸는 데 씁니다. 이 컴퓨터 안에서만 돌립니다.',
  loading: '확인하는 중…',
  notReady: '음성 모델 받기는 아직 준비 중입니다.',
  download: '받기',
  delete: '지우기',
  stop: '그만두기',
  again: '다시 받기',
  /** 진행 막대의 이름. */
  progress: '음성 모델을 받은 만큼',
  downloading: '음성 모델을 받는 중',
  statusFailed: '음성 모델 상태를 확인하지 못했습니다.',
  deleteFailed: '음성 모델을 지우지 못했습니다.',
  didDelete: '음성 모델을 지웠습니다.',
  failed: '음성 모델을 받지 못했습니다. 연결을 확인하고 다시 해 주세요.',
  hashMismatch: '받은 음성 모델이 올바르지 않아 쓰지 않았습니다. 다시 받아 주세요.',
  writeFailed: '음성 모델을 저장하지 못했습니다. 남은 공간을 확인해 주세요.',
} as const;

/** 있음 줄. */
export function presentLine(bytes: number): string {
  return `있음 · ${approxSize(bytes)}`;
}

/** 받을 크기: 큰 모델은 50MB 단위로 어림한다(574,041,195바이트 → "약 550MB"). */
export function approxSize(bytes: number): string {
  const mib = bytes / (1024 * 1024);
  return mib >= 100 ? `약 ${Math.round(mib / 50) * 50}MB` : formatBytes(bytes);
}

/** 녹음 패널의 카드: 받기 전 한 줄. 녹음 중이면 받는 동안에도 녹음됨을, 멈춘 뒤면 받은 뒤 그 녹음이 글이 됨을 알린다. */
export function neededLine(bytes: number, recording: boolean): string {
  const size = bytes > 0 ? `(${approxSize(bytes)})` : '';
  return `말을 글로 받아 적으려면 음성 모델${size}을 한 번 받아야 합니다. ${afterLine(recording)}`;
}

/** 카드가 받는 중에 함께 적는 말. */
export function afterLine(recording: boolean): string {
  return recording ? '받는 동안에도 녹음됩니다.' : '다 받으면 이 녹음을 글로 받아 적습니다.';
}

/** 받은 만큼(0~100). */
export function downloadPercent(received: number, bytes: number): number {
  return bytes > 0 ? Math.min(100, Math.floor((received / bytes) * 100)) : 0;
}

/** 없음 줄(받을 크기). */
export function absentLine(bytes: number): string {
  return bytes > 0 ? `없음 · 받을 크기 ${approxSize(bytes)}` : '없음';
}

/** 받는 중 줄. */
export function downloadingLine(received: number, bytes: number): string {
  return `받는 중 ${downloadPercent(received, bytes)}%`;
}

/** 마지막 받기 실패를 한 줄로. */
export function modelErrorText(code: ErrorCode | null): string {
  if (code === null) return '';
  if (code === 'MODEL_HASH_MISMATCH') return MODEL_TEXT.hashMismatch;
  if (code === 'WRITE_FAILED') return MODEL_TEXT.writeFailed;
  if (code === 'MODEL_UNAVAILABLE') return MODEL_TEXT.notReady;
  return MODEL_TEXT.failed;
}
