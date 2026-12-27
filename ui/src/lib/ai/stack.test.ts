// 보낼 글(띠와 카드)은 다른 떠 있는 것보다 늘 위에 있다. 거기 보인 글만 보인 것으로 치므로, 무엇이든 그 위를 덮으면 보지 못한 글이 나간다.
import { expect, test } from 'vitest';

const files = import.meta.glob<string>('/src/**/*.{svelte,css,ts}', { query: '?raw', import: 'default', eager: true });
const own = '/src/lib/ai/SendCard.svelte';
const layers = (text: string) => [...text.matchAll(/z-index:\s*(-?\d+)|z-index=["{]*(-?\d+)|zIndex\s*=\s*['"]?(-?\d+)/g)].map((m) => Number(m[1] ?? m[2] ?? m[3]));

test('보낼 글보다 높은 층이 없다', () => {
  const [mine] = layers(files[own]);
  const others = Object.entries(files).filter(([path]) => path !== own && !/\.test\.ts$|\/demo\//.test(path));
  expect(others.length).toBeGreaterThan(100);
  expect(others.flatMap(([path, text]) => layers(text).filter((z) => z >= mine).map((z) => `${path}: ${z}`))).toEqual([]);
  // 맨 위 층(top layer)에 띄우는 것은 어떤 층 번호로도 이길 수 없다.
  expect(others.filter(([, text]) => /showModal\(|showPopover\(|\spopover[\s=>]|requestFullscreen/.test(text)).map(([path]) => path)).toEqual([]);
});
