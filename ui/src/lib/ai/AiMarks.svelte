<script lang="ts">
  // AI 제안의 바뀔 곳을 종이 위에 덧그린다(찾기 덧그림과 같은 네모 계산 `matchBoxes`, 같은 색 토큰).
  // 종이 SVG는 건드리지 않는다. 꾸밈이라 aria-hidden이고 누름을 받지 않는다(받기·버리기는 제안 카드가 맡는다).
  import { matchBoxes, type PagePlace } from '../edit/geometry';
  import type { SelRect } from '../protocol';

  let { places, rects }: { places: PagePlace[]; rects: SelRect[][] } = $props();

  const boxes = $derived(rects.flatMap((r) => matchBoxes(places, r).boxes));
</script>

<div class="ai-layer" aria-hidden="true">
  {#each boxes as b, k (k)}
    <div class="ai-mark" data-testid="ai-mark" style:left="{b.left}px" style:top="{b.top}px" style:width="{b.width}px" style:height="{b.height}px"></div>
  {/each}
</div>

<style>
  .ai-layer { position: absolute; inset: 0; pointer-events: none; overflow: visible; }
  .ai-mark {
    position: absolute;
    box-sizing: border-box;
    background: var(--find-current);
    outline: 2px solid var(--find-current-edge);
    border-radius: 2px;
  }
</style>
