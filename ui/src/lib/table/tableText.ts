// 표 명령·도구의 화면 글귀(계획서 "글귀" 표와 "입력 막대 명령" 표를 글자 그대로). 핵심부 문구는 `CmdError.message`가 같은 글을 준다.
import { BORDER_WIDTHS_MM, type ErrorCode } from '../protocol';

export const TABLE_TEXT = {
  notInTable: '표 안에 커서를 두고 다시 해 주세요.',
  needSelection: '합칠 칸을 먼저 고르세요.',
  sizeArg: '표 크기는 3x4처럼 적어 주세요.',
  sideArg: '표 너비와 높이는 표 너비 120처럼 밀리미터로 적어 주세요.',
  sideRange: '표 너비와 높이는 2에서 2000mm까지입니다.',
  moveNested: '칸 안의 표는 문단 사이로 옮길 수 없습니다. 잘라내어 옮길 곳에 붙여 주세요.',
  moveTop: '표 위에 문단이 없어 더 올릴 수 없습니다.',
  moveBottom: '표 아래에 문단이 없어 더 내릴 수 없습니다.',
  moveSideEffect: '표를 거기로 옮기면 고칠 수 없는 다른 곳이 바뀌어 그대로 두었습니다.',
  seatStale: '그사이 문서가 바뀌어 표를 그대로 두었습니다. 다시 끌어 주세요.',
  colorArg: '색은 노랑·연두·하늘·분홍·회색이나 #rrggbb로 적어 주세요.',
  borderArg: '테두리는 모두·바깥·없음이나 점선 0.5 빨강처럼 적어 주세요. 선은 실선·파선·긴파선·점선·일점쇄선·이점쇄선·이중선·삼중선입니다.',
  borderWidth: `테두리 굵기는 ${BORDER_WIDTHS_MM.join('·')}mm 중 하나로 적어 주세요.`,
  cellArg: '칸 가운데나 칸 여백 3, 칸 너비 같게처럼 적어 주세요. 글을 놓을 자리는 위·가운데·아래입니다.',
  padArg: '칸 여백은 칸 여백 3이나 칸 여백 왼쪽 3처럼 밀리미터로 적어 주세요.',
  padRange: '칸 여백은 0에서 20mm까지입니다.',
  rowArg: '줄 높이는 줄 높이 10이나 줄 높이 같게처럼 적어 주세요.',
  rowRange: '줄 높이는 1에서 200mm까지입니다.',
  equalOne: '같게 나눌 칸이 하나뿐입니다. 두 칸 이상 골라 주세요.',
  equalUneven: '줄마다 칸의 경계가 다르거나 합친 칸에 가린 줄이 있어 같게 나눌 수 없습니다.',
  titleArg: '제목 줄은 /제목 줄, /제목 줄 2, /제목 줄 없음처럼 적어 주세요.',
  titleTop: '제목 줄은 표의 맨 위 줄부터입니다. 맨 위 줄을 넣어 고르거나, 고른 칸 없이 다시 해 주세요.',
  titleRows: '제목 줄은 맨 위 10줄까지이고 표 전체일 수는 없습니다. 합친 칸이 걸친 줄도 함께 셉니다.',
  titleNone: '이 표에는 제목 줄이 없습니다.',
  lineStale: '그사이 표가 바뀌어 금을 옮기지 않았습니다. 다시 끌어 주세요.',
  borderCrossed: '합친 칸이 엇갈려 있어 고른 칸의 선만 바꿀 수 없습니다. 맞닿은 칸까지 골라 다시 해 주세요.',
  splitArg: '나누기는 2x1처럼 적어 주세요.',
  /** 계획에 글이 없는 곳(합치지 않은 칸을 `/나누기`만 쳤을 때). */
  notMerged: '합친 칸이 아닙니다. 나누려면 /나누기 2x1처럼 적어 주세요.',
  /** 계획에 글이 없는 곳(커서가 없는 문서에서 `/표`). */
  noCaret: '표를 넣을 곳에 커서를 두고 다시 해 주세요.',
  // 핵심부 문구와 글자 그대로
  cellsNotRect: '네모 모양으로 고른 칸만 합칠 수 있습니다.',
  lastRow: '표의 줄을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.',
  lastCol: '표의 칸을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.',
  tableSize: '표는 1x1부터 200x20까지 만들 수 있습니다.',
  tooNarrow: '칸이 너무 좁아져서 할 수 없습니다.',
  sideEffect: '고칠 수 없는 다른 곳이 함께 바뀌어 그대로 두었습니다.',
  // 화면 글귀
  oneRow: '표에 줄이 하나뿐이라 지울 수 없습니다. 표를 지우려면 /표지우기를 쓰세요.',
  oneCol: '표에 칸이 하나뿐이라 지울 수 없습니다. 표를 지우려면 /표지우기를 쓰세요.',
  deleteSideEffect: '이 표를 지우면 고칠 수 없는 다른 곳이 바뀌어 그대로 두었습니다.',
  createSideEffect: '여기에 표를 넣으면 고칠 수 없는 다른 곳이 바뀌어 넣지 않았습니다.',
  locked: '이 표는 원본 서식을 지키려고 잠겨 있습니다.',
  /** ODT 표의 줄·칸·모양을 바꾸려 할 때(마지막 칸의 Tab 따위). */
  odtShape: '이 표는 줄과 칸을 바꿀 수 없습니다. 셈식이나 보호된 칸이 든 표는 원본 그대로 둡니다.',
  /** 받은 줄과 칸이 하나도 남지 않게 지우는 것도 여기 든다. */
  odtShapeDelete: '여기는 지울 수 없습니다. 원래 있던 줄과 칸이 하나는 남아야 표의 모양을 지킬 수 있고, 셈식이나 보호된 칸이 든 표는 원본 그대로 둡니다.',
  /** 지울 줄이나 칸에 그림·각주·메모처럼 화면에 보이지 않는 것이 들었다. */
  deleteUnseen: '지울 곳에 화면에 보이지 않는 것(그림이나 각주 따위)이 들어 있어 지우지 않았습니다.',
  odtTable: 'ODT에서는 표를 넣고 지우고 줄과 칸, 글을 고칠 수 있습니다. 표의 모양은 아직 바꿀 수 없습니다.',
  toolLabel: '표 도구',
  /** 제 차례에 보니 고른 칸이 없어졌거나 표를 다시 읽지 못했다. */
  lost: '표가 바뀌어 하지 않았습니다. 칸을 다시 골라 주세요.',
  /** 표를 고친 뒤 바뀐 표를 제때 읽지 못했다. */
  late: '바뀐 표를 아직 읽지 못해 하지 않았습니다. 잠시 뒤에 다시 해 주세요.',
  /** S를 미룬 사이 글을 치거나 다른 곳을 눌렀다. */
  splitPassed: '그사이 글을 치거나 다른 곳을 눌러 칸 나누기를 열지 않았습니다.',
  grid: '모두 보기에서는 표를 고칠 수 없습니다. 쪽을 눌러 돌아간 뒤 고치세요.',
  // 칸 붙여넣기
  pasteOutside: (n: number): string => `표 밖의 ${n}칸`,
  pasteLocked: (n: number): string => `잠긴 ${n}칸`,
  pasteKept: (n: number): string => `안에 표나 그림이 든 ${n}칸`,
  pasteCovered: (n: number): string => `합친 칸에 가린 ${n}칸`,
  pasteSkipped: (what: string): string => `${what}은 넣지 않았습니다.`,
  cutKept: (n: number): string => `안에 표나 그림이 든 ${n}칸은 지우지 않았습니다.`,
  pasteTooMany: (max: number): string => `한 번에 ${max.toLocaleString('ko-KR')}칸까지 넣을 수 있습니다. 나누어 붙여 주세요.`,
  pasteTooLong: '붙일 글이 너무 깁니다. 나누어 붙여 주세요.',
  pasteAllLocked: '잠긴 칸이 있어 넣지 않았습니다. 그 칸을 빼고 다시 붙여 주세요.',
  pasteNoTable: '표를 읽지 못해 넣지 않았습니다. 다시 해 주세요.',
  pasteAsText: '여기에는 표를 넣을 수 없어 글로 넣었습니다.',
  pasteBare: '여기에는 칸의 모양을 옮길 수 없어 글만 넣었습니다.',
  pasteLeftObjects: '여기에는 표나 그림을 옮길 수 없어 넣지 않았습니다.',
  pasteOnlyObjects: '복사한 칸에 글이 없습니다. 안에 든 표나 그림까지 넣으려면 본문이나 표의 빈칸에 커서를 두거나, 넣을 칸을 고르고 붙여 주세요.',
  pasteBigAsText: '표로 만들기에는 커서 글로 넣었습니다.',
} as const;

