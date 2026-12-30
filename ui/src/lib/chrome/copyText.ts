// 사본으로 저장의 화면 글.
export const COPY_TEXT = {
  commandName: '사본',
  commandHint: '원본은 두고 따로 저장',
  button: '사본으로 저장',
  /** 고른 이름에 확장자가 덧붙을 수 있어 실제 이름을 말한다. 원본을 보고 있지 않으면 "지금은…"을 뺀다. */
  saved: (name: string, watching = true) => `사본을 저장했습니다: ${name}.` + (watching ? ' 지금은 원본을 고치고 있습니다.' : ''),
  /** 새 폴더에 함께 두지 못한 그림(마크다운). */
  picturesLeft: (count: number | undefined) => (count ? ` 그림 ${count}개는 함께 두지 못했습니다. 그 그림은 새 폴더에서 보이지 않을 수 있습니다.` : ''),
  open: '사본 열기',
  nameTaken: '그 이름의 파일이 이미 있거나 지금 열어 둔 문서입니다. 다른 이름을 골라 주세요.',
  gone: '사본 파일을 찾을 수 없습니다. 옮겼거나 지운 것 같습니다.',
  browserNoDialog: '사본은 앱에서만 저장할 수 있습니다.',
} as const;
