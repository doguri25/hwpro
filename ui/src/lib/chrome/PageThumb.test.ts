import { afterEach, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { firstPage } from './firstPage';
import PageThumb from './PageThumb.svelte';

afterEach(() => (document.body.innerHTML = ''));

const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><defs><clipPath id="c"><rect width="1" height="1"/></clipPath></defs><text clip-path="url(#c)">가</text><script>1</script></svg>';

async function draw(load: () => Promise<SVGSVGElement | null>) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(PageThumb, { target, props: { load } });
  flushSync();
  await new Promise((r) => setTimeout(r, 0));
  flushSync();
  return { target, done: () => void unmount(comp) };
}

test('첫 쪽(0번)을 정화해 붙이고 id에 접두를 단다', async () => {
  const pageSvg = vi.fn(async () => ({ docId: 'd1', page: 0, rev: 0, svg }));
  const t = await draw(() => firstPage({ pageSvg }, 'd1'));
  expect(pageSvg).toHaveBeenCalledWith('d1', 0);
  expect(t.target.querySelector('svg text')?.getAttribute('clip-path')).toBe('url(#thumb-d1-c)');
  expect(t.target.querySelector('script')).toBeNull();
  t.done();
});

test('그리지 못하면 그림 칸이 없다', async () => {
  const t = await draw(() => Promise.reject(new Error('x')));
  expect(t.target.querySelector('[data-testid="page-thumb"]')).toBeNull();
  t.done();
});
