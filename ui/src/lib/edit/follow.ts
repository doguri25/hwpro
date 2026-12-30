// 자리 지킴이의 셈: 고침 명령 하나가 글 자리 `pos`(글자 사이의 넣을 곳)를 어디로 옮기는가. 모르면 null(잃었다).
// 지킨 자리에 딱 넣은 글은 뒤에 선다(자리는 그대로). 문단 번호는 그릇마다(본문, 칸 안) 따로 센다.
import type { ControlShift, EditCmd, EditResult, PicRef, TableRef, TextPos } from '../protocol';

// ---- 밀리는 컨트롤 순번 ----
// 그림, 쪽 번호, 머리말·꼬리말, 감추기, 메모는 글 자리를 차지하지 않지만 문단의 컨트롤 목록에 끼거나 빠져, 같은 문단에 달린 것(그림·
// 표·각주)의 순번이 밀린다. 커서·선택, 고른 그림·표, 지킴이가 모두 이 셈을 쓴다.

/** 묶음과 그 답이 민 것(차례대로 맞춘다). 그림은 명령과 답의 그림으로, 쪽 컨트롤과 빈 글로 바꿔 사라진 메모는 답에 실린 것으로 안다. */
export function shiftsOf(cmds: readonly EditCmd[], result: EditResult): ControlShift[] {
  const [cmd] = cmds;
  if (cmds.length === 1 && (cmd.kind === 'InsertPicture' || cmd.kind === 'InsertBox')) return result.picture ? [{ at: result.picture, delta: 1 }] : [];
  if (cmds.length === 1 && cmd.kind === 'DeletePicture') return [{ at: cmd.target, delta: -1 }];
  return result.shifts ?? [];
}

type Path = Pick<TextPos, 'section' | 'para' | 'cell'>;

/** `x`의 길이 `at`의 그릇·문단을 지나는가. */
function under(x: Path, at: PicRef): boolean {
  if (x.section !== at.section || x.para !== at.para || x.cell.length < at.cell.length) return false;
  return at.cell.every((s, i) => x.cell[i].control === s.control && x.cell[i].cell === s.cell && x.cell[i].para === s.para);
}

/** 그 문단의 순번 `n`이 무엇이 되는가. 지워진 것이면 null. */
function renumber(n: number, { at, delta }: ControlShift): number | null {
  if (delta > 0) return n >= at.control ? n + 1 : n;
  return n === at.control ? null : n > at.control ? n - 1 : n;
}

/** 글 자리(또는 칸 길)의 순번을 옮긴다. 지워진 것 안이었으면 null. */
export function shiftPos<T extends Path>(x: T, shift: ControlShift): T | null {
  const d = shift.at.cell.length;
  if (!under(x, shift.at) || x.cell.length === d) return x;
  const control = renumber(x.cell[d].control, shift);
  return control === null ? null : { ...x, cell: x.cell.map((s, i) => (i === d ? { ...s, control } : s)) };
}

const shiftAll = (pos: TextPos, shifts: readonly ControlShift[]) => shifts.reduce<TextPos | null>((at, s) => at && shiftPos(at, s), pos);

/** 컨트롤 하나(그림·표, `Caret.after`의 각주)를 가리키는 자리를 옮긴다. 지워진 것이면 null. */
export function shiftRef(ref: PicRef, shift: ControlShift): PicRef | null {
  if (!under(ref, shift.at)) return ref;
  if (ref.cell.length > shift.at.cell.length) return shiftPos(ref, shift);
  const control = renumber(ref.control, shift);
  return control === null ? null : { ...ref, control };
}

/** 커서 `pos`의 `Caret.after`(그 문단의 각주 순번)를 옮긴다. */
export function shiftAfter(pos: TextPos, after: number | undefined, shift: ControlShift): number | undefined {
  if (after === undefined) return undefined;
  return shiftRef({ section: pos.section, para: pos.para, cell: pos.cell, control: after }, shift)?.control;
}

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

