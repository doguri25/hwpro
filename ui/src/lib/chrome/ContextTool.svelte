<script lang="ts">
  // 고른 것 곁에 뜨는 도구 띠(내용은 모른다). 알약 모양, 탭 멈춤 하나(roving tabindex).
  // 화살표·Home·End로 옮기고 Enter/Space로 고르고 Esc로 나간다. 꺼진 항목은 aria-disabled이고 초점은 건너뛴다.
  import { nextIndex, placeTool, type Rect, type ToolItem } from './contextTool';

  let {
    anchor,
    view,
    label,
    items,
    onpick,
    onexit,
  }: {
    anchor: Rect;
    view: Rect;
    label: string;
    items: ToolItem[];
    onpick: (id: string) => void;
    onexit: () => void;
  } = $props();

  let bar = $state<HTMLElement | null>(null);
  let active = $state(0);
  let size = $state({ width: 0, height: 0 });
  /** 처음 재기 전에는 엉뚱한 자리에 번쩍이지 않게 숨긴다. */
  let measured = $state(false);

  const btnAt = (i: number) => bar?.querySelectorAll<HTMLButtonElement>('button')[i] ?? null;

  // 활성 칸은 늘 켜진 항목이어야 한다(항목이 바뀌어 꺼졌으면 첫 켜진 항목으로).
  $effect(() => {
    if (items[active]?.disabled || active >= items.length) active = nextIndex(items, -1, 'Home');
  });

  $effect(() => {
    if (!bar) return;
    const measure = () => {
      const r = bar!.getBoundingClientRect();
      if (r.width !== size.width || r.height !== size.height) size = { width: r.width, height: r.height };
      measured = true;
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(bar);
    return () => ro.disconnect();
  });

  const pos = $derived(placeTool(anchor, size, view));

  /** Tab으로 들어올 때: 활성 항목(없으면 첫 항목)으로 초점. */
  export function focusFirst(): void {
    active = nextIndex(items, -1, 'Home');
    btnAt(active)?.focus();
  }

  function move(to: number) {
    active = to;
    btnAt(to)?.focus();
  }

  function onkeydown(e: KeyboardEvent, i: number) {
    const k = e.key;
    if (k === 'ArrowLeft' || k === 'ArrowRight' || k === 'Home' || k === 'End') {
      e.preventDefault();
      move(nextIndex(items, i, k));
    } else if (k === 'Enter' || k === ' ') {
      e.preventDefault();
      pick(i);
    } else if (k === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onexit();
    }
  }

  function pick(i: number) {
    const it = items[i];
    if (!it || it.disabled) return;
    onpick(it.id);
  }

  /**
   * 눌림이 편집면으로 올라가 문서 커서·그림 고르기가 바뀌지 않게(pointerdown) 한다.
   * Svelte는 이 이벤트들을 루트에서 위임하므로 요소에 직접 단다(FindOverlay `guard`와 같은 방법).
   */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => e.stopPropagation();
    node.addEventListener('pointerdown', stop);
    return () => node.removeEventListener('pointerdown', stop);
  }
</script>

<div
  class="tool glass"
  class:below={pos.below}
  role="toolbar"
  aria-label={label}
  aria-orientation="horizontal"
  data-testid="context-tool"
  bind:this={bar}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  style:visibility={measured ? 'visible' : 'hidden'}
  {@attach guard}
>
  {#each items as it, i (it.id)}
    <button
      type="button"
      class="item"
      class:danger={it.danger}
      class:on={it.pressed}
      tabindex={i === active ? 0 : -1}
      aria-pressed={it.pressed === undefined ? undefined : it.pressed}
      aria-disabled={it.disabled ? 'true' : undefined}
      data-id={it.id}
      onkeydown={(e) => onkeydown(e, i)}
      onfocus={() => (active = i)}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => pick(i)}
    >{it.label}</button>
  {/each}
</div>

<style>
  .tool {
    position: absolute;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px;
    border-radius: 18px;
    white-space: nowrap;
    --warn: #ffb02e;
  }
  :global([data-theme='holo']) .tool { --warn: #c2410c; }
  .item {
    height: 28px;
    padding: 0 12px;
    border: 0;
    border-radius: 14px;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    line-height: 28px;
    letter-spacing: -0.1px;
    transition: background 0.15s;
  }
  .item:hover { background: color-mix(in srgb, var(--text) 10%, transparent); }
  .item.on {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--accent);
    font-weight: 700;
  }
  .item.danger { color: var(--warn); }
  .item[aria-disabled='true'] { opacity: 0.45; cursor: default; }
  .item[aria-disabled='true']:hover { background: transparent; }
  .item:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  @media (prefers-reduced-motion: reduce) { .item { transition: none; } }
  :global([data-effects='plain']) .item,
  :global([data-effects='calm']) .item { transition: none; }
</style>
