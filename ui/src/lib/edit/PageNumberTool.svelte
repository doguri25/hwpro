<script lang="ts">
  // 쪽 번호 판: 종이 모양의 여섯 자리와 번호 모양 몇 가지, 없애기. 고르면 바로 문서에 들어가고 판은 열려 있어 이어 바꿔 볼 수 있다.
  // 탭 멈춤은 하나, 화살표로 옮기고 Enter/Space로 고른다. Esc와 바깥 누름으로 닫힌다.
  import { untrack } from 'svelte';
  import type { Backend, DocId, PageNumberState } from '../protocol';
  import type { EditorSession } from './editor.svelte';
  import { placeTool, type Rect } from '../chrome/contextTool';
  import { ROWS, SPOTS, isOn, moveCell, picked, sample, type Cell } from './pageNumber';
  import { PAGE_NUMBER_TEXT } from './pageNumberText';

  let {
    backend,
    docId,
    editor,
    page,
    near,
    anchor,
    view,
    onclose,
  }: {
    backend: Backend;
    docId: DocId;
    editor: EditorSession;
    /** 누른 쪽(0부터). 이 쪽이 든 구역의 번호를 고친다. */
    page: number;
    /** 아직 번호가 없을 때 모양부터 고르면 넣을 자리. */
    near: number;
    /** 판을 띄울 곳(스크롤 내용 px). */
    anchor: Rect;
    view: Rect;
    /** 닫기. `refocus`면 편집면으로 초점을 돌린다. */
    onclose: (refocus: boolean) => void;
  } = $props();

  let now = $state<PageNumberState | null>(null);
  let box = $state<HTMLElement | null>(null);
  let size = $state({ width: 0, height: 0 });
  let at = $state({ row: 1, col: 1 });
  let asked = 0;

  // 처음, 그리고 문서가 바뀔 때마다(여기서 고른 것 포함) 지금 값을 묻는다. 마지막 물음의 답만 쓴다.
  $effect(() => {
    void editor.revision;
    untrack(ask);
  });
  function ask(): void {
    const n = ++asked;
    backend.docPageNumber(docId, page).then(
      (s) => {
        if (n !== asked) return;
        const first = now === null;
        now = s;
        if (first) void enter(s);
      },
      () => {
        if (n === asked) onclose(true);
      },
    );
  }

  const cellAt = (row: number, col: number) => box?.querySelector<HTMLButtonElement>(`[data-cell="${row}:${col}"]`) ?? null;
  /** 연 뒤 첫 초점: 지금 자리(없으면 누른 자리). 바꿀 수 없으면 판 자체가 받아 Esc를 듣는다. */
  function enter(s: PageNumberState): void {
    const want = s.pos || near;
    const spot = SPOTS.findIndex((x) => x.pos === want);
    if (spot >= 0) at = { row: spot < 3 ? 0 : 1, col: spot % 3 };
    // 값이 그려진 뒤에.
    requestAnimationFrame(() => (s.locked ? box : cellAt(at.row, at.col))?.focus({ preventScroll: true }));
  }

  /** 없는 번호는 없앨 수 없다. */
  const off = (c: Cell) => c.kind === 'remove' && now?.pos === 0;

  function pick(cell: Cell): void {
    if (!now || off(cell)) return;
    const next = picked(cell, now, near);
    const { section } = now;
    now = { ...now, ...next };
    asked++;
    void editor.applyBatch([{ kind: 'SetPageNumber', section, ...next }]).then((r) => {
      // 거절되면(알림은 편집 세션이 띄운다) 고르기 전 모습으로.
      if (!r) ask();
    });
  }

  function onkeydown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose(true);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || !now || now.locked) return;
    const to = moveCell(at.row, at.col, e.key);
    if (!to) return;
    e.preventDefault();
    e.stopPropagation();
    at = to;
    cellAt(to.row, to.col)?.focus({ preventScroll: true });
  }

  /** 초점이 판 밖의 다른 것으로 옮겨 가면 닫는다(창이 가려진 것은 아니다). */
  function onfocusout(e: FocusEvent): void {
    if (e.relatedTarget instanceof Node && !box?.contains(e.relatedTarget)) onclose(false);
  }

  /** 판 안 누름은 종이로 올라가지 않는다(Svelte의 위임 대신 요소에 직접 단다, ContextTool과 같다). 바깥 누름은 닫는다. */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => e.stopPropagation();
    const outside = (e: Event) => {
      if (e.target instanceof Node && !node.contains(e.target)) onclose(false);
    };
    node.addEventListener('pointerdown', stop);
    window.addEventListener('pointerdown', outside, true);
    const measure = () => (size = { width: node.offsetWidth, height: node.offsetHeight });
    measure();
    const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    ro?.observe(node);
    return () => {
      node.removeEventListener('pointerdown', stop);
      window.removeEventListener('pointerdown', outside, true);
      ro?.disconnect();
    };
  }

  const pos = $derived(placeTool(anchor, size, view));
  const note = $derived(
    !now ? '' : now.locked ? PAGE_NUMBER_TEXT.locked : (PAGE_NUMBER_TEXT.outer[now.pos] ?? (now.section > 0 ? PAGE_NUMBER_TEXT.fromSection(now.section + 1) : '')),
  );
  const cellLabel = (c: Cell) =>
    c.kind === 'spot' ? SPOTS[c.pos - 1].label : c.kind === 'look' ? sample(c.style, c.dash) : PAGE_NUMBER_TEXT.remove;
