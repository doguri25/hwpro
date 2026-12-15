import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // 테마 값(../docs/design/tokens.json)을 개발 서버에서도 읽을 수 있게 한다.
  server: { port: 5173, strictPort: true, host: '127.0.0.1', fs: { allow: ['..'] } },
  preview: { port: 4173, strictPort: true, host: '127.0.0.1' },
});
