// 모든 장면이 쓰는 시험 틀.
// - 장면마다 처음에 개발 서버의 열린 문서를 모두 닫는다(서버 상태를 장면끼리 나눠 쓰므로).
// - CSP 위반(`securitypolicyviolation`과 콘솔의 CSP 오류)과 잡히지 않은 스크립트 오류를 모아 장면 끝에서 0건을 확인한다.
// - 화면 밖으로 나가는 요청을 모은다(화면 주소·개발 서버 주소 밖이면 안 된다).
import { expect, test as base, type APIRequestContext, type Page, type Request as PwRequest, type TestInfo } from '@playwright/test';
import type { FormatState } from '../src/lib/protocol';
import { deflateSync } from 'node:zlib';
import { DEV_URL, WEB_URL } from './env';

export type Theme = 'aurora' | 'holo';

export interface Guard {
  /** 지금까지 모은 CSP 위반을 비운다(일부러 위반을 만든 장면용). */
  drainCsp(): Promise<string[]>;
  /** 지금까지 나간 요청 주소(data:·blob: 빼고). */
  requests(): string[];
}

/** 개발 서버 명령 호출(화면과 같은 길: POST /cmd/<이름>). */
export async function cmd<T = unknown>(request: APIRequestContext, name: string, args: unknown = null): Promise<T> {
  const res = await request.post(`${DEV_URL}/cmd/${name}`, { data: args ?? undefined, headers: { 'Content-Type': 'application/json' } });
  const body = await res.json();
  if (!res.ok()) throw new Error(`${name}: ${JSON.stringify(body)}`);
  return body as T;
}

interface Summary {
  docId: string;
  name: string;
}

// ---- 실패 진단 ----
// 장면이 실패했을 때만 표준 출력(과 testInfo 첨부)에 남긴다. 통과하는 장면에는 아무것도 찍지 않는다.
// 모으다 난 오류가 장면의 원래 실패를 가리지 않게 모든 읽기를 try로 감싼다.

/** 이 장면에서 `workCopy`가 만든 파일 경로(실패 때 저장된 글을 읽는 데 쓴다). */
let sceneWorkPaths: string[] = [];

const DIAG = '[실패 진단]';
const DIAG_TEXT_MAX = 200;
const DIAG_LAST = 10;
const DIAG_CMDS = 8;

const clip = (t: string, n = DIAG_TEXT_MAX): string => {
  const one = t.replace(/\s+/g, ' ').trim();
  return one.length > n ? `${one.slice(0, n)}…(${one.length}자)` : one;
};
const pathOf = (u: string): string => {
  try {
    return new URL(u).pathname;
  } catch {
    return clip(u, 80);
  }
};
const lastN = <T>(a: T[], n = DIAG_LAST): T[] => a.slice(Math.max(0, a.length - n));

/** 읽기 하나가 멈춰도 장면 정리가 막히지 않게 시간을 건다. */
async function guarded<T>(read: () => Promise<T>, ms = 3000): Promise<T | null> {
  try {
    return await Promise.race([read(), new Promise<null>((r) => setTimeout(() => r(null), ms))]);
  } catch {
    return null;
  }
}

interface Diag {
  /** 실패 진단 줄을 만들어 돌려준다(통과한 장면이면 빈 배열). */
  report(info: TestInfo): Promise<string[]>;
}

