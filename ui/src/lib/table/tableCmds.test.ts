import { describe, expect, test } from 'vitest';
import type { CellSel, TableCellBox, TableItem, TextPos } from '../protocol';
import { chosenCells, cursorCell, isTableCmd, parseTableCmd, pickTableItem, toEdit, TABLE_COMMANDS, type TableCtx } from './tableCmds';
import { TABLE_TEXT } from './tableText';

const AT = { section: 0, para: 1, cell: [], control: 0 };
const pos = (cell: number, para = 0, offset = 0): TextPos => ({ section: 0, para: 1, offset, cell: [{ control: 0, cell, para }] });
function box(row: number, col: number, rowSpan = 1, colSpan = 1, idx = row * 3 + col): TableCellBox {
  return { row, col, rowSpan, colSpan, x: 0, y: 0, w: 10, h: 10, minW: 1, align: 'middle', start: pos(idx), end: pos(idx, 0, 1) };
}
/** 3x3, (0,0)이 두 칸 가로 합침. */
function table(rows = 3, locked = false): TableItem {
  const cells: TableCellBox[] = [box(0, 0, 1, 2, 0), box(0, 2, 1, 1, 1)];
  for (let r = 1; r < rows; r++) for (let c = 0; c < 3; c++) cells.push(box(r, c, 1, 1, r * 3 + c));
  return { at: AT, anchor: pos(0), page: 0, x: 0, y: 0, w: 30, h: 30, rows, cols: 3, depth: 0, placeW: 30, locked, titleRows: 0, splits: true, placement: 'block', over: [], cells };
}
const sel = (top: number, left: number, bottom: number, right: number): CellSel => ({ table: AT, range: { top, left, bottom, right } });
const ctx = (over: Partial<TableCtx> = {}): TableCtx => ({ caret: pos(4), selection: null, table: table(), ...over });
const run = (text: string, c: TableCtx) => {
  const p = parseTableCmd(text);
  if (p === null || 'error' in p) throw new Error('parse');
  return toEdit(p, c);
};

