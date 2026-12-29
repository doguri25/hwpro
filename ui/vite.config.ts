import { defineConfig, loadEnv } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Node 전역(@types/node 없이 쓰는 한 가지).
declare const process: { env: Record<string, string | undefined>; cwd(): string };

/**
 * 브라우저 길(개발 서버·미리 보기)에 붙이는 CSP. 앱(Tauri)의 값은 src-tauri/tauri.conf.json `app.security.csp`이고,
 * 이 문자열은 그것과 `connect-src`만 다르다(앱의 ipc 대신 개발 서버 주소와 vite의 HMR 소켓). 차이가 더 늘면
 * ui/e2e/open.spec.ts의 "CSP header matches the app's CSP"가 잡는다.
 */
function csp(devUrl: string, webPort: number, hmr: boolean): string {
  const connect = ['ipc:', 'http://ipc.localhost', devUrl];
  if (hmr) connect.push(`ws://127.0.0.1:${webPort}`, `ws://localhost:${webPort}`);
  return [
    "default-src 'self'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: blob:",
    "font-src 'self' data:",
    `connect-src ${connect.join(' ')}`,
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-src 'none'",
  ].join('; ');
}

export default defineConfig(({ mode }) => {
  // 포트는 환경 변수로 바꿀 수 있다(같은 기계에서 여러 작업이 돌 때): 화면 BITGEUL_WEB_PORT(기본 5173),
  // 개발 서버 주소 VITE_BITGEUL_DEV_URL(기본 http://127.0.0.1:8787, backend.ts와 같은 기본값).
  const env = loadEnv(mode, process.cwd(), 'VITE_');
  const webPort = Number(process.env.BITGEUL_WEB_PORT ?? 5173);
  const devUrl = env.VITE_BITGEUL_DEV_URL ?? 'http://127.0.0.1:8787';
  return {
    plugins: [svelte()],
    clearScreen: false,
    build: {
      rollupOptions: {
        output: {
          // 글꼴 파일은 이름을 그대로 둔다: 앱이 PDF를 만들 때 핵심부가 이 이름으로 읽는다(crates/bitgeul-core/src/docfonts.rs).
          // 나머지는 vite의 기본값이다.
          assetFileNames: (a) => (a.names.some((n) => /\.(?:woff2?|ttf)$/.test(n)) ? 'assets/fonts/[name][extname]' : 'assets/[name]-[hash][extname]'),
        },
      },
    },
    // 테마 값(../docs/design/tokens.json)을 개발 서버에서도 읽을 수 있게 한다.
    server: {
      port: webPort,
      strictPort: true,
      host: '127.0.0.1',
      fs: { allow: ['..'] },
      headers: { 'Content-Security-Policy': csp(devUrl, webPort, true) },
    },
    preview: {
      port: 4173,
      strictPort: true,
      host: '127.0.0.1',
      headers: { 'Content-Security-Policy': csp(devUrl, webPort, false) },
    },
  };
});
