// 되돌리기 기록의 화면 글귀.
export const UNDO_TEXT = {
  /** 메모리 한도를 넘어 오래된 기록을 버렸다. */
  forgot: (n: number) => `문서가 커서 오래된 되돌리기 기록부터 비웁니다. 앞의 고침 ${n.toLocaleString('en-US')}번은 이제 되돌릴 수 없습니다.`,
} as const;