describe('parseTableCmd', () => {
  test('/표 3x4, 3X4, 3×4; rejects 0x1, 201x1, 1x21 → 표 크기 글귀', () => {
    for (const t of ['/표 3x4', '표 3X4', '/표 3×4', '/표  3 x 4']) expect(parseTableCmd(t)).toEqual({ name: '표', rows: 3, cols: 4 });
    expect(parseTableCmd('/표 200x20')).toEqual({ name: '표', rows: 200, cols: 20 });
    for (const t of ['/표 0x1', '/표 201x1', '/표 1x21', '/표 1x0']) expect(parseTableCmd(t)).toEqual({ error: TABLE_TEXT.tableSize });
    for (const t of ['/표', '/표 abc', '/표 3', '/표 3x', '/표 3x4x5']) expect(parseTableCmd(t)).toEqual({ error: TABLE_TEXT.sizeArg });
  });
  test('non-table text is null', () => {
    expect(parseTableCmd('/굵게')).toBeNull();
    expect(parseTableCmd('')).toBeNull();
    expect(isTableCmd('표', '')).toBe(true);
    expect(isTableCmd('굵게', '')).toBe(false);
    // `/제목 2`는 마크다운의 문단 명령이다.
    for (const arg of ['', '2', '줄거리']) expect(isTableCmd('제목', arg), arg).toBe(false);
    for (const arg of ['줄', '줄 2', '줄 없음']) expect(isTableCmd('제목', arg), arg).toBe(true);
  });
  test('/배경 노랑, #12ab34, 없음; bad color message', () => {
    expect(parseTableCmd('/배경 노랑')).toEqual({ name: '배경', color: '#fff2cc' });
    expect(parseTableCmd('/배경 회색')).toEqual({ name: '배경', color: '#d9d9d9' });
    expect(parseTableCmd('/배경 #12AB34')).toEqual({ name: '배경', color: '#12ab34' });
    expect(parseTableCmd('/배경 없음')).toEqual({ name: '배경', color: null });
    for (const t of ['/배경', '/배경 #fff', '/배경 빨강', '/배경 #12ab3g']) expect(parseTableCmd(t)).toEqual({ error: TABLE_TEXT.colorArg });
  });
  test('/테두리 모두|바깥|없음', () => {
    expect(parseTableCmd('/테두리 모두')).toEqual({ name: '테두리', border: 'all' });
    expect(parseTableCmd('/테두리 바깥')).toEqual({ name: '테두리', border: 'outside' });
    expect(parseTableCmd('/테두리 없음')).toEqual({ name: '테두리', border: 'none' });
    expect(parseTableCmd('/테두리')).toEqual({ error: TABLE_TEXT.borderArg });
    expect(parseTableCmd('/테두리 굵게')).toEqual({ error: TABLE_TEXT.borderArg });
  });
  test('/테두리: kind, width and colour in any order', () => {
    const none = { style: null, width: null, color: null };
    const line = (border: string, l: object) => ({ name: '테두리', border, line: { ...none, ...l } });
    expect(parseTableCmd('/테두리 점선 0.5 빨강')).toEqual(line('all', { style: 'dot', width: 7, color: '#ff0000' }));
    expect(parseTableCmd('/테두리 #00AAff 바깥 이중선 1 mm')).toEqual(line('outside', { style: 'double', width: 10, color: '#00aaff' }));
    expect(parseTableCmd('/테두리 0.12mm')).toEqual(line('all', { width: 1 }));
    expect(parseTableCmd('/테두리 긴 파선')).toEqual(line('all', { style: 'longDash' }));
    expect(parseTableCmd('/테두리 회색')).toEqual(line('all', { color: '#808080' }));
    for (const w of ['0.35', '6', '0']) expect(parseTableCmd(`/테두리 ${w}`), w).toEqual({ error: TABLE_TEXT.borderWidth });
    for (const t of ['없음 점선', '점선 파선', '모두 바깥', '0.5 1', '빨강 파랑', '점선 두껍게', 'constructor']) {
      expect(parseTableCmd(`/테두리 ${t}`), t).toEqual({ error: TABLE_TEXT.borderArg });
    }
    expect(TABLE_TEXT.borderWidth).toContain('0.1·0.12·0.15');
    expect(run('/테두리 바깥 파랑', ctx({ selection: sel(1, 1, 2, 2) }))).toMatchObject({
      cmd: { kind: 'TableBorder', border: 'outside', line: { ...none, color: '#0000ff' } }, say: '테두리 바꿈',
    });
  });
  test('/칸 위|가운데|아래', () => {
    expect(parseTableCmd('/칸 위')).toEqual({ name: '칸', align: 'top' });
    expect(parseTableCmd('칸  가운데 ')).toEqual({ name: '칸', align: 'middle' });
    expect(parseTableCmd('/칸 아래')).toEqual({ name: '칸', align: 'bottom' });
    for (const t of ['/칸', '/칸 옆']) expect(parseTableCmd(t)).toEqual({ error: TABLE_TEXT.cellArg });
  });
  test('/나누기 args', () => {
    expect(parseTableCmd('/나누기')).toEqual({ name: '나누기', into: null });
    expect(parseTableCmd('/나누기 2x1')).toEqual({ name: '나누기', into: [2, 1] });
    expect(parseTableCmd('/나누기 10×10')).toEqual({ name: '나누기', into: [10, 10] });
    for (const t of ['/나누기 0x1', '/나누기 11x1', '/나누기 abc']) expect(parseTableCmd(t)).toEqual({ error: TABLE_TEXT.splitArg });
  });
  test('plain commands ignore the argument', () => {
    for (const n of ['줄위', '줄아래', '칸왼쪽', '칸오른쪽', '줄지우기', '칸지우기', '합치기', '표지우기']) {
      expect(parseTableCmd(`/${n}`)).toEqual({ name: n });
      expect(parseTableCmd(`/${n} 3`)).toEqual({ name: n });
    }
  });
  test('table of commands has the names and groups', () => {
    expect(TABLE_COMMANDS.map((d) => d.name)).toEqual(['표', '줄위', '줄아래', '칸왼쪽', '칸오른쪽', '줄지우기', '칸지우기', '합치기', '나누기', '배경', '테두리', '칸 위', '칸 가운데', '칸 아래', '칸 여백', '칸 너비 같게', '줄 높이', '줄 높이 같게', '제목 줄', '제목 줄 없음', '표 글자처럼', '표 자리 차지', '표 둘러싸기', '표 너비', '표 높이', '표 위로', '표 아래로', '표지우기']);
    expect(TABLE_COMMANDS.filter((d) => d.group === 'insert').map((d) => d.name)).toEqual(['줄위', '줄아래', '칸왼쪽', '칸오른쪽']);
    expect(TABLE_COMMANDS.filter((d) => d.group === 'delete').map((d) => d.name)).toEqual(['줄지우기', '칸지우기', '표지우기']);
  });
});

