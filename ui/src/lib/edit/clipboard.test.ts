import { afterEach, describe, expect, test, vi } from 'vitest';
import { CLIP_WAIT_MS, clipboardPictures, clipboardText, inTime, normalizeNewlines } from './clipboard';

const ev = (data: string | null): ClipboardEvent =>
  ({ clipboardData: data === null ? null : { getData: (t: string) => (t === 'text/plain' ? data : '') } }) as unknown as ClipboardEvent;

describe('clipboard', () => {
  test('crlf and cr normalized', () => {
    expect(normalizeNewlines('a\r\nb\rc\nd')).toBe('a\nb\nc\nd');
    expect(normalizeNewlines('\r\n\r\n')).toBe('\n\n');
    expect(clipboardText(ev('가\r\n나\r다'))).toBe('가\n나\n다');
  });

  test('missing clipboardData gives empty string', () => {
    expect(clipboardText(ev(null))).toBe('');
  });
});

describe('clipboardPictures', () => {
  const file = (name: string, type: string) => new File([new Uint8Array([1])], name, { type });
  const pev = (text: string, files: File[]): ClipboardEvent =>
    ({
      clipboardData: {
        getData: (t: string) => (t === 'text/plain' ? text : ''),
        items: files.map((f) => ({ kind: 'file', type: f.type, getAsFile: () => f })),
        files,
      },
    }) as unknown as ClipboardEvent;

  test('clipboard text wins over picture', () => {
    expect(clipboardPictures(pev('글', [file('a.png', 'image/png')]))).toEqual([]);
  });

  test('picture files when no text; non-images skipped', () => {
    const png = file('a.png', 'image/png');
    expect(clipboardPictures(pev('', [png, file('b.txt', 'text/plain')]))).toEqual([png]);
    expect(clipboardPictures({ clipboardData: null } as unknown as ClipboardEvent)).toEqual([]);
  });

  test('falls back to files when items missing', () => {
    const png = file('a.png', 'image/png');
    const e = { clipboardData: { getData: () => '', files: [png] } } as unknown as ClipboardEvent;
    expect(clipboardPictures(e)).toEqual([png]);
  });
});

describe('클립보드 답의 한도', () => {
  afterEach(() => void vi.useRealTimers());

  test('제때 온 답과 거절은 그대로, 오지 않으면 한도에서 던진다', async () => {
    vi.useFakeTimers();
    expect(await inTime(Promise.resolve('글'))).toBe('글');
    await expect(inTime(Promise.reject(new Error('막힘')))).rejects.toThrow('막힘');
    let ended = '';
    void inTime(new Promise<string>(() => {})).then(
      () => (ended = '옴'),
      () => (ended = '늦음'),
    );
    await vi.advanceTimersByTimeAsync(CLIP_WAIT_MS - 1);
    expect(ended).toBe('');
    await vi.advanceTimersByTimeAsync(1);
    expect(ended).toBe('늦음');
    expect(vi.getTimerCount()).toBe(0);
  });
});
