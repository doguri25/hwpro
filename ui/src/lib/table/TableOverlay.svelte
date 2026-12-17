<script lang="ts" module>
  /** 읽어 주기 글(계획 "글귀" 표). */
  export const TABLE_OVERLAY_TEXT = {
    chosen: (rows: number, cols: number) => `칸 ${rows}줄 ${cols}칸 고름`,
    cleared: '칸 고르기 풀림',
  };
</script>

<script lang="ts">
  // 고른 칸을 종이 위에 덧칠한다. 쪽마다 그 쪽에 실린 칸 네모만 칠하고(쪽 넘는 표는 두 쪽에 나뉘어 칠해진다),
  // 고르기·풀기를 읽어 준다. 종이 SVG는 건드리지 않는다. 덧그림 층(스크롤 내용 좌표, inset 0) 안에 두고 눌림은 받지 않는다.
  import { toScreen, type PagePlace } from '../edit/geometry';
  import type { TableSession } from './tableSession.svelte';

  let {
    places,
    session,
    labels = TABLE_OVERLAY_TEXT,
  }: {
    places: PagePlace[];
    session: TableSession;
    labels?: { chosen: (rows: number, cols: number) => string; cleared: string };
  } = $props();

  const boxes = $derived.by(() => {
    const out: { page: number; left: number; top: number; width: number; height: number }[] = [];
    for (const b of session.boxes()) {
      const p = places.find((q) => q.page === b.page);
      if (!p) continue;
      const s = toScreen(p, b.x, b.y);
      out.push({ page: b.page, left: s.x, top: s.y, width: b.w * p.scale, height: b.h * p.scale });
    }
    return out;
  });

  let live = $state('');
  /** 마지막으로 읽은 범위(같은 선택의 목록이 다시 와도 다시 읽지 않는다). */
  let said: string | null = null;
  $effect(() => {
    const sel = session.selection;
    if (!sel) {
      if (said !== null) live = labels.cleared;
      said = null;
      return;
    }
    const r = sel.range;
    const key = `${JSON.stringify(sel.table)}:${r.top}:${r.left}:${r.bottom}:${r.right}`;
    if (key === said) return;
    said = key;
    live = labels.chosen(r.bottom - r.top + 1, r.right - r.left + 1);
  });
</script>

<div class="table-layer">
  {#each boxes as b, i (i)}
    <div
      class="table-cell-sel"
      data-testid="table-cell-sel"
      data-page={b.page}
      style:left="{b.left}px"
      style:top="{b.top}px"
      style:width="{b.width}px"
      style:height="{b.height}px"
    ></div>
  {/each}
</div>
<p class="sr-only" aria-live="polite" data-testid="table-live">{live}</p>

<style>
  .table-layer {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  .table-cell-sel {
    position: absolute;
    background: var(--selection, rgba(26, 92, 255, 0.22));
  }
</style>
