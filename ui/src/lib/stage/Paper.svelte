<script lang="ts">
  // 종이: A4 비율(210:297). 안쪽은 snippet으로 받는다(나중에 핵심부가 준 쪽 그림(SVG)이 들어갈 자리).
  // 종이 안은 480px 폭을 기준으로 그린 값을 --u 배율로 곱해 쓴다: calc(12 * var(--u)).
  import type { Snippet } from 'svelte';
  import { STACK_ANGLES, STACK_PIVOT } from '../history/fanLayout';

  let {
    children,
    marks = [],
    history = [],
    label = '문서 쪽',
  }: {
    children?: Snippet;
    /** 바뀐 곳 표시: 종이 위에서 아래로 잰 위치(480px 폭 기준 px). */
    marks?: number[];
    /** 기록 부채에 놓일 이름표(가까운 것부터). */
    history?: string[];
    label?: string;
  } = $props();

  // 시안에서 잰 값: 오른쪽 아래 모서리를 축으로 기울인 각도와, 축이 종이 밑변에서 내려간 정도(480px 폭 기준).
  // 실제 쪽 보기의 겹친 종이와 같은 값이라 fanLayout에 둔다.
  const ANGLES = STACK_ANGLES;
  const PIVOT = STACK_PIVOT;
</script>

<div class="wrap">
  {#each history.slice(0, 3) as name, i (name)}
    <div class="sheet" style="--rot: {ANGLES[i]}deg; --py: {PIVOT[i]}; --fill: var(--fan-fill-{i}); --stroke: var(--fan-stroke-{i}); z-index: {-1 - i};" aria-hidden="true"></div>
  {/each}
  {#if history.length}
    <ol class="history" aria-label="기록">
      {#each history.slice(0, 3) as name, i (name)}
        <li style="--i: {i};">{name}</li>
      {/each}
    </ol>
  {/if}
  <article class="paper" aria-label={label}>
    {@render children?.()}
  </article>
  {#each marks as m (m)}
    <span class="mark" style="top: calc({m} * var(--u));" aria-hidden="true"></span>
  {/each}
</div>

<style>
  .wrap {
    --paper-w: min(480px, calc((100vh - 200px) * 0.7071));
    --u: calc(var(--paper-w) / 480);
    position: absolute;
    left: 50%;
    top: 96px;
    width: var(--paper-w);
    aspect-ratio: 210 / 297;
    transform: translateX(-50%);
    z-index: 2;
  }
  .paper {
    position: absolute;
    inset: 0;
    background: #fff;
    color: #111;
    overflow: hidden;
    box-shadow: var(--paper-shadow);
  }
  .sheet {
    position: absolute;
    inset: 0;
    background: var(--fill);
    border: 1px solid var(--stroke);
    transform-origin: 100% calc(100% + var(--py) * var(--u));
    transform: rotate(var(--rot));
  }
  .history {
    list-style: none;
    margin: 0;
    padding: 0;
    position: absolute;
    left: 100%;
    top: 0;
    font-size: calc(11 * var(--u));
    color: var(--text);
    z-index: 1;
  }
  .history li {
    position: absolute;
    white-space: nowrap;
    left: calc((9 + 34 * var(--i)) * var(--u));
    top: calc((-8 + 16.5 * var(--i)) * var(--u));
    line-height: 1.2;
  }
  .mark {
    position: absolute;
    left: calc(-24 * var(--u));
    width: 8px;
    height: 28px;
    border-radius: 6px;
    background: linear-gradient(to bottom, var(--mark-a), var(--mark-b));
    box-shadow: 0 0 10px 1px var(--mark-b);
    z-index: 3;
  }
  :global([data-effects='plain']) .mark { box-shadow: none; }
  :global([data-effects='plain']) .paper { box-shadow: 0 1px 6px rgba(0, 0, 0, 0.25); }
</style>
