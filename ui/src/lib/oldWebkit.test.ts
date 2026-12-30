import { expect, test } from 'vitest';

/**
 * 맥 13과 우분투 22.04의 옛 웹킷이 읽지 못하는 글. 하나라도 있으면 묶음 전체가 읽히지 않아 화면이 뜨지 않거나 그 자리에서 멈춘다.
 * 앱에서 쓰지 않는 것(시험, 시험이 쓰는 holdAnswer.ts, 가짜 핵심부 backend.fake.ts)은 뺀다.
 */
const sources = Object.entries(
  import.meta.glob<string>(['/src/**/*.{ts,svelte}', '!/src/**/*.test.ts', '!/src/**/*.fake.ts', '!/src/lib/edit/holdAnswer.ts'], { query: '?raw', import: 'default', eager: true }),
);

test.each([
  ['뒤돌아보기 정규식(사파리 16.4부터)', /\(\?<[=!]/],
  ['정규식의 v 표시(사파리 17부터)', /\/[dgimsuy]*v[dgimsuy]*\.(?:test|exec)\(/],
  ['배열을 베껴 고치는 함수', /\.(?:toSpliced|toSorted|toReversed)\(|\.with\(\s*[\w.]+\s*,/],
  ['사파리 17보다 새 함수', /\b(?:Promise\.withResolvers|Object\.groupBy|Map\.groupBy|Array\.fromAsync|URL\.canParse|AbortSignal\.any)\b/],
])('no %s', (_, pattern) => {
  expect(sources.length).toBeGreaterThan(100);
  expect(sources.filter(([, text]) => pattern.test(text)).map(([path]) => path)).toEqual([]);
});
