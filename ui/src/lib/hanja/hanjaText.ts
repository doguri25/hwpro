// 한자 바꾸기(`/한자`)의 글귀.
export const HANJA_TEXT = {
  commandName: '한자',
  commandHint: '고른 글이나 커서 앞 낱말을 한자로',
  keys: 'F9',
  paren: '괄호에 한자',
  toHangul: (hanja: string) => `${hanja}의 소리로 바꾸기`,
  finding: '한자를 찾는 중입니다…',
  /** 바꿀 것이 없는 까닭. */
  noWord: '한자로 바꿀 낱말을 고르거나, 낱말 바로 뒤에 커서를 두고 다시 하세요.',
  none: (word: string) => `'${word}'에 맞는 한자가 없습니다.`,
  noMatch: (query: string) => `'${query}'에 맞는 뜻이 없습니다.`,
  many: '한 문단 안의 낱말만 바꿀 수 있습니다.',
  pick: '고른 칸이나 그림은 한자로 바꿀 수 없습니다. 글을 고르세요.',
  grid: '모두 보기에서는 한자로 바꿀 수 없습니다. 쪽을 눌러 돌아간 뒤 하세요.',
  changed: '그사이 글이 바뀌어 한자로 바꾸지 않았습니다. 다시 하세요.',
  failed: '한자 목록을 읽지 못했습니다. 다시 한번 해 보세요.',
  choose: '목록에서 ↑↓로 골라 Enter를 눌러 주세요.',
} as const;

/** 한자를 찾는 막대의 글. 뒤에 뜻을 이어 적는다. */
export const HANJA_BAR = '/한자 ';
