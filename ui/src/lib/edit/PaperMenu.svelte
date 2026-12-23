<script lang="ts">
  // 종이의 오른쪽 단추 메뉴: 잘라내기·복사·붙여넣기·모두 고르기. 모양은 도구 띠(ContextTool) 그대로다.
  // 뜬 동안에도 초점은 편집면에 남아(글쇠로 열었을 때만 띠로 간다) 바로 칠 수 있다. 타자·커서 이동·다른 곳 누르기·
  // 굴리기·탭 바꾸기·창 초점 잃기·Esc에 조용히 사라진다.
  import { flushSync, tick, untrack } from 'svelte';
  import ContextTool from '../chrome/ContextTool.svelte';
  import type { Rect, ToolItem } from '../chrome/contextTool';
  import { keysFor } from '../keys';
  import { clipRead, clipWrite } from '../native';
  import type { PictureSession } from '../picture/pictureSession.svelte';
  import type { Backend, DocId, MarginKind } from '../protocol';
  import type { TableSession } from '../table/tableSession.svelte';
  import { inTime, normalizeNewlines } from './clipboard';
  import type { EditorSession } from './editor.svelte';
  import type EditSurface from './EditSurface.svelte';
  import { caretBox, toPage, type PagePlace } from './geometry';
  import { inSelection, isMenuKey, paperMenuItems } from './paperMenu';
  import { PAPER_MENU_TEXT } from './paperMenuText';

  let {
    editor,
    docId,
    backend,
    places,
    scroller,
    view,
    surface,
    isMac,
    enabled = true,
    blocked = false,
    pictures = null,
    tables = null,
    zones = null,
    say,
    onopen,
    open = $bindable(false),
  }: {
    /** 편집할 수 없는 문서면 null(항목이 모두 꺼진다). */
    editor: EditorSession | null;
    docId: DocId;
    backend: Pick<Backend, 'docHit'>;
    places: PagePlace[];
    scroller: HTMLElement | undefined;
    /** 보이는 영역(스크롤 내용 px). */
    view: Rect;
    surface: () => ReturnType<typeof EditSurface> | undefined;
    isMac: boolean;
    /** 모두 보기처럼 편집면이 없는 때는 false. */
    enabled?: boolean;
    /** 종이를 막는 것(기록 부채·AI 카드)이 떠 있다. */
    blocked?: boolean;
    pictures?: PictureSession | null;
    tables?: TableSession | null;
    zones?: { at: (page: number, y: number) => MarginKind | null } | null;
    say: (msg: string) => void;
    /** 열 때 다른 판을 걷는다. */
    onopen?: () => void;
    /** 메뉴가 떠 있다(다른 도구 띠를 숨긴다). */
    open?: boolean;
  } = $props();

  interface Shown {
    anchor: Rect;
    items: ToolItem[];
    /** 뜬 때의 커서·선택·수정 번호·머리말·고른 칸·스크롤. 달라지면 거둔다. */
    caret: unknown;
    selection: unknown;
    revision: number;
    zone: unknown;
    cells: unknown;
    top: number;
    left: number;
  }

  let menu = $state.raw<Shown | null>(null);
  let box = $state<HTMLDivElement>();
  let tool = $state<ReturnType<typeof ContextTool>>();
  /** 여는 중이거나 떠 있는 메뉴의 번호. 거두면 바뀐다. */
  let seq = 0;
  /** 줄이 비기를 기다리며 여는 중. */
  let pending = false;

  const inside = (t: EventTarget | null): boolean => t instanceof Node && !!box?.contains(t);

  /** 거둔다. 초점이 띠 안에 있었거나 `refocus`면 편집면으로 돌린다. */
  function close(refocus = false): void {
    seq++;
    pending = false;
    const had = inside(document.activeElement);
    if (had || refocus) surface()?.focusInput();
    menu = null;
  }

  /** `before`와 커서 일(`editor.idle`)이 끝난 뒤에 띄운다. 그 사이 다른 일이 있었으면 띄우지 않는다. */
  async function show(anchor: () => Rect, keyboard: boolean, before?: Promise<void>): Promise<void> {
    const my = ++seq;
    pending = true;
    menu = null;
    onopen?.();
    await before;
    await editor?.idle();
    await tick();
    if (my !== seq || !scroller || blocked || !enabled) return;
    pending = false;
    menu = {
      anchor: anchor(),
      items: paperMenuItems({ editable: editor !== null, hasSelection: !!editor?.hasSelection || !!tables?.selection, draft: editor?.zone?.exists === false }),
      caret: editor?.caret,
      selection: editor?.selection,
      revision: editor?.revision ?? 0,
      zone: editor?.zone,
      cells: tables?.selection,
      top: scroller.scrollTop,
      left: scroller.scrollLeft,
    };
    if (!keyboard) return;
    await tick();
    if (my !== seq) return;
    flushSync();
    tool?.focusFirst();
  }

  /** 글쇠로 열기: 커서 곁(커서가 화면 밖이면 보이는 영역 안으로 당긴다). */
  function openByKeyboard(): void {
    if (pending || menu || blocked || !enabled) return;
    surface()?.commitComposition(true);
    pictures?.select(null);
    void show(() => {
      const r = editor?.caretRect;
      const c = r ? caretBox(places, r) : null;
      const top = c?.top ?? view.top + view.height / 3;
      const height = c?.height ?? 0;
      return {
        left: c?.left ?? view.left + view.width / 2,
        top: Math.min(Math.max(top, view.top), view.top + view.height - height),
        width: 0,
        height,
      };
    }, true);
  }

  /** 오른쪽으로 누른 점: 고른 글이나 고른 칸 안이면 그대로, 밖이면 커서를 옮긴다(글상자가 없는 여백과 종이 밖은 그대로). */
  function openAt(e: MouseEvent, el: HTMLElement): void {
    const r = el.getBoundingClientRect();
    // 스크롤바 위는 종이가 아니다.
    if ((el.offsetWidth > el.clientWidth && e.clientX > r.left + el.clientWidth) || (el.offsetHeight > el.clientHeight && e.clientY > r.top + el.clientHeight)) return;
    const x = e.clientX - r.left + el.scrollLeft;
    const y = e.clientY - r.top + el.scrollTop;
    const at = toPage(places, x, y);
    const pl = at ? places.find((p) => p.page === at.page) : undefined;
    const onPage = !!pl && x >= pl.left && x <= pl.left + (pl.width ?? Infinity) && y >= pl.top && y <= pl.top + (pl.height ?? Infinity);
    const margin = onPage && at ? (zones?.at(at.page, at.y) ?? null) : null;
    const within = margin !== null && editor?.zoneKind === margin;
    // 그림은 지금과 같게 둔다.
    if (onPage && at && !within && pictures?.pick(at.page, at.x, at.y)) return;
    const s = surface();
    s?.commitComposition(true);
    pictures?.select(null);
    const cells = (tables?.boxes() ?? []).map((b) => ({ page: b.page, x: b.x, y: b.y, width: b.w, height: b.h }));
    const kept = (!!editor?.hasSelection && inSelection(places, editor.selection?.rects ?? [], x, y)) || inSelection(places, cells, x, y);
    let asked: Promise<void> | undefined;
    if (!kept && s && editor && onPage && at) {
      if (margin === null || within) {
        tables?.clear();
        s.moveFromMenu({ kind: 'place', ...at, extend: false, ...(margin ? { zone: margin } : {}) });
      } else asked = intoBox(s, at);
    }
    void show(() => ({ left: x, top: y, width: 0, height: 0 }), false, asked);
  }

  /** 여백에 놓인 글상자를 눌렀으면 그 안에 커서를 놓는다. 그사이 메뉴를 거두었으면 두지 않는다. */
  async function intoBox(s: NonNullable<ReturnType<typeof surface>>, at: { page: number; x: number; y: number }): Promise<void> {
    const hit = await backend.docHit(docId, at.page, at.x, at.y).catch(() => null);
    if (hit?.zone !== 'textBox' || !pending) return;
    tables?.clear();
    s.moveFromMenu({ kind: 'place', ...at, extend: false });
  }

  function pick(id: string): void {
    const s = surface();
    close(true);
    if (!s) return;
    if (id === 'selectAll') s.moveFromMenu({ kind: 'selectAll' });
    else if (id === 'copy' || id === 'cut') {
      const failed = () => say(PAPER_MENU_TEXT.copyFailed);
      void s.copyFromMenu(id === 'cut', clipWrite).then((ok) => ok || failed(), failed);
    } else if (id === 'paste') {
      const none = () => {
        say(keysFor(PAPER_MENU_TEXT.noText, isMac));
        return '';
      };
      s.pasteFromMenu(() => inTime(clipRead()).then((t) => (t ? normalizeNewlines(t) : none()), none));
    }
  }

  $effect(() => {
    const el = scroller;
    if (!el) return;
    const context = (e: MouseEvent) => {
      const t = e.target;
      if (!(t instanceof Element) || !enabled || blocked) return;
      // 글쇠로 온 사건(대상이 편집면).
      if (t instanceof HTMLTextAreaElement && t.classList.contains('surface')) {
        e.preventDefault();
        return openByKeyboard();
      }
      // 다른 도구·판·단추, 그림·표 테두리는 지금과 같게 둔다.
      if (t.closest('[role="toolbar"], [role="dialog"], input, select, textarea, button, [data-fan-handle], .table-line-handle, .pic-frame, .pic-handle')) return;
      e.preventDefault();
      openAt(e, el);
    };
    // 창에서 먼저 듣는다: 편집면보다 앞서야 Esc·Shift+F10이 문서로 가지 않는다.
    const key = (e: KeyboardEvent) => {
      if (['Shift', 'Control', 'Alt', 'Meta', 'CapsLock'].includes(e.key)) return;
      if (isMenuKey(e) && enabled && !blocked && el.contains(document.activeElement)) {
        e.preventDefault();
        e.stopPropagation();
        openByKeyboard();
        return;
      }
      if (!menu && !pending) return;
      if (inside(e.target)) {
        // 띠가 받는 글쇠는 그대로 둔다. 그 밖의 글쇠는 거두고 편집면이 받는다.
        if (['ArrowLeft', 'ArrowRight', 'Home', 'End', 'Enter', ' ', 'Escape'].includes(e.key)) return;
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') return e.preventDefault();
        if (e.key === 'Tab') e.preventDefault();
        return close(true);
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
      }
      close();
    };
    const away = (e: Event) => {
      if ((menu || pending) && !inside(e.target)) close();
    };
    const scrolled = () => {
      if (menu && (el.scrollTop !== menu.top || el.scrollLeft !== menu.left)) close();
    };
    const blur = () => close();
    el.addEventListener('contextmenu', context);
    el.addEventListener('scroll', scrolled);
    window.addEventListener('keydown', key, true);
    window.addEventListener('pointerdown', away, true);
    window.addEventListener('wheel', away, true);
    window.addEventListener('beforeinput', away, true);
    window.addEventListener('compositionstart', away, true);
    window.addEventListener('blur', blur);
    return () => {
      el.removeEventListener('contextmenu', context);
      el.removeEventListener('scroll', scrolled);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('pointerdown', away, true);
      window.removeEventListener('wheel', away, true);
      window.removeEventListener('beforeinput', away, true);
      window.removeEventListener('compositionstart', away, true);
      window.removeEventListener('blur', blur);
    };
  });

  // 탭을 바꾸거나 편집 세션이 바뀌거나 종이를 막는 것이 뜨면 거둔다.
  $effect(() => {
    void [docId, editor, blocked, enabled];
    untrack(() => close());
  });
  // 커서·선택·문서가 달라지면 거둔다.
  $effect(() => {
    const m = menu;
    if (m && (editor?.caret !== m.caret || editor?.selection !== m.selection || (editor?.revision ?? 0) !== m.revision || editor?.zone !== m.zone || tables?.selection !== m.cells)) untrack(() => close());
  });
  $effect(() => {
    open = menu !== null;
  });
</script>

{#if menu}
  <div bind:this={box} style:display="contents">
    <ContextTool bind:this={tool} anchor={menu?.anchor ?? view} {view} label={PAPER_MENU_TEXT.label} items={menu?.items ?? []} keepFocus onpick={pick} onexit={() => close(true)} />
  </div>
{/if}
