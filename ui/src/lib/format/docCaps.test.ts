import { describe, expect, test, vi } from 'vitest';
import { FakeBackend } from '../backend.fake';
import { DocsStore } from '../docs/docs.svelte';
import { docCaps } from './docCaps';

describe('docCaps', () => {
  test('hwp·hwpx(와 모르는 형식·null)는 모두 된다', () => {
    for (const f of ['hwp', 'hwpx', 'hwp3', 'hml', null, undefined, 'zzz']) {
      expect(docCaps(f)).toMatchObject({ pictureSize: true, pictureLooks: true, format: true, letters: false, marks: false, blocks: false, lists: false, breaks: true, links: true, bookmarks: true, tables: true, tableMake: true, tableLooks: true, columnAlign: false, source: false, note: '' });
    }
  });
  test('md는 모양 가운데 굵게·기울임·취소선만, 표는 줄과 칸만 되며 알림 글이 있다', () => {
    expect(docCaps('md')).toEqual({
      format: false,
      letters: false,
      marks: true,
      blocks: true,
      lists: true,
      breaks: true,
      links: true,
      bookmarks: false,
      memos: false,
      addMemo: false,
      slots: false,
      tables: true,
      tableMake: true,
      tableLooks: false,
      columnAlign: true,
      source: true,
      pictureSize: false,
      pictureLooks: false,
      toc: true,
      note: '마크다운으로 적을 수 없는 서식입니다.',
    });
  });
  test('odt는 글자 모양과 목록, 새 표, 그림 크기까지 되고(제목은 안 된다) odt 알림 글이 있다', () => {
    const c = docCaps('odt');
    expect(c.format).toBe(false);
    expect(c).toMatchObject({ letters: true, marks: false, blocks: false, lists: true });
    expect(c).toMatchObject({ breaks: true, links: false, bookmarks: false });
    expect(c).toMatchObject({ tables: true, tableMake: true, tableLooks: false, columnAlign: false, pictureSize: true, pictureLooks: false, toc: false });
    expect(c.note).toBe('ODT에서는 아직 할 수 없습니다. 글자 모양과 목록은 바꿀 수 있습니다.');
  });
});

describe('md_hides_format_tools', () => {
  test('md 탭은 형식을 요약에서 받고, 그 형식으로는 글자 도구·모양 명령을 보내지 않는다', async () => {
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
      expect(docCaps(md.format).note).toBe('마크다운으로 적을 수 없는 서식입니다.');
      expect(docCaps(hwpx.format)).toMatchObject({ format: true });
    } finally {
      store.dispose();
      vi.useRealTimers();
    }
  });
});
