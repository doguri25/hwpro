import { describe, expect, test } from 'vitest';
import type { TableCellBox } from '../protocol';
import type { Grid } from './grid';
import { fillCmds, fillNotice, parseTsv, planFill, readClip, toHtml, toTsv } from './cellClip';

/** 줄×칸 격자. `merged`는 [줄, 칸, 세로, 가로]로 합친 칸. */
function gridOf(rows: number, cols: number, merged: [number, number, number, number][] = [], texts: Record<string, string> = {}): Grid {
  const cells: TableCellBox[] = [];
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < cols; c++) {
      const m = merged.find(([mr, mc, h, w]) => r >= mr && r < mr + h && c >= mc && c < mc + w);
      if (m && (m[0] !== r || m[1] !== c)) continue;
      const paras = (texts[`${r}:${c}`] ?? '').split('\n');
      const at = (para: number) => [{ control: 0, cell: cells.length, para }];
      cells.push({
        row: r, col: c, rowSpan: m?.[2] ?? 1, colSpan: m?.[3] ?? 1, x: c, y: r, w: 1, h: 1, minW: 0,
        start: { section: 0, para: 1, offset: 0, cell: at(0) },
        end: { section: 0, para: 1, offset: paras[paras.length - 1].length, cell: at(paras.length - 1) },
      });
    }
  return { rows, cols, cells };
}
const one = (r: number, c: number) => ({ top: r, left: c, bottom: r, right: c });
const got = (p: ReturnType<typeof planFill>) => p.fills.map((f) => `${f.box.row}:${f.box.col}=${f.text}`);

describe('엑셀과 주고받는 글(TSV)', () => {
  test('탭·줄바꿈·큰따옴표가 든 칸만 감싸고, 안의 큰따옴표는 두 번 적는다', () => {
    expect(toTsv([['가', '나 다'], ['', '']])).toBe('가\t나 다\n\t');
    expect(toTsv([['a\tb', 'c\nd', '그는 "예"']])).toBe('"a\tb"\t"c\nd"\t"그는 ""예"""');
  });

  test('쓴 글을 읽으면 같은 칸들이다', () => {
    for (const rows of [
      [['가', ''], ['', '나']],
      [['a\tb', 'c\nd'], ['"', '""']],
      [['"가"', '줄\n\n끝\n'], [' 앞뒤 ', '"가" 나']],
      [['']],
      [['', '', '']],
    ])
      expect(parseTsv(toTsv(rows))).toEqual(rows);
  });

  test('끝의 빈 줄 하나만 빼고, 줄바꿈 꼴은 가리지 않는다', () => {
    expect(parseTsv('1\t2\r\n3\t4\r\n')).toEqual([['1', '2'], ['3', '4']]);
    expect(parseTsv('1\n\n')).toEqual([['1'], ['']]);
    expect(parseTsv('1\r2')).toEqual([['1'], ['2']]);
  });

  test('감싼 글이 아닌 큰따옴표는 글자 그대로다', () => {
    expect(parseTsv('"가" 나\t5"\n"라\t마')).toEqual([['"가" 나', '5"'], ['"라', '마']]);
    expect(parseTsv('"hi"\t1')).toEqual([['"hi"', '1']]);
  });
});

describe('다른 프로그램에 줄 표(HTML)', () => {
  const g = gridOf(2, 3, [[0, 1, 1, 2]]);
  test('글은 모두 이스케이프하고 합친 칸은 rowspan·colspan으로 적는다', () => {
    const html = toHtml(
      { top: 0, left: 0, bottom: 1, right: 2 },
      g.cells.map((c) => ({ row: c.row, col: c.col, rowSpan: c.rowSpan, colSpan: c.colSpan, text: c.row === 0 && c.col === 0 ? '<img src=x onerror=1>&"\n둘' : `${c.row}${c.col}` })),
    );
    expect(html).not.toContain('<img');
    const doc = new DOMParser().parseFromString(html, 'text/html');
    const tds = [...doc.querySelectorAll('td')];
    expect(doc.querySelectorAll('tr')).toHaveLength(2);
    expect(tds.map((t) => [t.textContent, t.rowSpan, t.colSpan])).toEqual([
      ['<img src=x onerror=1>&"둘', 1, 1], ['01', 1, 2], ['10', 1, 1], ['11', 1, 1], ['12', 1, 1],
    ]);
    expect(tds[0].querySelectorAll('br')).toHaveLength(1);
  });
});

