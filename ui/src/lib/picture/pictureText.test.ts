import { describe, expect, test } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { ERROR_CODES } from '../protocol';
import { HANDLE_IDS, handleLabel, partialText, pictureErrorText, TOOL_ITEM_TEXT, unknownCommandText } from './pictureText';
import { pictureTools } from './pictureTools';

describe('pictureText', () => {
  test('texts match the plan table', () => {
    expect(handleLabel('nw')).toBe('크기 조절: 왼쪽 위');
    expect(HANDLE_IDS.map(handleLabel)).toEqual(
      ['왼쪽 위', '위', '오른쪽 위', '오른쪽', '오른쪽 아래', '아래', '왼쪽 아래', '왼쪽'].map((n) => `크기 조절: ${n}`),
    );
    expect(unknownCommandText('표')).toBe('아직 없는 명령입니다: /표');
    expect(partialText(2, 1)).toBe('그림 2개를 넣었습니다. 1개는 넣지 못했습니다.');
  });

  test('picture error texts equal the fake core messages', async () => {
    const fake = new FakeBackend({ clock: () => 0 });
    const id = fake.addEditable('a.hwp', ['가']).docId;
    for (const code of ['PICTURE_FORMAT', 'PICTURE_TOO_LARGE', 'PICTURE_UNRENDERABLE'] as const) {
      fake.failNextPicture(code);
      const r = await fake.docEdit(id, [{ kind: 'InsertPicture', at: { section: 0, para: 0, offset: 0, cell: [] }, name: 'x', width: null, height: null, placement: 'inline' }]).catch((e: Error) => e);
      expect((r as Error).message).toBe(pictureErrorText(code));
    }
    expect(pictureErrorText(ERROR_CODES[0])).toBeNull();
  });

  test('tool item texts equal pictureTools labels', () => {
    const items = pictureTools({ placement: 'inline', natural: [1, 1] } as never);
    expect(items.map((i) => i.label)).toEqual(Object.values(TOOL_ITEM_TEXT));
  });
});
