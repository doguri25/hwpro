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
