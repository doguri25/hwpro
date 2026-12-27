// 누름틀(받은 양식의 채울 곳)의 화면 글귀.
const num = (n: number) => n.toLocaleString('en-US');

export const SLOT_TEXT = {
  commandName: '채울곳',
  commandAlias: '누름틀',
  commandHint: '아직 채우지 않은 곳으로 가기',
  /** 명령 줄의 값 자리. */
  left: (n: number) => `${num(n)}군데 남음`,
  /** 빈 곳이 있는 양식을 열었을 때 한 번. */
  opened: (n: number) => `채울 곳이 ${num(n)}군데 남았습니다. Tab을 누르면 차례로 갑니다.`,
  /** 마지막 채울 곳에서 Tab. */
  last: (n: number) => (n > 0 ? `마지막 채울 곳입니다. 빈 곳이 ${num(n)}군데 남았습니다.` : '채울 곳을 모두 채웠습니다.'),
  /** 처음 채울 곳에서 Shift+Tab. */
  first: '첫 채울 곳입니다.',
  /** 옮긴 곳(화면 낭독기에만). */
  at: (index: number, total: number, guide: string) => `채울 곳 ${num(index)}/${num(total)}${guide ? `, ${guide}` : ''}`,
  none: '빈 채울 곳이 없습니다.',
  noDoc: '채울 문서를 먼저 여세요.',
  viewOnly: '이 문서는 보기만 됩니다.',
  /** 여러 줄을 붙였는데 틀의 값은 한 문단이라 나누지 않았다. */
  joined: '누름틀에는 한 문단만 들어가므로 여러 줄을 빈칸으로 이어 넣었습니다.',
  /** 틀 안에서 막힌 Enter·쪽 나누기·표 만들기의 까닭. 그 자리에 글은 칠 수 있어 잠겼다는 핵심부 문구는 틀린 말로 들린다. */
  noSplit: {
    enter: '누름틀 안에서는 문단을 나눌 수 없습니다. 줄만 바꾸려면 Shift+Enter를 누르세요.',
    pageBreak: '누름틀 안에서는 쪽을 나눌 수 없습니다. 틀 밖을 누르고 다시 나누세요.',
    table: '누름틀 안에는 표를 만들 수 없습니다. 틀 밖을 누르고 다시 만드세요.',
  },
} as const;
