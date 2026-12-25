import { expect, test } from 'vitest';
import { richNotice } from './richText';

const NONE = { tables: 0, pictures: 0, notes: 0, fields: 0, others: 0 };

test('뺀 것만 말하고, 다 옮겼으면 말하지 않는다', () => {
  expect(richNotice(NONE)).toBe('');
  expect(richNotice({ ...NONE, tables: 1, pictures: 2 })).toBe('표 1개와 그림 2개는 빼고 붙였습니다.');
  expect(richNotice({ ...NONE, notes: 3 })).toBe('각주 3개는 빼고 붙였습니다.');
  expect(richNotice({ tables: 1, pictures: 1, notes: 1, fields: 2, others: 1 }, [{ kind: 'font', name: '굴림' }, { kind: 'tabs' }])).toBe(
    '표 1개, 그림 1개, 각주 1개와 다른 개체 1개는 빼고 붙였습니다. 링크나 누름틀 2개는 보이는 글만 붙였습니다. 이 문서에 없는 것은 뺐습니다(글꼴 굴림, 탭).',
  );
});
