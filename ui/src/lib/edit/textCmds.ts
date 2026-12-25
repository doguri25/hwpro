// 여러 줄 글을 명령 열로: 넣기와 나누기를 번갈아. 위치는 앞 명령 결과로 계산한다(핵심부가 차례로 해석한다).
import type { CharProps, EditCmd, TextPos } from '../protocol';

/** 다음 문단 처음. 칸 안이면 마지막 칸 단계의 para를 올린다. */
export function nextPara(p: TextPos): TextPos {
  if (p.cell.length === 0) return { ...p, para: p.para + 1, offset: 0, cell: [] };
  const cell = p.cell.map((c) => ({ ...c }));
  cell[cell.length - 1].para += 1;
  return { ...p, offset: 0, cell };
}

/**
 * `look`(다음 글 모양)를 주면 넣은 글만 덮는 글자 모양이 따라온다. 첫 줄은 넣자마자 입힌다: 그 뒤에 나눈 문단이 그 모양을 이으므로 빈 줄로
 * 끝나도 이어 칠 글이 그 모양이다. 나머지 줄은 마지막 글 줄 바로 뒤에 한 번에 입힌다(뒤에 원래 글이 있으면 그 글의 모양으로 들어간다).
 */
export function textToCmds(at: TextPos, text: string, look?: CharProps | null): EditCmd[] {
  const cmds: EditCmd[] = [];
  if (text === '') return cmds;
  const lines = text.split(/\r\n|\r|\n/);
  let cur: TextPos = { ...at, cell: at.cell.map((c) => ({ ...c })) };
  const first = lines.findIndex((l) => l !== '');
  const last = lines.length - 1 - [...lines].reverse().findIndex((l) => l !== '');
  // 아직 입히지 않은 글의 처음.
  let from: TextPos | null = null;
  lines.forEach((line, i) => {
    if (line !== '') {
      cmds.push({ kind: 'InsertText', at: cur, text: line });
      const end = { ...cur, offset: cur.offset + Array.from(line).length };
      from ??= cur;
      if (look && (i === first || i === last)) {
        cmds.push({ kind: 'FormatChars', start: from, end, props: look });
        from = null;
      }
      cur = end;
    }
    if (i < lines.length - 1) {
      cmds.push({ kind: 'SplitParagraph', at: cur });
      cur = nextPara(cur);
    }
  });
  return cmds;
}

/**
 * 각주 번호(`after`: `Caret.after`)의 바로 뒤에서 하는 글 고치기: 첫 넣기나 나누기만 번호 뒤에 하도록 바꾼다. 그다음부터는 글자 자리가
 * 번호를 앞서므로 그대로 맞다. 나누기에는 뒤에서 하는 명령이 없어(번호가 다음 문단으로 따라간다) 빈칸 하나를 넣고 그 뒤에서 나눈 다음
 * 빈칸을 지우고, 커서를 새 문단에 둔다. `after`가 없으면 그대로다.
 */
export function behindNote(cmds: EditCmd[], after: number | undefined): EditCmd[] {
  const i = after === undefined ? -1 : cmds.findIndex((c) => c.kind === 'InsertText' || c.kind === 'SplitParagraph');
  const c = cmds[i];
  if (after === undefined || (c?.kind !== 'InsertText' && c?.kind !== 'SplitParagraph')) return cmds;
  // 옛 맥의 웹뷰(사파리 15)에는 배열의 with·toSpliced가 없다.
  const put = (...now: EditCmd[]): EditCmd[] => [...cmds.slice(0, i), ...now, ...cmds.slice(i + 1)];
  if (c.kind === 'InsertText') return put({ ...c, kind: 'InsertTextAfter', control: after });
  const next = { ...c.at, offset: c.at.offset + 1 };
  return put(
    { kind: 'InsertTextAfter', at: c.at, control: after, text: ' ' },
    { kind: 'SplitParagraph', at: next },
    { kind: 'DeleteRange', from: c.at, to: next },
    { kind: 'InsertText', at: nextPara(c.at), text: '' },
  );
}
