import { afterEach, describe, expect, test } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import DocPills from './DocPills.svelte';
import { NEW_DOC_TEXT } from './newDocText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

function setup(props: Record<string, unknown>) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(DocPills, { target, props: { docs: [{ id: 'a', name: '가.hwpx' }], currentId: 'a', ...props } });
  flushSync();
  cleanup.push(() => void unmount(comp));
  return target;
}

const button = (root: HTMLElement, name: string) =>
  [...root.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === name);

describe('DocPills 새 문서', () => {
  test("'+'는 이름 '새 문서'이고 onnew를 부른다", () => {
    let calls = 0;
    const root = setup({ alwaysNew: true, onnew: () => calls++ });
    const plus = button(root, NEW_DOC_TEXT.pillAria);
    expect(plus).toBeDefined();
    expect(plus!.getAttribute('aria-label')).toBe('새 문서');
    expect(button(root, '문서 열기')).toBeUndefined();
    plus!.click();
    flushSync();
    expect(calls).toBe(1);
  });

  test('닫기 카드에 받은 단추 글을 쓴다(이름 정하기·버리기)', () => {
    const closeAsk = {
      id: 'a',
      title: NEW_DOC_TEXT.closeTitle,
      detail: NEW_DOC_TEXT.closeBody,
      canSaveAs: true,
      saveLabel: NEW_DOC_TEXT.name,
      discardLabel: NEW_DOC_TEXT.discard,
    };
    const saved: string[] = [];
    const root = setup({ closeAsk, onclosesaveas: (id: string) => void saved.push(id), onclosediscard: () => {} });
    const card = root.querySelector('[role="alertdialog"]') as HTMLElement;
    expect([...card.querySelectorAll('button')].map((b) => b.textContent?.trim())).toEqual(['이름 정하기', '버리기', '취소']);
    button(card, '이름 정하기')!.click();
    flushSync();
    expect(saved).toEqual(['a']);
  });

  test('받은 문서의 닫기 카드는 지금 글 그대로', () => {
    const closeAsk = { id: 'a', title: 't', detail: 'd', canSaveAs: true };
    const root = setup({ closeAsk, onclosesaveas: () => {}, onclosediscard: () => {} });
    const card = root.querySelector('[role="alertdialog"]') as HTMLElement;
    expect([...card.querySelectorAll('button')].map((b) => b.textContent?.trim())).toEqual(['다른 곳에 저장', '저장하지 않고 닫기', '취소']);
  });

  test('열지 못한 이름 없는 문서 닫기 카드는 버리기·취소만', () => {
    const closeAsk = {
      id: 'a',
      title: NEW_DOC_TEXT.failedTitle,
      detail: NEW_DOC_TEXT.failedBody,
      canSaveAs: false,
      discardLabel: NEW_DOC_TEXT.discard,
    };
    const root = setup({ closeAsk, onclosesaveas: () => {}, onclosediscard: () => {} });
    const card = root.querySelector('[role="alertdialog"]') as HTMLElement;
    expect([...card.querySelectorAll('button')].map((b) => b.textContent?.trim())).toEqual(['버리기', '취소']);
  });

  test('저장 카드의 저장 단추 글(이름 정하기)', () => {
    const docs = [
      {
        id: 'a',
        name: '새 문서 1',
        status: NEW_DOC_TEXT.pillSaved,
        save: { title: NEW_DOC_TEXT.pillSaved, detail: null, canRevert: false, canSaveAs: true, attention: false, saveLabel: NEW_DOC_TEXT.name },
      },
    ];
    const root = setup({ docs, onsaveas: () => {}, onrevert: () => {} });
    const state = [...root.querySelectorAll('button.state')][0] as HTMLButtonElement;
    expect(state.textContent?.trim()).toBe('새 문서 · 자동 저장됨');
    state.click();
    flushSync();
    const texts = [...root.querySelectorAll('button')].map((b) => b.textContent?.trim());
    expect(texts).toContain('이름 정하기');
    expect(texts).not.toContain('다른 곳에 저장');
  });
});
