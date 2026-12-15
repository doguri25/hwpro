import { describe, expect, it, vi } from 'vitest';
import css from './docfonts.css?raw';
import docView from '../view/DocView.svelte?raw';
import { PRELOAD_DOC_FONTS, preloadDocFonts } from './preloadDocFonts';

const declared = new Set([...css.matchAll(/font-family:\s*'([^']+)'/g)].map((m) => m[1]));

describe('문서 글꼴 미리 읽기', () => {
  it('목록의 글꼴은 모두 docfonts.css에 선언된 family다(바깥 주소를 부르지 않는다)', () => {
    expect(PRELOAD_DOC_FONTS.length).toBeGreaterThan(0);
    for (const f of PRELOAD_DOC_FONTS) {
      const family = /'([^']+)'/.exec(f)?.[1];
      expect(family && declared.has(family), f).toBe(true);
    }
  });

  it('목록마다 fonts.load를 한 번씩 부르고 기다리지 않는다', () => {
    const load = vi.fn(() => new Promise<FontFace[]>(() => {}));
    preloadDocFonts({ load });
    expect(load.mock.calls.map((c) => (c as unknown[])[0])).toEqual([...PRELOAD_DOC_FONTS]);
  });

  it('읽기가 실패해도 거부가 새지 않는다(새면 vitest가 처리 안 된 거부로 실패시킨다)', async () => {
    const catches = vi.fn();
    preloadDocFonts({
      load: () => {
        const p = Promise.reject(new Error('없음'));
        const c = p.catch.bind(p);
        p.catch = ((f: (e: unknown) => unknown) => (catches(), c(f))) as typeof p.catch;
        return p;
      },
    });
    await new Promise((r) => setTimeout(r, 10));
    expect(catches).toHaveBeenCalledTimes(PRELOAD_DOC_FONTS.length);
  });

  it('글꼴 집합이 없으면(오래된 환경) 아무것도 하지 않는다', () => {
    expect(() => preloadDocFonts(undefined)).not.toThrow();
  });

  it('문서 보기(DocView)가 뜰 때 부른다(문서 없이 띄운 앱은 읽지 않는다)', () => {
    expect(docView).toMatch(/^\s*preloadDocFonts\(\);$/m);
  });
});
