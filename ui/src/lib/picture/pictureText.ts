// 그림 넣기·고르기에 쓰는 화면 글귀 표(계획서 "글귀" 표 그대로). 핵심부 문구는 CmdError.message가 같은 글을 준다.
// 맥락 도구의 항목 글귀(`글자처럼` 따위)도 여기 한 곳에 두고 picture/pictureTools.ts가 가져다 쓴다.
import { FORMAT_TEXT } from '../format/formatText';

export const PICTURE_FORMAT_TEXT = '이 형식의 그림은 아직 넣을 수 없습니다. PNG·JPG·GIF·BMP만 됩니다.';
export const PICTURE_TOO_LARGE_TEXT = '그림이 너무 큽니다. 20MB까지 넣을 수 있습니다.';
export const PICTURE_CONVERTING_TEXT = '사진을 바꾸는 중입니다…';
export const PICTURE_CONVERTED_TEXT = '사진을 넣었습니다.';
export const PICTURE_SLOW_TEXT = '사진을 30초 안에 바꾸지 못해 넣지 않았습니다.';
/** 끌던 그림이나 글상자를 놓았는데 그사이 다른 고침이 들어왔다. */
export const PICTURE_SLIPPED_TEXT = '끄는 동안 문서가 바뀌어 놓은 대로 하지 않았습니다. 다시 끌어 주세요.';
export const PICTURE_CLOSED_TEXT = '문서 화면이 닫혀 사진을 넣지 못했습니다.';
export const PICTURE_AWAY_TEXT = '고르는 동안 다른 문서로 옮겨 가 사진을 넣지 않았습니다. 그 문서에서 다시 골라 주세요.';
export const PICTURE_LOST_TEXT = '고르는 동안 다른 문서에 다녀온 사이 이 문서가 바뀌어 사진을 넣지 않았습니다. 넣을 자리를 누른 뒤 다시 골라 주세요.';
/** 문서와 함께 놓은 사진을 넣지 못한 까닭 뒤에 붙인다. */
export const PICTURE_SKIPPED_TEXT = '사진은 넣지 않았습니다.';
export const PICTURE_GRID_TEXT = '모두 보기에서는 사진을 넣을 수 없습니다. 쪽을 눌러 돌아간 뒤 넣으세요.';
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
  crop: '자르기',
  turn: '돌리기·뒤집기',
  caption: '캡션',
  remove: '지우기',
} as const;

/** 글상자를 만들고 옮기는 글귀. */
export const BOX_MAKE_TEXT = {
  commandName: '글상자',
  commandHint: '커서 자리에 넣고 바로 쓰기',
  toolLabel: '글상자 도구',
  made: '글상자를 넣었습니다. 손잡이를 끌면 크기가 바뀌고, 테두리를 누르면 놓는 법을 고르거나 지울 수 있습니다.',
  selected: '글상자를 골랐습니다. Tab으로 글상자 도구, Delete로 지우기, Esc로 돌아가기.',
  locked: '원본 서식을 지키려고 이 글상자는 크기와 자리를 바꿀 수 없습니다. 안의 글은 고칠 수 있습니다.',
  grid: '모두 보기에서는 글상자를 넣을 수 없습니다. 쪽을 눌러 돌아간 뒤 넣으세요.',
  noDoc: '글상자를 넣을 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
} as const;

/** 글상자의 선과 배경. */
export const BOX_LOOK_TEXT = {
  line: '선',
  fill: '배경',
  none: '없음',
  solid: '실선',
  dash: '파선',
  dot: '점선',
  double: '이중선',
  lineMore: '종류·굵기·색',
  fillMore: '다른 색',
  back: '돌아가기',
  lineHint: '점선 0.5 빨강·없음',
  fillHint: '노랑·#rrggbb·없음',
  what: '글상자 뒤에는 선이나 배경을 적어 주세요. 글상자 선 점선 0.5 빨강, 글상자 배경 노랑처럼 적습니다.',
  lineArg: '글상자의 선은 점선 0.5 빨강이나 없음처럼 적어 주세요. 선은 실선·파선·긴파선·점선·일점쇄선·이점쇄선·이중선·삼중선입니다.',
  fillArg: '글상자의 배경은 노랑·연두·하늘·분홍·회색이나 #rrggbb, 없음으로 적어 주세요.',
  pick: '바꿀 글상자를 먼저 누르세요. 글상자의 안을 눌러 글을 쓰는 중이어도 됩니다.',
  locked: '원본 서식을 지키려고 이 글상자의 선과 배경은 바꿀 수 없습니다. 안의 글은 고칠 수 있습니다.',
  unchanged: '이미 그런 모양입니다.',
} as const;

