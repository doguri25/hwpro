<script lang="ts">
  // 숨은 입력칸: 글쇠·입력기·복사·붙여넣기를 받아 편집 의도로 바꾸고, 종이 누르기·끌기를 의도로 보낸다.
  // 입력기 사건 규칙은 imeMachine(docs/dev/M2-조사.md 7.3), 글쇠는 editKeys가 정한다.
  import type { Backend, DocId } from '../protocol';
  import type { EditorSession } from './editor.svelte';
  import { clipboardText, orderedRange } from './clipboard';
  import { editIntent } from './editKeys';
  import { caretBox, type PagePlace } from './geometry';
  import { initialIme, stepIme, type ImeOut, type InputEv } from './imeMachine';
  import { PointerTracker } from './pointer';

  let {
    editor,
    backend,
    docId,
    places,
    scroller,
    isMac,
    focused = $bindable(false),
  }: {
    editor: EditorSession;
    backend: Backend;
    docId: DocId;
    places: PagePlace[];
    /** 종이를 누르는 사건을 듣는 스크롤 상자. */
    scroller: HTMLElement | undefined;
    isMac: boolean;
    /** 입력칸에 초점이 있는가(커서를 보일지 정하는 데 쓴다). */
    focused?: boolean;
  } = $props();

  let ta = $state<HTMLTextAreaElement>();
  let ime = initialIme();
  const tracker = new PointerTracker();

  const box = $derived(editor.caret?.rect ? caretBox(places, editor.caret.rect) : null);

  /** 입력기 사건 하나를 상태 기계에 넣고 나온 일을 한다. */
  function feed(ev: InputEv, native?: Event): void {
    const r = stepIme(ime, ev);
    ime = r.s;
    if (r.preventDefault) native?.preventDefault();
    for (const o of r.out) run(o, native instanceof KeyboardEvent ? native : undefined);
  }

  function run(o: ImeOut, key?: KeyboardEvent): void {
    switch (o.o) {
      case 'compose': editor.dispatch({ kind: 'compose', text: o.text }); break;
      case 'commit':
      case 'type': editor.dispatch({ kind: 'type', text: o.text }); break;
      case 'paste': editor.dispatch({ kind: 'paste', text: o.text }); break;
      case 'clear': if (ta) ta.value = ''; break;
      case 'key': {
        if (!key) break;
        const it = editIntent(key, isMac);
        // 복사·잘라내기는 copy·cut 사건이 클립보드에 넣는다(여기서 막으면 사건이 오지 않는다).
        if (it === null || it === 'copy' || it.kind === 'cut') break;
        key.preventDefault();
        key.stopPropagation();
        editor.dispatch(it);
        break;
      }
    }
  }

  function oninput(e: Event): void {
    const { inputType, isComposing } = e as unknown as InputEvent;
    feed({ t: 'input', inputType, isComposing }, e);
  }

  function onclip(e: ClipboardEvent, cut: boolean): void {
    const sel = editor.selection;
    if (!editor.hasSelection || !sel) return;
    e.preventDefault();
    const text = editor.selectionText;
    if (text !== null && e.clipboardData) {
      e.clipboardData.setData('text/plain', text);
      if (cut) editor.dispatch({ kind: 'cut' });
      return;
    }
    // 아직 못 받았거나 너무 큰 선택: 글을 받은 뒤 쓴다. 그동안 선택이 바뀌었으면 자르지 않는다.
    const { from, to } = orderedRange(sel.anchor, sel.focus);
    void backend
      .docText(docId, from, to)
      .then((t) => navigator.clipboard.writeText(t))
      .then(() => {
        if (cut && editor.selection === sel) editor.dispatch({ kind: 'cut' });
      })
      .catch(() => {});
  }

  // ---- 종이 누르기·끌기 ----
  /** 스크롤바 위가 아닌가. */
  function onPaper(e: MouseEvent, el: HTMLElement): boolean {
    if (e.button !== 0) return false;
    const r = el.getBoundingClientRect();
    const sbV = el.offsetWidth - el.clientWidth;
    const sbH = el.offsetHeight - el.clientHeight;
    return !((sbV > 0 && e.clientX > r.right - sbV) || (sbH > 0 && e.clientY > r.bottom - sbH));
  }

  function content(e: MouseEvent, el: HTMLElement): { x: number; y: number } {
    const r = el.getBoundingClientRect();
    return { x: e.clientX - r.left + el.scrollLeft, y: e.clientY - r.top + el.scrollTop };
  }

  $effect(() => {
    const el = scroller;
    if (!el) return;
    const down = (e: PointerEvent) => {
      if (!onPaper(e, el)) return;
      // 초점을 입력칸에 둔다. 조합 중이면 blur로 먼저 확정시킨 뒤 다시 준다.
      if (ime.composing) ta?.blur();
      ta?.focus({ preventScroll: true });
      const p = content(e, el);
      const i = tracker.down(p.x, p.y, e.shiftKey, places);
      if (i) editor.dispatch(i);
    };
    const move = (e: PointerEvent) => {
      const p = content(e, el);
      const i = tracker.move(p.x, p.y, places);
      if (i) editor.dispatch(i);
    };
    const up = () => tracker.up();
    // 초점·글 선택이 종이로 옮겨 가지 않게 mousedown의 기본 동작을 막는다(pointerdown을 막으면 이 사건이 오지 않는 쪽이 있다).
    const nofocus = (e: MouseEvent) => {
      if (onPaper(e, el)) e.preventDefault();
    };
    // 스크롤 상자가 직접 초점을 받으면(탭을 연 직후 등) 입력칸으로 넘긴다. PageUp/PageDown은 입력칸에서 올라와 그대로 듣는다.
    const refocus = (e: FocusEvent) => {
      if (e.target === el) ta?.focus({ preventScroll: true });
    };
    el.addEventListener('pointerdown', down);
    el.addEventListener('mousedown', nofocus);
    el.addEventListener('focusin', refocus);
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
    if (document.activeElement === document.body || document.activeElement === null || document.activeElement === el) {
      ta?.focus({ preventScroll: true });
    }
    return () => {
      el.removeEventListener('pointerdown', down);
      el.removeEventListener('mousedown', nofocus);
      el.removeEventListener('focusin', refocus);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
      tracker.up();
    };
  });
