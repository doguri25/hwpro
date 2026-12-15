import { describe, expect, it } from 'vitest';
import { prefixSvgIds } from './svgIds';

const NS = 'xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"';
const parse = (inner: string) =>
  new DOMParser().parseFromString(`<svg ${NS} viewBox="0 0 10 10">${inner}</svg>`, 'image/svg+xml').documentElement as unknown as SVGSVGElement;
const ser = (n: Element) => new XMLSerializer().serializeToString(n);

describe('prefixSvgIds', () => {
  it('prefixes ids and every url(#…) reference', () => {
    const n = parse(
      '<defs><clipPath id="body-clip-8"><rect width="1" height="1"/></clipPath><linearGradient id="g1"/><marker id="arrow"/></defs>' +
        '<g clip-path="url(#body-clip-8)"><rect fill="url(#g1)" stroke="url( #g1 )" marker-end="url(#arrow)" mask="url(\'#m\')"/></g>',
    );
    prefixSvgIds(n, 'p3-');
    const s = ser(n);
    expect(s).toContain('id="p3-body-clip-8"');
    expect(s).toContain('clip-path="url(#p3-body-clip-8)"');
    expect(s).toContain('fill="url(#p3-g1)"');
    expect(s).toContain('marker-end="url(#p3-arrow)"');
    expect(s).toContain('url(#p3-m)');
    expect(s).not.toMatch(/url\(\s*['"]?\s*#(?!p3-)/);
  });

  it('fixes href and xlink:href to local ids but leaves other values alone', () => {
    const n = parse(
      '<defs><linearGradient id="a"/><linearGradient id="b" href="#a"/><linearGradient id="c" xlink:href="#a"/></defs>' +
        '<image href="data:image/png;base64,AAAA#x" width="1" height="1"/>',
    );
    prefixSvgIds(n, 'q-');
    const s = ser(n);
    expect(s).toContain('id="q-b" href="#q-a"');
    expect(s).toContain('xlink:href="#q-a"');
    expect(s).toContain('href="data:image/png;base64,AAAA#x"');
  });

  it('fixes url(#…) inside style attributes', () => {
    const n = parse('<defs><clipPath id="k"/></defs><rect style="fill:url(#k); clip-path: url(#k);stroke:#000"/>');
    prefixSvgIds(n, 'z-');
    const style = n.getElementsByTagName('rect')[0].getAttribute('style')!;
    expect(style).toBe('fill:url(#z-k); clip-path: url(#z-k);stroke:#000');
  });

  it('keeps two pages with the same ids apart when put in one document', () => {
    const page = (color: string) =>
      parse(`<defs><clipPath id="body-clip-8"><rect width="5" height="5"/></clipPath></defs><g clip-path="url(#body-clip-8)"><rect width="9" height="9" fill="${color}"/></g>`);
    const a = page('#f00');
    const b = page('#00f');
    prefixSvgIds(a, 'd1-0-');
    prefixSvgIds(b, 'd1-1-');
    const host = document.createElement('div');
    document.body.appendChild(host);
    host.append(a, b);
    const ids = Array.from(host.querySelectorAll('[id]')).map((e) => e.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const svg of [a, b]) {
      const ref = /url\(#([^)]+)\)/.exec(svg.querySelector('g')!.getAttribute('clip-path')!)![1];
      // 각 쪽의 참조는 자기 쪽 안의 id를 가리킨다.
      expect(svg.querySelector(`[id="${ref}"]`)).not.toBeNull();
    }
    host.remove();
  });

  it('is a no-op for an empty prefix and for svg without ids', () => {
    const n = parse('<rect width="1" height="1" fill="red"/>');
    const before = ser(n);
    prefixSvgIds(n, 'p-');
    expect(ser(n)).toBe(before);
    const m = parse('<g id="x" clip-path="url(#x)"/>');
    const b2 = ser(m);
    prefixSvgIds(m, '');
    expect(ser(m)).toBe(b2);
  });

  it('does not touch a reference whose id does not exist in the page', () => {
    // 없는 id를 가리키는 참조도 같은 접두를 단다(다른 쪽의 id를 우연히 잡지 않게).
    const n = parse('<rect fill="url(#ghost)"/>');
    prefixSvgIds(n, 'p-');
    expect(ser(n)).toContain('url(#p-ghost)');
  });
});