function startDiag(page: Page, request: APIRequestContext): Diag {
  const failed: string[] = [];
  const bad: string[] = [];
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  interface Cmd {
    name: string;
    status: string;
    /** 요청이 나간 때(Date.now). 응답이 오면 걸린 시간을 status에 붙인다. */
    t0: number;
  }
  /** 쪽 그림 요청이면 어느 문서·몇 쪽인지(응답 없이 끝난 요청이 어느 쪽인지 가리려고). 본문의 다른 값은 옮기지 않는다. */
  const argsOf = (r: PwRequest): string => {
    try {
      const a = JSON.parse(r.postData() ?? 'null') as { docId?: unknown; page?: unknown } | null;
      if (!a || typeof a !== 'object') return '';
      const parts: string[] = [];
      if (typeof a.docId === 'string') parts.push(`doc=${a.docId}`);
      if (typeof a.page === 'number') parts.push(`page=${a.page}`);
      return parts.length ? ` (${parts.join(' ')})` : '';
    } catch {
      return '';
    }
  };
  const cmds: Cmd[] = [];
  const byReq = new Map<unknown, Cmd>();
  const isDev = (u: string) => u.startsWith(DEV_URL + '/');
  const safe = (f: () => void) => {
    try {
      f();
    } catch {
      /* 진단 모으기는 장면을 건드리지 않는다 */
    }
  };
  page.on('request', (r) =>
    safe(() => {
      if (!isDev(r.url())) return;
      const c: Cmd = {
        name: `${r.method()} ${pathOf(r.url()).replace(/^\/cmd\//, '')}${argsOf(r)}`,
        status: '응답 없음',
        t0: Date.now(),
      };
      cmds.push(c);
      byReq.set(r, c);
      if (cmds.length > 200) cmds.shift();
    }),
  );
  page.on('response', (r) =>
    safe(() => {
      const c = byReq.get(r.request());
      if (c) c.status = `${r.status()} (${Date.now() - c.t0}ms)`;
      if (r.status() >= 400) bad.push(`${r.status()} ${r.request().method()} ${pathOf(r.url())}`);
    }),
  );
  page.on('requestfailed', (r) =>
    safe(() => {
      const why = r.failure()?.errorText ?? '까닭 모름';
      const c = byReq.get(r);
      if (c) c.status = `실패(${why})`;
      failed.push(`${r.method()} ${pathOf(r.url())} — ${why}`);
    }),
  );
  page.on('console', (m) =>
    safe(() => {
      if (m.type() === 'error') consoleErrors.push(clip(m.text()));
    }),
  );
  page.on('pageerror', (e) => safe(() => pageErrors.push(clip(e.message))));

  const screenLines = async (): Promise<string[] | null> =>
    guarded(() =>
      // 글자를 찾는 방식은 `paperText`·`glyphBox`와 같다: 쪽 그림(svg)의 text 요소. 같은 가로줄의 글자를 이어 줄로 만든다.
      page.evaluate(() => {
        const svg = document.querySelector('.scroller .slot[data-page="0"] svg');
        if (!svg) return ['(첫 쪽 그림이 없다)'];
        const lines: { y: number; t: string }[] = [];
        for (const el of svg.querySelectorAll('text')) {
          const y = Math.round(el.getBoundingClientRect().top / 4);
          const last = lines[lines.length - 1];
          if (last && last.y === y) last.t += el.textContent ?? '';
          else lines.push({ y, t: el.textContent ?? '' });
        }
        return lines.slice(0, 4).map((l) => l.t);
      }),
    );

  const focusInfo = async (): Promise<string | null> =>
    guarded(() =>
      page.evaluate(() => {
        const a = document.activeElement as HTMLElement | null;
        if (!a) return '없음';
        const label = a.getAttribute('aria-label') ?? '';
        const kind = label === '입력 막대' ? '입력 막대' : label === '문서 편집' ? '편집면(숨은 입력칸)' : a === document.body ? '문서 본문(초점 없음)' : '그 밖';
        return `태그=${a.tagName.toLowerCase()} 역할=${a.getAttribute('role') ?? '없음'} 이름표=${label || '없음'} 종류=${kind} 연결됨=${a.isConnected}`;
      }),
    );

  const screenInfo = async (): Promise<string[] | null> =>
    guarded(() =>
      page.evaluate(() => {
        const out: string[] = [];
        const screen = document.querySelector('.screen');
        out.push(`화면 상태 data-state=${screen?.getAttribute('data-state') ?? '없음'}`);
        for (const el of document.querySelectorAll('p.note, [role="alert"], [role="status"], .err')) {
          const t = (el.textContent ?? '').replace(/\s+/g, ' ').trim();
          if (t) out.push(`알림 ${el.tagName.toLowerCase()}${el.className ? '.' + String(el.className).split(/\s+/)[0] : ''}: ${t}`);
        }
        for (const el of document.querySelectorAll('[role="tab"]')) {
          const t = (el.textContent ?? '').replace(/\s+/g, ' ').trim();
          out.push(`탭 ${el.getAttribute('aria-selected') === 'true' ? '(현재) ' : ''}${t}`);
        }
        const st = document.querySelector('.pill.current .state');
        if (st) out.push(`저장 상태 글: ${(st.textContent ?? '').trim()}`);
        // 쪽 칸마다 그림이 붙었는지(빈 종이가 그림 없음인지, 그림은 있는데 글이 없는지 가린다).
        const slots = [...document.querySelectorAll('.scroller .slot')];
        out.push(`쪽 칸 ${slots.length}개${slots.length > 6 ? ' (앞 6개)' : ''}`);
        for (const el of slots.slice(0, 6)) {
          const svg = el.querySelector('svg');
          const err = el.querySelector('.err') ? ' 오류글=있음' : '';
          out.push(`  칸 data-page=${el.getAttribute('data-page')} 그림=${svg ? `있음(text ${svg.querySelectorAll('text').length}개)` : '없음'}${err}`);
        }
        return out;
      }),
    );

  return {
    async report(info) {
      if (info.status === info.expectedStatus || info.status === 'skipped' || info.status === 'interrupted') return [];
      const L: string[] = [];
      const add = (s: string) => L.push(`${DIAG} ${clip(s, 400)}`);
      try {
        add(`장면: ${info.titlePath.slice(1).join(' > ')} (${info.status})`);
        const closed = page.isClosed();
        if (closed) add('페이지가 이미 닫혀 있어 화면 항목은 읽지 못함');
        if (!closed) {
          const lines = await screenLines();
          if (!lines) add('화면에 그려진 글: 읽지 못함');
          else {
            add(`화면에 그려진 글(첫 쪽 앞 ${lines.length}줄)`);
            lines.forEach((t, i) => add(`  화면 ${i}: ${clip(t)}`));
          }
        }
        if (sceneWorkPaths.length === 0) add('저장된 파일의 글: 이 장면은 workCopy를 쓰지 않아 파일 경로를 모름');
        for (const path of sceneWorkPaths.slice(0, 2)) {
          const rep = await guarded(() => inspectFile(request, path), 5000);
          if (!rep) add(`저장된 파일 ${path}: 읽지 못함`);
          else {
            add(`저장된 파일 ${path} (크기 ${rep.size}, ${rep.pageCount}쪽, 문단 ${rep.paragraphs.length}개)`);
            rep.paragraphs.slice(0, 3).forEach((t, i) => add(`  파일 ${i}: ${clip(t)}`));
          }
        }
        if (!closed) {
          const f = await focusInfo();
          add(`초점: ${f ?? '읽지 못함'}`);
          const si = await screenInfo();
          if (!si) add('알림·탭 상태: 읽지 못함');
          else si.forEach((t) => add(t));
        }
        add(`실패한 요청 ${failed.length}건${failed.length ? ' (마지막 10개)' : ''}`);
        lastN(failed).forEach((t) => add(`  ${t}`));
        add(`4xx·5xx 응답 ${bad.length}건${bad.length ? ' (마지막 10개)' : ''}`);
        lastN(bad).forEach((t) => add(`  ${t}`));
        add(`콘솔 오류 ${consoleErrors.length}건${consoleErrors.length ? ' (마지막 10개)' : ''}`);
        lastN(consoleErrors).forEach((t) => add(`  ${t}`));
        add(`pageerror ${pageErrors.length}건${pageErrors.length ? ' (마지막 10개)' : ''}`);
        lastN(pageErrors).forEach((t) => add(`  ${t}`));
        add(`개발 서버 요청 ${cmds.length}건 중 마지막 ${Math.min(DIAG_CMDS, cmds.length)}개(쪽 그림은 문서·쪽 번호만)`);
        const now = Date.now();
        lastN(cmds, DIAG_CMDS).forEach((c) =>
          add(`  ${c.name} → ${c.status}${c.status === '응답 없음' ? ` (나간 지 ${now - c.t0}ms)` : ''}`),
        );
      } catch (e) {
        L.push(`${DIAG} 진단 모으기 중단: ${clip(String(e), 200)}`);
      }
      return L.slice(0, 40);
    },
  };
}

