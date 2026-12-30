// 모양 명령의 화면 글귀(계획서 "글귀" 표를 글자 그대로). 핵심부 문구는 `CmdError.message`가 같은 글을 준다.
import type { Align } from '../protocol';
import { NO_SHADE_NAME, ptText } from './units';

export const FORMAT_TEXT = {
  sizeRange: '크기는 1pt부터 4096pt까지 넣을 수 있습니다.',
  spacingRange: '자간은 -50%부터 50%까지 넣을 수 있습니다.',
  ratioRange: '장평은 50%부터 200%까지 넣을 수 있습니다.',
  linePctRange: '줄 간격은 0%부터 500%까지 넣을 수 있습니다.',
  indentRange: '들여쓰기는 -200pt부터 200pt까지 넣을 수 있습니다.',
  levelRange: '수준은 1부터 7까지 넣을 수 있습니다.',
  colorUnreadable: '색은 이름(검정·빨강·파랑·초록·회색·흰색)이나 #rrggbb로 넣을 수 있습니다.',
  shadeUnreadable: '형광펜 색은 노랑·연두·하늘·분홍·주황·회색이나 #rrggbb로 적어 주세요. 검정과 흰색은 쓸 수 없습니다.',
  noShade: '지울 형광펜이 없습니다.',
  /** 커서만 있을 때 */
  noShadeHere: '커서 자리에는 지울 형광펜이 없습니다. 지울 글을 골라 주세요.',
  shadeOffNext: '다음에 치는 글은 형광펜 없이 씁니다. 칠해 둔 글은 골라서 지워 주세요.',
  penMark: '한컴에서 칠한 형광펜은 아직 지울 수 없습니다.',
  penMarkNow: '한컴에서 칠함',
  switchUnreadable: '이 명령 뒤에는 켬이나 끔만 적을 수 있습니다. 명령만 적으면 켜고 끄기가 바뀝니다.',
  grid: '모두 보기에서는 모양을 바꿀 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  noLetters: '고른 곳에 바꿀 글자가 없습니다.',
  // 핵심부 문구와 글자 그대로
  fontNotFound: '그런 글꼴을 찾지 못했습니다. 목록에서 골라 주세요.',
  fontNotAllowed: '이 문서에서는 글꼴을 바꿀 수 없습니다. 글꼴을 바꾸면 원본 서식대로 저장할 수 없기 때문입니다.',
  noBullet: '이 문서에는 글머리표 모양이 없습니다.',
  noNumbering: '이 문서에는 번호 모양이 없습니다.',
  styleNotFound: '그런 스타일이 없습니다. 목록에서 골라 주세요.',
  mixed: '여러 값',
  listLabel: '명령 목록',
  toolLabel: '글자 도구',
  /** 막대 placeholder(명령 방식). 입력 막대를 잇는 쪽(T14)이 `inputMode.ts`에 건다. */
  placeholder: '명령을 적으세요 (/굵게 /크기 /스타일 /그림 /표 …)',
} as const;

/** 여백·문단 간격의 범위 밖 글. `label`은 `왼쪽 여백`·`오른쪽 여백`·`문단 위 간격`·`문단 아래 간격`. */
export const marginRangeText = (label: string): string => `${label}은 0pt부터 200pt까지 넣을 수 있습니다.`;

/** 일부 문단이 잠겨 건너뛴 알림. */
export const lockedSomeText = (n: number): string => `잠긴 문단 ${n}개는 그대로 두었습니다.`;

const ALIGN_NAME: Record<Align, string> = {
  left: '왼쪽',
  center: '가운데',
  right: '오른쪽',
  justify: '양쪽',
  distribute: '배분',
  split: '나눔',
};

/** 읽어 주기(aria-live) 글. */
export const announceText = {
  toggle: (label: string, on: boolean): string => `${label} ${on ? '켬' : '끔'}`,
  align: (a: Align): string => `${ALIGN_NAME[a]} 정렬`,
  size: (hu: number): string => `크기 ${ptText(hu)}`,
  style: (name: string): string => `스타일 ${name}`,
  /** `name`이 `없음`이면 지운 것이다. */
  shade: (name: string): string => (name === NO_SHADE_NAME ? '형광펜을 지웠습니다.' : `형광펜 ${name}`),
  /** 크기 말고 값이 있는 글자·문단 명령. 예: `자간 5%`, `글꼴 맑은 고딕`. */
  value: (label: string, value: string): string => `${label} ${value}`,
} as const;
