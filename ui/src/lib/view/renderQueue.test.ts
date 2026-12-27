import { describe, expect, it } from 'vitest';
import { BackendError } from '../backend';
import type { PageSvg } from '../protocol';
import { KEEP_SVG_PAGES, MAX_IN_FLIGHT, RenderQueue, wantOrder } from './renderQueue';
import { layoutPages, visibleRange } from './layout';

const svgFor = (page: number) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><defs><clipPath id="c"><rect width="5" height="5"/></clipPath></defs><g clip-path="url(#c)"><text x="1" y="5">${page}</text></g></svg>`;

function harness() {
  const requested: number[] = [];
  const waiting = new Map<number, { ok: (s: PageSvg) => void; fail: (e: unknown) => void }>();
  const ready: number[] = [];
  const errors: Array<[number, BackendError]> = [];
  const q = new RenderQueue(
    (page) => {
      requested.push(page);
      return new Promise<PageSvg>((ok, fail) => waiting.set(page, { ok, fail }));
    },
    (page) => ready.push(page),
    (page, e) => errors.push([page, e]),
  );
  const finish = async (page: number, svg = svgFor(page)) => {
    waiting.get(page)!.ok({ docId: 'd1', page, rev: 0, svg });
    waiting.delete(page);
    await flush();
  };
  const flush = async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  };
  return { q, requested, waiting, ready, errors, finish, flush };
}

describe('RenderQueue', () => {
  it('limits_in_flight_and_keeps_priority_order', async () => {
    const h = harness();
    expect(MAX_IN_FLIGHT).toBe(2);
    h.q.want([5, 6, 4]);
    expect(h.requested).toEqual([5, 6]);
    await h.finish(5);
    expect(h.requested).toEqual([5, 6, 4]);
    expect(h.ready).toEqual([5]);
  });

  it('drops_waiting_requests_that_are_no_longer_wanted', async () => {
    const h = harness();
    h.q.want([5, 6, 4]);
    h.q.want([50]); // 4는 아직 보내지 않았다
    await h.finish(5);
    // 5가 끝나 자리가 났다: 이제 50이 나간다. 4는 영영 나가지 않는다.
    expect(h.requested).toEqual([5, 6, 50]);
    await h.finish(6);
    await h.finish(50);
    expect(h.requested).not.toContain(4);
  });

  it('caches_a_finished_in_flight_page_that_is_no_longer_wanted_without_notifying', async () => {
    const h = harness();
    h.q.want([1, 2]);
    h.q.want([9]);
    await h.finish(1);
    expect(h.q.get(1)).toBeDefined();
    expect(h.ready).not.toContain(1);
  });

  it('does_not_request_cached_pages_again', async () => {
    const h = harness();
    h.q.want([1]);
    await h.finish(1);
    h.q.want([1, 2]);
    expect(h.requested).toEqual([1, 2]);
  });

  it('evicts_least_recently_used_beyond_keep_limit', async () => {
    const h = harness();
    expect(KEEP_SVG_PAGES).toBe(12);
    for (let p = 0; p < 12; p++) {
      h.q.want([p]);
      await h.finish(p);
    }
    for (let p = 0; p < 12; p++) expect(h.q.get(p)).toBeDefined();
    // 0을 방금 쓴 것으로 만들면 1이 가장 오래된 쪽이 된다.
    h.q.get(0);
    h.q.want([12]);
    await h.finish(12);
    expect(h.q.get(1)).toBeUndefined();
    expect(h.q.get(0)).toBeDefined();
    expect(h.q.get(12)).toBeDefined();
  });

  it('never_evicts_a_page_that_is_still_wanted', async () => {
    const h = harness();
    for (let p = 0; p < 12; p++) {
      h.q.want([p]);
      await h.finish(p);
    }
    h.q.want([0, 12]); // 0은 가장 오래됐지만 아직 원하는 쪽
    await h.finish(12);
    expect(h.q.get(0)).toBeDefined();
    expect(h.q.get(1)).toBeUndefined();
  });

  it('truncates_wanted_to_keep_limit', () => {
    const h = harness();
    h.q.want(Array.from({ length: 40 }, (_, i) => i));
    expect(h.requested).toEqual([0, 1]);
  });

  it('reports_errors_once_per_page', async () => {
    const h = harness();
    h.q.want([3]);
    h.waiting.get(3)!.fail(new BackendError({ code: 'RENDER_FAILED', message: '이 쪽을 그리지 못했습니다.' }));
    await h.flush();
    h.q.want([3]);
    h.q.want([3, 4]);
    expect(h.errors).toHaveLength(1);
    expect(h.errors[0][0]).toBe(3);
    expect(h.errors[0][1].code).toBe('RENDER_FAILED');
    expect(h.requested).toEqual([3, 4]);
  });

  it('turns_unsafe_or_broken_svg_into_RENDER_FAILED', async () => {
    const h = harness();
    h.q.want([1]);
    await h.finish(1, '<not svg');
    expect(h.errors).toHaveLength(1);
    expect(h.errors[0][1].code).toBe('RENDER_FAILED');
    expect(h.q.get(1)).toBeUndefined();
  });

  it('turns_non_backend_errors_into_ENGINE_GONE', async () => {
    const h = harness();
    h.q.want([1]);
    h.waiting.get(1)!.fail(new TypeError('boom'));
    await h.flush();
    expect(h.errors[0][1].code).toBe('ENGINE_GONE');
  });

  it('prefixes_ids_so_two_pages_never_share_an_id', async () => {
    const h = harness();
    h.q.want([0, 1]);
    await h.finish(0);
    await h.finish(1);
    const a = h.q.get(0)!;
    const b = h.q.get(1)!;
    const idA = a.querySelector('clipPath')!.id;
    const idB = b.querySelector('clipPath')!.id;
    expect(idA).not.toBe(idB);
    expect(a.querySelector('g')!.getAttribute('clip-path')).toBe(`url(#${idA})`);
    expect(b.querySelector('g')!.getAttribute('clip-path')).toBe(`url(#${idB})`);
  });

  it('ignores_results_after_dispose', async () => {
    const h = harness();
    h.q.want([1, 2]);
    h.q.dispose();
    await h.finish(1);
    expect(h.ready).toEqual([]);
    expect(h.q.get(1)).toBeUndefined();
    h.q.want([3]);
    expect(h.requested).toEqual([1, 2]);
  });
});