describe('붙일 글이 칸 묶음인가', () => {
  const table = (...rows: string[][]) => `<html><head><style>td{x:1}</style></head><body><!--StartFragment--><table>${rows.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join('')}</tr>`).join('')}</table></body></html>`;
  const block = (text: string, html = '', last: { text: string; cells: boolean } | null = null) => readClip({ text, html }, last).block;

  test('엑셀: 표가 있고 탭이나 줄이 여럿이면 묶음', () => {
    expect(block('1\t2\r\n3\t4\r\n', table(['1', '2'], ['3', '4']))).toEqual([['1', '2'], ['3', '4']]);
    expect(block('1\r\n2\r\n', table(['1'], ['2']))).toEqual([['1'], ['2']]);
    expect(block('1\t\t2\n3\n', table(['1', '', '2'], ['3', '', '']))).toEqual([['1', '', '2'], ['3', '', '']]);
  });

  test('표가 없어도 모든 줄의 탭 수가 같고 하나 이상이면 묶음', () => {
    expect(block('1\t2\n3\t4')).toEqual([['1', '2'], ['3', '4']]);
    expect(block('"가\n나"\t2\n3\t4')).toEqual([['가\n나', '2'], ['3', '4']]);
    expect(block('1\t2\n3')).toBeNull();
    expect(block('1\n2\n3')).toBeNull();
    expect(block('그냥 글')).toBeNull();
    expect(block('')).toBeNull();
  });

  test('글과 표가 섞인 웹 글이나 한 칸에 글을 앉힌 웹 쪽은 글이다', () => {
    expect(block('머리\n1\t2\n', `<p>머리</p>${table(['1', '2'])}`)).toBeNull();
    expect(block('첫 줄\n둘째 줄\n셋째 줄', table(['<p>첫 줄</p><p>둘째 줄</p><p>셋째 줄</p>']))).toBeNull();
    expect(block('1\n2', '<p>1</p><p>2</p>')).toBeNull();
  });

  test('한 칸뿐이면 묶음이 아니고, 엑셀이 붙인 끝 줄바꿈과 따옴표를 벗긴 글을 준다', () => {
    expect(readClip({ text: '값\r\n', html: table(['값']) }, null)).toEqual({ text: '값', block: null });
    expect(readClip({ text: '"가\n나"\r\n', html: table(['가<br>나']) }, null)).toEqual({ text: '가\n나', block: null });
    // 표가 아닌 글은 끝 줄바꿈도 그대로다.
    expect(readClip({ text: '값\r\n', html: '' }, null)).toEqual({ text: '값\n', block: null });
  });

  test('이 앱에서 복사한 글은 무엇을 복사했는지로 정한다(앱의 메뉴는 글만 싣는다)', () => {
    expect(block('가\n나', '', { text: '가\n나', cells: true })).toEqual([['가'], ['나']]);
    expect(block('가\t나', '', { text: '가\t나', cells: false })).toBeNull();
    expect(block('다\t라', '', { text: '가\t나', cells: false })).toEqual([['다', '라']]);
    expect(readClip({ text: '"가 ""나"""', html: '' }, { text: '"가 ""나"""', cells: true })).toEqual({ text: '가 "나"', block: null });
  });
});

describe('칸에 나눠 넣기', () => {
  test('왼쪽 위 칸부터 넣고, 빈 값은 칸을 비운다', () => {
    const p = planFill(gridOf(3, 3), one(1, 1), [['가', ''], ['다', '라']]);
    expect(got(p)).toEqual(['1:1=가', '1:2=', '2:1=다', '2:2=라']);
    expect(p.range).toEqual({ top: 1, left: 1, bottom: 2, right: 2 });
    expect([p.outside, p.covered]).toEqual([0, 0]);
  });

  test('표 밖의 값은 넣지 않고 센다(빈 값은 세지 않는다)', () => {
    const p = planFill(gridOf(2, 2), one(1, 1), [['가', '나', ''], ['다', '라', '마']]);
    expect(got(p)).toEqual(['1:1=가']);
    expect(p.outside).toBe(4);
    expect(p.range).toEqual(one(1, 1));
  });

  test('합친 칸에는 왼쪽 위 자리의 값만 넣는다', () => {
    const p = planFill(gridOf(3, 3, [[0, 0, 1, 2], [1, 1, 2, 1]]), one(0, 0), [['가', '', '다'], ['라', '마', '바'], ['사', '아', '자']]);
    expect(got(p)).toEqual(['0:0=가', '0:2=다', '1:0=라', '1:1=마', '1:2=바', '2:0=사', '2:2=자']);
    expect(p.covered).toBe(1);
  });

  test('한 칸짜리 글은 고른 칸마다 넣는다', () => {
    const p = planFill(gridOf(3, 3, [[0, 0, 2, 1]]), { top: 0, left: 0, bottom: 1, right: 1 }, [['값']]);
    expect(got(p)).toEqual(['0:0=값', '0:1=값', '1:1=값']);
    expect(p.covered).toBe(0);
  });

  test('고른 범위가 묶음의 정수배면 되풀이해 채우고, 아니면 한 번만 넣는다', () => {
    const g = gridOf(4, 4);
    const block = [['가', '나']];
    expect(got(planFill(g, { top: 0, left: 0, bottom: 1, right: 3 }, block))).toEqual(['0:0=가', '0:1=나', '0:2=가', '0:3=나', '1:0=가', '1:1=나', '1:2=가', '1:3=나']);
    const p = planFill(g, { top: 0, left: 0, bottom: 1, right: 2 }, block);
    expect(got(p)).toEqual(['0:0=가', '0:1=나']);
    expect(p.range).toEqual({ top: 0, left: 0, bottom: 0, right: 1 });
  });

  test('합친 칸 하나를 골랐으면 그 칸에서 시작하고, 한 칸짜리 글은 그 칸에만', () => {
    const g = gridOf(3, 3, [[0, 0, 2, 2]]);
    const sel = { top: 0, left: 0, bottom: 1, right: 1 };
    expect(got(planFill(g, sel, [['값']]))).toEqual(['0:0=값']);
    expect(got(planFill(g, sel, [['가', '', '나']]))).toEqual(['0:0=가', '0:2=나']);
  });

  test('아직 모르는 칸이 있으면 알린다', () => {
    const g = gridOf(2, 2);
    g.cells.pop();
    expect(planFill(g, one(0, 0), [['1', '2'], ['3', '4']]).missing).toBe(1);
  });

  test('명령: 칸마다 있던 글을 지우고 넣는다. 줄바꿈은 문단 나누기, 마지막은 커서를 첫 칸에 두는 빈 넣기', () => {
    const g = gridOf(1, 3, [], { '0:0': '옛글' });
    const [a, b] = g.cells;
    const cmds = fillCmds([{ box: a, text: '가\n나' }, { box: b, text: 'x\u0001y' }]);
    const para = (n: number) => [{ ...a.start.cell[0], para: n }];
    expect(cmds).toEqual([
      { kind: 'DeleteRange', from: a.start, to: a.end },
      { kind: 'InsertText', at: a.start, text: '가' },
      { kind: 'SplitParagraph', at: { ...a.start, offset: 1 } },
      { kind: 'InsertText', at: { ...a.start, cell: para(1) }, text: '나' },
      { kind: 'InsertText', at: b.start, text: 'xy' },
      { kind: 'InsertText', at: { ...a.start, offset: 1, cell: para(1) }, text: '' },
    ]);
    expect(fillCmds([{ box: b, text: '' }])).toEqual([]);
  });

  test('넣지 못한 칸 알림', () => {
    expect(fillNotice({ outside: 0, covered: 0, locked: 0 })).toBeNull();
    expect(fillNotice({ outside: 6, covered: 0, locked: 0 })).toBe('표 밖의 6칸은 넣지 않았습니다.');
    expect(fillNotice({ outside: 6, covered: 1, locked: 2 })).toBe('표 밖의 6칸, 잠긴 2칸, 합친 칸에 가린 1칸은 넣지 않았습니다.');
  });
});
