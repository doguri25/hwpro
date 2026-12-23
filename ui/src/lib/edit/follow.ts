// 자리 지킴이의 셈: 고침 명령 하나가 글 자리 `pos`(글자 사이의 넣을 곳)를 어디로 옮기는가. 모르면 null(잃었다).
// 지킨 자리에 딱 넣은 글은 뒤에 선다(자리는 그대로). 문단 번호는 그릇마다(본문, 칸 안) 따로 센다.
import type { EditCmd, EditResult, TextPos } from '../protocol';

/** `pos`가 든 그릇의 `depth`째(0 = 본문) 문단 번호. */
const paraAt = (p: TextPos, depth: number): number => (depth === 0 ? p.para : p.cell[depth - 1].para);

const withPara = (p: TextPos, depth: number, para: number): TextPos =>
  depth === 0 ? { ...p, para } : { ...p, cell: p.cell.map((s, i) => (i === depth - 1 ? { ...s, para } : s)) };

/** `at`이 선 문단 목록(본문, 또는 어느 칸)이 `pos`의 길 위에 있는가. */
function onPath(pos: TextPos, at: TextPos): boolean {
  const d = at.cell.length;
  if (pos.section !== at.section || pos.cell.length < d) return false;
  if (d === 0) return true;
  if (pos.para !== at.para) return false;
  return at.cell.every((s, i) => {
    const mine = pos.cell[i];
    return mine.control === s.control && mine.cell === s.cell && (i === d - 1 || mine.para === s.para);
  });
}

/** `pos`가 `para` 문단에 달린 것(표의 칸, 각주) 안인가. */
const inside = (pos: TextPos, depth: number, para: number) => pos.cell.length > depth && paraAt(pos, depth) === para;

/** 문단 `at`의 `offset`에서 둘로 나눈다. */
function split(pos: TextPos, at: TextPos): TextPos | null {
  const d = at.cell.length;
  const para = paraAt(at, d);
  const mine = paraAt(pos, d);
  if (mine > para) return withPara(pos, d, mine + 1);
  if (mine < para) return pos;
  // 그 문단에 달린 표·각주가 어느 쪽으로 가는지는 모른다.
  if (pos.cell.length > d) return null;
  return pos.offset > at.offset ? { ...withPara(pos, d, para + 1), offset: pos.offset - at.offset } : pos;
}

/** 쪽 번호·용지·모양은 글 자리를 옮기지 않는다. 그림은 글 자리를 차지하지 않는다. */
const STAYS = new Set<EditCmd['kind']>([
  'SetPageNumber', 'SetPage', 'InsertPicture', 'SetPicture', 'DeletePicture', 'FormatChars', 'FormatParas', 'ApplyStyle', 'SetBlockKind',
  'TableMoveLine', 'TableFill', 'TableBorder', 'MakeZone', 'DropZone', 'SplitOddEven', 'HideOnFirst',
]);

