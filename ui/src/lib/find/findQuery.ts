// 입력 막대 글을 찾기·바꾸기로 해석한다. 순수 함수(화면과 무관).

export interface FindQuery {
  find: string;
  replace: string | null;
}

// inputMode.ts의 QUOTES와 같은 여섯 글자를 두 갈래로 나눈다.
const DOUBLE = ['"', '“', '”'];
const SINGLE = ["'", '‘', '’'];

function kindOf(c: string | undefined): string[] | null {
  if (c === undefined) return null;
  if (DOUBLE.includes(c)) return DOUBLE;
  if (SINGLE.includes(c)) return SINGLE;
  return null;
}

/** `s[from]`가 연 따옴표일 때 그 갈래의 따옴표가 다시 나오는 데까지 읽는다. 못 닫으면 끝까지. */
function readQuoted(s: string, from: number, kind: string[]): { text: string; next: number } {
  let i = from + 1;
  let text = '';
  while (i < s.length && !kind.includes(s[i])) text += s[i++];
  return { text, next: i < s.length ? i + 1 : i };
}

/** 찾기 방식이 아니면 null. 찾을 말이 비면 { find: '', replace: null }. */
export function parseFindQuery(raw: string): FindQuery | null {
  const s = raw.trimStart();
  const kind = kindOf(s[0]);
  if (!kind) return null;
  const first = readQuoted(s, 0, kind);
  let i = first.next;
  while (i < s.length && /\s/.test(s[i])) i++;
  const kind2 = kindOf(s[i]);
  if (!kind2 || first.text === '') return { find: first.text, replace: null };
  return { find: first.text, replace: readQuoted(s, i, kind2).text };
}

/** Ctrl/Cmd+F가 막대에 넣을 값: '"' + (한 문단 안 선택 글이면 그 글). 줄바꿈이 든 글·null은 버린다. */
export function findBarValue(selected: string | null): string {
  if (selected === null || /[\r\n]/.test(selected)) return '"';
  return '"' + selected;
}
