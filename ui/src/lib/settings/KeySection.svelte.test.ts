import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import KeySection from './KeySection.svelte';
import { KEY_MASK, KEY_TEXT } from './keyText';

const FAKE = 'test-key-not-real';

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

async function mountKey(backend = new FakeBackend()) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(KeySection, { target, props: { backend } });
  cleanup.push(() => void unmount(comp));
  await settle();
  const input = () => target.querySelector<HTMLInputElement>('input')!;
  const button = (label: string) =>
    [...target.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === label);
  return { target, backend, input, button };
}

function typeKey(input: HTMLInputElement, text: string): void {
  input.value = text;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

function pressEnter(input: HTMLInputElement): KeyboardEvent {
  const e = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
  input.dispatchEvent(e);
  return e;
}

/** 문서 전체(글, 칸 값, 속성)와 백엔드 기록 어디에도 키가 없다. */
function expectNoKeyAnywhere(backend: FakeBackend): void {
  expect(document.body.textContent ?? '').not.toContain(FAKE);
  expect(document.body.innerHTML).not.toContain(FAKE);
  for (const el of document.querySelectorAll('input')) expect(el.value).not.toContain(FAKE);
  expect(JSON.stringify(backend.calls)).not.toContain(FAKE);
  expect(JSON.stringify(localStorage)).not.toContain(FAKE);
}

describe('API 키 구역', () => {
  test('key_section_clears_input_after_save', async () => {
    const { target, backend, input, button } = await mountKey();
    expect(input().type).toBe('password');
    expect(input().getAttribute('autocomplete')).toBe('off');
    expect(input().getAttribute('spellcheck')).toBe('false');
    expect(target.textContent).toContain(KEY_TEXT.notSaved);

    typeKey(input(), FAKE);
    const e = pressEnter(input());
    expect(e.defaultPrevented).toBe(true);
    // 넘기는 즉시 칸이 빈다.
    flushSync();
    expect(input().value).toBe('');
    await settle();
    expect(input().value).toBe('');
    expect(backend.calls.filter((c) => c.name === 'secret_set')).toEqual([{ name: 'secret_set', args: { provider: 'anthropic' } }]);
    const saved = target.querySelector('[data-testid="key-saved"]')!;
    expect(saved.textContent).toContain(KEY_TEXT.saved);
    expect(saved.textContent).toContain(KEY_MASK);
    // 저장되면 곧바로 맞는 키인지 묻는다.
    expect(backend.calls.filter((c) => c.name === 'secret_test')).toEqual([{ name: 'secret_test', args: { provider: 'anthropic' } }]);
    expect(target.querySelector('[data-testid="key-note"]')!.textContent).toBe(KEY_TEXT.check.valid);

    // 지우기 → 저장된 키 없음.
    button(KEY_TEXT.delete)!.click();
    await settle();
    expect(target.querySelector('[data-testid="key-saved"]')).toBeNull();
    expect(target.textContent).toContain(KEY_TEXT.notSaved);
    expect(target.querySelector('[data-testid="key-note"]')!.textContent).toBe(KEY_TEXT.didDelete);
    expect((await backend.secretStatus('anthropic')).saved).toBe(false);
  });

  test('key_section_never_renders_key', async () => {
    const { target, backend, input, button } = await mountKey();
    typeKey(input(), FAKE);
    button(KEY_TEXT.save)!.click();
    await settle();
    expectNoKeyAnywhere(backend);
    // 가린 점의 수는 키 길이와 상관없이 같다.
    const short = target.querySelector('[data-testid="key-saved"]')!.textContent;
    typeKey(input(), FAKE.repeat(5));
    pressEnter(input());
    await settle();
    expect(target.querySelector('[data-testid="key-saved"]')!.textContent).toBe(short);
    // 잘못된 키(제어 문자가 든 것 — 비밀번호 칸은 줄바꿈을 스스로 지운다)를 거절해도 알림에 되비추지 않는다.
    typeKey(input(), `${FAKE}\u0007${FAKE}`);
    pressEnter(input());
    await settle();
    expect(input().value).toBe('');
    expect(target.querySelector('[data-testid="key-note"]')!.textContent).toBe(KEY_TEXT.invalid);
    expectNoKeyAnywhere(backend);
    // 빈 칸으로 Enter는 보내지 않는다.
    const before = backend.calls.length;
    pressEnter(input());
    await settle();
    expect(backend.calls.length).toBe(before);
    expect(target.querySelector('[data-testid="key-note"]')!.textContent).toBe(KEY_TEXT.empty);
  });

  test('key_section_disabled_when_store_unavailable', async () => {
    const fake = new FakeBackend();
    fake.setSecretStoreAvailable(false);
    const { target, input, button } = await mountKey(fake);
    expect(target.querySelector('[data-testid="key-unavailable"]')!.textContent).toBe(KEY_TEXT.unavailable);
    expect(input().disabled).toBe(true);
    expect(button(KEY_TEXT.save)!.disabled).toBe(true);
    typeKey(input(), FAKE);
    pressEnter(input());
    await settle();
    expect(fake.calls.some((c) => c.name === 'secret_set')).toBe(false);
  });

  test('저장 중 저장소가 사라지면 막힌 상태로 바뀌고 키를 되비추지 않는다', async () => {
    const fake = new FakeBackend();
    const { target, input } = await mountKey(fake);
    fake.setSecretStoreAvailable(false);
    typeKey(input(), FAKE);
    pressEnter(input());
    await settle();
    expect(target.querySelector('[data-testid="key-unavailable"]')).not.toBeNull();
    expect(input().disabled).toBe(true);
    expectNoKeyAnywhere(fake);
  });

  const note = (target: HTMLElement) => target.querySelector('[data-testid="key-note"]')?.textContent;

  test('키를 저장한 뒤 맞는 키인지 말하고, 확인하지 못해도 키는 그대로 둔다', async () => {
    const { target, backend, input } = await mountKey();
    for (const state of ['valid', 'invalid', 'unusable', 'unknown'] as const) {
      backend.keyCheck = state;
      typeKey(input(), FAKE);
      pressEnter(input());
      await settle();
      expect(note(target)).toBe(KEY_TEXT.check[state]);
      expect((await backend.secretStatus('anthropic')).saved, state).toBe(true);
    }
    // 묻는 일 자체가 실패해도 저장은 저장이다.
    backend.secretTest = () => Promise.reject(new Error('끊김'));
    typeKey(input(), FAKE);
    pressEnter(input());
    await settle();
    expect(note(target)).toBe(KEY_TEXT.check.unknown);
    expect(target.querySelector('[data-testid="key-saved"]')).not.toBeNull();
    expectNoKeyAnywhere(backend);
  });

  test('확인하는 동안에도 키를 바꾸거나 지울 수 있고, 늦게 온 답은 버린다', async () => {
    const { target, backend, input, button } = await mountKey();
    const answers: ((state: 'valid' | 'invalid') => void)[] = [];
    backend.secretTest = () => new Promise((r) => answers.push((state) => r({ state })));
    const save = async () => {
      typeKey(input(), FAKE);
      pressEnter(input());
      await settle();
    };
    await save();
    expect(note(target)).toBe(KEY_TEXT.checking);
    expect(input().disabled).toBe(false);
    // 바꾼 키의 답만 보인다.
    await save();
    answers[1]!('valid');
    await settle();
    answers[0]!('invalid');
    await settle();
    expect(note(target)).toBe(KEY_TEXT.check.valid);
    // 틀린 꼴이라 저장되지 않은 키 뒤에 앞 키의 답이 와도 "저장했습니다"라고 하지 않는다.
    await save();
    typeKey(input(), `${FAKE}\u0007`);
    pressEnter(input());
    await settle();
    answers[2]!('valid');
    await settle();
    expect(note(target)).toBe(KEY_TEXT.invalid);
    // 지운 뒤에 온 답.
    await save();
    button(KEY_TEXT.delete)!.click();
    await settle();
    answers[3]!('valid');
    await settle();
    expect(note(target)).toBe(KEY_TEXT.didDelete);
  });
});
