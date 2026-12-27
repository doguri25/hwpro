<script lang="ts">
  // 고른 것 곁에 뜨는 도구 띠(내용은 모른다). 알약 모양, 탭 멈춤 하나(roving tabindex).
  // 화살표·Home·End로 옮기고 Enter/Space로 고르고 Esc로 나간다. 꺼진 항목은 aria-disabled이고 초점은 건너뛴다.
  // 둘째 줄(`sub`)이 있으면 ↓로 들어가고 ↑로 돌아온다. `keepFocus`면 눌러도 편집면의 초점·선택을 지킨다.
  import { nextIndex, nextIndex2, placeTool, type Rect, type ToolItem } from './contextTool';

  let {
    anchor,
    view,
    label,
    items,
    sub = [],
    keepFocus = false,
    onpick,
    onexit,
  }: {
    anchor: Rect;
    view: Rect;
    label: string;
    items: ToolItem[];
    sub?: ToolItem[];
    keepFocus?: boolean;
    onpick: (id: string) => void;
    onexit: () => void;
  } = $props();

  let bar = $state<HTMLElement | null>(null);
  /** 첫 줄의 활성 칸. */
  let active = $state(0);
  /** 둘째 줄의 활성 칸. */
  let active2 = $state(0);
  /** 지금 초점이 있는(또는 탭 멈춤이 있는) 줄. */
  let row = $state<0 | 1>(0);
  let size = $state({ width: 0, height: 0 });
  /** 처음 재기 전에는 엉뚱한 자리에 번쩍이지 않게 숨긴다. */
  let measured = $state(false);

  const rowItems = (r: 0 | 1) => (r === 0 ? items : sub);
  const btnAt = (r: 0 | 1, i: number) =>
    bar?.querySelectorAll<HTMLElement>('[data-row]')[r]?.querySelectorAll<HTMLButtonElement>('button')[i] ?? null;

  // 활성 칸은 늘 켜진 항목이어야 한다(항목이 바뀌어 꺼졌으면 첫 켜진 항목으로).
  $effect(() => {
    if (items[active]?.disabled || active >= items.length) active = nextIndex(items, -1, 'Home');
  });
  $effect(() => {
    if (sub[active2]?.disabled || active2 >= sub.length) active2 = nextIndex(sub, -1, 'Home');
  });
  // 둘째 줄이 없어지면 첫 줄로 돌아온다.
  $effect(() => {
    if (sub.length === 0 && row === 1) row = 0;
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
    row = 0;
    active = nextIndex(items, -1, 'Home');
    btnAt(0, active)?.focus();
  }

  /** 둘째 줄의 첫 켜진 항목으로 초점(둘째 줄이 없으면 아무것도 하지 않는다). */
  export function focusSub(): void {
    if (sub.length === 0) return;
    row = 1;
    active2 = nextIndex(sub, -1, 'Home');
    btnAt(1, active2)?.focus();
  }

  /** `id` 항목(어느 줄이든)으로 초점. */
  export function focusItem(id: string): void {
    for (const r of [0, 1] as const) {
      const i = rowItems(r).findIndex((it) => it.id === id);
      if (i >= 0) {
        move(r, i);
        return;
      }
    }
  }

  function move(r: 0 | 1, to: number) {
    row = r;
    if (r === 0) active = to;
    else active2 = to;
    btnAt(r, to)?.focus();
  }

  function onkeydown(e: KeyboardEvent, r: 0 | 1, i: number) {
    const k = e.key;
    const list = rowItems(r);
    if (k === 'ArrowLeft' || k === 'ArrowRight' || k === 'Home' || k === 'End') {
      e.preventDefault();
      move(r, nextIndex(list, i, k));
    } else if (k === 'ArrowDown' || k === 'ArrowUp') {
      const to = nextIndex2(sub, { row: r, i, main: active }, k);
      if (!to) return;
      e.preventDefault();
      move(to.row, to.i);
    } else if (k === 'Enter' || k === ' ') {
      e.preventDefault();
      pick(r, i);
    } else if (k === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onexit();
    }
  }

  function pick(r: 0 | 1, i: number) {
    const it = rowItems(r)[i];
    if (!it || it.disabled) return;
    onpick(it.id);
  }

  /**
   * 눌림이 편집면으로 올라가 문서 커서·그림 고르기가 바뀌지 않게(pointerdown) 한다.
   * Svelte는 이 이벤트들을 루트에서 위임하므로 요소에 직접 단다(FindOverlay `guard`와 같은 방법).
   * `keepFocus`면 기본 동작도 막아 편집면의 초점과 선택을 지킨다.
   */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => {
      e.stopPropagation();
      if (keepFocus) e.preventDefault();
    };
    node.addEventListener('pointerdown', stop);
    return () => node.removeEventListener('pointerdown', stop);
  }
</script>

<div data-floats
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
  {#each [items, sub] as list, r (r)}
    {#if r === 0 || list.length > 0}
      <div class="row" class:sub={r === 1} data-row={r}>
        {#each list as it, i (it.id)}
          <button
            type="button"
            class="item"
            class:danger={it.danger}
            class:on={it.pressed && !it.mixed}
            class:mixed={it.mixed}
            class:readout={it.readout}
            tabindex={row === r && i === (r === 0 ? active : active2) ? 0 : -1}
            aria-pressed={it.mixed ? 'mixed' : it.pressed === undefined ? undefined : it.pressed}
            aria-disabled={it.disabled ? 'true' : undefined}
            data-id={it.id}
            onkeydown={(e) => onkeydown(e, r as 0 | 1, i)}
            onfocus={() => {
              row = r as 0 | 1;
              if (r === 0) active = i;
              else active2 = i;
            }}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => pick(r as 0 | 1, i)}
          >{#if it.swatch}<span class="swatch" aria-hidden="true" style:background={it.swatch}></span>{/if}{it.label}</button>
        {/each}
      </div>
    {/if}
  {/each}
</div>

<style>
  .tool {
    position: absolute;
    z-index: 5;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 2px;
    padding: 4px;
    border-radius: 18px;
    white-space: nowrap;
    --warn: #ffb02e;
  }
  :global([data-theme='holo']) .tool { --warn: #c2410c; }
  .row { display: flex; align-items: center; gap: 2px; }
  .row.sub {
    padding-top: 2px;
    border-top: 1px solid color-mix(in srgb, var(--text) 14%, transparent);
  }
  .swatch {
    display: inline-block;
    width: 12px;
    height: 12px;
    margin-right: 6px;
    border-radius: 50%;
    vertical-align: -2px;
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--text) 40%, transparent);
  }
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
  .item.mixed { box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 55%, transparent); }
  .item.danger { color: var(--warn); }
  .item[aria-disabled='true']:not(.readout) { opacity: 0.45; cursor: default; }
  .item[aria-disabled='true']:hover { background: transparent; }
  /* 읽기 칸: 누를 수 없을 뿐 읽어야 하는 값이므로 흐리지 않고 글자색 그대로 둔다(대비 4.5:1 이상). */
  .item.readout {
    color: var(--text);
    cursor: default;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .item:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  @media (prefers-reduced-motion: reduce) { .item { transition: none; } }
  :global([data-effects='plain']) .item,
  :global([data-effects='calm']) .item { transition: none; }
</style>
