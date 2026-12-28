// 받은 공문의 기한(`/공문`)의 화면 글.
const num = (n: number) => n.toLocaleString('en-US');
const UNSEEN = '본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등)은 살피지 않았습니다.';

export const BRIEF_TEXT = {
  commandName: '공문',
  commandHint: '받은 문서에서 기한 찾기',
  noDoc: '기한을 찾을 문서를 먼저 여세요.',
  none: '이 문서에서 기한을 찾지 못했습니다.',
  unseen: UNSEEN,
  title: (n: number) => (n > 0 ? `기한 ${num(n)}곳` : '기한은 찾지 못했습니다'),
  look: '기한인지 살펴볼 날짜',
  capped: (n: number) => `기한을 먼저 담아 모두 ${num(n)}곳까지만 보입니다. 빠진 날짜가 있습니다.`,
  help: '↑↓ 옮기기 · Enter 그 자리로 · Esc 닫기',
  failed: '기한을 찾지 못했습니다. 다시 한번 해 보세요.',
} as const;
