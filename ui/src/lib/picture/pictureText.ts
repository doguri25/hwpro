// 그림 넣기·고르기에 쓰는 화면 글귀 표(계획서 "글귀" 표 그대로). 핵심부 문구는 CmdError.message가 같은 글을 준다.
// 맥락 도구의 항목 글귀(`글자처럼` 따위)도 여기 한 곳에 두고 picture/pictureTools.ts가 가져다 쓴다.
import type { ErrorCode } from '../protocol';
import { FORMAT_TEXT } from '../format/formatText';

export const PICTURE_FORMAT_TEXT = '이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.';
export const PICTURE_TOO_LARGE_TEXT = '그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.';
export const PICTURE_UNRENDERABLE_TEXT = '이 그림을 넣으면 쪽을 그릴 수 없어 넣지 않았습니다.';
export const PICTURE_CONVERTING_TEXT = '사진을 바꾸는 중입니다…';
export const PICTURE_CONVERTED_TEXT = '사진을 넣었습니다.';
export const PICTURE_SLOW_TEXT = '사진을 30초 안에 바꾸지 못해 넣지 않았습니다.';
export const PICTURE_CLOSED_TEXT = '문서 화면이 닫혀 사진을 넣지 못했습니다.';
export const PICTURE_QUIT_TEXT = '앱을 끝내느라 바꾸는 중이던 사진은 넣지 않았습니다.';
export const quitPartialText = (n: number) => `사진 ${n}장은 넣었고, 나머지는 앱을 끝내느라 넣지 않았습니다.`;
export const PICTURE_MOVED_TEXT = '붙인 자리를 따라가지 못해 지금 커서 자리에 넣었습니다.';
export const NO_DOC_TEXT = '그림을 넣을 문서를 먼저 열어 주세요.';

export const TOOL_LABEL = '그림 도구';
export const TOOL_ITEM_TEXT = {
  inline: '글자처럼',
  wrap: '둘러싸기',
  front: '글 위에',
  natural: '원래 크기',
  remove: '지우기',
} as const;

export const SELECTED_ANNOUNCE = '그림을 골랐습니다. Tab으로 그림 도구, Delete로 지우기, Esc로 돌아가기.';
export const LOCKED_ANNOUNCE = '잠긴 그림입니다. 고칠 수 없습니다.';

/** 막대 명령 방식의 안내 글. M3d부터 모양 명령이 앞에 오는 글(`FORMAT_TEXT.placeholder`) 하나를 같이 쓴다. */
export const COMMAND_PLACEHOLDER = FORMAT_TEXT.placeholder;

/** 손잡이 여덟(왼쪽 위부터 시계 방향). */
export type HandleId = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w';
export const HANDLE_IDS: readonly HandleId[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
const HANDLE_NAME: Record<HandleId, string> = {
  nw: '왼쪽 위',
  n: '위',
  ne: '오른쪽 위',
  e: '오른쪽',
  se: '오른쪽 아래',
  s: '아래',
  sw: '왼쪽 아래',
  w: '왼쪽',
};
export function handleLabel(id: HandleId): string {
  return `크기 조절: ${HANDLE_NAME[id]}`;
}

export function unknownCommandText(name: string): string {
  return `아직 없는 명령입니다: /${name}`;
}

/** 여러 개 가운데 일부만 들어갔을 때의 앞 문장. */
export function partialText(inserted: number, failed: number): string {
  return `그림 ${inserted}개를 넣었습니다. ${failed}개는 넣지 못했습니다.`;
}

/** 화면이 미리 거를 때 쓰는 오류 코드별 글(핵심부가 준 문구가 있으면 그것이 먼저다). */
export function pictureErrorText(code: ErrorCode): string | null {
  switch (code) {
    case 'PICTURE_FORMAT':
      return PICTURE_FORMAT_TEXT;
    case 'PICTURE_TOO_LARGE':
      return PICTURE_TOO_LARGE_TEXT;
    case 'PICTURE_UNRENDERABLE':
      return PICTURE_UNRENDERABLE_TEXT;
    default:
      return null;
  }
}
