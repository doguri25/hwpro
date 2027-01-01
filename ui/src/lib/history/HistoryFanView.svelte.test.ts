import { afterEach, describe, expect, it } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import source from './HistoryFanView.svelte?raw';
import HistoryFanView, { fanGeometry, svgAspect } from './HistoryFanView.svelte';
import { FakeBackend } from '../backend.fake';
import type { EditCmd, TextPos } from '../protocol';
import { HistoryFan } from './historyFan.svelte';
import { visibleCount } from './fanLayout';

const pos = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const ins = (para: number, offset: number, text: string): EditCmd => ({ kind: 'InsertText', at: pos(para, offset), text });

/** 시각: 오늘 10:00(지역 시간)을 기준으로 저장마다 1시간씩 앞으로. now는 마지막 저장 뒤 30초. */
const BASE = new Date(2026, 11, 18, 1, 0, 0).getTime();

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

/** 받은 문서 하나를 열고 `saves`번 고쳐 저장한다(모습 수 = saves + 1). `replaceAt`번째 저장은 찾아 바꾸기로 고친다. */
async function makeFan(saves: number, opts: { replaceAt?: number; unreadable?: number[] } = {}) {
  const fake = new FakeBackend({ clock: () => BASE });
  const id = fake.addEditable('a.hwp', ['가나다', '라마']).docId;
  for (let i = 0; i < saves; i++) {
    fake.setHistoryClock(BASE + 3_600_000 * (i + 1));
    if (i === opts.replaceAt) {
      await fake.docEdit(id, [{ kind: 'ReplaceRange', start: pos(1, 0), end: pos(1, 1), text: '바', expect: '라' }]);
    } else {
      await fake.docEdit(id, [ins(0, 0, String(i % 10))]);
    }
    await fake.docFlush(id);
  }
  for (const v of opts.unreadable ?? []) fake.markUnreadable(id, v);
  const fan = new HistoryFan(fake, id, { page: () => 0, onNotice: () => {} });
  return { fake, id, fan, nowMs: BASE + 3_600_000 * saves + 30_000 };
}

async function settle() {
  for (let i = 0; i < 20; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}

function view(fan: HistoryFan, nowMs: number) {
  let restores = 0;
  let closes = 0;
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(HistoryFanView, {
    target,
    props: { fan, nowMs, onrestore: () => restores++, onclose: () => closes++ },
  });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const ex = comp as unknown as { handleKey(e: KeyboardEvent): boolean; focusSheet(): void };
  const list = () => target.querySelector('[role="listbox"]') as HTMLElement;
  const opts = () => [...target.querySelectorAll('[role="option"]')] as HTMLElement[];
  const buttons = () => [...target.querySelectorAll('button')] as HTMLButtonElement[];
  const press = (key: string, init: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init });
    (document.activeElement ?? list()).dispatchEvent(e);
    flushSync();
    return e;
  };
  return { target, ex, list, opts, buttons, press, restores: () => restores, closes: () => closes };
}