/** 배경 색 이름 다섯(명령 표 그대로). `#rgb`는 받지 않는다. */
export const FILL_COLORS: readonly { name: string; hex: string }[] = [
  { name: '노랑', hex: '#fff2cc' },
  { name: '연두', hex: '#e2efda' },
  { name: '하늘', hex: '#ddebf7' },
  { name: '분홍', hex: '#fce4d6' },
  { name: '회색', hex: '#d9d9d9' },
];

/** 읽어 주기(aria-live) 글. */
export const announceText = {
  rowInserted: '줄 넣음',
  rowsDeleted: (n: number): string => (n > 1 ? `줄 ${n}개 지움` : '줄 지움'),
  colInserted: '칸 넣음',
  colsDeleted: (n: number): string => (n > 1 ? `칸 ${n}개 지움` : '칸 지움'),
  merged: (n: number): string => `칸 ${n}개 합침`,
  split: '칸 나눔',
  widthChanged: '칸 너비 바꿈',
  fillChanged: '배경 바꿈',
  borderChanged: '테두리 바꿈',
  aligned: { top: '칸 위로 맞춤', middle: '칸 가운데로 맞춤', bottom: '칸 아래로 맞춤' },
  padChanged: '칸 여백 바꿈',
  lined: { left: '세로줄 왼쪽 맞춤', center: '세로줄 가운데 맞춤', right: '세로줄 오른쪽 맞춤', none: '세로줄 맞춤 없앰' },
  titleSet: '제목 줄 정함. 표가 다음 쪽으로 이어지면 되풀이됩니다.',
  titleHidden: '제목 줄 정함. 이 표는 쪽에서 나뉘지 않아 되풀이되지는 않습니다.',
  titleCleared: '제목 줄 없앰',
  rowChanged: '줄 높이 바꿈',
  rowLowered: '줄 높이 바꿈. 글보다 낮아지지는 않습니다.',
  equal: { width: '칸 너비를 같게 함', height: '줄 높이를 같게 함' },
  /** 이미 그런 모양이라 핵심부가 아무것도 고치지 않았다(수정 번호가 그대로다). */
  unchanged: '바뀐 것이 없습니다.',
  sized: '표 크기 바꿈',
  moved: '표 옮김',
  seated: { inline: '표를 글자처럼 놓음', block: '표가 자리를 차지하게 놓음', wrap: '글이 표를 둘러싸게 놓음' },
  rowKept: '바뀐 것이 없습니다. 줄은 글보다 낮아지지 않습니다.',
  created: '표 넣음',
  deleted: '표 지움',
  selected: (rows: number, cols: number): string => `칸 ${rows}줄 ${cols}칸 고름`,
  selectionCleared: '칸 고르기 풀림',
} as const;