export const test = base.extend<{ theme: Theme; clean: void; guard: Guard; diag: void }>({
  theme: ['aurora', { option: true }],

  clean: [
    async ({ request }, use) => {
      // 이름 없는 문서(M3f)는 닫으면 고친 것이 이름 없는 폴더에 남아 다음 장면의 번호가 밀린다. 그래서 먼저 버리고 폴더를 비운다.
      // 개발 서버는 뜰 때 그 폴더를 되살리므로 지난 실행이 남긴 문서도 첫 장면 전에 여기서 치워진다.
      await cmd(request, 'dev_untitled_reset', {});
      const docs = await cmd<Summary[]>(request, 'doc_list');
      for (const d of docs) await cmd(request, 'doc_close', { docId: d.docId });
      await use();
    },
    { auto: true },
  ],

  // guard보다 먼저 만들어져 guard의 끝 확인(CSP·스크립트 오류) 뒤에 정리된다. 그래서 그 실패도 장면 실패로 본다.
  diag: [
    async ({ page, request }, use, testInfo) => {
      sceneWorkPaths = [];
      let d: Diag | null = null;
      try {
        d = startDiag(page, request);
      } catch {
        /* 진단을 못 켜도 장면은 그대로 돈다 */
      }
      await use();
      if (!d) return;
      try {
        const lines = await d.report(testInfo);
        if (lines.length === 0) return;
        const text = lines.join('\n');
        console.log(text);
        await testInfo.attach('실패-진단', { body: text, contentType: 'text/plain' }).catch(() => {});
      } catch {
        /* 진단이 장면의 원래 실패를 가리면 안 된다 */
      }
    },
    { auto: true },
  ],

  guard: [
    async ({ page, diag: _diag }, use) => {
      const csp: string[] = [];
      const pageErrors: string[] = [];
      const urls: string[] = [];
      page.on('console', (m) => {
        const t = m.text();
        if (/Content Security Policy|Refused to (load|connect|execute|apply)/i.test(t)) csp.push(`console: ${t}`);
      });
      page.on('pageerror', (e) => pageErrors.push(e.message));
      page.on('request', (r) => {
        const u = r.url();
        if (!u.startsWith('data:') && !u.startsWith('blob:')) urls.push(u);
      });
      await page.addInitScript(() => {
        const w = window as unknown as { __csp: string[] };
        w.__csp = [];
        document.addEventListener('securitypolicyviolation', (e) => {
          w.__csp.push(`${e.violatedDirective} ${e.blockedURI}`);
        });
      });
      const fromPage = async (): Promise<string[]> =>
        page.evaluate(() => (window as unknown as { __csp?: string[] }).__csp ?? []).catch(() => []);
      await use({
        drainCsp: async () => {
          const got = [...csp, ...(await fromPage())];
          csp.length = 0;
          await page.evaluate(() => ((window as unknown as { __csp: string[] }).__csp.length = 0)).catch(() => {});
          return got;
        },
        requests: () => urls,
      });
      expect([...csp, ...(await fromPage())], 'CSP 위반').toEqual([]);
      expect(pageErrors, '잡히지 않은 스크립트 오류').toEqual([]);
    },
    { auto: true },
  ],
});

export { expect };

/** 화면 주소 밖으로 나간 요청(화면 서버·개발 서버 둘만 허용). */
export function foreignRequests(urls: string[]): string[] {
  return urls.filter((u) => !u.startsWith(WEB_URL + '/') && !u.startsWith(DEV_URL + '/') && u !== WEB_URL && u !== 'about:blank');
}

