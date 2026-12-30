// PDF 내보내기·인쇄 카드의 화면 글(첫 바퀴 B4). 핵심부 오류 문구는 핵심부가 준다.

export const EXPORT_TEXT = {
  pdfTitle: 'PDF로 내보내기',
  printTitle: '인쇄',
  close: '닫기',
  nameLabel: '파일 이름',
  placeLabel: '저장할 곳',
  placeBeside: '원본과 같은 폴더',
  rangeLabel: '쪽 범위',
  rangePlaceholder: '비워 두면 모든 쪽 (예: 1-3, 5)',
  exportButton: '내보내기',
  elsewhere: '다른 곳에…',
  printerLabel: '프린터',
  defaultPrinter: '기본',
  copiesLabel: '부수',
  duplexLabel: '양면',
  noDuplex: '이 프린터는 양면을 지원하지 않습니다.',
  printButton: '인쇄',
  busy: '잠시만 기다려 주세요…',
  // 알림·오류 한 줄
  noDoc: '문서를 연 뒤에 쓸 수 있습니다.',
  saveFirst: '이 문서는 먼저 저장해야 PDF로 내보낼 수 있습니다.',
  rangeError: '쪽 범위를 확인해 주세요. 예: 1-3, 5',
  noPrinter: '프린터가 없습니다. PDF로 저장해 보세요.',
  printSkipped: '그사이 다른 것을 눌러 인쇄 카드를 열지 않았습니다. 다시 인쇄를 눌러 주세요.',
  copiesError: '부수는 1부터 99까지입니다.',
  exportFailed: 'PDF를 만들지 못했습니다. 파일은 그대로입니다.',
  printFailed: '인쇄하지 못했습니다. 프린터 상태를 확인해 주세요.',
} as const;

/** 부수 칸의 한계. 핵심부 `print::MAX_COPIES`와 같다. */
export const COPIES_MIN = 1;
export const COPIES_MAX = 99;

/** 한글 낱말 끝 글자에 받침이 있고 ㄹ이 아니면 "으로", 아니면 "로"(영어·숫자 이름은 "로"). */
export function ro(word: string): string {
  const last = [...word.trimEnd()].pop();
  if (!last) return '로';
  const c = last.codePointAt(0)!;
  if (c < 0xac00 || c > 0xd7a3) return '로';
  const jong = (c - 0xac00) % 28;
  return jong === 0 || jong === 8 ? '로' : '으로';
}

/** 내보낸 알림: "보고서.pdf로 내보냈습니다". */
export function exportedText(name: string): string {
  return `${name}${ro(name)} 내보냈습니다`;
}

/** 글자가 그림으로 들어간 쪽 알림: "3쪽의 …" / "3, 5쪽의 …". 비면 null. */
export function pathsWarning(pages: readonly number[]): string | null {
  if (pages.length === 0) return null;
  return `${pages.join(', ')}쪽의 글자는 그림으로 들어가 선택과 검색이 되지 않습니다`;
}

/** 인쇄를 보낸 알림: "Office_Laser로 보냈습니다". */
export function printedText(printer: string): string {
  return `${printer}${ro(printer)} 보냈습니다`;
}

/** 문서 이름의 확장자(`.hwp`·`.hwpx` 따위)를 `.pdf`로. 앱의 저장 대화 상자(`pdf_place.rs`)가 처음 채우는 이름과 같은 규칙. */
export function pdfNameOf(docName: string): string {
  const m = /^(.+)\.[A-Za-z0-9]{1,5}$/.exec(docName);
  return `${m ? m[1] : docName}.pdf`;
}

/** 부수 칸 글 → 1..99. 숫자가 아니거나 비면 1. */
export function clampCopies(text: string): number {
  const n = Number.parseInt(text.replace(/[^0-9]/g, ''), 10);
  if (!Number.isFinite(n)) return COPIES_MIN;
  return Math.min(COPIES_MAX, Math.max(COPIES_MIN, n));
}
