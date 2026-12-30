import { describe, expect, test } from 'vitest';
import commandList from '../chrome/CommandList.svelte?raw';
import contextTool from '../chrome/ContextTool.svelte?raw';
import { cssVars, themeKeys, tokens } from './theme';

describe('theme find colors', () => {
  test('find colors come from theme tokens', () => {
    for (const k of themeKeys) {
      expect(Object.keys(cssVars(k))).toEqual(
        expect.arrayContaining(['--find-match', '--find-current', '--find-strike', '--find-new-bg', '--find-new-fg']),
      );
    }
  });
  test('find marks are translucent so body text stays readable', () => {
    for (const k of themeKeys) {
      const v = cssVars(k);
      for (const name of ['--find-match', '--find-current']) {
        const a = Number(/rgba\([^)]*,\s*([\d.]+)\)$/.exec(v[name])?.[1]);
        expect(a).toBeGreaterThan(0);
        expect(a).toBeLessThan(0.7);
      }
    }
  });
  test('find colors are visible on white paper in every theme', () => {
    // 흰 종이 위에 깔았을 때의 색이 흰색과 구별돼야 한다(오로라의 옅은 mark 색을 그대로 쓰면 거의 안 보인다).
    const onWhite = (css: string) => {
      const m = /rgba\((\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\)/.exec(css)!;
      const a = Number(m[4]);
      return [1, 2, 3].map((i) => Math.round(255 - (255 - Number(m[i])) * a));
    };
    const dist = (c: number[]) => Math.hypot(255 - c[0], 255 - c[1], 255 - c[2]);
    for (const k of themeKeys) {
      const v = cssVars(k);
      expect(dist(onWhite(v['--find-match']))).toBeGreaterThan(40);
      expect(dist(onWhite(v['--find-current']))).toBeGreaterThan(70);
      expect(v['--find-current-edge']).toMatch(/^#[0-9A-Fa-f]{6}$/);
    }
  });
});

describe('theme picture colors', () => {
  const lum = (hex: string) => {
    const n = parseInt(hex.slice(1), 16);
    const lin = (c: number) => {
      const x = c / 255;
      return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
  };
  const contrast = (a: string, b: string) => {
    const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const names = ['--pic-edge', '--pic-handle', '--pic-handle-edge', '--pic-preview', '--pic-locked'];

  test('picture overlay colors come from theme tokens', () => {
    for (const k of themeKeys) expect(Object.keys(cssVars(k))).toEqual(expect.arrayContaining(names));
  });
  test('frame and handles read on white paper and on dark pictures', () => {
    for (const k of themeKeys) {
      const v = cssVars(k);
      for (const n of ['--pic-edge', '--pic-handle', '--pic-handle-edge']) expect(v[n]).toMatch(/^#[0-9A-Fa-f]{6}$/);
      // 테두리 색은 흰 종이 위에서, 손잡이 속(밝은 색)은 어두운 그림 위에서 보인다. 둘은 서로 갈린다.
      expect(contrast(v['--pic-edge'], '#FFFFFF')).toBeGreaterThan(3);
      expect(contrast(v['--pic-handle-edge'], '#FFFFFF')).toBeGreaterThan(3);
      expect(contrast(v['--pic-handle'], '#000000')).toBeGreaterThan(3);
      expect(contrast(v['--pic-handle'], v['--pic-handle-edge'])).toBeGreaterThan(3);
    }
  });
  test('preview and locked frame are translucent so the document stays readable', () => {
    for (const k of themeKeys) {
      const v = cssVars(k);
      for (const n of ['--pic-preview', '--pic-locked']) {
        const a = Number(/rgba\([^)]*,\s*([\d.]+)\)$/.exec(v[n])?.[1]);
        expect(a).toBeGreaterThan(0);
        expect(a).toBeLessThan(n === '--pic-preview' ? 0.4 : 0.9);
      }
    }
  });
});

// 유리는 뒤를 흐리게 하지 않는다(backdrop-filter 없음). 불투명도만으로 어떤 빛 위에서도 글자가 읽혀야 한다.
describe('glass stays readable over the moving light', () => {
  const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const lin = (c: number) => ((c /= 255) <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  const lum = (c: number[]) => 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
  const ratio = (a: number[], b: number[]) => {
    const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  };
  const over = (top: string, alpha: number, under: number[]) => rgb(top).map((c, i) => c * alpha + under[i] * (1 - alpha));

  // 그라데이션 단추: 색 마디뿐 아니라 그 사이(sRGB 섞임)에서도 글자가 읽혀야 한다.
  test.each(themeKeys)('%s: on-grad text >= 4.5 across the gradient', (k) => {
    const t = tokens[k];
    for (let i = 0; i + 1 < t.grad.length; i++) {
      for (let p = 0; p <= 20; p++) {
        const c = over(t.grad[i + 1], p / 20, rgb(t.grad[i]));
        expect(ratio(rgb(t.onGrad), c), `${t.grad[i]} → ${t.grad[i + 1]} ${p * 5}%`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  // 명령 목록은 늘 흰 종이 위에 뜬다: 고른 줄(CommandList의 .row.active)의 이름과 설명도 읽힌다.
  test.each(themeKeys)('%s: 흰 종이 위 카드에서 고른 줄의 글 >= 4.5', (k) => {
    const t = tokens[k];
    const mix = Number(/\.row\.active \{\s*background: color-mix\(in srgb, var\(--accent\) (\d+)%/.exec(commandList)?.[1]) / 100;
    const row = over(t.accent, mix, over(t.glass, t.glassCard, rgb('#FFFFFF')));
    for (const ink of [t.text, t.sub]) expect(ratio(rgb(ink), row), ink).toBeGreaterThanOrEqual(4.5);
  });

  // 카드 뒤로 종이의 글과 표 선이 비쳐 카드의 글과 섞여 읽히지 않는다.
  test.each(themeKeys)('%s: 카드 뒤 종이의 검은 글은 거의 비치지 않는다', (k) => {
    const t = tokens[k];
    expect(ratio(over(t.glass, t.glassCard, rgb('#FFFFFF')), over(t.glass, t.glassCard, rgb('#000000')))).toBeLessThan(1.26);
  });

  // 그림 도구는 그림 위에 뜬다: 까만 그림 위에서도 '지우기'가 읽힌다. 마우스를 올린 바탕(글자색 10%)도 본다.
  test.each(themeKeys)('%s: 까만 그림 위 맥락 도구의 지우기 >= 4.5', (k) => {
    const t = tokens[k];
    const warn = k === 'holo' ? /\[data-theme='holo'\]\) \.tool \{ --warn: (#\w{6})/ : /\n    --warn: (#\w{6})/;
    const ink = warn.exec(contextTool)![1];
    for (const under of ['#000000', '#FFFFFF']) {
      const pill = over(t.glass, t.glassPill, rgb(under));
      for (const bg of [pill, over(t.text, 0.1, pill)]) expect(ratio(rgb(ink), bg), `${ink} / ${under}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  test.each(themeKeys)('%s: text, sub, accent >= 4.5 on card, pill, dimmed pill and inset', (k) => {
    const t = tokens[k];
    // 무대에 놓일 수 있는 모든 색: 바탕, 빛 덩어리, 띠, 장막, 웅덩이, 흰 빛줄기.
    const lights = [t.bg, '#FFFFFF', ...t.lights.map((l) => l[4]), ...t.ribbons.flatMap((r) => r.colors), ...(t.curtains?.colors ?? []), ...t.gather.colors];
    // 소리 가닥(녹음)은 막대 높이에만 있어 카드 안쪽 칸의 뒤에는 오지 않는다.
    for (const c of [...lights, ...t.waves]) {
      for (const a of [t.glassCard, t.glassPill]) {
        for (const ink of [t.text, t.sub, t.accent]) expect(ratio(rgb(ink), over(t.glass, a, rgb(c))), `${ink} / ${c} / ${a}`).toBeGreaterThanOrEqual(4.5);
      }
      // 지금 문서가 아닌 알약(DocPills): 유리를 92%로 옅게 하고 이름은 sub 색.
      expect(ratio(rgb(t.sub), over(t.glass, t.glassPill * 0.92, rgb(c))), `알약 ${c}`).toBeGreaterThanOrEqual(4.5);
    }
    for (const c of lights) {
      for (const ink of [t.text, t.sub, t.accent]) {
        expect(ratio(rgb(ink), over(t.inset, t.insetOp, over(t.glass, t.glassCard, rgb(c)))), `안쪽 칸 ${ink} / ${c}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
});