/**
 * 핵심부 오류 코드의 화면 글. 줄(칸)이 하나뿐인 표의 `LAST_ROW`·`LAST_COL`과 표 지우기·넣기의 `SIDE_EFFECT_LOCKED`는
 * 화면 글귀로 바꾸고, 나머지는 핵심부 문구와 같다. 표 쪽 코드가 아니면 null(`PART_LOCKED` 따위는 부르는 쪽이 기존 길로).
 */
export function tableErrorText(code: ErrorCode, ctx: { cmdKind?: string; rows?: number; cols?: number } = {}): string | null {
  switch (code) {
    case 'CELLS_NOT_RECT':
      return TABLE_TEXT.cellsNotRect;
    case 'LAST_ROW':
      return ctx.rows === 1 ? TABLE_TEXT.oneRow : TABLE_TEXT.lastRow;
    case 'LAST_COL':
      return ctx.cols === 1 ? TABLE_TEXT.oneCol : TABLE_TEXT.lastCol;
    case 'TABLE_SIZE':
      return TABLE_TEXT.tableSize;
    case 'BAD_POSITION':
      return ctx.cmdKind === 'TableMove' ? TABLE_TEXT.moveBottom : null;
    case 'BAD_ARGS':
      if (ctx.cmdKind === 'TableEqualize') return TABLE_TEXT.equalUneven;
      if (ctx.cmdKind === 'TableBorder') return TABLE_TEXT.borderCrossed;
      return ctx.cmdKind === 'TableTitle' ? TABLE_TEXT.titleRows : null;
    case 'TABLE_TOO_NARROW':
      return TABLE_TEXT.tooNarrow;
    case 'SIDE_EFFECT_LOCKED':
      if (ctx.cmdKind === 'TableDelete') return TABLE_TEXT.deleteSideEffect;
      if (ctx.cmdKind === 'TableCreate') return TABLE_TEXT.createSideEffect;
      if (ctx.cmdKind === 'TableMove') return TABLE_TEXT.moveSideEffect;
      if (/^TableDelete(Rows|Cols)$/.test(ctx.cmdKind ?? '')) return TABLE_TEXT.deleteUnseen;
      return TABLE_TEXT.sideEffect;
    case 'ODT_EDIT_UNSUPPORTED':
      // 표 넣기는 표가 아닌 다른 고침 거절과 같은 글로 알린다.
      if (ctx.cmdKind === 'TableCreate') return null;
      if (/^TableDelete(Rows|Cols)$/.test(ctx.cmdKind ?? '')) return TABLE_TEXT.odtShapeDelete;
      return /^TableInsert(Row|Col)$/.test(ctx.cmdKind ?? '') ? TABLE_TEXT.odtShape : TABLE_TEXT.odtTable;
    default:
      return null;
  }
}
