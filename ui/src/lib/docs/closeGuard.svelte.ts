// 닫기를 누른 뒤에도 그 문서를 쓰고 있는지 본다(App이 쓴다). 저장을 기다린 뒤 저절로 닫으면 이어 치던 글이 다음 문서로 가므로,
// 쓰고 있으면 닫지 않고 묻는다. 기다린 뒤에 닫힐 때는 다음 문서가 초점을 스스로 가져가지 않게 빈 자리에 두고, 종이를 누를 때까지
// 글쇠를 받지 않는다.
import { tick } from 'svelte';
import { SvelteSet } from 'svelte/reactivity';
import { keyAction } from '../keys';
import type { DocId } from '../protocol';

/** 닫기를 누르고 이 안에 닫히면 곧바로 닫힌 것이다: 다음 문서가 여느 때처럼 초점을 받는다. */
const AT_ONCE_MS = 200;
/** 알약과 카드. 여기를 누르거나 여기서 글쇠를 쓰는 것은 문서를 쓰는 것이 아니다. */
const CHROME = 'header.top, [role="alertdialog"]';

/** 글자를 치는 글쇠인가. 단추를 누르는 Space는 `space`를 줄 때만 친다. */
function types(e: KeyboardEvent, space = false): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey || (e.key === ' ' && !space)) return false;
  return [...e.key].length === 1 || e.keyCode === 229;
}

export class CloseGuard {
  private readonly inUse = new SvelteSet<DocId>();
  /** 방금 닫기를 누른 문서. */
  private now: DocId | null = null;

  constructor(private readonly isMac: boolean) {}

  /** 닫기를 누른 뒤에도 쓴 문서인가. */
  used(id: DocId): boolean {
    return this.inUse.has(id);
  }

  forget(id: DocId): void {
    this.inUse.delete(id);
  }

  /** 닫기를 눌렀다. 앞서 쓴 것은 잊는다. */
  pressed(id: DocId): void {
    this.forget(id);
    this.now = id;
    setTimeout(() => {
      if (this.now === id) this.now = null;
    }, AT_ONCE_MS);
  }

  /**
   * 닫으려는 문서 `id`를 보고 있을 때 온 입력 하나. 카드에 초점이 있어도 글자는 종이로 보낸다(`toPaper`). 그 문서로 막 옮겨 와서
   * 뜬 카드면 `toPaper`를 주지 않는다: 앞 문서에 치던 글일 수 있다.
   */
  note(e: Event, id: DocId, toPaper: (() => void) | null): void {
    // 닫기를 누를 때 조합하던 글자를 확정하는 사건은 새로 친 것이 아니다. 새 글자는 글쇠나 조합의 시작으로 먼저 온다.
    if (!(e.target instanceof Element) || (e instanceof InputEvent && (e.isComposing || /composition/i.test(e.inputType)))) return;
    const k = e instanceof KeyboardEvent ? e : null;
    if (k && (['Shift', 'Control', 'Alt', 'Meta', 'CapsLock'].includes(k.key) || keyAction(k, this.isMac) !== null)) return;
    if (e.target.closest(CHROME)) {
      if (!k || !types(k) || !toPaper || !e.target.closest('header.top')) return;
      toPaper();
    }
    this.inUse.add(id);
  }

  /** 보고 있는 문서가 막 닫힌다. 곧바로 닫히는 것이 아니면 초점을 `rest`에 둔다. */
  leaving(id: DocId, rest: HTMLElement | undefined): void {
    if (this.now === id || !rest) return;
    const at = document.activeElement;
    rest.focus({ preventScroll: true });
    // 문서와 상관없는 카드(설정, 녹음)를 쓰고 있었으면 돌려준다.
    void tick().then(() => {
      if (at instanceof HTMLElement && at.isConnected && document.activeElement === rest && !at.closest(`${CHROME}, .scroller, .bar`)) {
        at.focus({ preventScroll: true });
      }
    });
  }

  /** 닫힌 자리에서 친 글자인가. */
  stray(e: KeyboardEvent, rest: HTMLElement | undefined): boolean {
    return !!rest && e.target === rest && types(e, true);
  }
}
