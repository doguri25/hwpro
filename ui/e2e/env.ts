// 시험이 쓰는 포트·주소·폴더. 같은 기계에서 다른 작업이 5173·8787을 쓰면 환경 변수로 바꾼다.
//   BITGEUL_WEB_PORT  화면(vite) 포트, 기본 5173      BITGEUL_DEV_PORT  개발 서버 포트, 기본 8787
//   BITGEUL_FIXTURE_DIR  시험 문서 폴더(없으면 개발 서버가 작업 공간의 target/fixtures에 만든다)
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

export const REPO_ROOT = resolve(here, '../..');
export const UI_ROOT = resolve(here, '..');
export const WEB_PORT = Number(process.env.BITGEUL_WEB_PORT ?? 5173);
export const DEV_PORT = Number(process.env.BITGEUL_DEV_PORT ?? 8787);
export const WEB_URL = `http://127.0.0.1:${WEB_PORT}`;
export const DEV_URL = `http://127.0.0.1:${DEV_PORT}`;
export const FIXTURE_DIR = process.env.BITGEUL_FIXTURE_DIR
  ? resolve(process.env.BITGEUL_FIXTURE_DIR)
  : resolve(REPO_ROOT, 'target/fixtures');
/** `slow-`로 시작하는 문서만 이만큼(ms) 늦게 열린다(개발 서버의 디버그 빌드 전용 훅). */
// 느린 열기를 취소하는 시험이 느린 CI에서도 끝나기 전에 Esc를 누를 수 있게 넉넉히 둔다(이 문서를 기다리는 시험은 없다).
export const SLOW_OPEN_MS = 30_000;
/** 자동 저장의 조용한 시간(ms). 개발 서버의 디버그 빌드 전용 훅 `BITGEUL_SAVE_QUIET_MS`로 넘긴다. */
export const SAVE_QUIET_MS = 200;
/** 보관함 데이터 폴더(개발 서버 `BITGEUL_DATA_DIR`). */
export const DATA_DIR = resolve(FIXTURE_DIR, 'data');
