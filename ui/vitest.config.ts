import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  server: { fs: { allow: ['..'] } },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
    // docfonts.test.ts가 CSS 원문(?raw)을 읽는다. 기본값은 CSS를 빈 글로 바꾼다.
    css: { include: [/docfonts\.css/] },
  },
});
