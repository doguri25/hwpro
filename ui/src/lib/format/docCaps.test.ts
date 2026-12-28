import { describe, expect, test, vi } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { DocsStore } from '../docs/docs.svelte';
import { docCaps } from './docCaps';

describe('docCaps', () => {
  test('hwp·hwpx(와 모르는 형식·null)는 모두 된다', () => {
    for (const f of ['hwp', 'hwpx', 'hwp3', 'hml', null, undefined, 'zzz']) {
      expect(docCaps(f)).toMatchObject({ format: true, marks: false, breaks: true, tables: true, history: true, note: '' });
    }
  });
  test('md는 모양 가운데 굵게·기울임·취소선만 되고 지난 모습이 안 되며 알림 글이 있다', () => {
    expect(docCaps('md')).toEqual({
      format: false,
      marks: true,
      blocks: true,
      breaks: false,
      memos: false,
      addMemo: false,
      slots: false,
      tables: false,
      history: false,
      note: '마크다운으로 적을 수 없는 서식입니다.',
      historyNote: '이 형식은 지난 모습을 남기지 않습니다.',
    });
  });
  test('odt도 안 되고 odt 알림 글이 있다', () => {
    const c = docCaps('odt');
    expect(c.format).toBe(false);
    expect(c.marks).toBe(false);
    expect(c.breaks).toBe(false);
    expect(c.tables).toBe(false);
    expect(c.history).toBe(false);
    expect(c.note).toBe('ODT에서는 아직 서식을 바꿀 수 없습니다.');
  });
});

describe('md_hides_format_tools', () => {
  test('md 탭은 형식을 요약에서 받고, 그 형식으로는 글자 도구·모양 명령·지난 모습을 보내지 않는다', async () => {
    vi.useFakeTimers();
    const fake = new FakeBackend();
    fake.addEditable('메모.md', ['제목', '첫 문단']);
    fake.addEditable('공문.hwpx', ['글']);
    const store = new DocsStore(fake);
    try {
      await store.start();
      const md = store.tabs.find((t) => t.name === '메모.md')!;
      const hwpx = store.tabs.find((t) => t.name === '공문.hwpx')!;
      expect(md.format).toBe('md');
      expect(docCaps(md.format).format).toBe(false);
      expect(docCaps(md.format).history).toBe(false);
      expect(docCaps(md.format).note).toBe('마크다운으로 적을 수 없는 서식입니다.');
      expect(docCaps(hwpx.format)).toMatchObject({ format: true, history: true });
    } finally {
      store.dispose();
      vi.useRealTimers();
    }
  });
});
