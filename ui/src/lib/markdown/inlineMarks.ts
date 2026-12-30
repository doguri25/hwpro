// 마크다운 글자 표시: 막대·글쇠로 되는 것(굵게·기울임·취소선)과, 치는 대로 바꾸기(`**글**`·`*글*`·`` `글` ``)의 알아보기.
import type { DocCaps } from '../format/docCaps';
import { isLetterCmdName } from '../format/formatCmds';
import type { CharProps } from '../protocol';

/** 마크다운에 적을 수 있는 글자 모양 명령. */
const NAMES = new Set(['굵게', '기울임', '취소선']);
export const isMarkCmdName = (name: string): boolean => NAMES.has(name);

/** 이 형식의 문서에 모양 명령 `name`을 보낼 수 있나. */
export const canLook = (caps: Pick<DocCaps, 'format' | 'letters' | 'marks'>, name: string): boolean =>
  caps.format || (caps.letters && isLetterCmdName(name)) || (caps.marks && isMarkCmdName(name));

/** 닫는 기호로 완성된 표시. 자리는 문단 안 글자(스칼라) 수, `typed`만 이번에 친 글의 문자열 길이(닫는 기호까지). */
export interface InlineMark {
  key: 'bold' | 'italic' | 'code';
  /** 기호 한쪽의 글자 수. */
  size: number;
  /** 여는 기호의 첫 자리. */
  open: number;
  /** 닫는 기호의 끝 자리. */
  end: number;
  typed: number;
}

/** 이 글자를 친 때만 앞 글을 본다. */
export const hasMarkSign = (text: string): boolean => /[*`]/.test(text);

// 여는 기호 앞이 영문·숫자면(기울임은 한글도) 곱하기·별표 따위로 본다: `2**3**`, `가*나*`. 역빗금으로 막은 기호도 아니다.
// 기호 안쪽 끝은 빈칸이 아니어야 한다(마크다운이 그렇게 읽는다).
const RULES: { key: InlineMark['key']; size: number; at: RegExp }[] = [
  { key: 'bold', size: 2, at: /(?:^|[^A-Za-z0-9*\\])(\*\*[^\s*\\](?:[^*]*[^\s*\\])?\*\*)$/u },
  { key: 'italic', size: 1, at: /(?:^|[^\p{L}\p{N}*\\])(\*[^\s*\\](?:[^*]*[^\s*\\])?\*)$/u },
  { key: 'code', size: 1, at: /(?:^|[^A-Za-z0-9`\\])(`[^`]*[^\s`][^`]*`)$/u },
];

const count = (s: string) => Array.from(s).length;
/** 닫히지 않은 백틱이 있다: 코드를 치는 중이므로 `*`는 그냥 글자다. */
const inTicks = (s: string) => (s.split('`').length - 1) % 2 === 1;

/** 문단 맨 앞부터 커서까지 `before`인 자리에 `typed`를 칠 때, 그 안에서 처음 완성되는 표시. */
export function inlineMark(before: string, typed: string): InlineMark | null {
  const all = before + typed;
  for (let to = before.length + 1; to <= all.length; to++) {
    if (!hasMarkSign(all[to - 1])) continue;
    const text = all.slice(0, to);
    for (const { key, size, at } of RULES) {
      const whole = at.exec(text)?.[1];
      if (whole === undefined) continue;
      const head = text.slice(0, to - whole.length);
      if (key !== 'code' && (inTicks(head) || inTicks(whole))) continue;
      return { key, size, open: count(head), end: count(text), typed: to - before.length };
    }
  }
  return null;
}

/** 마크다운에 적을 수 있는 글자 값뿐인가. */
export const onlyMarks = (p: CharProps): boolean =>
  Object.entries(p).every(([k, v]) => v == null || k === 'bold' || k === 'italic' || k === 'strike' || k === 'code');
