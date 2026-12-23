import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import WordsSection from './WordsSection.svelte';
import { WORDS_TEXT } from './wordsText';

let cleanup: (() => void)[] = [];
beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

async function open(words: string[] = []) {
  const backend = new FakeBackend();
  backend.words = words;
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(WordsSection, { target, props: { backend, waitMs: 500 } });
  let up = true;
  const close = () => {
    if (up) void unmount(comp);
    up = false;
  };
  cleanup.push(close);
  await settle();
  const field = target.querySelector('textarea')!;
  const write = (text: string, isComposing = false) => {
    field.value = text;
    field.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing }));
  };
  const saves = () => backend.calls.filter((c) => c.name === 'rec_words_set').length;
  return { backend, target, field, write, saves, close };
}

describe('녹음 낱말 구역(R3b)', () => {
  test('한 줄에 하나씩 보이고, 적기를 쉬면 단추 없이 저장된다. 조합 중에는 기다린다', async () => {
    const s = await open(['행정실', '늘봄학교']);
    expect(s.field.value).toBe('행정실\n늘봄학교');
    expect(s.target.querySelector('button')).toBeNull();
    s.field.focus();
    s.write('행정실\n늘봄학교\n기', true);
    vi.advanceTimersByTime(2000);
    await settle();
    expect(s.saves()).toBe(0);
    s.write('행정실\n늘봄학교\n김가온\n');
    s.field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
    vi.advanceTimersByTime(500);
    await settle();
    expect(s.saves()).toBe(1);
    expect(s.backend.words).toEqual(['행정실', '늘봄학교', '김가온']);
    expect(s.field.value, '적는 중에는 칸을 다듬지 않는다').toBe('행정실\n늘봄학교\n김가온\n');
    s.field.blur();
    await settle();
    expect(s.field.value).toBe('행정실\n늘봄학교\n김가온');
  });

  test('닫으면 남은 글을 바로 저장하고, 고치지 않았으면 쓰지 않는다', async () => {
    const s = await open(['행정실']);
    s.field.focus();
    s.write('행정실\n급식실');
    s.close();
    await settle();
    expect(s.backend.words).toEqual(['행정실', '급식실']);

    const t = await open(['행정실']);
    t.field.focus();
    t.field.blur();
    t.close();
    await settle();
    expect(t.saves()).toBe(0);
  });

  test('한도를 넘으면 까닭을 말하고 적은 글은 칸에 남는다', async () => {
    const s = await open(['행정실']);
    s.field.focus();
    s.write('가'.repeat(41));
    s.field.blur();
    await settle();
    expect(s.target.querySelector('[data-testid="words-note"]')?.textContent).toBe(WORDS_TEXT.limit);
    expect(s.field.value).toBe('가'.repeat(41));
    expect(s.backend.words).toEqual(['행정실']);
  });
});
