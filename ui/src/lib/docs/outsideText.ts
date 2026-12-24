// 바깥에서 바뀐 파일의 알림 글.
export const OUTSIDE_TEXT = {
  changed: '이 파일이 밖에서 바뀌었습니다.',
  reload: '바뀐 것 불러오기',
  edited: '이 파일이 밖에서 바뀌었습니다. 덮어쓰지 않습니다. 내 고침은 사본으로 저장하고, 탭을 닫았다 열면 바뀐 것이 보입니다.',
  copy: '사본으로 저장',
  again: '다시 불러오기',
  asking: '확인하는 중…',
  loading: '불러오는 중…',
  reloadHint: '밖에서 바뀐 파일을 다시 읽기',
  none: '밖에서 바뀐 것이 없습니다.',
  unseen: '저장이 끝나지 않아 밖에서 바뀐 것이 있는지 확인하지 못했습니다.',
  failed: (why: string) => `불러오지 않았습니다. ${why}`,
  blocked: '저장하지 않은 고침이 있어 불러오지 않았습니다.',
} as const;

export const SESSION_TEXT = {
  waiting: (n: number) => `문서 ${n}개를 지금 찾을 수 없어 열지 않았습니다. 다음에 켤 때 다시 해 봅니다.`,
} as const;
