import { expect, test } from 'vitest';
import { docCommandItems, historyCommandItems, newMarkdownItem, newOdtItem, painterItems, parseCommand, tableCommandItems } from './commands';
import { filterItems } from './commandList';

test('parseCommand', () => {
  expect(parseCommand('그림')).toEqual({ kind: 'picture' });
  expect(parseCommand(' /그림 ')).toEqual({ kind: 'picture' });
  // 표는 M3e부터 알려진 명령이다(아래 시험).
  expect(parseCommand('없는명령 3x3')).toEqual({ kind: 'unknown', name: '없는명령' });
  expect(parseCommand('')).toEqual({ kind: 'unknown', name: '' });
});

test('parseCommand keeps picture and unknown', () => {
  expect(parseCommand('/그림')).toEqual({ kind: 'picture' });
  expect(parseCommand('/없음')).toEqual({ kind: 'unknown', name: '없음' });
  expect(parseCommand('/그림 3')).toEqual({ kind: 'picture' });
  expect(parseCommand('/그림 자르기')).toEqual({ kind: 'pictureCrop', arg: '' });
  expect(parseCommand('/그림 자르기 위 10 왼쪽 5')).toEqual({ kind: 'pictureCrop', arg: '위 10 왼쪽 5' });
  expect(parseCommand('/그림돌리기 -15')).toEqual({ kind: 'pictureTurn', arg: '-15' });
  expect(parseCommand('/그림 뒤집기 위아래')).toEqual({ kind: 'pictureFlip', arg: '위아래' });
});

test('parseCommand finds format commands and keeps the argument', () => {
  expect(parseCommand('/굵게')).toEqual({ kind: 'format', name: '굵게', arg: '' });
  expect(parseCommand('굵게')).toEqual({ kind: 'format', name: '굵게', arg: '' });
  expect(parseCommand(' /크기 12.5 ')).toEqual({ kind: 'format', name: '크기', arg: '12.5' });
  expect(parseCommand('/글꼴 맑은 고딕')).toEqual({ kind: 'format', name: '글꼴', arg: '맑은 고딕' });
  expect(parseCommand('/글꼴   맑은   고딕  ')).toEqual({ kind: 'format', name: '글꼴', arg: '맑은   고딕' });
  expect(parseCommand('/줄간격 20pt')).toEqual({ kind: 'format', name: '줄간격', arg: '20pt' });
  expect(parseCommand('/ 가운데')).toEqual({ kind: 'format', name: '가운데', arg: '' });
});

test('every format command name is found, near misses are unknown', () => {
  for (const n of ['굵게', '기울임', '밑줄', '크기', '글꼴', '색', '자간', '장평', '왼쪽', '가운데', '오른쪽', '양쪽', '배분', '나눔',
    '줄간격', '들여쓰기', '왼여백', '오른여백', '문단위', '문단아래', '글머리표', '번호', '수준', '스타일']) {
    expect(parseCommand(`/${n}`)).toMatchObject({ kind: 'format', name: n });
  }
  expect(parseCommand('/굵')).toEqual({ kind: 'unknown', name: '굵' });
  expect(parseCommand('/굵게요')).toEqual({ kind: 'unknown', name: '굵게요' });
});

test('parseCommand finds table commands and keeps the argument', () => {
  expect(parseCommand('표')).toEqual({ kind: 'table', name: '표', arg: '' });
  expect(parseCommand('/표 3x4')).toEqual({ kind: 'table', name: '표', arg: '3x4' });
  expect(parseCommand(' /배경  #12ab34 ')).toEqual({ kind: 'table', name: '배경', arg: '#12ab34' });
  expect(parseCommand('/나누기 2x1')).toEqual({ kind: 'table', name: '나누기', arg: '2x1' });
  for (const n of ['줄위', '줄아래', '칸왼쪽', '칸오른쪽', '줄지우기', '칸지우기', '합치기', '나누기', '배경', '테두리', '표지우기']) {
    expect(parseCommand(`/${n}`)).toMatchObject({ kind: 'table', name: n });
  }
  expect(parseCommand('/칸  가운데')).toEqual({ kind: 'table', name: '칸', arg: '가운데' });
  // 마크다운의 `/제목 2`와 갈린다.
  expect(parseCommand('/제목 줄 2')).toEqual({ kind: 'table', name: '제목', arg: '줄 2' });
  expect(parseCommand('/제목 2')).toEqual({ kind: 'format', name: '제목', arg: '2' });
  expect(parseCommand('/표지')).toEqual({ kind: 'unknown', name: '표지' });
});

test('command list: 표 무리, insert and delete filters', () => {
  const all = tableCommandItems();
  expect(all.map((i) => i.name)).toEqual(['표', '줄위', '줄아래', '칸왼쪽', '칸오른쪽', '줄지우기', '칸지우기', '합치기', '나누기', '배경', '테두리', '칸 위', '칸 가운데', '칸 아래', '칸 여백', '칸 너비 같게', '줄 높이', '줄 높이 같게', '제목 줄', '제목 줄 없음', '표 글자처럼', '표 자리 차지', '표 둘러싸기', '표 너비', '표 높이', '표 위로', '표 아래로', '표지우기']);
  expect(all.every((i) => i.id.startsWith('tbl:'))).toBe(true);
  expect(all.find((i) => i.name === '표')?.hint).toBe('3x4');
  expect(tableCommandItems('insert').map((i) => i.name)).toEqual(['줄위', '줄아래', '칸왼쪽', '칸오른쪽']);
  expect(tableCommandItems('delete').map((i) => i.name)).toEqual(['줄지우기', '칸지우기', '표지우기']);
  // 틀의 걸러 내기와 함께 쓴다
  expect(filterItems(tableCommandItems('insert'), '/줄').map((i) => i.name)).toEqual(['줄위', '줄아래']);
});

