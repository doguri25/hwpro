// 마크다운 원문 보기(`/원문`)의 화면 글.
const num = (n: number) => n.toLocaleString('en-US');

export const SOURCE_TEXT = {
  commandName: '원문',
  commandHint: '마크다운 기호가 그대로 보이는 글을 종이 옆에 펼치기',
  noDoc: '원문을 볼 문서를 먼저 여세요.',
  notMd: '원문 보기는 마크다운 문서에서만 됩니다.',
  failed: '원문을 읽지 못했습니다.',
  title: '원문',
  about: '지금 저장하면 파일에 이렇게 적힙니다. 이곳에서는 볼 수만 있습니다.',
  empty: '아직 적은 글이 없습니다.',
  changed: '고친 줄',
  more: (n: number) => `너무 길어 뒤의 ${num(n)}줄은 보이지 않습니다.`,
  help: '↑↓ 옮기기 · Enter 종이의 그 문단으로 · Esc 닫기',
};
