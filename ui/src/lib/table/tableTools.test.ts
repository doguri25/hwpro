import { describe, expect, test } from 'vitest';
import type { CellSel, TableCellBox, TableItem, TextPos } from '../protocol';
import { pickTableTool, tableTools } from './tableTools';
import { TABLE_TEXT } from './tableText';

const AT = { section: 0, para: 1, cell: [], control: 0 };
const pos = (cell: number): TextPos => ({ section: 0, para: 1, offset: 0, cell: [{ control: 0, cell, para: 0 }] });
const box = (row: number, col: number, rowSpan = 1, colSpan = 1, idx = row * 2 + col): TableCellBox => ({
  row, col, rowSpan, colSpan, x: 0, y: 0, w: 1, h: 1, minW: 1, align: 'middle', start: pos(idx), end: pos(idx),
});
const item = (locked = false): TableItem => ({
  at: AT, anchor: pos(0), page: 0, x: 0, y: 0, w: 1, h: 1, rows: 2, cols: 2, depth: 0, placeW: 1, locked, titleRows: 0, splits: true, placement: 'block', over: [],
  cells: [box(0, 0, 1, 2, 0), box(1, 0, 1, 1, 2), box(1, 1, 1, 1, 3)],
});
const sel = (top: number, left: number, bottom: number, right: number): CellSel => ({ table: AT, range: { top, left, bottom, right } });
const labels = (xs: { label: string }[]) => xs.map((x) => x.label);