</script>

<!-- 입력칸 하나가 글쇠·입력기·클립보드를 모두 받는다. 후보 창이 커서 곁에 뜨도록 커서 자리로 옮긴다. -->
<textarea
  bind:this={ta}
  class="surface"
  aria-label="문서 편집"
  spellcheck="false"
  autocomplete="off"
  autocapitalize="off"
  wrap="off"
  rows="1"
  style:left="{box?.left ?? 0}px"
  style:top="{box?.top ?? 0}px"
  style:height="{box?.height ?? 16}px"
  style:font-size="{(box?.height ?? 16) * 0.75}px"
  onfocus={() => (focused = true)}
  onblur={() => {
    focused = false;
    feed({ t: 'blur' });
  }}
  oncompositionstart={() => feed({ t: 'compositionstart' })}
  oncompositionupdate={(e) => feed({ t: 'compositionupdate', data: e.data }, e)}
  oncompositionend={(e) => feed({ t: 'compositionend', data: e.data }, e)}
  onbeforeinput={(e) => feed({ t: 'beforeinput', inputType: e.inputType, data: e.data, isComposing: e.isComposing }, e)}
  oninput={oninput}
  onkeydown={(e) => feed({ t: 'keydown', key: e.key, keyCode: e.keyCode, isComposing: e.isComposing }, e)}
  onpaste={(e) => feed({ t: 'paste', text: clipboardText(e) }, e)}
  oncopy={(e) => onclip(e, false)}
  oncut={(e) => onclip(e, true)}
></textarea>

<style>
  .surface {
    position: absolute;
    width: 2px;
    min-height: 0;
    margin: 0;
    padding: 0;
    border: 0;
    outline: none;
    resize: none;
    overflow: hidden;
    opacity: 0;
    pointer-events: none;
    background: transparent;
    color: transparent;
    caret-color: transparent;
    line-height: 1;
    white-space: pre;
    z-index: 1;
  }
</style>