/** `?open=`을 파일마다 하나씩 붙인 주소. */
export function docUrl(theme: Theme, files: string[], extra: Record<string, string> = {}): string {
  const q = new URLSearchParams({ theme, ...extra });
  for (const f of files) q.append('open', f);
  return `/?${q.toString()}`;
}

export async function openDocs(page: Page, theme: Theme, files: string[], extra: Record<string, string> = {}): Promise<void> {
  await page.goto(docUrl(theme, files, extra));
}

/** 무대 오른쪽 아래 큰 글자("3/12"). */
export const pageGlyph = (page: Page) => page.locator('.stage .glyph:not(.vertical)');
export const screenState = (page: Page) => page.locator('.screen');
export const tabs = (page: Page) => page.getByRole('tab');

// ---- M2 편집·저장 장면의 도우미 ----

export interface FileReport {
  size: number;
  sha256: string;
  pageCount: number;
  paragraphs: string[];
}

const workSeq = new Map<string, number>();

/**
 * 시험 문서 `src`의 사본을 `work/<장면>-<번호>.<확장자>`로 만들고 그 경로를 돌려준다(장면은 자기 사본만 연다).
 * 앞선 실행이 남긴 같은 이름 파일(읽기 전용일 수 있다)은 먼저 지운다.
 */
