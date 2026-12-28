// 브라우저 길 시험: 개발 서버(Rust)와 vite를 띄워 놓고 크로미움으로 화면을 몬다.
// 포트: BITGEUL_WEB_PORT(5173)·BITGEUL_DEV_PORT(8787). 로컬 크롬: PW_CHANNEL=chrome, 실행 파일: PW_CHROMIUM_PATH.
// 이미 떠 있는 서버를 쓰려면 PW_REUSE=1(문서 폴더·지연 훅이 같아야 한다). 추적은 PW_TRACE=on(기본 꺼짐).
import { defineConfig } from '@playwright/test';
import { DATA_DIR, DEV_PORT, DEV_URL, FIXTURE_DIR, REPO_ROOT, SAVE_QUIET_MS, SLOW_OPEN_MS, UI_ROOT, WEB_PORT, WEB_URL } from './e2e/env';
import type { Theme } from './e2e/fixtures';

const reuse = process.env.PW_REUSE === '1';
const trace = (process.env.PW_TRACE ?? 'off') as 'off' | 'on' | 'retain-on-failure';

const devserverEnv: Record<string, string> = {
  BITGEUL_DEV_PORT: String(DEV_PORT),
  BITGEUL_TEST_OPEN_DELAY_MS: String(SLOW_OPEN_MS),
  // 자동 저장의 조용한 시간(디버그 빌드 전용 훅). 저장 장면이 1.5초씩 기다리지 않게 줄인다.
  BITGEUL_SAVE_QUIET_MS: String(SAVE_QUIET_MS),
  // 보관함(받은 원본)은 시험 문서 폴더 아래에 둔다(프로세스마다 새 임시 폴더를 만들지 않게).
  BITGEUL_DATA_DIR: DATA_DIR,
  // 말로 고치기(첫 바퀴 D3): 소켓을 만들지 않는 가짜 AI 제공자(고른 글 뒤에 " (고침)").
  BITGEUL_AI_FAKE: '1',
  // 녹음 길 시험: 가짜 전사기가 녹음 5초마다 정해 둔 글 한 줄을 돌려준다(모델 없이).
  BITGEUL_STT_FAKE: '1',
  // 자동 업데이트 화면 시험: 밖으로 나가지 않는 가짜 목록·설치.
  BITGEUL_UPDATE_FAKE: '1',
};
if (process.env.BITGEUL_FIXTURE_DIR) devserverEnv.BITGEUL_FIXTURE_DIR = FIXTURE_DIR;

export default defineConfig<{ theme: Theme }>({
  testDir: './e2e',
  testMatch: '**/*.spec.ts',
  // 개발 서버는 하나이고 문서 목록을 나눠 쓴다(장면마다 처음에 모두 닫는다). 그래서 한 줄로 돈다.
  workers: 1,
  fullyParallel: false,
  retries: 0,
  timeout: 45_000,
  expect: { timeout: 10_000 },
  reporter: [['list']],
  outputDir: './test-results',
  use: {
    baseURL: WEB_URL,
    viewport: { width: 1440, height: 900 },
    trace,
    channel: process.env.PW_CHANNEL || undefined,
    launchOptions: { executablePath: process.env.PW_CHROMIUM_PATH || undefined },
  },
  projects: [
    { name: 'aurora', use: { theme: 'aurora' } },
    // 홀로그램 테마는 열기·실패 화면과 AI 제안 카드, 표기 검사, 용지 판 따위가 뜨는 장면만 한 번 더 본다.
    { name: 'holo', use: { theme: 'holo' }, testMatch: ['**/open.spec.ts', '**/ai.spec.ts', '**/ai-send.spec.ts', '**/markdown.spec.ts', '**/record.spec.ts', '**/check.spec.ts', '**/pagesetup.spec.ts', '**/looks.spec.ts', '**/deco.spec.ts', '**/barsmall.spec.ts', '**/changes.spec.ts', '**/barsmall2.spec.ts', '**/files.spec.ts', '**/setup.spec.ts', '**/brief.spec.ts', '**/brief-ai.spec.ts', '**/memo-link.spec.ts'] },
  ],
  webServer: [
    {
      // 처음이면 rhwp 빌드가 길다(몇 분). 로컬은 미리 `cargo build -p bitgeul-devserver`.
      command: 'cargo run -p bitgeul-devserver',
      cwd: REPO_ROOT,
      env: devserverEnv,
      port: DEV_PORT,
      reuseExistingServer: reuse,
      timeout: 900_000,
      stdout: 'pipe',
      stderr: 'pipe',
    },
    {
      // 같은 폴더에서 두 묶음을 나란히 돌릴 때만(포트·문서 폴더를 따로 준다): vite가 한 폴더에 하나만 뜨게 막는 잠금을 푼다.
      command: process.env.BITGEUL_VITE_SHARED === '1' ? 'pnpm dev --bypass-lock' : 'pnpm dev',
      cwd: UI_ROOT,
      env: { BITGEUL_WEB_PORT: String(WEB_PORT), VITE_BITGEUL_DEV_URL: DEV_URL },
      port: WEB_PORT,
      reuseExistingServer: reuse,
      timeout: 120_000,
    },
  ],
});
