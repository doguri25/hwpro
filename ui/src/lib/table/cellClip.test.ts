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
        row: r, col: c, rowSpan: m?.[2] ?? 1, colSpan: m?.[3] ?? 1, x: c, y: r, w: 1, h: 1, minW: 0, align: 'middle',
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
      // 한 열의 맨 아래가 빈칸이다: 읽을 때 빼는 끝 줄바꿈을 하나 더 적는다.
      [['1'], ['']],
      [['100'], ['200'], ['']],
      [['D'], [''], ['']],
      [[''], ['']],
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

  test('앞뒤 빈칸과 이어진 빈칸, 탭은 접히지 않는 빈칸으로 지키고 홑 빈칸은 그대로다', () => {
    const shown = (text: string) => {
      const doc = new DOMParser().parseFromString(toHtml(one(0, 0), [{ row: 0, col: 0, rowSpan: 1, colSpan: 1, text }]), 'text/html');
      return doc.querySelector('td')!.textContent;
    };
    expect(shown('  가   나')).toBe('\u00a0 가\u00a0\u00a0 나');
    expect(shown('가 나')).toBe('가 나');
    expect(shown('가 ')).toBe('가\u00a0');
    expect(shown(' ')).toBe('\u00a0');
    expect(shown('가\t나')).toBe('가\u00a0\u00a0\u00a0 나');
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

  test('표가 없고 첫 열이 모두 비었거나 목록 표시뿐이면 글이다(들여쓴 문장, 번호 목록)', () => {
    for (const text of ['\t들여쓴 문장', '\t첫 줄\n\t둘째 줄', '1.\t목적\r\n2.\t범위\r\n', '•\t가\n•\t나', '가)\t하나\n나)\t둘', '(1)\t하나\n(2)\t둘', '①\t하나\n②\t둘', 'a.\t하나\nb.\t둘', 'iv)\t넷', '-\t하나', '1.1.\t하나\n1.2.\t둘', '○\t하나\n\t이어서'])
      expect(readClip({ text, html: '' }, null), text).toEqual({ text: text.replace(/\r\n/g, '\n'), block: null });
    // 표시 없는 숫자나 낱말의 열은 칸이다. 표시가 아닌 첫 칸이 하나라도 있어도 칸이다.
    for (const text of ['1\t목적\n2\t범위', '가\t1\n나\t2', '\t1월\n매출\t10', '3.5\t1\n4.5\t2', '-3\t1', '1.\t목적\n합계\t2']) expect(block(text), text).not.toBeNull();
    // 이 앱이 칸으로 복사한 것은 그대로 칸이고, 표가 함께 오면 표를 따른다.
    expect(block('\tE', '', { text: '\tE', cells: true })).toEqual([['', 'E']]);
    expect(block('\tE', table(['', 'E']))).toEqual([['', 'E']]);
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

  test('칸 안 줄바꿈을 따옴표로 감싸지 않는 웹·워드 표는 표의 격자대로 읽는다', () => {
    expect(block('가\n나\t다', table(['가<br>나', '다']))).toEqual([['가\n나', '다']]);
    expect(block('구분\t내용\n가\n나\t2\n다\t3', table(['구분', '내용'], ['<p>가</p>\n<p>나</p>', '2'], ['다', '3']))).toEqual([['구분', '내용'], ['가\n나', '2'], ['다', '3']]);
    // 한 열이고 줄 수가 우연히 맞아도 글이 다르면 격자를 믿는다.
    expect(block('가\n나\n', table(['가<br>나'], ['']))).toEqual([['가\n나'], ['']]);
    // 표 제목은 칸이 아니다.
    expect(block('제목\n1\t2', '<table><caption>제목</caption><tr><td>1</td><td>2</td></tr></table>')).toEqual([['1', '2']]);
  });

  test('합친 칸과 빈 첫 칸이 있는 표는 값이 제 열에 간다', () => {
    expect(block('구분\t가\n나', '<table><tr><td rowspan="2">구분</td><td>가</td></tr><tr><td>나</td></tr></table>')).toEqual([['구분', '가'], ['', '나']]);
    expect(block('1월\t2월\n매출\t10\t20', '<table><tr><th></th><th>1월</th><th>2월</th></tr><tr><td>매출</td><td>10</td><td>20</td></tr></table>')).toEqual([['', '1월', '2월'], ['매출', '10', '20']]);
    expect(block('합\t끝\n1\t2\t3', '<table><tr><td colspan="2">합</td><td>끝</td></tr><tr><td>1</td><td>2</td><td>3</td></tr></table>')).toEqual([['합', '', '끝'], ['1', '2', '3']]);
    // rowspan이 다 덮어 비어 있는 tr도 한 줄이다. rowspan=0은 끝까지다.
    expect(block('가\t나\n\n다\t라', '<table><tr><td rowspan="2">가</td><td rowspan="2">나</td></tr><tr></tr><tr><td>다</td><td>라</td></tr></table>')).toEqual([['가', '나'], ['', ''], ['다', '라']]);
    expect(block('가\t1\n2\n3', '<table><tr><td rowspan="0">가</td><td>1</td></tr><tr><td>2</td></tr><tr><td>3</td></tr></table>')).toEqual([['가', '1'], ['', '2'], ['', '3']]);
  });

  test('엑셀 표의 끝에 붙는 숨은 줄은 세지 않고, 글과 표가 맞으면 글을 쓴다(빈칸·탭이 그대로다)', () => {
    const tail = `<![if supportMisalignedColumns]><tr height=0 style='display:none'><td width=72 style='width:54pt'></td><td width=72></td></tr><![endif]>`;
    const html = `<table><tr height=22><td>가  나</td><td>"a\tb"</td></tr><tr><td>&nbsp;&nbsp;1</td><td></td></tr>${tail}</table>`;
    expect(block('가  나\t"""a\tb"""\r\n  1\t\r\n', html)).toEqual([['가  나', '"a\tb"'], ['  1', '']]);
    // 워드의 칸 폭 줄은 숨기지 않고 높이만 0이다.
    const widths = `<![if !supportMisalignedColumns]><tr height=0>${'<td width=80 style="border:none"></td>'.repeat(3)}</tr><![endif]>`;
    expect(block('제목\t비고\r\n', `<table><tr><td colspan=2><p>제목</p></td><td><p>비고</p></td></tr>${widths}</table>`)).toEqual([['제목', '', '비고']]);
    // 높이가 0이라고 적혔어도 글이 있으면 한 줄이다.
    // 가운데에 있는 폭 줄도 합친 칸의 한 줄은 차지한다: 아래 값이 옆 열로 밀리지 않는다.
    expect(block('가\t1\n\t\n나\t2', '<table><tr><td rowspan=2>가</td><td>1</td></tr><tr height=0><td></td></tr><tr><td>나</td><td>2</td></tr></table>')).toEqual([['가', '1'], ['나', '2']]);
    expect(block('가\t1\n\t\n2\n나\t3', '<table><tr><td rowspan=3>가</td><td>1</td></tr><tr height=0><td></td></tr><tr><td>2</td></tr><tr><td>나</td><td>3</td></tr></table>')).toEqual([['가', '1'], ['', '2'], ['나', '3']]);
    expect(block('가\t나\n다\t라', '<table><tr height="0"><td>가</td><td>나</td></tr><tr><td>다</td><td>라</td></tr></table>')).toEqual([['가', '나'], ['다', '라']]);
  });

  test('칸이 시작하지 않는 오른쪽 열은 없는 열이다(표 폭을 채우려고 크게 적은 colspan)', () => {
    const foot = (span: string) => `<table><tr><td>이름<br>별칭</td><td>값</td></tr><tr><td colspan="${span}">합계</td></tr></table>`;
    for (const span of ['100%', '99']) expect(block('이름\n별칭\t값\n합계', foot(span))).toEqual([['이름\n별칭', '값'], ['합계', '']]);
  });

  test('격자의 칸 글: 소스의 줄바꿈과 이어진 빈칸은 접고, &nbsp;는 빈칸이고, 숨은 글과 스타일은 뺀다', () => {
    const cell = '\n  <style>p{x:1}</style><p>가\n   나<span style="display: none">숨김</span></p><div><br></div><div>&nbsp;&nbsp;- 다<br></div>\n';
    expect(block('x\n\n- 다\t1', table([cell, '<p class="MsoNormal"><o:p>&nbsp;</o:p></p>'], ['<span style="white-space:pre-wrap">a  b\nc</span>', '2']))).toEqual([['가 나\n\n  - 다', ''], ['a  b\nc', '2']]);
  });

  test('격자의 칸 글: 줄로 보이게 한 태그(display:block 따위)도 줄을 나누고, 글 안에 서는 것은 나누지 않는다', () => {
    const span = (show: string) => ['홍길동', '팀장'].map((t) => `<span style="color:#111; display: ${show}">${t}</span>`).join('');
    for (const show of ['block', 'flex', 'grid', 'list-item', 'block !important']) expect(block('x\t1', table([span(show), '1']))).toEqual([['홍길동\n팀장', '1']]);
    for (const show of ['inline-block', 'inline-flex', 'inline']) expect(block('x\t1', table([span(show), '1']))).toEqual([['홍길동팀장', '1']]);
    // 이름이 div여도 글 안에 서게 했으면 나누지 않는다.
    for (const show of ['inline-block', 'inline-flex', 'inline-grid', 'inline-table', 'inline']) expect(block('x\t1', table([`홍길동 <div style="display: ${show}">신규</div>`, '1']))).toEqual([['홍길동 신규', '1']]);
    expect(block('A\n둘\t1', table(['<div style="display:inline-block">A</div><br>둘', '1']))).toEqual([['A\n둘', '1']]);
    // display를 모르는 값으로 적었으면 이름을 따른다.
    expect(block('x\t1', table(['<div style="display: var(--x)">가</div><div style="color:red">나</div>', '1']))).toEqual([['가\n나', '1']]);
  });

  test('격자의 칸 글: flex·grid 상자의 자식은 무엇이든 한 덩이씩 나눈다(12와 34가 1234가 되지 않게)', () => {
    for (const show of ['flex', 'inline-flex', 'grid', 'inline-grid']) expect(block('12\n34\t1', table([`<div style="display: ${show}; gap: 4px"><span>12</span><span style="display: inline">34</span></div>`, '1']))).toEqual([['12\n34', '1']]);
    expect(block('12\n34\t1', '<table><tr><td style="display:flex"><a>12</a><a>34</a></td><td>1</td></tr></table>')).toEqual([['12\n34', '1']]);
    // 손자는 제 부모를 따른다.
    expect(block('가나\n다\t1', table(['<div style="display: flex"><span><b>가</b><i>나</i></span><span>다</span></div>', '1']))).toEqual([['가나\n다', '1']]);
  });

  test('HTML이 있는데 표뿐이 아니면 탭이 있어도 글이다(워드의 번호 목록, 들여쓴 문장)', () => {
    expect(block('\t들여쓴 문장', '<p>들여쓴 문장</p>')).toBeNull();
    expect(block('1.\t목적\r\n2.\t범위\r\n', '<p>1. 목적</p><p>2. 범위</p>')).toBeNull();
    // 표가 둘이면 한쪽만 넣지 않게 글로 둔다.
    expect(block('1\t2\n3\t4', `${table(['1', '2'])}${table(['3', '4'])}`)).toBeNull();
  });

  test('글을 앉힌 틀 표(칸 안의 표)는 글과 맞을 때만 묶음이고, 표 하나를 감싼 한 칸 틀은 안의 표를 본다', () => {
    const inner = '<table><tr><td>1</td><td>2</td></tr></table>';
    expect(block('머리\n1\t2\n꼬리\n', table([`머리${inner}`], ['꼬리']))).toBeNull();
    expect(block('1\t2', table([inner]))).toEqual([['1', '2']]);
  });

  test('글이 표와 같아 보여도 칸 안 줄바꿈을 잃었으면 표를 믿는다', () => {
    expect(block('목표 과제\t비고', table(['목표<br>과제', '비고']))).toEqual([['목표\n과제', '비고']]);
    // 글의 줄이 더 많으면 글이다: 이 앱이 쓴 표의 끝 br은 화면에 보이지 않는다.
    expect(block('"a\n"\tb', table(['a<br>', 'b']))).toEqual([['a\n', 'b']]);
  });

  test('표가 아닌 HTML의 따옴표는 구글 시트의 칸 하나일 때만 벗긴다', () => {
    const quoted = '"목표\n과제"';
    expect(readClip({ text: quoted, html: '<span data-sheets-root="1">목표<br/>과제</span>' }, null)).toEqual({ text: '목표\n과제', block: null });
    expect(readClip({ text: quoted, html: '<p>"목표<br>과제"</p>' }, null)).toEqual({ text: quoted, block: null });
    // 칸 하나가 아니면 그대로다.
    expect(readClip({ text: `${quoted}\n끝`, html: '<span data-sheets-root="1">x</span>' }, null).text).toBe(`${quoted}\n끝`);
  });

  test('한 열의 맨 아래가 빈칸이어도 줄 수를 지킨다', () => {
    expect(block('D\n', table(['D'], ['']))).toEqual([['D'], ['']]);
    expect(block('D\n\n', '', { text: 'D\n\n', cells: true })).toEqual([['D'], ['']]);
    expect(readClip({ text: 'D\r\n', html: table(['D']) }, null)).toEqual({ text: 'D', block: null });
  });

  test('엑셀에서 합친 칸 하나만 복사했으면 한 칸이다', () => {
    expect(readClip({ text: '합침\t\r\n', html: '<table><tr><td colspan="2">합침</td></tr></table>' }, null)).toEqual({ text: '합침', block: null });
    expect(readClip({ text: '가\r\n나\r\n', html: table(['<p>가</p><p>나</p>']) }, null)).toEqual({ text: '가\n나', block: null });
    // 여러 줄을 덮은 칸은 덮은 줄마다 줄바꿈이 붙는다.
    const cell = (span: string, html: string) => `<table><tr><td ${span}>${html}</td></tr><tr></tr></table>`;
    expect(readClip({ text: '합침\t\r\n\t\r\n', html: cell('colspan=2 rowspan=2', '합침') }, null)).toEqual({ text: '합침', block: null });
    expect(readClip({ text: '합침\r\n\r\n\r\n', html: cell('rowspan=3', '합침') }, null)).toEqual({ text: '합침', block: null });
    expect(readClip({ text: '"가\n나"\t\r\n\t\r\n', html: cell('colspan=2 rowspan=2', '가<br>나') }, null)).toEqual({ text: '가\n나', block: null });
  });

  test('터무니없이 넓힌 표는 펼치지 않고 글로 읽는다', () => {
    const wide = `<table>${'<tr><td colspan="1000">가</td></tr>'.repeat(300)}</table>`;
    expect(block(Array.from({ length: 300 }, () => '가').join('\n'), wide)).toHaveLength(300);
  });

  test('문서에 넣을 수 없는 제어 글자는 뺀다. 워드의 줄 바꿈(U+000B)은 줄바꿈이다', () => {
    expect(readClip({ text: 'it\u0092s\u0085', html: '' }, null)).toEqual({ text: 'its', block: null });
    expect(readClip({ text: '가\u000b나', html: '' }, null)).toEqual({ text: '가\n나', block: null });
    expect(block('가\u000b나\t\u00011')).toEqual([['가\n나', '1']]);
  });

  test('이 앱에서 복사한 글은 무엇을 복사했는지로 정한다(앱의 메뉴는 글만 싣는다)', () => {
    expect(block('가\n나', '', { text: '가\n나', cells: true })).toEqual([['가'], ['나']]);
    expect(block('가\t나', '', { text: '가\t나', cells: false })).toBeNull();
    expect(block('다\t라', '', { text: '가\t나', cells: false })).toEqual([['다', '라']]);
    expect(readClip({ text: '"가 ""나"""', html: '' }, { text: '"가 ""나"""', cells: true })).toEqual({ text: '가 "나"', block: null });
  });

  test('클립보드에 묶음 빈칸이 보통 빈칸으로 적혀도(우분투) 이 앱의 칸이다. 묶음 빈칸은 복사한 대로 넣는다', () => {
    const cells = { text: '1.\t2026.\u00a012.\n2.\t나', cells: true };
    expect(block('1.\t2026. 12.\n2.\t나', '', cells)).toEqual([['1.', '2026.\u00a012.'], ['2.', '나']]);
    expect(block('가 다\t나', '', { text: '가\u00a0다\t나', cells: false })).toBeNull();
    // 이 앱이 쓴 것에 없는 묶음 빈칸이 있으면 다른 글이다.
    expect(block('1.\t가\u00a0나\n2.\t다', '', { text: '1.\t가 나\n2.\t다', cells: true })).toBeNull();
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
    expect(fillCmds([{ box: b, text: 'it\u0092s\u0085' }])[0]).toEqual({ kind: 'InsertText', at: b.start, text: 'its' });
  });

  test('넣지 못한 칸 알림', () => {
    expect(fillNotice({ outside: 0, covered: 0, locked: 0, kept: 0 })).toBeNull();
    expect(fillNotice({ outside: 6, covered: 0, locked: 0, kept: 0 })).toBe('표 밖의 6칸은 넣지 않았습니다.');
    expect(fillNotice({ outside: 6, covered: 1, locked: 2, kept: 3 })).toBe('표 밖의 6칸, 잠긴 2칸, 안에 표나 그림이 든 3칸, 합친 칸에 가린 1칸은 넣지 않았습니다.');
  });
});
