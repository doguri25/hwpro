import { describe, expect, test } from 'vitest';
import { parseCommand } from '../chrome/commands';
import { scopeItems } from '../chrome/inputMode';
import { docCaps } from '../format/docCaps';
import type { TextPos } from '../protocol';
import { BLOCK_TEXT, blockCmd, blockItems, blockMark, canBlock, isBlockCmdName } from './blockKinds';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });

describe('줄머리 기호 알아보기', () => {
  test('빈칸을 치는 순간 완성된다', () => {
    for (let n = 1; n <= 6; n++) {
      const mark = '#'.repeat(n);
      expect(blockMark(mark, ' ')).toEqual({ block: { kind: 'heading', value: n }, typed: 1, length: n + 1 });
    }
    for (const m of ['-', '*', '+']) expect(blockMark(m, ' ')).toEqual({ block: { kind: 'bullet' }, typed: 1, length: 2 });
    for (const m of ['1.', '1)']) expect(blockMark(m, ' ')).toEqual({ block: { kind: 'number' }, typed: 1, length: 3 });
  });

  test('빨리 쳐서 뒤 글까지 한 번에 와도 기호까지만 센다', () => {
    expect(blockMark('', '## 가나')).toEqual({ block: { kind: 'heading', value: 2 }, typed: 3, length: 3 });
    expect(blockMark('#', '# 가')).toEqual({ block: { kind: 'heading', value: 2 }, typed: 2, length: 3 });
    expect(blockMark('', '-  가')).toMatchObject({ typed: 2, length: 2 });
  });

  test('기호가 아니면 그대로 글이다', () => {
    for (const [before, typed] of [
      ['#######', ' '], ['#', '가'], ['', '#'], ['', '-'], ['가 -', ' '], [' #', ' '], ['--', ' '], ['1', ' '], ['a.', ' '], ['', ' '], ['#', '\t'],
    ]) expect(blockMark(before, typed), `${before}|${typed}`).toBeNull();
  });

  test('이미 지나간 빈칸으로는 바꾸지 않는다(되돌린 뒤 이어 친 글)', () => {
    expect(blockMark('# ', '가')).toBeNull();
    expect(blockMark('- ', ' ')).toBeNull();
  });

  test('1이 아닌 번호는 친 수를 지키려고 글로 둔다', () => {
    for (const n of ['2.', '12.', '2026.', '0.', '3)']) expect(blockMark(n, ' ')).toBeNull();
  });
});

describe('막대 명령', () => {
  const SEL = { start: pos(1, 0), end: pos(3, 2) };
  const cmd = (text: string) => {
    const c = parseCommand(text);
    if (c.kind !== 'format') throw new Error(`${text}: ${c.kind}`);
    expect(isBlockCmdName(c.name)).toBe(true);
    return blockCmd(c.name, c.arg, SEL);
  };

  test('이름과 인자를 종류로', () => {
    expect(cmd('/제목 3')).toEqual({ cmd: { kind: 'SetBlockKind', ...SEL, block: { kind: 'heading', value: 3 } }, say: '제목 3' });
    expect(cmd('/제목')).toMatchObject({ cmd: { block: { kind: 'heading', value: 1 } }, say: '제목 1' });
    expect(cmd('/글머리표')).toMatchObject({ cmd: { block: { kind: 'bullet' } } });
    expect(cmd('/번호')).toMatchObject({ cmd: { block: { kind: 'number' } } });
    expect(cmd('/본문')).toMatchObject({ cmd: { block: { kind: 'body' } } });
  });

  test('목록은 뒤집지 않는다: 끄라는 말에 켜지 않고 /본문을 알려 준다', () => {
    for (const arg of ['끔', '끄기', '없음', '3']) for (const name of ['글머리표', '번호']) expect(cmd(`/${name} ${arg}`)).toEqual({ error: BLOCK_TEXT.listArg });
    expect(cmd('/글머리표 켬')).toMatchObject({ cmd: { block: { kind: 'bullet' } } });
  });

  test('제목 수준은 1~6만', () => {
    for (const bad of ['0', '7', '-1', '1.5', '큰', '1 2']) expect(cmd(`/제목 ${bad}`)).toEqual({ error: BLOCK_TEXT.headingRange });
  });

  test('목록 줄은 고르면 그 이름이 그대로 명령이고, Alt+T에서도 보인다', () => {
    const items = blockItems();
    expect(items.map((i) => i.name)).toEqual(['제목 1', '제목 2', '제목 3', '제목 4', '제목 5', '제목 6', '글머리표', '번호', '할일', '본문']);
    for (const it of items) expect(cmd(`/${it.name}`)).toHaveProperty('cmd');
    expect(scopeItems(items, 'para')).toEqual(items);
    expect(blockItems({ disabled: true }).every((i) => i.disabled)).toBe(true);
  });

  test('odt에서는 목록과 본문만이고, 치는 기호는 알리지 않는다', () => {
    const items = blockItems({ listsOnly: true });
    expect(items.map((i) => [i.name, i.hint])).toEqual([['글머리표', undefined], ['번호', undefined], ['본문', BLOCK_TEXT.bodyHint]]);
    expect(scopeItems(items, 'para')).toEqual(items);
    expect(blockItems({ listsOnly: true, disabled: true }).every((i) => i.disabled)).toBe(true);
    const names = ['제목', '글머리표', '번호', '할일', '본문', '굵게'];
    const can = (format: string) => names.filter((n) => canBlock(docCaps(format), n));
    expect(can('odt')).toEqual(['글머리표', '번호', '본문']);
    expect(can('md')).toEqual(['제목', '글머리표', '번호', '할일', '본문']);
    expect(can('hwpx')).toEqual([]);
  });
});