describe('HistoryFan(화면)', () => {
  it('listbox 이름은 지난 모습, 종이는 option이고 이름은 시각 글과 출처', async () => {
    const { fan, nowMs } = await makeFan(3, { replaceAt: 1, unreadable: [1] });
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    expect(v.list().getAttribute('aria-label')).toBe('지난 모습');
    const names = v.opts().map((o) => o.getAttribute('aria-label'));
    // 새것부터: v3(방금이 아니다: 30초 전 → 방금), v2(1시간 전 → 오늘 HH:MM), v1(찾아 바꾸기, 읽을 수 없음), v0
    expect(names[0]).toBe('방금, 직접 고침');
    expect(names[1]).toMatch(/^오늘 \d\d:\d\d, 찾아 바꾸기$/);
    expect(names[2]).toMatch(/^오늘 \d\d:\d\d, 직접 고침, 이 모습은 읽을 수 없습니다\.$/);
    expect(names[3]).toBe('받은 그대로');
    // 보이는 시각 글
    expect(v.opts()[3].textContent).toContain('받은 그대로');
    expect(v.opts()[0].textContent).toContain('방금');
  });

  it('빈 목록이면 아직 지난 모습이 없습니다.', async () => {
    const { fan, nowMs } = await makeFan(0);
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    expect(v.target.textContent).toContain('아직 지난 모습이 없습니다.');
    expect(v.opts()).toHaveLength(0);
    // 빈 상태에서도 닫을 수 있다(Esc·닫기 단추).
    v.press('Escape');
    expect(v.closes()).toBe(1);
    expect(v.buttons().map((b) => b.textContent?.trim())).toEqual(['닫기']);
  });

  it('화살표·Home·End로 옮기고 Enter로 고른다, Esc는 onclose', async () => {
    const { fan, nowMs } = await makeFan(4);
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    expect(fan.focus).toBe(4);
    v.press('ArrowRight');
    expect(fan.focus).toBe(3);
    v.press('ArrowDown');
    expect(fan.focus).toBe(2);
    v.press('ArrowLeft');
    expect(fan.focus).toBe(3);
    v.press('ArrowUp');
    expect(fan.focus).toBe(4);
    v.press('End');
    expect(fan.focus).toBe(0);
    v.press('Home');
    expect(fan.focus).toBe(4);
    v.press('ArrowRight');
    await settle();
    // 글쇠 초점이 그 종이에 있다(굴리는 tabindex).
    const cur = v.opts().find((o) => o.getAttribute('tabindex') === '0')!;
    expect(document.activeElement).toBe(cur);
    expect(cur.getAttribute('aria-label')).toMatch(/^오늘/);
    expect(fan.selected).toBeNull();
    v.press('Enter');
    await settle();
    expect(fan.selected).toBe(3);
    expect(cur.getAttribute('aria-selected')).toBe('true');
    // 이미 고른 종이에서 Enter → 돌아가기 단추로 초점
    v.press('Enter');
    await settle();
    expect(document.activeElement?.textContent?.trim()).toBe('이 모습으로 돌아가기');
    v.press('Escape');
    expect(v.closes()).toBe(1);
    // handleKey로 넘겨도 같다(위쪽이 창 글쇠보다 먼저 부채에 준다).
    const e = new KeyboardEvent('keydown', { key: 'Home', cancelable: true });
    expect(v.ex.handleKey(e)).toBe(true);
    expect(e.defaultPrevented).toBe(true);
    expect(v.ex.handleKey(new KeyboardEvent('keydown', { key: 'a' }))).toBe(false);
  });

  it('초점이 다른 카드에 있으면 Enter·Space·Tab은 그 카드의 것이고, Esc는 부채를 닫는다', async () => {
    const { fan, nowMs } = await makeFan(3);
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    const other = document.createElement('button');
    document.body.append(other);
    cleanup.push(() => other.remove());
    other.focus();
    for (const key of ['Enter', ' ', 'Tab', 'ArrowLeft']) {
      const e = new KeyboardEvent('keydown', { key, cancelable: true });
      expect([key, v.ex.handleKey(e), e.defaultPrevented]).toEqual([key, false, false]);
    }
    expect(document.activeElement).toBe(other);
    expect(v.ex.handleKey(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }))).toBe(true);
    expect(v.closes()).toBe(1);
  });

  it('고르면 그 종이 아래에 이 모습으로 돌아가기·닫기 두 단추만, Tab은 그 사이와 부채를 돈다', async () => {
    const { fan, nowMs } = await makeFan(3);
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    expect(v.buttons()).toHaveLength(0);
    await fan.select(1);
    await settle();
    const names = v.buttons().map((b) => b.textContent?.trim());
    expect(names).toEqual(['이 모습으로 돌아가기', '닫기']);
    v.buttons()[0].click();
    expect(v.restores()).toBe(1);
    v.buttons()[1].click();
    expect(v.closes()).toBe(1);
    // Tab: 종이 → 돌아가기 → 닫기 → 종이
    v.ex.focusSheet();
    v.press('Tab');
    expect(document.activeElement?.textContent?.trim()).toBe('이 모습으로 돌아가기');
    v.press('Tab');
    expect(document.activeElement?.textContent?.trim()).toBe('닫기');
    v.press('Tab');
    expect(document.activeElement?.getAttribute('role')).toBe('option');
    v.press('Tab', { shiftKey: true });
    expect(document.activeElement?.textContent?.trim()).toBe('닫기');
  });

  it('다른 곳 수 글: 다른 곳 N / 본문 글은 같음과 견주지 않은 것 / 다른 곳이 많습니다.', async () => {
    const { fan, nowMs } = await makeFan(3);
    await fan.openFan();
    const v = view(fan, nowMs);
    await fan.select(0);
    await settle();
    const status = () => v.target.querySelector('[role="status"]')?.textContent?.trim();
    expect(fan.diff).not.toBeNull();
    const n = fan.diff!.added + fan.diff!.changed + fan.diff!.removed;
    expect(n).toBeGreaterThan(0);
    expect(status()).toBe(`다른 곳 ${n}`);
    await fan.select(3);
    await settle();
    expect(status()).toBe('본문 글은 지금과 같습니다. 모양·그림·머리말·각주는 견주지 않습니다.');
    fan.diff = { ...fan.diff!, tooMany: true, added: 0, changed: 0, removed: 0, marks: [] };
    flushSync();
    expect(status()).toBe('다른 곳이 많습니다.');
  });

  it('읽을 수 없는 모습을 고르면 그 글을 보이고 돌아가기는 꺼진다', async () => {
    const { fan, nowMs } = await makeFan(2, { unreadable: [1] });
    await fan.openFan();
    const v = view(fan, nowMs);
    await fan.select(1);
    await settle();
    expect(v.target.querySelector('[role="status"]')?.textContent?.trim()).toBe('이 모습은 읽을 수 없습니다.');
    expect(v.buttons()[0].disabled).toBe(true);
  });

  it('지금 파일과 같은 모습(current)은 돌아가기 단추가 꺼져 있다', async () => {
    const { fan, nowMs } = await makeFan(2);
    await fan.openFan();
    const v = view(fan, nowMs);
    expect(fan.entries[0].current).toBe(true);
    await fan.select(fan.entries[0].version);
    await settle();
    expect(v.buttons()[0].textContent?.trim()).toBe('이 모습으로 돌아가기');
    expect(v.buttons()[0].disabled).toBe(true);
    v.buttons()[0].click();
    expect(v.restores()).toBe(0);
    await fan.select(1);
    await settle();
    expect(v.buttons()[0].disabled).toBe(false);
  });

  it('renders_only_window_and_scrolls', async () => {
    const { fan, nowMs } = await makeFan(29); // 30장
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    // 창 너비에 맞춘 장수만 DOM에 둔다.
    expect(fan.visible).toBe(visibleCount(fanGeometry(window.innerWidth, window.innerHeight, 1).span));
    expect(v.opts()).toHaveLength(fan.visible);
    expect(v.opts()[0].getAttribute('aria-label')).toBe('방금, 직접 고침');
    v.press('End');
    await settle();
    expect(v.opts()).toHaveLength(fan.visible);
    expect(v.opts().at(-1)!.getAttribute('aria-label')).toBe('받은 그대로');
    expect(v.opts().some((o) => o.getAttribute('aria-label') === '방금, 직접 고침')).toBe(false);
    // 화면 읽기: 30장 가운데 몇째인지 알린다.
    expect(v.opts().at(-1)!.getAttribute('aria-posinset')).toBe('30');
    expect(v.opts().at(-1)!.getAttribute('aria-setsize')).toBe('30');
  });

  it('축소 그림이 오기 전에는 빈 종이, 온 뒤에는 그 SVG', async () => {
    const { fake, fan, nowMs } = await makeFan(2);
    fake.slowThumbs(60);
    await fan.openFan();
    const v = view(fan, nowMs);
    flushSync();
    const papers = () => v.opts().map((o) => o.querySelector('.paper')!);
    expect(papers()).toHaveLength(3);
    for (const p of papers()) expect(p.querySelector('svg')).toBeNull();
    for (let i = 0; i < 100 && fan.thumbs.size < 3; i++) await new Promise((r) => setTimeout(r, 20));
    await settle();
    for (const p of papers()) expect(p.querySelector('svg')).not.toBeNull();
  });

  it('출처 점은 출처마다 하나, 색은 테마 변수', async () => {
    const { fake, id, fan, nowMs } = await makeFan(2, { replaceAt: 1 });
    // 마지막 모습을 받은 그대로 되돌리기로(revert) 하나 더 쌓는다.
    await fake.docRevertOriginal(id);
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    const dots = (i: number) => [...v.opts()[i].querySelectorAll('.dot')] as HTMLElement[];
    const top = fan.entries[0];
    expect(top.sources).toEqual(['revert']);
    expect(dots(0).map((d) => d.dataset.source)).toEqual(['revert']);
    expect(dots(0)[0].getAttribute('style')).toContain('var(--fan-stroke-0)');
    expect(dots(0)[0].classList.contains('hollow')).toBe(true);
    expect(dots(1).map((d) => d.dataset.source)).toEqual(['replace']);
    expect(dots(1)[0].getAttribute('style')).toContain('var(--mark-a)');
    expect(dots(2).map((d) => d.dataset.source)).toEqual(['typed']);
    expect(dots(2)[0].getAttribute('style')).toContain('var(--mark-b)');
    expect(dots(3)).toHaveLength(0); // 받은 그대로
    for (const d of dots(0)) expect(d.getAttribute('aria-hidden')).toBe('true');
  });

  it('reduced-motion이면 옮김 효과가 없다(소스)', () => {
    const css = source.slice(source.indexOf('<style>'));
    const withoutOk = css.replace(/@media \(prefers-reduced-motion: no-preference\)\s*\{[\s\S]*?\n  \}\n/, '');
    expect(withoutOk).not.toMatch(/transition|animation/);
    expect(css).toMatch(/prefers-reduced-motion: no-preference/);
    // 효과 단계 plain에서도 움직임·그림자를 끈다.
    expect(css).toMatch(/\[data-effects='plain'\][^{]*\{[^}]*transition:\s*none/);
    expect(css).toMatch(/\[data-effects='plain'\][^{]*\{[^}]*box-shadow:\s*none/);
    // 초점 표시가 보인다.
    expect(css).toMatch(/:focus-visible[^{]*\{[^}]*outline:\s*2px solid var\(--accent\)/);
    // 축소 그림 말고는 {@html}을 쓰지 않는다.
    expect(source.match(/\{@html /g)).toHaveLength(1);
    expect(source).toMatch(/\{@html thumb\}/);
  });

  it('펼칠 때 초점은 가장 최근 종이, 닫으면 onclose 뒤 초점은 부른 쪽이 돌린다', async () => {
    const { fan, nowMs } = await makeFan(2);
    const outside = document.createElement('button');
    document.body.append(outside);
    outside.focus();
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    expect(document.activeElement).toBe(v.opts()[0]);
    expect(v.opts()[0].getAttribute('aria-label')).toBe('방금, 직접 고침');
    v.press('Escape');
    expect(v.closes()).toBe(1);
    // 부채는 스스로 초점을 옮기지 않는다(부른 쪽이 종이에 돌린다).
    expect(document.activeElement).toBe(v.opts()[0]);
  });

  it('창 너비에 맞춰 fan.visible을 정한다', async () => {
    const { fan, nowMs } = await makeFan(1);
    fan.visible = 9;
    await fan.openFan();
    view(fan, nowMs);
    await settle();
    expect(fan.visible).toBe(visibleCount(fanGeometry(window.innerWidth, window.innerHeight, 1).span));
    // 부채가 쓰는 폭으로 센다: 넓은 창일수록 늘고 5~9 안이다.
    expect(visibleCount(fanGeometry(1440, 900, 1).span)).toBeGreaterThanOrEqual(5);
    expect(visibleCount(fanGeometry(3840, 2160, 1).span)).toBeGreaterThan(visibleCount(fanGeometry(800, 700, 1).span));
  });

  it('종이 틀의 비는 축소 그림 쪽의 비를 따른다(가로 문서는 가로로 긴 틀)', async () => {
    expect(svgAspect('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 400"><g/></svg>')).toBeCloseTo(0.5);
    expect(svgAspect('<svg width="210" height="297"></svg>')).toBeCloseTo(297 / 210);
    expect(svgAspect('<g/>')).toBeNull();
    expect(fanGeometry(1440, 900, 5, 0.5).sh / fanGeometry(1440, 900, 5, 0.5).sw).toBeCloseTo(0.5);
    const { fake, fan, nowMs } = await makeFan(2);
    fake.slowThumbs(10_000); // 진짜 축소 그림이 오기 전에 가로 쪽 그림을 넣어 둔다
    await fan.openFan();
    const v = view(fan, nowMs);
    await settle();
    const layer = () => v.target.querySelector('.layer') as HTMLElement;
    const ratio = () => parseFloat(layer().style.getPropertyValue('--sh')) / parseFloat(layer().style.getPropertyValue('--sw'));
    expect(ratio()).toBeCloseTo(297 / 210);
    fan.thumbs.set(fan.entries[0].version, '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1123 794"><g/></svg>');
    flushSync();
    expect(ratio()).toBeCloseTo(794 / 1123);
  });
});
