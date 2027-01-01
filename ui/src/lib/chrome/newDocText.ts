// 새 문서(M3f)에서 사용자에게 보이는 글귀. 글자 그대로 쓴다(M3f 계획 "규약 · 글귀").

export const NEW_DOC_TEXT = {
  pillAria: '새 문서',
  /** 탭 줄의 열기 단추. 보이는 글은 짧게, 읽어 주는 이름과 떠오르는 글은 길게. */
  openPill: '열기',
  openPillAria: '문서 열기',
  welcomeButton: '새 문서',
  pillSaved: '새 문서 · 자동 저장됨',
  closeTitle: '이름을 정하지 않은 문서입니다',
  closeBody: '닫으면 이 문서를 다시 열 수 없습니다. 저장할 곳을 정할까요?',
  name: '이름 정하기',
  discard: '버리기',
  cancel: '취소',
  restored: (n: number) => `이름을 정하지 않은 문서 ${n}개를 다시 열었습니다.`,
  browserNoDialog: '저장할 곳을 고르는 창은 앱에서만 열립니다.',
  commandHint: '빈 문서를 새 탭에 만듭니다',
  markdownCommandHint: '빈 마크다운(.md) 문서를 새 탭에 만듭니다',
  odtCommandHint: '빈 ODT(.odt) 문서를 새 탭에 만듭니다',
  openCommandHint: '문서를 골라 엽니다',
  failedTitle: '이 문서를 열지 못했습니다',
  failedBody: '자동 저장해 둔 파일을 읽을 수 없습니다. 버리면 그 파일을 지웁니다.',
  /** doc_new가 실패하면 오류 코드와 상관없이 이 글을 알린다(조율자 결정, M3f T1 뒤). */
  createFailed: '새 문서를 만들지 못했습니다.',
} as const;