describe('RenderQueue 수정 번호', () => {
  function revHarness() {
    const requested: number[] = [];
    const waiting = new Map<number, (s: PageSvg) => void>();
    const failing = new Map<number, (e: unknown) => void>();
    const ready: Array<[number, number]> = [];
    const drawn: Array<[number, number]> = [];
    const errors: number[] = [];
    const q = new RenderQueue(
      (page) => {
        requested.push(page);
        return new Promise<PageSvg>((ok, no) => {
          waiting.set(page, ok);
          failing.set(page, no);
        });
      },
      (page, _node, rev) => ready.push([page, rev]),
      (page) => errors.push(page),
      (page, rev) => drawn.push([page, rev]),
    );
    const refuse = async (page: number) => {
      failing.get(page)!(new BackendError({ code: 'PAGE_OUT_OF_RANGE', message: '없는 쪽' }));
      for (let i = 0; i < 5; i++) await Promise.resolve();
    };
    const finish = async (page: number, rev: number) => {
      const ok = waiting.get(page)!;
      waiting.delete(page);
      ok({ docId: 'd1', page, rev, svg: svgFor(page * 100 + rev) });
      for (let i = 0; i < 5; i++) await Promise.resolve();
    };
    return { q, requested, waiting, ready, drawn, errors, finish, refuse };
  }

  it('drops svg older than drawn revision', async () => {
    const h = revHarness();
    h.q.want([0]);
    await h.finish(0, 5);
    const drawn = h.q.get(0);
    expect(h.q.accept(0, 4)).toBe(false);
    expect(h.q.accept(0, 5)).toBe(true);
    h.q.invalidateAll(6);
    expect(h.requested).toEqual([0, 0]);
    await h.finish(0, 4); // 늦게 온 낡은 응답
    expect(h.ready).toEqual([[0, 5]]);
    expect(h.q.get(0)).toBe(drawn);
  });

  it('invalidateAll keeps old svg until new arrives', async () => {
    const h = revHarness();
    h.q.want([0, 1]);
    await h.finish(0, 0);
    await h.finish(1, 0);
    const old = h.q.get(0);
    h.q.invalidateAll(1);
    expect(h.q.get(0)).toBe(old);
    await h.finish(0, 1);
    const fresh = h.q.get(0);
    expect(fresh).toBeDefined();
    expect(fresh).not.toBe(old);
    expect(h.q.drawnRev(0)).toBe(1);
    expect(h.ready).toContainEqual([0, 1]);
  });

  it('visible pages requested first after invalidate', async () => {
    const h = revHarness();
    h.q.want([3, 4, 5, 6]);
    await h.finish(3, 0);
    await h.finish(4, 0);
    await h.finish(5, 0);
    await h.finish(6, 0);
    h.requested.length = 0;
    h.q.want([5, 6, 4, 3]); // 이제 5·6이 보인다
    h.q.invalidateAll(1);
    expect(h.requested).toEqual([5, 6]);
    await h.finish(5, 1);
    expect(h.requested).toEqual([5, 6, 4]);
  });

  it('a page answered at an older revision is asked again', async () => {
    const h = revHarness();
    h.q.want([0]);
    h.q.invalidateAll(2); // 날고 있는 요청은 수정 번호 1로 답한다
    await h.finish(0, 1);
    expect(h.ready).toEqual([[0, 1]]);
    expect(h.requested).toEqual([0, 0]);
    await h.finish(0, 2);
    expect(h.ready).toEqual([[0, 1], [0, 2]]);
    expect(h.waiting.size).toBe(0);
  });

  it('a page that went away is asked again once the document changes', async () => {
    const h = revHarness();
    h.q.want([0, 1]);
    await h.finish(0, 1);
    await h.finish(1, 1);
    h.q.invalidateAll(2); // 되돌려 둘째 쪽이 없어졌다. 쪽 목록은 아직이라 그 쪽도 묻는다.
    await h.finish(0, 2);
    await h.refuse(1);
    expect(h.errors).toEqual([1]);
    h.q.want([0]);
    h.q.invalidateAll(3); // 다시 생겼다
    await h.finish(0, 3);
    h.q.want([0, 1]);
    await h.finish(1, 3);
    expect([h.q.drawnRev(1), h.ready.at(-1)]).toEqual([3, [1, 3]]);
  });

  it('a refusal that arrives after another change is not reported, the page is asked again', async () => {
    const h = revHarness();
    h.q.want([1]);
    h.q.invalidateAll(2); // 물은 뒤에 또 바뀌었다
    await h.refuse(1);
    expect([h.errors, h.requested]).toEqual([[], [1, 1]]);
    await h.refuse(1);
    expect([h.errors, h.requested]).toEqual([[1], [1, 1]]);
  });

  it('tells the drawn revision even when the page is no longer wanted', async () => {
    const h = revHarness();
    h.q.want([0]);
    h.q.want([5]);
    await h.finish(0, 7);
    expect([h.ready, h.drawn]).toEqual([[], [[0, 7]]]);
  });
});

