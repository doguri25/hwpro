// 형식별로 되는 일을 한 곳에 모은다. 화면은 형식 이름을 직접 비교하지 않고 `docCaps(format)`만 본다.
// 형식 값은 문자열로 받는다(ODT 형식은 `DocFormat`에 들어오기 전에도 여기서 정해 둔다).

export interface DocCaps {
  /** 글자·문단 모양(글자 도구·모양 글쇠·모양 `/` 명령)을 보낼 수 있나. */
  format: boolean;
  /** `format`이 안 되는 형식에서 굵게·기울임·취소선만은 되나(글자 도구에 이 셋만 보인다). */
  marks: boolean;
  /** 문단 종류(제목·목록)를 줄머리 기호와 `/제목`·`/글머리표`·`/번호`·`/본문`으로 정하나. */
  blocks: boolean;
  /** 문단 안에서 줄만 나누나(Shift+Enter). */
  breaks: boolean;
  /** 받은 문서에 메모가 있을 수 있나(`/메모`). */
  memos: boolean;
  /** 고른 글에 새 메모를 달 수 있나(hwpx만). */
  addMemo: boolean;
  /** 받은 양식에 채울 곳(누름틀)이 있을 수 있나(Tab, `/채울곳`). */
  slots: boolean;
  /** 표의 짜임과 모양(줄·칸 더하기와 빼기, 너비, 배경, 테두리)을 고치나. 칸 안의 글은 이것과 상관없다. */
  tables: boolean;
  /** 지난 모습(`/기록`)과 받은 원본으로 되돌리기가 되나. */
  history: boolean;
  /** 모양이 안 될 때 알리는 한 줄. 되는 형식은 빈 글. */
  note: string;
  /** 지난 모습이 안 될 때 알리는 한 줄. 되는 형식은 빈 글. */
  historyNote: string;
}

export const MD_FORMAT_NOTE = '마크다운으로 적을 수 없는 서식입니다.';
export const ODT_FORMAT_NOTE = 'ODT에서는 아직 서식을 바꿀 수 없습니다.';
export const NO_HISTORY_NOTE = '이 형식은 지난 모습을 남기지 않습니다.';

const ALL: DocCaps = { format: true, marks: false, blocks: false, breaks: true, memos: true, addMemo: false, slots: true, tables: true, history: true, note: '', historyNote: '' };

/** 형식(`DocSummary.format`)별로 되는 일. 모르는 형식·null은 한글 문서와 같다(모두 됨). */
export function docCaps(format: string | null | undefined): DocCaps {
  switch (format) {
    case 'hwpx':
      return { ...ALL, addMemo: true };
    case 'md':
      return { format: false, marks: true, blocks: true, breaks: false, memos: false, addMemo: false, slots: false, tables: false, history: false, note: MD_FORMAT_NOTE, historyNote: NO_HISTORY_NOTE };
    case 'odt':
      return { format: false, marks: false, blocks: false, breaks: false, memos: false, addMemo: false, slots: false, tables: false, history: false, note: ODT_FORMAT_NOTE, historyNote: NO_HISTORY_NOTE };
    default:
      return ALL;
  }
}
