// 사용법: node scripts/gl-check/build.mjs [나올 html]   (저장소 뿌리에서. ui/node_modules가 있어야 한다)
// 빛 무대와 재는 코드를 파일 하나짜리 html로 묶는다. 맥에서는 이 파일만 읽으므로 노드도 개발 서버도 필요 없다.
import { createRequire } from 'node:module';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { writeFileSync } from 'node:fs';
const here = dirname(fileURLToPath(import.meta.url));
const ui = resolve(here, '../../ui');
const need = createRequire(resolve(ui, 'package.json'));
const from = (name) => import(pathToFileURL(need.resolve(name)).href);
const [{ build }, { svelte }] = [await from('vite'), await from('@sveltejs/vite-plugin-svelte')];
const made = await build({
  root: ui, configFile: false, logLevel: 'warn', plugins: [svelte({ configFile: false, compilerOptions: { css: 'injected' }, emitCss: false })],
  build: { write: false, minify: true, target: 'safari16', lib: { entry: resolve(here, 'page.ts'), formats: ['iife'], name: 'glcheck' } },
});
const js = [made].flat()[0].output.find((o) => o.type === 'chunk').code.replaceAll('</script', '<\\/script');
const out = process.argv[2] ?? resolve(here, 'page.html');
writeFileSync(out, `<!doctype html><html lang="ko"><head><meta charset="utf-8"><title>빛 무대 재기</title><style>body{margin:0;background:var(--bg);font-family:var(--font)}</style></head><body><div id="app"></div><script>${js}</script></body></html>`);
console.log(out, js.length);