/** 그림 자르기와 돌리기, 뒤집기. */
export const SHAPE_TEXT = {
  cropName: '그림 자르기',
  turnName: '그림 돌리기',
  flipName: '그림 뒤집기',
  cropHint: '위 10 왼쪽 5·없음',
  turnHint: '오른쪽·왼쪽·바로·15',
  flipHint: '좌우·위아래·바로',
  cropDone: '자르기 끝',
  cropNone: '자르기 전으로',
  right: '오른쪽으로 90도',
  left: '왼쪽으로 90도',
  upright: '바로 세우기',
  flipHorz: '좌우로 뒤집기',
  flipVert: '위아래로 뒤집기',
  turnMore: '각도 적기',
  back: '돌아가기',
  cropping: '자르는 중입니다. 테의 손잡이를 안으로 끌면 그만큼 잘리고, 밖으로 끌면 되살아납니다. Esc로 끝냅니다.',
  cropArg: '얼마나 자를지 원래 그림의 백분율로 적어 주세요. 그림 자르기 위 10 왼쪽 5처럼 적고, 자르기 전으로 돌리려면 없음이라고 적습니다.',
  cropAll: '남는 것이 없습니다. 마주 보는 두 변에서 자르는 몫은 더해서 100보다 작아야 합니다.',
  turnArg: '어떻게 돌릴지 오른쪽, 왼쪽, 바로나 각도로 적어 주세요. 그림 돌리기 15처럼 적고, 왼쪽으로 기울이려면 -15라고 적습니다.',
  flipArg: '어떻게 뒤집을지 좌우나 위아래로 적어 주세요. 뒤집기 전으로 돌리려면 바로라고 적습니다.',
  pick: '자르거나 돌리거나 뒤집을 그림을 먼저 누르세요.',
  locked: '잠긴 그림입니다. 자르거나 돌리거나 뒤집을 수 없습니다.',
  unknown: '이 그림은 원래 크기가 적혀 있지 않아 자를 수 없습니다. 돌리기와 뒤집기는 됩니다.',
  tilted: '기울인 그림은 테를 끌어 자를 수 없습니다. 바로 세운 뒤 자르거나, 입력 막대에 그림 자르기 위 10처럼 적어 주세요.',
  small: '남는 그림이 너무 작아 자르지 않았습니다.',
  grid: '모두 보기에서는 그림을 자르거나 돌리거나 뒤집을 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  noDoc: '그림이 있는 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
  unchanged: '이미 그런 모양입니다.',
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
export const cropLabel = (id: HandleId): string => `자르기: ${HANDLE_NAME[id]}`;

export function unknownCommandText(name: string): string {
  return `아직 없는 명령입니다: /${name}`;
}

/** 여러 개 가운데 일부만 들어갔을 때의 앞 문장. */
export function partialText(inserted: number, failed: number): string {
  return `그림 ${inserted}개를 넣었습니다. ${failed}개는 넣지 못했습니다.`;
}
export const noneText = (failed: number) => `그림 ${failed}개를 넣지 못했습니다.`;

/** 긴 파일 이름은 가운데를 줄인다(확장자가 남게). */
function shortName(name: string): string {
  const c = [...name];
  return c.length <= 24 ? name : `${c.slice(0, 14).join('')}…${c.slice(-9).join('')}`;
}

/** 넣지 못한 것의 이름과 까닭. 까닭이 같은 것끼리 모으고, 한눈에 읽히게 까닭 둘과 까닭마다 이름 둘까지만 적는다. */
export function skippedText(failed: { name: string; message: string }[]): string {
  const by = new Map<string, string[]>();
  for (const f of failed) by.set(f.message, [...(by.get(f.message) ?? []), shortName(f.name)]);
  const all = [...by];
  const rest = all.slice(2).reduce((n, [, names]) => n + names.length, 0);
  const lines = all.slice(0, 2).map(([why, n]) => `${n.slice(0, 2).join(', ')}${n.length > 2 ? ` 외 ${n.length - 2}개` : ''}: ${why}`);
  return [...lines, ...(rest ? [`(외 ${rest}개)`] : [])].join(' ');
}
