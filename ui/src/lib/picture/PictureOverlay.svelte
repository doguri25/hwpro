<script lang="ts">
  // 골라진 그림을 종이 위에 덧그린다: 얇은 테, 손잡이 여덟, 끄는 동안 미리 보기 네모. 잠긴 그림은 점선 테와 자물쇠만.
  // 글상자는 커서가 안에 있을 때도 테와 손잡이를 보이고, 몸통이 아니라 테두리가 눌림을 받는다(안을 누르면 글을 고친다).
  // 종이 SVG는 건드리지 않는다. 덧그림 층(스크롤 내용 좌표, inset 0) 안에 둔다. 손잡이·몸통 말고는 눌림을 받지 않는다.
  import type { EditorSession } from '../edit/editor.svelte';
  import { picBox, type PagePlace } from '../edit/geometry';
  import type { PicItem } from '../protocol';
  import { HANDLES, OVERLAY_TEXT, type Handle } from './handles';
  import { BOX_EDGE, samePicRef, type PictureSession } from './pictureSession.svelte';
  import { wholeRect } from './shape';

  let {
    places,
    session,
    editor,
    edge,
    labels = OVERLAY_TEXT,
    onlost,
  }: {
    places: PagePlace[];
    session: PictureSession;
    /** 끌기를 보낼 편집 세션. 없으면 끌지 않는다(보기만 문서의 그림은 목록에서 이미 잠김이다). */
    editor: EditorSession | null;
    /** 칸 안의 그림이 갈 수 있는 왼쪽과 위의 끝(쪽 px, `cellEdge`). */
    edge?: (it: PicItem) => { left: number; top: number };
    labels?: { handles: Record<Handle, string>; crops?: Record<Handle, string>; locked: string; boxLocked?: string };
    /** 끄는 동안 문서가 바뀌어 놓은 대로 하지 못했다. */
    onlost?: () => void;
  } = $props();

  /** 손잡이 한 변(px). 종이 글이 아니라 화면 부품이라 확대와 상관없이 같은 크기다. */
  const HANDLE = 10;
  const SIDES = ['n', 'e', 's', 'w'] as const;

  let layer = $state<HTMLElement | null>(null);

  /** 잠긴 글상자는 골랐을 때만 테를 보인다. */
  const item = $derived(session.selected ?? (session.shown?.locked ? null : session.shown));
  const chosen = $derived(session.selected !== null);
  const place = $derived(item ? places.find((p) => p.page === item.page) : undefined);
  /** 테를 그릴 네모: 끄는 중이면 미리 보기 자리, 아니면 그림 자리. */
  const box = $derived.by(() => {
    if (!item) return null;
    const d = session.drag;
    return d ? picBox(places, { page: item.page, x: d.rect.left, y: d.rect.top, width: d.rect.width, height: d.rect.height }) : picBox(places, item);
  });
  const cropping = $derived(session.cropping);
  const movable = $derived(!!item && !item.locked && editor !== null && item.placement !== 'inline' && !item.inBox && !cropping && !session.plain);
  /** 비스듬히 기울인 그림의 테는 바깥 네모라 변만 따로 늘일 수 없다. 글상자 안의 그림은 자리를 옮기지 못해 왼쪽 위가 그대로인 쪽만 끈다. */
  const handles = $derived(session.reach === 'drop' ? [] : item?.inBox ? (['e', 's', 'se'] as const) : item?.shape && item.shape.angle % 90 !== 0 ? HANDLES.filter((h) => h.length === 2) : HANDLES);
  const toBox = (r: { left: number; top: number; width: number; height: number } | null) => (item && r ? picBox(places, { page: item.page, x: r.left, y: r.top, width: r.width, height: r.height }) : null);
  /** 자르는 동안 보일 원래 그림의 네모와, 끄는 동안 잘려 나갈 자리를 어둡게 할 지금 네모. */
  const whole = $derived(cropping && item ? toBox(wholeRect(item)) : null);
  const uncut = $derived(cropping && item && session.drag ? picBox(places, item) : null);

  /** 손잡이 가운데의 테 안 자리(0, 0.5, 1). */
  const AT: Record<Handle, [number, number]> = {
    nw: [0, 0], n: [0.5, 0], ne: [1, 0], e: [1, 0.5], se: [1, 1], s: [0.5, 1], sw: [0, 1], w: [0, 0.5],
  };
  const CURSOR: Record<Handle, string> = {
    nw: 'nwse-resize', n: 'ns-resize', ne: 'nesw-resize', e: 'ew-resize', se: 'nwse-resize', s: 'ns-resize', sw: 'nesw-resize', w: 'ew-resize',
  };

  /** 화면 좌표 → 골라진 그림이 놓인 쪽의 쪽 px. */
  function toPagePx(e: MouseEvent): { x: number; y: number } | null {
    if (!place || !layer) return null;
    const r = layer.getBoundingClientRect();
    return { x: (e.clientX - r.left - place.left) / place.scale, y: (e.clientY - r.top - place.top) / place.scale };
  }

  let stopDrag: (() => void) | null = null;

  function begin(e: PointerEvent, kind: 'move' | Handle) {
    if (e.button !== 0 || !editor || !place) return;
    const p = toPagePx(e);
    if (!p) return;
    e.preventDefault();
    // 커서가 든 글상자의 테두리를 눌렀다: 고른다. 손잡이를 끄는 것은 고르기가 아니다(이어 친 글쇠가 상자를 지우지 않게).
    if (kind === 'move' && item && !(session.selected && samePicRef(session.selected.at, item.at))) session.select(item.at);
    session.beginDrag(kind, p.x, p.y, editor.revision, {
      width: (place.width ?? Infinity) / place.scale,
      height: (place.height ?? Infinity) / place.scale,
      // 글상자는 칸 밖에도 놓인다.
      ...(item && !item.box && item.at.cell.length > 0 && edge?.(item)),
    });
    if (!session.drag) return;
    const ed = editor;
    const onmove = (ev: PointerEvent) => {
      const q = toPagePx(ev);
      if (q) session.dragTo(q.x, q.y);
    };
    const onup = (ev: PointerEvent) => {
      onmove(ev);
      finish();
      void session.endDrag(ed).then((done) => done || onlost?.());
    };
    const oncancel = () => {
      finish();
      session.cancelDrag();
    };
    const finish = () => {
      window.removeEventListener('pointermove', onmove);
      window.removeEventListener('pointerup', onup);
      window.removeEventListener('pointercancel', oncancel);
      stopDrag = null;
    };
    stopDrag?.();
    window.addEventListener('pointermove', onmove);
    window.addEventListener('pointerup', onup);
    window.addEventListener('pointercancel', oncancel);
    stopDrag = () => {
      finish();
      session.cancelDrag();
    };
  }

  // 내려가면 끄는 중이던 것을 버린다.
  $effect(() => () => stopDrag?.());

  /**
   * 눌림이 편집면으로 올라가 문서 커서가 움직이지 않게(pointerdown) 한다. Svelte는 이 이벤트들을 루트에서 위임해
   * 처리하므로 stopPropagation이 듣지 않는다: 요소에 직접 단다(FindOverlay `guard`와 같은 방법).
   */
  function guard(kind: 'move' | Handle) {
    return (node: HTMLElement) => {
      const down = (e: Event) => {
        e.stopPropagation();
        begin(e as PointerEvent, kind);
      };
      const keepFocus = (e: Event) => {
        e.preventDefault();
        e.stopPropagation();
      };
      node.addEventListener('pointerdown', down);
      node.addEventListener('mousedown', keepFocus);
      return () => {
        node.removeEventListener('pointerdown', down);
        node.removeEventListener('mousedown', keepFocus);
      };
    };
  }
