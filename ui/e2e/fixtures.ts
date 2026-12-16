// 모든 장면이 쓰는 시험 틀.
// - 장면마다 처음에 개발 서버의 열린 문서를 모두 닫는다(서버 상태를 장면끼리 나눠 쓰므로).
// - CSP 위반(`securitypolicyviolation`과 콘솔의 CSP 오류)과 잡히지 않은 스크립트 오류를 모아 장면 끝에서 0건을 확인한다.
// - 화면 밖으로 나가는 요청을 모은다(화면 주소·개발 서버 주소 밖이면 안 된다).
import { expect, test as base, type APIRequestContext, type Page } from '@playwright/test';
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

export const test = base.extend<{ theme: Theme; clean: void; guard: Guard }>({
  theme: ['aurora', { option: true }],

  clean: [
    async ({ request }, use) => {
      const docs = await cmd<Summary[]>(request, 'doc_list');
      for (const d of docs) await cmd(request, 'doc_close', { docId: d.docId });
      await use();
    },
    { auto: true },
  ],

  guard: [
    async ({ page }, use) => {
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
  return dst;
}

/** 파일을 다시 열어 본 결과(크기·해시·쪽 수·문단 글. 표 칸 문단도 든다). */
export const inspectFile = (request: APIRequestContext, path: string) => cmd<FileReport>(request, 'dev_inspect_file', { path });

/** 지금 문서 알약의 저장 상태 글. */
export const pillState = (page: Page) => page.locator('.pill.current .state');
/** 숨은 입력칸(글쇠·입력기가 들어가는 곳). */
export const editBox = (page: Page) => page.getByRole('textbox', { name: '문서 편집' });
/** 알림 줄(고침 거절·보기만 이유 등). */
export const notice = (page: Page) => page.locator('p.note');
/** 쪽 그림(svg). */
export const paperSvg = (page: Page, index = 0) => page.locator(`.scroller .slot[data-page="${index}"] svg`).first();

/** 쪽 그림의 글자를 차례로 이은 글(rhwp는 글자마다 text 요소 하나). */
export async function paperText(page: Page, index = 0): Promise<string> {
  return paperSvg(page, index).evaluate((svg) => [...svg.querySelectorAll('text')].map((t) => t.textContent ?? '').join(''));
}

/** 쪽 그림의 표 칸 수(rhwp는 칸마다 `cell-clip` 자르기 경로를 둔다). */
export async function paperCells(page: Page, index = 0): Promise<number> {
  return paperSvg(page, index).evaluate((svg) => svg.querySelectorAll('clipPath[id*="cell-clip"]').length);
}

/** 시험 문서를 열고 고칠 수 있는 쪽 보기가 뜰 때까지 기다린다(첫 쪽 그림과 숨은 입력칸). */
export async function openForEdit(page: Page, theme: Theme, file: string): Promise<void> {
  await openDocs(page, theme, [file], { effects: 'plain' });
  await expect(screenState(page)).toHaveAttribute('data-state', 'ready');
  await expect(paperSvg(page).locator('text').first()).toBeAttached();
  await expect(editBox(page)).toBeAttached();
}

/** 쪽 그림에서 `ch` 글자(`nth`번째, 0부터)가 화면에 놓인 네모. */
export async function glyphBox(
  page: Page,
  ch: string,
  opts: { nth?: number; index?: number } = {},
): Promise<{ x: number; y: number; w: number; h: number }> {
  const { nth = 0, index = 0 } = opts;
  const box = await paperSvg(page, index).evaluate(
    (svg, a) => {
      const hits = [...svg.querySelectorAll('text')].filter((t) => t.textContent === a.ch);
      const r = hits[a.nth]?.getBoundingClientRect();
      return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : null;
    },
    { ch, nth },
  );
  if (!box) throw new Error(`쪽 그림에 '${ch}'(${nth})가 없다`);
  return box;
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
