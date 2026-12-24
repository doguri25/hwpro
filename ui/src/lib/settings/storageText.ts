// `/설정`의 "이 컴퓨터에 두는 것" 구역 글. 종류 이름과 크기 글은 모두 제거(`wipeText.ts`)의 것을 쓴다. 경로는 넣지 않는다.
export const STORAGE_TEXT = {
  title: '이 컴퓨터에 두는 것',
  intro: '빛글이 이 컴퓨터에 따로 두는 것입니다. 저장한 문서는 저장한 자리에 있습니다.',
  loading: '세는 중…',
  loadFailed: '크기를 세지 못했습니다.',
  nothing: '아직 둔 것이 없습니다.',
  open: '폴더 열기',
  openFailed: '폴더를 열지 못했습니다.',
} as const;
