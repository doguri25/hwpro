// 사용법: node scripts/measure-edit.mjs [횟수=3]
// 화면부 편집 지연 재기(M2 T18, docs/dev/M2-측정.md).
// 개발 서버(릴리스 빌드: 자동 저장 조용한 시간은 제품 값 1.5초)와 vite 개발 서버를 띄우고, 헤드리스 크로미움(1440x900)으로
// testkit 4쪽·120쪽 hwp의 사본을 열어 첫 문단 가운데를 누른 뒤 글자 50개를 30ms 간격으로 친다. 화면부의 시간 표지
// (ui/src/lib/edit/editor.svelte.ts)를 읽어 글자마다
//   overlay  의도를 받은 때 → 덧그림에 미리 보이는 글이 그려진 다음 프레임   (PRD 50ms)
//   paper    의도를 받은 때 → 그 글이 든 수정 번호의 쪽 그림이 붙은 때     (10쪽 50ms, 큰 문서 0.3초 예산)
// 의 중앙·90%·최대와, 마지막 글자 뒤 알약이 "저장됨"이 될 때까지(PRD 2초)를 낸다. 결과는 JSON 한 줄씩.
// 미리 할 것: cargo build --release -p bitgeul-devserver,
//            cargo run -p bitgeul-core --features testkit --example make_fixtures -- <시험 문서 폴더>
//            (기본 폴더 target/fixtures. long-120.hwp도 이것이 만든다)
// 포트: MEASURE_WEB_PORT(기본 5483), MEASURE_DEV_PORT(기본 9097). 시험 문서 폴더: MEASURE_FIXTURE_DIR.
// 글쇠 간격(ms): MEASURE_TYPE_DELAY(기본 30. 사람이 치는 빠르기는 100~150).
// 실행 파일: MEASURE_DEVSERVER(기본 $CARGO_TARGET_DIR 또는 target 아래 release/bitgeul-devserver). 띄운 서버는 pid로만 끈다.
// 한계: 헤드리스 크로미움 수치다. 실제 앱(WebKitGTK)의 그리기와 다르다. 크로미움은 창이 보이지 않아도 rAF를 돌린다.
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import net from 'node:net';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '..');
const uiRoot = resolve(repo, 'ui');
const { chromium } = createRequire(resolve(uiRoot, 'package.json'))('@playwright/test');

const runs = Number(process.argv[2] ?? 3);
const fixtureDir = resolve(process.env.MEASURE_FIXTURE_DIR ?? resolve(repo, 'target/fixtures'));
const targetDir = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : resolve(repo, 'target');
const devserver = process.env.MEASURE_DEVSERVER ?? resolve(targetDir, 'release/bitgeul-devserver');
const webPort = Number(process.env.MEASURE_WEB_PORT ?? 5483);
const devPort = Number(process.env.MEASURE_DEV_PORT ?? 9097);
const webUrl = `http://127.0.0.1:${webPort}`;
const devUrl = `http://127.0.0.1:${devPort}`;
const DOCS = ['four-pages.hwp', 'long-120.hwp'];
const CHARS = 50;
const DELAY = Number(process.env.MEASURE_TYPE_DELAY ?? 30);

const children = [];
function start(cmd, args, opts) {
  // 오류 출력은 그대로 보인다(같은 폴더의 다른 vite가 떠 있으면 vite가 잠금 오류로 끝난다).
  const p = spawn(cmd, args, { ...opts, stdio: ['ignore', 'ignore', 'inherit'], detached: false });
  children.push(p);
  return p;
}
function stopAll() {
  for (const p of children) if (p.exitCode === null) p.kill('SIGTERM');
}
process.on('exit', stopAll);
process.on('SIGINT', () => process.exit(130));

function isOpen(port) {
  return new Promise((r) => {
    const s = net.connect(port, '127.0.0.1', () => (s.end(), r(true)));
    s.on('error', () => r(false));
  });
}
async function waitPort(port, ms) {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    if (await isOpen(port)) return;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`포트 ${port}가 ${ms}ms 안에 열리지 않음`);
}