</script>

{#snippet button(c: Cell, row: number, col: number)}
  {@const on = !!now && isOn(c, now)}
  <button
    type="button"
    class={c.kind}
    class:on
    data-cell="{row}:{col}"
    tabindex={at.row === row && at.col === col ? 0 : -1}
    aria-pressed={c.kind === 'remove' ? undefined : on}
    aria-label={c.kind === 'spot' ? cellLabel(c) : undefined}
    aria-disabled={off(c) ? 'true' : undefined}
    onfocus={() => (at = { row, col })}
    onclick={(e) => {
      // 편집면이 누름의 기본 동작을 막고 맥의 웹뷰는 단추를 눌러도 초점을 옮기지 않는다: 이어 화살표를 쓰게 직접 옮긴다.
      e.currentTarget.focus({ preventScroll: true });
      pick(c);
    }}
  >{#if c.kind === 'spot'}{#if on && now}<span class="mark">{sample(now.style, now.dash)}</span>{:else}<span class="dot"></span>{/if}{:else}{cellLabel(c)}{/if}</button>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div data-floats
  class="tool glass"
  role="toolbar"
  aria-label={PAGE_NUMBER_TEXT.tool}
  data-testid="page-number-tool"
  tabindex={now?.locked ? 0 : -1}
  bind:this={box}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  style:visibility={now && size.width > 0 ? 'visible' : 'hidden'}
  {onkeydown}
  {onfocusout}
  {@attach guard}
>
  {#if now && !now.locked}
    <div class="cells">
      <div class="paper">
        {#each ROWS as cells, row (row)}
          {#each cells as c, col (col)}
            {#if c.kind === 'spot'}{@render button(c, row, col)}{/if}
          {/each}
        {/each}
      </div>
      <div class="side">
        {#each ROWS as cells, row (row)}
          <div class="line">
            {#each cells as c, col (col)}
              {#if c.kind !== 'spot'}{@render button(c, row, col)}{/if}
            {/each}
          </div>
        {/each}
      </div>
    </div>
  {/if}
  {#if note}<p class="note" role="note">{note}</p>{/if}
</div>

<style>
  .tool {
    position: absolute;
    z-index: 6;
    padding: 8px;
    border-radius: 18px;
    outline: none;
    white-space: nowrap;
  }
  .cells { display: flex; gap: 10px; }
  /* 종이 한 장: 위 줄과 아래 줄에 번호가 놓일 자리가 보인다. */
  .paper {
    display: grid;
    grid-template-columns: repeat(3, 40px);
    grid-template-rows: repeat(2, 26px);
    align-content: space-between;
    height: 74px;
    padding: 2px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--text) 8%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 22%, transparent);
  }
  .side { display: flex; flex-direction: column; justify-content: space-between; }
  .line { display: flex; gap: 2px; }
  button {
    border: 0;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: -0.1px;
    transition: background 0.15s;
  }
  .spot { display: grid; place-items: center; border-radius: 5px; padding: 0; }
  .dot { width: 4px; height: 4px; border-radius: 50%; background: color-mix(in srgb, var(--text) 55%, transparent); }
  .mark { font-size: 11px; font-weight: 700; }
  .look, .remove { height: 30px; min-width: 34px; padding: 0 10px; border-radius: 15px; }
  button:hover { background: color-mix(in srgb, var(--text) 10%, transparent); }
  button.on {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--accent);
    font-weight: 700;
  }
  button[aria-disabled='true'] { opacity: 0.45; cursor: default; background: transparent; }
  button:focus-visible, .tool:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .note { margin: 0; padding: 0 4px; font-size: 12px; color: var(--text); }
  .cells + .note { padding-top: 8px; }
  @media (prefers-reduced-motion: reduce) { button { transition: none; } }
  :global([data-effects='plain']) button,
  :global([data-effects='calm']) button { transition: none; }
</style>
