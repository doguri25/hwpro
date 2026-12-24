// 입력 막대 글을 찾기·바꾸기로 해석한다. 순수 함수(화면과 무관).
import type { FindOptions } from '../protocol';

export interface FindQuery {
  find: string;
  replace: string | null;
  /** 따옴표 밖에 적은 찾는 법. 켠 것만 있다. */
  options: FindOptions;
  /** 따옴표 밖에서 알아듣지 못한 말. 없으면 빈 글. 있으면 바꾸지 않는다: 버린 말이 바꿀 곳을 좁히는 조건이었을 수 있다. */
  rest: string;
}

/** 찾는 법을 이어 적는 빈칸과 부호. */
const GAP = String.raw`[\s,，、.·ㆍ•;+&/]`;
/** 찾는 법 뒤에 붙는 이음말. 다른 낱말의 첫 글자("과거")가 아니게 뒤를 본다. */
const LINK = String.raw`(?:만|과|와|하고|이고|그리고|및|으로|로|을|를)(?=${GAP}|["“”'‘’]|띄어쓰기|대소문자|온\s*낱말|$)`;

/** 따옴표 밖에 적는 낱말. null은 원래 하는 대로라 읽고 넘어가는 말이다. 앞엣것부터 견준다. */
const WORDS: [RegExp, keyof FindOptions | null][] = [
  [/^띄어쓰기[는를]?\s*무시(하고|하기|해서)?/, 'ignoreSpace'],
  [/^대소문자[는를]?\s*(무시(하고|하기|해서)?|상관\s*없이|안\s*(가림|가리고|가리기)|가리지\s*않(기|고)|구분\s*(안\s*(함|하고)|없이|하지\s*않(기|고)))/, null],
  // 모르는 뒷말이 붙으면 거꾸로 켤 수 있으니 켜지 않는다.
  [new RegExp(String.raw`^대소문자[는를]?(\s*(가리기|가려서|가리고|구분(하기|해서|하고)?))?(?=${GAP}*($|["“”'‘’]|띄어쓰기|온\s*낱말|${LINK}))`), 'matchCase'],
  [/^온\s*낱말/, 'wholeWord'],
];
const JOINT = new RegExp(`^(?:${GAP}+|${LINK})`);
/** 알아듣지 못한 말 한 토막. */
const STRAY = new RegExp(String.raw`^(?:(?!${GAP})[^"“”'‘’])+`);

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
 * 찾기 방식이 아니면 null. `"찾을 말" "바꿀 말" 띄어쓰기 무시, 온 낱말`처럼 찾는 법은 닫은 따옴표 뒤 어디에나 적고, 쉼표나 이음말로
 * 이어도 된다. 모르는 말은 `rest`에 모으고 마저 읽는다. 찾을 말이 비었으면 거기서 그친다.
 */
export function parseFindQuery(raw: string): FindQuery | null {
  const s = raw.trimStart();
  const kind = kindOf(s[0]);
  if (!kind) return null;
  const first = readQuoted(s, 0, kind);
  const q: FindQuery = { find: first.text, replace: null, options: {}, rest: '' };
  if (first.text === '') return q;
  let strayEnd = -1;
  const stray = (from: number, to: number) => {
    q.rest += (q.rest === '' || from === strayEnd ? '' : ' ') + s.slice(from, to);
    return (strayEnd = to);
  };
  for (let i = first.next; i < s.length; ) {
    const quote = kindOf(s[i]);
    if (quote) {
      const { text, next } = readQuoted(s, i, quote);
      if (q.replace === null) [q.replace, i] = [text, next];
      else i = stray(i, next);
      continue;
    }
    const at = s.slice(i);
    const word = WORDS.map(([re, key]) => ({ key, size: re.exec(at)?.[0].length ?? 0 })).find((w) => w.size > 0);
    if (word?.key) q.options[word.key] = true;
    const size = word?.size ?? JOINT.exec(at)?.[0].length;
    i = size === undefined ? stray(i, i + STRAY.exec(at)![0].length) : i + size;
  }
  return q;
}

/** Ctrl/Cmd+F가 막대에 넣을 값: '"' + (한 문단 안 선택 글이면 그 글). 줄바꿈이 든 글·null은 버린다. */
export function findBarValue(selected: string | null): string {
  if (selected === null || /[\r\n]/.test(selected)) return '"';
  return '"' + selected;
}