for (const port of [devPort, webPort]) {
  if (await isOpen(port)) throw new Error(`포트 ${port}를 이미 누가 쓰고 있다`);
}
// 보관함은 재기마다 새 임시 폴더에(받은 원본이 쌓이지 않게).
const dataDir = mkdtempSync(join(tmpdir(), 'measure-edit-'));
start(devserver, [], {
  cwd: repo,
  env: { ...process.env, BITGEUL_DEV_PORT: String(devPort), BITGEUL_FIXTURE_DIR: fixtureDir, BITGEUL_DATA_DIR: dataDir },
});
start(resolve(uiRoot, 'node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], {
  cwd: uiRoot,
  env: { ...process.env, BITGEUL_WEB_PORT: String(webPort), VITE_BITGEUL_DEV_URL: devUrl },
});
await waitPort(devPort, 30_000);
await waitPort(webPort, 60_000);

async function call(page, name, args) {
  const res = await page.request.post(`${devUrl}/cmd/${name}`, { data: args ?? undefined, headers: { 'Content-Type': 'application/json' } });
  const body = await res.json();
  if (!res.ok()) throw new Error(`${name}: ${JSON.stringify(body)}`);
  return body;
}

function stats(v) {
  const s = [...v].sort((a, b) => a - b);
  const q = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  const r1 = (x) => Math.round(x * 10) / 10;
  return { n: s.length, p50: r1(q(0.5)), p90: r1(q(0.9)), max: r1(s[s.length - 1]) };
}

const browser = await chromium.launch();
try {
  for (const doc of DOCS) {
    for (let i = 1; i <= runs; i++) {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
      await page.goto(webUrl);
      for (const d of await call(page, 'doc_list')) await call(page, 'doc_close', { docId: d.docId });
      const work = `work/measure-${i}-${doc}`;
      await call(page, 'dev_alter_file', { path: work, op: 'remove' }).catch(() => {});
      await call(page, 'dev_copy_fixture', { src: doc, dst: work });
      await page.goto(`${webUrl}/?theme=aurora&effects=plain&open=${encodeURIComponent(work)}`);
      const svg = page.locator('.scroller .slot[data-page="0"] svg').first();
      await svg.locator('text').first().waitFor({ state: 'attached', timeout: 120_000 });
      await page.waitForTimeout(1000);
      // 첫 문단 "빛글 시험 1-1"의 "험" 뒤를 누른다.
      const box = await svg.evaluate((el) => {
        const r = [...el.querySelectorAll('text')].find((t) => t.textContent === '험').getBoundingClientRect();
        return { x: r.right - 1, y: r.top + r.height / 2 };
      });
      await page.mouse.click(box.x, box.y);
      await page.waitForTimeout(500);
      // 알약이 "저장됨"이 된 때를 페이지 안에서 잡는다(마지막 글자 뒤).
      await page.evaluate(() => {
        const w = window;
        w.__savedAt = null;
        const el = document.querySelector('.pill.current');
        new MutationObserver(() => {
          const t = document.querySelector('.pill.current .state')?.textContent?.trim();
          if (w.__armed && t === '저장됨' && w.__savedAt === null) w.__savedAt = performance.now();
        }).observe(el, { subtree: true, childList: true, characterData: true });
        performance.clearMarks();
      });
      const text = 'abcdefghijklmnopqrstuvwxyz'.repeat(2).slice(0, CHARS);
      await page.keyboard.type(text, { delay: DELAY });
      await page.evaluate(() => (window.__armed = true));
      await page.waitForFunction(() => window.__savedAt !== null, null, { timeout: 30_000 });
      const r = await page.evaluate(() => {
        const at = (name) => performance.getEntriesByName(name, 'mark')[0]?.startTime ?? null;
        const overlay = [];
        const paper = [];
        let n = 0;
        let lastIntent = 0;
        for (let k = 1; ; k++) {
          const i = at(`bitgeul:intent:${k}`);
          if (i === null) break;
          n = k;
          lastIntent = i;
          const o = at(`bitgeul:overlay:${k}`);
          const p = at(`bitgeul:paper:${k}`);
          if (o !== null) overlay.push(o - i);
          if (p !== null) paper.push(p - i);
        }
        return { n, overlay, paper, saveAfterLast: window.__savedAt - lastIntent };
      });
      const report = await call(page, 'dev_inspect_file', { path: work });
      const ok = report.paragraphs[0] === `빛글 시험${text} 1-1`;
      console.log(
        JSON.stringify({
          doc,
          run: i,
          chars: r.n,
          file_ok: ok,
          overlay_ms: stats(r.overlay),
          paper_ms: stats(r.paper),
          saved_after_last_char_ms: Math.round(r.saveAfterLast),
        }),
      );
      await page.close();
    }
  }
} finally {
  await browser.close();
  stopAll();
}