describe('toEdit', () => {
  test('/표 3x4 sends TableCreate at the caret, also outside a table', () => {
    const c = ctx({ table: null });
    expect(run('/표 3x4', c)).toEqual({ cmd: { kind: 'TableCreate', at: c.caret, rows: 3, cols: 4 }, say: '표 넣음' });
  });
  test('row/col cmds use cursor cell edges (spans) and selection edges', () => {
    // 커서가 (0,0) 가로 합침 칸: 열은 0..1
    const c = ctx({ caret: pos(0) });
    expect(run('/줄위', c)).toMatchObject({ cmd: { kind: 'TableInsertRow', row: 0, below: false } });
    expect(run('/줄아래', c)).toMatchObject({ cmd: { kind: 'TableInsertRow', row: 0, below: true } });
    expect(run('/칸왼쪽', c)).toMatchObject({ cmd: { kind: 'TableInsertCol', col: 0, right: false } });
    expect(run('/칸오른쪽', c)).toMatchObject({ cmd: { kind: 'TableInsertCol', col: 1, right: true }, say: '칸 넣음' });
    const s = ctx({ selection: sel(1, 0, 2, 1) });
    expect(run('/줄위', s)).toMatchObject({ cmd: { kind: 'TableInsertRow', row: 1, below: false }, say: '줄 넣음' });
    expect(run('/줄아래', s)).toMatchObject({ cmd: { kind: 'TableInsertRow', row: 2, below: true } });
    expect(run('/칸왼쪽', s)).toMatchObject({ cmd: { kind: 'TableInsertCol', col: 0, right: false } });
    expect(run('/칸오른쪽', s)).toMatchObject({ cmd: { kind: 'TableInsertCol', col: 1, right: true } });
  });
  test('세로줄 맞춤은 고른 칸들의 첫 칸에서 끝 칸까지로 보낸다', () => {
    const one = toEdit({ name: '맞춤', align: 'center' }, ctx({ selection: sel(1, 0, 2, 1) }));
    const at = (cell: number) => table().cells.find((c) => c.row === 1 && c.col === cell)!.start;
    expect(one).toEqual({ cmd: { kind: 'FormatParas', start: at(0), end: at(1), props: { align: 'center' } }, say: '세로줄 가운데 맞춤' });
    expect(toEdit({ name: '맞춤', align: 'none' }, ctx({ selection: sel(1, 1, 1, 1) }))).toMatchObject({ cmd: { start: at(1), end: at(1), props: { align: 'justify' } } });
  });
  test('delete rows/cols use the cell or the selection', () => {
    expect(run('/줄지우기', ctx())).toEqual({ cmd: { kind: 'TableDeleteRows', table: AT, top: 1, bottom: 1 }, say: '줄 지움' });
    expect(run('/칸지우기', ctx({ caret: pos(0) }))).toEqual({ cmd: { kind: 'TableDeleteCols', table: AT, left: 0, right: 1 }, say: '칸 2개 지움' });
    expect(run('/줄지우기', ctx({ selection: sel(1, 0, 2, 0) }))).toMatchObject({ cmd: { top: 1, bottom: 2 }, say: '줄 2개 지움' });
    expect(run('/칸지우기', ctx({ selection: sel(0, 1, 0, 2) }))).toMatchObject({ cmd: { left: 1, right: 2 } });
  });
  test('one-row table / all rows or cols delete show the plan wording', () => {
    const one = ctx({ table: table(1), caret: pos(1) });
    expect(run('/줄지우기', one)).toEqual({ error: '표에 줄이 하나뿐이라 지울 수 없습니다. 표를 지우려면 /표지우기를 쓰세요.' });
    expect(run('/칸지우기', ctx({ selection: sel(0, 0, 2, 2) }))).toEqual({ error: '표의 칸을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.' });
    expect(run('/줄지우기', ctx({ selection: sel(0, 0, 2, 0) }))).toEqual({ error: '표의 줄을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.' });
    const lonely: TableItem = { ...table(1), cols: 1, cells: [box(0, 0, 1, 1, 0)] };
    expect(run('/칸지우기', ctx({ table: lonely, caret: pos(0) }))).toEqual({ error: '표에 칸이 하나뿐이라 지울 수 없습니다. 표를 지우려면 /표지우기를 쓰세요.' });
  });
  test('outside table → 표 안에 커서를 두고 다시 해 주세요.', () => {
    const out = ctx({ table: null });
    for (const t of ['/줄위', '/줄아래', '/칸왼쪽', '/칸오른쪽', '/줄지우기', '/칸지우기', '/합치기', '/나누기 2x1', '/배경 노랑', '/테두리 모두', '/표지우기']) {
      expect(run(t, out)).toEqual({ error: TABLE_TEXT.notInTable });
    }
  });
  test('merge needs a selection', () => {
    expect(run('/합치기', ctx())).toEqual({ error: TABLE_TEXT.needSelection });
    expect(run('/합치기', ctx({ selection: sel(1, 0, 2, 1) }))).toEqual({
      cmd: { kind: 'TableMerge', table: AT, range: { top: 1, left: 0, bottom: 2, right: 1 } },
      say: '칸 4개 합침',
    });
  });
  test('/나누기 without arg on plain cell → error, on merged → into null; with arg → into', () => {
    expect(run('/나누기', ctx())).toEqual({ error: TABLE_TEXT.notMerged });
    expect(run('/나누기', ctx({ caret: pos(0) }))).toEqual({
      cmd: { kind: 'TableSplit', table: AT, at: { row: 0, col: 0 }, into: null },
      say: '칸 나눔',
    });
    expect(run('/나누기 2x1', ctx())).toMatchObject({ cmd: { kind: 'TableSplit', at: { row: 1, col: 1 }, into: [2, 1] } });
  });
  test('fill and border use the selection, else the cursor cell', () => {
    expect(run('/배경 노랑', ctx())).toEqual({
      cmd: { kind: 'TableFill', table: AT, range: { top: 1, left: 1, bottom: 1, right: 1 }, color: '#fff2cc' },
      say: '배경 바꿈',
    });
    expect(run('/배경 없음', ctx({ selection: sel(0, 0, 1, 1) }))).toMatchObject({ cmd: { range: { top: 0, left: 0, bottom: 1, right: 1 }, color: null } });
    expect(run('/테두리 바깥', ctx({ caret: pos(0) }))).toEqual({
      cmd: { kind: 'TableBorder', table: AT, range: { top: 0, left: 0, bottom: 0, right: 1 }, border: 'outside' },
      say: '테두리 바꿈',
    });
    expect(run('/테두리 없음', ctx({ selection: sel(1, 1, 2, 2) }))).toMatchObject({ cmd: { border: 'none' } });
  });
  test('/칸 여백: millimetres for all sides or the named ones', () => {
    const none = { left: null, right: null, top: null, bottom: null };
    const pad = (t: string) => {
      const c = parseTableCmd(t);
      return c && 'pad' in c ? c.pad : c;
    };
    expect(pad('/칸 여백 3')).toEqual({ left: 850, right: 850, top: 850, bottom: 850 });
    expect(pad('/칸 여백 3 mm')).toEqual({ left: 850, right: 850, top: 850, bottom: 850 });
    expect(pad('/칸  여백 왼쪽 1.5mm')).toEqual({ ...none, left: 425 });
    expect(pad('칸 여백 위아래 0 양옆 20')).toEqual({ left: 5669, right: 5669, top: 0, bottom: 0 });
    expect(pad('/칸 여백 2 아래 1')).toEqual({ left: 567, right: 567, top: 567, bottom: 283 });
    for (const t of ['/칸 여백', '/칸 여백 넓게', '/칸 여백 왼쪽', '/칸 여백 왼쪽 위 3', '/칸 여백 -1', '/칸 여백 constructor 3', '/칸 여백 왼쪽 3 5', '/칸 여백 3 4', '/칸 여백 위 1 2']) expect(pad(t), t).toEqual({ error: TABLE_TEXT.padArg });
    expect(pad('/칸 여백 20.1')).toEqual({ error: TABLE_TEXT.padRange });
    expect(pad('/칸 여백3')).toEqual({ left: 850, right: 850, top: 850, bottom: 850 });
    expect(run('/칸 여백 왼쪽 3', ctx({ selection: sel(1, 1, 2, 2) }))).toEqual({
      cmd: { kind: 'TablePad', table: AT, range: { top: 1, left: 1, bottom: 2, right: 2 }, pad: { ...none, left: 850 } },
      say: '칸 여백 바꿈',
    });
    expect(pickTableItem({ id: 'tbl:칸 여백', name: '칸 여백' })).toEqual({ fill: '/칸 여백 ' });
  });

  test('/줄 높이 and 같게: the chosen rows, else the cursor row or the whole table', () => {
    const t = table();
    const h = t.cells[2].h * 75;
    const set = (text: string, more: Partial<TableCtx> = {}) => run(text, ctx({ caret: pos(4), ...more }));
    const rows = (top: number, bottom: number, height: number) => ({ kind: 'TableRowHeight', table: AT, top, bottom, height });
    expect(set('/줄 높이 20')).toEqual({ cmd: rows(1, 1, 5669), say: '줄 높이 바꿈' });
    expect(set('/줄  높이 20 mm', { selection: sel(0, 0, 1, 1) })).toEqual({ cmd: rows(0, 1, 5669), say: '줄 높이 바꿈' });
    expect(h).toBeGreaterThan(283);
    expect(set('/줄 높이 1')).toEqual({ cmd: rows(1, 1, 283), say: '줄 높이 바꿈. 글보다 낮아지지는 않습니다.' });
    // 쪽에서 나뉜 줄은 두 조각을 더한 높이와 견준다: 400px + 160px인 줄에 480px은 낮고 600px은 높다.
    const cut = (page: number, high: number) => ({ ...t, page, cells: t.cells.filter((c) => c.row === 1).map((c) => ({ ...c, h: high })) });
    const parts = [cut(0, 400), cut(1, 160)];
    const mm = (px: number) => Math.round(((px * 25.4) / 96) * 10) / 10;
    expect(set(`/줄 높이 ${mm(480)}`, { parts })).toMatchObject({ say: '줄 높이 바꿈. 글보다 낮아지지는 않습니다.' });
    expect(set(`/줄 높이 ${mm(600)}`, { parts })).toMatchObject({ say: '줄 높이 바꿈' });
    for (const x of ['/줄', '/줄 높이', '/줄 높이 높게', '/줄 간격 2']) expect(parseTableCmd(x), x).toEqual({ error: TABLE_TEXT.rowArg });
    for (const x of ['/줄 높이 0', '/줄 높이 0.5', '/줄 높이 200.1']) expect(parseTableCmd(x), x).toEqual({ error: TABLE_TEXT.rowRange });
    const equal = (range: object, axis: string, say: string) => ({ cmd: { kind: 'TableEqualize', table: AT, range, axis }, say });
    const whole = { top: 0, left: 0, bottom: 2, right: 2 };
    expect(set('/칸 너비 같게')).toEqual(equal(whole, 'width', '칸 너비를 같게 함'));
    expect(set('/줄 높이 같게')).toEqual(equal(whole, 'height', '줄 높이를 같게 함'));
    expect(set('/칸 너비 같게', { selection: sel(1, 1, 1, 2) })).toEqual(equal({ top: 1, left: 1, bottom: 1, right: 2 }, 'width', '칸 너비를 같게 함'));
    expect(set('/줄 높이 같게', { selection: sel(1, 1, 1, 2) })).toEqual({ error: TABLE_TEXT.equalOne });
    expect(set('/칸 너비 같게', { table: null })).toEqual({ error: TABLE_TEXT.notInTable });
  });

  test('/표 뒤의 놓는 법, 크기, 위로와 아래로', () => {
    const at = (t: string, more: Partial<TableCtx> = {}) => run(t, ctx({ caret: pos(4), ...more }));
    const set = (more: object, say: string) => ({ cmd: { kind: 'TableSet', table: AT, dx: 0, dy: 0, ...more }, say });
    expect(at('/표 글자처럼')).toEqual(set({ placement: 'inline' }, '표를 글자처럼 놓음'));
    expect(at('/표 자리 차지')).toEqual(set({ placement: 'block' }, '표가 자리를 차지하게 놓음'));
    expect(at('/표 자리차지')).toEqual(at('/표 자리 차지'));
    expect(at('/표 둘러싸기')).toEqual(set({ placement: 'wrap' }, '글이 표를 둘러싸게 놓음'));
    expect(at('/표 어울림')).toEqual(at('/표 둘러싸기'));
    expect(at('/표 너비 100')).toEqual(set({ width: 28_346 }, '표 크기 바꿈'));
    expect(at('/표 높이 25.4mm')).toEqual(set({ height: 7_200 }, '표 크기 바꿈'));
    for (const t of ['/표 너비', '/표 높이 높게']) expect(parseTableCmd(t), t).toEqual({ error: TABLE_TEXT.sideArg });
    for (const t of ['/표 너비 1', '/표 높이 3000']) expect(parseTableCmd(t), t).toEqual({ error: TABLE_TEXT.sideRange });
    expect(at('/표 아래로')).toEqual({ cmd: { kind: 'TableMove', table: AT, para: AT.para + 1, after: true }, say: '표 옮김' });
    expect(at('/표 위로', { table: { ...table(), at: { ...AT, para: 2 } } })).toEqual({ cmd: { kind: 'TableMove', table: { ...AT, para: 2 }, para: 1, after: false }, say: '표 옮김' });
    expect(at('/표 위로', { table: { ...table(), at: { ...AT, para: 0 } } })).toEqual({ error: TABLE_TEXT.moveTop });
    expect(at('/표 아래로', { table: { ...table(), at: { ...AT, cell: [{ control: 0, cell: 1, para: 0 }] } } })).toEqual({ error: TABLE_TEXT.moveNested });
    expect(at('/표 위로', { table: null })).toEqual({ error: TABLE_TEXT.notInTable });
    expect(pickTableItem({ id: 'tbl:표 자리 차지', name: '표 자리 차지' })).toEqual({ run: { name: '표', arg: '자리 차지' } });
    expect(pickTableItem({ id: 'tbl:표 너비', name: '표 너비' })).toEqual({ fill: '/표 너비 ' });
  });

  test('/제목 줄: the top row, the selected top rows or a number', () => {
    const at = (t: string, more: Partial<TableCtx> = {}) => run(t, ctx({ caret: pos(4), ...more }));
    const title = (rows: number, say: string) => ({ cmd: { kind: 'TableTitle', table: AT, rows }, say });
    const set = '제목 줄 정함. 표가 다음 쪽으로 이어지면 되풀이됩니다.';
    expect(at('/제목 줄')).toEqual(title(1, set));
    expect(at('/제목  줄 2')).toEqual(title(2, set));
    expect(at('/제목 줄', { selection: sel(0, 1, 1, 1) })).toEqual(title(2, set));
    expect(at('/제목 줄', { selection: sel(1, 0, 1, 1) })).toEqual({ error: TABLE_TEXT.titleTop });
    expect(at('/제목 줄 3')).toEqual({ error: TABLE_TEXT.titleRows });
    expect(at('/제목 줄', { selection: sel(0, 0, 2, 2) })).toEqual({ error: TABLE_TEXT.titleRows });
    expect(at('/제목 줄 11', { table: { ...table(), rows: 100 } })).toEqual({ error: TABLE_TEXT.titleRows });
    expect(at('/제목 줄 없음')).toEqual({ error: TABLE_TEXT.titleNone });
    expect(at('/제목 줄 없음', { table: { ...table(), titleRows: 1 } })).toEqual(title(0, '제목 줄 없앰'));
    expect(at('/제목 줄', { table: null })).toEqual({ error: TABLE_TEXT.notInTable });
    for (const t of ['/제목 줄 0', '/제목 줄 둘', '/제목 줄 -1']) expect(parseTableCmd(t), t).toEqual({ error: TABLE_TEXT.titleArg });
    // 보이는 것이 없는 표에서는 까닭을 말한다.
    expect(at('/제목 줄', { table: { ...table(), splits: false } })).toEqual(title(1, '제목 줄 정함. 이 표는 쪽에서 나뉘지 않아 되풀이되지는 않습니다.'));
    expect(pickTableItem({ id: 'tbl:제목 줄 없음', name: '제목 줄 없음' })).toEqual({ run: { name: '제목', arg: '줄 없음' } });
  });

  test('/칸 가운데 uses the selection, else the cursor cell', () => {
    expect(run('/칸 가운데', ctx({ caret: pos(0) }))).toEqual({
      cmd: { kind: 'TableAlign', table: AT, range: { top: 0, left: 0, bottom: 0, right: 1 }, align: 'middle' },
      say: '칸 가운데로 맞춤',
    });
    expect(run('/칸 아래', ctx({ selection: sel(1, 1, 2, 2) }))).toMatchObject({ cmd: { range: { top: 1, left: 1, bottom: 2, right: 2 }, align: 'bottom' } });
    expect(run('/칸 위', ctx({ table: null }))).toEqual({ error: TABLE_TEXT.notInTable });
  });
  test('/표지우기 deletes the innermost table', () => {
    expect(run('/표지우기', ctx())).toEqual({ cmd: { kind: 'TableDelete', table: AT }, say: '표 지움' });
  });
  test('a selection of another table is ignored', () => {
    const other: CellSel = { table: { ...AT, para: 9 }, range: { top: 0, left: 0, bottom: 2, right: 2 } };
    expect(run('/줄아래', ctx({ selection: other }))).toMatchObject({ cmd: { row: 1 } });
  });
  test('caret not in a cell of the table → 표 안에 커서', () => {
    expect(run('/줄위', ctx({ caret: { section: 0, para: 1, offset: 0, cell: [{ control: 0, cell: 99, para: 0 }] } }))).toEqual({ error: TABLE_TEXT.notInTable });
  });
});

