// hwp·hwpx의 기본 앱: 한 번 묻는 알약과 설정 구역의 글.
import type { DocKindName } from '../protocol';

const names = (kinds: readonly DocKindName[]) => kinds.join('와 ');

export const DEFAULTS_TEXT = {
  title: '기본 앱',
  question: 'hwp와 hwpx를 늘 빛글로 열까요?',
  yes: '그렇게 하기',
  dismiss: '묻지 않고 닫기',
  done: '이제 hwp와 hwpx를 빛글로 엽니다.',
  isDefault: 'hwp와 hwpx를 빛글로 엽니다.',
  notDefault: 'hwp와 hwpx를 늘 빛글로 열도록 정해 두지 않았습니다.',
  set: '기본 앱으로 쓰기',
  unset: '기본 앱에서 빼기',
  unsupported: '지금 실행한 방식에서는 바꿀 수 없습니다. 설치한 앱에서 바꿉니다.',
  opensNow: (kinds: readonly DocKindName[]) => `지금은 ${names(kinds)}가 빛글로 열립니다.`,
  manual: (kinds: readonly DocKindName[]) => `${names(kinds)}는 빛글 대신 열 앱을 정하지 못해 그대로 두었습니다. 다른 앱을 깔거나 시스템에서 골라 주세요.`,
  loading: '확인하는 중…',
  loadFailed: '기본 앱을 확인하지 못했습니다.',
  setFailed: '기본 앱을 바꾸지 못했습니다.',
  unsetFailed: '기본 앱에서 빼지 못했습니다.',
} as const;