export async function workCopy(request: APIRequestContext, src: string, scene: string, top = 'work'): Promise<string> {
  const n = (workSeq.get(scene) ?? 0) + 1;
  workSeq.set(scene, n);
  const ext = src.slice(src.lastIndexOf('.'));
  const dst = `${top}/${scene}-${n}${ext}`;
  await cmd(request, 'dev_alter_file', { path: dst, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_copy_fixture', { src, dst });
  sceneWorkPaths.push(dst);
  return dst;
}

/** 파일을 다시 열어 본 결과(크기·해시·쪽 수·문단 글. 표 칸 문단도 든다). */
export const inspectFile = (request: APIRequestContext, path: string) => cmd<FileReport>(request, 'dev_inspect_file', { path });

/** 지금 문서 알약의 저장 상태 글. */
export const pillState = (page: Page) => page.locator('.pill.current .state');
/** 저장이 끝난 알약 글. 조용해진 뒤에는 글 바뀐 곳 수가 붙거나, 받은 원본과 같으면 `원본 그대로`가 된다. */
export const SAVED_PILL = /^(저장됨( · 글 바뀐 곳 \d+)?|원본 그대로)$/;
/**
 * `act`(글쇠·명령)의 고침이 핵심부에 닿아 알약이 `고치는 중`이 되는 것까지 본다. 그 글은 시험의 조용한 시간이 짧아 잠깐만 떠서,
 * 몇백 ms마다 묻는 `toHaveText`는 붐비는 기계에서 두 물음 사이에 지나친다. 그래서 `act` 앞에서부터 페이지 안에서 지켜본다.
 */
export async function untilPending(page: Page, act: () => Promise<void>): Promise<void> {
  const seen = page.evaluate(
    (ms) =>
      new Promise<boolean>((done) => {
        const look = () => document.querySelector('.pill.current .state')?.textContent?.trim() === '고치는 중';
        const watch = new MutationObserver(() => look() && end(true));
        const late = setTimeout(() => end(false), ms);
        function end(ok: boolean) {
          watch.disconnect();
          clearTimeout(late);
          done(ok);
        }
        watch.observe(document.body, { subtree: true, childList: true, characterData: true });
        if (look()) end(true);
      }),
    15_000,
  );
  seen.catch(() => {}); // `act`가 먼저 실패하면 그 까닭을 보인다
  await act();
  expect(await seen, '알약이 `고치는 중`이 되는 것을 보지 못했다').toBe(true);
}
/** 숨은 입력칸(글쇠·입력기가 들어가는 곳). */
export const editBox = (page: Page) => page.getByRole('textbox', { name: '문서 편집' });
/** 알림 줄(고침 거절·보기만 이유 등). */
export const notice = (page: Page) => page.locator('p.note');
/** 쪽 그림(svg)을 찾는 CSS 고르개. 다른 탭으로 옮긴 뒤 하던 일을 마치는 숨은 보기의 것은 뺀다. */
export const paperSel = (index = 0) => `.scroller:not(.hidden) .slot[data-page="${index}"] svg`;
/** 쪽 그림(svg). */
export const paperSvg = (page: Page, index = 0) => page.locator(paperSel(index)).first();

/*
 * 쪽 그림에서 읽는 도우미는 모두 "지금 붙어 있는" svg를 읽는다. 로케이터의 evaluate는 요소를 찾고 나서 따로 돌리므로, 그 사이에
 * 새 수정 번호의 쪽 그림이 와서 옛 svg가 떨어져 나가면 떨어진 요소(네모가 모두 0, 옛 글)를 읽는다(누를 점이 화면 (0,0)이 된 까닭).
 * 그래서 페이지 안에서 붙어 있는지 보고, 떨어졌으면 고르개로 지금 것을 다시 찾는다(한 번의 페이지 안 호출이라 그 사이에 바뀌지 않는다).
 * 페이지 안 함수는 CSP 때문에 문자열로 넘길 수 없어 도우미마다 같은 두 줄을 둔다.
 */

/** 쪽 그림의 글자를 차례로 이은 글(rhwp는 글자마다 text 요소 하나). */
export async function paperText(page: Page, index = 0): Promise<string> {
  return paperSvg(page, index).evaluate((el, sel) => {
    const svg = el.isConnected ? el : document.querySelector(sel);
    if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
    return [...svg.querySelectorAll('text')].map((t) => t.textContent ?? '').join('');
  }, paperSel(index));
}

/** 쪽 그림의 표 칸 수(rhwp는 칸마다 `cell-clip` 자르기 경로를 둔다). */
export async function paperCells(page: Page, index = 0): Promise<number> {
  return paperSvg(page, index).evaluate((el, sel) => {
    const svg = el.isConnected ? el : document.querySelector(sel);
    if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
    return svg.querySelectorAll('clipPath[id*="cell-clip"]').length;
  }, paperSel(index));
}

/** 쪽 그림 마크업(소문자)에 `needle`이 있는가(칸 배경색 따위). */
export async function paperHas(page: Page, needle: string, index = 0): Promise<boolean> {
  return paperSvg(page, index).evaluate(
    (el, a) => {
      const svg = el.isConnected ? el : document.querySelector(a.sel);
      if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
      return svg.outerHTML.toLowerCase().includes(a.needle.toLowerCase());
    },
    { sel: paperSel(index), needle },
  );
}

/** 시험 문서를 열고 고칠 수 있는 쪽 보기가 뜰 때까지 기다린다(첫 쪽 그림과 숨은 입력칸). */
export async function openForEdit(page: Page, theme: Theme, file: string): Promise<void> {
  await openDocs(page, theme, [file], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await expect(editBox(page)).toBeAttached();
  // 종이의 글꼴은 문서 보기가 뜰 때 읽힌다. 붐비는 기계에서 글자가 먼저 그려지면 글꼴이 바뀌며 글자 상자가 1px 움직인다.
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
}

/** 쪽 그림에서 `ch` 글자(`nth`번째, 0부터)가 화면에 놓인 네모. */
export async function glyphBox(
  page: Page,
  ch: string,
  opts: { nth?: number; index?: number } = {},
): Promise<{ x: number; y: number; w: number; h: number }> {
  const { nth = 0, index = 0 } = opts;
  const box = await paperSvg(page, index).evaluate(
    (el, a) => {
      const svg = el.isConnected ? el : document.querySelector(a.sel);
      if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
      const hits = [...svg.querySelectorAll('text')].filter((t) => t.textContent === a.ch);
      const r = hits[a.nth]?.getBoundingClientRect();
      return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : null;
    },
    { ch, nth, sel: paperSel(index) },
  );
  if (!box) throw new Error(`쪽 그림에 '${ch}'(${nth})가 없다`);
  return box;
}

/** 창 크기를 바꾸고, 종이가 새 자리를 잡은 뒤(여러 화면에 걸쳐 같은 자리)의 글자 자리를 준다. 바꾸자마자 재면 옛 자리를 누르게 된다. */
export async function resizeThenGlyphBox(page: Page, size: { width: number; height: number }, ch: string): ReturnType<typeof glyphBox> {
  await page.setViewportSize(size);
  let box = await glyphBox(page, ch);
  let same = 0;
  await expect
    .poll(async () => {
      const width = await page.evaluate(() => new Promise<number>((done) => requestAnimationFrame(() => setTimeout(() => done(innerWidth), 30))));
      const now = await glyphBox(page, ch);
      same = width === size.width && now.x === box.x && now.y === box.y ? same + 1 : 0;
      box = now;
      return same;
    }, { message: '창 크기를 바꾼 뒤 멈춘 글자 자리', intervals: [0] })
    .toBeGreaterThanOrEqual(4);
  return box;
}

/** 쪽 그림에서 `ch` 글자가 몇 번 나오는가(지금 붙어 있는 svg를 다시 찾아 읽는다). */
export async function glyphCount(page: Page, ch: string, index = 0): Promise<number> {
  return paperSvg(page, index).evaluate(
    (el, a) => {
      const svg = el.isConnected ? el : document.querySelector(a.sel);
      if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
      return [...svg.querySelectorAll('text')].filter((t) => t.textContent === a.ch).length;
    },
    { ch, sel: paperSel(index) },
  );
}

/**
 * 쪽 그림에서 `ch` 글자(`nth`번째, 0부터)의 오른쪽 끝(`side: 'after'`)이나 왼쪽 끝(`'before'`)을 누른다.
 * `extend`면 Shift를 누른 채로.
 */
export async function clickGlyph(
  page: Page,
  ch: string,
  opts: { nth?: number; side?: 'before' | 'after'; index?: number; shift?: boolean } = {},
): Promise<void> {
  const { nth = 0, side = 'after', index = 0, shift = false } = opts;
  const box = await glyphBox(page, ch, { nth, index });
  const x = side === 'after' ? box.x + box.w - 1 : box.x + 1;
  const y = box.y + box.h / 2;
  if (shift) await page.keyboard.down('Shift');
  await page.mouse.click(x, y);
  if (shift) await page.keyboard.up('Shift');
}

/** `needle` 글자(`nth`번째)가 놓인 줄의 글(각주 번호까지)을 왼쪽부터 읽는다. 느린 기계에서 덧그림으로 보이는 조합 글도 그 자리에 넣는다. */
export async function lineOf(page: Page, needle: string, nth = 0): Promise<string> {
  return paperSvg(page).evaluate(
    (el, a) => {
      const svg = el.isConnected ? el : document.querySelector(a.sel);
      if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
      const read = (t: Element) => ({ t: t.textContent ?? '', r: t.getBoundingClientRect() });
      const over = [...document.querySelectorAll('.overlay .preview')].map(read);
      // 미리 보이는 글 밑에 깔린 글자는 눈에 보이지 않는다(응답이 느리면 조합의 앞 글자가 종이에 남은 채 덮인다).
      const under = (r: DOMRect) => {
        const [x, y] = [r.left + r.width / 2, r.top + r.height / 2];
        return over.some((o) => o.r.left < x && x < o.r.right && o.r.top < y && y < o.r.bottom);
      };
      const all = [...[...svg.querySelectorAll('text')].map(read).filter((o) => !under(o.r)), ...over];
      const at = all.filter((o) => o.t === a.needle)[a.nth]?.r;
      if (!at) return '';
      return all.filter((o) => o.r.top < at.bottom && o.r.bottom > at.top).sort((x, y) => x.r.left - y.r.left).map((o) => o.t).join('').replace(/\s/g, '');
    },
    { needle, nth, sel: paperSel(0) },
  );
}

/** 편집 요청이 모두 끝나고 쪽 그림이 따라올 때까지(미리 보이는 글이 비고 문서 상태가 바뀌지 않는 때). */
export async function settled(page: Page): Promise<void> {
  await expect(page.locator('.overlay .preview')).toHaveCount(0);
}

/** 크로미움 CDP로 글쇠 하나를 보낸다(한글 입력 상태처럼 `key`가 자모로 오는 단축키 등). modifiers: Alt 1, Ctrl 2, Meta 4, Shift 8. */
export async function cdpKey(
  page: Page,
  e: { key: string; code: string; modifiers?: number; keyCode?: number },
): Promise<void> {
  const s = await page.context().newCDPSession(page);
  const base = { key: e.key, code: e.code, modifiers: e.modifiers ?? 0, windowsVirtualKeyCode: e.keyCode ?? 229 };
  await s.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...base });
  await s.send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
  await s.detach();
}

/**
 * 화면이 핵심부에 보내는 고침 요청(doc_edit·doc_compose)을 `ms`만큼 늦춘다(느린 문서처럼). 편집 대기 줄에 글이 남아 있는
 * 동안 탭을 바꾸거나 닫는 장면이 개발 서버가 빨라서 우연히 통과하지 않게 한다.
 */
export async function slowEdits(page: Page, ms: number): Promise<void> {
  await page.route(/\/cmd\/doc_(edit|compose)$/, async (route) => {
    await new Promise((r) => setTimeout(r, ms));
    await route.continue().catch(() => {});
  });
}

// ---- M3d 글자·문단 모양 장면의 도우미 ----

/** 글 자리(구역 0). `cell`이 있으면 표 칸 안 문단이다(`{control, cell, para}`를 바깥에서 안으로). */
export interface FmtPos {
  para: number;
  offset: number;
  cell?: { control: number; cell: number; para: number }[];
}

const fmtPos = (p: FmtPos) => ({ section: 0, para: p.para, offset: p.offset, cell: p.cell ?? [] });

let checkSeq = 0;

/**
 * 저장된 파일의 모양 값. 파일을 `work/`의 다른 이름으로 복사해 새로 열고(화면이 연 문서와 따로 연다) `doc_format`으로 묻고 닫는다.
 * 그래서 값은 늘 디스크에 쓰인 파일에서 읽은 것이다.
 */
export async function savedFormat(request: APIRequestContext, path: string, start: FmtPos, end: FmtPos): Promise<FormatState> {
  const ext = path.slice(path.lastIndexOf('.'));
  const copy = `work/check-${++checkSeq}${ext}`;
  await cmd(request, 'dev_alter_file', { path: copy, op: 'remove' }).catch(() => {});
  await cmd(request, 'dev_copy_fixture', { src: path, dst: copy });
  const doc = await cmd<Summary>(request, 'doc_open_path', { path: copy });
  try {
    // 열기는 뒤에서 돈다. 다 열릴 때까지 기다린다.
    await expect
      .poll(async () => (await cmd<{ status: { state: string } }>(request, 'doc_status', { docId: doc.docId })).status.state, { message: '저장된 파일 열기' })
      .toBe('ready');
    return await cmd<FormatState>(request, 'doc_format', { docId: doc.docId, start: fmtPos(start), end: fmtPos(end) });
  } finally {
    await cmd(request, 'doc_close', { docId: doc.docId }).catch(() => {});
  }
}

/** 화면이 연 문서(탭 하나)의 문서 번호. */
export async function openDocId(request: APIRequestContext): Promise<string> {
  const docs = await cmd<Summary[]>(request, 'doc_list');
  if (docs.length !== 1) throw new Error(`열린 문서가 ${docs.length}개`);
  return docs[0].docId;
}

// ---- M3c 그림 장면의 도우미 ----
// 그림 바이트(PNG·WebP 머리)는 저장소에 두지 않고 장면이 실행 때 만든다.

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

/** `w`×`h` 색 있는 PNG(8비트 RGB). */
export function pngBytes(w: number, h: number): Buffer {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // 깊이
  ihdr[9] = 2; // RGB
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    const row = y * (w * 3 + 1);
    for (let x = 0; x < w; x++) {
      raw[row + 1 + x * 3] = (x * 255) / Math.max(1, w - 1);
      raw[row + 2 + x * 3] = (y * 255) / Math.max(1, h - 1);
      raw[row + 3 + x * 3] = 128;
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', deflateSync(raw)),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

/** WebP 머리만 있는 바이트(핵심부가 내용으로 가려 거절하는지 보는 용도). */
export function webpBytes(): Buffer {
  const b = Buffer.alloc(40);
  b.write('RIFF', 0, 'ascii');
  b.writeUInt32LE(32, 4);
  b.write('WEBPVP8 ', 8, 'ascii');
  return b;
}

export interface PicFile {
  name: string;
  mimeType: string;
  buffer: Buffer;
}

/** 이 파일들을 담은 DataTransfer(브라우저 안 핸들). 끌어 놓기·붙여 넣기 사건에 실린다. */
async function transferOf(page: Page, files: PicFile[]) {
  return page.evaluateHandle((fs) => {
    const dt = new DataTransfer();
    for (const f of fs) dt.items.add(new File([new Uint8Array(f.bytes)], f.name, { type: f.mimeType }));
    return dt;
  }, files.map((f) => ({ name: f.name, mimeType: f.mimeType, bytes: [...f.buffer] })));
}

/** 종이 위 화면 점(`x`,`y`)에 그림 파일을 끌어다 놓는다(브라우저 길: dragover 뒤 drop). */
export async function dropFiles(page: Page, files: PicFile[], at: { x: number; y: number }): Promise<void> {
  const dataTransfer = await transferOf(page, files);
  const scroller = page.getByRole('document', { name: '문서 쪽 보기' });
  await scroller.dispatchEvent('dragover', { dataTransfer, clientX: at.x, clientY: at.y });
  await scroller.dispatchEvent('drop', { dataTransfer, clientX: at.x, clientY: at.y });
}

/** 글 없이 그림 파일만 든 붙여 넣기 사건(ClipboardEvent)을 숨은 입력칸에 보낸다. */
export async function pasteFiles(page: Page, files: PicFile[]): Promise<void> {
  const clipboardData = await transferOf(page, files);
  await editBox(page).evaluate((el, dt) => {
    el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt as DataTransfer, bubbles: true, cancelable: true }));
  }, clipboardData);
}

