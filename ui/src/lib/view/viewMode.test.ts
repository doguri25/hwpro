import { describe, expect, it } from 'vitest';
import type { PageBox } from '../protocol';
import { acceptsFormatKeys, fitRatio, nextMode, widestPage, zoomForRatio, type ViewMode } from './viewMode';

describe('nextMode', () => {
  it('next_mode_hysteresis', () => {
    // 경계 값 그대로(≤ 와 > 의 방향)
    expect(nextMode('single', 0.45)).toBe('double');
    expect(nextMode('single', 0.4501)).toBe('single');
    expect(nextMode('double', 0.55)).toBe('double');
    expect(nextMode('double', 0.5501)).toBe('single');
    expect(nextMode('double', 0.18)).toBe('grid');
    expect(nextMode('double', 0.1801)).toBe('double');
    expect(nextMode('grid', 0.22)).toBe('grid');
    expect(nextMode('grid', 0.2201)).toBe('double');

    // 한 쪽↔두 쪽 경계 근처에서 r이 0.40~0.60 사이를 흔들려도 한 번 바뀐 뒤에는 깜빡이지 않는다.
    const wiggle = [0.44, 0.46, 0.5, 0.47, 0.53, 0.5, 0.54, 0.46, 0.52];
    let m: ViewMode = 'single';
    const seen: ViewMode[] = [];
    for (const r of wiggle) seen.push((m = nextMode(m, r)));
    expect(seen.every((x) => x === 'double')).toBe(true); // 0.44에서 두 쪽이 된 뒤 0.55를 넘지 않으면 그대로
    m = 'single';
    for (const r of [0.5, 0.46, 0.52, 0.47, 0.54, 0.451]) expect((m = nextMode(m, r))).toBe('single'); // 0.45 아래로 가지 않으면 그대로

    // 두 쪽↔모두 경계도 같다.
    m = 'double';
    for (const r of [0.2, 0.19, 0.21, 0.185, 0.215]) expect((m = nextMode(m, r))).toBe('double');
    m = 'grid';
    for (const r of [0.2, 0.17, 0.21, 0.185, 0.22]) expect((m = nextMode(m, r))).toBe('grid');
  });

  it('jumps_two_steps_when_r_crosses_both', () => {
    expect(nextMode('single', 0.1)).toBe('grid');
    expect(nextMode('grid', 0.8)).toBe('single');
  });

  it('keeps_mode_for_unknown_ratio', () => {
    expect(nextMode('double', NaN)).toBe('double');
    expect(nextMode('grid', 0)).toBe('grid');
  });
});

describe('ratio helpers', () => {
  const pages: PageBox[] = [
    { index: 0, width: 800, height: 1100, pageNumber: 1 },
    { index: 1, width: 1100, height: 800, pageNumber: 2 },
  ];
  it('uses_the_widest_page', () => {
    expect(widestPage(pages)).toBe(1100);
    expect(widestPage([])).toBe(0);
    expect(fitRatio(pages, 0.5, 1100)).toBeCloseTo(0.5, 9);
    expect(zoomForRatio(pages, 1100, 0.15)).toBeCloseTo(0.15, 9);
    expect(fitRatio([], 1, 1000)).toBeNaN();
  });
});

describe('모양 글쇠와 보기 방식', () => {
  it('grid_mode_blocks_format_shortcut: 모두 보기에서는 모양 글쇠를 받지 않는다', () => {
    expect(acceptsFormatKeys('single')).toBe(true);
    expect(acceptsFormatKeys('double')).toBe(true);
    expect(acceptsFormatKeys('grid')).toBe(false);
  });
});
