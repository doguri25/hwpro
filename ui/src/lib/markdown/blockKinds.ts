// 마크다운 문단의 종류(제목·목록): 줄머리 기호 알아보기와 입력 막대 명령(`/제목 2`·`/글머리표`·`/번호`·`/본문`).
import type { CommandItem } from '../chrome/commandList';
import type { BlockKind, EditCmd, TextPos } from '../protocol';
import { parseSwitch } from '../format/units';

export const BLOCK_TEXT = {
  headingRange: '제목은 1에서 6까지입니다.',
  bodyHint: '보통 문단',
  listArg: '목록은 이름만 적으면 됩니다. 보통 문단으로 되돌리려면 /본문을 써 주세요.',
  spaceHint: (mark: string) => `${mark} 다음 빈칸`,
} as const;

/** 완성된 줄머리 기호. `typed`는 이번에 친 글 가운데 기호의 빈칸까지, `length`는 문단 맨 앞부터 빈칸까지의 글자 수. */
export interface BlockMark {
  block: BlockKind;
  typed: number;
  length: number;
}

// 번호는 1만 받는다: 핵심부의 새 목록은 1부터 센다. 다른 수를 받으면 사용자가 친 수가 바뀐다(`5. 3. 어린이날` → `1. 3. 어린이날`).
const MARK = /^(#{1,6}|[-*+]|1[.)]) /;

/** 문단 맨 앞부터 커서까지 `before`인 자리에 `typed`를 칠 때, 그 안의 빈칸이 줄머리 기호를 완성하면 그 기호. */
export function blockMark(before: string, typed: string): BlockMark | null {
  const m = MARK.exec(before + typed);
  if (!m || m[0].length <= before.length) return null;
  const mark = m[1];
  const block: BlockKind = mark[0] === '#' ? { kind: 'heading', value: mark.length } : { kind: mark[0] === '1' ? 'number' : 'bullet' };
  return { block, typed: m[0].length - before.length, length: m[0].length };
}

const NAMES = new Set(['제목', '글머리표', '번호', '본문']);
export const isBlockCmdName = (name: string): boolean => NAMES.has(name);

/** 막대 명령을 고침으로. 범위는 고른 문단 모두(없으면 커서 문단)이고, `say`는 읽어 주기 글이다. */
export function blockCmd(name: string, arg: string, sel: { start: TextPos; end: TextPos }): { cmd: EditCmd; say: string } | { error: string } {
  const to = (block: BlockKind, say: string) => ({ cmd: { kind: 'SetBlockKind' as const, start: sel.start, end: sel.end, block }, say });
  if ((name === '글머리표' || name === '번호') && !(parseSwitch(arg) ?? arg.trim() === '')) return { error: BLOCK_TEXT.listArg };
  if (name === '글머리표') return to({ kind: 'bullet' }, name);
  if (name === '번호') return to({ kind: 'number' }, name);
  if (name === '본문') return to({ kind: 'body' }, name);
  const level = arg.trim() === '' ? '1' : arg.trim();
  return /^[1-6]$/.test(level) ? to({ kind: 'heading', value: Number(level) }, `제목 ${level}`) : { error: BLOCK_TEXT.headingRange };
}

/** 명령 목록의 종류 줄(마크다운에서만). `name`이 그대로 명령 글이다. */
export function blockItems(opts: { disabled?: boolean } = {}): CommandItem[] {
  const row = (name: string, hint: string): CommandItem => ({ id: `block:${name}`, name, hint, ...(opts.disabled ? { disabled: true } : {}) });
  return [
    ...[1, 2, 3, 4, 5, 6].map((n) => row(`제목 ${n}`, BLOCK_TEXT.spaceHint('#'.repeat(n)))),
    row('글머리표', BLOCK_TEXT.spaceHint('-')),
    row('번호', BLOCK_TEXT.spaceHint('1.')),
    row('본문', BLOCK_TEXT.bodyHint),
  ];
}
