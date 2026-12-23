import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import LicensesSection from './LicensesSection.svelte';
import { LICENSES_TEXT, loadNoticesText } from './licensesText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

async function mountSection(load: () => Promise<string>) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(LicensesSection, { target, props: { load } });
  cleanup.push(() => void unmount(comp));
  await settle();
  const root = target.querySelector<HTMLElement>('[data-testid="licenses-section"]')!;
  const toggle = () => target.querySelector<HTMLButtonElement>('[data-testid="licenses-toggle"]')!;
  const text = () => target.querySelector<HTMLElement>('[data-testid="licenses-text"]');
  return { target, root, toggle, text };
}

describe('쓴 꾸러미와 허가서 구역', () => {
  test('처음엔 한 줄과 단추만 있고 글은 불러오지 않는다. 누르면 섬 안에 글이 펼쳐지고 다시 누르면 접힌다', async () => {
    const load = vi.fn(async () => '허가서 글\nMIT License');
    const { target, toggle, text } = await mountSection(load);
    expect(target.textContent).toContain(LICENSES_TEXT.intro);
    expect(toggle().textContent?.trim()).toBe(LICENSES_TEXT.show);
    expect(toggle().getAttribute('aria-expanded')).toBe('false');
    expect(text()).toBeNull();
    expect(load).not.toHaveBeenCalled();

    toggle().click();
    await settle();
    expect(text()?.textContent).toBe('허가서 글\nMIT License');
    expect(toggle().textContent?.trim()).toBe(LICENSES_TEXT.hide);
    expect(toggle().getAttribute('aria-expanded')).toBe('true');
    expect(document.activeElement).toBe(text());

    toggle().click();
    await settle();
    expect(text()).toBeNull();
    // 다시 펼쳐도 다시 불러오지 않는다.
    toggle().click();
    await settle();
    expect(text()).not.toBeNull();
    expect(load).toHaveBeenCalledTimes(1);
  });

  test('불러오지 못하면 한 줄로 알리고, 다시 눌러 다시 시도할 수 있다', async () => {
    let n = 0;
    const load = vi.fn(async () => {
      n += 1;
      if (n === 1) throw new Error('x');
      return '두 번째엔 됨';
    });
    const { target, toggle, text } = await mountSection(load);
    toggle().click();
    await settle();
    expect(target.querySelector('[data-testid="licenses-failed"]')?.textContent).toBe(LICENSES_TEXT.failed);
    expect(text()).toBeNull();
    toggle().click(); // 접기
    await settle();
    toggle().click(); // 다시 펼치기
    await settle();
    expect(text()?.textContent).toBe('두 번째엔 됨');
    expect(load).toHaveBeenCalledTimes(2);
  });

  test('펼친 상태의 Esc는 글만 접고 섬을 닫지 않게 막는다. 접힌 상태의 Esc는 그대로 둔다', async () => {
    const { root, toggle, text } = await mountSection(async () => '글');
    const esc = () => new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    const closed = esc();
    toggle().dispatchEvent(closed);
    expect(closed.defaultPrevented).toBe(false);

    toggle().click();
    await settle();
    expect(text()).not.toBeNull();
    const open = esc();
    text()!.dispatchEvent(open);
    await settle();
    expect(open.defaultPrevented).toBe(true);
    expect(text()).toBeNull();
    expect(document.activeElement).toBe(toggle());
    expect(root.contains(document.activeElement)).toBe(true);
  });

  test('저장소의 알림 파일을 그대로 읽는다(글꼴·whisper.cpp·음성 모델·Rust·화면 절이 모두 있다)', async () => {
    const t = await loadNoticesText();
    expect(t.length).toBeGreaterThan(100_000);
    for (const must of ['1. 글꼴', 'whisper.cpp', '음성 모델(whisper large-v3-turbo', '3. Rust 꾸러미', '4. 화면(npm) 꾸러미', 'Permission is hereby granted', 'Apache License']) {
      expect(t, must).toContain(must);
    }
  });
});

test('한글 파일 공개 문서 표시 문구가 구역 맨 위에 있다', () => {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(LicensesSection, { target });
  flushSync();
  expect(target.querySelector('[data-testid="licenses-section"] p')?.textContent).toBe(
    '본 제품은 한글과컴퓨터의 한글 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.',
  );
  void unmount(comp);
  target.remove();
});
