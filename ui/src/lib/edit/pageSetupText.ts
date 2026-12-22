// 용지와 여백(종이에서 여백 끌기·`/용지`)의 화면 글귀.
import type { Side } from './pageSetup';

export const SIDE_NAMES: Readonly<Record<Side, string>> = { top: '위', bottom: '아래', left: '왼쪽', right: '오른쪽' };

export const PAGE_SETUP_TEXT = {
  /** 명령 목록의 안내. */
  commandHint: '크기·방향·여백 바꾸기',
  /** 판 이름(읽기 도구용). */
  tool: '용지',
  portrait: '세로',
  landscape: '가로',
  margin: (side: Side) => `${SIDE_NAMES[side]} 여백(mm)`,
  /** 구역이 둘 이상인 문서: 고른 것이 어디에 미치는가. */
  onlySection: (n: number) => `${n}번째 구역만 바뀝니다`,
  wide: (n: number) => `본문보다 넓은 표가 ${n}개 있습니다. 표는 그대로 두었습니다.`,
  locked: '이 구역의 용지는 원본 그대로 지켜야 해서 바꿀 수 없습니다.',
  /** 바꿔 보니 저장한 파일이 화면과 달라진다(핵심부의 거절). */
  refused: '이 문서는 용지를 바꾸면 다시 열었을 때 모습이 달라져서 바꾸지 않았습니다.',
  /** 답이 늦을 때(큰 문서는 몇 초에서 1분 넘게 걸린다). */
  slow: '용지를 바꾸는 중입니다. 큰 문서는 시간이 걸립니다.',
  grid: '모두 보기에서는 용지를 바꿀 수 없습니다. 쪽을 눌러 돌아간 뒤 바꾸세요.',
  noDoc: '용지를 바꿀 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
} as const;