export interface PicRef {
  section: number;
  para: number;
  cell: { control: number; cell: number; para: number }[];
  control: number;
}
export interface PicEntry {
  at: PicRef;
  anchor: { section: number; para: number; offset: number; cell: PicRef['cell'] };
  page: number;
  x: number;
  y: number;
  width: number;
  height: number;
  placement: 'inline' | 'wrap' | 'front';
  z: number;
  natural: [number, number] | null;
  locked: boolean;
  /** 글상자면 참. */
  box?: true;
  /** 잘리고 돌아간 모양(글상자에는 없다). */
  shape?: { crop: { left: number; top: number; right: number; bottom: number } | null; angle: number };
}

/** 열린 문서 이름으로 문서 번호를 찾는다(여러 번 열렸으면 마지막 것). */
export async function docIdByName(request: APIRequestContext, name: string): Promise<string> {
  const docs = await cmd<Summary[]>(request, 'doc_list');
  const d = [...docs].reverse().find((x) => x.name === name);
  if (!d) throw new Error(`열린 문서에 ${name}이 없다`);
  return d.docId;
}

/** 문서의 모든 쪽 그림 목록(핵심부가 아는 그대로, 쪽 번호 오름차순·쪽 안 목록 차례). */
export async function docPictures(request: APIRequestContext, docId: string): Promise<PicEntry[]> {
  const info = await cmd<{ pageCount: number }>(request, 'doc_pages', { docId });
  const pages = Array.from({ length: info.pageCount }, (_, i) => i);
  const out: PicEntry[] = [];
  for (let i = 0; i < pages.length; i += 8) {
    const r = await cmd<{ pages: { page: number; pictures: Omit<PicEntry, 'page'>[] }[] }>(request, 'doc_pictures', {
      docId,
      pages: pages.slice(i, i + 8),
    });
    for (const pg of r.pages) for (const p of pg.pictures) out.push({ ...p, page: pg.page });
  }
  return out;
}