describe('tableTools', () => {
  test('caret: eight items; merged cell adds 나누기', () => {
    const plain = tableTools({ table: item(), selection: null, caret: pos(2), open: 'main' });
    expect(labels(plain.items)).toEqual(['줄 넣기', '칸 넣기', '줄 지우기', '칸 지우기', '배경', '칸 모양', '배치', '캡션']);
    expect(plain.sub).toEqual([]);
    const merged = tableTools({ table: item(), selection: null, caret: pos(0), open: 'main' });
    expect(labels(merged.items)).toEqual(['줄 넣기', '칸 넣기', '줄 지우기', '칸 지우기', '배경', '칸 모양', '배치', '캡션', '나누기']);
  });
  test('selection: 합치기 배경 테두리 칸 모양 줄 지우기 칸 지우기; 합치기 off for one cell', () => {
    const many = tableTools({ table: item(), selection: sel(1, 0, 1, 1), caret: null, open: 'main' });
    expect(labels(many.items)).toEqual(['합치기', '배경', '테두리', '칸 모양', '줄 지우기', '칸 지우기']);
    expect(many.items[0].disabled).toBeFalsy();
    const one = tableTools({ table: item(), selection: sel(1, 0, 1, 0), caret: null, open: 'main' });
    expect(one.items[0].disabled).toBe(true);
  });
  test('모양을 적을 수 없는 문서(마크다운)에는 줄과 칸, 세로줄 맞춤만 보인다', () => {
    const at = { table: item(), caret: pos(2), plain: { lines: true, drop: true } } as const;
    expect(labels(tableTools({ ...at, selection: null, open: 'main' }).items)).toEqual(['줄 넣기', '칸 넣기', '줄 지우기', '칸 지우기', '맞춤', '표 지우기']);
    const t = tableTools({ ...at, selection: sel(1, 0, 1, 1), open: 'lines' });
    expect(labels(t.items)).toEqual(['줄 지우기', '칸 지우기', '맞춤']);
    expect(labels(t.sub)).toEqual(['왼쪽', '가운데', '오른쪽', '없음', '돌아가기']);
    const odt = { ...at, plain: { lines: false, drop: false }, selection: null };
    expect(labels(tableTools({ ...odt, open: 'main' }).items)).toEqual(['줄 넣기', '칸 넣기', '줄 지우기', '칸 지우기']);
    expect(tableTools({ ...odt, open: 'lines' }).sub).toEqual([]);
    expect(pickTableTool('lines')).toEqual({ open: 'lines' });
    expect(pickTableTool('lines:none')).toEqual({ name: '맞춤', align: 'none' });
    expect(pickTableTool('drop')).toEqual({ name: '표지우기' });
  });
  test('background sub row has five swatches + 없음 + 돌아가기', () => {
    const t = tableTools({ table: item(), selection: null, caret: pos(2), open: 'fill' });
    expect(t.items.find((i) => i.id === 'fill')?.pressed).toBe(true);
    expect(labels(t.sub)).toEqual(['노랑', '연두', '하늘', '분홍', '회색', '없음', '돌아가기']);
    expect(t.sub.slice(0, 5).map((s) => s.swatch)).toEqual(['#fff2cc', '#e2efda', '#ddebf7', '#fce4d6', '#d9d9d9']);
    expect(t.sub[5].swatch).toBeUndefined();
  });
  test('캡션 줄: 지금 자리가 눌려 보이고, 칸 안의 표에는 없다', () => {
    const at = { selection: null, caret: pos(2), open: 'caption' } as const;
    const none = tableTools({ table: item(), ...at });
    expect(labels(none.sub)).toEqual(['글 적기', '위에', '아래에', '없애기', '돌아가기']);
    expect(labels(none.sub.filter((i) => i.disabled))).toEqual(['없애기']);
    const made = tableTools({ table: { ...item(), caption: { text: '예산', side: 'top', fixed: false } }, ...at });
    expect(labels(made.sub.filter((i) => i.pressed))).toEqual(['위에']);
    const fixed = tableTools({ table: { ...item(), caption: { text: '예산', side: 'top', fixed: true } }, ...at });
    expect(labels(fixed.sub.filter((i) => i.disabled))).toEqual(['글 적기', '위에', '아래에']);
    expect(labels(tableTools({ table: { ...item(), depth: 1 }, ...at }).items)).not.toContain('캡션');
    expect([pickTableTool('caption'), pickTableTool('caption:write'), pickTableTool('caption:bottom'), pickTableTool('caption:none')]).toEqual([{ open: 'caption' }, { write: true }, { name: '캡션', caption: { side: 'bottom' } }, { name: '캡션', caption: null }]);
  });
  test('seat sub row shows how the table sits', () => {
    const t = tableTools({ table: { ...item(), placement: 'wrap' }, selection: null, caret: pos(2), open: 'seat' });
    expect(t.items.find((i) => i.id === 'seat')?.pressed).toBe(true);
    expect(labels(t.sub)).toEqual(['글자처럼', '자리 차지', '둘러싸기', '너비', '돌아가기']);
    expect(labels(t.sub.filter((i) => i.pressed))).toEqual(['둘러싸기']);
    expect(pickTableTool('seat')).toEqual({ open: 'seat' });
    expect(pickTableTool('seat:block')).toEqual({ name: '표 놓기', placement: 'block' });
    expect(pickTableTool('side')).toEqual({ bar: '/표 너비 ' });
  });
  test('border sub row', () => {
    const t = tableTools({ table: item(), selection: sel(0, 0, 1, 1), caret: null, open: 'border' });
    expect(t.items.find((i) => i.id === 'border')?.pressed).toBe(true);
    expect(labels(t.sub)).toEqual(['모든 선', '바깥 선', '선 없음', '종류·굵기·색', '돌아가기']);
  });
  test('look sub row shows where the text of the chosen cells sits', () => {
    const t = item();
    t.cells[1].align = 'top';
    const pressed = (s: CellSel | null, caret: TextPos | null) => tableTools({ table: t, selection: s, caret, open: 'look' }).sub.filter((i) => i.pressed).map((i) => i.label);
    const open = tableTools({ table: t, selection: null, caret: pos(2), open: 'look' });
    expect(open.items.find((i) => i.id === 'look')?.pressed).toBe(true);
    expect(labels(open.sub)).toEqual(['위', '가운데', '아래', '여백', '제목 줄', '너비 같게', '높이 같게', '돌아가기']);
    expect(pressed(null, pos(2))).toEqual(['위']);
    expect(pressed(sel(1, 1, 1, 1), null)).toEqual(['가운데']);
    expect(pressed(sel(1, 0, 1, 1), null)).toEqual([]);
    const off = (s: CellSel | null) => tableTools({ table: t, selection: s, caret: pos(2), open: 'look' }).sub.filter((i) => i.disabled).map((i) => i.label);
    expect([off(null), off(sel(1, 0, 1, 1)), off(sel(0, 0, 1, 1))]).toEqual([[], ['높이 같게'], []]);
    expect(pickTableTool('equal:width')).toEqual({ name: '같게', axis: 'width' });
    expect(pickTableTool('equal:height')).toEqual({ name: '같게', axis: 'height' });
    t.titleRows = 1;
    expect(pressed(sel(1, 0, 1, 1), null)).toEqual(['제목 줄']);
  });
  test('locked shows only the lock line, no sub row', () => {
    const t = tableTools({ table: item(true), selection: null, caret: pos(2), open: 'fill' });
    expect(t.items).toHaveLength(1);
    expect(t.items[0]).toMatchObject({ label: TABLE_TEXT.locked, disabled: true, readout: true });
    expect(t.sub).toEqual([]);
  });
  test('item ids are unique and pickTableTool maps each one', () => {
    for (const open of ['main', 'fill', 'border', 'look'] as const) {
      const ts = [
        tableTools({ table: item(), selection: null, caret: pos(0), open }),
        tableTools({ table: item(), selection: sel(0, 0, 1, 1), caret: null, open }),
      ];
      for (const t of ts) {
        const ids = [...t.items, ...t.sub].map((i) => i.id);
        for (const id of ids) expect(() => pickTableTool(id)).not.toThrow();
      }
    }
    expect(pickTableTool('rowBelow')).toEqual({ name: '줄아래' });
    expect(pickTableTool('colRight')).toEqual({ name: '칸오른쪽' });
    expect(pickTableTool('delRows')).toEqual({ name: '줄지우기' });
    expect(pickTableTool('delCols')).toEqual({ name: '칸지우기' });
    expect(pickTableTool('merge')).toEqual({ name: '합치기' });
    expect(pickTableTool('split')).toEqual({ name: '나누기', into: null });
    expect(pickTableTool('fill')).toEqual({ open: 'fill' });
    expect(pickTableTool('border')).toEqual({ open: 'border' });
    expect(pickTableTool('back')).toEqual({ open: 'main' });
    expect(pickTableTool('pad')).toEqual({ bar: '/칸 여백 ' });
    expect(pickTableTool('lineKind')).toEqual({ bar: '/테두리 ' });
    expect(pickTableTool('title:on')).toEqual({ name: '제목 줄', rows: null });
    expect(pickTableTool('title:off')).toEqual({ name: '제목 줄', rows: 0 });
    expect(pickTableTool('fill:#fff2cc')).toEqual({ name: '배경', color: '#fff2cc' });
    expect(pickTableTool('fill:none')).toEqual({ name: '배경', color: null });
    expect(pickTableTool('border:outside')).toEqual({ name: '테두리', border: 'outside' });
    expect(pickTableTool('align:bottom')).toEqual({ name: '칸', align: 'bottom' });
    expect(() => pickTableTool('zzz')).toThrow();
  });
});
