import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import InputBar from './InputBar.svelte';
import Welcome from './Welcome.svelte';
import { Voice } from '../rec/voice.svelte';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function bar(props: Record<string, unknown> = {}) {
  const target = document.createElement('div');
  document.body.append(target);
  let pressed = 0;
  const all = $state<Record<string, unknown>>({ value: '', onrecord: () => pressed++, ...props });
  const comp = mount(InputBar, { target, props: all });
  cleanup.push(() => void unmount(comp));
  await tick();
  flushSync();
  const button = () => target.querySelector<HTMLButtonElement>('[data-testid="rec-button"]')!;
  return { target, all, button, pressed: () => pressed };
}

describe('입력 막대의 녹음 단추', () => {
  test('쉬는 중: 마이크 단추가 Enter 앞에 있고 글쇠를 알린다', async () => {
    const b = await bar({ recKeys: 'Cmd+Alt+R' });
    expect(b.button().getAttribute('aria-label')).toBe('녹음 시작');
    expect(b.button().title).toBe('녹음 시작 (Cmd+Alt+R)');
    expect(b.button().nextElementSibling?.classList.contains('enter')).toBe(true);
    b.button().click();
    expect(b.pressed()).toBe(1);
  });

  test('시작하는 중: 도는 표시이고 또 눌러도 아무 일이 없다', async () => {
    const b = await bar({ recStarting: true });
    expect(b.button().querySelector('.spin')).not.toBeNull();
    expect(b.button().getAttribute('aria-disabled')).toBe('true');
    b.button().click();
    expect(b.pressed()).toBe(0);
  });

  test('녹음 중: 같은 자리가 멈추기·파형·지난 시간이 되고 막대 둘레에도 파형이 돈다', async () => {
    const b = await bar();
    const same = b.button();
    b.all.recording = '00:12';
    b.all.voice = new Voice(async () => ({ level: 0.8 }));
    flushSync();
    expect(b.button(), '단추가 바뀌지 않아 초점도 남는다').toBe(same);
    expect(b.button().getAttribute('aria-label')).toBe('녹음 멈추기');
    expect(b.button().querySelectorAll('.wave i')).toHaveLength(11);
    expect(b.target.querySelector('[data-testid="rec-chip"]')?.textContent?.trim()).toBe('녹음 중 00:12');
    expect(b.target.querySelector('[data-testid="voice-ring"]')).not.toBeNull();
    const before = (b.button().querySelector('.wave i:last-child') as HTMLElement).style.transform;
    await (b.all.voice as Voice).read();
    flushSync();
    expect((b.button().querySelector('.wave i:last-child') as HTMLElement).style.transform).not.toBe(before);
    b.button().click();
    expect(b.pressed()).toBe(1);
  });

  test('눌러도 초점을 가져가지 않는다', async () => {
    const b = await bar();
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    b.button().dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
  });
});

describe('첫 화면', () => {
  test('녹음하며 회의록 쓰기: 누르면 부르고, 녹음 중이면 잠근다', async () => {
    const target = document.createElement('div');
    document.body.append(target);
    let n = 0;
    const props = $state({ onrecord: () => void n++, recBusy: false });
    const comp = mount(Welcome, { target, props });
    cleanup.push(() => void unmount(comp));
    const b = [...target.querySelectorAll('button')].find((x) => x.textContent === '녹음하며 회의록 쓰기')!;
    b.click();
    expect(n).toBe(1);
    props.recBusy = true;
    flushSync();
    expect(b.disabled).toBe(true);
  });
});
