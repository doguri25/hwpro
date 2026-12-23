// 겉모습(설정 구역과 `/테마`·`/효과`)의 화면 글.
import type { EffectsLevel } from './theme';
import type { ThemeChoice } from './look.svelte';

export const LOOK_TEXT = {
  title: '겉모습',
  themeLabel: '테마',
  effectsLabel: '효과',
  themes: { auto: '자동', aurora: '오로라', holo: '홀로그램' } satisfies Record<ThemeChoice, string>,
  effects: { full: '전체', calm: '잔잔', plain: '정지' } satisfies Record<EffectsLevel, string>,
  themeHelp: '자동은 시스템이 밝으면 홀로그램, 어두우면 오로라입니다.',
  themeCommandHint: '오로라·홀로그램·자동',
  effectsCommandHint: '전체·잔잔·정지',
  themeSet: (name: string) => `테마: ${name}`,
  effectsSet: (name: string) => `효과: ${name}`,
  themeUsage: '`/테마 오로라`, `/테마 홀로그램`, `/테마 자동`처럼 적어 주세요.',
  effectsUsage: '`/효과 전체`, `/효과 잔잔`, `/효과 정지`처럼 적어 주세요.',
} as const;
