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

/** 없음 줄(받을 크기). */
export function absentLine(bytes: number): string {
  return bytes > 0 ? `없음 · 받을 크기 ${approxSize(bytes)}` : '없음';
}

/** 받는 중 줄. */
export function downloadingLine(received: number, bytes: number): string {
  const pct = bytes > 0 ? Math.min(100, Math.floor((received / bytes) * 100)) : 0;
  return `받는 중 ${pct}%`;
}

/** 마지막 받기 실패를 한 줄로. */
export function modelErrorText(code: ErrorCode | null): string {
  if (code === null) return '';
  if (code === 'MODEL_HASH_MISMATCH') return MODEL_TEXT.hashMismatch;
  if (code === 'WRITE_FAILED') return MODEL_TEXT.writeFailed;
  if (code === 'MODEL_UNAVAILABLE') return MODEL_TEXT.notReady;
  return MODEL_TEXT.failed;
}
