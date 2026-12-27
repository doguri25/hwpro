<script lang="ts">
  // 머리말·꼬리말에 들어가 있는 동안의 덧그림: 본문을 살짝 흐리고, 보이는 쪽들의 같은 여백에 옅은 테두리를 두르고, 들어가 있는
  // 여백의 가장자리에 띠 하나로 어디까지 바뀌는지 말하고, 그것을 정리하는 단추를 둔다. 단추 말고는 누르기를 막지 않는다(본문을
  // 누르면 나온다). 단추는 글쇠로 닿지 않는다: 편집면의 초점을 지키고, 글쇠로는 입력 막대의 같은 이름 명령을 쓴다.
  import type { PageBox, ZoneInfo } from '../protocol';
  import type { PagePlace } from './geometry';
  import { ZONE_TEXT, zoneBandText, zoneTools, type ZoneToolId } from './zoneText';

  let {
    places,
    pages,
    zone,
    page,
    slow = false,
    ontool,
  }: {
    /** 보이는 쪽들의 자리. */
    places: PagePlace[];
    pages: PageBox[];
    /** 들어가 있는 머리말·꼬리말. null이면 아무것도 그리지 않는다. */
    zone: ZoneInfo | null;
    /** 띠를 둘 쪽. */
    page: number | null;
    /** 만들기·정리의 답을 오래 기다리는 중. */
    slow?: boolean;
    ontool: (id: ZoneToolId) => void;
  } = $props();

  const text = $derived(!zone ? '' : slow ? ZONE_TEXT.slow : zoneBandText(zone));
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
      ? { left: s.left + s.width / 2, top: s.body.top + 8, width: s.width, up: false }
      : { left: s.left + s.width / 2, top: s.body.top + s.body.height - 8, width: s.width, up: true };
  });
  const tools = $derived(zone ? zoneTools(zone) : []);

  /**
   * 단추를 눌러도 편집면의 초점과 고른 글이 남고, 종이의 누르기·두 번 누르기로 치지 않는다. Svelte는 이 사건들을 루트에서
   * 위임하므로 요소에 직접 단다(ContextTool `guard`와 같다).
   */
  function guard(node: HTMLElement) {
    const stop = (e: Event) => {
      e.stopPropagation();
      e.preventDefault();
    };
    const kinds = ['pointerdown', 'mousedown', 'dblclick'] as const;
    for (const k of kinds) node.addEventListener(k, stop);
    return () => {
      for (const k of kinds) node.removeEventListener(k, stop);
    };
  }
</script>

<div class="layer" aria-hidden="true">
  {#each sheets as s (s.page)}
    <div class="veil" style:left="{s.left}px" style:top="{s.body.top}px" style:width="{s.width}px" style:height="{s.body.height}px"></div>
    <div class="edge" class:here={s.page === page} style:left="{s.left}px" style:top="{s.edge.top}px" style:width="{s.width}px" style:height="{s.edge.height}px"></div>
  {/each}
</div>
{#if zone && band}
  <div data-floats class="band glass" class:up={band.up} style:left="{band.left}px" style:top="{band.top}px" style:max-width="{band.width}px">
    <!-- 이 글은 아래 상태 줄이 읽는다. -->
    <span class="zone-band" aria-hidden="true" data-testid="zone-band">{text} <kbd class="keycap">Esc</kbd></span>
    <div class="tools" role="group" aria-label={ZONE_TEXT.toolsName(zone.which)}>
      {#each tools as t (t.id)}
        <button
          type="button"
          tabindex="-1"
          class:on={t.pressed}
          title={t.why ?? undefined}
          aria-pressed={t.pressed}
          aria-disabled={t.why !== null}
          {@attach guard}
          onclick={() => t.why === null && ontool(t.id)}>{t.label}</button
        >
      {/each}
    </div>
  </div>
{/if}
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
  .band {
    position: absolute;
    z-index: 5;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 2px 10px;
    width: max-content;
    padding: 4px 8px 4px 14px;
    border-radius: 18px;
    color: var(--text);
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    transform: translateX(-50%);
    pointer-events: none;
    animation: fade 0.18s ease-out;
  }
  /* 말 · 단추 · Esc 차례. 좁은 종이에서는 단추와 Esc가 함께 둘째 줄로 내려간다: Esc(34px)의 자리를 단추 쪽이 비워 두고 Esc는
     그만큼 당겨 앉아 줄을 따로 넘기지 않는다. */
  .zone-band { display: contents; }
  .tools { display: flex; align-items: center; gap: 2px; order: 1; margin-right: 42px; }
  kbd { order: 2; box-sizing: border-box; width: 34px; margin-left: -44px; text-align: center; }
  button {
    height: 28px;
    padding: 0 11px;
    border: 0;
    border-radius: 14px;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    line-height: 28px;
    letter-spacing: -0.1px;
    pointer-events: auto;
    transition: background 0.15s;
  }
  button:hover { background: color-mix(in srgb, var(--text) 10%, transparent); }
  button.on {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--accent);
    font-weight: 700;
  }
  button[aria-disabled='true'] { opacity: 0.45; cursor: default; }
  button[aria-disabled='true']:not(.on):hover { background: transparent; }
  .band.up { transform: translate(-50%, -100%); }
  @keyframes fade { from { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) {
    .veil, .edge, .band { animation: none; }
    button { transition: none; }
  }
  :global([data-effects='plain']) button,
  :global([data-effects='calm']) button { transition: none; }
</style>
