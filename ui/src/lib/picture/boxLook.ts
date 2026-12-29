// 글상자의 선과 배경: 입력 막대의 글(`/글상자 선 점선 0.5 빨강`, `/글상자 배경 노랑`)을 바꿀 값으로 읽는다. 적는 법은 표의 테두리와 같다.
import { parseColor } from '../format/units';
import type { BoxEdge, BoxFill } from '../protocol';
import { parseLine } from '../table/tableCmds';
import { FILL_COLORS, TABLE_TEXT } from '../table/tableText';
import { BOX_LOOK_TEXT } from './pictureText';

/** 바꿀 것. 없는 것은 그대로 둔다. */
export interface BoxChange { edge?: BoxEdge; fill?: BoxFill }

/** `/글상자` 뒤의 글. 빈 글이면 null이다(새로 넣거나 고르기). */
export function parseBoxLook(arg: string): BoxChange | { error: string } | null {
  const [what, ...words] = arg.trim().split(/\s+/);
  const rest = words.join(' ');
  if (what === '') return null;
  if (what === '선') {
    if (rest === '없음') return { edge: { line: null } };
    const line = parseLine(rest, { arg: BOX_LOOK_TEXT.lineArg, width: TABLE_TEXT.borderWidth });
    if ('error' in line) return line;
    return line.line ? { edge: line } : { error: BOX_LOOK_TEXT.lineArg };
  }
  if (what === '배경') {
    if (rest === '없음') return { fill: { color: null } };
    const color = FILL_COLORS.find((c) => c.name === rest)?.hex ?? parseColor(rest);
    return color ? { fill: { color } } : { error: BOX_LOOK_TEXT.fillArg };
  }
  return { error: BOX_LOOK_TEXT.what };
}
