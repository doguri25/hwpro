// 받은 문서의 메모 보기(`/메모`)의 화면 글. 읽기만 한다.
const num = (n: number) => n.toLocaleString('en-US');

export const MEMO_TEXT = {
  commandName: '메모',
  commandHint: '받은 문서에 달린 메모 보기',
  /** 메모가 든 문서를 열었을 때 한 번. */
  opened: (n: number) => `메모 ${num(n)}개가 있습니다. /메모로 봅니다.`,
  none: '이 문서에는 메모가 없습니다.',
  noDoc: '메모를 볼 문서를 먼저 여세요.',
  title: (n: number) => `메모 ${num(n)}개`,
  /** 메모에 적힌 글이 없다. */
  empty: '(적힌 글 없음)',
  page: (n: number) => `${num(n)}쪽`,
  /** 묶은 개체 안처럼 커서가 갈 수 없는 자리. */
  nowhere: '자리를 보일 수 없음',
  capped: (n: number) => `앞의 ${num(n)}개만 보입니다.`,
  help: '↑↓ 옮기기 · Enter 그 자리로 · Esc 닫기',
  failed: '메모를 읽지 못했습니다. 다시 한번 해 보세요.',
} as const;