</script>

<div class="pic-layer" bind:this={layer}>
  {#if item && box}
    {#if whole}
      <div class="pic-whole" data-testid="pic-whole" style:left="{whole.left}px" style:top="{whole.top}px" style:width="{whole.width}px" style:height="{whole.height}px"></div>
    {/if}
    {#if uncut}
      <div class="pic-uncut" style:left="{uncut.left}px" style:top="{uncut.top}px" style:width="{uncut.width}px" style:height="{uncut.height}px">
        <div class="pic-keep" style:left="{box.left - uncut.left}px" style:top="{box.top - uncut.top}px" style:width="{box.width}px" style:height="{box.height}px"></div>
      </div>
    {:else if session.drag}
      <div
        class="pic-preview"
        data-testid="pic-preview"
        style:left="{box.left}px"
        style:top="{box.top}px"
        style:width="{box.width}px"
        style:height="{box.height}px"
      ></div>
    {/if}
    <div
      class="pic-frame"
      class:locked={item.locked}
      class:movable={movable && !item.box}
      class:writing={!chosen}
      class:cropping
      data-testid="pic-frame"
      data-locked={item.locked ? 'true' : undefined}
      data-placement={item.placement}
      data-cropping={cropping ? 'true' : undefined}
      data-box={item.box ? (chosen ? 'chosen' : 'writing') : undefined}
      style:left="{box.left}px"
      style:top="{box.top}px"
      style:width="{box.width}px"
      style:height="{box.height}px"
      style:pointer-events={item.locked || item.box ? 'none' : 'auto'}
      {@attach item.box ? undefined : guard('move')}
    >
      {#if item.locked}
        <svg class="lock" viewBox="0 0 12 12" width="13" height="13" role="img" aria-label={item.box ? (labels.boxLocked ?? labels.locked) : labels.locked} focusable="false">
          <circle cx="6" cy="6" r="6" fill="var(--pic-handle)" />
          <rect x="3.4" y="5.6" width="5.2" height="3.8" rx="0.8" fill="currentColor" />
          <path d="M4.5 5.6V4.6a1.5 1.5 0 0 1 3 0v1" fill="none" stroke="currentColor" stroke-width="1" />
        </svg>
      {:else}
        {#if item.box}
          {#each SIDES as side (side)}
            <div class="pic-side {side}" class:movable data-side={side} style:--out="{BOX_EDGE.out * (place?.scale ?? 1)}px" style:--in="{BOX_EDGE.in * (place?.scale ?? 1)}px" {@attach guard('move')}></div>
          {/each}
        {/if}
        {#each handles as h (h)}
          <div
            class="pic-handle"
            class:crop={cropping}
            role="button"
            tabindex="-1"
            aria-label={(cropping && labels.crops ? labels.crops : labels.handles)[h]}
            data-handle={h}
            style:left="{AT[h][0] * box.width - HANDLE / 2}px"
            style:top="{AT[h][1] * box.height - HANDLE / 2}px"
            style:width="{HANDLE}px"
            style:height="{HANDLE}px"
            style:cursor={CURSOR[h]}
            style:pointer-events="auto"
            {@attach guard(h)}
          ></div>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .pic-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  /* 테: 2px 테마 색 + 바깥 1px 흰 띠(어두운 그림 위에서도 보인다). 그림 내용은 가리지 않는다. */
  .pic-frame {
    position: absolute;
    box-sizing: border-box;
    border: 2px solid var(--pic-edge);
    box-shadow: 0 0 0 1px var(--pic-handle);
    touch-action: none;
  }
  .pic-frame.movable, .pic-side.movable { cursor: move; }
  /* 안에서 글을 쓰는 동안은 옅게: 글보다 테가 먼저 보이지 않는다. */
  .pic-frame.writing {
    border-width: 1px;
    box-shadow: none;
  }
  .pic-side {
    position: absolute;
    pointer-events: auto;
    touch-action: none;
  }
  .pic-side.n, .pic-side.s { left: calc(-1 * var(--out)); right: calc(-1 * var(--out)); height: calc(var(--out) + var(--in)); }
  .pic-side.e, .pic-side.w { top: calc(-1 * var(--out)); bottom: calc(-1 * var(--out)); width: calc(var(--out) + var(--in)); }
  .pic-side.n { top: calc(-1 * var(--out)); }
  .pic-side.s { bottom: calc(-1 * var(--out)); }
  .pic-side.e { right: calc(-1 * var(--out)); }
  .pic-side.w { left: calc(-1 * var(--out)); }
  .pic-frame.locked {
    border: 1.5px dashed var(--pic-locked);
    box-shadow: none;
  }
  .pic-handle {
    position: absolute;
    box-sizing: border-box;
    background: var(--pic-handle);
    border: 1.5px solid var(--pic-handle-edge);
    border-radius: 2px;
    touch-action: none;
  }
  /* 자르기: 손잡이는 테 안쪽에 붙은 굵은 꺾쇠 대신 진한 네모로, 테는 점선으로 바꿔 크기 바꾸기와 가른다. */
  .pic-frame.cropping { border-style: dashed; }
  .pic-handle.crop {
    background: var(--pic-edge);
    border-color: var(--pic-handle);
    border-radius: 0;
  }
  .pic-whole {
    position: absolute;
    box-sizing: border-box;
    border: 1px dotted var(--pic-locked);
    pointer-events: none;
  }
  .pic-uncut {
    position: absolute;
    overflow: hidden;
    pointer-events: none;
  }
  .pic-keep {
    position: absolute;
    box-shadow: 0 0 0 4000px rgb(0 0 0 / 0.5);
  }
  .pic-preview {
    position: absolute;
    box-sizing: border-box;
    background: var(--pic-preview);
    pointer-events: none;
  }
  .lock {
    position: absolute;
    right: -7px;
    top: -7px;
    color: var(--pic-locked);
  }
</style>
