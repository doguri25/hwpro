<script lang="ts">
  // 머리말·꼬리말에 들어가 있는 동안의 덧그림: 본문을 살짝 흐리고, 보이는 쪽들의 같은 여백에 옅은 테두리를 두르고, 들어가 있는
  // 여백의 가장자리에 띠 하나로 어디까지 바뀌는지 말한다. 모두 누르기를 막지 않는다(본문을 누르면 나온다).
  import type { PageBox, ZoneInfo } from '../protocol';
  import type { PagePlace } from './geometry';
  import { zoneBandText } from './zoneText';

  let {
    places,
    pages,
    zone,
    page,
  }: {
    /** 보이는 쪽들의 자리. */
    places: PagePlace[];
    pages: PageBox[];
    /** 들어가 있는 머리말·꼬리말. null이면 아무것도 그리지 않는다. */
    zone: ZoneInfo | null;
    /** 띠를 둘 쪽. */
    page: number | null;
  } = $props();

  const text = $derived(zone ? zoneBandText(zone) : '');
  /** 보이는 쪽마다 본문(흐릴 곳)과 같은 여백(두를 곳). */
  const sheets = $derived.by(() => {
    if (!zone) return [];
    const which = zone.which;
    return places.flatMap((p) => {
      const b = pages.find((q) => q.index === p.page);
      if (!b) return [];
      const width = b.width * p.scale;
      const head = (b.headerBottom ?? 0) * p.scale;
      const foot = (b.footerTop ?? b.height) * p.scale;
      const edge = which === 'header' ? { top: p.top, height: head } : { top: p.top + foot, height: b.height * p.scale - foot };
      return [{ page: p.page, left: p.left, width, body: { top: p.top + head, height: Math.max(0, foot - head) }, edge }];
    });
  });
  /** 띠는 여백과 본문의 경계에서 본문 쪽에 붙는다: 고치는 글을 가리지 않는다. */
  const band = $derived.by(() => {
    const s = sheets.find((x) => x.page === page);
    if (!zone || !s) return null;
    return zone.which === 'header'
      ? { left: s.left + s.width / 2, top: s.body.top + 8, up: false }
      : { left: s.left + s.width / 2, top: s.body.top + s.body.height - 8, up: true };
  });
</script>

<div class="layer" aria-hidden="true">
  {#each sheets as s (s.page)}
    <div class="veil" style:left="{s.left}px" style:top="{s.body.top}px" style:width="{s.width}px" style:height="{s.body.height}px"></div>
    <div class="edge" class:here={s.page === page} style:left="{s.left}px" style:top="{s.edge.top}px" style:width="{s.width}px" style:height="{s.edge.height}px"></div>
  {/each}
  {#if band}
    <div class="zone-band glass" class:up={band.up} data-testid="zone-band" style:left="{band.left}px" style:top="{band.top}px">
      {text} <kbd class="keycap">Esc</kbd>
    </div>
  {/if}
</div>
<!-- 읽기 도구에는 들어갈 때 한 번. 상자는 늘 있고 글만 바뀌어야 읽는다. -->
<p class="zone-say sr-only" role="status">{text}</p>

<style>
  .layer { position: absolute; inset: 0; pointer-events: none; }
  /* 종이는 어느 테마에서나 희다. */
  .veil { position: absolute; background: rgba(255, 255, 255, 0.55); animation: fade 0.18s ease-out; }
  .edge {
    position: absolute;
    border: 1px dashed color-mix(in srgb, var(--pic-edge) 45%, transparent);
    border-radius: 3px;
    animation: fade 0.18s ease-out;
  }
  .edge.here { border: 1.5px solid color-mix(in srgb, var(--pic-edge) 75%, transparent); }
  .zone-band {
    position: absolute;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px 6px 14px;
    border-radius: 15px;
    color: var(--text);
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    transform: translateX(-50%);
    animation: fade 0.18s ease-out;
  }
  .zone-band.up { transform: translate(-50%, -100%); }
  @keyframes fade { from { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .veil, .edge, .zone-band { animation: none; } }
</style>
