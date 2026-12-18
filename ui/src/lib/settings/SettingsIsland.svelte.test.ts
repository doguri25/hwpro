import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import FeatureLayer from '../features/FeatureLayer.svelte';
import SettingsIsland from './SettingsIsland.svelte';
import { SETTINGS_TEXT } from './sections';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

function mountLayer() {
  const log: string[] = [];
  const target = document.createElement('div');
  document.body.append(target);
  const paper = document.createElement('button');
  paper.textContent = '종이';
  document.body.append(paper);
  paper.focus();
  const comp = mount(FeatureLayer, { target, props: { onfocusreturn: () => { log.push('return'); paper.focus(); } } });
  flushSync();
  cleanup.push(() => void unmount(comp));
  const api = comp as unknown as { openSettings(): void; closeSettings(): void; isSettingsOpen(): boolean };
  return { target, log, api, paper };
}

describe('설정 섬', () => {
  test('열면 초점이 섬 안으로, 구역이 없으면 한 줄 안내, Esc로 닫히고 초점은 종이로', () => {
    const { target, log, api, paper } = mountLayer();
    expect(target.querySelector('[data-testid="settings-island"]')).toBeNull();
    api.openSettings();
    flushSync();
    const island = target.querySelector<HTMLElement>('[data-testid="settings-island"]')!;
    expect(island).not.toBeNull();
    expect(island.getAttribute('role')).toBe('dialog');
    expect(island.contains(document.activeElement)).toBe(true);
    expect(island.textContent).toContain(SETTINGS_TEXT.title);
    expect(island.textContent).toContain('아직 설정할 것이 없습니다.');
    const esc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    island.dispatchEvent(esc);
    flushSync();
    expect(esc.defaultPrevented).toBe(true);
    expect(target.querySelector('[data-testid="settings-island"]')).toBeNull();
    expect(api.isSettingsOpen()).toBe(false);
    expect(log).toEqual(['return']);
    expect(document.activeElement).toBe(paper);
  });

  test('닫기 단추로도 닫힌다. 한글 조합 중 Esc는 닫지 않는다', () => {
    const { target, api } = mountLayer();
    api.openSettings();
    flushSync();
    const island = target.querySelector<HTMLElement>('[data-testid="settings-island"]')!;
    island.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, isComposing: true }));
    flushSync();
    expect(api.isSettingsOpen()).toBe(true);
    target.querySelector<HTMLButtonElement>(`button[aria-label="${SETTINGS_TEXT.close}"]`)!.click();
    flushSync();
    expect(api.isSettingsOpen()).toBe(false);
  });

  test('구역이 있으면 제목과 함께 차례로 그린다', () => {
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(SettingsIsland, {
      target,
      props: { sections: [{ id: 'a', title: '첫 구역', component: FeatureLayer }, { id: 'b', title: '둘째 구역', component: FeatureLayer }] },
    });
    flushSync();
    cleanup.push(() => void unmount(comp));
    const heads = [...target.querySelectorAll('section h3')].map((h) => h.textContent);
    expect(heads).toEqual(['첫 구역', '둘째 구역']);
    expect(target.textContent).not.toContain(SETTINGS_TEXT.empty);
  });
});