/** 문서의 쪽 수(핵심부). */
export async function docPageCount(request: APIRequestContext, docId: string): Promise<number> {
  return (await cmd<{ pageCount: number }>(request, 'doc_pages', { docId })).pageCount;
}

/**
 * 저장된 파일을 닫았다 다시 열어 그림 목록을 읽는다(화면이 열어 둔 같은 이름 문서는 먼저 닫는다).
 * 호출 전에 알약이 '저장됨'인 것을 본 상태여야 한다.
 */
export async function reopenPictures(request: APIRequestContext, path: string): Promise<{ pictures: PicEntry[]; pageCount: number }> {
  const name = path.slice(path.lastIndexOf('/') + 1);
  for (const d of await cmd<Summary[]>(request, 'doc_list')) if (d.name === name) await cmd(request, 'doc_close', { docId: d.docId });
  const s = await cmd<Summary & { status: { state: string } }>(request, 'doc_open_path', { path });
  await expect
    .poll(async () => (await cmd<(Summary & { status: { state: string } })[]>(request, 'doc_list')).find((d) => d.docId === s.docId)?.status.state, {
      message: '다시 연 문서가 준비되기',
    })
    .toBe('ready');
  return { pictures: await docPictures(request, s.docId), pageCount: await docPageCount(request, s.docId) };
}

