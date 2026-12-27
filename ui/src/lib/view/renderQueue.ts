// 쪽 그림 요청 순서·동시 수·캐시. 화면에 보이는 쪽을 먼저, 문서당 동시에 기다리는 요청은 MAX_IN_FLIGHT개,
// 붙들고 있는 정화된 쪽 노드는 KEEP_SVG_PAGES개(가장 오래 안 쓴 것부터 버린다). 수백 쪽을 넘겨도 메모리가 쪽 수에 비례하지 않게.
import { BackendError } from '../backend';
import type { PageSvg } from '../protocol';
import { sanitizeSvg } from './sanitize';
import type { Slot } from './layout';
import { prefixSvgIds } from './svgIds';

export const MAX_IN_FLIGHT = 2; // 문서당 동시에 기다리는 page_svg
export const KEEP_SVG_PAGES = 12; // 화면부가 붙들고 있는 정화된 쪽 노드 수

const RENDER_FAILED_MESSAGE = '이 쪽을 그리지 못했습니다.';

function toBackendError(e: unknown): BackendError {
  if (e instanceof BackendError) return e;
  return new BackendError({ code: 'ENGINE_GONE', message: '문서 처리기가 멈췄습니다. 문서를 닫았다가 다시 열어 주세요.' });
}

export class RenderQueue {
  private cache = new Map<number, SVGSVGElement>(); // 삽입 순서 = 오래된 것이 앞
  private wanted: number[] = [];
  private wantedSet = new Set<number>();
  private keep = KEEP_SVG_PAGES; // 보관 한도: 원하는 쪽 수(보이는 쪽 포함)보다 작아지지 않는다
  private inFlight = new Set<number>();
  /** 이 수정 번호에서 그리지 못한 쪽. 문서가 바뀌면 다시 묻는다: 없어졌던 쪽이 다시 생기기도 한다. */
  private failed = new Set<number>();
  /** 쪽마다 지금 붙든(그린) 그림의 수정 번호. 보관에서 버려도 남겨 낡은 응답을 가린다. */
  private drawn = new Map<number, number>();
  /** 그림은 있지만 지금 수정 번호보다 낡은 쪽. 새 그림이 올 때까지 옛 그림을 그대로 쓴다. */
  private stale = new Set<number>();
  private targetRev = 0;
  private disposed = false;

  constructor(
    private fetchPage: (page: number) => Promise<PageSvg>,
    private onReady: (page: number, node: SVGSVGElement, rev: number) => void,
    private onError: (page: number, e: BackendError) => void,
    /** 그린 수정 번호. 이제 원하지 않는 쪽이어서 `onReady`를 부르지 않을 때도 알린다. */
    private onDrawn: (page: number, rev: number) => void = () => {},
  ) {}

  /** 우선순위 순(보이는 쪽 먼저). 목록에 없는 대기 요청은 버린다(이미 보낸 것은 끝나면 캐시만 한다). */
  want(pages: number[]): void {
    if (this.disposed) return;
    const list: number[] = [];
    const seen = new Set<number>();
    for (const p of pages) {
      if (seen.has(p)) continue;
      seen.add(p);
      list.push(p);
    }
    // 부르는 쪽(wantOrder)이 이미 보이는 쪽 + 여유분으로 줄여 준다. 한도는 원하는 수에 맞춰 늘어, 보이는 쪽을 서로 쫓아내지 않는다.
    this.keep = Math.max(KEEP_SVG_PAGES, list.length);
    this.wanted = list;
    this.wantedSet = seen.size === list.length ? seen : new Set(list);
    this.pump();
  }

  /** 정화된 노드. 쓴 것으로 친다. */
  get(page: number): SVGSVGElement | undefined {
    const n = this.cache.get(page);
    if (n) {
      this.cache.delete(page);
      this.cache.set(page, n);
    }
    return n;
  }

  /** 문서가 rev로 바뀌었다: 모든 쪽을 낡음으로 표시하되 그림은 두고, 원하는 쪽(보이는 쪽 먼저)부터 다시 요청한다. */
  invalidateAll(rev: number): void {
    if (this.disposed || rev <= this.targetRev) return;
    this.targetRev = rev;
    this.failed.clear();
    for (const p of this.cache.keys()) this.stale.add(p);
    this.pump();
  }

  /** 이 수정 번호의 그림을 받아도 되는가. 이미 그린 것보다 낡았으면 false(버림). */
  accept(page: number, rev: number): boolean {
    return rev >= (this.drawn.get(page) ?? -1);
  }

