// 형식별로 되는 일을 한 곳에 모은다. 화면은 형식 이름을 직접 비교하지 않고 `docCaps(format)`만 본다.
// 형식 값은 문자열로 받는다(ODT 형식은 `DocFormat`에 들어오기 전에도 여기서 정해 둔다).

export interface DocCaps {
  /** 글자·문단 모양(글자 도구·모양 글쇠·모양 `/` 명령)을 보낼 수 있나. */
  format: boolean;
  /** `format`이 안 되는 형식에서 글자 모양(굵기부터 장평까지)은 모두 되나. 문단 모양은 안 된다. */
  letters: boolean;
  /** `format`이 안 되는 형식에서 굵게·기울임·취소선만은 되나(글자 도구에 이 셋만 보인다). */
  marks: boolean;
  /** 문단 종류(제목·목록)를 줄머리 기호와 `/제목`·`/글머리표`·`/번호`·`/본문`으로 정하나. */
  blocks: boolean;
  /** `format`이 안 되는 형식에서 문단을 글머리표·번호 목록이나 보통 문단으로 바꾸나(`/글머리표`·`/번호`·`/본문`). 제목은 `blocks`가 정한다. */
  lists: boolean;
  /** 문단 안에서 줄만 나누나(Shift+Enter). */
  breaks: boolean;
  /** 링크를 걸고 떼나(`/링크`). */
  links: boolean;
  /** 책갈피를 달고 지우나(`/책갈피`). 링크만 되는 형식에서 문서 안의 갈 곳은 제목이다. */
  bookmarks: boolean;
  /** 받은 문서에 메모가 있을 수 있나(`/메모`). */
  memos: boolean;
  /** 고른 글에 새 메모를 달고, 단 메모를 고치고 지울 수 있나. */
  addMemo: boolean;
  /** 받은 양식에 채울 곳(누름틀)이 있을 수 있나(Tab, `/채울곳`). */
  slots: boolean;
  /** 표의 줄과 칸을 더하고 빼나. 칸 안의 글은 이것과 상관없다. */
  tables: boolean;
  /** 새 표를 만들고 표를 지우나. */
  tableMake: boolean;
  /** 표의 모양(합치기, 너비, 배경, 테두리, 놓는 자리)도 고치나. */
  tableLooks: boolean;
  /** 표의 세로줄마다 가로 맞춤 하나를 정하나(마크다운의 정렬 줄). */
  columnAlign: boolean;
  /** 그림의 크기를 바꾸나. 넣고 지우는 일은 어느 형식이나 된다. */
  pictureSize: boolean;
  /** 그림의 자리, 자르기와 돌리기, 캡션도 고치나. */
  pictureLooks: boolean;
  /** 기호가 그대로 보이는 원문을 펼칠 수 있나(`/원문`). */
  source: boolean;
  /** 차례를 만들고 새로 고치나(`/차례`). */
  toc: boolean;
  /** 모양이 안 될 때 알리는 한 줄. 되는 형식은 빈 글. */
  note: string;
}

export const MD_FORMAT_NOTE = '마크다운으로 적을 수 없는 서식입니다.';
export const ODT_FORMAT_NOTE = 'ODT에서는 아직 할 수 없습니다. 글자 모양과 목록은 바꿀 수 있습니다.';

const ALL: DocCaps = { pictureSize: true, pictureLooks: true, format: true, letters: false, marks: false, blocks: false, lists: false, breaks: true, links: true, bookmarks: true, memos: true, addMemo: true, slots: true, tables: true, tableMake: true, tableLooks: true, columnAlign: false, source: false, toc: true, note: '' };

/** 형식(`DocSummary.format`)별로 되는 일. 모르는 형식·null은 한글 문서와 같다(모두 됨). */
export function docCaps(format: string | null | undefined): DocCaps {
  switch (format) {
    case 'md':
      return { pictureSize: false, pictureLooks: false, format: false, letters: false, marks: true, blocks: true, lists: true, breaks: true, links: true, bookmarks: false, memos: false, addMemo: false, slots: false, tables: true, tableMake: true, tableLooks: false, columnAlign: true, source: true, toc: true, note: MD_FORMAT_NOTE };
    case 'odt':
      return { pictureSize: true, pictureLooks: false, format: false, letters: true, marks: false, blocks: false, lists: true, breaks: true, links: false, bookmarks: false, memos: false, addMemo: false, slots: false, tables: true, tableMake: true, tableLooks: false, columnAlign: false, source: false, toc: false, note: ODT_FORMAT_NOTE };
    default:
      return ALL;
  }
}
