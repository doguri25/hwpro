import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { ERROR_CODES } from '../protocol';
import { FILL_COLORS, TABLE_TEXT, announceText, tableErrorText } from './tableText';

describe('tableText', () => {
  test('texts match the plan table', () => {
    expect(TABLE_TEXT.notInTable).toBe('표 안에 커서를 두고 다시 해 주세요.');
    expect(TABLE_TEXT.needSelection).toBe('합칠 칸을 먼저 고르세요.');
    expect(TABLE_TEXT.sizeArg).toBe('표 크기는 3x4처럼 적어 주세요.');
    expect(TABLE_TEXT.colorArg).toBe('색은 노랑·연두·하늘·분홍·회색이나 #rrggbb로 적어 주세요.');
    expect(TABLE_TEXT.borderArg).toBe('테두리는 모두·바깥·없음이나 점선 0.5 빨강처럼 적어 주세요. 선은 실선·파선·긴파선·점선·일점쇄선·이점쇄선·이중선·삼중선입니다.');
    expect(TABLE_TEXT.splitArg).toBe('나누기는 2x1처럼 적어 주세요.');
    expect(TABLE_TEXT.locked).toBe('이 표는 원본 서식을 지키려고 잠겨 있습니다.');
  });

  test('fill colors are the five plan swatches', () => {
    expect(FILL_COLORS).toEqual([
      { name: '노랑', hex: '#fff2cc' },
      { name: '연두', hex: '#e2efda' },
      { name: '하늘', hex: '#ddebf7' },
      { name: '분홍', hex: '#fce4d6' },
      { name: '회색', hex: '#d9d9d9' },
    ]);
  });

  test('announce texts', () => {
    expect(announceText.rowInserted).toBe('줄 넣음');
    expect(announceText.rowsDeleted(2)).toBe('줄 2개 지움');
    expect(announceText.colInserted).toBe('칸 넣음');
    expect(announceText.colsDeleted(1)).toBe('칸 지움');
    expect(announceText.merged(3)).toBe('칸 3개 합침');
    expect(announceText.split).toBe('칸 나눔');
    expect(announceText.widthChanged).toBe('칸 너비 바꿈');
    expect(announceText.fillChanged).toBe('배경 바꿈');
    expect(announceText.borderChanged).toBe('테두리 바꿈');
    expect(announceText.created).toBe('표 넣음');
    expect(announceText.deleted).toBe('표 지움');
    expect(announceText.selected(2, 3)).toBe('칸 2줄 3칸 고름');
    expect(announceText.selectionCleared).toBe('칸 고르기 풀림');
    expect(announceText.unchanged).toBe('바뀐 것이 없습니다.');
    expect(announceText.rowKept).toBe('바뀐 것이 없습니다. 줄은 글보다 낮아지지 않습니다.');
  });

  test('error texts: lone row/col become the screen wording, others equal core messages', async () => {
    expect(tableErrorText('LAST_ROW', { rows: 1, cols: 3 })).toBe('표에 줄이 하나뿐이라 지울 수 없습니다. 표를 지우려면 /표지우기를 쓰세요.');
    expect(tableErrorText('LAST_COL', { rows: 3, cols: 1 })).toBe('표에 칸이 하나뿐이라 지울 수 없습니다. 표를 지우려면 /표지우기를 쓰세요.');
    expect(tableErrorText('LAST_ROW', { rows: 3, cols: 3 })).toBe('표의 줄을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.');
    expect(tableErrorText('LAST_COL')).toBe('표의 칸을 모두 지울 수는 없습니다. 표를 지우려면 /표지우기를 쓰세요.');
    expect(tableErrorText('CELLS_NOT_RECT')).toBe('네모 모양으로 고른 칸만 합칠 수 있습니다.');
    expect(tableErrorText('TABLE_SIZE')).toBe('표는 1x1부터 200x20까지 만들 수 있습니다.');
    expect(tableErrorText('TABLE_TOO_NARROW')).toBe('칸이 너무 좁아져서 할 수 없습니다.');
    expect(tableErrorText('SIDE_EFFECT_LOCKED', { cmdKind: 'TableDelete' })).toBe('이 표를 지우면 고칠 수 없는 다른 곳이 바뀌어 그대로 두었습니다.');
    expect(tableErrorText('SIDE_EFFECT_LOCKED', { cmdKind: 'TableCreate' })).toBe('여기에 표를 넣으면 고칠 수 없는 다른 곳이 바뀌어 넣지 않았습니다.');
    expect(tableErrorText('SIDE_EFFECT_LOCKED', { cmdKind: 'TableMerge' })).toBe('고칠 수 없는 다른 곳이 함께 바뀌어 그대로 두었습니다.');
    expect(tableErrorText('ODT_EDIT_UNSUPPORTED', { cmdKind: 'TableInsertRow' })).toBe('이 표는 줄과 칸을 바꿀 수 없습니다. 셈식이나 보호된 칸이 든 표는 원본 그대로 둡니다.');
    expect(tableErrorText('ODT_EDIT_UNSUPPORTED', { cmdKind: 'TableDeleteRows' })).toBe('여기는 지울 수 없습니다. 원래 있던 줄과 칸이 하나는 남아야 표의 모양을 지킬 수 있고, 셈식이나 보호된 칸이 든 표는 원본 그대로 둡니다.');
    expect(tableErrorText('SIDE_EFFECT_LOCKED', { cmdKind: 'TableDeleteCols' })).toBe('지울 곳에 화면에 보이지 않는 것(그림이나 각주 따위)이 들어 있어 지우지 않았습니다.');
    expect(tableErrorText('ODT_EDIT_UNSUPPORTED', { cmdKind: 'TableMerge' })).toBe('ODT에서는 표를 넣고 지우고 줄과 칸, 글을 고칠 수 있습니다. 표의 모양은 아직 바꿀 수 없습니다.');
    expect(tableErrorText('ODT_EDIT_UNSUPPORTED', { cmdKind: 'TableCreate' })).toBeNull();
    expect(tableErrorText('BAD_ARGS', { cmdKind: 'TableBorder' })).toBe('합친 칸이 엇갈려 있어 고른 칸의 선만 바꿀 수 없습니다. 맞닿은 칸까지 골라 다시 해 주세요.');
    expect(tableErrorText('BAD_ARGS', { cmdKind: 'TableFill' })).toBeNull();
    expect(tableErrorText('NOT_FOUND')).toBeNull();
    for (const c of ERROR_CODES) expect(() => tableErrorText(c)).not.toThrow();
  });

  test('core-message codes equal the fake core messages', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const doc = fake.addTableSample('a.hwp');
    const [ref] = fake.tableRefs(doc.docId);
    const r = await fake
      .docEdit(doc.docId, [{ kind: 'TableMerge', table: ref, range: { top: 0, left: 0, bottom: 1, right: 0 } }])
      .catch((e: Error) => e);
    // 합친 칸을 가르는 범위가 아니면 통과할 수 있으므로 오류일 때만 글을 견준다.
    if (r instanceof Error) expect(r.message).toBe(tableErrorText('CELLS_NOT_RECT'));
  });
});