/** `result`는 그 명령 하나만 보낸 답이다(묶음이면 null): 합친 자리처럼 명령만으로는 모르는 것을 읽는다. */
export function follow(pos: TextPos, cmd: EditCmd, result: EditResult | null): TextPos | null {
  if (STAYS.has(cmd.kind)) return pos;
  switch (cmd.kind) {
    case 'InsertText':
    case 'InsertTextAfter': {
      const d = cmd.at.cell.length;
      if (!onPath(pos, cmd.at) || pos.cell.length !== d || paraAt(pos, d) !== paraAt(cmd.at, d) || pos.offset <= cmd.at.offset) return pos;
      return { ...pos, offset: pos.offset + [...cmd.text].length };
    }
    case 'InsertZoneField': {
      const d = cmd.at.cell.length;
      if (!onPath(pos, cmd.at) || pos.cell.length !== d || paraAt(pos, d) !== paraAt(cmd.at, d) || pos.offset <= cmd.at.offset) return pos;
      return { ...pos, offset: pos.offset + 1 };
    }
    case 'ReplaceRange': {
      const { start, end, text } = cmd;
      const d = start.cell.length;
      if (!onPath(pos, start) || pos.cell.length !== d || paraAt(pos, d) !== paraAt(start, d) || pos.offset <= start.offset) return pos;
      return { ...pos, offset: pos.offset < end.offset ? start.offset : pos.offset + [...text].length - (end.offset - start.offset) };
    }
    case 'DeleteRange': {
      const { from, to } = cmd;
      const d = from.cell.length;
      if (!onPath(pos, from)) return pos;
      const [first, last, mine] = [paraAt(from, d), paraAt(to, d), paraAt(pos, d)];
      if (mine < first) return pos;
      if (mine > last) return withPara(pos, d, mine - (last - first));
      // 지운 범위에 걸친 문단에 달린 표는 함께 지워졌을 수 있다.
      if (pos.cell.length > d) return null;
      if (mine === first && pos.offset <= from.offset) return pos;
      if (mine === last && pos.offset >= to.offset) return { ...withPara(pos, d, first), offset: from.offset + pos.offset - to.offset };
      return { ...withPara(pos, d, first), offset: from.offset };
    }
    case 'SplitParagraph':
      return onPath(pos, cmd.at) ? split(pos, cmd.at) : pos;
    case 'PageBreak': {
      if (!onPath(pos, cmd.at) || !cmd.on) return pos;
      // 잠긴 문단 앞이라 앞 문단 끝에서 나눴다: 그 문단부터 뒤가 하나씩 밀린다.
      if (result && result.skipped > 0) {
        const d = cmd.at.cell.length;
        const mine = paraAt(pos, d);
        return mine >= paraAt(cmd.at, d) ? withPara(pos, d, mine + 1) : pos;
      }
      return cmd.at.offset > 0 ? split(pos, cmd.at) : pos;
    }
    case 'JoinWithPrevious': {
      const d = cmd.at.cell.length;
      const para = paraAt(cmd.at, d);
      if (!onPath(pos, cmd.at) || para === 0) return pos;
      const mine = paraAt(pos, d);
      if (mine > para) return withPara(pos, d, mine - 1);
      if (mine < para) return inside(pos, d, para - 1) ? null : pos;
      // 앞 문단의 길이는 답의 커서가 알려 준다.
      if (pos.cell.length > d || !result) return null;
      return { ...withPara(pos, d, para - 1), offset: result.caret.pos.offset + pos.offset };
    }
    case 'TableCreate': {
      // 새 문단이 몇 개 생기는지는 그 문단의 글에 달렸다: 앞쪽 자리만 그대로고 나머지는 모른다.
      if (!onPath(pos, cmd.at)) return pos;
      const d = cmd.at.cell.length;
      const [mine, para] = [paraAt(pos, d), paraAt(cmd.at, d)];
      return mine < para || (mine === para && pos.cell.length === d && pos.offset < cmd.at.offset) ? pos : null;
    }
    case 'TableDelete':
    case 'TableInsertRow':
    case 'TableInsertCol':
    case 'TableDeleteRows':
    case 'TableDeleteCols':
    case 'TableMerge':
    case 'TableSplit': {
      // 그 표(가 달린 문단) 안의 자리는 칸 번호가 달라졌을 수 있다.
      const t = cmd.table;
      return pos.section === t.section && pos.para === t.para && pos.cell.length > t.cell.length ? null : pos;
    }
    default:
      // 각주 넣기·지우기 등: 같은 본문 문단에 달린 것의 번호가 밀린다.
      return 'at' in cmd && typeof cmd.at === 'object' && pos.cell.length > 0 && pos.para === cmd.at.para ? null : pos;
  }
}

/** 묶음 하나(요청 하나)를 지난 자리. 여러 곳 바꾸기(모두 바꾸기)는 따라가지 않는다. */
export function followAll(pos: TextPos, cmds: readonly EditCmd[], result: EditResult): TextPos | null {
  if (cmds.filter((c) => c.kind === 'ReplaceRange').length > 1) return null;
  let at: TextPos | null = pos;
  for (const c of cmds) at = at && follow(at, c, cmds.length === 1 ? result : null);
  return at;
}
