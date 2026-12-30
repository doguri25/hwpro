import { beforeEach, describe, expect, test } from 'vitest';
import { parseCommand } from '../chrome/commands';
import { look } from './look.svelte';
import { runLook } from './lookCommand';

beforeEach(() => {
  localStorage.clear();
  look.start('aurora', 'full');
});

describe('/테마 · /효과', () => {
  test('막대 명령으로 읽는다', () => {
    expect(parseCommand('/테마 홀로그램')).toEqual({ kind: 'theme', arg: '홀로그램' });
    expect(parseCommand('효과 정지')).toEqual({ kind: 'effects', arg: '정지' });
  });

  test('이름으로 고르고, 인자 없는 /테마는 오가고, /효과는 돈다', () => {
    const said: string[] = [];
    const say = (m: string) => said.push(m);
    expect(runLook('theme', '', say)).toBe(true);
    expect(look.theme).toBe('holo');
    expect(runLook('theme', '자동', say)).toBe(true);
    expect(look.theme).toBe('auto');
    expect(runLook('effects', '정지', say)).toBe(true);
    expect(look.effects).toBe('plain');
    expect(runLook('effects', '', say)).toBe(true);
    expect(look.effects).toBe('full');
    expect(said[0]).toBe('테마: 홀로그램');
  });

  test('모르는 인자는 쓰는 법을 알리고 아무것도 바꾸지 않는다', () => {
    const said: string[] = [];
    expect(runLook('theme', '보라', (m) => said.push(m))).toBe(false);
    expect(look.theme).toBe('aurora');
    expect(runLook('effects', '없음', (m) => said.push(m))).toBe(false);
    expect(said).toEqual(['/테마 오로라, /테마 홀로그램, /테마 자동처럼 적어 주세요.', '/효과 전체, /효과 잔잔, /효과 정지처럼 적어 주세요.']);
  });
});
