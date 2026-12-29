<script lang="ts">
  // 입력 막대 위에 뜨는 명령 목록(내용은 모른다). 초점은 막대 입력칸에 남고,
  // 막대가 `handleKey`로 ↑↓·Home·End·Enter·Esc를 넘긴다. 입력칸에는 `aria-activedescendant`(= activeId)와
  // `aria-controls`(= id)를 건다. 고른 줄은 눈에 보이는 윤곽선으로 표시한다.
  import {
    filterItems,
    isExact,
    moveActive,
    placeList,
    type CommandItem,
    type ListKey,
    type ListRect,
    LIST_PAD,
    ROW_H,
  } from './commandList';

  let {
    items,
    query,
    anchor,
    view,
    label,
    onpick,
    onclose,
    id = 'command-list',
    activeId = $bindable<string | null>(null),
  }: {
    items: CommandItem[];
    query: string;
    anchor: ListRect;
    view: ListRect;
    label: string;
    onpick: (item: CommandItem) => void;
    onclose: () => void;
    /** 목록 상자 id. 입력칸의 `aria-controls`로 건다. */
    id?: string;
    /** 고른 줄의 요소 id. 입력칸의 `aria-activedescendant`로 건다(없으면 null). */
    activeId?: string | null;
  } = $props();

  const rows = $derived(filterItems(items, query));
  let active = $state(-1);
  let box = $state<HTMLElement | null>(null);
  const optId = (item: CommandItem) => `${id}-${item.id}`;
  const place = $derived(placeList(anchor, view, rows.length));

  // 걸러 낸 줄이 바뀌면 첫 켜진 줄을 고른다(같은 항목이 남아 있으면 그대로 둔다). 꺼진 명령의 이름을 끝까지 쳤으면 아무것도 고르지
  // 않는다: Enter가 이름이 비슷한 다른 명령(`/각주` → `/각주지우기`)을 하지 않고, 친 글이 그대로 나가 까닭을 듣는다.
  let lastKey = '';
  $effect(() => {
    const shut = !!rows[0]?.disabled && isExact(rows[0], query);
    const key = rows.map((r) => r.id + (r.disabled ? '!' : '')).join('\n') + (shut ? '\n=' : '');
    if (key === lastKey) return;
    lastKey = key;
    active = shut ? -1 : moveActive(-1, rows, 'Home');
  });

  $effect(() => {
    const it = rows[active];
    activeId = it ? optId(it) : null;
  });

  // 고른 줄이 보이게 한다. 움직임 없이 바로 옮긴다(smooth 쓰지 않음).
  $effect(() => {
    const it = rows[active];
    if (!it || !box) return;
    const el = box.querySelector<HTMLElement>(`[id="${optId(it)}"]`);
    el?.scrollIntoView?.({ block: 'nearest', behavior: 'auto' });
  });

  function pick(i: number) {
    const it = rows[i];
    if (!it || it.disabled) return;
    onpick(it);
  }

  /** 막대가 부른다. 목록이 먹은 글쇠면 true(그때 막대는 기본 동작을 막는다). */
  export function handleKey(e: KeyboardEvent): boolean {
    if (e.ctrlKey || e.metaKey || e.altKey) return false;
    const k = e.key;
    if (rows.length === 0) return false;
    if (k === 'ArrowUp' || k === 'ArrowDown' || k === 'Home' || k === 'End') {
      e.preventDefault();
      active = moveActive(active, rows, k as ListKey);
      return true;
    }
    if (k === 'Enter') {
      const it = rows[active];
      if (!it || it.disabled) return false;
      e.preventDefault();
      onpick(it);
      return true;
    }
    if (k === 'Escape') {
      e.preventDefault();
      onclose();
      return true;
    }
    return false;
  }
</script>

{#if rows.length > 0}
  <div
    {id}
    class="list glass card"
    class:below={place.side === 'below'}
    role="listbox"
    aria-label={label}
    tabindex="-1"
    data-testid="command-list"
    bind:this={box}
    style:left="{place.left}px"
    style:top="{place.top}px"
    style:width="{place.width}px"
    style:height="{place.height}px"
    style:--row-h="{ROW_H}px"
    style:--list-pad="{LIST_PAD}px"
    onmousedown={(e) => e.preventDefault()}
  >
    <!-- 유리 테두리가 줄과 함께 올라가지 않게, 굴러가는 상자는 유리 안에 따로 둔다. -->
    <div class="rows" role="presentation">
      {#each rows as it, i (it.id)}
        <!-- 글쇠는 입력칸이 handleKey로 넘겨 받는다(초점은 입력칸에 남는다). 누르기는 마우스 전용 보조. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          id={optId(it)}
          class="row"
          class:active={i === active}
          role="option"
          aria-selected={i === active}
          aria-disabled={it.disabled ? 'true' : undefined}
          data-id={it.id}
          onmousemove={() => {
            if (!it.disabled && active !== i) active = i;
          }}
          onclick={() => pick(i)}
          tabindex="-1"
        >
          <span class="name" class:glyph={it.label !== undefined && it.font === undefined} class:sample={it.font !== undefined} style:font-family={it.font}>{it.label ?? `/${it.name}`}</span>
          {#if it.hint}<span class="hint">{it.hint}</span>{/if}
          <span class="fill"></span>
          {#if it.value}<span class="value">{it.value}</span>{/if}
          {#if it.keys}<span class="keycap keys">{it.keys}</span>{/if}
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .list {
    position: fixed;
    z-index: 6;
    border-radius: 18px;
    color: var(--text);
  }
  .rows {
    height: 100%;
    overflow-y: auto;
    padding: var(--list-pad);
    border-radius: inherit;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    height: var(--row-h);
    padding: 0 12px;
    border-radius: 12px;
    font-size: 13px;
    white-space: nowrap;
    cursor: pointer;
  }
  .name { font-weight: 600; }
  .glyph { min-width: 24px; text-align: center; font-size: 17px; }
  .sample { font-size: 16px; font-weight: 400; }
  .hint { color: var(--sub); font-size: 12px; }
  .fill { flex: 1; }
  .value { color: var(--sub); font-size: 12px; }
  .keys { color: var(--text); }
  .row.active {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .row[aria-disabled='true'] { opacity: 0.45; cursor: default; }
  /* 움직임은 줄이기를 켜지 않았을 때만. 전역 calm/plain 단계는 app.css가 끈다. */
  @media (prefers-reduced-motion: no-preference) {
    .row { transition: background 0.12s; }
  }
</style>