test('새문서·열기 명령 읽기', () => {
  expect(parseCommand('새문서')).toEqual({ kind: 'newDoc', format: 'hwpx' });
  expect(parseCommand('/새문서 hwp')).toEqual({ kind: 'newDoc', format: 'hwp' });
  expect(parseCommand('새문서 hwp')).toEqual({ kind: 'newDoc', format: 'hwp' });
  expect(parseCommand('새문서 hwpx')).toEqual({ kind: 'newDoc', format: 'hwpx' });
  for (const t of ['/새문서 md', '/새문서 MD', '/새문서 마크다운', '/새마크다운']) expect(parseCommand(t), t).toEqual({ kind: 'newDoc', format: 'md' });
  expect(parseCommand('/새마크다운 hwp').kind).toBe('unknown');
  for (const q of ['md', '마크다운', '/새마']) expect(filterItems([...docCommandItems(), newMarkdownItem()], q).map((i) => i.id), q).toEqual(['newMarkdown']);
  for (const t of ['/새문서 odt', '새문서 ODT', '/새odt', '/새ODT']) expect(parseCommand(t), t).toEqual({ kind: 'newDoc', format: 'odt' });
  expect(parseCommand('/새odt hwp').kind).toBe('unknown');
  for (const q of ['odt', 'ODT', '/새o', '새odt']) expect(filterItems([...docCommandItems(), newMarkdownItem(), newOdtItem()], q).map((i) => i.id), q).toEqual(['newOdt']);
  expect(parseCommand('새문서 pdf')).toEqual({ kind: 'unknown', name: '새문서 pdf' });
  expect(parseCommand('열기')).toEqual({ kind: 'open' });
  expect(parseCommand('/열기')).toEqual({ kind: 'open' });
  expect(parseCommand('열기 무엇')).toEqual({ kind: 'unknown', name: '열기 무엇' });
});

test('명령 목록에 새문서와 열기가 있고 켜져 있다', () => {
  const win = docCommandItems();
  expect(win.map((i) => i.id)).toEqual(['newDoc', 'open']);
  expect(win.map((i) => i.keys)).toEqual(['Ctrl+N', 'Ctrl+O']);
  expect(win.every((i) => !i.disabled)).toBe(true);
  expect(docCommandItems({ mac: true }).map((i) => i.keys)).toEqual(['Cmd+N', 'Cmd+O']);
  expect(filterItems(win, '새').map((i) => i.id)).toEqual(['newDoc']);
});

test('표의 모양을 적을 수 없는 문서에는 짜임을 바꾸는 표 명령만 보인다', () => {
  const md = { tableLooks: false, tableMake: true };
  expect(tableCommandItems(undefined, md).map((i) => i.name)).toEqual(['표', '줄위', '줄아래', '칸왼쪽', '칸오른쪽', '줄지우기', '칸지우기', '표지우기']);
  expect(tableCommandItems('delete', md)).toEqual(tableCommandItems('delete'));
  // ODT는 있는 표의 줄과 칸만 고친다.
  const odt = { tableLooks: false, tableMake: false };
  expect(tableCommandItems(undefined, odt).map((i) => i.name)).toEqual(['줄위', '줄아래', '칸왼쪽', '칸오른쪽', '줄지우기', '칸지우기']);
});

test('기록 명령', () => {
  expect(parseCommand('/기록')).toEqual({ kind: 'history' });
  expect(parseCommand(' 기록 ')).toEqual({ kind: 'history' });
  expect(parseCommand('기록 무엇')).toEqual({ kind: 'unknown', name: '기록 무엇' });
  expect(parseCommand('/기록요')).toEqual({ kind: 'unknown', name: '기록요' });
});

test('명령 목록에 기록 줄이 있다', () => {
  const items = historyCommandItems();
  expect(items).toEqual([{ id: 'history', name: '기록', hint: '지난 모습 펼치기' }]);
  expect(items.every((i) => !i.disabled)).toBe(true);
  // `/기`까지 치면 기록 줄이 맨 위(이름 앞부분 맞춤), `열기`는 가운데 포함이라 그 뒤.
  expect(filterItems([...docCommandItems(), ...items], '/기').map((i) => i.id)).toEqual(['history', 'open']);
});

test('서식까지 붙이기는 서식 붙이기와 다른 명령이다', () => {
  for (const t of ['/서식까지 붙이기', '서식까지  붙이기', '/서식까지붙이기']) expect(parseCommand(t), t).toEqual({ kind: 'pasteRich' });
  expect(parseCommand('/서식 붙이기')).toEqual({ kind: 'painter', act: 'paste' });
  for (const t of ['/서식까지', '/서식까지 복사', '/서식까지붙이기 1']) expect(parseCommand(t).kind, t).toBe('unknown');
  // 목록에서 `/서식 붙이기`를 치면 그것이 먼저다. 줄을 고르면 이름이 그대로 명령이 된다.
  expect(filterItems(painterItems(), '/서식 붙이기').map((i) => i.id)[0]).toBe('painterPaste');
  expect(filterItems(painterItems(), '/서식까지').map((i) => i.id)).toEqual(['pasteRich']);
  expect(parseCommand(painterItems().find((i) => i.id === 'pasteRich')!.name)).toEqual({ kind: 'pasteRich' });
  expect(painterItems({ mac: true }).find((i) => i.id === 'pasteRich')!.keys).toBe('Cmd+Option+V');
  expect(painterItems({ disabled: true }).every((i) => i.disabled)).toBe(true);
});
