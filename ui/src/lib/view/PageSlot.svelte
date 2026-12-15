<script lang="ts">
  // 쪽 하나의 자리: 흰 종이 한 장. 그림(정화된 SVG 노드)이 있으면 붙이고, 없으면 흰 종이만 둔다.
  import type { Slot } from './layout';

  let {
    slot,
    node,
    error,
    pageNumber,
    rise = false,
    fade = false,
  }: {
    slot: Slot;
    node: SVGSVGElement | undefined;
    error?: string;
    /** 화면에 보이는 쪽 번호(PageBox.pageNumber). 화면 낭독기가 읽는다. */
    pageNumber?: number;
    /** 문서 보기가 처음 나타날 때 종이가 떠오르는 0.4초 연출(종이는 그림보다 먼저 보이므로 종이에만 건다. 밝기는 그대로, 위치만). */
    rise?: boolean;
    /** 처음 도착한 쪽 그림이 종이 위에 짧게 나타나는 연출(종이는 그대로, 그림 칸만 opacity). */
    fade?: boolean;
  } = $props();

  let host = $state<HTMLDivElement>();

  // rhwp가 준 width/height는 문서 크기 그대로라서 쪽 칸 크기로 덮어쓴다(viewBox는 그대로 두어 벡터로 늘고 준다).
  $effect(() => {
    if (!host) return;
    if (node) {
      node.setAttribute('width', String(slot.width));
      node.setAttribute('height', String(slot.height));
      // 정화기가 이미 style·class·transform을 지우지만, 한 겹 더: 맨 바깥 svg는 CSS 상자라서 우리가 정한 것만 남긴다.
      node.removeAttribute('class');
      node.removeAttribute('transform');
      node.setAttribute('style', 'display:block');
      if (host.firstChild !== node) host.replaceChildren(node);
    } else {
      host.replaceChildren();
    }
  });
</script>

<div
  class="slot"
  role="group"
  aria-label={pageNumber !== undefined ? `${pageNumber}쪽` : '쪽'}
  data-page={slot.index}
  style:top="{slot.top}px"
  style:left="{slot.left}px"
  style:width="{slot.width}px"
  style:height="{slot.height}px"
>
  <div class="sheet" class:rise>
    <div class="host" class:fade bind:this={host}></div>
    {#if error}<p class="err" role="status">이 쪽을 그리지 못했습니다.</p>{/if}
  </div>
</div>

<style>
  .slot { position: absolute; }
  .sheet {
    position: absolute;
    inset: 0;
    background: #fff;
    color: #111;
    overflow: hidden;
    /* 고정 위치(position:fixed) 자손도 이 칸을 기준으로 잡고 칸 안에서만 칠해지게 한다. */
    contain: paint;
    box-shadow: var(--paper-shadow);
  }
  .host { position: absolute; inset: 0; }
  .err {
    position: absolute;
    inset: 0;
    margin: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    color: #6b6f7b;
  }
  /* 종이는 처음부터 불투명하다. 위치만 움직인다: 쪽 그림을 다듬느라 화면이 잠깐 멈춰도(무거운 문서에서 0.4초 남짓)
     반투명한 종이가 멈춘 채 보이지 않는다. */
  .rise { animation: rise 0.4s cubic-bezier(0.2, 0.7, 0.2, 1) both; }
  @keyframes rise {
    from { transform: translateY(18px); }
    to { transform: none; }
  }
  /* 그림은 이미 보이는 종이 위에 나타난다: 종이 밝기는 건드리지 않는다. */
  .fade { animation: appear 0.4s cubic-bezier(0.2, 0.7, 0.2, 1) both; }
  @keyframes appear {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) { .rise, .fade { animation: none; } }
  :global([data-effects='plain']) .sheet { box-shadow: 0 1px 6px rgba(0, 0, 0, 0.25); }
  :global([data-effects='plain']) :is(.rise, .fade) { animation: none; }
</style>
