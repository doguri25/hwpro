import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  server: { fs: { allow: ['..'] } },
  // 컴포넌트를 jsdom에 띄우는 시험(mount)이 svelte의 브라우저판을 쓰게 한다. 없으면 서버판이 잡혀 mount가 없다.
  resolve: { conditions: ['browser'] },
  test: {
    environment: 'jsdom',
    // 앱 전체를 처음 불러오는 준비(beforeEach)가 붐비는 기계에서 10초를 넘긴다.
    hookTimeout: 30_000,
    include: ['src/**/*.test.ts'],
    // docfonts.test.ts가 CSS 원문(?raw)을 읽는다. 기본값은 CSS를 빈 글로 바꾼다.
    css: { include: [/docfonts\.css/] },
  },
});
