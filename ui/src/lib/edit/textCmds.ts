// 여러 줄 글을 명령 열로: 넣기와 나누기를 번갈아. 위치는 앞 명령 결과로 계산한다(핵심부가 차례로 해석한다).
import type { EditCmd, TextPos } from '../protocol';

/** 다음 문단 처음. 칸 안이면 마지막 칸 단계의 para를 올린다. */
export function nextPara(p: TextPos): TextPos {
  if (p.cell.length === 0) return { ...p, para: p.para + 1, offset: 0, cell: [] };
  const cell = p.cell.map((c) => ({ ...c }));
  cell[cell.length - 1].para += 1;
  return { ...p, offset: 0, cell };
}

export function textToCmds(at: TextPos, text: string): EditCmd[] {
  const cmds: EditCmd[] = [];
  if (text === '') return cmds;
  const lines = text.split(/\r\n|\r|\n/);
  let cur: TextPos = { ...at, cell: at.cell.map((c) => ({ ...c })) };
  lines.forEach((line, i) => {
    if (line !== '') {
      cmds.push({ kind: 'InsertText', at: cur, text: line });
      cur = { ...cur, offset: cur.offset + Array.from(line).length };
    }
    if (i < lines.length - 1) {
      cmds.push({ kind: 'SplitParagraph', at: cur });
      cur = nextPara(cur);
    }
  });
  return cmds;
}
