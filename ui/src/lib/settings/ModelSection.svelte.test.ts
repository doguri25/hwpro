import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import ModelSection from './ModelSection.svelte';
import { MODEL_TEXT } from './modelText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

async function mountModel(backend = new FakeBackend()) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(ModelSection, { target, props: { backend, pollMs: 5 } });
  cleanup.push(() => void unmount(comp));
  await settle();
  const button = (label: string) =>
    [...target.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim().startsWith(label));
  return { target, backend, button };
}

describe('음성 모델 구역(첫 바퀴 E2)', () => {
  test('model_section_shows_not_ready_when_unavailable', async () => {
    const backend = new FakeBackend();
    backend.voiceModel = { present: false, bytes: 0, received: 0, kept: 0, downloading: false, available: false, error: null };
    const { target } = await mountModel(backend);
    expect(target.querySelector('[data-testid="model-not-ready"]')?.textContent).toBe('음성 모델 받기는 아직 준비 중입니다.');
    expect(MODEL_TEXT.notReady).toBe('음성 모델 받기는 아직 준비 중입니다.');
    expect(target.querySelectorAll('button')).toHaveLength(0);
    // Enter를 눌러도 받으러 가지 않는다.
    const root = target.querySelector<HTMLElement>('[data-testid="model-section"]')!;
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await settle();
    expect(backend.calls.map((c) => c.name)).not.toContain('model_download');
  });

  test('없음 → Enter로 받기 → 있음 크기 → 지우기', async () => {
    const backend = new FakeBackend();
    backend.voiceModel = { present: false, bytes: 2 * 1024 * 1024, received: 0, kept: 0, downloading: false, available: true, error: null };
    const { target, button } = await mountModel(backend);
    const state = () => target.querySelector('[data-testid="model-state"]')?.textContent;
    expect(state()).toBe('없음 · 받을 크기 2.0 MB');
    const root = target.querySelector<HTMLElement>('[data-testid="model-section"]')!;
    root.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await settle();
    expect(backend.calls.map((c) => c.name)).toContain('model_download');
    expect(state()).toBe('있음 · 2.0 MB');
    button(MODEL_TEXT.delete)!.click();
    await settle();
    expect(state()).toBe('없음 · 받을 크기 2.0 MB');
    expect(target.textContent).toContain(MODEL_TEXT.didDelete);
  });

  test('앱의 모델은 "약 550MB"로 보이고 경로가 없다', async () => {
    const { target } = await mountModel();
    expect(target.querySelector('[data-testid="model-state"]')?.textContent).toBe('없음 · 받을 크기 약 550MB');
  });

  test('받는 중이면 퍼센트를 보이고, 실패 까닭을 한 줄로 보인다', async () => {
    const backend = new FakeBackend();
    backend.voiceModel = { present: false, bytes: 1000, received: 250, kept: 0, downloading: true, available: true, error: null };
    const { target } = await mountModel(backend);
    expect(target.querySelector('[data-testid="model-state"]')?.textContent).toBe('받는 중 25%');
    backend.voiceModel = { present: false, bytes: 1000, received: 0, kept: 0, downloading: false, available: true, error: 'MODEL_HASH_MISMATCH' };
    await new Promise((r) => setTimeout(r, 30));
    await settle();
    expect(target.querySelector('[data-testid="model-error"]')?.textContent).toBe(MODEL_TEXT.hashMismatch);
    expect(target.textContent).not.toMatch(/[\\/]\w+\//);
  });

  test('멈추기 → "이어 받기 · …남음" → 같은 자리에서 이어 받는다(진행은 뒤로 가지 않는다)', async () => {
    const backend = new FakeBackend();
    const bytes = 400 * 1024 * 1024;
    backend.modelSlow = true;
    backend.voiceModel = { ...backend.voiceModel, bytes };
    const { target, button } = await mountModel(backend);
    const state = () => target.querySelector('[data-testid="model-state"]')?.textContent;
    button(MODEL_TEXT.download)!.click();
    await settle();
    backend.voiceModel = { ...backend.voiceModel, received: bytes / 4 };
    await new Promise((r) => setTimeout(r, 30));
    await settle();
    expect(state()).toBe('받는 중 25%');
    button(MODEL_TEXT.stop)!.click();
    await settle();
    expect(backend.calls.map((c) => c.name)).toContain('model_cancel');
    expect(backend.calls.map((c) => c.name)).not.toContain('model_delete');
    button('이어 받기 · 300MB 남음')!.click();
    await settle();
    expect(state()).toBe('받는 중 25%');
  });
});
