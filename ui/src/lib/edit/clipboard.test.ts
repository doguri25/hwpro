import { describe, expect, test } from 'vitest';
import { clipboardText, normalizeNewlines } from './clipboard';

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