describe('cursorCell / pickTableItem', () => {
  test('chosenCells: cells touching the selection, else the cursor cell', () => {
    const at = (cs: TableCellBox[]) => cs.map((c) => [c.row, c.col]);
    expect(at(chosenCells(table(), sel(0, 1, 1, 1), null))).toEqual([[0, 0], [1, 1]]);
    expect(at(chosenCells(table(), null, pos(4)))).toEqual([[1, 1]]);
    expect(chosenCells(table(), null, null)).toEqual([]);
  });
  test('cursorCell matches the cell step ignoring the paragraph', () => {
    expect(cursorCell(table(), pos(4, 3, 2))?.row).toBe(1);
    expect(cursorCell(table(), pos(0))?.colSpan).toBe(2);
    expect(cursorCell(table(), { section: 0, para: 1, offset: 0, cell: [] })).toBeNull();
  });
  test('list pick: no-argument commands run, others fill the bar', () => {
    expect(pickTableItem({ id: 'tbl:줄위', name: '줄위' })).toEqual({ run: { name: '줄위', arg: '' } });
    expect(pickTableItem({ id: 'tbl:표', name: '표' })).toEqual({ fill: '/표 ' });
    expect(pickTableItem({ id: 'tbl:나누기', name: '나누기' })).toEqual({ fill: '/나누기 ' });
    expect(pickTableItem({ id: 'tbl:칸 가운데', name: '칸 가운데' })).toEqual({ run: { name: '칸', arg: '가운데' } });
    expect(pickTableItem({ id: 'cmd:굵게', name: '굵게' })).toBeNull();
  });
});
