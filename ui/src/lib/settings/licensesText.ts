// `/설정`의 "쓴 꾸러미와 허가서" 구역 글(두 번째 바퀴 L1). 허가서 글 자체는 scripts/notices.mjs가 만든 파일을 읽어 그대로 보인다.
export const LICENSES_TEXT = {
  title: '쓴 꾸러미와 허가서',
  /** 한글 파일 형식 공개 문서를 참고한 제품이 표시해야 하는 문구(글자 그대로). */
  hancom: '본 제품은 한글과컴퓨터의 한글 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.',
  intro: '빛글에 들어 있는 남의 코드와 글꼴, 음성 모델의 저작권 알림과 허가서입니다.',
  show: '글 보기',
  hide: '접기',
  loading: '불러오는 중…',
  failed: '허가서 글을 불러오지 못했습니다.',
  boxLabel: '쓴 꾸러미와 허가서 글',
} as const;

/** 허가서 글을 읽어 온다. 글이 크므로(수백 KB) 열 때 처음 불러오도록 따로 묶인 조각으로 둔다. */
export async function loadNoticesText(): Promise<string> {
  const m = await import('../../../../src-tauri/resources/THIRD-PARTY-NOTICES.txt?raw');
  return m.default;
}
