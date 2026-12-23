// 링크 열기(Ctrl/⌘를 누른 채 누르기)의 화면 글. 묻지 않고 열지 않는다.
export const LINK_TEXT = {
  label: '링크',
  web: '브라우저로 열까요?',
  mail: '메일 프로그램으로 열까요?',
  /** 파일·책갈피·다른 프로그램의 주소. */
  closed: '열지 않는 주소입니다',
  why: '웹 주소(http, https)와 메일 주소만 엽니다.',
  address: '주소',
  open: '열기',
  cancel: '닫기',
  failed: '링크를 열지 못했습니다. 주소를 확인해 주세요.',
} as const;
