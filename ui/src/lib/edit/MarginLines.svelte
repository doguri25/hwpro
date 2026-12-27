<script lang="ts">
  // 여백 금: 본문 상자의 네 변. 변의 바깥쪽 8px 띠에 포인터가 오면 빛 금이 떠오르고, 끌면 그 여백이 바뀐다. 본문 안쪽은 받지 않는다.
  // 끄는 동안에는 금과 딱지만 움직이고 놓을 때 한 번 보낸다(PageSetupSession). Esc·포인터 취소·제자리는 아무것도 바꾸지 않는다.
  import type { Rect } from '../chrome/contextTool';
  import { HU_PER_PX, type PageSetup } from '../protocol';
  import type { PagePlace } from './geometry';
  import { SIDES, bodyWith, dragMargin, marginKey, mmText, withMargin, type PageVals, type Side } from './pageSetup';
  import type { PageSetupSession } from './pageSetupSession.svelte';
  import { SIDE_NAMES } from './pageSetupText';

  let {
    places,
    pages,
    session,
    view,
    all = false,
  }: {
    places: PagePlace[];
    /** 금을 둘 쪽들. */
    pages: readonly number[];
    session: PageSetupSession;
    view: Rect;
    /** 네 변을 모두 옅게 보인다(`/용지` 판이 열려 있다). 그 판이 다루는 구역의 쪽만. */
    all?: boolean;
  } = $props();

  /** 변 바깥쪽으로 잡히는 띠의 너비(화면 px). */
  const BAND = 8;
  /** 금과 딱지 사이, 딱지의 어림 너비. */
  const TAG_GAP = 12;
  const TAG_WIDTH = 96;

  let layer = $state<HTMLElement | null>(null);
  /** 포인터가 놓인 변. */
  let over = $state<string | null>(null);
  let drag = $state.raw<{ id: string; side: Side; setup: PageSetup; from: PageVals; key: Side; value: number; x: number; y: number } | null>(null);

  const edges = $derived.by(() => {
    const out: { id: string; page: number; side: Side; setup: PageSetup; faint: boolean; grip: Rect; line: Rect; full: Rect }[] = [];
    for (const page of pages) {
      const s = session.at(page);
      const p = places.find((q) => q.page === page);
      if (!s || !p || s.locked) continue;
      const v = session.vals(s);
      const b = bodyWith(s, drag && drag.setup.section === s.section ? withMargin(drag.from, drag.key, drag.value) : v);
      if (!b) continue;
      const [l, t, w, h] = [p.left + b.x * p.scale, p.top + b.y * p.scale, b.width * p.scale, b.height * p.scale];
      const [pw, ph] = [p.width ?? 0, p.height ?? 0];
      const faint = all && s.section === session.panel?.section;
      const grips: Record<Side, Rect> = {
        left: { left: l - BAND, top: t, width: BAND, height: h },
        right: { left: l + w, top: t, width: BAND, height: h },
        top: { left: l, top: t - BAND, width: w, height: BAND },
        bottom: { left: l, top: t + h, width: w, height: BAND },
      };
      for (const side of SIDES) {
        // 금은 글에 닿지 않게 변의 바깥쪽에 붙는다.
        const x = side === 'left' ? l - 2 : l + w;
        const y = side === 'top' ? t - 2 : t + h;
        const upright = side === 'left' || side === 'right';
        out.push({
          id: `${page}:${side}`, page, side, setup: s, faint, grip: grips[side],
          line: upright ? { left: x, top: t, width: 2, height: h } : { left: l, top: y, width: w, height: 2 },
          full: upright ? { left: x, top: p.top, width: 2, height: ph } : { left: p.left, top: y, width: pw, height: 2 },
        });
      }
    }
    return out;
  });
  const active = $derived(drag?.id ?? over);

  /** 딱지: 금 바깥쪽 곁, 포인터 높이. 바깥에 자리가 없으면 안쪽. */
  const tag = $derived.by(() => {
    const d = drag;
    const line = d && edges.find((e) => e.id === d.id)?.line;
    if (!d || !line) return null;
    const text = `${SIDE_NAMES[d.side]} ${mmText(d.value)}mm`;
    if (d.side === 'top') return { text, left: d.x, top: line.top - TAG_GAP, dx: -50, dy: -100 };
    if (d.side === 'bottom') return { text, left: d.x, top: line.top + 2 + TAG_GAP, dx: -50, dy: 0 };
    const toLeft = d.side === 'left' ? line.left - TAG_GAP - TAG_WIDTH > view.left : line.left + TAG_GAP + TAG_WIDTH > view.left + view.width;
    return { text, left: toLeft ? line.left - TAG_GAP : line.left + 2 + TAG_GAP, top: d.y, dx: toLeft ? -100 : 0, dy: -50 };
  });

  let stop: (() => void) | null = null;
  // 끄던 변이 없어지면(문서가 바뀜, 한글을 치기 시작함) 끌기를 버린다. 내려갈 때도.
  $effect(() => {
    if (drag && !edges.some((e) => e.id === drag?.id)) stop?.();
  });
  $effect(() => () => stop?.());
  // 포인터 밑에서 없어진 띠는 나갔다고 알리지 않는다: 다시 생겼을 때 포인터 없이 켜져 있지 않게.
  $effect(() => {
    if (over !== null && !edges.some((e) => e.id === over)) over = null;
  });

  function begin(e: PointerEvent, node: HTMLElement, id: string): void {
    const edge = edges.find((x) => x.id === id);
    const p = edge && places.find((q) => q.page === edge.page);
    const r = layer?.getBoundingClientRect();
    if (e.button !== 0 || !edge || !p || !r) return;
    stop?.();
    const { side, setup } = edge;
    const from = session.vals(setup);
    const key = marginKey(side, setup.mirrored);
    const upright = side === 'left' || side === 'right';
    const inward = side === 'left' || side === 'top' ? 1 : -1;
    const start = upright ? e.clientX : e.clientY;
    let last = start;
    const move = (at: { clientX: number; clientY: number } | null, fine: boolean) => {
      if (at) last = upright ? at.clientX : at.clientY;
      const delta = (inward * (last - start) * HU_PER_PX) / p.scale;
      const [x, y] = at ? [at.clientX - r.left, at.clientY - r.top] : [drag?.x ?? 0, drag?.y ?? 0];
      drag = { id, side, setup, from, key, value: dragMargin(from, key, delta, fine), x, y };
    };
    const onmove = (ev: PointerEvent) => move(ev, ev.altKey);
    const onup = (ev: PointerEvent) => {
      move(ev, ev.altKey);
      const value = drag?.value ?? from.margins[key];
      finish();
      session.choose(setup, withMargin(from, key, value), setup.wide);
    };
    // Alt는 누른 채로도, 눌렀다 떼도 바로 듣는다. Esc는 끌기만 그만둔다(판은 그대로 열려 있다).
    const onkey = (ev: KeyboardEvent) => {
      if (ev.key === 'Alt') move(null, ev.type === 'keydown');
      else if (ev.type === 'keydown' && ev.key === 'Escape') finish();
      else return;
      ev.preventDefault();
      ev.stopPropagation();
    };
    const finish = () => {
      window.removeEventListener('pointermove', onmove);
      window.removeEventListener('pointerup', onup);
      window.removeEventListener('pointercancel', finish);
      window.removeEventListener('keydown', onkey, true);
      window.removeEventListener('keyup', onkey, true);
      drag = null;
      stop = null;
    };
    window.addEventListener('pointermove', onmove);
    window.addEventListener('pointerup', onup);
    window.addEventListener('pointercancel', finish);
    window.addEventListener('keydown', onkey, true);
    window.addEventListener('keyup', onkey, true);
    stop = finish;
    // 끄는 동안 포인터가 띠를 벗어나도 커서 모양을 지킨다.
    try {
      node.setPointerCapture(e.pointerId);
    } catch {
      // 잡지 못해도 창의 리스너가 따라간다.
    }
    move(e, e.altKey);
  }

  /** 눌림이 편집면으로 올라가지 않게 요소에 직접 단다(TableOverlay `guard`와 같은 까닭). 초점은 있던 곳에 둔다. */
  function guard(id: string) {
    return (node: HTMLElement) => {
      const down = (e: PointerEvent) => {
        e.preventDefault();
        e.stopPropagation();
        begin(e, node, id);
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

<div class="layer" bind:this={layer}>
  {#each edges as e (e.id)}
    {@const on = active === e.id}
    {@const box = on ? e.full : e.line}
    {@const upright = e.side === 'left' || e.side === 'right'}
    <div
      class="line"
      class:upright
      class:faint={e.faint}
      class:on
      data-testid="margin-line"
      data-page={e.page}
      data-side={e.side}
      data-on={on || undefined}
      style:left="{box.left}px"
      style:top="{box.top}px"
      style:width="{box.width}px"
      style:height="{box.height}px"
    ></div>
    <!-- 글쇠로는 `/용지` 판에서 바꾼다. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="grip"
      class:upright
      data-margin-grip
      data-testid="margin-grip"
      data-page={e.page}
      data-side={e.side}
      style:left="{e.grip.left}px"
      style:top="{e.grip.top}px"
      style:width="{e.grip.width}px"
      style:height="{e.grip.height}px"
      onpointerenter={(ev) => (over = ev.buttons === 0 ? e.id : over)}
      onpointerleave={() => (over = over === e.id ? null : over)}
      {@attach guard(e.id)}
    ></div>
  {/each}
  {#if tag}
    <div data-floats class="tag glass" data-testid="margin-tag" style:left="{tag.left}px" style:top="{tag.top}px" style:transform="translate({tag.dx}%, {tag.dy}%)">{tag.text}</div>
  {/if}
</div>

<style>
  .layer { position: absolute; inset: 0; pointer-events: none; }
  .grip { position: absolute; pointer-events: auto; touch-action: none; cursor: ns-resize; }
  .grip.upright { cursor: ew-resize; }
  /* 빛 금: 종이는 어느 테마에서나 희므로 가운데는 짙은 강조색, 양 끝은 테마의 빛깔이다. */
  .line {
    --way: to right;
    position: absolute;
    border-radius: 2px;
    opacity: 0;
    background: linear-gradient(var(--way), var(--grad-first), var(--pic-edge), var(--grad-last), var(--pic-edge), var(--grad-first)) 0 0 / 200% 100%;
    transition: opacity 0.15s;
  }
  .line.upright { --way: to bottom; background-size: 100% 200%; }
  .line.faint { opacity: 0.45; }
  .line.on {
    opacity: 1;
    box-shadow: 0 0 10px 1px color-mix(in srgb, var(--grad-first) 65%, transparent), 0 0 3px color-mix(in srgb, var(--grad-last) 80%, transparent);
    animation: flow-x 3s linear infinite;
  }
  .line.on.upright { animation-name: flow-y; }
  @keyframes flow-x { to { background-position: -200% 0; } }
  @keyframes flow-y { to { background-position: 0 -200%; } }
  /* 옅은 금의 가운데 손잡이: 끌 수 있다는 표시. */
  .line.faint::after {
    content: '';
    position: absolute;
    left: 50%;
    top: 50%;
    width: 34px;
    height: 4px;
    border-radius: 2px;
    background: var(--pic-edge);
    transform: translate(-50%, -50%);
  }
  .line.faint.upright::after { width: 4px; height: 34px; }
  .tag {
    position: absolute;
    z-index: 7;
    padding: 5px 11px;
    border-radius: 14px;
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  @media (prefers-reduced-motion: reduce) { .line { transition: none; } .line.on { animation: none; } }
  :global([data-effects='plain']) .line.on { box-shadow: none; }
</style>
