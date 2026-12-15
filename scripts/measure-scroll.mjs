// 사용법: node scripts/measure-scroll.mjs [횟수=3]
// 화면 넘기기 매끄러움 재기(T17, docs/dev/M1-측정.md).
// 개발 서버(릴리스 빌드)와 vite 개발 서버를 띄우고, 헤드리스 크로미움(1440x900)으로 testkit 120쪽 문서를 연 뒤
// 스크롤하며 requestAnimationFrame 간격을 모은다. 장면 둘:
//   end2s     2초 동안 맨 끝까지 고르게(쪽이 프레임마다 바뀌는 가장 심한 경우)
//   read4s    초당 2,000px로 4초(읽듯이 넘기기, 약 1.6쪽/초)
// 효과 단계(?effects=full 기본값, plain)마다 횟수만큼 돈다. 결과는 JSON 한 줄씩.
// 미리 할 것: cargo build --release -p bitgeul-devserver,
//            cargo run -p bitgeul-core --features testkit --example make_fixtures -- target/fixtures
// 포트: MEASURE_WEB_PORT(기본 5473), MEASURE_DEV_PORT(기본 9087). 띄운 서버는 pid로만 끈다.
// 한계: 헤드리스 크로미움 수치다. 실제 앱(WebKitGTK)의 그리기·합성과 다르다.
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import net from 'node:net';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '..');
const uiRoot = resolve(repo, 'ui');
const { chromium } = createRequire(resolve(uiRoot, 'package.json'))('@playwright/test');

const runs = Number(process.argv[2] ?? 3);
// 다른 문서로 재려면: MEASURE_FIXTURE_DIR=<폴더> MEASURE_DOC=<그 폴더 안 파일 이름>(개발 서버는 그 폴더 안 파일만 연다)
const fixtureDir = resolve(process.env.MEASURE_FIXTURE_DIR ?? resolve(repo, 'target/fixtures'));
const docName = process.env.MEASURE_DOC ?? 'long-120.hwpx';
const webPort = Number(process.env.MEASURE_WEB_PORT ?? 5473);
const devPort = Number(process.env.MEASURE_DEV_PORT ?? 9087);
const webUrl = `http://127.0.0.1:${webPort}`;
const devUrl = `http://127.0.0.1:${devPort}`;

const children = [];
function start(cmd, args, opts) {
  const p = spawn(cmd, args, { ...opts, stdio: ['ignore', 'ignore', 'ignore'], detached: false });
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
    const ok = await new Promise((r) => {
      const s = net.connect(port, '127.0.0.1', () => (s.end(), r(true)));
      s.on('error', () => r(false));
    });
    if (ok) return;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`포트 ${port}가 ${ms}ms 안에 열리지 않음`);
}

// 앞서 돈 서버가 포트를 아직 쥐고 있으면 놓을 때까지 기다린다
for (const port of [devPort, webPort]) {
  const until = Date.now() + 30_000;
  while (Date.now() < until && (await isOpen(port))) await new Promise((r) => setTimeout(r, 300));
}
start(resolve(repo, 'target/release/bitgeul-devserver'), [], {
  cwd: repo,
  env: { ...process.env, BITGEUL_DEV_PORT: String(devPort), BITGEUL_FIXTURE_DIR: fixtureDir },
});
start(resolve(uiRoot, 'node_modules/.bin/vite'), ['--port', String(webPort), '--strictPort', '--host', '127.0.0.1'], {
  cwd: uiRoot,
  env: { ...process.env, BITGEUL_WEB_PORT: String(webPort), VITE_BITGEUL_DEV_URL: devUrl },
});
await waitPort(devPort, 30_000);
await waitPort(webPort, 60_000);

async function closeAll(page) {
  const list = await (await page.request.post(`${devUrl}/cmd/doc_list`, { headers: { 'Content-Type': 'application/json' } })).json();
  for (const d of list) {
    await page.request.post(`${devUrl}/cmd/doc_close`, { data: { docId: d.docId }, headers: { 'Content-Type': 'application/json' } });
  }
}

// 페이지 안에서 돈다: 스크롤하며 rAF 간격(ms)을 모은다.
function scrollInPage({ mode }) {
  return new Promise((done) => {
    const el = document.querySelector('.scroller');
    const total = el.scrollHeight - el.clientHeight;
    const dur = mode === 'end2s' ? 2000 : 4000;
    const speed = mode === 'end2s' ? total / 2000 : 2; // px/ms
    el.scrollTop = 0;
    const gaps = [];
    // 주 스레드를 50ms 넘게 쥔 일(longtask)의 수와 합
    const longs = [];
    const po = new PerformanceObserver((l) => { for (const e of l.getEntries()) longs.push(e.duration); });
    try { po.observe({ type: 'longtask' }); } catch { /* 지원하지 않는 엔진 */ }
    let t0 = null;
    let last = null;
    const step = (t) => {
      if (t0 === null) t0 = t;
      if (last !== null) gaps.push(t - last);
      last = t;
      const e = t - t0;
      el.scrollTop = Math.min(total, e * speed);
      if (e < dur) requestAnimationFrame(step);
      else {
        // 끝에서 보이는 쪽에 그림이 붙었는지
        const sc = el.getBoundingClientRect();
        const vis = [...el.querySelectorAll('.slot[data-page]')].filter((s) => {
          const r = s.getBoundingClientRect();
          return r.bottom > sc.top && r.top < sc.bottom;
        });
        po.disconnect();
        done({ gaps, longs, total, visible: vis.length, visibleWithSvg: vis.filter((s) => s.querySelector('svg')).length });
      }
    };
    requestAnimationFrame(step);
  });
}

function stats(gaps) {
  const s = [...gaps].sort((a, b) => a - b);
  const q = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  const mean = s.reduce((a, b) => a + b, 0) / s.length;
  const r1 = (v) => Math.round(v * 10) / 10;
  return {
    frames: s.length,
    mean_ms: r1(mean),
    p95_ms: r1(q(0.95)),
    max_ms: r1(s[s.length - 1]),
    over20_9: s.filter((g) => g > 16.7 * 1.25).length, // 60장 기준에서 한 장 이상 놓친 간격(20.9ms 초과)
    over22_2: s.filter((g) => g > 22.2).length,
    fps: r1(1000 / mean),
  };
}

const browser = await chromium.launch();
try {
  for (const effects of ['full', 'plain']) {
    for (const mode of ['end2s', 'read4s']) {
      for (let i = 1; i <= runs; i++) {
        const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
        await page.goto(webUrl);
        await closeAll(page);
        await page.goto(`${webUrl}/?theme=aurora&effects=${effects}&open=${encodeURIComponent(docName)}`);
        await page.locator('.scroller .slot[data-page="0"] svg').first().waitFor({ state: 'attached', timeout: 30_000 });
        await page.waitForTimeout(1500); // 떠오르는 연출과 글꼴이 끝나게
        const r = await page.evaluate(scrollInPage, { mode });
        const lt = { longtasks: r.longs.length, longtask_ms: Math.round(r.longs.reduce((a, b) => a + b, 0)) };
        console.log(JSON.stringify({ doc: docName, effects, mode, run: i, ...lt, scroll_px: r.total, end_visible: r.visible, end_visible_with_svg: r.visibleWithSvg, ...stats(r.gaps) }));
        await page.close();
      }
    }
  }
} finally {
  await browser.close();
  stopAll();
}
