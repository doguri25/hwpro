import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import Welcome from './Welcome.svelte';
import { NEW_DOC_TEXT } from './newDocText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

describe('Welcome', () => {
  test('첫 화면에 새 문서와 문서 열기가 둘 다 있다', () => {
    const calls: string[] = [];
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(Welcome, { target, props: { onopen: () => calls.push('open'), onnew: () => calls.push('new') } });
    flushSync();
    cleanup.push(() => void unmount(comp));
    const byText = (t: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === t);
    const make = byText(NEW_DOC_TEXT.welcomeButton);
    const open = byText('문서 열기');
    expect(make).toBeDefined();
    expect(open).toBeDefined();
    make!.click();
    open!.click();
    flushSync();
    expect(calls).toEqual(['new', 'open']);
  });

  test('지난 녹음 단추는 녹음이 있을 때만 있다', () => {
    for (const pastCount of [0, 3]) {
      let opened = 0;
      const target = document.createElement('div');
      document.body.append(target);
      const comp = mount(Welcome, { target, props: { pastCount, onpast: () => opened++ } });
      flushSync();
      cleanup.push(() => void unmount(comp));
      const past = [...target.querySelectorAll('button')].find((b) => b.textContent?.startsWith('지난 녹음'));
      expect(past?.textContent).toBe(pastCount ? '지난 녹음 3개' : undefined);
      past?.click();
      expect(opened).toBe(pastCount ? 1 : 0);
    }
  });
});
