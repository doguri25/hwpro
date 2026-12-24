// 입력 막대 글을 찾기·바꾸기로 해석한다. 순수 함수(화면과 무관).
import type { FindOptions } from '../protocol';

export interface FindQuery {
  find: string;
  replace: string | null;
  /** 따옴표 밖에 적은 찾는 법. 켠 것만 있다. */
  options: FindOptions;
}

/** 따옴표 밖에 적는 낱말. null은 원래 하는 대로라 읽고 넘어가는 말이다. 앞엣것부터 견준다. */
const WORDS: [RegExp, keyof FindOptions | null][] = [
  [/^띄어쓰기\s*무시/, 'ignoreSpace'],
  [/^대소문자\s*(무시|상관\s*없이|안\s*가림|가리지\s*않기|구분\s*(안\s*함|없이|하지\s*않기))/, null],
  // 모르는 뒷말이 붙으면 거꾸로 켤 수 있으니 켜지 않는다.
  [/^대소문자(\s*(가리기|가려서|구분))?(?=\s*($|["“”'‘’]|띄어쓰기|온\s*낱말))/, 'matchCase'],
  [/^온\s*낱말/, 'wholeWord'],
];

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

/**
 * 찾기 방식이 아니면 null. `"찾을 말" "바꿀 말" 띄어쓰기 무시`처럼 찾는 법은 닫은 따옴표 뒤 어디에나 적는다. 찾을 말이 비었거나 모르는
 * 글이 나오면 거기서 그친다.
 */
export function parseFindQuery(raw: string): FindQuery | null {
  const s = raw.trimStart();
  const kind = kindOf(s[0]);
  if (!kind) return null;
  const first = readQuoted(s, 0, kind);
  const q: FindQuery = { find: first.text, replace: null, options: {} };
  if (first.text === '') return q;
  for (let i = first.next; ; ) {
    while (i < s.length && /\s/.test(s[i])) i++;
    const kind2 = q.replace === null ? kindOf(s[i]) : null;
    if (kind2) {
      const second = readQuoted(s, i, kind2);
      q.replace = second.text;
      i = second.next;
      continue;
    }
    const word = WORDS.map(([re, key]) => ({ key, size: re.exec(s.slice(i))?.[0].length ?? 0 })).find((w) => w.size > 0);
    if (!word) return q;
    if (word.key) q.options[word.key] = true;
    i += word.size;
  }
}

/** Ctrl/Cmd+F가 막대에 넣을 값: '"' + (한 문단 안 선택 글이면 그 글). 줄바꿈이 든 글·null은 버린다. */
export function findBarValue(selected: string | null): string {
  if (selected === null || /[\r\n]/.test(selected)) return '"';
  return '"' + selected;
}