/** 쪽 `index`의 쪽 px 점을 화면 점으로(쪽 그림 네모의 배율로). */
export async function pagePoint(page: Page, px: { x: number; y: number }, index = 0): Promise<{ x: number; y: number }> {
  const r = await paperSvg(page, index).evaluate((el, sel) => {
    const svg = el.isConnected ? el : document.querySelector(sel);
    if (!svg?.isConnected) throw new Error('쪽 그림이 붙어 있지 않다');
    const b = svg.getBoundingClientRect();
    const vb = (svg as SVGSVGElement).viewBox?.baseVal;
    return { left: b.left, top: b.top, width: b.width, vw: vb && vb.width > 0 ? vb.width : 793.7 };
  }, paperSel(index));
  const s = r.width / r.vw;
  return { x: r.left + px.x * s, y: r.top + px.y * s };
}

/** 쪽 px 네모의 가운데 화면 점. */
export async function picCenter(page: Page, p: Pick<PicEntry, 'x' | 'y' | 'width' | 'height' | 'page'>): Promise<{ x: number; y: number }> {
  return pagePoint(page, { x: p.x + p.width / 2, y: p.y + p.height / 2 }, p.page);
}

// ---- M3f 새 문서 장면의 도우미 ----

export interface UntitledFile {
  /** 파일 이름만(`{만든ms}-{번호}.hwpx|hwp`). 경로는 주지 않는다. */
  fileName: string;
  file: FileReport;
}

/** 빈 새 문서를 화면 밖에서 만든다(`doc_new`). 화면은 새로 고침해야 탭으로 본다. */
export const newDocCmd = (request: APIRequestContext, format: 'hwpx' | 'hwp' = 'hwpx') =>
  cmd<Summary & { newDoc: { untitled: boolean; blank: boolean } | null }>(request, 'doc_new', { format });

/** 이름 없는 폴더의 파일(만든 시각·번호 차례)과 다시 연 내용. */
export const untitledFiles = (request: APIRequestContext) => cmd<UntitledFile[]>(request, 'dev_untitled_files', {});

/** 앱을 껐다 켬을 흉내 낸다(`dev_restart`): 모든 문서를 닫고 고친 이름 없는 문서만 되살린다. 화면은 새로 고침해야 따른다. */
export const restart = (request: APIRequestContext) => cmd<Summary[]>(request, 'dev_restart', {});

// ---- M3e 표 장면의 도우미 ----

export interface TableCellEntry {
  row: number;
  col: number;
  rowSpan: number;
  colSpan: number;
  x: number;
  y: number;
  w: number;
  h: number;
  minW: number;
}
export interface TableEntry {
  at: PicRef;
  page: number;
  x: number;
  y: number;
  w: number;
  h: number;
  rows: number;
  cols: number;
  depth: number;
  placeW: number;
  locked: boolean;
  cells: TableCellEntry[];
}

/** 문서의 모든 쪽 표 목록(핵심부 `doc_tables` 그대로, 쪽 번호 오름차순·쪽 안 목록 차례)과 수정 번호. */
export async function docTablesAll(request: APIRequestContext, docId: string): Promise<{ revision: number; tables: TableEntry[] }> {
  const info = await cmd<{ pageCount: number }>(request, 'doc_pages', { docId });
  const pages = Array.from({ length: info.pageCount }, (_, i) => i);
  const out: TableEntry[] = [];
  let revision = 0;
  for (let i = 0; i < pages.length; i += 8) {
    const r = await cmd<{ revision: number; pages: { page: number; tables: Omit<TableEntry, 'page'>[] }[] }>(request, 'doc_tables', {
      docId,
      pages: pages.slice(i, i + 8),
    });
    revision = r.revision;
    for (const pg of r.pages) for (const t of pg.tables) out.push({ ...t, page: pg.page });
  }
  return { revision, tables: out };
}

/**
 * 저장된 파일을 닫았다 다시 열어 표 목록을 읽는다(화면이 열어 둔 같은 이름 문서는 먼저 닫는다).
 * 호출 전에 알약이 '저장됨'인 것을 본 상태여야 한다.
 */
export async function reopenTables(request: APIRequestContext, path: string): Promise<TableEntry[]> {
  const name = path.slice(path.lastIndexOf('/') + 1);
  for (const d of await cmd<Summary[]>(request, 'doc_list')) if (d.name === name) await cmd(request, 'doc_close', { docId: d.docId });
  const s = await cmd<Summary & { status: { state: string } }>(request, 'doc_open_path', { path });
  await expect
    .poll(async () => (await cmd<(Summary & { status: { state: string } })[]>(request, 'doc_list')).find((d) => d.docId === s.docId)?.status.state, {
      message: '다시 연 문서가 준비되기',
    })
    .toBe('ready');
  return (await docTablesAll(request, s.docId)).tables;
}
