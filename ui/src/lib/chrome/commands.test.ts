import { expect, test } from 'vitest';
import { parseCommand } from './commands';

test('parseCommand', () => {
  expect(parseCommand('그림')).toEqual({ kind: 'picture' });
  expect(parseCommand(' /그림 ')).toEqual({ kind: 'picture' });
  expect(parseCommand('표')).toEqual({ kind: 'unknown', name: '표' });
  expect(parseCommand('표 3x3')).toEqual({ kind: 'unknown', name: '표' });
  expect(parseCommand('')).toEqual({ kind: 'unknown', name: '' });
});