  /** 쪽 그림의 수정 번호. 그린 적이 없으면 undefined. */
  drawnRev(page: number): number | undefined {
    return this.drawn.get(page);
  }

  dispose(): void {
    this.disposed = true;
    this.wanted = [];
    this.wantedSet.clear();
    this.cache.clear();
  }

  private pump(): void {
    while (!this.disposed && this.inFlight.size < MAX_IN_FLIGHT) {
      const next = this.wanted.find(
        (p) => (!this.cache.has(p) || this.stale.has(p)) && !this.inFlight.has(p) && !this.failed.has(p),
      );
      if (next === undefined) return;
      this.start(next);
    }
  }

  private start(page: number): void {
    this.inFlight.add(page);
    const rev = this.targetRev;
    new Promise<PageSvg>((resolve) => resolve(this.fetchPage(page))).then(
      (res) => this.arrived(page, res),
      (e) => {
        if (rev === this.targetRev) return this.fail(page, toBackendError(e));
        // 묻는 사이 문서가 또 바뀌었다: 옛 문서의 거절이라 다시 묻는다.
        this.inFlight.delete(page);
        this.pump();
      },
    );
  }

  private arrived(page: number, res: PageSvg): void {
    if (this.disposed) return;
    if (!this.accept(page, res.rev)) {
      // 이미 더 새 그림이 있다: 낡은 응답은 버린다.
      this.inFlight.delete(page);
      this.pump();
      return;
    }
    const out = sanitizeSvg(res.svg);
    if (!out) {
      this.fail(page, new BackendError({ code: 'RENDER_FAILED', message: RENDER_FAILED_MESSAGE }));
      return;
    }
    this.inFlight.delete(page);
    prefixSvgIds(out.node, `${String(res.docId).replace(/[^A-Za-z0-9_-]/g, '_')}-p${page}-`);
    this.cache.delete(page);
    this.cache.set(page, out.node);
    this.drawn.set(page, res.rev);
    // 날던 사이에 문서가 또 바뀌었으면 이 그림을 쓰되 다시 요청한다.
    if (res.rev >= this.targetRev) this.stale.delete(page);
    else this.stale.add(page);
    this.evict();
    this.onDrawn(page, res.rev);
    if (this.wantedSet.has(page)) this.onReady(page, out.node, res.rev);
    this.pump();
  }

  private fail(page: number, e: BackendError): void {
    this.inFlight.delete(page);
    if (this.disposed) return;
    this.failed.add(page);
    this.onError(page, e);
    this.pump();
  }

  /** 한도를 넘으면 가장 오래 안 쓴 것부터. 아직 원하는 쪽은 맨 마지막에만 버린다. */
  private evict(): void {
    while (this.cache.size > this.keep) {
      let victim: number | undefined;
      for (const k of this.cache.keys()) {
        if (!this.wantedSet.has(k)) {
          victim = k;
          break;
        }
      }
      if (victim === undefined) victim = this.cache.keys().next().value as number;
      this.cache.delete(victim);
      this.stale.delete(victim);
    }
  }
}

/**
 * 그릴 쪽의 순서(slot.index). slots[first..last]에서 지금 화면에 걸린 쪽을 먼저, 그 안에서는 화면 가운데 선에 가까운 쪽부터,
 * 그다음 여유분을 가까운 순으로. 보이는 쪽은 몇 장이든 모두 넣고(작은 쪽이 한 화면에 열두 장을 넘게 걸려도 빈 종이로 남지 않게),
 * 전체는 max(KEEP_SVG_PAGES, 보이는 쪽 수)개까지만 돌려준다.
 */
export function wantOrder(slots: Slot[], first: number, last: number, scrollTop: number, viewportHeight: number): number[] {
  const mid = scrollTop + viewportHeight / 2;
  const bottom = scrollTop + viewportHeight;
  const rows: { index: number; visible: boolean; dist: number }[] = [];
  for (let i = first; i <= last && i < slots.length; i++) {
    const s = slots[i];
    const end = s.top + s.height;
    rows.push({
      index: s.index,
      visible: s.top < bottom && end > scrollTop,
      dist: mid < s.top ? s.top - mid : mid > end ? mid - end : 0,
    });
  }
  rows.sort((a, b) => Number(b.visible) - Number(a.visible) || a.dist - b.dist || a.index - b.index);
  const visibleCount = rows.reduce((n, r) => n + Number(r.visible), 0);
  return rows.slice(0, Math.max(KEEP_SVG_PAGES, visibleCount)).map((r) => r.index);
}