/** 용지·모양은 글 자리를 옮기지 않는다. */
const STAYS = new Set<EditCmd['kind']>([
  'SetPage', 'SetPicture', 'ShapePicture', 'PictureCaption', 'SetBox', 'FormatChars', 'FormatParas', 'ApplyStyle', 'PasteFormat', 'SetBlockKind', 'TableMoveLine', 'TableFill',
  'TableBorder', 'TableAlign', 'TablePad', 'TableTitle', 'TableRowHeight', 'TableEqualize', 'TableSet', 'TableCaption', 'SetMemo',
]);

/** 답의 커서가 `cmds[i]`의 것이면 그 답: 하나만 보냈거나, 고른 글을 지우고 붙인 묶음의 붙이기. */
const answerOf = (cmds: readonly EditCmd[], i: number, result: EditResult): EditResult | null =>
  cmds.length === 1 || (i === cmds.length - 1 && cmds[i].kind === 'PasteRich') ? result : null;

/** `result`는 그 명령의 답이다(묶음이면 null): 합친 자리처럼 명령만으로는 모르는 것을 읽는다. */
export function follow(pos: TextPos, cmd: EditCmd, result: EditResult | null): TextPos | null {
  if (STAYS.has(cmd.kind)) return pos;
  switch (cmd.kind) {
    case 'InsertPicture':
    case 'InsertBox':
      // 어디에 끼었는지는 답이 알려 준다. 모르면 그 문단에 달린 것 안의 자리는 모른다.
      if (result?.picture) return shiftAll(pos, shiftsOf([cmd], result));
      return pos.cell.length > 0 && pos.para === cmd.at.para ? null : pos;
    case 'DeletePicture':
      return shiftPos(pos, { at: cmd.target, delta: -1 });
    case 'SetPageNumber':
    case 'MakeZone':
    case 'DropZone':
    case 'SplitOddEven':
    case 'HideOnFirst':
    case 'AddMemo':
    case 'DropMemo':
    case 'SetLink':
    case 'AddBookmark':
    case 'DropBookmark':
      // 어느 문단에 끼거나 빠졌는지는 답만 안다.
      return result ? shiftAll(pos, shiftsOf([cmd], result)) : pos.cell.length > 0 ? null : pos;
    case 'InsertText':
    case 'InsertTextAfter': {
      const d = cmd.at.cell.length;
      if (!onPath(pos, cmd.at) || pos.cell.length !== d || paraAt(pos, d) !== paraAt(cmd.at, d) || pos.offset <= cmd.at.offset) return pos;
      return { ...pos, offset: pos.offset + [...cmd.text].length };
    }
    case 'PasteRich': {
      // 몇 문단을 넣었는지는 명령에 없다: 답의 커서(붙인 글의 끝)로 안다.
      const d = cmd.at.cell.length;
      if (!onPath(pos, cmd.at) || paraAt(pos, d) < paraAt(cmd.at, d)) return pos;
      if (!result) return null;
      const end = result.caret.pos;
      const more = paraAt(end, d) - paraAt(cmd.at, d);
      if (paraAt(pos, d) > paraAt(cmd.at, d)) return withPara(pos, d, paraAt(pos, d) + more);
      // 그 문단에 달린 것이 어느 쪽으로 가는지는 모른다.
      if (pos.cell.length > d) return more > 0 ? null : pos;
      if (pos.offset <= cmd.at.offset) return pos;
      return { ...withPara(pos, d, paraAt(end, d)), offset: end.offset + pos.offset - cmd.at.offset };
    }
    case 'InsertZoneField': {
      const d = cmd.at.cell.length;
      if (!onPath(pos, cmd.at) || pos.cell.length !== d || paraAt(pos, d) !== paraAt(cmd.at, d) || pos.offset <= cmd.at.offset) return pos;
      return { ...pos, offset: pos.offset + 1 };
    }
    case 'ReplaceRange': {
      const { start, end, text } = cmd;
      const d = start.cell.length;
      // 빈 글로 바꾸면 거기 걸린 메모도 사라져 뒤에 달린 것의 순번이 당겨진다.
      if (pos.cell.length > d) return result ? shiftAll(pos, shiftsOf([cmd], result)) : pos;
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
      // 잠긴 문단 앞이라 앞 문단에서 했다. 답의 커서가 그 문단이면 정말 나눈 것(뒤가 하나씩 밀린다), 앞 문단이면
      // 빈 문단에 표시만 켠 것이다.
      if (result && result.skipped > 0) {
        if (result.caret.pos.para !== cmd.at.para) return pos;
        const d = cmd.at.cell.length;
        const mine = paraAt(pos, d);
        return mine >= paraAt(cmd.at, d) ? withPara(pos, d, mine + 1) : pos;
      }
      // 구역 첫 문단은 맨 앞에서도 나눈다(표시만 켤 수 없다).
      return cmd.at.offset > 0 || cmd.at.para === 0 ? split(pos, cmd.at) : pos;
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
    // 차례가 몇 줄인지, 어느 차례를 고쳤는지는 화면이 모른다.
    case 'MakeToc':
      return !cmd.refresh && onPath(pos, cmd.at) && paraAt(pos, 0) < cmd.at.para ? pos : null;
    case 'TableCreate':
    case 'TablePasteNew': {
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
    case 'TablePaste': {
      // 칸 번호는 그대로지만 붙은 칸의 글은 딴 글이다. 칸의 처음은 언제나 있다.
      const t = cmd.table;
      const d = t.cell.length;
      if (pos.section !== t.section || pos.para !== t.para || pos.cell.length <= d) return pos;
      return pos.cell.length === d + 1 && pos.cell[d].para === 0 && pos.offset === 0 ? pos : null;
    }
    case 'TableMove': {
      const from = cmd.table.para;
      const to = cmd.para + (cmd.after ? 1 : 0);
      const now = result?.cells?.table;
      if (pos.section !== cmd.table.section) return pos;
      if (pos.para === from && pos.cell[0]?.control === cmd.table.control) return now ? { ...pos, para: now.para, cell: [{ ...pos.cell[0], control: now.control }, ...pos.cell.slice(1)] } : null;
      if (pos.para < Math.min(from, to)) return pos;
      if (!now) return null;
      // 표가 구역의 첫 문단이 되면 첫 문단에 달린 것의 순번이 달라진다.
      if (to === 0 && pos.para === 0 && pos.cell.length > 0) return null;
      if (to <= from) return pos.para < from ? { ...pos, para: pos.para + 1 } : null;
      // 뒤로 갔다: 표만 든 문단이면 문단째 갔고(사이가 하나씩 당겨진다), 아니면 새 문단이 생겼다.
      const whole = now.para === to - 1;
      if (pos.para === from) return null;
      return pos.para < to ? { ...pos, para: pos.para - (whole ? 1 : 0) } : { ...pos, para: pos.para + (whole ? 0 : 1) };
    }
    default:
      // 각주 넣기·지우기 등: 같은 본문 문단에 달린 것의 번호가 밀린다.
      return 'at' in cmd && typeof cmd.at === 'object' && pos.cell.length > 0 && pos.para === cmd.at.para ? null : pos;
  }
}

/** 묶음 하나를 지난 표의 자리. 없어졌거나, 줄과 칸이 달라졌거나, 어디로 갔는지 모르면 null. 칸 안의 글만 바뀌면 그대로다. */
export function followTable(table: TableRef, cmds: readonly EditCmd[], result: EditResult): TableRef | null {
  let at: TextPos | null = { section: table.section, para: table.para, offset: 0, cell: [...table.cell, { control: table.control, cell: 0, para: 0 }] };
  cmds.forEach((c, i) => (at = at && follow(at, c, answerOf(cmds, i, result))));
  return at && { section: at.section, para: at.para, cell: at.cell.slice(0, -1), control: at.cell[at.cell.length - 1].control };
}

/** 묶음 하나(요청 하나)를 지난 자리. 여러 곳 바꾸기(모두 바꾸기)는 따라가지 않는다. */
export function followAll(pos: TextPos, cmds: readonly EditCmd[], result: EditResult): TextPos | null {
  if (cmds.filter((c) => c.kind === 'ReplaceRange').length > 1) return null;
  let at: TextPos | null = pos;
  cmds.forEach((c, i) => (at = at && follow(at, c, answerOf(cmds, i, result))));
  return at;
}