describe('wantOrder', () => {
  const pages = Array.from({ length: 50 }, (_, i) => ({ index: i, width: 793.7, height: 1122.5, pageNumber: i + 1 }));
  const { slots } = layoutPages(pages, 1, 1440);

  it('puts_visible_pages_first_nearest_to_the_middle_line_first', () => {
    const top = slots[20].top - 50; // 19쪽 끝자락과 20쪽이 화면에 걸린다(21쪽은 아직 아래)
    const r = visibleRange(slots, top, 900, 1)!;
    const order = wantOrder(slots, r.first, r.last, top, 900);
    expect(order[0]).toBe(20);
    expect(order.slice(0, 2)).toEqual([20, 19]);
    // 보이는 쪽 뒤에 여유분이 가까운 순으로
    const rest = order.slice(2);
    expect(rest[0]).toBe(21);
    expect(new Set(order).size).toBe(order.length);
    expect(order.length).toBe(r.last - r.first + 1);
  });

  it('is_capped_at_keep_limit', () => {
    const small = layoutPages(pages, 0.25, 1440).slots; // 쪽이 작아 한 화면에 아주 많이 걸린다
    const r = visibleRange(small, 0, 900, 4)!;
    expect(wantOrder(small, r.first, r.last, 0, 900).length).toBeLessThanOrEqual(KEEP_SVG_PAGES);
  });
});

describe('작은 쪽이 한 화면에 12장보다 많이 보일 때', () => {
  // 쪽 크기 40x40(명함보다 작은 쪽) 50장: 확대 0.25에서도 한 화면(900)에 열두 장을 훌쩍 넘게 걸린다.
  const tiny = Array.from({ length: 50 }, (_, i) => ({ index: i, width: 40, height: 40, pageNumber: i + 1 }));
  const { slots } = layoutPages(tiny, 0.25, 1440);
  const r = visibleRange(slots, 0, 900, 1)!;
  const visible = slots.filter((x) => x.top < 900 && x.top + x.height > 0).map((x) => x.index);

  it('wantOrder_includes_every_visible_page', () => {
    expect(visible.length).toBeGreaterThan(KEEP_SVG_PAGES);
    const order = wantOrder(slots, r.first, r.last, 0, 900);
    for (const v of visible) expect(order).toContain(v);
    expect(order.slice(0, visible.length).sort((a, b) => a - b)).toEqual(visible);
  });

  it('queue_draws_and_keeps_every_wanted_visible_page', async () => {
    const h = harness();
    const order = wantOrder(slots, r.first, r.last, 0, 900);
    h.q.want(order);
    for (let i = 0; i < order.length; i++) {
      const p = [...h.waiting.keys()][0];
      await h.finish(p);
    }
    for (const v of visible) expect(h.q.get(v), `쪽 ${v}`).toBeDefined();
    expect(h.requested.sort((a, b) => a - b)).toEqual(expect.arrayContaining(visible));
  });
});
