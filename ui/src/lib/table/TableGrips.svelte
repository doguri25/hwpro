<script lang="ts" module>
  export const GRIP_TEXT = { move: '표 옮기기', size: '표 크기 바꾸기' } as const;
</script>

<script lang="ts">
  // 다루는 표의 손잡이 둘: 왼쪽 위의 옮기기와 오른쪽 아래의 크기. 끄는 동안 표의 테두리나 놓일 곳의 선을 보이고, 놓으면 명령 하나와 누를 때의 표
  // 목록을 `ondrop`에 넘긴다. Esc면 그만둔다. 종이 SVG는 건드리지 않는다.
  import { toScreen, type PagePlace } from '../edit/geometry';
  import type { TableItem } from '../protocol';
  import { mmText, type Listed } from './lineDrag';
  import { floats, moveCmd, shift, sizeCmd, sized, type DropSpot, type SeatCmd } from './seatDrag';

  let {
    places,
    parts,
    listed,
    spotAt,
    ondrop,
  }: {
    places: PagePlace[];
    /** 표의 쪽 조각들(앞쪽부터). */
    parts: readonly TableItem[];
    listed: () => Listed;
    /** 그 점(쪽 px)에 놓으면 들어갈 문단 사이. */
    spotAt: (page: number, x: number, y: number) => Promise<DropSpot | null>;
    ondrop: (cmd: SeatCmd, was: Listed) => void;
  } = $props();

  let layer = $state<HTMLElement | null>(null);
  const placeOf = (page: number) => places.find((p) => p.page === page);

  /** 손잡이의 자리(화면 px). 표의 첫 조각과 마지막 조각이 배치된 쪽에 있을 때만 있다. */
  const GRIP = 18;
  const moveAt = $derived.by(() => {
    const t = parts[0];
    const p = t && t.depth === 0 ? placeOf(t.page) : undefined;
    if (!t || !p) return null;
    const s = toScreen(p, t.x, t.y);
    return { left: Math.max(p.left, s.x - GRIP - 4), top: s.y };
  });
  const sizeAt = $derived.by(() => {
    const t = parts[parts.length - 1];
    const p = t ? placeOf(t.page) : undefined;
    return t && p ? toScreen(p, t.x + t.w, t.y + t.h) : null;
  });

  interface Ghost {
    page: number;
    x: number;
    y: number;
    w: number;
    h: number;
    label?: string;
  }
  let ghost = $state<Ghost | null>(null);
  let spot = $state<DropSpot | null>(null);

  const frame = $derived.by(() => {
    const p = ghost && placeOf(ghost.page);
    if (!ghost || !p) return null;
    const s = toScreen(p, ghost.x, ghost.y);
    return { left: s.x, top: s.y, width: ghost.w * p.scale, height: ghost.h * p.scale, label: ghost.label };
  });
  const line = $derived.by(() => {
    const p = spot && placeOf(spot.page);
    if (!spot || !p) return null;
    const s = toScreen(p, spot.x, spot.y);
    return { left: s.x, top: s.y, width: spot.w * p.scale };
  });

  /** 화면의 점이 놓인 쪽과 쪽 px. 쪽 사이나 바깥이면 가장 가까운 쪽이다. */
  function under(e: MouseEvent): { page: number; x: number; y: number } | null {
    if (!layer || places.length === 0) return null;
    const r = layer.getBoundingClientRect();
    const [x, y] = [e.clientX - r.left, e.clientY - r.top];
    const away = (p: PagePlace) => {
      const [w, h] = [p.width ?? 0, p.height ?? 0];
      return Math.hypot(Math.max(p.left - x, 0, x - p.left - w), Math.max(p.top - y, 0, y - p.top - h));
    };
    const p = places.reduce((a, b) => (away(b) < away(a) ? b : a));
    return { page: p.page, x: (x - p.left) / p.scale, y: (y - p.top) / p.scale };
  }

  let stop: (() => void) | null = null;
  // 내려가면 끄는 중이던 것을 버린다.
  $effect(() => () => stop?.());

  /** 끄는 동안 `move`를, 놓으면 `drop`을 부른다. `drop`은 놓을 자리를 묻느라 늦을 수 있다. */
  function follow(e: PointerEvent, move: (ev: MouseEvent) => void, drop: (ev: MouseEvent) => SeatCmd | null | Promise<SeatCmd | null>) {
    if (e.button !== 0) return;
    e.preventDefault();
    stop?.();
    const was = listed();
    let on = true;
    const release = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', onup);
      window.removeEventListener('pointercancel', finish);
      window.removeEventListener('keydown', onkey, true);
    };
    const finish = () => {
      release();
      on = false;
      ghost = null;
      spot = null;
      stop = null;
    };
    const onup = async (ev: MouseEvent) => {
      release();
      move(ev);
      const cmd = await drop(ev);
      if (!on) return;
      finish();
      if (cmd) ondrop(cmd, was);
    };
    const onkey = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape') return;
      ev.preventDefault();
      ev.stopPropagation();
      finish();
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', onup);
    window.addEventListener('pointercancel', finish);
    window.addEventListener('keydown', onkey, true);
    stop = finish;
  }

  function beginMove(e: PointerEvent) {
    const t = parts[0];
    const from = under(e);
    if (!t || !from) return;
    const box = placeOf(t.page);
    const page = { width: (box?.width ?? Infinity) / (box?.scale ?? 1), height: (box?.height ?? Infinity) / (box?.scale ?? 1) };
    const start = { x: from.x, y: from.y };
    let by = { dx: 0, dy: 0 };
    /** 마지막으로 물은 점. 물음은 하나씩만 보내고, 그동안 움직였으면 마지막 점을 다시 묻는다. */
    let asked: { page: number; x: number; y: number } | null = null;
    let asking: Promise<void> | null = null;
    let live = true;
    const ask = async () => {
      while (asked && live) {
        const at = asked;
        asked = null;
        const s = await spotAt(at.page, at.x, at.y);
        if (live && !floats(t, at.page)) spot = s;
      }
      asking = null;
    };
    let at = from;
    let moved = false;
    const move = (ev: MouseEvent) => {
      const q = under(ev);
      if (!q) return;
      at = q;
      moved ||= Math.abs(q.x - start.x) + Math.abs(q.y - start.y) >= 3 || q.page !== from.page;
      if (!moved) return;
      const free = floats(t, q.page);
      by = q.page === t.page ? shift(t, q.x - start.x, q.y - start.y, page) : { dx: 0, dy: 0 };
      ghost = free || by.dx !== 0 ? { page: t.page, x: t.x + by.dx, y: t.y + by.dy, w: t.w, h: t.h } : null;
      if (free) {
        spot = null;
        return;
      }
      asked = q;
      asking ??= ask();
    };
    follow(e, move, async () => {
      await asking;
      live = false;
      return moved ? moveCmd(t, at.page, by, spot) : null;
    });
  }

  function beginSize(e: PointerEvent) {
    const t = parts[parts.length - 1];
    const from = under(e);
    if (!t || !from) return;
    const tall = parts.length === 1;
    let to = { w: t.w, h: t.h };
    const move = (ev: MouseEvent) => {
      const p = placeOf(t.page);
      const r = layer?.getBoundingClientRect();
      if (!p || !r) return;
      const x = (ev.clientX - r.left - p.left) / p.scale;
      const y = (ev.clientY - r.top - p.top) / p.scale;
      to = sized(t, x - from.x, from.page === t.page ? y - from.y : 0, tall);
      ghost = { page: t.page, x: t.x, y: t.y, ...to, label: tall ? `${mmText(to.w)} × ${mmText(to.h)}` : mmText(to.w) };
    };
    follow(e, move, () => sizeCmd(t, to));
  }

  /** 눌림이 편집면으로 올라가지 않게 요소에 직접 단다(TableOverlay `guard`와 같은 까닭). */
  function guard(start: (e: PointerEvent) => void) {
    return (node: HTMLElement) => {
      const down = (e: Event) => {
        e.stopPropagation();
        start(e as PointerEvent);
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

<div class="grips" bind:this={layer}>
  {#if frame}
    <div class="ghost" data-testid="table-ghost" style:left="{frame.left}px" style:top="{frame.top}px" style:width="{frame.width}px" style:height="{frame.height}px">
      {#if frame.label}<span class="label" data-testid="table-size-label">{frame.label}</span>{/if}
    </div>
  {/if}
  {#if line}
    <div class="drop" data-testid="table-drop-line" style:left="{line.left}px" style:top="{line.top}px" style:width="{line.width}px"></div>
  {/if}
  {#if moveAt}
    <div
      class="grip move"
      role="button"
      tabindex="-1"
      aria-label={GRIP_TEXT.move}
      title={GRIP_TEXT.move}
      data-testid="table-grip-move"
      style:left="{moveAt.left}px"
      style:top="{moveAt.top}px"
      {@attach guard(beginMove)}
    >
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">
        <path d="M8 1.5v13M1.5 8h13M8 1.5 6 3.5M8 1.5l2 2M8 14.5l-2-2M8 14.5l2-2M1.5 8l2-2M1.5 8l2 2M14.5 8l-2-2M14.5 8l-2 2" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </div>
  {/if}
  {#if sizeAt}
    <div
      class="grip size"
      role="button"
      tabindex="-1"
      aria-label={GRIP_TEXT.size}
      title={GRIP_TEXT.size}
      data-testid="table-grip-size"
      style:left="{sizeAt.x}px"
      style:top="{sizeAt.y}px"
      {@attach guard(beginSize)}
    ></div>
  {/if}
</div>

<style>
  .grips {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  .grip {
    position: absolute;
    box-sizing: border-box;
    pointer-events: auto;
    touch-action: none;
    background: var(--pic-handle, #fff);
    border: 1px solid var(--pic-handle-edge, #1a5cff);
    border-radius: 3px;
    color: var(--pic-handle-edge, #1a5cff);
  }
  .move {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    cursor: move;
  }
  .size {
    width: 10px;
    height: 10px;
    transform: translate(-2px, -2px);
    cursor: nwse-resize;
  }
  .ghost {
    position: absolute;
    box-sizing: border-box;
    border: 1.5px dashed var(--pic-edge, #1a5cff);
  }
  .drop {
    position: absolute;
    height: 0;
    border-top: 2.5px solid var(--pic-edge, #1a5cff);
    transform: translateY(-1px);
  }
  .label {
    position: absolute;
    right: 0;
    bottom: calc(100% + 4px);
    padding: 1px 6px;
    border-radius: 4px;
    font-size: 11px;
    line-height: 16px;
    white-space: nowrap;
    color: var(--pic-handle, #fff);
    background: var(--pic-edge, #1a5cff);
  }
</style>
