// ODT 문서(첫 바퀴 F3)에서 사용자에게 보이는 글귀와 그 글귀를 고르는 작은 함수들. 글귀는 글자 그대로 쓴다.
import type { ErrorCode } from '../protocol';

export const ODT_TEXT = {
  /** .odt를 열면 한 번 보이는 알림. */
  openNotice: '화면 배치가 원래 프로그램과 다를 수 있습니다. 저장하는 내용은 원본 그대로입니다.',
  /** 원본에 있던 서식을 잃을 고침이나 모양 명령을 거절했을 때. */
  editUnsupported: 'ODT의 원래 서식을 지킬 수 없어 고치지 않았습니다.',
  /** 암호가 걸린 ODT를 열지 못했을 때(열기 오류 카드). */
  encrypted: '암호가 걸린 ODT는 열 수 없습니다.',
} as const;

/** 이름(파일 이름)이 ODT 문서인가. 탭 이름에 확장자가 그대로 있다. */
export const isOdtName = (name: string): boolean => /\.odt$/i.test(name);

/** 편집 거절 알림 글: ODT 거절이면 ODT 글귀, 아니면 핵심부 문구 그대로. */
export const editRejectText = (code: ErrorCode, message: string): string =>
  code === 'ODT_EDIT_UNSUPPORTED' ? ODT_TEXT.editUnsupported : message;

/** 열기 오류 카드 글: 암호 걸린 ODT면 ODT 글귀, 아니면 핵심부 문구 그대로. */
export const openErrorText = (code: ErrorCode, message: string): string =>
  code === 'ODT_ENCRYPTED' ? ODT_TEXT.encrypted : message;
